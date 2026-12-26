//! Exporting the selection: the menu, the formats, and where the files go.
//!
//! The selection view offers this; what a format *is* and how a document is
//! built lives in [`crate::logic::export`] and [`crate::logic::pptx`]. What is
//! left here is the part that needs a user: which format they picked, where
//! the file should go, and what to tell them when it did not work.
//!
//! Saving differs per platform and that is the reason this is not one
//! function: the desktop opens a file dialog, every other build hands the file
//! to the platform as a download.

use super::{
    ExportError, ExportFormat, ExportedFile, SelectedItemRepresentation, Song, SourceFile,
    SourceFileType, song_from_content,
};
use crate::logic::export::ExportCategory;
use crate::logic::outgoing_files::{self, OutgoingFile};
use crate::logic::paper::Paper;
use crate::logic::pptx::{
    DeckChapter, Originals, PptxConversion, StaffDrawing, deck_from_chapters,
};
use crate::logic::selection_io::{
    SelectionFile, SelectionFormat, SelectionIoError, write_selection,
};
use crate::logic::settings::{Settings, use_settings};
use crate::logic::transposition;
use dioxus::prelude::*;
use rust_i18n::t;
use std::collections::HashMap;

rust_i18n::i18n!("locales", fallback = "en");

const PPTX_EXPORT_JS: &str = include_str!("../../../assets/pptx_export_inline.js");
/// PptxGenJS is bundled from `node_modules` so that an export works offline.
///
/// Minification has to stay off: the bundle publishes itself with a top-level
/// `var PptxGenJS = ...`, which only becomes a global because a classic script
/// puts its `var`s on `window`. The minifier renames it — the file then loads
/// without error and registers nothing at all.
#[cfg(not(target_arch = "wasm32"))]
const PPTXGEN_LIB: Asset = asset!(
    "/node_modules/pptxgenjs/dist/pptxgen.bundle.js",
    AssetOptions::js().with_minify(false)
);
/// The web build has no `node_modules`, so it takes the library from a CDN.
#[cfg(target_arch = "wasm32")]
const PPTXGEN_CDN_LIB: &str = "https://cdn.jsdelivr.net/npm/pptxgenjs@4.0.1/dist/pptxgen.bundle.js";

/// Read and parse every song of the selection, each in the key it is shown in:
/// the one chosen for the element, or else the one the settings keep for it.
///
/// Items that are not songs — pictures, PDFs, Markdown — are skipped rather
/// than reported: a selection usually mixes them, and the user asked to export
/// the songs.
fn songs_of_selection(
    selected_items: &[SelectedItemRepresentation],
    settings: &Settings,
) -> Result<Vec<Song>, ExportError> {
    transposition::with_saved(selected_items, settings)
        .iter()
        .filter(|item| item.source_file.file_type == SourceFileType::Song)
        .map(|item| {
            let content = read_source_file_content(&item.source_file)?;
            let mut song = song_from_content(item.source_file.file_name(), &content)?;
            transposition::apply(&mut song, item.song_options.transpose.unwrap_or(0));
            Ok(song)
        })
        .collect()
}

fn read_source_file_content(source_file: &SourceFile) -> Result<String, ExportError> {
    crate::logic::sourcefiles::read_source_file(source_file).map_err(|error| {
        ExportError::Unreadable {
            name: source_file.name.clone(),
            reason: error.to_string(),
        }
    })
}

/// The same for an error from [`crate::logic::selection_io`].
///
/// Its errors carry their parameters rather than their sentence, so that the
/// module stays free of anything to do with views; putting them in is this
/// side's job.
fn selection_error_message(error: &SelectionIoError) -> String {
    let (key, parameters) = error.message_key();
    let mut message = t!(key).to_string();
    for (name, value) in parameters {
        message = message.replace(&format!("%{{{name}}}"), &value);
    }
    message
}

/// Turn an [`ExportError`] into a message in the user's language.
pub(crate) fn export_error_message(error: &ExportError) -> String {
    match error {
        ExportError::NoSongs => t!("selection.export_error_no_songs").to_string(),
        ExportError::Unreadable { name, reason } => t!(
            "selection.export_error_unreadable",
            name = name,
            reason = reason
        )
        .to_string(),
        ExportError::UnsupportedFormat { name } => {
            t!("selection.export_error_unsupported", name = name).to_string()
        }
        ExportError::Unparsable { name, reason } => t!(
            "selection.export_error_unparsable",
            name = name,
            reason = reason
        )
        .to_string(),
        ExportError::SongFailed { title, reason } => t!(
            "selection.export_error_song_failed",
            title = title,
            reason = reason
        )
        .to_string(),
        ExportError::Render(reason) => {
            t!("selection.export_error_render", reason = reason).to_string()
        }
        ExportError::Write { path, reason } => {
            t!("selection.export_error_write", path = path, reason = reason).to_string()
        }
    }
}

