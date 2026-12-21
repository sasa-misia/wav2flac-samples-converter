//! Finds the samples that instruments and projects open by name: converting or moving those breaks them.
use crate::classify::Kind;
use crate::files::extension;
use crate::parameters::{REFERENCES, SAMPLES_OF_INSTRUMENTS};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Protection {
    folders: BTreeSet<PathBuf>,
    pub warnings: Vec<String>,
}

impl Protection {
    pub fn covers(&self, path: &Path) -> bool {
        path.ancestors().any(|folder| self.folders.contains(folder))
    }

    /// Projects also store full paths, so the folders above a protected one keep their name too.
    pub fn allows_rename(&self, path: &Path) -> bool {
        !self.covers(path) && !self.folders.iter().any(|folder| folder.starts_with(path))
    }
}

/// An instrument protects its folder; when there is no audio in it ("Instruments" next to "Samples"),
/// the first one above that has some. A project that is a folder (Logic) is protected whole. The chosen folder itself is never protected whole: then one stray
/// project would block a library, so the user is warned instead.
pub fn find(root: &Path, paths: &[PathBuf], kinds: &[Kind]) -> Protection {
    let with_audio: HashSet<&Path> = paths
        .iter()
        .zip(kinds)
        .filter(|(path, kind)| {
            matches!(kind, Kind::Audio(_) | Kind::OtherAudio(_)) || extension(path) == SAMPLES_OF_INSTRUMENTS
        })
        .flat_map(|(path, _)| path.ancestors().skip(1))
        .collect();
    let mut result = Protection::default();
    let inside = |path: &Path| path.ancestors().skip(1).take_while(|folder| *folder != root).count();
    for path in paths {
        let projects = path.ancestors().skip(1).take(inside(path));
        let projects = projects.filter(|folder| REFERENCES.contains(&extension(folder).as_str()));
        result.folders.extend(projects.map(Path::to_path_buf));
    }
    let references: Vec<&PathBuf> =
        paths.iter().zip(kinds).filter(|(_, kind)| **kind == Kind::Reference).map(|(path, _)| path).collect();
    for path in references {
        let mut above = path.ancestors().skip(1).take(inside(path));
        // without audio at all, what lies next to the instrument (pictures, scripts) is still its own
        let own_folder = above.clone().next();
        if let Some(folder) = own_folder {
            result.folders.insert(folder.to_path_buf());
        }
        match above.find(|folder| with_audio.contains(folder)) {
            Some(folder) => {
                result.folders.insert(folder.to_path_buf());
            }
            None if with_audio.contains(root) => result.warnings.push(format!(
                "{} may open samples of this folder by name: if it does, convert its folder separately or not at all",
                path.display()
            )),
            None => {}
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::source::Container::Wav;

    fn protection(files: &[(&str, Kind)]) -> Protection {
        let paths: Vec<PathBuf> = files.iter().map(|(path, _)| PathBuf::from(path)).collect();
        let kinds: Vec<Kind> = files.iter().map(|(_, kind)| kind.clone()).collect();
        find(Path::new("/s"), &paths, &kinds)
    }

    #[test]
    fn an_instrument_protects_its_samples_and_nothing_else() {
        let found = protection(&[
            ("/s/Lib/Instruments/a.nki", Kind::Reference),
            ("/s/Lib/Samples/a.wav", Kind::Audio(Wav)),
            ("/s/Drums/b.wav", Kind::Audio(Wav)),
        ]);
        assert!(found.covers(Path::new("/s/Lib/Samples/a.wav")));
        assert!(!found.covers(Path::new("/s/Drums/b.wav")));
        assert!(!found.allows_rename(Path::new("/s/Lib")));
        assert!(found.warnings.is_empty());
    }

    #[test]
    fn compressed_samples_and_project_folders_count_too() {
        let found = protection(&[
            ("/s/Piano/Instruments/a.nki", Kind::Reference),
            ("/s/Piano/Samples/a.ncw", Kind::Reference),
            ("/s/Piano/Resources/knob.png", Kind::Document),
            ("/s/Sfz/x.sfz", Kind::Reference),
            ("/s/Sfz/S/e.flac", Kind::OtherAudio("flac")),
            ("/s/Song.logicx/Media/a.wav", Kind::Audio(Wav)),
            ("/s/Song.logicx/Alternatives/000/WindowImage.jpg", Kind::Document),
        ]);
        for path in [
            "Piano/Resources/knob.png",
            "Sfz/S/e.flac",
            "Song.logicx/Media/a.wav",
            "Song.logicx/Alternatives/000/WindowImage.jpg",
        ] {
            assert!(found.covers(&Path::new("/s").join(path)), "{path}");
        }
        assert!(!found.covers(Path::new("/s/other.wav")));
    }

    #[test]
    fn a_stray_project_only_warns() {
        let found = protection(&[("/s/x/song.als", Kind::Reference), ("/s/b/b.wav", Kind::Audio(Wav))]);
        assert!(!found.covers(Path::new("/s/b/b.wav")));
        assert_eq!(found.warnings.len(), 1);
    }
}
