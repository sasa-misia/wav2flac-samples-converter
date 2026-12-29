//! Report of a run, written for people: what was done, and what was left alone with the reason.
use crate::files::human_size;
use crate::plan::{Left, Plan};
use crate::run::Outcome;
use crate::undo::{Undone, Way};
use std::collections::BTreeMap;
use std::fmt::Write;

/// "1 file", "2 files": the number with the words that suit it.
pub fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

pub fn summary(outcome: &Outcome) -> Vec<String> {
    let mut lines = Vec::new();
    if outcome.cancelled {
        lines.push("Stopped before the end: what follows was completed.".into());
    }
    if outcome.converted > 0 {
        let saved = outcome.bytes_before.saturating_sub(outcome.bytes_after);
        let percent = saved as f64 / outcome.bytes_before.max(1) as f64 * 100.0;
        lines.push(format!(
            "{}: {} instead of {} ({percent:.0}% saved)",
            counted(outcome.converted, "file converted", "files converted"),
            human_size(outcome.bytes_after),
            human_size(outcome.bytes_before),
        ));
    }
    let with_loss = "of them with loss, as you chose: their originals are in _old_wav_keep";
    let counts = [
        (outcome.lossy.len(), with_loss, with_loss),
        (outcome.moved, "file moved into its folder", "files moved into their folders"),
        (outcome.renamed, "name changed to plain characters", "names changed to plain characters"),
        (outcome.removed_folders.len(), "empty folder removed", "empty folders removed"),
        (
            outcome.not_smaller.len(),
            "file left as it was: FLAC would not be smaller",
            "files left as they were: FLAC would not be smaller",
        ),
        (outcome.errors.len(), "error", "errors"),
    ];
    let present = counts.into_iter().filter(|(count, ..)| *count > 0);
    lines.extend(present.map(|(count, one, many)| counted(count, one, many)));
    if lines.is_empty() {
        lines.push("Nothing to do.".into());
    }
    lines
}

/// What an undo or a rebuild has to say.
pub struct WayBack {
    pub lines: Vec<String>,
    /// Titles of the two lists of files.
    pub gone: &'static str,
    pub errors: &'static str,
}

pub fn way_back(undone: &Undone) -> WayBack {
    let nothing =
        !undone.cancelled && undone.restored == 0 && undone.gone.is_empty() && undone.errors.is_empty();
    let (stopped, done, gone, errors) = match undone.way {
        Way::Undo => (
            "Stopped before the end: undo again to finish.",
            if nothing {
                "Nothing to put back.".into()
            } else {
                counted(undone.restored, "change undone", "changes undone")
            },
            "Not put back",
            "Errors: solve them and undo again",
        ),
        Way::Rebuild => (
            "Stopped before the end.",
            if nothing {
                "No FLAC files to rebuild from.".into()
            } else {
                counted(undone.restored, "original rebuilt", "originals rebuilt")
            },
            "FLAC files kept",
            "Errors: these were not rebuilt",
        ),
    };
    let lines = if undone.cancelled { vec![stopped.into(), done] } else { vec![done] };
    WayBack { lines, gone, errors }
}

pub fn text(plan: &Plan, outcome: &Outcome) -> String {
    let mut text =
        format!("wav2flac report for {}\n\n{}\n", plan.root.display(), summary(outcome).join("\n"));
    section(&mut text, "ERRORS", &outcome.errors);
    let warnings: String = plan.warnings.iter().map(|warning| format!("  {warning}\n")).collect();
    if !warnings.is_empty() {
        // writing to a String cannot fail
        let _ = write!(text, "\nWARNINGS\n{warnings}");
    }
    let not_smaller: Vec<Left> = outcome
        .not_smaller
        .iter()
        .map(|path| Left { path: path.clone(), why: "FLAC would not be smaller".into() })
        .collect();
    let lossy: Vec<Left> = outcome
        .lossy
        .iter()
        .map(|path| Left { path: path.clone(), why: "The FLAC cannot give back the original".into() })
        .collect();
    section(&mut text, "CONVERTED WITH LOSS (do not delete _old_wav_keep: the originals are there)", &lossy);
    section(&mut text, "FIT INTO FLAC ONLY WITH LOSS (left as they are)", &plan.lossy);
    section(&mut text, "LEFT AS THEY ARE", &[plan.left.as_slice(), &not_smaller].concat());
    if !outcome.removed_folders.is_empty() {
        text.push_str("\nEMPTY FOLDERS REMOVED\n");
        outcome.removed_folders.iter().for_each(|path| text.push_str(&format!("  {}\n", path.display())));
    }
    if !plan.duplicates.is_empty() {
        text.push_str("\nIDENTICAL FILES (one group per paragraph, paths before this run)\n");
        for group in &plan.duplicates {
            group.iter().for_each(|path| text.push_str(&format!("  {}\n", path.display())));
            text.push('\n');
        }
    }
    text
}

/// One paragraph per reason.
pub fn grouped(files: &[Left]) -> BTreeMap<&str, Vec<&Left>> {
    let mut groups: BTreeMap<&str, Vec<&Left>> = BTreeMap::new();
    files.iter().for_each(|left| groups.entry(&left.why).or_default().push(left));
    groups
}

fn section(text: &mut String, title: &str, files: &[Left]) {
    if files.is_empty() {
        return;
    }
    text.push_str(&format!("\n{title}\n"));
    for (why, files) in grouped(files) {
        text.push_str(&format!("  {why}: {}\n", files.len()));
        files.iter().for_each(|left| text.push_str(&format!("    {}\n", left.path.display())));
    }
}
