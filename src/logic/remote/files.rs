//! The files of a presentation that runs somewhere else, kept on this
//! computer while it is shown.
//!
//! Its slides name them by where they lie on the computer that presents.
//! Such a path means nothing here — or worse, something else. So every name is
//! replaced by a place in this program's own cache before anything here looks
//! at it, and put back into what is sent to the other side. A name that is not
//! one of a file the slides show is replaced as well, by a place where nothing
//! is: what the other side sends decides what is drawn, never which of this
//! computer's files is read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::logic::server::session::{FILE_FIELDS, file_of};

/// How long the files of a presentation stay after it was last opened, so
/// that opening it again fetches nothing.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn digest(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The names of one presentation's files, there and here.
pub struct Names {
    folder: PathBuf,
    theirs: HashMap<String, String>,
}

impl Names {
    /// For the presentation shared at `place`.
    pub fn of(place: &str) -> Option<Self> {
        let root = crate::logic::disk_cache::root()?.join("remote");
        let folder = root.join(digest(place));
        std::fs::create_dir_all(&folder).ok()?;
        // So that it counts as opened now.
        let _ = std::fs::write(folder.join("opened"), "");
        forget_old_ones(&root);
        Some(Names::in_folder(folder))
    }

    fn in_folder(folder: PathBuf) -> Self {
        Names {
            folder,
            theirs: HashMap::new(),
        }
    }

    /// Where the file they call `theirs` is kept here. Only its ending is
    /// taken over, which says what kind of file it is.
    pub fn here(&mut self, theirs: &str) -> PathBuf {
        let ending: String = theirs
            .rsplit(['/', '\\'])
            .next()
            .and_then(|name| name.split_once('.'))
            .map(|(_, ending)| ending.rsplit('.').next().unwrap_or(ending))
            .unwrap_or_default()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        let here = self.folder.join(format!("{}.{ending}", digest(theirs)));
        self.theirs
            .insert(here.to_string_lossy().into_owned(), theirs.to_string());
        here
    }

    /// Replaces their names in `state` by the ones here.
    pub fn translate(&mut self, state: &mut Value) {
        each_file(state, &mut |file| {
            self.here(file).to_string_lossy().into_owned()
        });
    }

    /// Puts their names back.
    pub fn translate_back(&self, state: &mut Value) {
        each_file(state, &mut |file| {
            self.theirs.get(file).cloned().unwrap_or_default()
        });
    }
}

/// Lets `rename` replace every file `value` names. The page a picture of a
/// document carries stays.
fn each_file(value: &mut Value, rename: &mut impl FnMut(&str) -> String) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                match value {
                    Value::String(path) if FILE_FIELDS.contains(&key.as_str()) => {
                        if !path.is_empty() {
                            let file = file_of(path);
                            let page = &path[file.len()..];
                            *path = format!("{}{page}", rename(file));
                        }
                    }
                    _ => each_file(value, rename),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| each_file(item, rename)),
        _ => {}
    }
}

/// Removes the files of presentations nobody has opened for [`KEPT`].
fn forget_old_ones(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for folder in entries.flatten().map(|entry| entry.path()) {
        let is_old = std::fs::metadata(folder.join("opened"))
            .and_then(|opened| opened.modified())
            .ok()
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > KEPT);
        if is_old && let Err(error) = std::fs::remove_dir_all(&folder) {
            log::warn!("{} cannot be removed: {error}", folder.display());
        }
    }
}

/// Where the mark of the content of `file` is kept: what the other side calls
/// this version of it.
fn mark_of(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".etag");
    PathBuf::from(name)
}

/// The version of `file` that is here already.
pub fn known_version(file: &Path) -> Option<String> {
    if !file.exists() {
        return None;
    }
    std::fs::read_to_string(mark_of(file)).ok()
}

/// Notes which version `file` now is. Without one it is fetched again next
/// time.
pub fn remember_version(file: &Path, version: Option<&str>) {
    let mark = mark_of(file);
    let noted = match version {
        Some(version) => std::fs::write(mark, version),
        None if mark.exists() => std::fs::remove_file(mark),
        None => Ok(()),
    };
    if let Err(error) = noted {
        log::warn!("the version of {} is not noted: {error}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_are_replaced_and_put_back() {
        let mut names = Names::in_folder(PathBuf::from("/cache"));
        let theirs = json!({
            "presentation": [{
                "source_file": { "path": "/home/them/Lied.song.yml", "name": "Lied" },
                "slides": [
                    { "pdf_path": "C:\\Texte\\Blatt.PDF" },
                    { "picture_path": "/home/them/a#b.pptx#page=2&step=1" },
                    { "picture_path": "" },
                ],
            }],
            "position": { "chapter": 0 },
        });
        let mut here = theirs.clone();
        names.translate(&mut here);

        let written = here.to_string();
        assert!(!written.contains("them") && !written.contains("Texte"));
        let slides = &here["presentation"][0]["slides"];
        let picture = slides[1]["picture_path"].as_str().unwrap();
        assert!(Path::new(picture).starts_with("/cache"), "{picture}");
        assert!(picture.ends_with(".pptx#page=2&step=1"), "{picture}");
        assert!(slides[0]["pdf_path"].as_str().unwrap().ends_with(".PDF"));
        assert_eq!(slides[2]["picture_path"], "");
        assert_eq!(here["position"], theirs["position"]);

        names.translate_back(&mut here);
        assert_eq!(here, theirs);
    }

    /// Whatever the other side calls a file, it stays in the cache.
    #[test]
    fn no_name_leads_out_of_the_cache() {
        let mut names = Names::in_folder(PathBuf::from("/cache"));
        for name in [
            "/etc/passwd",
            "../../secret",
            "a./../../b",
            "..",
            "x.%2F..",
            "clip.mp4/..\\..",
        ] {
            let here = names.here(name);
            assert_eq!(here.parent(), Some(Path::new("/cache")), "{name}");
        }
    }
}
