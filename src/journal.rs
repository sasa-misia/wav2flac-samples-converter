//! The diary of what was done, written before every change so that it can always be undone.
use crate::files;
use crate::parameters::WORK_FOLDER;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, TryLockError};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Paths are relative to the folder, so the diary still works if the folder is moved elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Entry {
    Convert {
        from: String,
        flac: String,
        /// Where the original is now; `None` when it was deleted, because the FLAC gives it back.
        kept: Option<String>,
        /// `false` when the FLAC was already there and must survive the undo.
        created: bool,
    },
    Move {
        from: String,
        to: String,
    },
    RemoveFolder {
        path: String,
    },
}

pub struct Journal {
    root: PathBuf,
    pub path: PathBuf,
    file: Mutex<Lines>,
}

struct Lines {
    file: File,
    /// Length of the complete lines: what a failed write left after them is cut before the next one.
    complete: u64,
}

const UNDONE: &str = "undone";

impl Journal {
    /// Starts the diary of a new run: `run-0001.jsonl`, `run-0002.jsonl`...
    pub fn start(root: &Path) -> Result<Self> {
        let folder = root.join(WORK_FOLDER);
        fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
        let number = numbers(&folder)?.last().map_or(1, |(number, _)| number + 1);
        let path = folder.join(format!("run-{number:04}.jsonl"));
        let file = File::create_new(&path).with_context(|| format!("cannot create {}", path.display()))?;
        Ok(Self { root: root.to_path_buf(), path, file: Mutex::new(Lines { file, complete: 0 }) })
    }

    pub fn relative(&self, path: &Path) -> Result<String> {
        files::relative(&self.root, path).with_context(|| format!("unsupported name: {}", path.display()))
    }

    pub fn write(&self, entry: &Entry) -> Result<()> {
        let line = serde_json::to_string(entry)? + "\n";
        let mut lines = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        lines.add(line.as_bytes()).context("cannot write the diary")
    }
}

impl Lines {
    fn add(&mut self, line: &[u8]) -> std::io::Result<()> {
        if self.file.metadata()?.len() != self.complete {
            self.file.set_len(self.complete)?;
        }
        self.file.seek(SeekFrom::Start(self.complete))?;
        self.file.write_all(line)?;
        self.file.sync_data()?;
        self.complete += line.len() as u64;
        Ok(())
    }
}

/// Runs in order of number, the undone ones included.
fn numbers(folder: &Path) -> Result<Vec<(u32, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = files::file_name(&path);
        let digits = name.strip_prefix("run-").and_then(|rest| rest.split('.').next());
        if let Some(number) = digits.and_then(|digits| digits.parse().ok()) {
            found.push((number, path));
        }
    }
    found.sort();
    Ok(found)
}

/// Diary of the last run not undone yet. One without a whole line tells of no change, and would hide the run
/// before it.
pub fn last(root: &Path) -> Result<Option<PathBuf>> {
    let folder = root.join(WORK_FOLDER);
    if !folder.is_dir() {
        return Ok(None);
    }
    for (_, path) in numbers(&folder)?.into_iter().rev() {
        if files::extension(&path) == "jsonl" && fs::read(&path)?.contains(&b'\n') {
            return Ok(Some(path));
        }
    }
    Ok(None)
}

pub fn read(path: &Path) -> Result<Vec<Entry>> {
    // bytes and not text: a power cut can also split a character
    let content = fs::read(path)?;
    let lines: Vec<&[u8]> = content.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()).collect();
    let mut entries = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        match serde_json::from_slice(line) {
            Ok(entry) => entries.push(entry),
            // a power cut can leave the last line half written: that change had not started yet
            Err(_) if index + 1 == lines.len() && content.last() != Some(&b'\n') => {}
            Err(error) => bail!("{} is damaged at line {}: {error}", path.display(), index + 1),
        }
    }
    Ok(entries)
}

pub fn mark_undone(path: &Path) -> Result<()> {
    fs::rename(path, path.with_extension(UNDONE)).context("cannot close the diary")
}

/// Only one run at a time in a folder: the lock is released when the value is dropped, or by the
/// system if the program is interrupted.
pub fn lock(root: &Path) -> Result<File> {
    let folder = root.join(WORK_FOLDER);
    fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
    let file = File::options().create(true).truncate(false).write(true).open(folder.join("lock"));
    let file = file.with_context(|| format!("cannot open {}", folder.join("lock").display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!("another run is working on this folder"),
        Err(TryLockError::Error(error)) => Err(error).context("cannot reserve the folder for this run"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_written_line_is_cut_by_the_next_one_and_ignored_at_the_end() {
        let folder = tempfile::tempdir().unwrap();
        let journal = Journal::start(folder.path()).unwrap();
        let entry = |path: &str| Entry::RemoveFolder { path: path.into() };
        journal.write(&entry("a")).unwrap();
        // what a full disk leaves, cut inside an accented letter
        journal.file.lock().unwrap().file.write_all(b"{\"action\":\"move\",\"from\":\"Citt\xc3").unwrap();
        assert_eq!(read(&journal.path).unwrap(), [entry("a")]);
        journal.write(&entry("b")).unwrap();
        assert_eq!(read(&journal.path).unwrap(), [entry("a"), entry("b")]);
    }

    #[test]
    fn a_folder_in_use_is_told_in_plain_words() {
        let folder = tempfile::tempdir().unwrap();
        let _lock = lock(folder.path()).unwrap();
        assert_eq!(
            format!("{:#}", lock(folder.path()).unwrap_err()),
            "another run is working on this folder"
        );
    }

    #[test]
    fn a_diary_cut_at_its_first_line_does_not_hide_the_run_before() {
        let folder = tempfile::tempdir().unwrap();
        let first = Journal::start(folder.path()).unwrap();
        first.write(&Entry::RemoveFolder { path: "a".into() }).unwrap();
        let second = Journal::start(folder.path()).unwrap();
        fs::write(&second.path, "{\"action\":\"mo").unwrap();
        assert_eq!(last(folder.path()).unwrap(), Some(first.path));
    }

    #[test]
    fn a_whole_line_that_cannot_be_read_is_never_skipped() {
        let folder = tempfile::tempdir().unwrap();
        let journal = Journal::start(folder.path()).unwrap();
        fs::write(&journal.path, "{\"action\":\"unknown\"}\n").unwrap();
        assert!(read(&journal.path).unwrap_err().to_string().contains("line 1"));
    }
}
