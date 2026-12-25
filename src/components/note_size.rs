//! Making the notes larger and smaller.

use crate::logic::paper::{NORMAL, resized};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// Smaller, the size in percent, larger, and back to the normal size.
#[component]
pub fn NoteSizeControl(size: u16, onchange: EventHandler<u16>) -> Element {
    let (smaller, larger) = (resized(size, false), resized(size, true));
    let label = t!("note_size.label").to_string();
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
            {button(smaller, "−", t!("note_size.smaller").to_string())}
            output { class: "transpose-key", aria_live: "polite", strong { "{size} %" } }
            {button(larger, "+", t!("note_size.larger").to_string())}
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
