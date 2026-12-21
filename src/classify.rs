//! Says what a file is, looking first at its content, then at its extension, then at where it is.
use crate::audio::source::Container;
use crate::files;
use crate::parameters::{
    ANALYSIS, ARCHIVES, BANKS, DOCUMENTS, HEAD_BYTES, PRESET_FOLDER_WORDS, PRESET_WORDS, PRESETS,
    PRESETS_FOLDER, REFERENCES, VST2_IDENTIFIERS,
};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// WAV or AIFF, whatever the extension says.
    Audio(Container),
    /// Already compressed: nothing to gain.
    OtherAudio(&'static str),
    Midi,
    /// Preset or bank, with the folder that collects it.
    Preset(&'static str),
    Document,
    Archive,
    /// Caches and hidden files that programs create again.
    Junk(&'static str),
    /// Instrument or project that opens samples by name.
    Reference,
    /// Left where it is, with the reason.
    Unsure(String),
}

pub fn classify(path: &Path) -> Kind {
    let name = files::file_name(path);
    if name.starts_with("._") || name == ".DS_Store" || path.components().any(|c| c.as_os_str() == "__MACOSX")
    {
        return Kind::Junk("hidden file of macOS");
    }
    if ["thumbs.db", "desktop.ini"].contains(&name.to_lowercase().as_str()) {
        return Kind::Junk("hidden file of Windows");
    }
    match files::read_head(path, HEAD_BYTES) {
        Ok(head) => from_content(&head, path),
        Err(error) => Kind::Unsure(format!("Cannot be read: {error}")),
    }
}

fn from_content(head: &[u8], path: &Path) -> Kind {
    let extension = files::extension(path);
    let extension = extension.as_str();
    if ANALYSIS.contains(&extension) {
        return Kind::Junk("waveform cache");
    }
    if let Some(kind) = from_signature(head, extension) {
        return kind;
    }
    if REFERENCES.contains(&extension) {
        return Kind::Reference;
    }
    if let Some((folder, _)) = BANKS.iter().find(|(_, extensions)| extensions.contains(&extension)) {
        return Kind::Preset(folder);
    }
    if PRESETS.contains(&extension) {
        return Kind::Preset(PRESETS_FOLDER);
    }
    let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head).trim_ascii_start();
    match text.first() {
        Some(b'<') => from_markup(&String::from_utf8_lossy(text), extension, path),
        Some(b'{') => from_json(&String::from_utf8_lossy(text), path),
        _ if DOCUMENTS.contains(&extension) => Kind::Document,
        _ if ARCHIVES.contains(&extension) => Kind::Archive,
        _ if is_ableton_folder_info(path) => Kind::Preset("_Ableton Banks"),
        _ if ["wav", "wave", "aif", "aiff", "aifc"].contains(&extension) => {
            Kind::Unsure("Has the extension of a sample but its content is something else".into())
        }
        _ if extension.is_empty() => Kind::Unsure("Unknown content, no extension".into()),
        _ => Kind::Unsure(format!("Unknown type .{extension}")),
    }
}

/// First bytes that identify a format with certainty.
fn from_signature(head: &[u8], extension: &str) -> Option<Kind> {
    let at = |offset: usize, text: &[u8]| head.get(offset..offset + text.len()) == Some(text);
    let is_zip = at(0, b"PK\x03\x04");
    // many programs save zip or gzip files with their own extension: that says more than the content
    let is_plain_archive = ARCHIVES.contains(&extension) || extension.is_empty();
    Some(match () {
        () if at(0, b"RIFF") && at(8, b"WAVE") => Kind::Audio(Container::Wav),
        () if (at(0, b"RF64") || at(0, b"BW64")) && at(8, b"WAVE") => Kind::Audio(Container::Wav),
        () if at(0, b"FORM") && (at(8, b"AIFF") || at(8, b"AIFC")) => Kind::Audio(Container::Aiff),
        () if at(0, b"RIFF") && at(8, b"NIKS") => Kind::Preset("_NI Banks"),
        () if at(0, b"RIFF") && at(8, b"sfbk") => {
            Kind::Unsure("SoundFont: an instrument with its own samples".into())
        }
        () if at(0, b"fLaC") => Kind::OtherAudio("FLAC"),
        () if at(0, b"OggS") => Kind::OtherAudio("Ogg"),
        () if at(0, b"wvpk") => Kind::OtherAudio("WavPack"),
        () if at(0, b"ID3") || (extension == "mp3" && head.first() == Some(&0xFF)) => Kind::OtherAudio("MP3"),
        () if at(4, b"ftypM4A") => Kind::OtherAudio("M4A"),
        () if at(0, b"MThd") => Kind::Midi,
        () if at(0, b"CcnK") => Kind::Preset(vst2_owner(head)),
        () if at(0, b"VST3") && extension == "vstpreset" => Kind::Preset(PRESETS_FOLDER),
        () if at(0, b"%PDF") || at(0, b"\x89PNG") || at(0, b"\xFF\xD8\xFF") || at(0, b"GIF8") => {
            Kind::Document
        }
        () if at(0, b"{\\rtf") => Kind::Document,
        () if is_zip && ["docx", "xlsx", "pptx", "odt"].contains(&extension) => Kind::Document,
        () if is_zip && is_plain_archive => Kind::Archive,
        () if (at(0, b"Rar!") || at(0, b"7z\xBC\xAF")) && is_plain_archive => Kind::Archive,
        () => return None,
    })
}

/// A VST2 preset carries the identifier of its plugin after size, magic and version.
fn vst2_owner(head: &[u8]) -> &'static str {
    let identifier = head.get(16..20).unwrap_or_default();
    let owner = VST2_IDENTIFIERS.iter().find(|(known, _)| known.as_slice() == identifier);
    owner.map_or(PRESETS_FOLDER, |(_, folder)| folder)
}

