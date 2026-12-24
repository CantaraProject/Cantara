//! Files that leave Cantara: an export, a deck, a running order, a design.
//!
//! Each platform puts them somewhere else. The desktop asks where with a
//! file dialog and writes them itself. Android hands them to the share sheet,
//! from which they are saved to "Files", sent, or put on a drive. The browser
//! offers each as a download. This module is the one place that knows which,
//! so that a component asks for a file to be saved and does not have to.
//!
//! Saving is two steps, because on the desktop the destination is chosen
//! first: it is the one step that can be cancelled, and a deck nobody asked
//! to keep should not be built. [`ask_for_file`] or [`ask_for_folder`] gives
//! a [`Destination`], and [`deliver`] puts the files there. [`save_file`]
//! does both for a single file whose bytes are already there.

/// A file to be saved: its name, with extension, and its bytes.
#[derive(Debug, Clone)]
pub struct OutgoingFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Where files are to go, once the user has said.
#[derive(Debug, Clone)]
pub enum Destination {
    /// The file the desktop's dialog named. Only the first file goes there.
    #[cfg(feature = "desktop")]
    File(std::path::PathBuf),
    /// The folder the desktop's dialog chose. Every file goes in it, under
    /// its own name.
    #[cfg(feature = "desktop")]
    Folder(std::path::PathBuf),
    /// Wherever the platform puts files: the share sheet or the downloads.
    #[cfg_attr(
        feature = "desktop",
        allow(dead_code, reason = "no desktop dialog leads here")
    )]
    Platform,
}

/// Why files could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum DeliverError {
    /// A file could not be written where the user pointed.
    #[cfg(feature = "desktop")]
    #[error("{path} could not be written: {source}")]
    Write {
        path: String,
        source: std::io::Error,
    },
    /// The platform did not take the files.
    #[cfg(not(feature = "desktop"))]
    #[error("{0}")]
    Platform(String),
}

impl DeliverError {
    /// The file that could not be written, if it was one file.
    pub fn path(&self) -> &str {
        match self {
            #[cfg(feature = "desktop")]
            DeliverError::Write { path, .. } => path,
            #[cfg(not(feature = "desktop"))]
            DeliverError::Platform(_) => "",
        }
    }

    /// What went wrong, without the path.
    pub fn reason(&self) -> String {
        match self {
            #[cfg(feature = "desktop")]
            DeliverError::Write { source, .. } => source.to_string(),
            #[cfg(not(feature = "desktop"))]
            DeliverError::Platform(reason) => reason.clone(),
        }
    }
}

/// Asks where one file called `name` should go.
///
/// `None` when the user closed the dialog — not a failure, and nothing to
/// say. Without a dialog the answer is always the platform.
pub fn ask_for_file(name: &str) -> Option<Destination> {
    #[cfg(feature = "desktop")]
    {
        rfd::FileDialog::new()
            .set_file_name(name)
            .save_file()
            .map(Destination::File)
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = name;
        Some(Destination::Platform)
    }
}

/// Asks for a folder to put several files in, with `title` on the dialog.
pub fn ask_for_folder(title: &str) -> Option<Destination> {
    #[cfg(feature = "desktop")]
    {
        rfd::FileDialog::new()
            .set_title(title)
            .pick_folder()
            .map(Destination::Folder)
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = title;
        Some(Destination::Platform)
    }
}

/// Puts `files` at `destination`, and says how many went.
///
/// `share_title` is what the share sheet is headed with, where there is one.
pub fn deliver(
    destination: Destination,
    files: Vec<OutgoingFile>,
    share_title: &str,
) -> Result<usize, DeliverError> {
    match destination {
        #[cfg(feature = "desktop")]
        Destination::File(path) => {
            let Some(file) = files.into_iter().next() else {
                return Ok(0);
            };
            write(&path, &file.bytes)?;
            Ok(1)
        }
        #[cfg(feature = "desktop")]
        Destination::Folder(folder) => {
            for file in &files {
                write(&folder.join(&file.name), &file.bytes)?;
            }
            Ok(files.len())
        }
        Destination::Platform => to_the_platform(files, share_title),
    }
}

/// Asks where one file should go and puts it there.
///
/// `Ok(true)` when it was saved, `Ok(false)` when the user closed the file
/// dialog.
pub fn save_file(file: OutgoingFile, share_title: &str) -> Result<bool, DeliverError> {
    let Some(destination) = ask_for_file(&file.name) else {
        return Ok(false);
    };
    deliver(destination, vec![file], share_title)?;
    Ok(true)
}

