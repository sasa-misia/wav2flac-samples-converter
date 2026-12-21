//! Decides what to do with every file, without touching anything: the preview is the plan itself.
use crate::audio::encode::{self, Fit};
use crate::audio::source;
use crate::classify::{self, Kind};
use crate::files::{self, FreeNames};
use crate::parameters::{
    ARCHIVES_FOLDER, BANKS, DOCUMENTS_FOLDER, JUNK_FOLDER, LOSSY_ORIGINALS_FOLDER, MIDI_FOLDER,
    ORIGINALS_FOLDER, OWN_FOLDERS, WORK_FOLDER,
};
use crate::protect;
use anyhow::Result;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What the user can choose. The defaults never lose anything.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // independent switches, one per checkbox
pub struct Options {
    pub convert: bool,
    /// Delete the originals after the proof, instead of collecting them in a folder.
    pub delete_originals: bool,
    pub move_midi: bool,
    pub move_presets: bool,
    pub move_documents: bool,
    pub move_archives: bool,
    pub move_junk: bool,
    /// Leave alone the samples that an instrument or a project opens by name.
    pub protect_instruments: bool,
    /// Leave files with loop points as they are.
    pub leave_loops: bool,
    /// Convert also the files that FLAC can hold only by rounding.
    pub lossy: bool,
    pub ascii_names: bool,
    pub find_duplicates: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            convert: true,
            delete_originals: false,
            move_midi: true,
            move_presets: true,
            move_documents: true,
            move_archives: true,
            move_junk: true,
            protect_instruments: true,
            leave_loops: false,
            lossy: false,
            ascii_names: false,
            find_duplicates: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Conversion {
    pub source: PathBuf,
    pub fit: Fit,
    pub size: u64,
    pub has_loops: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A file that stays as it is, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: PathBuf,
    pub why: String,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub root: PathBuf,
    pub options: Options,
    pub conversions: Vec<Conversion>,
    pub moves: Vec<Move>,
    pub left: Vec<Left>,
    /// Files that FLAC can hold only by rounding, left out because the user did not ask for them.
    pub lossy: Vec<Left>,
    /// Files and folders whose name has accents, or characters that Windows forbids.
    pub renames: usize,
    /// Folders without any file, removed at the end.
    pub empty_folders: Vec<PathBuf>,
    pub duplicates: Vec<Vec<PathBuf>>,
    pub warnings: Vec<String>,
}

impl Plan {
    pub fn audio_size(&self) -> u64 {
        self.conversions.iter().map(|conversion| conversion.size).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.conversions.is_empty()
            && self.moves.is_empty()
            && self.renames == 0
            && self.empty_folders.is_empty()
    }
}

/// How a long operation talks with whoever started it.
pub struct Control<'a> {
    pub cancelled: &'a AtomicBool,
    /// (done, total)
    pub step: &'a (dyn Fn(usize, usize) + Sync),
}

