//! Editing a text-based element as its source.

use super::editing::{OpenElement, said};
use super::song_view::{SongStaff, SongText};
use crate::components::compare_dialog::{CompareDialog, Version};
use crate::components::dialogs::message_box;
use crate::components::unsaved_text::may_leave;
use crate::logic::element_files::is_classic_song;
use crate::logic::library::LibraryCopy;
use crate::logic::presentation::markdown_to_html;
use crate::logic::sourcefiles::{SourceFile, read_source_file};
use crate::logic::unsaved::{UNSAVED, Unsaved};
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
    let mut draft = use_signal(String::new);
    let mut status: Signal<Option<String>> = use_signal(|| None);
    let open_element: OpenElement = use_context();
    // The name and the text the draft was made from.
    let mut basis: Signal<Option<(String, String)>> = use_signal(|| None);
    // Whether the unsaved text there is was typed into this editor.
    let mut mine = use_signal(|| false);
    // The file as it is now, if it is no longer what the typing began with.
    let mut overtaken_by: Signal<Option<String>> = use_signal(|| None);
    let mut comparing = use_signal(|| false);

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
        // Another element is only opened once the user has let go of what was
        // typed. So whatever is still there belongs to this one, whether it
        // was changed somewhere else, renamed or moved — or left without
        // asking, and come back to.
        let kept = UNSAVED
            .peek()
            .clone()
            .filter(|unsaved| *mine.peek() || unsaved.belongs_to(&file, &read.1));
        if let Some(unsaved) = kept {
            overtaken_by.set(unsaved.is_overtaken_by(&read.1).then(|| read.1.clone()));
            draft.set(unsaved.text);
            mine.set(true);
        } else {
            overtaken_by.set(None);
            draft.set(read.1.clone());
            status.set(None);
        }
        basis.set(Some(read));
    }));

    let typed = {
        let file = file.clone();
        move |text: String| {
            let saved = basis.peek().as_ref().map(|(_, text)| text.clone());
            // Measured against what the typing began with, not against what
            // somebody else has made of the file since.
            if overtaken_by.peek().is_some() {
                if let Some(unsaved) = UNSAVED.write().as_mut() {
                    unsaved.text.clone_from(&text);
                }
            } else {
                *UNSAVED.write() = Unsaved::of(&file, &saved.unwrap_or_default(), &text);
            }
            mine.set(UNSAVED.peek().is_some());
            draft.set(text);
        }
    };
    let unsaved = mine() && UNSAVED.read().is_some();
    let settings = crate::logic::settings::use_settings();

    // Any of the copies may be on its way to a server.
    let copies = open_element.library_copies.read().of(&file);
    // In a folder of this computer: what a server's file is called, and with
    // it the format, is the server's to say.
    let can_be_converted = cfg!(not(target_arch = "wasm32"))
        && is_classic_song(&file)
        && copies
            .iter()
            .any(|copy| copy.origin.writable && !copy.origin.cloud);

    rsx! {
        div { class: "detail-editor",
            div { class: "detail-editor-source",
                textarea {
                    class: "detail-editor-textarea",
                    spellcheck: false,
                    wrap: "off",
                    value: "{draft}",
                    oninput: {
                        let mut typed = typed.clone();
                        move |event: Event<FormData>| typed(event.value())
                    },
                }

                div { class: "detail-editor-actions",
                    button {
                        onclick: {
                            let file = file.clone();
                            move |_| {
                                let file = file.clone();
                                async move {
                                    let content = draft.peek().clone();
                                    match open_element.write(&file, &content).await {
                                        Ok(true) => {
                                            basis.set(Some((file.file_name().to_string(), content)));
                                            *UNSAVED.write() = None;
                                            mine.set(false);
                                            overtaken_by.set(None);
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
                    if can_be_converted {
                        button {
                            id: "convert-song",
                            class: "outline",
                            title: t!("detail.convert_hint").to_string(),
                            onclick: {
                                let file = file.clone();
                                move |_| {
                                    let file = file.clone();
                                    async move {
                                        // With what has been typed, whether it
                                        // was saved before or not.
                                        let content = draft.peek().clone();
                                        match open_element.convert(&file, &content, settings).await {
                                            Ok(true) => {
                                                mine.set(false);
                                                overtaken_by.set(None);
                                                status.set(None);
                                            }
                                            Ok(false) => {}
                                            Err(error) => status.set(Some(said(&error))),
                                        }
                                    }
                                }
                            },
                            {t!("detail.convert").to_string()}
                        }
                    }
                    if unsaved {
                        span { class: "detail-editor-status", {t!("detail.unsaved").to_string()} }
                    } else if let Some(message) = status() {
                        span { class: "detail-editor-status", "{message}" }
                    }
                    for copy in copies {
                        SyncStatus { key: "{copy.file.path.display()}", copy }
                    }
                }

                if let (true, Some(now)) = (unsaved, overtaken_by()) {
                    div { class: "detail-sync-conflict", role: "alert",
                        p { {t!("detail.overtaken").to_string()} }
                        button { class: "smaller-buttons", onclick: move |_| comparing.set(true),
                            {t!("detail.compare").to_string()}
                        }
                    }
                    if comparing() {
                        CompareDialog {
                            title: t!("detail.compare_title", name = file.name).to_string(),
                            file_name: file.file_name().to_string(),
                            left: Version {
                                label: t!("detail.compare_draft").to_string(),
                                text: draft(),
                            },
                            right: Version {
                                label: t!("detail.compare_saved").to_string(),
                                text: now,
                            },
                            on_merged: {
                                let mut typed = typed.clone();
                                move |text: String| {
                                comparing.set(false);
                                // Settled: from here on it is a change to the
                                // file as it is now.
                                overtaken_by.set(None);
                                typed(text);
                            }},
                            on_close: move |()| comparing.set(false),
                        }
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
                SongStaff { song: song.clone() }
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
fn SyncStatus(copy: LibraryCopy) -> Element {
    use crate::logic::server::pending::{self, SyncState};

    let open_element: OpenElement = use_context();
    let path = copy.file.path.to_string_lossy().to_string();
    let mut comparing: Signal<Option<(Version, Version)>> = use_signal(|| None);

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
            let reason = pending::change_of(&path)
                .and_then(|change| change.refused)
                .unwrap_or_default();
            rsx! { span { class: "detail-editor-status", role: "alert", { reason } } }
        }
        Some(SyncState::Conflict) => {
            let mine = path.clone();
            let theirs = path.clone();
            let compared = path.clone();
            let settled = path;
            rsx! {
                div { class: "detail-sync-conflict", role: "alert",
                    p { { t!("detail.sync_conflict").to_string() } }
                    button {
                        class: "smaller-buttons",
                        onclick: {
                            let path = compared.clone();
                            move |_| {
                                let path = path.clone();
                                async move {
                                    match versions_in_conflict(&path).await {
                                        Ok(versions) => comparing.set(versions),
                                        Err(error) => message_box(error).await,
                                    }
                                }
                            }
                        },
                        { t!("detail.compare").to_string() }
                    }
                    button {
                        class: "smaller-buttons secondary",
                        onclick: move |_| {
                            pending::keep_mine(&mine);
                            state.set(pending::state_of(&mine));
                        },
                        { t!("detail.sync_keep_mine").to_string() }
                    }
                    button {
                        class: "smaller-buttons secondary",
                        onclick: move |_| {
                            let theirs = theirs.clone();
                            async move {
                                // What is typed here goes with the version it
                                // was typed into.
                                if !may_leave().await {
                                    return;
                                }
                                pending::take_theirs(&theirs);
                                state.set(None);
                                library_refresh.request();
                            }
                        },
                        { t!("detail.sync_take_theirs").to_string() }
                    }
                }
                if let Some((left, right)) = comparing() {
                    CompareDialog {
                        title: t!("detail.compare_title", name = copy.file.name).to_string(),
                        file_name: copy.file.file_name().to_string(),
                        left,
                        right,
                        on_merged: move |text: String| {
                            let path = settled.clone();
                            let copy = copy.clone();
                            async move {
                                comparing.set(None);
                                if !may_leave().await {
                                    return;
                                }
                                // On top of what the server has, so that it is
                                // no conflict any more.
                                pending::keep_mine(&path);
                                if let Err(error) = open_element.write_copy(copy, text).await {
                                    message_box(said(&error)).await;
                                }
                                state.set(pending::state_of(&path));
                            }
                        },
                        on_close: move |()| comparing.set(None),
                    }
                }
            }
        }
    }
}

/// The two versions of a change in conflict: what was written here, and what
/// the server has. `None` if it is not in conflict any more.
async fn versions_in_conflict(path: &str) -> Result<Option<(Version, Version)>, String> {
    let Some((change, theirs)) = crate::logic::server::pending::change_of(path)
        .and_then(|change| change.conflict.map(|theirs| (change, theirs)))
    else {
        return Ok(None);
    };
    let client = crate::logic::server::client_for(change.instance)
        .ok_or_else(|| t!("detail.history_unreachable").to_string())?;
    let text = client
        .content_text(change.tenant, theirs)
        .await
        .map_err(|error| error.to_string())?;
    Ok(Some((
        Version {
            label: t!("detail.compare_mine").to_string(),
            text: change.content,
        },
        Version {
            label: t!("detail.compare_theirs").to_string(),
            text,
        },
    )))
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
