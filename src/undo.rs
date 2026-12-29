//! Goes back: undoes a whole run from its diary, or rebuilds the originals of any FLAC files.
use crate::audio::rebuild;
use crate::files::{self, FreeNames};
use crate::journal::{self, Entry};
use crate::parameters::WORK_FOLDER;
use crate::plan::{Control, Left, is_hidden};
use anyhow::{Context, Result, bail, ensure};
use std::fs;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

const CHANGED: &str = "it has other tags or pictures than those of its original";

/// The two ways to have the originals again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// A whole run goes back.
    Undo,
    /// Only the originals, next to their FLAC files.
    Rebuild,
}

#[derive(Debug, Clone)]
pub struct Undone {
    pub way: Way,
    pub restored: usize,
    /// Changes that can no longer be undone, because the user deleted or replaced something since; for a
    /// rebuild, the FLAC files kept although they were to be removed.
    pub gone: Vec<Left>,
    /// Worth another try.
    pub errors: Vec<Left>,
    pub cancelled: bool,
}

impl Undone {
    fn new(way: Way) -> Self {
        Self { way, restored: 0, gone: Vec::new(), errors: Vec::new(), cancelled: false }
    }
}

/// What happened to one line of the diary.
enum Step {
    Done,
    /// The change never happened, or a previous undo did its part.
    Nothing,
    Gone(String),
    /// The original is there (`back`: it has just come back), but its FLAC is not ours to delete.
    FlacKept {
        back: bool,
        flac: PathBuf,
        why: String,
    },
}

/// Undoes the last run. The diary stays open for another try when something fails.
pub fn undo(root: &Path, control: &Control) -> Result<Undone> {
    let root = files::check_root(root)?;
    let path = journal::last(&root)?.context("there is nothing to undo in this folder")?;
    let _lock = journal::lock(&root)?;
    let entries = journal::read(&path)?;
    let mut result = Undone::new(Way::Undo);
    for (index, entry) in entries.iter().rev().enumerate() {
        if control.is_cancelled() {
            result.cancelled = true;
            break;
        }
        let (Entry::Convert { from: name, .. }
        | Entry::Move { from: name, .. }
        | Entry::RemoveFolder { path: name }) = entry;
        let left = |why| Left { path: files::below(&root, name), why };
        match undo_entry(&root, entry) {
            Ok(Step::Done) => result.restored += 1,
            Ok(Step::Nothing) => {}
            Ok(Step::Gone(why)) => result.gone.push(left(why)),
            Ok(Step::FlacKept { back, flac, why }) => {
                result.restored += usize::from(back);
                result.gone.push(Left { path: flac, why });
            }
            Err(error) => {
                result.errors.push(left(format!("{error:#}")));
                // the older changes are inside this folder, under the name it had: they must wait for it
                if matches!(entry, Entry::Move { to, .. } if root.join(to).is_dir()) {
                    break;
                }
            }
        }
        (control.step)(index + 1, entries.len());
    }
    if result.errors.is_empty() && !result.cancelled {
        journal::mark_undone(&path)?;
    }
    Ok(result)
}

fn undo_entry(root: &Path, entry: &Entry) -> Result<Step> {
    match entry {
        Entry::RemoveFolder { path } => {
            let path = place(root, path)?;
            let missing = !exists(&path)?;
            fs::create_dir_all(&path)?;
            Ok(if missing { Step::Done } else { Step::Nothing })
        }
        Entry::Move { from, to } => {
            let (from, to) = (place(root, from)?, place(root, to)?);
            if exists(&to)? {
                return move_back(&to, &from).map(|()| Step::Done);
            }
            Ok(if exists(&from)? { Step::Nothing } else { Step::Gone("It is no longer there".into()) })
        }
        Entry::Convert { from, flac, kept, created } => {
            let kept = kept.as_ref().map(|kept| place(root, kept)).transpose()?;
            undo_conversion(&place(root, from)?, &place(root, flac)?, kept.as_deref(), *created)
        }
    }
}

/// The FLAC goes away only if the original is there with all its bytes: a file with the same name may be
/// another one, saved later.
fn undo_conversion(from: &Path, flac: &Path, kept: Option<&Path>, created: bool) -> Result<Step> {
    let mut step = Step::Nothing;
    let there = exists(flac)?;
    if let Some(kept) = kept
        && exists(kept)?
    {
        move_back(kept, from)?;
        step = Step::Done;
    } else if !exists(from)? {
        if !there {
            return Ok(Step::Gone("Neither the original nor its FLAC are there".into()));
        }
        // it would give a plain WAV, not the original, and then its own tags and pictures would go with it
        if created && !rebuild::origin(flac)?.is_stored {
            return Ok(Step::Gone(
                "Its original was deleted, and this FLAC was made by another program".into(),
            ));
        }
        if rebuild::is_lossy(flac)? {
            return Ok(Step::Gone("Its original was deleted, and the FLAC has a loss".into()));
        }
        write_original(flac, from)?;
        step = Step::Done;
    }
    if !created || !there {
        return Ok(step);
    }
    // in use by another program: worth another try, unlike a FLAC that is damaged or different
    fs::File::open(flac).with_context(|| format!("cannot open {}", flac.display()))?;
    let back = matches!(step, Step::Done);
    if let Err(error) = check_ours(flac, from, back) {
        let why = format!("The FLAC was kept: {error:#}");
        return Ok(Step::FlacKept { back, flac: flac.to_path_buf(), why });
    }
    fs::remove_file(flac).context("cannot delete the FLAC")?;
    Ok(step)
}

