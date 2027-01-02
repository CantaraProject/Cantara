//! The choices for one song in the running order: the order of its parts, its
//! languages, and whether it is shown as text or as notes.

use cantara_songlib::song::{PartOrder, PartOrderName, PartOrderRule, Song, SongPart, SongPartId};
use dioxus::prelude::*;
use rust_i18n::t;

use super::source_items::keep_key_press;
use crate::components::icons::{FaPlus, Icon};
use crate::components::reorder::use_reorder_drag;
use crate::components::reorder_list::{ReorderList, ReorderRow};
use crate::components::transposition::{TransposeControl, look_at};
use crate::logic::chord_text;
use crate::logic::detail::{order_label, part_label};
use crate::logic::reorder::{Layout, move_into_gap};
use crate::logic::settings::use_settings;
use crate::logic::song_options::{
    SongContent, SongOptions, content_of_settings, first_line_of, has_chords, languages_of,
    orders_of,
};
use crate::logic::sourcefiles::read_source_file;
use crate::logic::states::SelectedItemRepresentation;

fn content_label(content: SongContent) -> String {
    match content {
        SongContent::Text => t!("selection.song_options.content_text"),
        SongContent::TextAndChords => t!("detail.tab_chords"),
        SongContent::Notes => t!("selection.song_options.content_notes"),
        SongContent::NotesAndChords => t!("selection.song_options.content_notes_and_chords"),
    }
    .to_string()
}

fn song_of(item: &SelectedItemRepresentation) -> Option<Song> {
    let content = read_source_file(&item.source_file).ok()?;
    crate::logic::export::song_from_content(item.source_file.file_name(), &content).ok()
}

