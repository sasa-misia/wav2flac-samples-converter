//! Carries out a plan. Every original is put away only after its FLAC has given back all its bytes.
use crate::audio::encode::{self, Fit};
use crate::audio::{rebuild, source};
use crate::files::{self, FreeNames};
use crate::journal::{self, Entry, Journal};
use crate::parameters::{FREE_SPACE_MARGIN_BYTES, LOSSY_ORIGINALS_FOLDER, ORIGINALS_FOLDER, WORK_FOLDER};
use crate::plan::{Control, Conversion, Left, Move, Plan, collected, is_to_sort};
use crate::{protect, report};
use anyhow::{Context, Result, anyhow, ensure};
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub converted: usize,
    /// Converted with loss, as chosen: their originals are in a folder of their own.
    pub lossy: Vec<PathBuf>,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub moved: usize,
    pub renamed: usize,
    pub removed_folders: Vec<PathBuf>,
    /// Left as they were, although planned: FLAC would not have saved space.
    pub not_smaller: Vec<PathBuf>,
    pub errors: Vec<Left>,
    pub cancelled: bool,
    /// `None` when it could not be written.
    pub report: Option<PathBuf>,
}

struct Run<'a> {
    plan: &'a Plan,
    journal: Journal,
    names: Mutex<FreeNames>,
    outcome: Mutex<Outcome>,
    parts: PathBuf,
}

