//! Editing a text-based element as its source.

use super::editing::{OpenElement, said};
use super::song_view::{SongNotation, SongText};
use crate::logic::presentation::markdown_to_html;
use crate::logic::sourcefiles::{SourceFile, read_source_file};
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// Which kind of document a [`TextEditor`] is editing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum EditorKind {
    Song,
    Markdown,
}

/// Editing a text-based element, with the result shown as it is typed.
///
/// The source stays the thing being edited — for a song that is the `song.yml`
/// with its voices and lyrics — and everything to the right of it is derived
/// from that source on every keystroke: the song library parses it, reports
/// what is wrong, and engraves what is right. So the notation is never
/// something to maintain by hand; it is what the words and voices *mean*.
#[component]
pub(super) fn TextEditor(file: SourceFile, kind: EditorKind) -> Element {
    let mut draft = use_signal(|| read_source_file(&file).unwrap_or_default());
    let mut status: Signal<Option<String>> = use_signal(|| None);
    let open_element: OpenElement = use_context();
    // The name and the text the draft was made from.
    let mut basis: Signal<Option<(String, String)>> = use_signal(|| None);

    // Re-read when the user opens a different element — but not when it is the
    // same one from somewhere else, as after a change has reached a server:
    // what has been typed since would be lost.
    use_effect(use_reactive!(|file| {
        let read = (
            file.file_name().to_string(),
            read_source_file(&file).unwrap_or_default(),
        );
        if basis.peek().as_ref() == Some(&read) {
            return;
        }
        draft.set(read.1.clone());
        basis.set(Some(read));
        status.set(None);
    }));

    // Any of the copies may be on its way to a server.
    let copies = open_element.library_copies.read().of(&file);

    rsx! {
        div { class: "detail-editor",
            div { class: "detail-editor-source",
                textarea {
                    class: "detail-editor-textarea",
                    spellcheck: false,
                    wrap: "off",
                    value: "{draft}",
                    oninput: move |event| draft.set(event.value()),
                }

                div { class: "detail-editor-actions",
                    button {
                        onclick: {
                            let file = file;
                            move |_| {
                                let file = file.clone();
                                async move {
                                    let content = draft.peek().clone();
                                    match open_element.write(&file, &content).await {
                                        Ok(true) => {
                                            basis.set(Some((file.file_name().to_string(), content)));
                                            status.set(Some(t!("detail.saved").to_string()));
                                        }
                                        Ok(false) => {}
                                        Err(error) => status.set(Some(said(&error))),
                                    }
                                }
                            }
                        },
                        {t!("detail.save").to_string()}
                    }
                    if let Some(message) = status() {
                        span { class: "detail-editor-status", "{message}" }
                    }
                    for path in copies.iter().map(|copy| copy.file.path.to_string_lossy().to_string()) {
                        SyncStatus { key: "{path}", path }
                    }
                }
            }

            div { class: "detail-editor-preview scrollable-container",
                match kind {
                    EditorKind::Markdown => {
                        let html = markdown_to_html(&draft());
                        rsx! { div { class: "detail-markdown", dangerous_inner_html: "{html}" } }
                    }
                    EditorKind::Song => rsx! {
                        SongDraftPreview { file_name: file.file_name().to_string(), source: draft() }
                    },
                }
            }
        }
    }
}

/// What the song source currently says — or what is wrong with it.
#[component]
fn SongDraftPreview(file_name: String, source: String) -> Element {
    let parsed: Memo<Result<Song, String>> = use_memo(use_reactive!(|(file_name, source)| {
        crate::logic::export::song_from_content(&file_name, &source)
            .map_err(|error| format!("{error:?}"))
    }));

    rsx! {
        match &*parsed.read() {
            Err(error) => rsx! {
                div { class: "detail-error", role: "alert",
                    strong { {t!("detail.parse_failed").to_string()} }
                    pre { "{error}" }
                }
            },
            Ok(song) => rsx! {
                SongNotation { song: song.clone() }
                // A preview of what is being typed on the left, so nothing here
                // is editable — the source is.
                SongText {
                    song: song.clone(),
                    editable: false,
                    on_changed: move |_| {},
                }
            },
        }
    }
}

/// Where a change to a file from a server stands: waiting for the server,
/// refused, or in conflict with somebody else's — with the two ways out of a
/// conflict.
#[component]
fn SyncStatus(path: String) -> Element {
    use crate::logic::server::pending::{self, SyncState};

    let mut state = use_signal(|| pending::state_of(&path));
    let mut library_refresh: crate::logic::states::LibraryRefresh = use_context();
    {
        let path = path.clone();
        use_future(move || {
            let path = path.clone();
            async move {
                loop {
                    let now = pending::state_of(&path);
                    if *state.peek() != now {
                        state.set(now);
                    }
                    crate::logic::timer::sleep(std::time::Duration::from_millis(1000)).await;
                }
            }
        });
    }

    match state() {
        None => rsx! {},
        Some(SyncState::Waiting) => rsx! {
            span { class: "detail-editor-status", { t!("detail.sync_waiting").to_string() } }
        },
        Some(SyncState::Refused) => {
            let reason = pending::all()
                .into_iter()
                .find(|change| change.path == path)
                .and_then(|change| change.refused)
                .unwrap_or_default();
            rsx! { span { class: "detail-editor-status", role: "alert", { reason } } }
        }
        Some(SyncState::Conflict) => {
            let mine = path.clone();
            let theirs = path;
            rsx! {
                div { class: "detail-sync-conflict", role: "alert",
                    p { { t!("detail.sync_conflict").to_string() } }
                    button {
                        class: "smaller-buttons",
                        onclick: move |_| {
                            pending::keep_mine(&mine);
                            state.set(pending::state_of(&mine));
                        },
                        { t!("detail.sync_keep_mine").to_string() }
                    }
                    button {
                        class: "smaller-buttons secondary",
                        onclick: move |_| {
                            pending::take_theirs(&theirs);
                            state.set(None);
                            library_refresh.request();
                        },
                        { t!("detail.sync_take_theirs").to_string() }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list shows a stripped display name, but the importer needs the
    /// suffix to tell a `.song` from a `.song.yml`. Passing the display name
    /// made every song report an unsupported format.
    #[test]
    fn test_the_importer_gets_the_real_file_name() {
        let file = SourceFile {
            name: "Alle Jahre wieder".to_string(),
            path: std::path::PathBuf::from("/lieder/Alle Jahre wieder.song"),
            file_type: crate::logic::sourcefiles::SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };

        assert_eq!(file.file_name(), "Alle Jahre wieder.song");

        // And the display name really would not do.
        assert!(
            crate::logic::export::song_from_content(&file.name, "#title: X\n\nHallo").is_err(),
            "the display name has no suffix, so it cannot select an importer"
        );
        assert!(
            crate::logic::export::song_from_content(file.file_name(), "#title: X\n\nHallo").is_ok(),
            "the real file name has to reach the importer"
        );
    }

    /// The editor's preview is built from the source on every keystroke, so a
    /// half-typed document has to produce a message rather than panic.
    #[test]
    fn test_incomplete_song_source_reports_instead_of_panicking() {
        let broken =
            "version: 0.1\ntitle: Test\nparts:\n  - type: stanza\n    contents:\n      - type: voi";

        let result = crate::logic::export::song_from_content("Test.song.yml", broken);

        assert!(result.is_err(), "a broken draft must not parse as a song");
    }
}
