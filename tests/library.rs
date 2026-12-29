//! A whole library: preview, run, undo.
mod common;
use common::{loop_chunk, tone, tone_bytes, wav, wav_chunk};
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
    put(folder.path(), "w2f1.part", b"mine");
    undo_all(folder.path());
    assert_eq!(fs::read(folder.path().join("w2f1.part")).unwrap(), b"mine");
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
    assert_eq!(report::way_back(&rebuilt).lines, ["Stopped before the end.", "1 original rebuilt"]);
    fs::remove_file(root.join("a.wav")).unwrap();
    cancelled.store(false, Ordering::Relaxed);
    let undone = undo::undo(root, &Control { cancelled: &cancelled, step: &stop }).unwrap();
    assert_eq!(
        report::way_back(&undone).lines,
        ["Stopped before the end: undo again to finish.", "1 change undone"]
    );
    undo_all(root);
    assert_eq!(contents(root).keys().collect::<Vec<_>>(), ["a.wav", "b.wav", "c.wav"]);
}

#[test]
fn a_rebuild_without_flac_files_says_so() {
    let nothing = undo::restore(&[], false, &control(&AtomicBool::new(false)));
    assert_eq!(report::way_back(&nothing).lines, ["No FLAC files to rebuild from."]);
}

/// A FLAC of another program: the audio of `flac` without what this one adds.
fn made_elsewhere(flac: &Path, seed: usize) {
    use flac_codec::encode::{FlacSampleWriter, Options};
    let numbers: Vec<i32> = tone(4000 + seed).iter().map(|value| (value * 32767.0) as i32).collect();
    let options = Options::best().tag("COMMENT", "mine");
    let file = std::io::BufWriter::new(fs::File::create(flac).unwrap());
    let mut writer =
        FlacSampleWriter::new(file, options, 44_100, 16u32, 1, Some(numbers.len() as u64)).unwrap();
    writer.write(&numbers).unwrap();
    writer.finalize().unwrap();
}

#[test]
fn undo_never_deletes_a_flac_made_elsewhere() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let root = folder.path();
    apply(root, &deleting());
    made_elsewhere(&root.join("Kick.flac"), 7);
    let mine = fs::read(root.join("Kick.flac")).unwrap();
    let undone = undo_once(root);
    assert_eq!((undone.restored, undone.gone.len()), (0, 1));
    assert_eq!(contents(root), Contents::from([("Kick.flac".into(), mine)]));
}

#[test]
fn a_flac_kept_by_a_rebuild_is_listed() {
    let folder = tempfile::tempdir().unwrap();
    let flac = folder.path().join("Kick.flac");
    made_elsewhere(&flac, 7);
    let result = undo::restore(std::slice::from_ref(&flac), true, &control(&AtomicBool::new(false)));
    assert!(flac.exists() && folder.path().join("Kick.wav").exists());
    assert_eq!((result.restored, result.gone.len(), result.errors.len()), (1, 1, 0));
}

#[test]
fn undo_tells_why_a_flac_was_kept() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let root = folder.path();
    apply(root, &Options::default());
    let flac = root.join("Kick.flac");
    let mut bytes = fs::read(&flac).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x55;
    fs::write(&flac, bytes).unwrap();
    let undone = undo_once(root);
    assert_eq!(fs::read(root.join("Kick.wav")).unwrap(), sample(1));
    assert!(flac.exists() && undone.gone[0].why.contains("damaged"), "{:?}", undone.gone);
}

#[test]
fn undo_goes_on_after_a_name_too_long_to_exist() {
    let folder = folder_with(&[("b.wav", sample(2))]);
    let root = folder.path();
    apply(root, &Options::default());
    // the conversion fails, but its line is already in the diary
    let long = format!("{}.wav", "a".repeat(251));
    put(root, &long, &sample(1));
    apply(root, &Options::default());
    // the older run can be reached
    undo_all(root);
    undo_all(root);
    assert_eq!(contents(root), Contents::from([(long, sample(1)), ("b.wav".into(), sample(2))]));
}

#[test]
fn undo_keeps_the_same_audio_encoded_again_elsewhere() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let root = folder.path();
    apply(root, &Options::default());
    // a plain WAV can be rebuilt also from a FLAC of others: that does not make it ours
    made_elsewhere(&root.join("Kick.flac"), 1001);
    let undone = undo_once(root);
    assert_eq!((undone.restored, undone.gone.len()), (1, 1), "{:?}", undone.gone);
    assert_eq!(undone.gone[0].path, root.join("Kick.flac"));
    assert!(root.join("Kick.flac").exists());
    assert_eq!(fs::read(root.join("Kick.wav")).unwrap(), sample(1));
}

#[test]
fn undo_finishes_a_move_stopped_with_two_whole_files() {
    let files = [("D/Kick.wav", sample(1)), ("D/x.asd", b"cache".to_vec()), ("D/y.asd", b"cache".to_vec())];
    let folder = folder_with(&files);
    let root = folder.path();
    apply(root, &Options::default());
    put(root, "D/x.asd", b"cache");
    put(root, "D/y.asd", b"other");
    let undone = undo_once(root);
    assert_eq!(undone.errors.len(), 1, "only the different one is left to the user: {:?}", undone.errors);
    let left: Vec<String> = contents(root).into_keys().filter(|path| path.ends_with(".asd")).collect();
    assert_eq!(left.len(), 3, "{left:?}");
    assert_eq!(fs::read(root.join("D/y.asd")).unwrap(), b"other");
}

