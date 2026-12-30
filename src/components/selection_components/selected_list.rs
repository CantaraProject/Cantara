//! The running order: what has been picked for the presentation, in the order
//! it will be shown, and the ways of changing that order.
//!
//! The rows are dragged the way every list in Cantara is — with a mouse or a
//! pen anywhere on the row, with a finger by the grip — see
//! [`crate::components::reorder`], which began here. The rows themselves are
//! [`crate::components::reorder_list`], shared with the order of a song.

use super::element_menu::ElementMenu;
use super::source_items::keep_key_press;
use crate::components::dialogs::confirm_box;
use crate::components::reorder::{ReorderDrag, use_reorder_drag};
use crate::components::reorder_list::{ReorderList, ReorderRow};
use crate::components::shared_components::SourceTypeIcon;
use crate::logic::reorder::{Layout, index_after_move, move_into_gap};
use crate::logic::states::SelectedItemRepresentation;
use dioxus::prelude::*;
use rust_i18n::t;

/// The `id` of the list, which the drag finds its scrolling area from.
const LIST_ID: &str = "selected-items-list";

#[component]
pub(crate) fn SelectedItems(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    active_selected_item_id: Signal<Option<usize>>,
) -> Element {
    let len = selected_items.read().len();
    let drag = use_reorder_drag(Layout::Column, LIST_ID, len, move |(from, to)| {
        let Some(landed) = move_into_gap(&mut selected_items.write(), from, to) else {
            return;
        };
        // The rows are numbered by their position, so a move renumbers every
        // row it passed. Whatever is open in the options beside the list has
        // to be renumbered with them, or the panel silently changes to a
        // different item.
        let active = *active_selected_item_id.peek();
        if let Some(active) = active {
            let follows = index_after_move(active, from, landed);
            if follows != active {
                active_selected_item_id.set(Some(follows));
            }
        }
    });

    rsx! {
        ReorderList { id: LIST_ID, class: "selected-container", drag,
            for number in 0..len {
                SelectedItem {
                    key: "{number}",
                    selected_items,
                    id: number,
                    active_selected_item_id,
                    drag,
                }
            }
        }

        // Beside the list rather than in it: the list measures its children
        // while a row is dragged.
        button {
            id: "remove-all-items",
            class: "outline secondary smaller-buttons",
            onkeydown: keep_key_press,
            // Asked first, because a running order that is gone cannot be
            // brought back.
            onclick: move |_| async move {
                if confirm_box(t!("selection.remove_all_confirm").to_string()).await {
                    active_selected_item_id.set(None);
                    selected_items.write().clear();
                }
            },
            {t!("selection.remove_all").to_string()}
        }
    }
}

#[component]
fn SelectedItem(
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
    id: usize,
    active_selected_item_id: Signal<Option<usize>>,
    drag: ReorderDrag,
) -> Element {
    let menu: ElementMenu = use_context();
    let len = selected_items.read().len();
    let current_item = selected_items.read().get(id).cloned();
    let Some(current_item) = current_item else {
        return rsx! {};
    };

    // Which row is open in the options beside the list is worth saying: the
    // panel changes under the reader when another row is picked, and without a
    // mark on the row there is nothing tying the two together. Drawn the way
    // the library list marks its open item.
    let active = if active_selected_item_id() == Some(id) {
        " selection_item-active"
    } else {
        ""
    };

    rsx! {
        ReorderRow {
            drag,
            index: id,
            len,
            class: "outline secondary selection_item selected-item{active}",
            onclick: move |_| active_selected_item_id.set(Some(id)),
            oncontextmenu: move |event: Event<MouseData>| {
                // What was typed for this service alone is in no library,
                // and a passage is not the translation it is from.
                let file = selected_items
                    .peek()
                    .get(id)
                    .filter(|item| item.inline_markdown.is_none() && item.bible.is_none())
                    .map(|item| item.source_file.clone());
                menu.open(&event, file);
            },
            ondelete: move |_| {
                if *active_selected_item_id.read() == Some(id) {
                    active_selected_item_id.set(None);
                }
                selected_items.write().remove(id);
            },

            // The icon sits in a slot of its own rather than directly in
            // the row. Without one it is a flex item like any other: a long
            // name squeezed it narrower than the icon on the row above, and
            // a name that wrapped onto two lines put it halfway down the
            // block — which is what left the column of icons ragged instead
            // of straight. See `.selected-item-type` in `assets/main.css`.
            span { class: "selected-item-type",
                SourceTypeIcon { file_type: current_item.source_file.file_type }
            }
            span { class: "selected-item-name", {current_item.source_file.name} }
        }
    }
}