/// How a save attempt ended.
enum SaveOutcome {
    /// Files were written.
    Written(usize),
    /// The user closed the file dialog without choosing.
    Cancelled,
}

/// Write the rendered files, asking the user where they should go.
///
/// A format that produces one file per song asks for a folder; a single
/// document asks for a file name. Where a platform has no dialog, the files
/// go wherever it puts files — see [`outgoing_files`].
fn save_exported_files(
    files: &[ExportedFile],
    format: ExportFormat,
) -> Result<SaveOutcome, ExportError> {
    let outgoing: Vec<OutgoingFile> = files
        .iter()
        .map(|file| OutgoingFile {
            name: format!("{}.{}", file.name, format.extension()),
            bytes: file.content.clone().into_bytes(),
        })
        .collect();
    let Some(first) = outgoing.first() else {
        return Ok(SaveOutcome::Written(0));
    };

    let destination = if format.one_file_per_song() && outgoing.len() > 1 {
        outgoing_files::ask_for_folder(&t!("selection.export_choose_folder"))
    } else {
        outgoing_files::ask_for_file(&first.name)
    };
    let Some(destination) = destination else {
        return Ok(SaveOutcome::Cancelled);
    };

    let count = outgoing_files::deliver(destination, outgoing, &t!("selection.export")).map_err(
        |error| ExportError::Write {
            path: error.path().to_string(),
            reason: error.reason(),
        },
    )?;
    Ok(SaveOutcome::Written(count))
}

/// Writes the current selection as a PowerPoint deck.
///
/// The file is built by PptxGenJS from the deck description in
/// [`crate::logic::pptx`], so no native PowerPoint library is needed.
///
/// The bytes come back to Rust and go wherever the platform puts files, as
/// the text formats do — see [`outgoing_files`]. Not PptxGenJS's own
/// download: the desktop WebView drops the `<a download>` click without an
/// error, so the export reports success and produces no file.
fn export_pptx(
    conversion: &PptxConversion,
    file_name: &str,
    mut message: Signal<Option<String>>,
    mut close_dialog: Signal<bool>,
) {
    // The destination first: it is the one step that can be cancelled, and
    // doing it before the work avoids building a deck nobody asked to keep.
    let Some(destination) = outgoing_files::ask_for_file(file_name) else {
        return;
    };

    let Ok(deck_json) = serde_json::to_string(&conversion.deck) else {
        message.set(Some(
            t!("selection.export_error_render", reason = "deck").to_string(),
        ));
        return;
    };
    let Ok(url_json) = serde_json::to_string(&pptxgen_url()) else {
        return;
    };

    let script = PPTX_EXPORT_JS
        .replace("__DECK__", &deck_json)
        .replace("__PPTXGEN_URL__", &url_json);

    // The task below outlives the borrow.
    let file_name = file_name.to_string();
    let taken_over = conversion.taken_over.clone();

    spawn(async move {
        // The shim returns `{ok, error, data}`; anything else means the
        // evaluation itself broke. Either way the user hears about it — a file
        // that never arrives is otherwise indistinguishable from a dead button.
        let outcome = match document::eval(&script).await {
            Ok(value) => {
                if value.get("ok").and_then(|ok| ok.as_bool()) == Some(true) {
                    Ok(value
                        .get("data")
                        .and_then(|data| data.as_str())
                        .unwrap_or_default()
                        .to_string())
                } else {
                    Err(value
                        .get("error")
                        .and_then(|error| error.as_str())
                        .unwrap_or("unknown")
                        .to_string())
                }
            }
            Err(error) => Err(format!("{error:?}")),
        };

        let outcome = outcome.and_then(|data| {
            let bytes = crate::logic::pptx::with_originals(decode_deck(&data)?, &taken_over)?;
            outgoing_files::deliver(
                destination,
                vec![OutgoingFile {
                    name: file_name,
                    bytes,
                }],
                &t!("selection.export"),
            )
            .map_err(|error| error.to_string())
        });

        match outcome {
            Ok(_) => close_dialog.set(false),
            Err(reason) => {
                log::error!("could not write the PowerPoint file: {reason}");
                message.set(Some(
                    t!("selection.export_error_render", reason = reason).to_string(),
                ));
            }
        }
    });
}

