//! Changing the files behind the elements of the library: what is in them,
//! what they are called, and whether they are there at all.
//!
//! An element may lie in several places (see [`crate::logic::library`]), and
//! which of them a change is for is decided in the detail view. This is what
//! happens once that is decided.

use std::path::PathBuf;

use super::library::LibraryCopy;
use super::sourcefiles::SourceFile;

/// Why an element's file could not be changed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ElementFileError {
    #[error("{0}")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Io(String),
    #[error("a name cannot be empty")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    EmptyName,
    #[error("a name cannot contain a path separator")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    NameHasSeparator,
    #[error("there is already a file of that name")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    NameTaken,
    /// The browser's repositories are downloads there is no way back from.
    #[error("the web build cannot write files")]
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    NotOnWeb,
    /// None of the places the element lies in can be written to.
    #[error("no copy of the element can be changed")]
    NoWritableCopy,
    /// The song could not be put into the format its file has.
    #[error("the song cannot be written: {0}")]
    Export(String),
    /// Something of the song would be lost in the other format.
    #[error("the converted song does not say the same as the original")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Lossy,
    #[error("not logged in to the server the file lies on")]
    NotLoggedIn,
    /// The server the file lies on did not delete it.
    #[error("{0}")]
    Server(String),
}

impl ElementFileError {
    /// The message to show, as a translation key with its parameters.
    pub fn message_key(&self) -> (&'static str, Vec<(&'static str, String)>) {
        match self {
            ElementFileError::Io(reason) | ElementFileError::Export(reason) => {
                ("detail.not_written", vec![("reason", reason.clone())])
            }
            ElementFileError::EmptyName => ("detail.empty_name", vec![]),
            ElementFileError::NameHasSeparator => ("detail.name_has_separator", vec![]),
            ElementFileError::NameTaken => ("detail.name_taken", vec![]),
            ElementFileError::NotOnWeb => ("detail.no_write_on_web", vec![]),
            ElementFileError::NoWritableCopy => ("detail.no_writable_copy", vec![]),
            ElementFileError::Lossy => ("detail.convert_lossy", vec![]),
            ElementFileError::NotLoggedIn => ("detail.upload_error_login", vec![]),
            ElementFileError::Server(reason) => {
                ("detail.not_deleted", vec![("reason", reason.clone())])
            }
        }
    }
}

/// Writes an element's text back.
///
/// All at once, so that a crash or a full disk leaves the old text and not
/// half of the new one — see [`crate::logic::atomic_file`].
///
/// A file from a server library is written where the program reads it from
/// and then goes to the server as a new version — at once where the server can
/// be reached, as soon as it can otherwise. See
/// [`crate::logic::server::pending`].
pub fn write_text(file: &SourceFile, content: &str) -> Result<(), ElementFileError> {
    let path = file.path.to_string_lossy().to_string();
    #[cfg(not(target_arch = "wasm32"))]
    crate::logic::atomic_file::write_document(&file.path, content)
        .map_err(|error| ElementFileError::Io(error.to_string()))?;
    #[cfg(target_arch = "wasm32")]
    {
        // The browser's own repositories are downloads it cannot write back
        // to; a server's library is the one place a change can go.
        if crate::logic::server::item_of(&path).is_none() {
            return Err(ElementFileError::NotOnWeb);
        }
        crate::logic::settings::RepositoryType::store_web_file(&path, content.as_bytes().to_vec());
    }
    crate::logic::server::pending::record(&path, content);
    Ok(())
}

/// What became of a change to several copies of an element.
#[derive(Debug, Default)]
pub struct Written {
    /// What was written, and where.
    pub files: Vec<(PathBuf, String)>,
    /// The repositories it could not be written to, and why.
    pub failed: Vec<(String, ElementFileError)>,
}

/// Writes to each copy what it is to hold — not quite the same for all of
/// them, see [`super::library::content_for`].
///
/// One that fails does not keep the others from being written: they are
/// different places, and the entry then falls apart as it does when only some
/// are chosen.
pub fn write_to_copies(copies: impl IntoIterator<Item = (LibraryCopy, String)>) -> Written {
    let mut outcome = Written::default();
    for (copy, content) in copies {
        match write_text(&copy.file, &content) {
            Ok(()) => {
                crate::logic::search::refresh_entry(&copy.file);
                outcome.files.push((copy.file.path.clone(), content));
            }
            Err(error) => outcome.failed.push((copy.origin.repository.clone(), error)),
        }
    }
    outcome
}

