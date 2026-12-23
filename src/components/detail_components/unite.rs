//! Bringing two entries of the same name together again.
//!
//! A song that is changed in one of the places it lies in becomes two entries
//! of the list. This is the way back.

use super::editing::{OpenElement, said};
use crate::components::compare_dialog::{CompareDialog, Version};
use crate::components::dialogs::message_box;
use crate::components::unsaved_text::may_leave;
use crate::logic::sourcefiles::{SourceFile, SourceFileType, read_source_file};
use cantara_api::song_identity;
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// The buttons that lay an entry beside the others of its name.
#[component]
pub(super) fn UniteButtons(file: SourceFile) -> Element {
    let open_element: OpenElement = use_context();
    let mut opened: Signal<Option<(SourceFile, Version, Version)>> = use_signal(|| None);

    if !matches!(
        file.file_type,
        SourceFileType::Song | SourceFileType::Markdown
    ) {
        return rsx! {};
    }
    let others = open_element
        .library_copies
        .read()
        .namesakes_of(&file, &open_element.source_files.read());

    let open = {
        let file = file.clone();
        move |other: SourceFile| {
            let file = file.clone();
            async move {
                // What is typed and not saved is in neither of the two.
                if !may_leave().await {
                    return;
                }
                let paths = [&file, &other].map(|side| side.path.to_string_lossy().to_string());
                crate::logic::server::ensure_local(&paths).await;
                let sides = (
                    version_of(open_element, &file),
                    version_of(open_element, &other),
                );
                match sides {
                    (Ok(left), Ok(right)) => opened.set(Some((other, left, right))),
                    (Err(error), _) | (_, Err(error)) => message_box(error).await,
                }
            }
        }
    };

    rsx! {
        for other in others {
            button {
                key: "{other.path.display()}",
                class: "outline secondary smaller-buttons",
                title: t!("detail.unite_with", place = places_of(open_element, &other)).to_string(),
                onclick: {
                    let open = open.clone();
                    move |_| open(other.clone())
                },
                {t!("detail.unite").to_string()}
            }
        }
        if let Some((other, left, right)) = opened() {
            CompareDialog {
                title: t!("detail.unite_title", name = file.name).to_string(),
                file_name: file.file_name().to_string(),
                left,
                right,
                on_merged: move |text: String| {
                    let file = file.clone();
                    let other = other.clone();
                    async move {
                        opened.set(None);
                        if let Err(error) = open_element.unite(&file, &other, &text).await {
                            message_box(said(&error)).await;
                        }
                    }
                },
                on_close: move |()| opened.set(None),
            }
        }
    }
}

/// The repositories an entry lies in.
fn places_of(open_element: OpenElement, file: &SourceFile) -> String {
    let names: Vec<String> = open_element
        .copies_of(file)
        .into_iter()
        .map(|copy| copy.origin.repository)
        .collect();
    names.join(", ")
}

/// An entry as one side of the comparison. Without its `uuid`: every place has
/// its own, and it is no difference anybody could settle.
fn version_of(open_element: OpenElement, file: &SourceFile) -> Result<Version, String> {
    let text = read_source_file(file).map_err(|error| error.to_string())?;
    let text = song_identity::split(file.file_name(), &text).map_or(text, |(rest, _)| rest);
    Ok(Version {
        label: places_of(open_element, file),
        text,
    })
}
