//! A column of rows that can be dragged, moved by arrow, copied and deleted.
//!
//! The running order and the order of one song's parts are the same list with
//! different things in it. What a row says is the caller's; how it is moved
//! and which buttons it has is here. The drag is [`crate::components::reorder`].

use crate::components::icons::{
    FaArrowDown, FaArrowUp, FaCopy, FaGripVertical, FaTrashCan, Icon, IconShape,
};
use crate::components::reorder::{GRIP_STYLE, ReorderDrag, refuse_native_drag};
use crate::components::selection_components::presses;
use dioxus::prelude::*;
use rust_i18n::t;

/// The list around the rows. `id` is the one `use_reorder_drag` was given.
#[component]
pub fn ReorderList(
    id: &'static str,
    #[props(default)] class: &'static str,
    drag: ReorderDrag,
    children: Element,
) -> Element {
    rsx! {
        div {
            id,
            class: "{class} {drag.container_class()}",
            // `move` and `up` are taken here rather than on the row: a touch
            // captures to the row it began on, so the rows it travels over see
            // nothing, while everything bubbles to this element.
            onpointermove: move |event: Event<PointerData>| drag.moved(&event.data()),
            onpointerup: move |_| drag.released(),
            onpointercancel: move |_| drag.cancelled(),
            onpointerenter: move |event: Event<PointerData>| drag.entered(&event.data()),
            ondragstart: refuse_native_drag,
            {children}
        }
    }
}

/// One row of a [`ReorderList`], with `children` as its label.
#[component]
pub fn ReorderRow(
    drag: ReorderDrag,
    index: usize,
    /// How many rows the list has.
    len: usize,
    #[props(default)] class: String,
    /// Opens the row. Without it the row is not a button.
    onclick: Option<EventHandler<()>>,
    oncontextmenu: Option<EventHandler<Event<MouseData>>>,
    /// Offers to copy the row.
    onduplicate: Option<EventHandler<()>>,
    /// Offers to delete the row. The slot stays without it.
    ondelete: Option<EventHandler<()>>,
    children: Element,
) -> Element {
    rsx! {
        div {
            role: onclick.is_some().then_some("button"),
            class: "reorder-row {class} {drag.item_class(index)}",
            style: drag.item_style(index),
            tabindex: 0,
            onmounted: move |event: Event<MountedData>| drag.mounted(index, event),
            onclick: move |_| {
                if !drag.swallows_click()
                    && let Some(onclick) = onclick
                {
                    onclick.call(());
                }
            },
            oncontextmenu: move |event: Event<MouseData>| {
                if let Some(oncontextmenu) = oncontextmenu {
                    oncontextmenu.call(event);
                }
            },
            // A mouse or a pen may start a drag anywhere on the row, the way it
            // always could. A finger may not: claiming a touch is what turns it
            // into a drag rather than a scroll, and a list that claimed every
            // touch on it could not be scrolled at all. That is what the grip
            // below is for, and why it is the only part of the row with
            // `touch-action: none` on it.
            onpointerdown: move |event: Event<PointerData>| drag.press(index, &event.data(), false),
            // The order can be changed without a pointer at all. Alt keeps it
            // clear of the arrow keys the list itself uses to move between
            // rows, and is what a sortable list is expected to answer to.
            onkeydown: move |event: Event<KeyboardData>| {
                drag.keydown(index, &event, false);
            },

            // The grip: the part of the row a *finger* can drag it by.
            //
            // Hidden where there is room for a pointer — see
            // `.selected-item-grip` in `assets/main.css`. On a wide screen the
            // whole row is draggable and the grip would only be one more thing
            // in a row that already has its buttons in it.
            span {
                class: "selected-item-grip reorder-grip",
                style: GRIP_STYLE,
                // Reachable with the keyboard, but *not* `role="button"`: Pico
                // draws those as filled buttons, and this is a grip, not a
                // control the row is about.
                tabindex: 0,
                aria_label: t!("selection.reorder_handle").to_string(),
                title: t!("selection.reorder_hint").to_string(),
                onpointerdown: move |event: Event<PointerData>| {
                    // The row's own handler would otherwise start the same drag
                    // a second time.
                    event.stop_propagation();
                    drag.press(index, &event.data(), true);
                },
                onkeydown: move |event: Event<KeyboardData>| {
                    drag.keydown(index, &event, true);
                },
                Icon { icon: FaGripVertical }
            }

            span { class: "selected-item-label", {children} }

            // Every row keeps all its slots, whether or not it can use them:
            // the first row has nothing to move up and the last nothing to move
            // down, and leaving those buttons out shifted the remaining ones
            // sideways so that no column of icons lined up with the next. The
            // group never wraps either — a name long enough to take two lines
            // used to push the wastebasket onto a line of its own.
            span {
                class: "selected-item-actions",
                // A click on one of these acts on the row; it must not also
                // select it, and pressing one must not start a drag.
                onpointerdown: move |event: Event<PointerData>| event.stop_propagation(),
                onclick: move |event: Event<MouseData>| event.stop_propagation(),
                RowAction {
                    icon: FaArrowUp,
                    title: t!("selection.move_up").to_string(),
                    onpress: (index > 0).then(|| EventHandler::new(move |()| drag.step(index, -1))),
                }
                RowAction {
                    icon: FaArrowDown,
                    title: t!("selection.move_down").to_string(),
                    onpress: (index + 1 < len).then(|| EventHandler::new(move |()| drag.step(index, 1))),
                }
                if onduplicate.is_some() {
                    RowAction {
                        icon: FaCopy,
                        title: t!("general.duplicate").to_string(),
                        onpress: onduplicate,
                    }
                }
                RowAction {
                    icon: FaTrashCan,
                    title: t!("general.delete").to_string(),
                    onpress: ondelete,
                }
            }
        }
    }
}

/// One of the small icons at the end of a row, or its empty slot.
///
/// Plain spans, deliberately: Pico draws anything carrying `role="button"` as a
/// filled button, which turned this row of small icons into a row of solid
/// blocks.
#[component]
fn RowAction(icon: IconShape, title: String, onpress: Option<EventHandler<()>>) -> Element {
    let Some(onpress) = onpress else {
        return rsx! {
            span { class: "selected-item-action selected-item-action-empty" }
        };
    };
    rsx! {
        span {
            class: "selected-item-action",
            tabindex: 0,
            aria_label: "{title}",
            title,
            onclick: move |_| onpress.call(()),
            onkeydown: move |event: Event<KeyboardData>| {
                if presses(&event.key()) {
                    event.prevent_default();
                    event.stop_propagation();
                    onpress.call(());
                }
            },
            Icon { icon }
        }
    }
}