/// Offers only what the song has: no languages where there is one, no notes
/// where there are none. A song that cannot be read has nothing to offer.
#[component]
pub(super) fn SongPanel(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    item_index: usize,
    item: SelectedItemRepresentation,
) -> Element {
    let settings = use_settings();
    let Some(song) = song_of(&item) else {
        return rsx! {};
    };

    let options = item.song_options.clone();
    let slide_settings = item
        .slide_settings_option
        .clone()
        .unwrap_or_else(|| settings.read().default_song_slide_settings());

    let mut change = move |change: &dyn Fn(&mut SongOptions)| {
        if let Some(item) = selected_items.write().get_mut(item_index) {
            change(&mut item.song_options);
        }
    };

    let languages = languages_of(&song);
    let shown_languages = options.shown_languages(&song, &slide_settings);

    let file = item.source_file.clone();
    let has_notes = song.has_voice_content();
    // What was chosen is kept on offer, or the list would show something else
    // than what is set.
    let mut contents = vec![SongContent::Text];
    let has_chords_over_text = chord_text::has_chords(&song);
    if has_chords_over_text || options.content == Some(SongContent::TextAndChords) {
        contents.push(SongContent::TextAndChords);
    }
    if has_notes || options.content == Some(SongContent::Notes) {
        contents.push(SongContent::Notes);
    }
    if has_chords(&song) || options.content == Some(SongContent::NotesAndChords) {
        contents.push(SongContent::NotesAndChords);
    }

    rsx! {
        section { class: "song-options",
            if !song.parts().is_empty() {
                SongOrderEditor {
                    song: song.clone(),
                    options: options.clone(),
                    language: shown_languages.first().cloned(),
                    onchange: move |next: SongOptions| {
                        change(&|options: &mut SongOptions| *options = next.clone());
                    },
                }
            }

            if languages.len() > 1 {
                fieldset { class: "song-options-languages",
                    legend { {t!("selection.song_options.languages").to_string()} }
                    for language in languages {
                        label { key: "{language}",
                            input {
                                r#type: "checkbox",
                                checked: shown_languages.contains(&language),
                                disabled: shown_languages == [language.clone()],
                                onchange: {
                                    let shown_languages = shown_languages.clone();
                                    let language = language.clone();
                                    move |event: Event<FormData>| {
                                        let mut next = shown_languages.clone();
                                        next.retain(|shown| *shown != language);
                                        if event.checked() {
                                            next.push(language.clone());
                                        }
                                        change(&|options: &mut SongOptions| {
                                            options.languages = next.clone();
                                        });
                                    }
                                },
                            }
                            "{language}"
                        }
                    }
                    if shown_languages.len() > 1 {
                        small {
                            {
                                t!(
                                    "selection.song_options.languages_order", languages = shown_languages
                                    .join(", ")
                                )
                                    .to_string()
                            }
                        }
                    }
                }
            }

            if has_notes || has_chords_over_text {
                label { class: "song-options-content",
                    {t!("selection.song_options.content").to_string()}
                    select {
                        onchange: move |event: Event<FormData>| {
                            let content = match event.value().as_str() {
                                "text" => Some(SongContent::Text),
                                "text_and_chords" => Some(SongContent::TextAndChords),
                                "notes" => Some(SongContent::Notes),
                                "notes_and_chords" => Some(SongContent::NotesAndChords),
                                _ => None,
                            };
                            change(&|options: &mut SongOptions| options.content = content);
                        },
                        option { value: "", selected: options.content.is_none(),
                            {
                                t!(
                                    "selection.song_options.content_default", content =
                                    content_label(content_of_settings(& slide_settings))
                                )
                                    .to_string()
                            }
                        }
                        for content in contents {
                            option {
                                value: match content {
                                    SongContent::Text => "text",
                                    SongContent::TextAndChords => "text_and_chords",
                                    SongContent::Notes => "notes",
                                    SongContent::NotesAndChords => "notes_and_chords",
                                },
                                selected: options.content == Some(content),
                                {content_label(content)}
                            }
                        }
                    }
                }
                TransposeControl {
                    file: item.source_file.clone(),
                    song: song.clone(),
                    chosen: options.transpose,
                    onchange: move |semitones| {
                        look_at(&file, semitones);
                        change(&|options: &mut SongOptions| options.transpose = semitones);
                    },
                }
            } else {
                small { {t!("selection.song_options.no_notes").to_string()} }
            }

            if !options.is_default() {
                button {
                    r#type: "button",
                    class: "smaller-buttons secondary outline",
                    onclick: move |_| {
                        change(&|options: &mut SongOptions| *options = SongOptions::default());
                    },
                    {t!("selection.song_options.reset").to_string()}
                }
            }
        }
    }
}

/// The `id` of the list of parts, which the drag finds its scrolling area from.
const ORDER_LIST_ID: &str = "song-order-list";

/// The value of the entry that stands for an order put together by hand. The
/// orders of the song are numbered, because they may have any name.
const CUSTOM: &str = "custom";

/// What an order is called among the others of the song.
fn order_choice_label(index: usize, order: &PartOrder) -> String {
    match (&order.name, order.rule()) {
        // The song's own order is the default, whichever it is. Another one
        // without a name is told apart by what it does.
        (PartOrderName::Default, PartOrderRule::VerseRefrainBridgeRefrain) if index > 0 => {
            t!("detail.order_verse_first").to_string()
        }
        (PartOrderName::Default, PartOrderRule::RefrainVerseBridgeRefrain) if index > 0 => {
            t!("detail.order_refrain_first").to_string()
        }
        _ => order_label(order),
    }
}