#[cfg(feature = "desktop")]
fn write(path: &std::path::Path, bytes: &[u8]) -> Result<(), DeliverError> {
    std::fs::write(path, bytes).map_err(|source| DeliverError::Write {
        path: path.display().to_string(),
        source,
    })
}

/// On the desktop nothing leads here: every file is written where a dialog
/// pointed.
#[cfg(feature = "desktop")]
fn to_the_platform(files: Vec<OutgoingFile>, _share_title: &str) -> Result<usize, DeliverError> {
    Ok(files.len())
}

/// Android: the share sheet. The web view would drop a download without a
/// word. See [`crate::logic::android_share`].
#[cfg(all(not(feature = "desktop"), target_os = "android"))]
fn to_the_platform(files: Vec<OutgoingFile>, share_title: &str) -> Result<usize, DeliverError> {
    let count = files.len();
    let shared = files
        .into_iter()
        .map(|file| crate::logic::android_share::SharedFile {
            name: file.name,
            bytes: file.bytes,
        })
        .collect();
    crate::logic::android_share::share(shared, share_title).map_err(DeliverError::Platform)?;
    Ok(count)
}

/// The browser: each file travels into the page as base64 and leaves it as a
/// download.
#[cfg(all(not(feature = "desktop"), not(target_os = "android")))]
fn to_the_platform(files: Vec<OutgoingFile>, _share_title: &str) -> Result<usize, DeliverError> {
    use base64::Engine as _;
    use dioxus::prelude::*;

    let count = files.len();
    for file in files {
        let encode = |error: serde_json::Error| DeliverError::Platform(error.to_string());
        let name = serde_json::to_string(&file.name).map_err(encode)?;
        let data =
            serde_json::to_string(&base64::engine::general_purpose::STANDARD.encode(&file.bytes))
                .map_err(encode)?;

        // Not `spawn`: that ends with the dialog the export was started from,
        // which closes as soon as this has said that all is well.
        dioxus::dioxus_vdom::spawn_forever(async move {
            let js = format!(
                r#"
                (function() {{
                    const raw = atob({data});
                    const bytes = new Uint8Array(raw.length);
                    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                    const blob = new Blob([bytes], {{ type: 'application/octet-stream' }});
                    const url = URL.createObjectURL(blob);
                    const link = document.createElement('a');
                    link.href = url;
                    link.download = {name};
                    document.body.appendChild(link);
                    link.click();
                    document.body.removeChild(link);
                    URL.revokeObjectURL(url);
                }})();
                "#
            );
            let _ = document::eval(&js).await;
        });
    }
    Ok(count)
}

#[cfg(all(test, feature = "desktop"))]
mod tests {
    use super::*;

    #[test]
    fn a_folder_gets_every_file_under_its_own_name() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let files = vec![
            OutgoingFile {
                name: "a.txt".to_string(),
                bytes: b"one".to_vec(),
            },
            OutgoingFile {
                name: "b.txt".to_string(),
                bytes: b"two".to_vec(),
            },
        ];
        let count =
            deliver(Destination::Folder(folder.path().to_path_buf()), files, "").expect("written");
        assert_eq!(count, 2);
        assert_eq!(
            std::fs::read(folder.path().join("a.txt")).ok(),
            Some(b"one".to_vec())
        );
        assert_eq!(
            std::fs::read(folder.path().join("b.txt")).ok(),
            Some(b"two".to_vec())
        );
    }

    #[test]
    fn a_file_destination_takes_the_first_file_only() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("chosen.txt");
        let files = vec![
            OutgoingFile {
                name: "first.txt".to_string(),
                bytes: b"first".to_vec(),
            },
            OutgoingFile {
                name: "second.txt".to_string(),
                bytes: b"second".to_vec(),
            },
        ];
        let count = deliver(Destination::File(path.clone()), files, "").expect("written");
        assert_eq!(count, 1);
        assert_eq!(std::fs::read(&path).ok(), Some(b"first".to_vec()));
        assert!(!folder.path().join("second.txt").exists());
    }

    #[test]
    fn a_file_that_cannot_be_written_names_its_path() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("missing").join("file.txt");
        let error = deliver(
            Destination::File(path.clone()),
            vec![OutgoingFile {
                name: "file.txt".to_string(),
                bytes: Vec::new(),
            }],
            "",
        )
        .expect_err("the folder does not exist");
        assert_eq!(error.path(), path.display().to_string());
    }
}