/// Writes the current selection as a PDF.
///
/// Typst is quick, but a service with many pictures takes it seconds, and the
/// window must not stand still for that long.
#[cfg(not(target_arch = "wasm32"))]
fn export_pdf(
    conversion: &PptxConversion,
    paper: Option<Paper>,
    file_name: &str,
    mut message: Signal<Option<String>>,
    mut close_dialog: Signal<bool>,
    mut writing: Signal<bool>,
) {
    let Some(destination) = outgoing_files::ask_for_file(file_name) else {
        return;
    };
    let file_name = file_name.to_string();
    let deck = conversion.deck.clone();
    let (tell, told) = futures_channel::oneshot::channel();
    let started = std::thread::Builder::new()
        .name("cantara-pdf".to_string())
        .spawn(move || {
            // Nobody left to tell: the dialog was closed meanwhile.
            let _ = tell.send(crate::logic::typst_pdf::pdf_of(
                &deck,
                paper.map(|paper| paper.points(true)),
            ));
        });
    if let Err(error) = started {
        message.set(Some(
            t!("selection.export_error_render", reason = error.to_string()).to_string(),
        ));
        return;
    }
    writing.set(true);

    spawn(async move {
        let outcome = told
            .await
            .unwrap_or_else(|_| Err("the PDF was given up".to_string()))
            .and_then(|bytes| {
                let file = OutgoingFile {
                    name: file_name,
                    bytes,
                };
                outgoing_files::deliver(destination, vec![file], &t!("selection.export"))
                    .map_err(|error| error.to_string())
            });
        writing.set(false);
        match outcome {
            Ok(_) => close_dialog.set(false),
            Err(reason) => {
                log::error!("could not write the PDF: {reason}");
                message.set(Some(
                    t!("selection.export_error_render", reason = reason).to_string(),
                ));
            }
        }
    });
}

/// The deck PptxGenJS produced, from the base64 it hands back.
///
/// An export that produced nothing says so: an empty file is one PowerPoint
/// cannot open, and it would be left behind looking like a deck.
fn decode_deck(base64_data: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;

    if base64_data.is_empty() {
        return Err("PptxGenJS returned no data".to_string());
    }
    base64::engine::general_purpose::STANDARD
        .decode(base64_data)
        .map_err(|error| error.to_string())
}

/// Writes a selection file wherever the platform puts files.
fn save_selection_file(file: &SelectionFile) -> Result<SaveOutcome, String> {
    let outgoing = OutgoingFile {
        name: file.name.clone(),
        bytes: file.bytes.clone(),
    };
    match outgoing_files::save_file(outgoing, &t!("selection.export"))
        .map_err(|error| error.to_string())?
    {
        true => Ok(SaveOutcome::Written(1)),
        false => Ok(SaveOutcome::Cancelled),
    }
}

/// Where PptxGenJS is loaded from.
fn pptxgen_url() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        format!("{PPTXGEN_LIB}")
    }
    #[cfg(target_arch = "wasm32")]
    {
        PPTXGEN_CDN_LIB.to_string()
    }
}

/// Copy a string to the system clipboard.
///
/// The desktop build goes through the webview so that the same code path works
/// on every platform Cantara ships on.
fn copy_to_clipboard(text: &str) {
    let Ok(payload) = serde_json::to_string(text) else {
        return;
    };

    spawn(async move {
        let script = format!(
            r#"
            (async function() {{
                const text = {payload};
                try {{
                    await navigator.clipboard.writeText(text);
                }} catch (error) {{
                    // Older webviews have no async clipboard API.
                    const area = document.createElement('textarea');
                    area.value = text;
                    area.style.position = 'fixed';
                    area.style.opacity = '0';
                    document.body.appendChild(area);
                    area.select();
                    document.execCommand('copy');
                    document.body.removeChild(area);
                }}
            }})();
            "#
        );
        let _ = document::eval(&script).await;
    });
}

