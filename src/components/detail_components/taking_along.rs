//! What can be done with the open element beside reading and changing it:
//! putting it into the running order, and exporting it.

use crate::components::note_size::NoteSizeControl;
use crate::components::selection_components::export_ui::export_error_message;
use crate::components::transposition::looked_at;
use crate::components::unsaved_text::may_leave;
use crate::logic::contexts::use_selected_items;
use crate::logic::export::{ExportError, song_from_content};
use crate::logic::outgoing_files::{self, OutgoingFile};
use crate::logic::paper::{Paper, PrintSettings};
use crate::logic::settings::use_settings;
use crate::logic::song_export::{ElementExport, lilypond};
use crate::logic::sourcefiles::{SourceFile, SourceFileType, read_source_file};
use crate::logic::states::SelectedItemRepresentation;
use crate::logic::transposition;
use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// Puts the open element at the end of the running order.
///
/// The running order is not on screen here, so the button says how often the
/// element is in it: that is what shows that the click did something. A song
/// is put there in the key it is looked at in.
#[component]
pub(super) fn AddToSelectionButton(file: SourceFile) -> Element {
    let mut selected_items = use_selected_items();
    let count = selected_items
        .read()
        .iter()
        .filter(|item| item.source_file.path == file.path)
        .count();

    rsx! {
        button {
            id: "detail-add-to-selection",
            class: "outline secondary smaller-buttons",
            title: if count > 0 { t!("detail.in_selection", count = count).to_string() },
            onclick: move |_| {
                let mut item = SelectedItemRepresentation::new_with_sourcefile(file.clone());
                item.song_options.transpose = looked_at(&file);
                selected_items.write().push(item);
            },
            {t!("detail.add_to_selection").to_string()}
            if count > 0 {
                " ({count})"
            }
        }
    }
}

/// Opens the dialog that exports the open element.
#[component]
pub(super) fn ExportButton(file: SourceFile) -> Element {
    // The file it was opened for: the button stays when another is opened.
    let mut open: Signal<Option<SourceFile>> = use_signal(|| None);
    let shown = open().filter(|opened| opened.path == file.path);

    rsx! {
        button {
            id: "detail-export",
            class: "outline secondary smaller-buttons",
            onclick: move |_| {
                let file = file.clone();
                async move {
                    // What is typed and not saved would not be in the export.
                    if may_leave().await {
                        open.set(Some(file));
                    }
                }
            },
            {t!("detail.export").to_string()}
        }
        if let Some(file) = shown {
            ExportDialog { file, on_close: move |()| open.set(None) }
        }
    }
}

/// The song in `file`, moved by `semitones`. `None` if it is not a song.
fn song_of(file: &SourceFile, semitones: i8) -> Result<Option<Song>, ExportError> {
    if file.file_type != SourceFileType::Song {
        return Ok(None);
    }
    let content = read_source_file(file).map_err(|error| ExportError::Unreadable {
        name: file.name.clone(),
        reason: error.to_string(),
    })?;
    let mut song = song_from_content(file.file_name(), &content)?;
    transposition::apply(&mut song, semitones);
    Ok(Some(song))
}

