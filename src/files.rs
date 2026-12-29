//! Small file system helpers: names, safe moves, portable paths.
use anyhow::{Context, Result, anyhow, ensure};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read};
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

/// Between two disks. The copy gets its name only when it is whole and on the disk: whenever this stops,
/// at least one whole file is left, and nothing half done under the name of a good one.
fn move_by_copy(from: &Path, to: &Path) -> Result<()> {
    let (part, file) = new_part(to)?;
    let copied = copy_whole(from, &part, file).and_then(|()| {
        ensure!(to.symlink_metadata().is_err(), "{} already exists", to.display());
        Ok(fs::rename(&part, to)?)
    });
    if let Err(error) = copied {
        return discard(&part, Err(error.context(format!("cannot move {}", from.display()))));
    }
    remove_source(from, to)
}

/// `fs::copy` and not a copy of the bytes: macOS and Windows may keep more beside them (resource forks,
/// extended attributes, alternate streams).
fn copy_whole(from: &Path, part: &Path, file: fs::File) -> Result<()> {
    let source = fs::metadata(from)?;
    let writable = file.metadata()?.permissions();
    // Windows does not copy over a file open elsewhere
    drop(file);
    fs::copy(from, part)?;
    // a copy of a read-only file cannot be opened for writing
    fs::set_permissions(part, writable)?;
    let copy = fs::File::options().write(true).open(part)?;
    ensure!(copy.metadata()?.len() == source.len(), "it changed while it was copied");
    copy.set_modified(source.modified()?)?;
    // the source goes away next: the copy must be on the disk and not only in memory
    copy.sync_all()?;
    Ok(fs::set_permissions(part, source.permissions())?)
}

/// After an error the copy goes away only if the source is surely still there: on a network disk a file can
/// be deleted and the answer lost.
fn remove_source(from: &Path, copy: &Path) -> Result<()> {
    match fs::remove_file(from) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            let failed = Err(error).with_context(|| format!("cannot move {}", from.display()));
            if from.symlink_metadata().is_ok() { discard(copy, failed) } else { failed }
        }
        _ => Ok(()),
    }
}

/// A new, empty file beside `target`, to fill before it takes that name. Its own name is short, because the
/// one of the target can already be as long as a name can be.
pub fn new_part(target: &Path) -> Result<(PathBuf, fs::File)> {
    let mut number = 1;
    loop {
        let part = target.with_file_name(format!("w2f{number}.part"));
        match fs::File::create_new(&part) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            result => {
                let file = result.with_context(|| format!("cannot create {}", part.display()))?;
                return Ok((part, file));
            }
        }
    }
}

/// Two different files with the same bytes; the same file reached by two paths is not a copy.
pub fn are_copies(a: &Path, b: &Path) -> Result<bool> {
    let is_file = |path: &Path| path.symlink_metadata().is_ok_and(|data| data.is_file());
    if !is_file(a) || !is_file(b) || fs::canonicalize(a)? == fs::canonicalize(b)? {
        return Ok(false);
    }
    let open = |path: &Path| {
        fs::File::open(path).map(BufReader::new).with_context(|| format!("cannot open {}", path.display()))
    };
    let (mut a, mut b) = (open(a)?, open(b)?);
    loop {
        let (left, right) = (a.fill_buf()?, b.fill_buf()?);
        let common = left.len().min(right.len());
        if common == 0 || left[..common] != right[..common] {
            return Ok(left.is_empty() && right.is_empty());
        }
        a.consume(common);
        b.consume(common);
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
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        // a folder cannot be read as a file: nothing half done stays behind
        fs::create_dir(&a).unwrap();
        assert!(move_by_copy(&a, &folder.path().join("c")).is_err());
        assert!(a.exists() && !folder.path().join("c").exists());
        // and what was already there is never touched
        assert!(move_by_copy(&b, &a).is_err() && a.is_dir() && b.exists());
    }

    #[test]
    fn a_read_only_file_moves_between_disks_and_stays_so() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (folder.path().join("a"), folder.path().join("b"));
        fs::write(&a, "a").unwrap();
        let mut permissions = fs::metadata(&a).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&a, permissions.clone()).unwrap();
        move_by_copy(&a, &b).unwrap();
        assert!(!a.exists() && fs::metadata(&b).unwrap().permissions() == permissions);
    }

    #[test]
    fn the_only_file_left_is_never_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let (gone, copy) = (folder.path().join("gone"), folder.path().join("copy"));
        fs::write(&copy, "x").unwrap();
        // deleted by the network disk, which then says that it is not there
        remove_source(&gone, &copy).unwrap();
        assert!(copy.exists());
        // still there: a folder is not removed as a file
        fs::create_dir(&gone).unwrap();
        assert!(remove_source(&gone, &copy).is_err());
        assert!(gone.exists() && !copy.exists());
    }

    #[test]
    fn a_file_is_not_a_copy_of_itself() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        for (name, text) in [("a", "same"), ("b", "same"), ("c", "same and more"), ("d", "")] {
            fs::write(path(name), text).unwrap();
        }
        assert!(are_copies(&path("a"), &path("b")).unwrap());
        for (a, b) in [("a", "a"), ("a", "c"), ("c", "a"), ("a", "d"), ("a", "missing")] {
            assert!(!are_copies(&path(a), &path(b)).unwrap(), "{a} {b}");
        }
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