/// Makes a file impossible to open for as long as the result lives.
#[cfg(windows)]
fn blocked(path: &Path) -> impl Drop + use<> {
    use std::os::windows::fs::OpenOptionsExt;
    struct Lock(#[allow(dead_code)] fs::File);
    impl Drop for Lock {
        fn drop(&mut self) {}
    }
    Lock(fs::File::options().read(true).share_mode(0).open(path).unwrap())
}

#[cfg(unix)]
fn blocked(path: &Path) -> impl Drop + use<> {
    struct Aside(std::path::PathBuf);
    impl Drop for Aside {
        fn drop(&mut self) {
            fs::rename(self.0.with_extension("aside"), &self.0).unwrap();
        }
    }
    // a link to itself is there, but cannot be opened, not even by an administrator
    fs::rename(path, path.with_extension("aside")).unwrap();
    std::os::unix::fs::symlink(path, path).unwrap();
    Aside(path.to_path_buf())
}

#[test]
fn undo_can_be_repeated_when_a_flac_is_in_use() {
    let folder = folder_with(&[("Kick.wav", sample(1))]);
    let root = folder.path();
    apply(root, &Options::default());
    let block = blocked(&root.join("Kick.flac"));
    let first = undo_once(root);
    assert_eq!((first.gone.len(), first.errors.len()), (0, 1), "{:?}", first.gone);
    assert_eq!(fs::read(root.join("Kick.wav")).unwrap(), sample(1));
    drop(block);
    undo_all(root);
    assert_eq!(contents(root), Contents::from([("Kick.wav".into(), sample(1))]));
}

/// What music programs do to the FLAC files of the user.
fn edit(flac: &Path, change: impl Fn(&mut flac_codec::metadata::BlockList)) {
    use flac_codec::{Error, metadata::update};
    update(flac, |blocks| {
        change(blocks);
        Ok::<(), Error>(())
    })
    .unwrap();
}

fn set_tag(flac: &Path, field: &str, text: &str) {
    use flac_codec::metadata::VorbisComment;
    edit(flac, |blocks| blocks.update::<VorbisComment>(|tags| tags.set(field, text)));
}

fn add_picture(flac: &Path) {
    use flac_codec::metadata::{Picture, PictureType};
    edit(flac, |blocks| {
        blocks.insert(Picture {
            picture_type: PictureType::FrontCover,
            media_type: "image/png".into(),
            description: String::new(),
            width: 1,
            height: 1,
            color_depth: 24,
            colors_used: None,
            data: vec![1, 2, 3],
        });
    });
}

/// With a title of its own, which goes into the tags of the FLAC.
fn titled(seed: usize) -> Vec<u8> {
    let title = wav_chunk(b"LIST", b"INFOINAM\x05\0\0\0Kick\0\0");
    wav(1, 1, 16, &tone_bytes(5000 + seed, 2), &[title])
}

#[test]
fn undo_keeps_a_flac_changed_by_the_user() {
    for options in [Options::default(), deleting()] {
        let names = ["added.wav", "changed.wav", "ending.wav", "picture.wav", "same.wav"];
        let files: Vec<(&str, Vec<u8>)> = names.iter().map(|name| (*name, titled(1))).collect();
        let folder = folder_with(&files);
        let root = folder.path();
        assert_eq!(apply(root, &options).converted, 5);
        set_tag(&root.join("added.flac"), "GENRE", "Techno");
        set_tag(&root.join("changed.flac"), "TITLE", "My kick");
        add_picture(&root.join("picture.flac"));
        // an ID3v1 tag, after the audio
        let ending = root.join("ending.flac");
        let tag = [b"TAG".as_slice(), &[b'x'; 125]].concat();
        fs::write(&ending, [fs::read(&ending).unwrap(), tag].concat()).unwrap();
        let undone = undo_once(root);
        assert_eq!((undone.restored, undone.gone.len(), undone.errors.len()), (5, 4, 0), "{:?}", undone.gone);
        assert!(undone.gone.iter().all(|left| left.why.contains("tags or pictures")), "{:?}", undone.gone);
        let left = contents(root);
        assert!(names.iter().all(|name| left[*name] == titled(1)));
        let flacs: Vec<&String> = left.keys().filter(|path| path.ends_with(".flac")).collect();
        assert_eq!(flacs, ["added.flac", "changed.flac", "ending.flac", "picture.flac"]);
    }
}

#[test]
fn undo_keeps_a_flac_with_loss_changed_by_the_user() {
    let loud: Vec<u8> = tone(5000).iter().flat_map(|value| (*value as f32 * 3.0).to_le_bytes()).collect();
    let loud = wav(3, 1, 32, &loud, &[]);
    let folder = folder_with(&[("mine.wav", loud.clone()), ("same.wav", loud)]);
    let root = folder.path();
    assert_eq!(apply(root, &Options { lossy: true, ..Options::default() }).converted, 2);
    set_tag(&root.join("mine.flac"), "GENRE", "Techno");
    let undone = undo_once(root);
    assert_eq!((undone.restored, undone.gone.len()), (2, 1), "{:?}", undone.gone);
    assert_eq!(contents(root).keys().collect::<Vec<_>>(), ["mine.flac", "mine.wav", "same.wav"]);
}

#[test]
fn a_rebuild_keeps_a_flac_changed_by_the_user() {
    let folder = folder_with(&[("mine.wav", titled(1)), ("same.wav", titled(2))]);
    let root = folder.path();
    apply(root, &deleting());
    set_tag(&root.join("mine.flac"), "GENRE", "Techno");
    let flacs = undo::flac_files(root).unwrap();
    let result = undo::restore(&flacs, true, &control(&AtomicBool::new(false)));
    assert_eq!((result.restored, result.gone.len(), result.errors.len()), (2, 1, 0));
    assert_eq!(contents(root).keys().collect::<Vec<_>>(), ["mine.flac", "mine.wav", "same.wav"]);
}
