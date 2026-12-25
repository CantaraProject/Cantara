//! Choosing the key a song is shown in.

use cantara_songlib::song::Song;
use dioxus::prelude::*;
use rust_i18n::t;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::logic::settings::use_settings;
use crate::logic::sourcefiles::SourceFile;
use crate::logic::transposition::{FURTHEST, is_possible, key_name, save, saved};

rust_i18n::i18n!("locales", fallback = "en");

/// The key each song was last looked at in, by its file and in semitones, for
/// as long as the program runs. Songs that follow the settings are not in it.
///
/// One for the whole program, so that a song is found in the key it was left
/// in, and is exported and put into the running order in the key it is seen in.
static LOOKED_AT: GlobalSignal<HashMap<PathBuf, i8>> = Signal::global(HashMap::new);

/// How far `file` was moved for the last look at it, if it was.
pub fn looked_at(file: &SourceFile) -> Option<i8> {
    LOOKED_AT.read().get(&file.path).copied()
}

/// Keeps in mind how far `file` is moved, or that it follows the settings.
pub fn look_at(file: &SourceFile, semitones: Option<i8>) {
    let mut looked_at = LOOKED_AT.write();
    match semitones {
        Some(semitones) => looked_at.insert(file.path.clone(), semitones),
        None => looked_at.remove(&file.path),
    };
}

/// How far, with its sign: `+2`, `−3`.
pub fn distance_label(semitones: i8) -> String {
    match semitones {
        0 => "0".to_string(),
        up @ 1.. => format!("+{up}"),
        down => format!("−{}", down.unsigned_abs()),
    }
}

/// Half a tone down and up, the key that comes to, and the way to keep it.
///
/// `chosen` is what was chosen here; with nothing chosen, the song follows
/// what the settings keep for it. Draws nothing for a song that has no notes
/// or does not say which key they are in.
#[component]
pub fn TransposeControl(
    file: SourceFile,
    song: Song,
    chosen: Option<i8>,
    onchange: Callback<Option<i8>>,
) -> Element {
    let mut settings = use_settings();
    if !is_possible(&song) {
        return rsx! {};
    }

    let kept = saved(&settings.read(), &file);
    let semitones = chosen.unwrap_or(kept);
    // Back at what is kept, the song follows the settings again.
    let choose = move |wanted: i8| onchange.call((wanted != kept).then_some(wanted));
    let key = key_name(&song, semitones).unwrap_or_default();

    rsx! {
        div {
            class: "transpose-control",
            role: "group",
            aria_label: t!("transposition.label").to_string(),
            span { class: "transpose-label", {t!("transposition.label").to_string()} }
            button {
                r#type: "button",
                class: "outline secondary smaller-buttons",
                title: t!("transposition.down").to_string(),
                aria_label: t!("transposition.down").to_string(),
                disabled: semitones <= -FURTHEST,
                onclick: move |_| choose(semitones - 1),
                "−"
            }
            output { class: "transpose-key", aria_live: "polite",
                strong { "{key}" }
                if semitones != 0 {
                    " ({distance_label(semitones)})"
                }
            }
            button {
                r#type: "button",
                class: "outline secondary smaller-buttons",
                title: t!("transposition.up").to_string(),
                aria_label: t!("transposition.up").to_string(),
                disabled: semitones >= FURTHEST,
                onclick: move |_| choose(semitones + 1),
                "+"
            }
            if semitones != 0 {
                button {
                    r#type: "button",
                    class: "outline secondary smaller-buttons",
                    onclick: move |_| choose(0),
                    {t!("transposition.original").to_string()}
                }
            }
            if semitones != kept {
                button {
                    r#type: "button",
                    class: "smaller-buttons",
                    title: t!("transposition.keep_hint").to_string(),
                    onclick: move |_| {
                        save(&mut settings.write(), &file, semitones);
                        settings.peek().save();
                        onchange.call(None);
                    },
                    {t!("transposition.keep").to_string()}
                }
            }
        }
    }
}