pub fn run(plan: &Plan, control: &Control) -> Result<Outcome> {
    let _lock = journal::lock(&plan.root)?;
    let parts = plan.root.join(WORK_FOLDER).join("parts");
    if parts.exists() {
        // unfinished files of an interrupted run
        fs::remove_dir_all(&parts).with_context(|| format!("cannot empty {}", parts.display()))?;
    }
    fs::create_dir_all(&parts)?;
    let run = Run {
        plan,
        journal: Journal::start(&plan.root)?,
        names: Mutex::default(),
        outcome: Mutex::default(),
        parts,
    };
    run.everything(control);
    // from here on the files are done: what goes wrong is told together with the result, not instead of it
    run.note(&run.parts, fs::remove_dir_all(&run.parts).context("cannot remove the temporary folder"));
    let mut outcome = run.outcome.into_inner().unwrap_or_else(PoisonError::into_inner);
    outcome.cancelled = control.is_cancelled();
    let report = run.journal.path.with_extension("txt");
    match fs::write(&report, report::text(plan, &outcome)) {
        Ok(()) => outcome.report = Some(report),
        Err(error) => {
            outcome.errors.push(Left { path: report, why: format!("cannot write the report: {error}") });
        }
    }
    Ok(outcome)
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Run<'_> {
    fn everything(&self, control: &Control) {
        let total = self.plan.conversions.len() + self.plan.moves.len();
        let done = AtomicUsize::new(0);
        let step = || (control.step)(done.fetch_add(1, Ordering::Relaxed) + 1, total);
        self.plan.conversions.par_iter().enumerate().for_each(|(index, conversion)| {
            if !control.is_cancelled() {
                self.note(&conversion.source, self.convert(index, conversion));
                step();
            }
        });
        for Move { from, to } in &self.plan.moves {
            if control.is_cancelled() {
                return;
            }
            if self.note(from, self.relocate(from, to.clone())) {
                locked(&self.outcome).moved += 1;
            }
            step();
        }
        if !control.is_cancelled() {
            self.remove_empty_folders();
            if self.plan.options.ascii_names {
                self.rename_to_ascii();
            }
        }
    }

    /// Keeps the error with its file and says whether all went well.
    fn note(&self, path: &Path, result: Result<()>) -> bool {
        let succeeded = result.is_ok();
        if let Err(error) = result {
            locked(&self.outcome).errors.push(Left { path: path.to_path_buf(), why: format!("{error:#}") });
        }
        succeeded
    }

    fn convert(&self, index: usize, conversion: &Conversion) -> Result<()> {
        let original = &conversion.source;
        let lossy = matches!(conversion.fit, Fit::Rounded { .. });
        let wanted = original.with_extension("flac");
        if !lossy && wanted.is_file() && rebuild::prove(&wanted, original).is_ok() {
            return self.finish(conversion, &wanted, None);
        }
        let free = fs4::available_space(&self.plan.root).context("cannot read the free space")?;
        ensure!(
            free > FREE_SPACE_MARGIN_BYTES + conversion.size * rayon::current_num_threads() as u64,
            "not enough free space on the disk"
        );
        let part = self.parts.join(format!("{index}.flac"));
        let made = self.make(conversion, &part, lossy);
        let is_smaller = made.as_ref().is_ok_and(|size| *size < conversion.size);
        if !is_smaller {
            if part.exists() {
                fs::remove_file(&part)?;
            }
            made?;
            locked(&self.outcome).not_smaller.push(original.clone());
            return Ok(());
        }
        let flac = locked(&self.names).take(wanted);
        let result = self.finish(conversion, &flac, Some(&part));
        if part.exists() {
            fs::remove_file(&part)?;
        }
        result
    }

    /// Writes the FLAC, proves it and returns its size.
    fn make(&self, conversion: &Conversion, part: &Path, lossy: bool) -> Result<u64> {
        let original = &conversion.source;
        let source = source::read(original).map_err(|refusal| anyhow!("{refusal}"))?;
        encode::to_flac(original, &source, &conversion.fit, part)?;
        if !lossy {
            rebuild::prove(part, original).context("the proof failed, so the original was not touched")?;
        }
        let modified = fs::metadata(original)?.modified()?;
        let file = fs::File::options().write(true).open(part)?;
        file.set_modified(modified)?;
        // the original goes away next: the FLAC must be on the disk and not only in memory
        file.sync_all()?;
        Ok(file.metadata()?.len())
    }

    /// Gives the new FLAC (`part`) its place and puts the original away. A conversion with loss always
    /// keeps it.
    fn finish(&self, conversion: &Conversion, flac: &Path, part: Option<&Path>) -> Result<()> {
        let original = &conversion.source;
        let lossy = matches!(conversion.fit, Fit::Rounded { .. });
        let delete = self.plan.options.delete_originals && !lossy;
        let folder = if lossy { LOSSY_ORIGINALS_FOLDER } else { ORIGINALS_FOLDER };
        let kept = (!delete).then(|| locked(&self.names).take(collected(&self.plan.root, folder, original)));
        self.journal.write(&Entry::Convert {
            from: self.journal.relative(original)?,
            flac: self.journal.relative(flac)?,
            kept: kept.as_deref().map(|path| self.journal.relative(path)).transpose()?,
            created: part.is_some(),
        })?;
        if let Some(part) = part {
            files::move_file(part, flac)?;
        }
        match &kept {
            Some(kept) => files::move_file(original, kept)?,
            None => fs::remove_file(original).context("cannot delete the original")?,
        }
        let mut outcome = locked(&self.outcome);
        outcome.converted += 1;
        if lossy {
            outcome.lossy.push(original.clone());
        }
        outcome.bytes_before += conversion.size;
        outcome.bytes_after += fs::metadata(flac)?.len();
        Ok(())
    }

    fn relocate(&self, from: &Path, wanted: PathBuf) -> Result<()> {
        let to = locked(&self.names).take(wanted);
        self.journal
            .write(&Entry::Move { from: self.journal.relative(from)?, to: self.journal.relative(&to)? })?;
        files::move_file(from, &to)
    }

    fn tree(&self) -> files::Tree {
        files::walk(&self.plan.root, &|folder| is_to_sort(&self.plan.root, folder))
    }

    /// Those of the preview, and those emptied by collecting their files.
    fn remove_empty_folders(&self) {
        let above = |moved: &'_ Move| -> Vec<PathBuf> {
            moved.from.ancestors().skip(1).map(Path::to_path_buf).collect()
        };
        let mut candidates: HashSet<PathBuf> = self.plan.moves.iter().flat_map(above).collect();
        candidates.extend(self.plan.empty_folders.iter().cloned());
        // the deepest first: a folder that held only empty folders is empty too
        for folder in self.tree().folders.iter().rev().filter(|folder| candidates.contains(*folder)) {
            let is_empty = fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none());
            if is_empty && self.note(folder, self.remove_folder(folder)) {
                locked(&self.outcome).removed_folders.push(folder.clone());
            }
        }
    }

    fn remove_folder(&self, folder: &Path) -> Result<()> {
        self.journal.write(&Entry::RemoveFolder { path: self.journal.relative(folder)? })?;
        fs::remove_dir(folder).context("cannot remove the empty folder")
    }

    /// Last, because it changes the paths everything else relies on.
    fn rename_to_ascii(&self) {
        let tree = self.tree();
        let kinds: Vec<_> = tree.files.par_iter().map(|path| crate::classify::classify(path)).collect();
        let protection = if self.plan.options.protect_instruments {
            protect::find(&self.plan.root, &tree.files, &kinds)
        } else {
            protect::Protection::default()
        };
        for path in tree.files.iter().chain(tree.folders.iter().rev()) {
            let name = files::file_name(path);
            if files::is_plain_name(&name) || !protection.allows_rename(path) {
                continue;
            }
            if self.note(path, self.relocate(path, path.with_file_name(files::ascii_name(&name)))) {
                locked(&self.outcome).renamed += 1;
            }
        }
    }
}
