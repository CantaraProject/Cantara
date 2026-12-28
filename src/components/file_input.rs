//! Choosing files in the page, on every platform.
//!
//! Dioxus puts itself between a file field and the web view: it stops the
//! click and asks the program to open a file dialog. On Android it has none
//! and answers that nothing was chosen, so the field does nothing at all.
//!
//! The web view can do it, though. There, the click is kept from Dioxus, the
//! web view opens Android's own file picker, and what was chosen is carried
//! over in pieces and put into a folder of the app. The page is the only one
//! that may read it: what the picker hands out is not a path.

use dioxus::html::FileData;
use dioxus::prelude::*;

/// A field for files. `onfiles` gets them once they can be read; an empty
/// list when the choice was taken back.
#[component]
pub fn FileInput(
    id: Option<String>,
    accept: Option<String>,
    #[props(default)] multiple: bool,
    #[props(default)] disabled: bool,
    onfiles: EventHandler<Vec<FileData>>,
) -> Element {
    #[cfg(not(target_arch = "wasm32"))]
    if picked::BY_THE_PAGE {
        return rsx! {
            picked::PageFileInput { id, accept, multiple, disabled, onfiles }
        };
    }
    rsx! {
        input {
            id,
            r#type: "file",
            accept,
            multiple,
            disabled,
            onchange: move |event: Event<FormData>| onfiles.call(event.files()),
        }
    }
}

/// Files that lie on this computer, as if a field had been given them.
#[cfg(not(target_arch = "wasm32"))]
pub fn files_on_disk(paths: Vec<std::path::PathBuf>) -> Vec<FileData> {
    paths
        .into_iter()
        .map(|path| FileData::new(picked::PickedFile(path)))
        .collect()
}

/// The way round Dioxus. Built for every platform with a file system, so that
/// it is checked everywhere, and used on Android.
#[cfg(not(target_arch = "wasm32"))]
mod picked {
    use super::*;
    use axum::body::Bytes;
    use base64::Engine as _;
    use dioxus::CapturedError;
    use dioxus::html::NativeFileData;
    use rust_i18n::t;
    use serde::Deserialize;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::pin::Pin;

    pub(super) const BY_THE_PAGE: bool = cfg!(target_os = "android");

    const SCRIPT: &str = include_str!("../../assets/file_input.js");

    /// What `file_input.js` says.
    #[derive(Deserialize)]
    #[serde(tag = "say", rename_all = "lowercase")]
    pub(super) enum Said {
        /// Files were chosen, and will follow.
        Begin,
        File {
            name: String,
        },
        /// The next piece of the file, as base64.
        Piece {
            data: String,
        },
        End,
        Failed {
            reason: String,
        },
    }

    #[component]
    pub(super) fn PageFileInput(
        id: Option<String>,
        accept: Option<String>,
        multiple: bool,
        disabled: bool,
        onfiles: EventHandler<Vec<FileData>>,
    ) -> Element {
        let handle = use_hook(|| uuid::Uuid::new_v4().to_string());
        let mut problem: Signal<Option<String>> = use_signal(|| None);
        let mut busy = use_signal(|| false);
        let mut folder: Signal<Option<tempfile::TempDir>> = use_signal(|| None);

        let listen = {
            let handle = handle.clone();
            move |_| {
                let script = SCRIPT.replace("__HANDLE__", &handle);
                spawn(async move {
                    let mut page = document::eval(&script);
                    let mut arriving = Arriving::default();
                    // Ends with the field, which takes this task with it.
                    while let Ok(said) = page.recv::<Said>().await {
                        match arriving.take(said) {
                            Ok(Step::Begun) => {
                                problem.set(None);
                                busy.set(true);
                                onfiles.call(Vec::new());
                            }
                            Ok(Step::More) => {}
                            Ok(Step::Done(files, kept)) => {
                                busy.set(false);
                                // The files of the choice before go now, when
                                // nobody has them any more.
                                folder.set(kept);
                                onfiles.call(files.into_iter().map(FileData::new).collect());
                            }
                            Err(reason) => {
                                log::error!("the chosen files could not be read: {reason}");
                                arriving = Arriving::default();
                                busy.set(false);
                                problem.set(Some(reason));
                            }
                        }
                        // One piece at a time: a video need not fit into memory.
                        if page.send(problem.peek().is_none()).is_err() {
                            break;
                        }
                    }
                });
            }
        };

        rsx! {
            input {
                id,
                "data-file-input": "{handle}",
                r#type: "file",
                accept,
                multiple,
                disabled: disabled || busy(),
                onmounted: listen,
            }
            if busy() {
                small { aria_busy: "true", {t!("file_input.reading").to_string()} }
            }
            if let Some(reason) = problem() {
                small { role: "alert", {t!("file_input.failed", reason = reason).to_string()} }
            }
        }
    }

    pub(super) enum Step {
        Begun,
        More,
        Done(Vec<PickedFile>, Option<tempfile::TempDir>),
    }

    /// The files on their way from the page into a folder.
    #[derive(Default)]
    pub(super) struct Arriving {
        folder: Option<tempfile::TempDir>,
        files: Vec<PickedFile>,
        open: Option<std::fs::File>,
    }

