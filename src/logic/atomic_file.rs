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