/// The parts of the song exactly as they are sung, to put in any order, to
/// repeat and to leave out — starting from one of the orders the song has.
#[component]
fn SongOrderEditor(
    song: Song,
    options: SongOptions,
    /// The language the first lines are shown in.
    language: Option<String>,
    onchange: EventHandler<SongOptions>,
) -> Element {
    let parts = options.sung_parts(&song);
    let len = parts.len();
    let orders: Vec<(String, String)> = orders_of(&song)
        .into_iter()
        .enumerate()
        .map(|(index, (key, order))| (key, order_choice_label(index, order)))
        .collect();
    let chosen = options.chosen_order(&song);

    let row_of = |part: &SongPart| {
        (
            part.id(),
            part_label(&song, part),
            first_line_of(&song, part, language.as_deref()),
        )
    };
    let rows: Vec<(SongPartId, String, String)> = parts
        .iter()
        .filter_map(|id| song.part(id))
        .map(row_of)
        .collect();
    let left_out: Vec<(SongPartId, String, String)> = song
        .parts()
        .iter()
        .filter(|part| !parts.contains(&part.id()))
        .map(row_of)
        .collect();

    // Changes the list of parts, whatever order it came from.
    let rearrange = use_callback({
        let song = song.clone();
        let options = options.clone();
        move |parts: Vec<SongPartId>| {
            let mut next = options.clone();
            next.arrange(&song, &parts);
            onchange.call(next);
        }
    });
    let edited = move |edit: &dyn Fn(&mut Vec<SongPartId>)| {
        let mut parts = parts.clone();
        edit(&mut parts);
        rearrange.call(parts);
    };
    let drag = use_reorder_drag(Layout::Column, ORDER_LIST_ID, len, {
        let edited = edited.clone();
        move |(from, to)| {
            edited(&|parts| {
                move_into_gap(parts, from, to);
            })
        }
    });

    rsx! {
        fieldset { class: "song-options-order",
            legend { {t!("selection.song_options.order").to_string()} }

            if orders.len() > 1 || chosen.is_none() {
                select {
                    aria_label: t!("selection.song_options.order").to_string(),
                    onchange: {
                        let song = song.clone();
                        let options = options.clone();
                        let orders = orders.clone();
                        move |event: Event<FormData>| {
                            let picked = event.value().parse().ok();
                            if let Some((key, _)) = picked.and_then(|index: usize| orders.get(index)) {
                                let mut next = options.clone();
                                next.choose_order(&song, key);
                                onchange.call(next);
                            }
                        }
                    },
                    for (index , (key , label)) in orders.iter().enumerate() {
                        option {
                            key: "{index}",
                            value: "{index}",
                            selected: chosen.as_ref() == Some(key),
                            "{label}"
                        }
                    }
                    if chosen.is_none() {
                        option { value: CUSTOM, selected: true,
                            {t!("selection.song_options.order_custom").to_string()}
                        }
                    }
                }
            }

            ReorderList { id: ORDER_LIST_ID, drag,
                for (index , (_ , label , line)) in rows.into_iter().enumerate() {
                    ReorderRow {
                        key: "{index}",
                        drag,
                        index,
                        len,
                        class: "song-order-row",
                        onduplicate: {
                            let edited = edited.clone();
                            move |()| edited(&|parts| parts.insert(index + 1, parts[index]))
                        },
                        // One has to stay: a song without any part is taken out
                        // of the running order instead.
                        ondelete: (len > 1).then(|| {
                            let edited = edited.clone();
                            EventHandler::new(move |()| {
                                edited(&|parts| {
                                    parts.remove(index);
                                })
                            })
                        }),
                        span { class: "song-options-part", "{label}" }
                        span { class: "song-options-line", "{line}" }
                    }
                }
            }

            if !left_out.is_empty() {
                div { class: "song-options-left-out",
                    small { {t!("selection.song_options.left_out").to_string()} }
                    for (id , label , line) in left_out {
                        button {
                            key: "{id}",
                            r#type: "button",
                            class: "smaller-buttons secondary outline",
                            title: "{line}",
                            onkeydown: keep_key_press,
                            onclick: {
                                let edited = edited.clone();
                                move |_| edited(&|parts| parts.push(id))
                            },
                            Icon { icon: FaPlus, width: 12, height: 12 }
                            " {label}"
                        }
                    }
                }
            }
        }
    }
}