/// Renames an element's file, keeping its suffix, and returns where it is now.
///
/// The list shows the display name, so that is what the user edits; the suffix
/// decides the format and must survive untouched.
#[cfg(not(target_arch = "wasm32"))]
pub fn rename(file: &SourceFile, new_display_name: &str) -> Result<PathBuf, ElementFileError> {
    let trimmed = new_display_name.trim();
    if trimmed.is_empty() {
        return Err(ElementFileError::EmptyName);
    }
    // A name is a file name, not a path: a slash would move the file somewhere
    // else entirely.
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(ElementFileError::NameHasSeparator);
    }

    let current = file.file_name().to_string();
    let suffix = current.strip_prefix(&file.name).unwrap_or("").to_string();

    let target = file.path.with_file_name(format!("{trimmed}{suffix}"));
    if target == file.path {
        return Ok(target);
    }
    if target.exists() {
        return Err(ElementFileError::NameTaken);
    }

    std::fs::rename(&file.path, &target)
        .map_err(|error| ElementFileError::Io(error.to_string()))?;
    Ok(target)
}

#[cfg(target_arch = "wasm32")]
pub fn rename(_file: &SourceFile, _new_display_name: &str) -> Result<PathBuf, ElementFileError> {
    Err(ElementFileError::NotOnWeb)
}

/// Deletes a file: from the folder it lies in, or from the server it came from.
///
/// What the program keeps of a server's file stays where it is. A presentation
/// that is running may still need it, and it is cleared away with everything
/// else the server no longer lists.
pub async fn delete(file: &SourceFile) -> Result<(), ElementFileError> {
    use crate::logic::server::{self, ClientError};

    let path = file.path.to_string_lossy().to_string();
    if let Some(item) = server::item_of(&path) {
        let client = server::client_for(item.instance).ok_or(ElementFileError::NotLoggedIn)?;
        client
            .delete_item(item.tenant, item.library, item.lineage)
            .await
            .map_err(|error| match error {
                ClientError::Unauthorized => ElementFileError::NotLoggedIn,
                error => ElementFileError::Server(error.to_string()),
            })?;
        // A change on its way there has nothing to arrive at any more.
        if server::pending::change_of(&path).is_some() {
            server::pending::take_theirs(&path);
        }
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::remove_file(&file.path)
            .map_err(|error| ElementFileError::Server(error.to_string()))
    }
    #[cfg(target_arch = "wasm32")]
    Err(ElementFileError::NotOnWeb)
}

/// Whether a file is a song in the classic format, which can be
/// [converted](convert_to_yml).
pub fn is_classic_song(file: &SourceFile) -> bool {
    file.file_name().to_lowercase().ends_with(".song")
}

/// Puts a classic song, whose text is `content`, into a `.song.yml` beside it,
/// and deletes the original. Gives back where it is now and what is in it.
///
/// The original goes last, and only once the new file has been found to say
/// the same: nothing that goes wrong on the way costs the song.
#[cfg(not(target_arch = "wasm32"))]
pub fn convert_to_yml(
    file: &SourceFile,
    content: &str,
) -> Result<(PathBuf, String), ElementFileError> {
    use crate::logic::song_facts::SongFacts;

    let parsed = |name: &str, content: &str| {
        crate::logic::export::song_from_content(name, content)
            .map_err(|error| ElementFileError::Export(format!("{error:?}")))
    };
    let song = parsed(file.file_name(), content)?;
    let yml = cantara_songlib::exporter::song_yml::song_yml_from_song(&song)
        .map_err(ElementFileError::Export)?;

    let stem = crate::logic::sourcefiles::SourceFileType::display_name(file.file_name());
    let name = format!("{stem}.song.yml");
    let converted = parsed(&name, &yml)?;
    if !SongFacts::of(&converted).covers(&SongFacts::of(&song)) {
        return Err(ElementFileError::Lossy);
    }

    let target = file.path.with_file_name(name);
    if target.exists() {
        return Err(ElementFileError::NameTaken);
    }
    let io = |error: std::io::Error| ElementFileError::Io(error.to_string());
    crate::logic::atomic_file::write_document(&target, &yml).map_err(io)?;
    if let Err(error) = std::fs::remove_file(&file.path) {
        // Otherwise the song would be there twice.
        let _ = std::fs::remove_file(&target);
        return Err(io(error));
    }
    Ok((target, yml))
}

#[cfg(target_arch = "wasm32")]
pub fn convert_to_yml(
    _file: &SourceFile,
    _content: &str,
) -> Result<(PathBuf, String), ElementFileError> {
    Err(ElementFileError::NotOnWeb)
}