    impl Arriving {
        pub(super) fn take(&mut self, said: Said) -> Result<Step, String> {
            let text = |error: std::io::Error| error.to_string();
            match said {
                Said::Begin => {
                    let base = crate::logic::disk_cache::root()
                        .ok_or_else(|| "there is no folder for them".to_string())?;
                    std::fs::create_dir_all(&base).map_err(text)?;
                    let folder = tempfile::Builder::new()
                        .prefix("picked-")
                        .tempdir_in(base)
                        .map_err(text)?;
                    *self = Arriving {
                        folder: Some(folder),
                        ..Arriving::default()
                    };
                    Ok(Step::Begun)
                }
                Said::File { name } => {
                    let folder = self.folder.as_ref().ok_or("nothing was begun")?;
                    // A folder for each: two may go by the same name.
                    let place = folder.path().join(self.files.len().to_string());
                    std::fs::create_dir_all(&place).map_err(text)?;
                    let path = place.join(safe_name(&name));
                    self.open = Some(std::fs::File::create(&path).map_err(text)?);
                    self.files.push(PickedFile(path));
                    Ok(Step::More)
                }
                Said::Piece { data } => {
                    let bytes = base64::engine::general_purpose::STANDARD
                        .decode(data)
                        .map_err(|error| error.to_string())?;
                    let file = self.open.as_mut().ok_or("no file was begun")?;
                    file.write_all(&bytes).map_err(text)?;
                    Ok(Step::More)
                }
                Said::End => {
                    let done = std::mem::take(self);
                    Ok(Step::Done(done.files, done.folder))
                }
                Said::Failed { reason } => Err(reason),
            }
        }
    }

    /// The name without what would lead out of the folder.
    fn safe_name(name: &str) -> String {
        let name = name.replace(['/', '\\', '\0'], "-");
        match name.trim_matches('.').is_empty() {
            true => "file".to_string(),
            false => name,
        }
    }

    /// A file that was carried over.
    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct PickedFile(pub(super) PathBuf);

    impl PickedFile {
        fn about(&self) -> Option<std::fs::Metadata> {
            std::fs::metadata(&self.0).ok()
        }
    }

    fn read(path: &Path) -> Result<Bytes, CapturedError> {
        Ok(Bytes::from(std::fs::read(path)?))
    }

    impl NativeFileData for PickedFile {
        fn name(&self) -> String {
            self.0
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        }

        fn size(&self) -> u64 {
            self.about().map_or(0, |about| about.len())
        }

        fn last_modified(&self) -> u64 {
            self.about()
                .and_then(|about| about.modified().ok())
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |duration| duration.as_secs())
        }

        fn path(&self) -> PathBuf {
            self.0.clone()
        }

        fn content_type(&self) -> Option<String> {
            None
        }

        fn read_bytes(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<Bytes, CapturedError>> + 'static>> {
            let path = self.0.clone();
            Box::pin(async move { read(&path) })
        }

        fn byte_stream(
            &self,
        ) -> Pin<Box<dyn futures_util::Stream<Item = Result<Bytes, CapturedError>> + 'static + Send>>
        {
            let path = self.0.clone();
            Box::pin(futures_util::stream::once(async move { read(&path) }))
        }

        fn read_string(
            &self,
        ) -> Pin<Box<dyn Future<Output = Result<String, CapturedError>> + 'static>> {
            let path = self.0.clone();
            Box::pin(async move { Ok(std::fs::read_to_string(path)?) })
        }

        fn inner(&self) -> &dyn std::any::Any {
            &self.0
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn said(json: serde_json::Value) -> Said {
            serde_json::from_value(json).expect("the page says it like this")
        }

        /// Two files of the same name, one of them in two pieces, arrive as
        /// they were and are gone with their folder.
        #[test]
        fn files_arrive_as_they_were() {
            let mut arriving = Arriving::default();
            let mut done = None;
            for message in [
                serde_json::json!({ "say": "begin" }),
                serde_json::json!({ "say": "file", "name": "a.song" }),
                serde_json::json!({ "say": "piece", "data": "QW1h" }),
                serde_json::json!({ "say": "piece", "data": "emluZw==" }),
                serde_json::json!({ "say": "file", "name": "a.song" }),
                serde_json::json!({ "say": "end" }),
            ] {
                if let Step::Done(files, folder) = arriving.take(said(message)).expect("taken") {
                    done = Some((files, folder));
                }
            }
            let (files, folder) = done.expect("it ended");
            let names: Vec<String> = files.iter().map(|file| file.name()).collect();
            assert_eq!(names, ["a.song", "a.song"]);
            assert_eq!(
                std::fs::read(files[0].path()).ok(),
                Some(b"Amazing".to_vec())
            );
            assert_eq!(files[1].size(), 0);
            drop(folder);
            assert!(!files[0].path().exists());
        }

        #[test]
        fn a_name_leads_nowhere() {
            assert_eq!(safe_name("../../settings.json"), "..-..-settings.json");
            assert_eq!(safe_name(".."), "file");
            assert_eq!(safe_name(""), "file");
        }

        #[test]
        fn a_piece_without_a_file_is_refused() {
            let piece = serde_json::json!({ "say": "piece", "data": "QQ==" });
            assert!(Arriving::default().take(said(piece)).is_err());
            let failed = serde_json::json!({ "say": "failed", "reason": "gone" });
            assert!(Arriving::default().take(said(failed)).is_err());
        }
    }
}