#[component]
fn ExportDialog(file: SourceFile, on_close: EventHandler<()>) -> Element {
    let mut settings = use_settings();
    let mut chosen: Signal<Option<ElementExport>> = use_signal(|| None);
    let mut busy = use_signal(|| false);

    // Read once: the dialog lies over everything that could change it.
    let semitones = use_hook(|| {
        looked_at(&file).unwrap_or_else(|| transposition::saved(&settings.peek(), &file))
    });
    let read = use_hook(|| song_of(&file, semitones).map_err(|error| export_error_message(&error)));
    let has_lilypond = use_hook(|| lilypond::program().is_some());

    // A song that cannot be read is still a file that can be saved.
    let mut message: Signal<Option<String>> = use_signal(|| read.as_ref().err().cloned());
    let song = read.ok().flatten();
    let offered = ElementExport::offered(song.as_ref(), has_lilypond);
    let current = chosen().unwrap_or_else(|| offered[0]);
    let key = song
        .as_ref()
        .filter(|song| current.has_notes() && transposition::is_possible(song))
        .and_then(|song| transposition::key_name(song, 0));
    let print = settings.read().print;
    let mut set_print = move |change: &dyn Fn(&mut PrintSettings)| {
        change(&mut settings.write().print);
        settings.peek().save();
    };
    let title = t!("detail.export_of", name = file.name).to_string();

    let export = move |_| {
        let file = file.clone();
        let song = song.clone();
        async move {
            message.set(None);
            // The destination first: it is the step that can be cancelled.
            let name = current.file_name(&file, song.as_ref());
            let Some(destination) = outgoing_files::ask_for_file(&name) else {
                return;
            };
            busy.set(true);
            let jianpu = settings.peek().jianpu;
            let made = current.make(&file, song.as_ref(), &print, jianpu);
            let outcome = match made.await {
                Ok(made) => deliver(destination, made),
                Err(error) => Err(error),
            };
            busy.set(false);
            match outcome {
                Ok(()) => on_close.call(()),
                Err(error) => {
                    let said = export_error_message(&error);
                    log::warn!("{} could not be exported: {said}", file.name);
                    message.set(Some(said));
                }
            }
        }
    };

    rsx! {
        div {
            class: "modal-overlay export-menu-overlay",
            onclick: move |_| {
                if !busy() {
                    on_close.call(());
                }
            },
            div {
                class: "export-menu-modal element-export",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{title}",
                onclick: move |event: Event<MouseData>| event.stop_propagation(),
                h3 { "{title}" }

                div { class: "export-menu-body",
                    nav { class: "export-category-list", aria_label: "{title}",
                        for option in offered {
                            button {
                                key: "{option.id()}",
                                r#type: "button",
                                "data-export": option.id(),
                                class: if option == current { "export-category export-category-active" } else { "export-category" },
                                aria_pressed: (option == current).to_string(),
                                disabled: busy(),
                                onclick: move |_| {
                                    chosen.set(Some(option));
                                    message.set(None);
                                },
                                {t!(option.label_key()).to_string()}
                            }
                        }
                    }
                    div { class: "export-category-pane",
                        p { class: "export-category-description",
                            {t!(current.description_key()).to_string()}
                        }
                        if let Some(key) = key {
                            p { class: "export-category-summary",
                                {t!("detail.export_key", key = key).to_string()}
                            }
                        }
                        if current.has_pages() {
                            div { class: "grid",
                                label {
                                    {t!("paper.size").to_string()}
                                    select {
                                        id: "export-paper",
                                        onchange: move |event: Event<FormData>| {
                                            if let Some(paper) = Paper::of_id(&event.value()) {
                                                set_print(&|print| print.paper = paper);
                                            }
                                        },
                                        for paper in Paper::ALL.iter().copied() {
                                            option {
                                                key: "{paper.id()}",
                                                value: paper.id(),
                                                selected: paper == print.paper,
                                                {paper.label()}
                                            }
                                        }
                                    }
                                }
                                label {
                                    {t!("paper.orientation").to_string()}
                                    select {
                                        id: "export-orientation",
                                        onchange: move |event: Event<FormData>| {
                                            let landscape = event.value() == "landscape";
                                            set_print(&|print| print.landscape = landscape);
                                        },
                                        option { value: "portrait", selected: !print.landscape,
                                            {t!("paper.portrait").to_string()}
                                        }
                                        option { value: "landscape", selected: print.landscape,
                                            {t!("paper.landscape").to_string()}
                                        }
                                    }
                                }
                            }
                            if current.has_notes() {
                                NoteSizeControl {
                                    size: print.notes,
                                    onchange: move |size: u16| set_print(&|print| print.notes = size),
                                }
                            }
                        }
                    }
                }

                if let Some(message) = message() {
                    p { class: "export-save-error", role: "alert", "{message}" }
                }

                div { class: "export-menu-actions",
                    button {
                        r#type: "button",
                        class: "outline secondary",
                        disabled: busy(),
                        onclick: move |_| on_close.call(()),
                        {t!("general.cancel").to_string()}
                    }
                    button {
                        r#type: "button",
                        class: "primary",
                        disabled: busy(),
                        aria_busy: busy().to_string(),
                        onclick: export,
                        {t!("selection.export_save").to_string()}
                    }
                }
            }
        }
    }
}

fn deliver(
    destination: outgoing_files::Destination,
    file: OutgoingFile,
) -> Result<(), ExportError> {
    outgoing_files::deliver(destination, vec![file], &t!("detail.export"))
        .map(|_| ())
        .map_err(|error| ExportError::Write {
            path: error.path().to_string(),
            reason: error.reason(),
        })
}
