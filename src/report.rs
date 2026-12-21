//! Report of a run, written for people: what was done, and what was left alone with the reason.
use crate::files::human_size;
use crate::plan::{Left, Plan};
use crate::run::Outcome;
use std::collections::BTreeMap;
use std::fmt::Write;

pub fn summary(outcome: &Outcome) -> Vec<String> {
    let mut lines = Vec::new();
    if outcome.cancelled {
        lines.push("Stopped before the end: what follows was completed.".into());
    }
    if outcome.converted > 0 {
        let saved = outcome.bytes_before.saturating_sub(outcome.bytes_after);
        let percent = saved as f64 / outcome.bytes_before.max(1) as f64 * 100.0;
        lines.push(format!(
            "{} files converted: {} instead of {} ({percent:.0}% saved)",
            outcome.converted,
            human_size(outcome.bytes_after),
            human_size(outcome.bytes_before),
        ));
    }
    let counts = [
        (outcome.lossy.len(), "of them with loss, as you chose: their originals are in _old_wav_keep"),
        (outcome.moved, "files moved into their folder"),
        (outcome.renamed, "names changed to plain characters"),
        (outcome.removed_folders.len(), "empty folders removed"),
        (outcome.not_smaller.len(), "files left as they were: FLAC would not be smaller"),
        (outcome.errors.len(), "errors"),
    ];
    lines
        .extend(counts.iter().filter(|(count, _)| *count > 0).map(|(count, what)| format!("{count} {what}")));
    if lines.is_empty() {
        lines.push("Nothing to do.".into());
    }
    lines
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
