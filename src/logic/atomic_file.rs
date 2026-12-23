//! Writing a file so that it is either entirely the old one or entirely the new.
//!
//! `std::fs::write` truncates the file first and then writes into it. If the
//! program is stopped in between — a crash, a power cut, a full disk — what is
//! left is a file that is empty or cut short, and for the settings that means
//! every design, repository and division the user ever made is gone on the next
//! start.
//!
//! [`write`] puts the content into a temporary file in the same folder, makes
//! sure it is on the disk, and only then moves it over the old file. A move
//! within one folder replaces the file in one step on every platform Cantara
//! runs on, so a reader sees either the old file or the new one, never a part.
//! On Unix the folder is synced afterwards as well, so that the move itself
//! survives a power cut.

use std::io::{self, Write as _};
use std::path::Path;

/// Replaces the file at `path` with `contents`, all at once.
///
/// The folder the file lies in has to exist. The temporary file is made in that
/// same folder — not in the system's temporary folder — because a move across
/// file systems is a copy and would not be atomic, and because Android has no
/// `/tmp` at all.
pub fn write(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };

    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    temporary.write_all(contents.as_ref())?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    sync_folder(folder)
}

/// Replaces a document of the user's, like [`write`], but as if it had been
/// written in place.
///
/// The settings are Cantara's own file; a song lies in a folder that other
/// people and programs use as well. So it keeps its permissions — a temporary
/// file is readable by its owner alone — and a link to it stays a link. In a
/// folder that takes no new files, the text is written the plain way: better
/// that than not at all.
pub fn write_document(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = match target.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut temporary = match tempfile::NamedTempFile::new_in(folder) {
        Ok(temporary) => temporary,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return std::fs::write(&target, contents);
        }
        Err(error) => return Err(error),
    };
    temporary.write_all(contents.as_ref())?;
    // Not every file system knows permissions, and none of them is a reason
    // not to save.
    if let Ok(metadata) = std::fs::metadata(&target) {
        if metadata.permissions().readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let _ = temporary.as_file().set_permissions(metadata.permissions());
    }
    temporary.as_file().sync_all()?;
    temporary.persist(&target).map_err(|error| error.error)?;
    sync_folder(folder)
}

/// Makes the move itself durable.
///
/// On Unix the new name is an entry in the folder, and a power cut before the
/// folder is written can still bring the old file back. Syncing the folder
/// is how a program asks for that entry to be on the disk.
#[cfg(unix)]
fn sync_folder(folder: &Path) -> io::Result<()> {
    std::fs::File::open(folder)?.sync_all()
}

/// Windows cannot open a folder as a file to sync it; `MoveFileEx`, which
/// `persist` uses there, is as durable as the platform offers.
#[cfg(not(unix))]
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_document_keeps_its_permissions_and_its_link() {
        use std::os::unix::fs::PermissionsExt;

        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("A.song");
        let link = folder.path().join("link.song");
        std::fs::write(&file, "old").expect("written");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o664)).expect("set");
        std::os::unix::fs::symlink(&file, &link).expect("linked");

        write_document(&link, "new").expect("saved");

        assert!(link.is_symlink());
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "new");
        let mode = std::fs::metadata(&file)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o664);
    }

    #[test]
    fn a_write_protected_document_stays_as_it_is() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("A.song");
        std::fs::write(&file, "old").expect("written");
        let mut permissions = std::fs::metadata(&file).expect("there").permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).expect("set");

        assert!(write_document(&file, "new").is_err());
        assert_eq!(std::fs::read_to_string(&file).expect("read"), "old");
    }

    #[test]
    fn writes_a_new_file() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = folder.path().join("settings.json");

        write(&file, "{}").expect("written");

        assert_eq!(std::fs::read_to_string(&file).expect("readable"), "{}");
    }

    #[test]
    fn replaces_an_existing_file_entirely() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = folder.path().join("settings.json");
        std::fs::write(&file, "a much longer content than what replaces it").expect("written");

        write(&file, "short").expect("replaced");

        assert_eq!(std::fs::read_to_string(&file).expect("readable"), "short");
    }

    #[test]
    fn leaves_no_temporary_file_behind() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = folder.path().join("settings.json");

        write(&file, "one").expect("written");
        write(&file, "two").expect("written again");

        let entries: Vec<_> = std::fs::read_dir(folder.path())
            .expect("listable")
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "only the file itself is left: {entries:?}"
        );
    }

    #[test]
    fn a_missing_folder_is_an_error_and_not_a_panic() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let file = folder.path().join("missing").join("settings.json");

        assert!(write(&file, "{}").is_err());
    }
}
