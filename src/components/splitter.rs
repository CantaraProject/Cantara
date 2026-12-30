//! The bar between two columns that makes one wider and the other narrower, or
//! between two rows, where the page has them one under the other.

use crate::logic::translations::reads_right_to_left;
use dioxus::prelude::*;
use std::rc::Rc;

/// What the first column takes when nobody has moved the bar, in percent.
pub const EVEN: f64 = 50.0;

/// How far an arrow key moves the bar, in percent.
const STEP: f64 = 2.0;

/// Neither column may be made so narrow that it can no longer be used.
pub fn within_limits(percent: f64) -> f64 {
    if percent.is_finite() {
        percent.clamp(20.0, 80.0)
    } else {
        EVEN
    }
}

/// A drag under way: where it began, and how large the columns are together.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    /// Whether it goes up and down, because the columns are rows.
    stacked: bool,
    from: f64,
    from_percent: f64,
    /// Negative where the first column is the right one.
    total: f64,
}

impl Drag {
    /// Where the pointer is along the way the bar goes.
    fn along(stacked: bool, x: f64, y: f64) -> f64 {
        if stacked { y } else { x }
    }

    fn percent_at(&self, x: f64, y: f64) -> f64 {
        let moved = Self::along(self.stacked, x, y) - self.from;
        within_limits(self.from_percent + moved / self.total * 100.0)
    }
}

/// Has the pointer report to the bar until it is let go, wherever it is by then
/// — outside the window as well.
fn capture_pointer(pointer: i32) {
    // Fails if it has been let go in the meantime, and then nothing is needed.
    let _ = document::eval(&format!(
        "try {{ document.querySelector('.splitter')?.setPointerCapture({pointer}); }} catch (_) {{}}"
    ));
}

/// Gives the keys back to the page once the pointer has let the bar go. Whoever
/// has moved it with the mouse means the page with the next arrow key: in the
/// presenter console that is the next slide.
fn give_the_keys_back() {
    let _ = document::eval(
        "var bar = document.querySelector('.splitter');
         if (bar && document.activeElement === bar) {
             bar.blur();
             var page = bar.parentElement.closest('[tabindex]');
             if (page) page.focus({ preventScroll: true });
         }",
    );
}

#[component]
pub fn Splitter(
    /// The share of the first column, in percent. Follows the pointer.
    percent: Signal<f64>,
    /// The element that holds both columns.
    columns: Signal<Option<Rc<MountedData>>>,
    label: String,
    /// The bar was let go, or moved with the keyboard: worth keeping now.
    onsettled: Callback<f64>,
) -> Element {
    let mut held = use_signal(|| false);
    let mut drag: Signal<Option<Drag>> = use_signal(|| None);
    let mut bar: Signal<Option<Rc<MountedData>>> = use_signal(|| None);

    let mut settle = move || {
        held.set(false);
        give_the_keys_back();
        if drag.write().take().is_some() {
            onsettled.call(percent());
        }
    };
    let mut place = move |to: f64| {
        percent.set(within_limits(to));
        onsettled.call(percent());
    };

    rsx! {
        div {
            class: if held() { "splitter splitter-held" } else { "splitter" },
            role: "separator",
            tabindex: 0,
            title: "{label}",
            aria_label: "{label}",
            aria_orientation: "vertical",
            aria_valuemin: "20",
            aria_valuemax: "80",
            aria_valuenow: "{percent().round()}",
            onmounted: move |event: Event<MountedData>| bar.set(Some(event.data())),
            onpointerdown: move |event: Event<PointerData>| async move {
                if !event.held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                    return;
                }
                let at = event.client_coordinates();
                held.set(true);
                capture_pointer(event.pointer_id());
                let Some(element) = columns.peek().clone() else { return };
                let Ok(rect) = element.get_client_rect().await else { return };
                let Some(bar) = bar.peek().clone() else { return };
                let Ok(lies) = bar.get_client_rect().await else { return };
                // The stylesheet decides it, by the room there is.
                let stacked = lies.width() > lies.height();
                let total = if stacked { rect.height() } else { rect.width() };
                let mirrored = !stacked && reads_right_to_left();
                // Let go again before the answer came.
                if held() && total > 0.0 {
                    drag.set(Some(Drag {
                        stacked,
                        from: Drag::along(stacked, at.x, at.y),
                        from_percent: *percent.peek(),
                        total: if mirrored { -total } else { total },
                    }));
                }
            },
            onpointermove: move |event: Event<PointerData>| {
                if !held() {
                    return;
                }
                // Released outside the window, where nobody said so.
                if event.held_buttons().is_empty() {
                    settle();
                    return;
                }
                if let Some(drag) = drag() {
                    let at = event.client_coordinates();
                    percent.set(drag.percent_at(at.x, at.y));
                }
            },
            onpointerup: move |_| settle(),
            onpointercancel: move |_| settle(),
            ondoubleclick: move |_| place(EVEN),
            onkeydown: move |event: Event<KeyboardData>| {
                let left = if reads_right_to_left() { STEP } else { -STEP };
                let step = match event.key() {
                    Key::Named(NamedKey::ArrowUp) => -STEP,
                    Key::Named(NamedKey::ArrowDown) => STEP,
                    Key::Named(NamedKey::ArrowLeft) => left,
                    Key::Named(NamedKey::ArrowRight) => -left,
                    _ => return,
                };
                event.prevent_default();
                event.stop_propagation();
                place(percent() + step);
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_follows_the_pointer() {
        let drag = Drag {
            stacked: false,
            from: 500.0,
            from_percent: 50.0,
            total: 1000.0,
        };
        assert_eq!(drag.percent_at(500.0, 0.0), 50.0);
        assert_eq!(drag.percent_at(300.0, 0.0), 30.0);
        assert_eq!(drag.percent_at(650.0, 0.0), 65.0);
    }

    #[test]
    fn it_follows_the_pointer_where_the_first_column_is_the_right_one() {
        let drag = Drag {
            stacked: false,
            from: 500.0,
            from_percent: 50.0,
            total: -1000.0,
        };
        assert_eq!(drag.percent_at(300.0, 0.0), 70.0);
        assert_eq!(drag.percent_at(650.0, 0.0), 35.0);
    }

    #[test]
    fn no_column_can_be_made_to_disappear() {
        assert_eq!(within_limits(-5.0), 20.0);
        assert_eq!(within_limits(100.0), 80.0);
        assert_eq!(within_limits(f64::NAN), EVEN);
    }
}
