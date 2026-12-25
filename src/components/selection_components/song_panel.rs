//! The choices for one song in the running order: its verses, its languages,
//! and whether it is shown as text or as notes.

use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;

use crate::components::transposition::{TransposeControl, look_at};
use crate::logic::detail::part_label;
use crate::logic::settings::use_settings;
use crate::logic::song_options::{
    SongContent, SongOptions, content_of_settings, first_line_of, has_chords, languages_of,
    parts_of,
};
use crate::logic::sourcefiles::read_source_file;
use crate::logic::states::SelectedItemRepresentation;

fn content_label(content: SongContent) -> String {
    match content {
        SongContent::Text => t!("selection.song_options.content_text"),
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

    let parts: Vec<(String, String, String, bool)> = parts_of(&song)
        .into_iter()
        .map(|part| {
            (
                part.id().to_string(),
                part_label(&song, part),
                first_line_of(&song, part, shown_languages.first().map(String::as_str)),
                options.shows(part.id()),
            )
        })
        .collect();
    let shown_parts = parts.iter().filter(|(.., shown)| *shown).count();

    let file = item.source_file.clone();
    let has_notes = song.has_voice_content();
    let mut contents = vec![SongContent::Text, SongContent::Notes];
    // Kept on offer where it was chosen, or the list would show something else
    // than what is set.
    if has_chords(&song) || options.content == Some(SongContent::NotesAndChords) {
        contents.push(SongContent::NotesAndChords);
    }

    // A single verse in a single language, without notes.
    if parts.len() < 2 && languages.len() < 2 && !has_notes {
        return rsx! {};
    }

    rsx! {
        section { class: "song-options",
            if parts.len() > 1 {
                fieldset { class: "song-options-parts",
                    legend { {t!("selection.song_options.parts").to_string()} }
                    for (id , label , line , shown) in parts {
                        label { key: "{id}",
                            input {
                                r#type: "checkbox",
                                checked: shown,
                                // One has to stay: a song without any part is
                                // taken out of the running order instead.
                                disabled: shown && shown_parts == 1,
                                onchange: move |event: Event<FormData>| {
                                    let shown = event.checked();
                                    change(&|options: &mut SongOptions| {
                                        if shown {
                                            options.hidden_parts.remove(&id);
                                        } else {
                                            options.hidden_parts.insert(id.clone());
                                        }
                                    });
                                },
                            }
                            span { class: "song-options-part", "{label}" }
                            span { class: "song-options-line", "{line}" }
                        }
                    }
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

            if has_notes {
                label { class: "song-options-content",
                    {t!("selection.song_options.content").to_string()}
                    select {
                        onchange: move |event: Event<FormData>| {
                            let content = match event.value().as_str() {
                                "text" => Some(SongContent::Text),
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
