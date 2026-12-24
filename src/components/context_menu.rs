//! The menu a right-click opens — one for every place that has one.
//!
//! The page decides what is in it and where the click was; how it is placed,
//! closed and walked through with the keyboard is here. It is drawn over
//! everything and takes every click until it is closed, so that the click that
//! closes it does nothing else: in the presentation window it would otherwise
//! have turned the page as well.

use dioxus::prelude::*;

/// Where in the window a menu was asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MenuPoint {
    x: f64,
    y: f64,
}

impl MenuPoint {
    pub fn of(event: &MouseData) -> Self {
        let point = event.client_coordinates();
        MenuPoint {
            x: point.x,
            y: point.y,
        }
    }
}

/// Closes the menu an entry is in.
#[derive(Clone, Copy)]
struct CloseMenu(Callback<()>);

/// Remembers what had the focus and gives it to the menu, so that the arrow
/// keys walk through it.
const TAKE_FOCUS: &str = "
    const menu = document.querySelector('.context-menu');
    if (menu) {
        window.cantaraMenuOpenedFrom = document.activeElement;
        menu.focus({ preventScroll: true });
    }";

/// Without this the keys of a presentation would lead nowhere once its menu
/// had been open.
const GIVE_FOCUS_BACK: &str = "
    window.cantaraMenuOpenedFrom?.focus?.({ preventScroll: true });
    window.cantaraMenuOpenedFrom = null;";

/// Moves the focus by `step` entries, round the ends, past what is disabled.
fn move_focus(step: i32) {
    let _ = document::eval(&format!(
        "const entries = [...document.querySelectorAll('.context-menu-item:not([aria-disabled=\"true\"])')];
         const at = entries.indexOf(document.activeElement);
         const next = at < 0 ? ({step} > 0 ? 0 : entries.length - 1)
                             : (at + {step} + entries.length) % entries.length;
         entries[next]?.focus();"
    ));
}

#[component]
pub fn ContextMenu(at: MenuPoint, onclose: Callback<()>, children: Element) -> Element {
    let close = use_callback(move |()| {
        let _ = document::eval(GIVE_FOCUS_BACK);
        onclose.call(());
    });
    use_context_provider(|| CloseMenu(close));

    // How large the menu came out, which is what keeps it inside the window
    // when the click was near its edge.
    let mut size: Signal<Option<(f64, f64)>> = use_signal(|| None);
    let style = match size() {
        // The opacity is named here too: a property that is merely left out
        // of the new style keeps its old value.
        Some((width, height)) => format!(
            "left: max(0px, min({}px, calc(100vw - {width}px))); \
             top: max(0px, min({}px, calc(100vh - {height}px))); opacity: 1;",
            at.x, at.y
        ),
        None => format!("left: {}px; top: {}px; opacity: 0;", at.x, at.y),
    };

    rsx! {
        div {
            class: "context-menu-backdrop",
            onclick: move |event: Event<MouseData>| {
                event.stop_propagation();
                close.call(());
            },
            oncontextmenu: move |event: Event<MouseData>| {
                event.prevent_default();
                event.stop_propagation();
                close.call(());
            },
            onkeydown: move |event: Event<KeyboardData>| {
                // Escape would end the presentation behind it.
                event.stop_propagation();
                match event.key() {
                    Key::Named(NamedKey::Escape | NamedKey::Tab) => {
                        event.prevent_default();
                        close.call(());
                    }
                    Key::Named(NamedKey::ArrowDown) => {
                        event.prevent_default();
                        move_focus(1);
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        event.prevent_default();
                        move_focus(-1);
                    }
                    _ => {}
                }
            },
            div {
                class: "context-menu",
                role: "menu",
                tabindex: -1,
                style,
                onmounted: move |event: Event<MountedData>| async move {
                    let _ = document::eval(TAKE_FOCUS);
                    let rect = event.data().get_client_rect().await.unwrap_or_default();
                    size.set(Some((rect.width(), rect.height())));
                },
                {children}
            }
        }
    }
}

/// One thing the menu offers.
#[component]
pub fn ContextMenuItem(
    label: String,
    /// Shown, but not to be had at the moment.
    #[props(default)]
    disabled: bool,
    /// For something that is on or off.
    checked: Option<bool>,
    onselect: Callback<()>,
) -> Element {
    let CloseMenu(close) = use_context();
    let select = move || {
        if !disabled {
            close.call(());
            onselect.call(());
        }
    };

    rsx! {
        div {
            class: "context-menu-item",
            role: if checked.is_some() { "menuitemcheckbox" } else { "menuitem" },
            tabindex: -1,
            aria_disabled: disabled,
            aria_checked: checked.map(|checked| checked.to_string()),
            onclick: move |event: Event<MouseData>| {
                event.stop_propagation();
                select();
            },
            onkeydown: move |event: Event<KeyboardData>| {
                let pressed = matches!(event.key(), Key::Named(NamedKey::Enter))
                    || matches!(event.key(), Key::Character(ref c) if c == " ");
                if pressed {
                    event.prevent_default();
                    event.stop_propagation();
                    select();
                }
            },
            {label}
        }
    }
}

/// The line between two groups of entries.
#[component]
pub fn ContextMenuSeparator() -> Element {
    rsx! {
        div { class: "context-menu-separator", role: "separator" }
    }
}