/// Whether a song can be written back after an inline change.
///
/// The song library exports YAML, so a song already kept that way is saved in
/// place. A classic `.song` or a CCLI download is *not* silently rewritten into
/// a different format behind the user's back — that would change what the file
/// is, and Cantara has no importer-preserving writer for those.
pub fn is_editable_in_place(file: &SourceFile) -> bool {
    let name = file.file_name().to_lowercase();
    name.ends_with(".song.yml") || name.ends_with(".song.yaml")
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::logic::sourcefiles::SourceFileType;

    fn temp_song(dir: &std::path::Path, display_name: &str) -> SourceFile {
        let path = dir.join(format!("{display_name}.song.yml"));
        std::fs::write(&path, "version: 0.1\ntitle: X\nparts: []\n").unwrap();
        SourceFile {
            name: display_name.to_string(),
            path,
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cantara-rename-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The user edits the display name, so the suffix has to be put back —
    /// losing it would make the file unreadable to every importer.
    #[test]
    fn test_renaming_keeps_the_suffix() {
        let dir = scratch("suffix");
        let file = temp_song(&dir, "Alt");

        rename(&file, "Neu").expect("rename");

        assert!(dir.join("Neu.song.yml").exists());
        assert!(!dir.join("Alt.song.yml").exists());
    }

    /// A name is a file name. A slash would move the file out of the library.
    #[test]
    fn test_a_path_separator_is_refused() {
        let dir = scratch("separator");
        let file = temp_song(&dir, "Alt");

        assert!(rename(&file, "../woanders").is_err());
        assert!(dir.join("Alt.song.yml").exists(), "the file must stay put");
    }

    /// Renaming onto an existing file would destroy it.
    #[test]
    fn test_an_existing_name_is_refused() {
        let dir = scratch("taken");
        let file = temp_song(&dir, "Alt");
        let other = temp_song(&dir, "Belegt");
        std::fs::write(&other.path, "belegt").unwrap();

        assert!(rename(&file, "Belegt").is_err());
        assert_eq!(std::fs::read_to_string(&other.path).unwrap(), "belegt");
    }

    #[test]
    fn test_an_empty_name_is_refused() {
        let dir = scratch("empty");
        let file = temp_song(&dir, "Alt");

        assert!(rename(&file, "   ").is_err());
        assert!(dir.join("Alt.song.yml").exists());
    }

    fn classic_song(dir: &std::path::Path, content: &str) -> SourceFile {
        let path = dir.join("Lob.song");
        std::fs::write(&path, content).unwrap();
        SourceFile {
            path,
            ..temp_song(dir, "Lob (other)")
        }
    }

    const CLASSIC: &str = "#title: Lob\n#author: Somebody\n\nLobe den Herren\n\nZweite\n";

    #[test]
    fn test_a_converted_song_takes_the_place_of_the_original() {
        let dir = scratch("convert");
        let file = classic_song(&dir, CLASSIC);

        let (target, yml) = convert_to_yml(&file, CLASSIC).expect("convert");

        assert_eq!(target, dir.join("Lob.song.yml"));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), yml);
        assert!(yml.contains("Lobe den Herren") && yml.contains("Somebody"));
        assert!(!file.path.exists(), "the original has to go");
    }

    /// Neither the original nor what lies in the way may be lost.
    #[test]
    fn test_a_song_is_not_converted_over_another() {
        let dir = scratch("convert-taken");
        let file = classic_song(&dir, CLASSIC);
        std::fs::write(dir.join("Lob.song.yml"), "mine").unwrap();

        assert_eq!(
            convert_to_yml(&file, CLASSIC),
            Err(ElementFileError::NameTaken)
        );
        assert!(file.path.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("Lob.song.yml")).unwrap(),
            "mine"
        );
    }

    #[tokio::test]
    async fn test_a_deleted_file_is_gone_and_missing_it_is_an_error() {
        let dir = scratch("delete");
        let file = temp_song(&dir, "Alt");

        delete(&file).await.expect("delete");
        assert!(!file.path.exists());
        assert!(delete(&file).await.is_err());
    }

    /// Cantara can only write the YAML format, so a classic `.song` or a CCLI
    /// download must not be silently rewritten into something else.
    #[test]
    fn test_only_yml_songs_are_edited_in_place() {
        let of = |path: &str| SourceFile {
            name: "X".to_string(),
            path: std::path::PathBuf::from(path),
            file_type: crate::logic::sourcefiles::SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };

        assert!(is_editable_in_place(&of("/l/X.song.yml")));
        assert!(is_editable_in_place(&of("/l/X.SONG.YAML")));
        assert!(!is_editable_in_place(&of("/l/X.song")));
        assert!(!is_editable_in_place(&of("/l/X.ccli")));
    }
}