fn from_markup(text: &str, extension: &str, path: &Path) -> Kind {
    let root = root_element(text).unwrap_or_default().to_lowercase();
    if ["html", "svg", "rss", "body"].contains(&root.as_str())
        || text.to_lowercase().starts_with("<!doctype html")
    {
        return Kind::Document;
    }
    if ["group", "region", "control", "global"].contains(&root.as_str()) || root == "decentsampler" {
        return Kind::Reference;
    }
    if PRESET_WORDS.iter().any(|word| root.contains(word)) || in_preset_folder(path) {
        return Kind::Preset(PRESETS_FOLDER);
    }
    if extension != "xml" && DOCUMENTS.contains(&extension) {
        return Kind::Document;
    }
    Kind::Unsure(format!("XML file (<{root}>): settings, preset or document"))
}

/// Name of the first element, after the declaration, comments and document type.
fn root_element(text: &str) -> Option<&str> {
    let mut rest = text;
    loop {
        rest = &rest[rest.find('<')? + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = &comment[comment.find("-->")?..];
        } else if !rest.starts_with(['?', '!']) {
            let end = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?;
            return Some(&rest[..end]);
        }
    }
}

fn from_json(text: &str, path: &Path) -> Kind {
    let text = text.to_lowercase();
    let is_key = |word: &str| {
        text.match_indices(word).any(|(at, _)| {
            let after = text[at..].find('"').map(|end| text[at + end + 1..].trim_start());
            after.is_some_and(|after| after.starts_with(':'))
        })
    };
    if PRESET_WORDS.iter().any(|word| is_key(word)) || in_preset_folder(path) {
        Kind::Preset(PRESETS_FOLDER)
    } else {
        Kind::Unsure("JSON file: settings or preset".into())
    }
}

fn in_preset_folder(path: &Path) -> bool {
    let folder = path.parent().map(files::file_name).unwrap_or_default().to_lowercase();
    PRESET_FOLDER_WORDS.iter().any(|word| folder.contains(word))
}

fn is_ableton_folder_info(path: &Path) -> bool {
    path.parent().is_some_and(|parent| files::file_name(parent) == "Ableton Folder Info")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str, content: &[u8]) -> Kind {
        from_content(content, Path::new(name))
    }
    fn is_unsure(kind: &Kind) -> bool {
        matches!(kind, Kind::Unsure(_))
    }
    const PRESET: Kind = Kind::Preset(PRESETS_FOLDER);

    #[test]
    fn content_wins_over_extension() {
        assert_eq!(kind("a.wav", b"FORM\0\0\0\0AIFF"), Kind::Audio(Container::Aiff));
        assert_eq!(kind("kick", b"RIFF\0\0\0\0WAVE"), Kind::Audio(Container::Wav));
        assert_eq!(kind("a.wav", b"ID3\x03"), Kind::OtherAudio("MP3"));
        assert_eq!(kind("a.dat", b"MThd\0\0"), Kind::Midi);
        assert!(is_unsure(&kind("a.wav", b"hello")));
    }

    #[test]
    fn xml_presets_are_not_documents() {
        assert_eq!(kind("a.xml", b"<?xml version=\"1.0\"?>\n<!-- x --><EffectPreset name=\"y\"/>"), PRESET);
        assert_eq!(kind("a.xml", b"\xEF\xBB\xBF<kuassaPatch>"), PRESET);
        assert_eq!(kind("Presets/Bass/../Presets/a.xml", b"<Properties/>"), PRESET);
        assert_eq!(kind("a.txt", b"<PresetFile>"), PRESET);
        assert_eq!(kind("a.html", b"<!DOCTYPE html><html>"), Kind::Document);
        assert!(is_unsure(&kind("a.xml", b"<Properties/>")));
        assert!(is_unsure(&kind("a.xml", b"<")));
    }

    #[test]
    fn json_needs_a_key_and_not_just_a_word() {
        assert_eq!(kind("a.json", br#"{"general":1,"pluginVersion":"2"}"#), PRESET);
        assert!(is_unsure(&kind("a.json", br#"{"title":"my preset collection"}"#)));
    }

    #[test]
    fn vst2_presets_know_their_plugin() {
        let mut head = b"CcnK\0\0\0\0FPCh\0\0\0\x01XfsX".to_vec();
        assert_eq!(kind("a.fxp", &head), Kind::Preset("_Serum Banks"));
        head[16..20].copy_from_slice(b"abcd");
        assert_eq!(kind("a.fxp", &head), PRESET);
    }

    #[test]
    fn instruments_that_open_samples_are_references() {
        assert_eq!(kind("a.nki", b"\x12\x90"), Kind::Reference);
        assert_eq!(kind("a.sfz", b"<group> sample=x.wav"), Kind::Reference);
        assert_eq!(kind("a.adg", b"\x1f\x8b"), Kind::Reference);
    }

    #[test]
    fn a_zip_with_its_own_extension_is_not_an_archive() {
        assert_eq!(kind("a.zip", b"PK\x03\x04"), Kind::Archive);
        assert_eq!(kind("a.vitalbank", b"PK\x03\x04"), Kind::Preset("_Vital Banks"));
        assert_eq!(kind("a.docx", b"PK\x03\x04"), Kind::Document);
        assert!(is_unsure(&kind("a.xyz", b"PK\x03\x04")));
    }
}
