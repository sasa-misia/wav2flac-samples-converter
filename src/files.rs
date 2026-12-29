//! Small file system helpers: names, safe moves, portable paths.
use anyhow::{Context, Result, anyhow, ensure};
use std::collections::HashSet;
use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

/// Lower-case extension without the dot; empty when there is none.
pub fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn read_head(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(limit);
    fs::File::open(path)?.take(limit as u64).read_to_end(&mut head)?;
    Ok(head)
}

/// Gives every new file a name that is free on the disk and not promised to another file. Case does not
/// count, because on Windows and macOS "Kick.flac" and "kick.flac" are the same file.
#[derive(Debug, Default)]
pub struct FreeNames(HashSet<String>);

impl FreeNames {
    pub fn take(&mut self, wanted: PathBuf) -> PathBuf {
        let stem = wanted.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let suffix = wanted.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let mut candidate = wanted.clone();
        let mut number = 2;
        while candidate.symlink_metadata().is_ok()
            || !self.0.insert(candidate.to_string_lossy().to_lowercase())
        {
            candidate = wanted.with_file_name(format!("{stem} ({number}){suffix}"));
            number += 1;
        }
        candidate
    }
}

/// Moves without ever replacing a file, also between disks.
pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    ensure!(to.symlink_metadata().is_err(), "{} already exists", to.display());
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
    }
    match fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => move_by_copy(from, to),
        result => result.with_context(|| format!("cannot move {}", from.display())),
    }
}

/// Between two disks. When it fails, only the source is left: half a copy would stop every later undo.
fn move_by_copy(from: &Path, to: &Path) -> Result<()> {
    let mut source = fs::File::open(from).with_context(|| format!("cannot open {}", from.display()))?;
    let mut copy = fs::File::create_new(to).with_context(|| format!("cannot create {}", to.display()))?;
    let copied = (|| -> Result<()> {
        let data = source.metadata()?;
        let size = io::copy(&mut source, &mut copy)?;
        ensure!(size == data.len(), "it changed while it was copied");
        copy.set_modified(data.modified()?)?;
        // the source goes away next: the copy must be on the disk and not only in memory
        copy.sync_all()?;
        fs::set_permissions(to, data.permissions())?;
        Ok(())
    })();
    // Windows does not delete an open file
    drop((source, copy));
    let moved = copied.and_then(|()| Ok(fs::remove_file(from)?));
    match moved {
        Ok(()) => Ok(()),
        Err(error) => discard(to, Err(error.context(format!("cannot move {}", from.display())))),
    }
}

/// Deletes an unfinished file, if it is there, without hiding the error that left it unfinished.
pub fn discard<T>(part: &Path, result: Result<T>) -> Result<T> {
    let Err(error) = fs::remove_file(part) else { return result };
    if error.kind() == ErrorKind::NotFound {
        return result;
    }
    let cleanup = format!("cannot delete {}: {error}", part.display());
    match result {
        Ok(_) => Err(anyhow!(cleanup)),
        Err(first) => Err(first.context(cleanup)),
    }
}

/// To ask before every `remove_dir`: macOS does not refuse a folder that holds only its hidden `._` files,
/// it deletes them with it.
pub fn is_empty_folder(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}

/// Path below `root`, with `/`, valid on every system. `None` for names that are not readable text.
pub fn relative(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> =
        path.strip_prefix(root).ok()?.components().map(|part| part.as_os_str().to_str()).collect();
    parts.map(|parts| parts.join("/"))
}

/// The way back; `None` when the text tries to leave `root`.
pub fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    let safe = path.components().all(|part| matches!(part, Component::Normal(_)));
    (safe && !relative.contains('\0')).then(|| below(root, relative))
}

/// The same path written as the system writes it: the diary always uses `/`.
pub fn below(root: &Path, relative: &str) -> PathBuf {
    root.join(Path::new(relative).components().collect::<PathBuf>())
}

/// Not valid on Windows, although macOS and Linux may accept it.
fn is_forbidden(c: char) -> bool {
    c.is_ascii_control() || r#"<>:"/\|?*"#.contains(c)
}

pub fn is_plain_name(name: &str) -> bool {
    name.is_ascii() && !name.contains(is_forbidden)
}

/// Plain characters only, all valid on Windows, macOS and Linux.
pub fn ascii_name(name: &str) -> String {
    // their usual transcriptions ("<<", "*") would become underscores
    let name = name.replace('«', "(").replace('»', ")").replace('•', "x");
    let plain: String = deunicode::deunicode_with_tofu(&name, "_")
        .chars()
        .map(|c| if is_forbidden(c) { '_' } else { c })
        .collect();
    // transliterated words end with a space, also before the extension; and Windows drops spaces and dots at the end of a name
    let plain = plain.replace(" .", ".");
    let plain = plain.trim().trim_end_matches('.');
    if plain.is_empty() { "_".into() } else { plain.into() }
}

/// Files and folders below a folder, without following links.
#[derive(Debug, Default)]
pub struct Tree {
    pub files: Vec<PathBuf>,
    /// Every folder comes before the ones inside it.
    pub folders: Vec<PathBuf>,
    pub errors: Vec<String>,
}

