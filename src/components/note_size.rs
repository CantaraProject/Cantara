//! Making the notes, or the words, larger and smaller.

use crate::logic::paper::{NORMAL, resized};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// How large the notes are.
#[component]
pub fn NoteSizeControl(size: u16, onchange: EventHandler<u16>) -> Element {
    rsx! {
        SizeControl {
            size,
            onchange,
            label: t!("note_size.label").to_string(),
            smaller_label: t!("note_size.smaller").to_string(),
            larger_label: t!("note_size.larger").to_string(),
        }
    }
}

/// How large the words of a song are.
#[component]
pub fn TextSizeControl(size: u16, onchange: EventHandler<u16>) -> Element {
    rsx! {
        SizeControl {
            size,
            onchange,
            label: t!("note_size.text_label").to_string(),
            smaller_label: t!("note_size.text_smaller").to_string(),
            larger_label: t!("note_size.text_larger").to_string(),
        }
    }
}

/// Smaller, the size in percent, larger, and back to the normal size.
#[component]
fn SizeControl(
    size: u16,
    onchange: EventHandler<u16>,
    label: String,
    smaller_label: String,
    larger_label: String,
) -> Element {
    let (smaller, larger) = (resized(size, false), resized(size, true));
    let button = |step: Option<u16>, sign: &'static str, title: String| {
        rsx! {
            button {
                r#type: "button",
                class: "outline secondary smaller-buttons",
                title: "{title}",
                aria_label: "{title}",
                disabled: step.is_none(),
                onclick: move |_| {
                    if let Some(step) = step {
                        onchange.call(step);
                    }
                },
                "{sign}"
            }
        }
    };

    rsx! {
        div { class: "transpose-control note-size-control", role: "group", aria_label: "{label}",
            span { class: "transpose-label", "{label}" }
            {button(smaller, "−", smaller_label)}
            output { class: "note-size", aria_live: "polite", strong { "{size} %" } }
            {button(larger, "+", larger_label)}
            if size != NORMAL {
                button {
                    r#type: "button",
                    class: "outline secondary smaller-buttons",
                    onclick: move |_| onchange.call(NORMAL),
                    {t!("note_size.normal").to_string()}
                }
            }
        }
    }
}
