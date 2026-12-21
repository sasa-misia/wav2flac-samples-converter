//! Tunable values and recognition tables, each with the reason it exists.

/// Audio frames handled at a time: large enough to be fast, small enough to keep many files open.
pub const FRAMES_PER_STEP: usize = 1 << 14;

/// Limits of the FLAC format (RFC 9639): 3 bits of channels, 20 bits of rate, 24 bits of block length.
pub const MAX_CHANNELS: u16 = 8;
pub const MAX_SAMPLE_RATE: u32 = 655_350;
pub const MAX_METADATA_BLOCK_BYTES: u64 = (1 << 24) - 1 - 4;

/// Deepest resolution that samplers and DAWs read reliably in a FLAC file.
pub const MAX_FLAC_BITS: u16 = 24;

/// Space left free on the disk while converting.
pub const FREE_SPACE_MARGIN_BYTES: u64 = 256 * 1024 * 1024;

/// Limits for all the extra data of one file together. The largest seen in real samples is far below; a
/// damaged file can look like millions of empty chunks.
pub const MAX_METADATA_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_METADATA_CHUNKS: usize = 4096;

pub const ORIGINALS_FOLDER: &str = "_old_wav_check";
/// Originals of the files converted with loss: apart, because no FLAC can give them back.
pub const LOSSY_ORIGINALS_FOLDER: &str = "_old_wav_keep";
/// Below this length an index for jumping inside the file only wastes space.
pub const SECONDS_WITHOUT_SEEK_TABLE: f64 = 30.0;

pub const JUNK_FOLDER: &str = "_Junk";
/// Journals and reports.
pub const WORK_FOLDER: &str = "_wav2flac";

pub const MIDI_FOLDER: &str = "_MIDI";
pub const DOCUMENTS_FOLDER: &str = "_Documentation";
pub const ARCHIVES_FOLDER: &str = "_Archives";
pub const PRESETS_FOLDER: &str = "_Presets";
pub const SERUM_FOLDER: &str = "_Serum Banks";

/// Folders made by this program: their content is already in place.
pub const OWN_FOLDERS: &[&str] = &[
    ORIGINALS_FOLDER,
    LOSSY_ORIGINALS_FOLDER,
    JUNK_FOLDER,
    WORK_FOLDER,
    MIDI_FOLDER,
    DOCUMENTS_FOLDER,
    ARCHIVES_FOLDER,
    PRESETS_FOLDER,
    SERUM_FOLDER,
    "_Arturia Banks",
    "_Vital Banks",
    "_Ableton Banks",
    "_NI Banks",
    "_Unrecognized",
];

/// Bytes read to recognise a file by its content.
pub const HEAD_BYTES: usize = 4096;

/// (folder, extensions) of presets with a well-known owner.
pub const BANKS: &[(&str, &[&str])] = &[
    ("_Arturia Banks", &["labx", "jupx", "prox", "junx", "minix", "pgtx"]),
    (SERUM_FOLDER, &["serumpreset", "serumpack"]),
    ("_Vital Banks", &["vitalbank", "vital", "vitalskin", "vitaltable", "vitallfo"]),
    ("_Ableton Banks", &["abl", "ablbundle", "adg", "agr", "adv", "alc", "alp", "als", "ams", "amxd", "ask"]),
    ("_NI Banks", &["nmsv", "nksf", "nksfx", "nksn", "ksd", "ngrr"]),
];

/// Extensions used only by presets. The ones after "h2p" were seen in real plugin folders (survey of
/// December 2026, thousands of files).
pub const PRESETS: &[&str] = &[
    "fxp",
    "fxb",
    "vstpreset",
    "aupreset",
    "h2p",
    "phaseplant",
    "preset",
    "presets",
    "fxpreset",
    "sspreset",
    "hypreset",
    "adpreset",
    "srmpreset",
    "rackpreset",
    "mactivepreset",
    "minstrument",
    "tr5p",
    "tr5m",
    "k2cmp",
    "cymatics",
    "crow",
    "syx",
    "tun",
    "nam",
    "patch",
];

/// Words in the root element of an XML file, or in the first keys of a JSON file, that mean "preset".
/// From the same survey: `EffectPreset`, `Preset`, `kuassaPatch`, `QuadromodPresetFile`, `HYFXCM`.
pub const PRESET_WORDS: &[&str] = &[
    "preset",
    "patch",
    "pluginstate",
    "pluginversion",
    "plugin_version",
    "synth_version",
    "dsp_settings",
    "soundbank",
    "macro1",
    "hyfxcm",
    "xmltosave",
    "cymatics",
];

/// Folder names that settle a doubtful XML or JSON file.
pub const PRESET_FOLDER_WORDS: &[&str] = &["preset", "patch", "bank"];

/// Plugins recognised by the identifier inside a VST2 preset (`CcnK` files): identifier, folder.
pub const VST2_IDENTIFIERS: &[(&[u8; 4], &str)] = &[(b"XfsX", SERUM_FOLDER)];

pub const DOCUMENTS: &[&str] = &[
    "html", "htm", "docx", "doc", "pdf", "jpg", "jpeg", "png", "gif", "webp", "txt", "rtf", "md", "nfo",
    "asc", "msg", "wpd", "wps", "url", "webloc",
];
pub const ARCHIVES: &[&str] = &["zip", "rar", "7z", "tar", "gz", "bz2", "xz"];
/// Waveform caches that Ableton Live and Reaper create again by themselves.
pub const ANALYSIS: &[&str] = &["asd", "reapeaks"];

/// Instruments and projects that open samples by file name: converting or moving those samples would
/// break them.
pub const REFERENCES: &[&str] = &[
    "nki",
    "nkm",
    "nkb",
    "nkp",
    "sfz",
    "dspreset",
    "exs",
    "gig",
    "tx16wx",
    "xpm",
    "xpj",
    "xrni",
    "xrns",
    "sxt",
    "als",
    "alc",
    "adg",
    "flp",
    "rpp",
    "logicx",
    "band",
    "cpr",
    "ptx",
    "song",
    "bwproject",
    SAMPLES_OF_INSTRUMENTS,
];
/// Compressed samples of Kontakt: only its instruments can open them.
pub const SAMPLES_OF_INSTRUMENTS: &str = "ncw";
