//! A field that is read and changed in the same place.

use crate::components::icons::{FaPencil, Icon};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

/// One field that can be changed in place.
///
/// Reading and editing are the same view: the pencil sits in the corner and a
/// double-click on it turns the text into an input. Escape abandons the change,
/// so a mis-click costs nothing.
#[component]
pub(super) fn InlineEditable(
    /// What the field currently holds.
    value: String,
    /// What is shown while it is only read, where that is not the same.
    shown: Option<String>,
    /// Whether the text runs over several lines, like a stanza.
    #[props(default)]
    multiline: bool,
    /// Whether the field may be changed at all.
    #[props(default = true)]
    editable: bool,
    /// Called with the new text once the user is done.
    on_commit: EventHandler<String>,
) -> Element {
    let mut editing = use_signal(|| false);
    let mut draft = use_signal(|| value.clone());

    // A different element may be opened while this field exists.
    use_effect(use_reactive!(|value| {
        draft.set(value);
        editing.set(false);
    }));

    let shown = shown.unwrap_or_else(|| value.clone());
    if !editable {
        return rsx! {
            div { class: "inline-editable",
                if multiline {
                    pre { "{shown}" }
                } else {
                    span { "{shown}" }
                }
            }
        };
    }

    rsx! {
        div { class: "inline-editable",
            if editing() {
                if multiline {
                    textarea {
                        class: "inline-editable-input",
                        rows: "{draft.read().lines().count().max(3)}",
                        spellcheck: false,
                        value: "{draft}",
                        onmounted: move |element| async move {
                            let _ = element.set_focus(true).await;
                        },
                        oninput: move |event| draft.set(event.value()),
                        onblur: {
                            let value = value;
                            move |_| {
                                editing.set(false);
                                let text = draft();
                                if text != value {
                                    on_commit.call(text);
                                }
                            }
                        },
                        onkeydown: move |event: Event<KeyboardData>| {
                            if event.key() == Key::Named(NamedKey::Escape) {
                                editing.set(false);
                            }
                        },
                    }
                } else {
                    input {
                        class: "inline-editable-input",
                        r#type: "text",
                        value: "{draft}",
                        onmounted: move |element| async move {
                            let _ = element.set_focus(true).await;
                        },
                        oninput: move |event| draft.set(event.value()),
                        onblur: {
                            let value = value.clone();
                            move |_| {
                                editing.set(false);
                                let text = draft();
                                if text != value {
                                    on_commit.call(text);
                                }
                            }
                        },
                        onkeydown: {
                            let value = value;
                            move |event: Event<KeyboardData>| {
                                match event.key() {
                                    Key::Named(NamedKey::Escape) => editing.set(false),
                                    Key::Named(NamedKey::Enter) => {
                                        editing.set(false);
                                        let text = draft();
                                        if text != value {
                                            on_commit.call(text);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        },
                    }
                }
            } else {
                if multiline {
                    pre { ondoubleclick: move |_| editing.set(true), "{shown}" }
                } else {
                    span { ondoubleclick: move |_| editing.set(true), "{shown}" }
                }

                button {
                    r#type: "button",
                    class: "inline-editable-pencil",
                    title: t!("detail.edit_field").to_string(),
                    aria_label: t!("detail.edit_field").to_string(),
                    ondoubleclick: move |_| editing.set(true),
                    Icon { icon: FaPencil }
                }
            }
        }
    }
}