#[component]
pub(crate) fn ExportMenu(
    /// Signal to control the visibility of the export menu
    show_export_menu: Signal<bool>,
    /// The currently selected items to export
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) -> Element {
    let settings = use_settings();
    // What is being exported. The dialog opens on the running order: it is
    // what a service is put together for, and the one thing that can be
    // opened again afterwards.
    let mut category: Signal<ExportCategory> = use_signal(|| ExportCategory::Selection);
    let mut export_format: Signal<ExportFormat> = use_signal(|| ExportFormat::PlainText);
    let mut template: Signal<String> = use_signal(|| ExportFormat::default_template().to_string());
    let mut copied = use_signal(|| false);

    let song_count = use_memo(move || {
        selected_items
            .read()
            .iter()
            .filter(|item| item.source_file.file_type == SourceFileType::Song)
            .count()
    });

    // The deck and the pictures it carries, when the format is one of slides.
    let Deck {
        conversion,
        preparing,
    } = use_deck(export_format, settings, selected_items);
    // While a PDF is being set, which must not be started twice.
    let writing = use_signal(|| false);

    // The document is rendered as soon as the dialog opens and again whenever
    // the format or the template changes, so the preview always shows what
    // would be saved — and a format that cannot be produced says why instead of
    // doing nothing when the button is pressed.
    let rendered: Memo<Result<Vec<ExportedFile>, String>> = use_memo(move || {
        let format = *export_format.read();

        if format.is_of_slides() {
            return match &*conversion.read() {
                Some(conversion) if !conversion.deck.is_empty() => {
                    let note = if preparing() {
                        t!("selection.export_preparing").to_string()
                    } else {
                        deck_note(conversion, format)
                    };
                    Ok(vec![ExportedFile {
                        name: "cantara-presentation".to_string(),
                        content: format!("{}\n\n{}", note, conversion.deck.to_readable_json()),
                    }])
                }
                _ => Err(export_error_message(&ExportError::NoSongs)),
            };
        }

        let selected = selected_items.read().clone();
        let template = template.read().clone();
        songs_of_selection(&selected, &settings.read())
            .and_then(|songs| format.render_with(&songs, &template))
            .map_err(|error| export_error_message(&error))
    });

    let preview_text = use_memo(move || match &*rendered.read() {
        Ok(files) => files
            .first()
            .map(|file| file.content.clone())
            .unwrap_or_default(),
        Err(message) => message.clone(),
    });

    // Shown in the dialog when a save fails, so the dialog stays open with a
    // reason instead of quietly doing nothing.
    let mut save_error: Signal<Option<String>> = use_signal(|| None);

    // The running order as a file, which is a different thing from the songs
    // as a document — see [`crate::logic::selection_io`].
    let mut selection_format: Signal<SelectionFormat> = use_signal(|| SelectionFormat::CantaraZip);

    // One button exports, whatever the dialog is showing — see the mockup:
    // the user says *what* on the left and confirms at the bottom right. What
    // that means differs per category, and this is where it is decided.
    let handle_export = move |_| {
        save_error.set(None);

        if *category.read() == ExportCategory::Selection {
            let written = write_selection(
                &selected_items.read(),
                *selection_format.read(),
                t!("selection.save_selection_file_name").as_ref(),
                &|file: &SourceFile| crate::logic::sourcefiles::read_source_file_bytes(file),
            );

            let outcome = match written {
                Ok(file) => save_selection_file(&file),
                Err(error) => Err(selection_error_message(&error)),
            };

            match outcome {
                Ok(SaveOutcome::Written(_)) => show_export_menu.set(false),
                Ok(SaveOutcome::Cancelled) => {}
                Err(message) => {
                    log::warn!("the selection could not be saved: {message}");
                    save_error.set(Some(message));
                }
            }
            return;
        }

        let format = *export_format.read();

        if format.is_of_slides() {
            let conversion = conversion.read();
            let Some(conversion) = conversion.as_ref() else {
                return;
            };
            let file_name = format!("cantara-presentation.{}", format.extension());
            #[cfg(not(target_arch = "wasm32"))]
            if format == ExportFormat::Pdf {
                export_pdf(
                    conversion,
                    settings.peek().print.slides,
                    &file_name,
                    save_error,
                    show_export_menu,
                    writing,
                );
                return;
            }
            export_pptx(conversion, &file_name, save_error, show_export_menu);
            return;
        }

        let outcome = match &*rendered.read() {
            Ok(files) => {
                save_exported_files(files, format).map_err(|error| export_error_message(&error))
            }
            Err(message) => Err(message.clone()),
        };

        match outcome {
            Ok(SaveOutcome::Written(count)) => {
                log::info!("exported {count} file(s) as {}", format.id());
                show_export_menu.set(false);
            }
            // Closing the file dialog is not a failure and needs no message.
            Ok(SaveOutcome::Cancelled) => {}
            Err(message) => {
                log::warn!("export failed: {message}");
                save_error.set(Some(message));
            }
        }
    };

    // Whether the button at the bottom could do anything at all.
    let can_export = move || match *category.read() {
        ExportCategory::Selection => !selected_items.read().is_empty(),
        _ => rendered.read().is_ok() && !preparing() && !writing(),
    };

    rsx! {
        div {
            class: "modal-overlay export-menu-overlay",
            onclick: move |_| {
                show_export_menu.set(false);
            },
            div {
                class: "export-menu-modal",
                onclick: move |event: Event<MouseData>| {
                    event.stop_propagation();
                },
                h3 { {t!("selection.export_dialog_title").to_string()} }

                div { class: "export-menu-body",
                    // *What* is being exported, first: sheet music and a
                    // running order are different errands, and the settings
                    // that follow only make sense once that is decided.
                    nav {
                        class: "export-category-list",
                        aria_label: t!("selection.export_dialog_title").to_string(),
                        for option in ExportCategory::ALL {
                            button {
                                r#type: "button",
                                key: "{option.label_key()}",
                                "data-category": option.id(),
                                class: if *category.read() == *option {
                                    "export-category export-category-active"
                                } else {
                                    "export-category"
                                },
                                aria_pressed: (*category.read() == *option).to_string(),
                                onclick: move |_| {
                                    category.set(*option);
                                    // Each category starts on its own first
                                    // format, so what is shown on the right
                                    // always belongs to what is chosen on the
                                    // left.
                                    if let Some(format) = option.first_format() {
                                        export_format.set(format);
                                    }
                                    copied.set(false);
                                    save_error.set(None);
                                },
                                {t!(option.label_key()).to_string()}
                            }
                        }
                    }

                    div { class: "export-category-pane",
                        p { class: "export-category-description",
                            {t!(category.read().description_key()).to_string()}
                        }

                        match *category.read() {
                            ExportCategory::Selection => rsx! {
                                label {
                                    {t!("selection.save_selection_format").to_string()}
                                    select {
                                        value: selection_format.read().id(),
                                        onchange: move |event| {
                                            if let Some(format) = SelectionFormat::of_id(&event.value()) {
                                                selection_format.set(format);
                                            }
                                        },
                                        for format in SelectionFormat::ALL {
                                            option {
                                                value: format.id(),
                                                {t!(format.label_key()).to_string()}
                                            }
                                        }
                                    }
                                }

                                if selection_format.read().holds_only_songs() {
                                    small { {t!("selection.save_selection_songs_only").to_string()} }
                                }

                                p { class: "export-category-summary",
                                    {
                                        t!(
                                            "selection.save_selection_summary",
                                            count = selected_items.read().len(),
                                            songs = song_count(),
                                        )
                                            .to_string()
                                    }
                                }
                            },

                            // Everything else renders a document, so the pane
                            // is the format, whatever that format needs, and
                            // what would come out of it.
                            chosen => rsx! {
                                if chosen.has_format_choice() {
                                    label {
                                        {t!("selection.export_format").to_string()}
                                        select {
                                            value: export_format.read().id(),
                                            onchange: move |event| {
                                                if let Some(format) = ExportFormat::from_id(&event.value()) {
                                                    export_format.set(format);
                                                    copied.set(false);
                                                }
                                            },
                                            for format in chosen.formats() {
                                                option {
                                                    value: format.id(),
                                                    {t!(format.label_key()).to_string()}
                                                }
                                            }
                                        }
                                    }
                                }

                                if export_format.read().is_on_paper() {
                                    PaperOfSlides {}
                                }

                                if export_format.read().needs_template() {
                                    label {
                                        {t!("selection.export_template").to_string()}
                                        textarea {
                                            class: "export-template-input",
                                            rows: "6",
                                            spellcheck: false,
                                            value: "{template}",
                                            oninput: move |event| template.set(event.value()),
                                        }
                                        small { {t!("selection.export_template_hint").to_string()} }
                                    }
                                }

                                if let Ok(files) = &*rendered.read() {
                                    if files.len() > 1 {
                                        small {
                                            {
                                                t!("selection.export_files_note", count = files.len())
                                                    .to_string()
                                            }
                                        }
                                    }
                                }

                                div { class: "export-menu-preview",
                                    label { {t!("selection.export_preview").to_string()} }
                                    textarea {
                                        class: if rendered.read().is_err() { "export-preview-text has-error" } else { "export-preview-text" },
                                        readonly: true,
                                        spellcheck: false,
                                        wrap: "off",
                                        value: "{preview_text}",
                                    }
                                    button {
                                        r#type: "button",
                                        class: "outline",
                                        disabled: rendered.read().is_err(),
                                        onclick: move |_| {
                                            copy_to_clipboard(&preview_text.read());
                                            copied.set(true);
                                        },
                                        if copied() {
                                            {t!("selection.export_copied").to_string()}
                                        } else {
                                            {t!("selection.export_copy").to_string()}
                                        }
                                    }
                                }
                            },
                        }
                    }
                }

                if let Some(message) = save_error() {
                    p { class: "export-save-error", role: "alert", {message} }
                }

                div { class: "export-menu-actions",
                    button {
                        class: "outline secondary",
                        onclick: move |_| {
                            show_export_menu.set(false);
                        },
                        {t!("general.cancel").to_string()}
                    }
                    button {
                        class: "primary",
                        disabled: !can_export(),
                        aria_busy: (preparing() || writing()).to_string(),
                        onclick: handle_export,
                        {t!("selection.export_save").to_string()}
                    }
                }
            }
        }
    }
}

