//! A whole library: preview, run, undo.
mod common;
use common::{loop_chunk, tone, tone_bytes, wav};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use wav2flac::plan::{self, Control, Options, Plan};
use wav2flac::report;
use wav2flac::run::{self, Outcome};
use wav2flac::undo;

type Contents = BTreeMap<String, Vec<u8>>;

/// Path and bytes of every file, except the diary and the reports.
fn contents(root: &Path) -> Contents {
    let tree = wav2flac::files::walk(root, &|folder| folder.file_name().unwrap() != "_wav2flac");
    tree.files
        .iter()
        .map(|path| (wav2flac::files::relative(root, path).unwrap(), fs::read(path).unwrap()))
        .collect()
}

fn library() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let sample = |seed: usize| wav(1, 1, 16, &tone_bytes(5000 + seed, 2), &[loop_chunk()]);
    let loud: Vec<u8> = tone(500).iter().flat_map(|value| (*value as f32 * 3.0).to_le_bytes()).collect();
    for (path, bytes) in [
        ("Drums/Kick.wav", sample(1)),
        ("Drums/Snare.WAV", sample(2)),
        ("Drums/Città.wav", sample(3)),
        ("Drums/copy of kick.wav", sample(1)),
        ("Drums/broken.wav", b"not audio".to_vec()),
        ("Drums/float.wav", wav(3, 1, 32, &loud, &[])),
        ("Drums/Kick.wav.asd", b"cache".to_vec()),
        ("Drums/._Kick.wav", b"macos".to_vec()),
        ("Only midi/a.mid", b"MThd\0\0\0\x06".to_vec()),
        ("Presets/lead.xml", b"<EffectPreset/>".to_vec()),
        ("Presets/lead.fxp", b"CcnK\0\0\0\0FPCh\0\0\0\x01XfsX".to_vec()),
        ("Read me.pdf", b"%PDF-1.4".to_vec()),
        ("settings.xml", b"<Properties/>".to_vec()),
        ("Kontakt/Instruments/piano.nki", b"\x12\x90".to_vec()),
        ("Kontakt/Samples/C3.wav", sample(4)),
    ] {
        let path = folder.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    folder
}

fn control(cancelled: &AtomicBool) -> Control<'_> {
    Control { cancelled, step: &|_, _| {} }
}

fn preview(root: &Path, options: &Options) -> Plan {
    plan::make(root, options, &control(&AtomicBool::new(false))).unwrap()
}

fn apply(root: &Path, options: &Options) -> Outcome {
    run::run(&preview(root, options), &control(&AtomicBool::new(false))).unwrap()
}