impl Control<'_> {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Decision for one file.
enum Choice {
    Convert(Conversion),
    Move(&'static str),
    Leave(String),
    Lossy(String),
    /// Nothing to say: already FLAC, or a kind the user chose to leave.
    Silent,
}

pub fn make(root: &Path, options: &Options, control: &Control) -> Result<Plan> {
    let root = files::check_root(root)?;
    let tree = files::walk(&root, &|folder| is_to_sort(&root, folder));
    let done = AtomicUsize::new(0);
    let kinds: Vec<Kind> = tree.files.par_iter().map(|path| classify::classify(path)).collect();
    let protection = if options.protect_instruments {
        protect::find(&root, &tree.files, &kinds)
    } else {
        protect::Protection::default()
    };
    let choices: Vec<Choice> = tree
        .files
        .par_iter()
        .zip(&kinds)
        .map(|(path, kind)| {
            if control.is_cancelled() {
                return Choice::Silent;
            }
            let choice = match protection.covers(path) {
                true if matches!(kind, Kind::Audio(_)) => {
                    Choice::Leave("Used by an instrument or a project next to it".into())
                }
                true => Choice::Silent,
                false => choose(path, kind, options),
            };
            (control.step)(done.fetch_add(1, Ordering::Relaxed) + 1, tree.files.len());
            choice
        })
        .collect();
    anyhow::ensure!(!control.is_cancelled(), "Stopped: nothing was changed");

    let mut plan = Plan { root, options: options.clone(), ..Plan::default() };
    plan.warnings.clone_from(&protection.warnings);
    plan.warnings.extend(tree.errors.iter().map(|error| format!("Folder not read: {error}")));
    let mut names = FreeNames::default();
    for (path, choice) in tree.files.iter().zip(choices) {
        match choice {
            Choice::Convert(conversion) => plan.conversions.push(conversion),
            Choice::Move(folder) => {
                let to = names.take(collected(&plan.root, folder, path));
                plan.moves.push(Move { from: path.clone(), to });
            }
            Choice::Leave(why) => plan.left.push(Left { path: path.clone(), why }),
            Choice::Lossy(why) => plan.lossy.push(Left { path: path.clone(), why }),
            Choice::Silent => {}
        }
    }
    plan.empty_folders = empty_folders(&tree.folders, &protection);
    if options.ascii_names {
        let moved: HashSet<&Path> = plan.moves.iter().map(|moved| moved.from.as_path()).collect();
        let all = tree.files.iter().chain(&tree.folders);
        plan.renames = all
            .filter(|path| protection.allows_rename(path) && !files::is_plain_name(&files::file_name(path)))
            .filter(|path| !moved.contains(path.as_path()) && !plan.empty_folders.contains(path))
            .count();
    }
    if options.find_duplicates {
        let audio: Vec<PathBuf> = tree
            .files
            .iter()
            .zip(&kinds)
            .filter(|(_, kind)| matches!(kind, Kind::Audio(_) | Kind::OtherAudio(_)))
            .map(|(path, _)| path.clone())
            .collect();
        plan.duplicates = crate::duplicates::find(&audio, control)?;
    }
    Ok(plan)
}

fn choose(path: &Path, kind: &Kind, options: &Options) -> Choice {
    match kind {
        Kind::Audio(_) if options.convert => examine(path, options),
        Kind::Midi if options.move_midi => Choice::Move(MIDI_FOLDER),
        Kind::Preset(folder) if options.move_presets => Choice::Move(folder),
        Kind::Document if options.move_documents => Choice::Move(DOCUMENTS_FOLDER),
        Kind::Archive if options.move_archives => Choice::Move(ARCHIVES_FOLDER),
        Kind::Junk(_) if options.move_junk => Choice::Move(JUNK_FOLDER),
        Kind::Reference => match bank_of(path) {
            Some(folder) if !options.protect_instruments && options.move_presets => Choice::Move(folder),
            _ => Choice::Leave("Instrument or project that opens samples by name".into()),
        },
        Kind::Unsure(why) => Choice::Leave(why.clone()),
        _ => Choice::Silent,
    }
}

fn bank_of(path: &Path) -> Option<&'static str> {
    let extension = files::extension(path);
    BANKS.iter().find(|(_, extensions)| extensions.contains(&extension.as_str())).map(|(folder, _)| *folder)
}

fn examine(path: &Path, options: &Options) -> Choice {
    let source = match source::read(path) {
        Ok(source) => source,
        Err(refusal) => return Choice::Leave(refusal.to_string()),
    };
    if source.has_loops && options.leave_loops {
        return Choice::Leave("Has loop points".into());
    }
    let size = path.metadata().map(|data| data.len()).unwrap_or(source.data_length);
    match encode::fit(path, &source) {
        Err(error) => Choice::Leave(format!("Damaged file: {error:#}")),
        Ok(Fit::Rounded { why, .. }) if !options.lossy => Choice::Lossy(why),
        Ok(fit) => {
            Choice::Convert(Conversion { source: path.to_path_buf(), fit, size, has_loops: source.has_loops })
        }
    }
}

/// `root/folder/` followed by the path the file has now, so that nothing gets mixed up.
pub fn collected(root: &Path, folder: &str, path: &Path) -> PathBuf {
    root.join(folder).join(path.strip_prefix(root).unwrap_or(path))
}

/// `false` for the folders of the system, and for those made by this program: also the ones of a run on
/// a folder inside this one, or its safety copies would be converted and deleted.
pub fn is_to_sort(root: &Path, folder: &Path) -> bool {
    let name = files::file_name(folder);
    let always = [WORK_FOLDER, ORIGINALS_FOLDER, LOSSY_ORIGINALS_FOLDER].contains(&name.as_str());
    let is_own = OWN_FOLDERS.contains(&name.as_str())
        && folder.parent().is_some_and(|parent| parent == root || parent.join(WORK_FOLDER).is_dir());
    !always && !is_own && !is_hidden(folder)
}

/// Folders that hold nothing but empty folders, the deepest first.
fn empty_folders(folders: &[PathBuf], protection: &protect::Protection) -> Vec<PathBuf> {
    let mut empty = HashSet::new();
    let mut found = Vec::new();
    for folder in folders.iter().rev().filter(|folder| !protection.covers(folder)) {
        let holds_nothing = std::fs::read_dir(folder).is_ok_and(|mut entries| {
            entries.all(|entry| entry.is_ok_and(|entry| empty.contains(&entry.path())))
        });
        if holds_nothing {
            empty.insert(folder.clone());
            found.push(folder.clone());
        }
    }
    found
}

/// Folders of the system and of other programs (`.git`, `.Trashes`, `$RECYCLE.BIN`).
pub fn is_hidden(folder: &Path) -> bool {
    let name = files::file_name(folder);
    name.starts_with(['.', '$']) || name == "System Volume Information"
}