/// The paper the slides are put on.
#[component]
fn PaperOfSlides() -> Element {
    let mut settings = use_settings();
    let chosen = settings.read().print.slides;
    rsx! {
        label {
            {t!("paper.size").to_string()}
            select {
                id: "export-slides-paper",
                onchange: move |event: Event<FormData>| {
                    settings.write().print.slides = Paper::of_id(&event.value());
                    settings.peek().save();
                },
                option { value: "", selected: chosen.is_none(),
                    {t!("paper.as_slides").to_string()}
                }
                for paper in Paper::ALL.iter().copied() {
                    option {
                        key: "{paper.id()}",
                        value: paper.id(),
                        selected: chosen == Some(paper),
                        {t!("paper.slides_on", paper = paper.label()).to_string()}
                    }
                }
            }
        }
    }
}

/// What a deck should carry for the video at `path`: the film itself, or a
/// still of it.
///
/// The film, when PowerPoint can play the format and the file is small enough
/// to travel inside a `.pptx` — a deck that plays the video is what was asked
/// for. Otherwise a frame of it, which is the most a deck can honestly show of
/// a video it cannot play. `None` when neither could be had, and the export
/// then says a video was left out.
///
/// The size limit is not fussiness: the bytes reach PptxGenJS as base64 inside
/// a JSON document, so a hundred-megabyte film is something like a hundred and
/// forty megabytes of text to build, hold and parse. See
/// [`MAX_EMBEDDED_VIDEO_BYTES`](crate::logic::pptx::MAX_EMBEDDED_VIDEO_BYTES).
#[cfg(not(target_arch = "wasm32"))]
async fn video_for_deck(path: &str, format: ExportFormat) -> Option<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

    let small_enough = std::fs::metadata(path)
        .map(|data| data.len() <= crate::logic::pptx::MAX_EMBEDDED_VIDEO_BYTES)
        .unwrap_or(false);

    if format == ExportFormat::Pptx
        && small_enough
        && crate::logic::pptx::powerpoint_can_play(path)
        && let Ok(bytes) = std::fs::read(path)
    {
        let mime = crate::logic::sourcefiles::mime_type_of_video(path);
        return Some(format!("data:{mime};base64,{}", BASE64.encode(&bytes)));
    }

    crate::logic::video::still_frame(path).await
}