/// `enter` says whether to look inside a folder.
pub fn walk(root: &Path, enter: &dyn Fn(&Path) -> bool) -> Tree {
    let mut tree = Tree::default();
    let mut waiting = vec![root.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                tree.errors.push(format!("{}: {error}", folder.display()));
                continue;
            }
        };
        for entry in entries {
            match entry.and_then(|entry| Ok((entry.file_type()?, entry.path()))) {
                Ok((kind, path)) if kind.is_dir() => {
                    if enter(&path) {
                        waiting.push(path.clone());
                        tree.folders.push(path);
                    }
                }
                Ok((kind, path)) if kind.is_file() => tree.files.push(path),
                Ok(_) => {}
                Err(error) => tree.errors.push(format!("{}: {error}", folder.display())),
            }
        }
    }
    tree.files.sort();
    tree
}

/// Refuses folders where tidying up would be a disaster: a whole disk, the system, the user's home.
pub fn check_root(root: &Path) -> Result<PathBuf> {
    let root = std::path::absolute(root)?;
    let found = root.try_exists().with_context(|| format!("cannot open {}", root.display()))?;
    ensure!(found, "{} does not exist", root.display());
    ensure!(root.is_dir(), "{} is not a folder", root.display());
    // the real path, or a link or other capital letters would hide what the folder is
    let real = fs::canonicalize(&root).with_context(|| format!("cannot open {}", root.display()))?;
    let known = |names: &[&str]| -> Vec<PathBuf> {
        names.iter().filter_map(std::env::var_os).filter_map(|path| fs::canonicalize(path).ok()).collect()
    };
    let homes = known(&["USERPROFILE", "HOME"]);
    let mut system = known(&["SystemRoot", "ProgramFiles", "ProgramFiles(x86)"]);
    let folders = ["/usr", "/etc", "/System", "/Library", "/Applications"];
    system.extend(folders.iter().filter_map(|path| fs::canonicalize(path).ok()));
    ensure!(
        real.parent().is_some()
            && !homes.iter().chain(&system).any(|folder| folder.starts_with(&real))
            && !system.iter().any(|folder| real.starts_with(folder)),
        "{} is not a folder of samples: choose one inside it",
        root.display()
    );
    Ok(root)
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_files_never_get_the_same_name() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("Kick.flac"), "x").unwrap();
        let mut names = FreeNames::default();
        assert_eq!(file_name(&names.take(folder.path().join("snare.flac"))), "snare.flac");
        assert_eq!(file_name(&names.take(folder.path().join("SNARE.flac"))), "SNARE (2).flac");
        assert_eq!(file_name(&names.take(folder.path().join("Kick.flac"))), "Kick (2).flac");
    }

    #[test]
    fn a_move_never_replaces_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (folder.path().join("a"), folder.path().join("b"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert!(move_file(&a, &b).is_err());
        assert_eq!(fs::read_to_string(&b).unwrap(), "b");
    }

    #[test]
    fn a_move_between_disks_leaves_one_whole_file() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (folder.path().join("a"), folder.path().join("b"));
        fs::write(&a, "a").unwrap();
        let modified = fs::metadata(&a).unwrap().modified().unwrap();
        move_by_copy(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "a");
        assert_eq!(fs::metadata(&b).unwrap().modified().unwrap(), modified);
        // a folder cannot be read as a file: nothing half done stays behind
        fs::create_dir(&a).unwrap();
        assert!(move_by_copy(&a, &folder.path().join("c")).is_err());
        assert!(a.exists() && !folder.path().join("c").exists());
        // and what was already there is never touched
        assert!(move_by_copy(&b, &a).is_err() && a.is_dir() && b.exists());
    }

    #[test]
    fn cleaning_up_never_hides_the_first_error() {
        let folder = tempfile::tempdir().unwrap();
        // a folder is not removed as a file
        let error = discard::<()>(folder.path(), Err(anyhow!("the disk is full"))).unwrap_err();
        assert!(format!("{error:#}").contains("the disk is full"), "{error:#}");
        assert!(discard(&folder.path().join("nothing"), Ok(1)).is_ok());
    }

    #[test]
    fn names_become_plain() {
        assert_eq!(ascii_name("Città più – n°1.wav"), "Citta piu - ndeg1.wav");
        assert_eq!(ascii_name("è?..."), "e_");
        assert_eq!(ascii_name("鼓.wav"), "Gu.wav");
        assert_eq!(ascii_name("«Loop» • a:b.wav"), "(Loop) x a_b.wav");
        assert!(!is_plain_name("what?.wav") && is_plain_name("Kick 01.wav"));
    }

    #[test]
    fn a_home_or_a_disk_is_refused() {
        assert!(check_root(Path::new("/")).is_err());
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap();
        assert!(check_root(Path::new(&home)).is_err());
        assert!(check_root(tempfile::tempdir().unwrap().path()).is_ok());
        #[cfg(windows)]
        {
            let shouted = home.to_string_lossy().to_uppercase();
            assert!(check_root(Path::new(&shouted)).is_err());
            let system = std::env::var_os("SystemRoot").unwrap();
            assert!(check_root(&Path::new(&system).join("System32")).is_err());
        }
        #[cfg(unix)]
        {
            assert!(check_root(Path::new("/usr/bin")).is_err());
            let folder = tempfile::tempdir().unwrap();
            let link = folder.path().join("link");
            std::os::unix::fs::symlink(&home, &link).unwrap();
            assert!(check_root(&link).is_err());
        }
    }

    #[test]
    fn a_journal_cannot_leave_the_folder() {
        for bad in ["../x", "/x", "a/../../x"] {
            assert_eq!(inside(Path::new("/root"), bad), None);
        }
    }
}
