//! The bar between two columns that makes one wider and the other narrower.

use dioxus::prelude::*;
use std::rc::Rc;

/// What the left column takes when nobody has moved the bar, in percent.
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

/// A drag under way: where it began, and how wide the columns are together.
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    from_x: f64,
    from_percent: f64,
    total_width: f64,
}

impl Drag {
    fn percent_at(&self, x: f64) -> f64 {
        within_limits(self.from_percent + (x - self.from_x) / self.total_width * 100.0)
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

#[component]
pub fn Splitter(
    /// The share of the left column, in percent. Follows the pointer.
    percent: Signal<f64>,
    /// The element that holds both columns.
    columns: Signal<Option<Rc<MountedData>>>,
    label: String,
    /// The bar was let go, or moved with the keyboard: worth keeping now.
    onsettled: Callback<f64>,
) -> Element {
    let mut held = use_signal(|| false);
    let mut drag: Signal<Option<Drag>> = use_signal(|| None);

    let mut settle = move || {
        held.set(false);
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
            onpointerdown: move |event: Event<PointerData>| async move {
                if !event.held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                    return;
                }
                let from_x = event.client_coordinates().x;
                held.set(true);
                capture_pointer(event.pointer_id());
                let Some(element) = columns.peek().clone() else { return };
                let Ok(rect) = element.get_client_rect().await else { return };
                // Let go again before the answer came.
                if held() && rect.width() > 0.0 {
                    drag.set(Some(Drag {
                        from_x,
                        from_percent: *percent.peek(),
                        total_width: rect.width(),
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
                    percent.set(drag.percent_at(event.client_coordinates().x));
                }
            },
            onpointerup: move |_| settle(),
            onpointercancel: move |_| settle(),
            ondoubleclick: move |_| place(EVEN),
            onkeydown: move |event: Event<KeyboardData>| {
                let step = match event.key() {
                    Key::Named(NamedKey::ArrowLeft) => -STEP,
                    Key::Named(NamedKey::ArrowRight) => STEP,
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
            from_x: 500.0,
            from_percent: 50.0,
            total_width: 1000.0,
        };
        assert_eq!(drag.percent_at(500.0), 50.0);
        assert_eq!(drag.percent_at(300.0), 30.0);
        assert_eq!(drag.percent_at(650.0), 65.0);
    }

    #[test]
    fn no_column_can_be_made_to_disappear() {
        assert_eq!(within_limits(-5.0), 20.0);
        assert_eq!(within_limits(100.0), 80.0);
        assert_eq!(within_limits(f64::NAN), EVEN);
    }
}
