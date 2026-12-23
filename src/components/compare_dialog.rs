//! Two versions of an element side by side — and, where it is asked for, one
//! made out of both.
//!
//! What differs is worked out in [`crate::logic::compare`]; this draws it and
//! collects what the user decides.

use dioxus::prelude::*;
use rust_i18n::t;

use crate::logic::compare::{Comparison, Hunk, Side};
use crate::logic::sourcefiles::SourceFileType;

rust_i18n::i18n!("locales", fallback = "en");

/// How many lines that are the same are shown around a difference.
const CONTEXT: usize = 3;

/// One of the two versions.
#[derive(Clone, PartialEq, Debug)]
pub struct Version {
    /// Whose it is, or from when.
    pub label: String,
    pub text: String,
}

/// The dialog. Without `on_merged` it is only for looking.
#[component]
pub fn CompareDialog(
    title: String,
    /// The name of the file, which decides what a valid result is.
    file_name: String,
    left: Version,
    right: Version,
    /// Takes the text the user has made of the two.
    on_merged: Option<EventHandler<String>>,
    on_close: EventHandler<()>,
) -> Element {
    let texts = (left.text.clone(), right.text.clone());
    let comparison = use_memo(use_reactive!(|texts| Comparison::of(&texts.0, &texts.1)));
    let mut choices: Signal<Vec<Option<Side>>> = use_signal(Vec::new);
    use_effect(move || choices.set(vec![None; comparison.read().differences()]));

    let merging = on_merged.is_some();
    let merged = comparison.read().merged(&choices.read());
    // Taking a line from here and a line from there can give something that
    // reads well and is no song.
    let problem = merged
        .as_ref()
        .filter(|_| merging && SourceFileType::of(&file_name) == Some(SourceFileType::Song))
        .and_then(|text| crate::logic::export::song_from_content(&file_name, text).err());
    let mut choose_all = move |side| choices.write().fill(Some(side));

    // Numbered here, because only the differences have a choice.
    let mut difference = 0;
    let hunks: Vec<(Option<usize>, Hunk)> = comparison
        .read()
        .hunks
        .iter()
        .map(|hunk| match hunk {
            Hunk::Same(_) => (None, hunk.clone()),
            Hunk::Different { .. } => {
                difference += 1;
                (Some(difference - 1), hunk.clone())
            }
        })
        .collect();
    let last = hunks.len().saturating_sub(1);

    rsx! {
        div { class: "modal-overlay export-menu-overlay",
            div {
                class: "export-menu-modal compare-dialog",
                role: "dialog",
                aria_modal: "true",
                aria_label: "{title}",
                h3 { "{title}" }

                div { class: "compare-columns compare-heading",
                    strong { "{left.label}" }
                    strong { "{right.label}" }
                }

                div { class: "compare-body",
                    if difference == 0 {
                        p { {t!("detail.compare_same").to_string()} }
                    }
                    for (index , (number , hunk)) in hunks.into_iter().enumerate() {
                        match hunk {
                            Hunk::Same(lines) => rsx! {
                                SameLines { key: "{index}", lines, first: index == 0, last: index == last }
                            },
                            Hunk::Different { left: ours, right: theirs } => {
                                let number = number.unwrap_or_default();
                                let chosen = choices.read().get(number).copied().flatten();
                                rsx! {
                                    div { key: "{index}", class: "compare-difference",
                                        div { class: "compare-columns",
                                            pre {
                                                class: if chosen == Some(Side::Right) { "compare-left compare-dropped" } else { "compare-left" },
                                                {ours.join("\n")}
                                            }
                                            pre {
                                                class: if chosen == Some(Side::Left) { "compare-right compare-dropped" } else { "compare-right" },
                                                {theirs.join("\n")}
                                            }
                                        }
                                        if merging {
                                            div { class: "compare-choice", role: "group",
                                                for (side , label) in [
                                                    (Side::Left, t!("detail.compare_take_left")),
                                                    (Side::Both, t!("detail.compare_take_both")),
                                                    (Side::Right, t!("detail.compare_take_right")),
                                                ] {
                                                    button {
                                                        r#type: "button",
                                                        class: if chosen == Some(side) { "smaller-buttons" } else { "outline secondary smaller-buttons" },
                                                        aria_pressed: chosen == Some(side),
                                                        onclick: move |_| {
                                                            if let Some(choice) = choices.write().get_mut(number) {
                                                                *choice = Some(side);
                                                            }
                                                        },
                                                        {label.to_string()}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if let Some(problem) = &problem {
                    p { class: "detail-error", role: "alert",
                        {t!("detail.compare_no_song", reason = format!("{problem:?}")).to_string()}
                    }
                }

                div { class: "export-menu-actions",
                    if merging && difference > 1 {
                        button {
                            class: "outline secondary",
                            onclick: move |_| choose_all(Side::Left),
                            {t!("detail.compare_all_left").to_string()}
                        }
                        button {
                            class: "outline secondary",
                            onclick: move |_| choose_all(Side::Right),
                            {t!("detail.compare_all_right").to_string()}
                        }
                    }
                    button { class: "outline secondary", onclick: move |_| on_close.call(()),
                        if merging {
                            {t!("general.cancel").to_string()}
                        } else {
                            {t!("general.close").to_string()}
                        }
                    }
                    if let Some(on_merged) = on_merged {
                        button {
                            disabled: merged.is_none() || problem.is_some(),
                            onclick: move |_| {
                                if let Some(text) = merged.clone() {
                                    on_merged.call(text);
                                }
                            },
                            {t!("detail.compare_accept").to_string()}
                        }
                    }
                }
            }
        }
    }
}

/// Lines both versions have: those next to a difference, and how many there
/// are between.
#[component]
fn SameLines(lines: Vec<String>, first: bool, last: bool) -> Element {
    let (before, hidden, after) = shown_of(lines.len(), first, last);

    rsx! {
        if before > 0 {
            pre { class: "compare-same", {lines[..before].join("\n")} }
        }
        if hidden > 0 {
            p { class: "compare-hidden", {t!("detail.compare_hidden", count = hidden).to_string()} }
        }
        if after > 0 {
            pre { class: "compare-same", {lines[lines.len() - after..].join("\n")} }
        }
    }
}

/// How many of `count` equal lines are shown after the difference above them,
/// how many are left out, and how many are shown before the one below. There is
/// none above the first and none below the last.
fn shown_of(count: usize, first: bool, last: bool) -> (usize, usize, usize) {
    let before = if first { 0 } else { CONTEXT.min(count) };
    let after = if last { 0 } else { CONTEXT.min(count - before) };
    let hidden = count - before - after;
    // Saying that one line is left out takes as much room as the line.
    if hidden == 1 {
        return (before + 1, 0, after);
    }
    (before, hidden, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_the_surroundings_of_a_difference_are_shown() {
        assert_eq!(shown_of(20, false, false), (3, 14, 3));
        assert_eq!(shown_of(20, true, false), (0, 17, 3));
        assert_eq!(shown_of(20, false, true), (3, 17, 0));
        assert_eq!(shown_of(7, false, false), (4, 0, 3));
        assert_eq!(shown_of(4, false, false), (3, 0, 1));
        assert_eq!(shown_of(2, true, true), (0, 2, 0));
    }
}