/// The web build keeps its library in memory and has no video support yet, so
/// there is nothing to put in a deck.
#[cfg(target_arch = "wasm32")]
async fn video_for_deck(_path: &str, _format: ExportFormat) -> Option<String> {
    None
}

/// What [`use_deck`] keeps.
struct Deck {
    /// The slides as they will be written, or `None` for a format of songs.
    conversion: Memo<Option<PptxConversion>>,
    /// Whether pictures and staves are still being drawn. A file written now
    /// would be without them.
    preparing: ReadSignal<bool>,
}

/// The slides of the running order as a deck, and the pictures it carries.
///
/// The presentation is built once, as a presentation of it would be: from it
/// come the pictures the deck needs, which are rendered in the background (a
/// PDF page, a picture file, a staff, a video or a still of it), and with them
/// the deck is built again. Nothing is built while another format is chosen.
///
/// A slide that is a picture — or a page of a PDF, which is one — cannot be
/// turned into a shape: it has to be *rendered*, and for a PDF that means
/// asking the viewer in the page, which is asynchronous. So the pictures are
/// collected here and handed to the deck builder, which stays a pure
/// translation that can be tested without a browser.
///
/// Nothing has to be on screen for this. The page is drawn beside whatever
/// the window is showing and comes back as a picture, which is what lets a
/// deck be exported without the presentation ever being started.
fn use_deck(
    export_format: Signal<ExportFormat>,
    settings: Signal<Settings>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) -> Deck {
    let mut pictures: Signal<HashMap<String, String>> = use_signal(HashMap::new);
    let mut preparing = use_signal(|| false);
    // Which preparation is the current one. Another format does not wait for
    // the pictures of the one before, which may be other pictures: a film in
    // a PowerPoint file is a still in a PDF.
    let mut preparation = use_signal(|| 0u32);

    let chapters: Memo<Option<Vec<DeckChapter>>> = use_memo(move || {
        if !export_format.read().is_of_slides() {
            return None;
        }
        // The same design and division a presentation would use, so what is
        // exported is what the audience would have seen.
        let settings = settings.read();
        crate::logic::presentation::build_presentation(
            &crate::logic::presentation::with_settings(&selected_items.read(), &settings),
            &settings.default_presentation_design(),
            &settings.default_song_slide_settings(),
            // An export is the projection on paper. What the phones were shown
            // has no bearing on it.
            &crate::logic::stream_view::ViewDefaults::all(&settings),
            &settings.tag_mappings,
        )
        .map(|presentation| {
            presentation
                .presentation
                .iter()
                .map(|chapter| DeckChapter {
                    slides: chapter.slides.clone(),
                    // The element's own, if it was given one.
                    design: chapter
                        .presentation_design_option
                        .clone()
                        .unwrap_or_else(|| settings.default_presentation_design()),
                })
                .collect()
        })
    });

    // Which files can be taken over as they are is looked up in them, so it is
    // done once for a running order and not again when the pictures arrive.
    // Only PowerPoint can take over slides of PowerPoint.
    let originals: Memo<Originals> = use_memo(move || match &*chapters.read() {
        Some(chapters) if *export_format.read() == ExportFormat::Pptx => {
            Originals::among(chapters.iter().flat_map(|chapter| &chapter.slides))
        }
        _ => Originals::default(),
    });

    use_effect(move || {
        let format = *export_format.read();
        let wanted = chapters
            .read()
            .as_ref()
            .map(|chapters| {
                deck_from_chapters(chapters, &HashMap::new(), &originals.read()).pictures
            })
            .unwrap_or_default();
        let current = preparation.peek().wrapping_add(1);
        preparation.set(current);
        pictures.set(HashMap::new());
        preparing.set(!wanted.is_empty());
        spawn(async move {
            let mut ready = HashMap::new();
            for key in wanted {
                let data = picture_for_deck(&key, format).await;
                if *preparation.peek() != current {
                    return;
                }
                if let Some(data) = data {
                    ready.insert(key, data);
                }
            }
            if !ready.is_empty() {
                pictures.set(ready);
            }
            preparing.set(false);
        });
    });

    let conversion = use_memo(move || {
        let chapters = chapters.read();
        Some(deck_from_chapters(
            chapters.as_ref()?,
            &pictures.read(),
            &originals.read(),
        ))
    });

    Deck {
        conversion,
        preparing: preparing.into(),
    }
}