/// Before a FLAC is deleted. One with loss never gives back the bytes: it goes only if its original has just
/// come `back`.
fn check_ours(flac: &Path, original: &Path, back: bool) -> Result<()> {
    // the same audio is not enough: encoded again elsewhere, it may have new tags and pictures
    ensure!(rebuild::origin(flac)?.is_stored, "it was made by another program");
    if !(back && rebuild::is_lossy(flac)?) {
        rebuild::prove(flac, original).context("it does not give back the file next to it")?;
    }
    ensure!(rebuild::is_unchanged(flac, original)?, CHANGED);
    Ok(())
}

/// The diary may have been edited: nothing outside the folder is touched, not even through a link.
fn place(root: &Path, text: &str) -> Result<PathBuf> {
    let path = files::inside(root, text).context("the diary names a file outside the folder")?;
    let parent = path.ancestors().skip(1).find(|folder| folder.symlink_metadata().is_ok()).unwrap_or(root);
    ensure!(
        fs::canonicalize(parent)?.starts_with(fs::canonicalize(root)?),
        "the diary names a file outside the folder"
    );
    Ok(path)
}

/// A file that cannot be looked at is not a missing one; one whose name is too long cannot exist.
fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) => match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => Ok(false),
            _ => Err(error).with_context(|| format!("cannot look at {}", path.display())),
        },
    }
}

fn move_back(to: &Path, from: &Path) -> Result<()> {
    // a move between two disks, stopped just before the end, leaves two whole files
    if files::are_copies(to, from)? {
        fs::remove_file(to).with_context(|| format!("cannot delete {}", to.display()))?;
    } else {
        files::move_file(to, from)?;
    }
    remove_empty_parents(to);
    Ok(())
}

/// Clears the folders this program made to collect files; anything still in use stays.
fn remove_empty_parents(path: &Path) {
    for folder in path.ancestors().skip(1) {
        if !files::is_empty_folder(folder) || fs::remove_dir(folder).is_err() {
            return;
        }
    }
}

/// Rebuilds the original next to its final place, then gives it its name: no half-written file can be
/// taken for a good one.
fn write_original(flac: &Path, target: &Path) -> Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let (part, file) = files::new_part(target)?;
    let result = fill(flac, file).and_then(|()| files::move_file(&part, target));
    files::discard(&part, result)
}

fn fill(flac: &Path, file: fs::File) -> Result<()> {
    let mut output = BufWriter::new(file);
    rebuild::rebuild(flac, &mut output)?;
    output.flush()?;
    let file = output.into_inner().map_err(|error| anyhow::anyhow!("{}", error.error()))?;
    file.set_modified(fs::metadata(flac)?.modified()?)?;
    file.sync_all().context("cannot write the file")
}

/// FLAC files below a folder, or the file itself.
pub fn flac_files(path: &Path) -> Result<Vec<PathBuf>> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    ensure!(path.is_dir(), "{} does not exist", path.display());
    let tree = files::walk(path, &|folder| !is_hidden(folder) && files::file_name(folder) != WORK_FOLDER);
    if let Some(error) = tree.errors.first() {
        bail!("cannot read {error}");
    }
    Ok(tree.files.into_iter().filter(|path| files::extension(path) == "flac").collect())
}

/// Rebuilds the original of each FLAC beside it. The FLAC goes away only when asked, and only if it holds a
/// stored original and nothing more: a WAV cannot keep tags and pictures added elsewhere.
pub fn restore(flacs: &[PathBuf], remove_flac_files: bool, control: &Control) -> Undone {
    let mut names = FreeNames::default();
    let mut result = Undone::new(Way::Rebuild);
    for (index, flac) in flacs.iter().enumerate() {
        if control.is_cancelled() {
            result.cancelled = true;
            break;
        }
        match restore_one(flac, remove_flac_files, &mut names) {
            Ok(kept) => {
                result.restored += 1;
                result.gone.extend(kept);
            }
            Err(error) => result.errors.push(Left { path: flac.clone(), why: format!("{error:#}") }),
        }
        (control.step)(index + 1, flacs.len());
    }
    result
}

fn restore_one(flac: &Path, remove: bool, names: &mut FreeNames) -> Result<Option<Left>> {
    let origin = rebuild::origin(flac)?;
    let target = names.take(flac.with_extension(origin.extension));
    write_original(flac, &target)?;
    if !remove {
        return Ok(None);
    }
    if !origin.is_stored {
        let why = "Made by another program: its tags and pictures have no place in a WAV".into();
        return Ok(Some(Left { path: flac.to_path_buf(), why }));
    }
    rebuild::prove(flac, &target).context("the proof failed, so the FLAC was kept")?;
    if !rebuild::is_unchanged(flac, &target)? {
        return Ok(Some(Left { path: flac.to_path_buf(), why: format!("Kept: {CHANGED}") }));
    }
    fs::remove_file(flac).context("cannot delete the FLAC")?;
    Ok(None)
}