fn undo_all(root: &Path) {
    let result = undo::undo(root, &control(&AtomicBool::new(false))).unwrap();
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn the_preview_changes_nothing() {
    let folder = library();
    let before = contents(folder.path());
    let plan = preview(folder.path(), &Options { find_duplicates: true, ..Options::default() });
    assert_eq!(plan.conversions.len(), 4);
    assert_eq!(plan.lossy.len(), 1);
    assert_eq!(plan.duplicates.len(), 1);
    assert_eq!(contents(folder.path()), before);
    assert!(!folder.path().join("_wav2flac").exists());
}

#[test]
fn a_run_tidies_up_and_keeps_what_is_doubtful() {
    let folder = library();
    let outcome = apply(folder.path(), &Options::default());
    assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
    let after = contents(folder.path());
    for path in [
        "Drums/Kick.flac",
        "_old_wav_check/Drums/Kick.wav",
        "Drums/Snare.flac",
        "_old_wav_check/Drums/Snare.WAV",
        "Drums/broken.wav",
        "Drums/float.wav",
        "_Junk/Drums/Kick.wav.asd",
        "_Junk/Drums/._Kick.wav",
        "_MIDI/Only midi/a.mid",
        "_Presets/Presets/lead.xml",
        "_Serum Banks/Presets/lead.fxp",
        "_Documentation/Read me.pdf",
        "settings.xml",
        "Kontakt/Instruments/piano.nki",
        "Kontakt/Samples/C3.wav",
    ] {
        assert!(after.contains_key(path), "{path} is missing from {:?}", after.keys());
    }
    assert!(!folder.path().join("Only midi").exists());
    let report = fs::read_to_string(outcome.report.unwrap()).unwrap();
    assert!(report.contains("float.wav") && report.contains("broken.wav"));
    // a second look finds nothing new to do
    assert!(preview(folder.path(), &Options::default()).is_empty());
}

#[test]
fn undo_gives_back_every_byte() {
    let everything = Options {
        delete_originals: true,
        lossy: true,
        ascii_names: true,
        protect_instruments: false,
        ..Options::default()
    };
    for options in [Options::default(), everything] {
        let folder = library();
        let before = contents(folder.path());
        let outcome = apply(folder.path(), &options);
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        if options.ascii_names {
            assert!(folder.path().join("Drums/Citta.flac").exists());
            assert!(
                folder.path().join("_old_wav_keep/Drums/float.wav").exists(),
                "a loss always keeps the original"
            );
        }
        undo_all(folder.path());
        assert_eq!(contents(folder.path()).keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>());
        assert!(contents(folder.path()) == before);
        assert!(undo::undo(folder.path(), &control(&AtomicBool::new(false))).is_err());
    }
}

#[test]
fn an_existing_flac_is_never_replaced() {
    let folder = library();
    let other = folder.path().join("Drums/Kick.flac");
    fs::write(&other, "something else").unwrap();
    apply(folder.path(), &Options::default());
    assert_eq!(fs::read_to_string(&other).unwrap(), "something else");
    assert!(folder.path().join("Drums/Kick (2).flac").exists());
    undo_all(folder.path());
    assert_eq!(fs::read_to_string(&other).unwrap(), "something else");
}

#[test]
fn a_stopped_run_can_be_undone() {
    let folder = library();
    let before = contents(folder.path());
    let plan = preview(folder.path(), &Options::default());
    let cancelled = AtomicBool::new(false);
    let stop = |done, _| cancelled.store(done >= 2, Ordering::Relaxed);
    let outcome = run::run(&plan, &Control { cancelled: &cancelled, step: &stop }).unwrap();
    assert!(outcome.cancelled);
    undo_all(folder.path());
    assert!(contents(folder.path()) == before);
}

#[test]
fn flacs_go_back_to_their_originals() {
    let folder = library();
    let kick = fs::read(folder.path().join("Drums/Kick.wav")).unwrap();
    apply(folder.path(), &Options { delete_originals: true, ..Options::default() });
    let flacs = undo::flac_files(&folder.path().join("Drums")).unwrap();
    let result = undo::restore(&flacs, true, &control(&AtomicBool::new(false)));
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(fs::read(folder.path().join("Drums/Kick.wav")).unwrap(), kick);
    assert!(!folder.path().join("Drums/Kick.flac").exists());
}

#[test]
fn a_tampered_diary_cannot_touch_other_folders() {
    let folder = library();
    let work = folder.path().join("_wav2flac");
    fs::create_dir(&work).unwrap();
    fs::write(
        work.join("run-0001.jsonl"),
        "{\"action\":\"move\",\"from\":\"../x\",\"to\":\"settings.xml\"}\n",
    )
    .unwrap();
    let result = undo::undo(folder.path(), &control(&AtomicBool::new(false))).unwrap();
    assert_eq!(result.errors.len(), 1);
    assert!(folder.path().join("settings.xml").exists());
}

/// A folder with the given files.
fn folder_with(files: &[(&str, Vec<u8>)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    files.iter().for_each(|(path, bytes)| put(folder.path(), path, bytes));
    folder
}

fn put(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn sample(seed: usize) -> Vec<u8> {
    wav(1, 1, 16, &tone_bytes(5000 + seed, 2), &[])
}

fn undo_once(root: &Path) -> undo::Undone {
    undo::undo(root, &control(&AtomicBool::new(false))).unwrap()
}

fn deleting() -> Options {
    Options { delete_originals: true, ..Options::default() }
}

#[test]
fn undo_never_deletes_the_only_copy() {
    // two different files with the same name, converted one after the other
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let root = folder.path();
    apply(root, &deleting());
    put(root, "Kick.wav", &sample(2));
    apply(root, &deleting());
    assert!(undo_once(root).gone.is_empty());
    let second = undo_once(root);
    assert_eq!((second.gone.len(), second.errors.len()), (1, 0));
    assert_eq!(fs::read(root.join("Kick.wav")).unwrap(), sample(2));
    let old = folder.path().join("elsewhere.flac");
    fs::rename(root.join("Kick.flac"), &old).unwrap();
    undo::restore(&[old], false, &control(&AtomicBool::new(false)));
    assert_eq!(fs::read(root.join("elsewhere.wav")).unwrap(), sample(1));
}

#[test]
fn undo_works_after_the_collected_files_are_deleted() {
    let folder = folder_with(&[("D/Kick.wav", sample(1)), ("D/x.asd", b"cache".to_vec())]);
    let root = folder.path();
    apply(root, &Options::default());
    fs::remove_dir_all(root.join("_Junk")).unwrap();
    fs::remove_dir_all(root.join("_old_wav_check")).unwrap();
    let result = undo_once(root);
    assert_eq!((result.restored, result.gone.len(), result.errors.len()), (1, 1, 0));
    assert_eq!(contents(root), Contents::from([("D/Kick.wav".into(), sample(1))]));
}

#[test]
fn undo_leaves_the_files_of_the_user_alone() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    apply(folder.path(), &deleting());
    put(folder.path(), "w2f.part", b"mine");
    undo_all(folder.path());
    assert_eq!(fs::read(folder.path().join("w2f.part")).unwrap(), b"mine");
    assert_eq!(fs::read(folder.path().join("Kick.wav")).unwrap(), sample(1));
}

#[test]
fn a_run_on_the_folder_above_leaves_the_safety_copies_alone() {
    let folder = folder_with(&[("Pack/Kick.wav", sample(1)), ("Pack/x.asd", b"cache".to_vec())]);
    let (root, pack) = (folder.path(), folder.path().join("Pack"));
    apply(&pack, &Options::default());
    let after = contents(root);
    apply(root, &deleting());
    assert_eq!(contents(root), after);
    undo_all(&pack);
    assert_eq!(fs::read(pack.join("Kick.wav")).unwrap(), sample(1));
}

#[test]
fn a_file_that_cannot_be_written_does_not_hide_the_others() {
    // one letter more than a name can have, once ".flac" replaces ".wav"
    let long = format!("{}.wav", "a".repeat(251));
    let folder = folder_with(&[(&long, sample(1)), ("b.wav", sample(2))]);
    let outcome = apply(folder.path(), &Options::default());
    assert_eq!((outcome.converted, outcome.errors.len()), (1, 1), "{:?}", outcome.errors);
    assert!(folder.path().join(long).exists());
    assert!(outcome.report.is_some());
}

#[test]
fn the_preview_tells_every_rename_and_every_empty_folder() {
    let folder = folder_with(&[("D/è.wav", sample(1)), ("D/ù.mid", b"MThd".to_vec())]);
    let root = folder.path();
    fs::create_dir_all(root.join("Empty/Inside")).unwrap();
    apply(root, &Options::default());
    assert!(!root.join("Empty").exists());
    fs::create_dir_all(root.join("Empty/Inside")).unwrap();
    let plan = preview(root, &Options { ascii_names: true, ..Options::default() });
    assert_eq!((plan.renames, plan.empty_folders.len()), (1, 2));
    let outcome = run::run(&plan, &control(&AtomicBool::new(false))).unwrap();
    assert_eq!((outcome.renamed, outcome.removed_folders.len()), (1, 2));
    assert!(root.join("_old_wav_check/D/è.wav").exists());
}

#[test]
fn an_original_with_the_longest_name_comes_back() {
    // "….flac" is as long as a name can be: nothing longer can be written on the way back
    let long = format!("{}.wav", "a".repeat(250));
    let folder = folder_with(&[(&long, sample(1))]);
    let root = folder.path();
    apply(root, &deleting());
    let flacs = undo::flac_files(root).unwrap();
    let rebuilt = undo::restore(&flacs, false, &control(&AtomicBool::new(false)));
    assert!(rebuilt.errors.is_empty(), "{:?}", rebuilt.errors);
    fs::remove_file(root.join(&long)).unwrap();
    undo_all(root);
    assert_eq!(contents(root), Contents::from([(long, sample(1))]));
}

#[test]
fn undo_skips_the_runs_that_changed_nothing() {
    // too short to get smaller, so it is planned at every run and never converted
    let folder = folder_with(&[("Kick.wav", sample(1)), ("tick.wav", wav(1, 1, 16, &[1, 2, 3, 4], &[]))]);
    let root = folder.path();
    apply(root, &Options::default());
    let second = apply(root, &Options::default());
    assert_eq!((second.converted, second.not_smaller.len()), (0, 1));
    assert_eq!(undo_once(root).restored, 1);
    assert!(root.join("Kick.wav").exists());
}

#[test]
fn a_missing_folder_and_a_file_are_told_apart() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let message = |name: &str| {
        let stop = AtomicBool::new(false);
        plan::make(&folder.path().join(name), &Options::default(), &control(&stop)).unwrap_err().to_string()
    };
    assert!(message("nothing").ends_with("does not exist"));
    assert!(message("Kick.wav").ends_with("is not a folder"));
}

#[test]
fn a_stopped_way_back_says_so_and_can_be_finished() {
    let folder = folder_with(&[("a.wav", sample(1)), ("b.wav", sample(2)), ("c.wav", sample(3))]);
    let root = folder.path();
    apply(root, &deleting());
    let cancelled = AtomicBool::new(false);
    let stop = |done, _| cancelled.store(done == 1, Ordering::Relaxed);
    let flacs = undo::flac_files(root).unwrap();
    let rebuilt = undo::restore(&flacs, false, &Control { cancelled: &cancelled, step: &stop });
    assert_eq!(report::way_back(&rebuilt).0, ["Stopped before the end.", "1 original rebuilt"]);
    fs::remove_file(root.join("a.wav")).unwrap();
    cancelled.store(false, Ordering::Relaxed);
    let undone = undo::undo(root, &Control { cancelled: &cancelled, step: &stop }).unwrap();
    assert_eq!(
        report::way_back(&undone).0,
        ["Stopped before the end: undo again to finish.", "1 change undone"]
    );
    undo_all(root);
    assert_eq!(contents(root).keys().collect::<Vec<_>>(), ["a.wav", "b.wav", "c.wav"]);
}

#[test]
fn a_rebuild_without_flac_files_says_so() {
    let nothing = undo::restore(&[], false, &control(&AtomicBool::new(false)));
    assert_eq!(report::way_back(&nothing).0, ["No FLAC files to rebuild from."]);
}