/// What a deck shows for `key`: a PDF names a page, a video is carried whole
/// or as a still, a staff is drawn, and anything else is a picture file.
async fn picture_for_deck(key: &str, format: ExportFormat) -> Option<String> {
    if let Some(drawing) = StaffDrawing::of_key(key) {
        return crate::components::presentation_components::staff_picture(&drawing).await;
    }
    if crate::logic::sourcefiles::SourceFileType::of(key)
        == Some(crate::logic::sourcefiles::SourceFileType::Video)
    {
        return video_for_deck(key, format).await;
    }
    if let Some(place) = crate::logic::office::Place::of(key) {
        return crate::logic::office::viewer::page_picture(
            &place.path,
            place.page,
            place.step,
            crate::logic::pdf::EXPORT_WIDTH,
        )
        .await;
    }
    match crate::logic::pdf::pdf_page_of(key) {
        Some((document, page)) => {
            crate::logic::pdf::page_image(&document, page, crate::logic::pdf::EXPORT_WIDTH).await
        }
        None => crate::logic::images::image_data_url(std::path::Path::new(key)),
    }
}

/// What the preview says above a deck: how many slides, and what could not
/// go into it.
fn deck_note(conversion: &PptxConversion, format: ExportFormat) -> String {
    let count = conversion.deck.slides.len();
    let mut note = match format {
        #[cfg(not(target_arch = "wasm32"))]
        ExportFormat::Pdf => t!("selection.export_pdf_note", count = count),
        _ => t!("selection.export_pptx_note", count = count),
    }
    .to_string();
    // The slides of a PowerPoint file are not in what the preview shows, and
    // are in the file with all they had.
    if !conversion.taken_over.is_empty() {
        note.push('\n');
        note.push_str(&t!(
            "selection.export_pptx_originals_note",
            count = conversion.taken_over.len()
        ));
    }
    // A staff that could not be drawn. Say so rather than let the user
    // discover it in the finished file.
    if conversion.skipped_notation > 0 {
        note.push('\n');
        note.push_str(&t!(
            "selection.export_pptx_notation_note",
            count = conversion.skipped_notation
        ));
    }
    // Otherwise somebody has a deck with blank slides in it without
    // knowing why.
    if conversion.missing_pictures > 0 {
        note.push('\n');
        note.push_str(&t!(
            "selection.export_pptx_pictures_missing",
            count = conversion.missing_pictures
        ));
    }
    // A video that could not be carried at all — unreadable,
    // or too large for a deck and no frame of it could be
    // taken either. The slide is not in the deck, and silence
    // about that is how a service is rehearsed from a file
    // that is missing something.
    if conversion.skipped_videos > 0 {
        note.push('\n');
        note.push_str(&t!(
            "selection.export_pptx_videos_skipped",
            count = conversion.skipped_videos
        ));
    }
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes PptxGenJS produced have to reach the file unchanged — a PPTX
    /// is a ZIP, and one wrong byte makes PowerPoint refuse the whole file.
    #[test]
    fn test_the_decoded_deck_is_kept_verbatim() {
        // A minimal ZIP: the signature PowerPoint looks for first.
        let content = b"PK\x03\x04hello";
        let encoded = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(content)
        };

        let decoded = decode_deck(&encoded).expect("the deck should decode");

        assert_eq!(decoded, content);
        assert_eq!(&decoded[..2], b"PK", "the ZIP signature was mangled");
    }

    /// The sheet music of a running order is in the key each song is sung in,
    /// whether that was chosen for this once or for good.
    #[test]
    fn test_sheet_music_is_in_the_chosen_key() {
        let file = SourceFile {
            name: "Amazing Grace".to_string(),
            path: "testfiles/Amazing Grace.song.yml".into(),
            file_type: SourceFileType::Song,
            md5_hash: None,
            relative_path: None,
        };
        let key_in_score = |chosen: Option<i8>, kept: i8, format: ExportFormat| {
            let mut settings = Settings::default();
            transposition::save(&mut settings, &file, kept);
            let mut item = SelectedItemRepresentation::new_with_sourcefile(file.clone());
            item.song_options.transpose = chosen;
            let songs = songs_of_selection(&[item], &settings).expect("the song can be read");
            let files = format.render(&songs).expect("a score");
            let marker = match format {
                ExportFormat::LilyPond => "\\key",
                _ => "K:",
            };
            let score = files[0].content.clone();
            let line = score.lines().find(|line| line.contains(marker));
            line.expect("a key").trim().to_string()
        };

        let lilypond = |chosen, kept| key_in_score(chosen, kept, ExportFormat::LilyPond);
        assert!(lilypond(None, 0).contains("\\key f \\major"));
        assert!(lilypond(Some(2), 0).contains("\\key g \\major"));
        assert!(lilypond(None, 2).contains("\\key g \\major"));
        // What was chosen for the element counts, also where it is "as written".
        assert!(lilypond(Some(0), 2).contains("\\key f \\major"));
        assert_eq!(key_in_score(Some(2), 0, ExportFormat::Abc), "K:G");
    }

    /// An export that produced nothing must say so instead of leaving a
    /// zero-byte file behind that PowerPoint cannot open.
    #[test]
    fn test_empty_data_is_refused() {
        assert!(decode_deck("").is_err());
    }

    #[test]
    fn test_damaged_data_is_refused() {
        assert!(decode_deck("not base64 !!!").is_err());
    }
}
