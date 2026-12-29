//! Turning a page by swiping, with a finger, a pen or a mouse.
//!
//! One element for every place where that is possible: [`SwipeArea`]. What a
//! page is — a slide in a preview, an element of the service in the team view —
//! is up to whoever uses it.
//!
//! # Two kinds of events
//!
//! A mouse and a pen are followed by their pointer events and a finger by its
//! touch events. The pointer events of a finger end the moment the browser
//! thinks that it is scrolling, which it thinks of every swipe over something
//! that may scroll sideways; the touch events go on.
//!
//! The page is turned as soon as the swipe is long enough and not when it is
//! let go. A preview is small, and most swipes end outside of it, where
//! nothing would be heard of the release.

use super::drag::refuse_native_drag;
use super::presentation_components::SlideStep;
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;

/// How far a swipe goes at least, in pixels. More than the hand shakes with a
/// click, and little enough for the smallest preview.
const DISTANCE: f64 = 40.0;

/// Where a movement leads, once it is clear that it is a swipe: far enough, and
/// sideways much more than up or down. To the left is on, as with a book.
fn swiped(from: (f64, f64), to: (f64, f64)) -> Option<SlideStep> {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    if across.abs() < DISTANCE || across.abs() < 2.0 * down.abs() {
        return None;
    }
    Some(if across < 0.0 {
        SlideStep::Next
    } else {
        SlideStep::Previous
    })
}

/// What a [`SwipeArea`] knows of the movement under way. Given to it by a page
/// that has clicks of its own inside, see [`Swipe::swallows_click`].
#[derive(Clone, Copy, PartialEq)]
pub struct Swipe {
    /// Where it began, as long as it may still become a swipe.
    from: CopyValue<Option<(f64, f64)>>,
    /// Whether a mouse has swiped, and the click of letting it go is to come.
    click_to_come: CopyValue<bool>,
}

pub fn use_swipe() -> Swipe {
    use_hook(|| Swipe {
        from: CopyValue::new(None),
        click_to_come: CopyValue::new(false),
    })
}

impl Swipe {
    fn begin(mut self, at: Option<(f64, f64)>) {
        self.from.set(at);
        self.click_to_come.set(false);
    }

    /// The step this movement makes, and where it began. Only once for each.
    fn go_on(mut self, to: (f64, f64)) -> Option<(SlideStep, (f64, f64))> {
        let from = (*self.from.peek())?;
        let step = swiped(from, to)?;
        self.from.set(None);
        Some((step, from))
    }

    /// Whether a click is only the end of a swipe. For the `onclick` of what
    /// is inside the area, before anything else it does.
    pub fn swallows_click(mut self) -> bool {
        self.click_to_come.replace(false)
    }
}

/// Whether what is at a point can be scrolled on in the direction of `step`,
/// which is then what a finger means by moving there.
async fn scrolls_on(at: (f64, f64), step: SlideStep) -> bool {
    let script = format!(
        r#"for (let element = document.elementFromPoint({}, {}); element; element = element.parentElement) {{
               const room = element.scrollWidth - element.clientWidth;
               if (room <= 1 || !/auto|scroll/.test(getComputedStyle(element).overflowX)) continue;
               // From right to left it is counted down from nought.
               const left = getComputedStyle(element).direction === 'rtl'
                   ? room + element.scrollLeft : element.scrollLeft;
               if ({} ? left < room - 1 : left > 1) return true;
           }}
           return false;"#,
        at.0,
        at.1,
        step == SlideStep::Next,
    );
    document::eval(&script)
        .join::<bool>()
        .await
        .unwrap_or(false)
}

/// An element that is swiped over to turn a page.
///
/// It is drawn like the `div` it is, with `class` and `style`.
#[component]
pub fn SwipeArea(
    #[props(into)] class: String,
    #[props(default, into)] style: String,
    onswipe: EventHandler<SlideStep>,
    /// A click that is not the end of a swipe.
    #[props(default)]
    onclick: Option<EventHandler<MouseEvent>>,
    /// Whether what is inside may be wider than the area, and is scrolled to
    /// its end before a swipe turns the page.
    #[props(default)]
    scrolls_first: bool,
    /// For a page that has to ask [`Swipe::swallows_click`].
    #[props(default)]
    swipe: Option<Swipe>,
    children: Element,
) -> Element {
    let own = use_swipe();
    let swipe = swipe.unwrap_or(own);

    let go_on = move |to: (f64, f64)| {
        let Some((step, from)) = swipe.go_on(to) else {
            return false;
        };
        if scrolls_first {
            spawn(async move {
                if !scrolls_on(from, step).await {
                    onswipe.call(step);
                }
            });
        } else {
            onswipe.call(step);
        }
        true
    };

    rsx! {
        div {
            class: if scrolls_first { "swipe-area swipe-area-scrolls {class}" } else { "swipe-area {class}" },
            style: "{style}",
            // The browser would carry a picture away under the pointer.
            ondragstart: refuse_native_drag,
            onpointerdown: move |event: Event<PointerData>| {
                if event.pointer_type() == "touch" {
                    return;
                }
                let at = event.client_coordinates();
                let begins = event.trigger_button() == Some(MouseButton::Primary);
                swipe.begin(begins.then_some((at.x, at.y)));
            },
            onpointermove: move |event: Event<PointerData>| {
                if event.pointer_type() == "touch" {
                    return;
                }
                let mut swipe = swipe;
                // Let go somewhere else.
                if event.held_buttons().is_empty() {
                    swipe.from.set(None);
                    return;
                }
                let at = event.client_coordinates();
                if go_on((at.x, at.y)) {
                    swipe.click_to_come.set(true);
                }
            },
            ontouchstart: move |event: Event<TouchData>| {
                let touches = event.touches();
                // Two fingers make it larger.
                let at = match touches.as_slice() {
                    [finger] => Some(finger.client_coordinates()),
                    _ => None,
                };
                swipe.begin(at.map(|at| (at.x, at.y)));
            },
            ontouchmove: move |event: Event<TouchData>| {
                if let [finger] = event.touches().as_slice() {
                    let at = finger.client_coordinates();
                    go_on((at.x, at.y));
                }
            },
            onclick: move |event: MouseEvent| {
                if swipe.swallows_click() {
                    return;
                }
                if let Some(onclick) = onclick {
                    onclick.call(event);
                }
            },
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_the_left_is_on_and_to_the_right_is_back() {
        assert_eq!(swiped((200.0, 50.0), (150.0, 55.0)), Some(SlideStep::Next));
        assert_eq!(
            swiped((200.0, 50.0), (250.0, 45.0)),
            Some(SlideStep::Previous)
        );
    }

    /// Neither the shaking of a hand that clicks nor a finger that scrolls.
    #[test]
    fn a_click_and_a_scroll_are_no_swipes() {
        assert_eq!(swiped((200.0, 50.0), (190.0, 50.0)), None);
        assert_eq!(swiped((200.0, 50.0), (140.0, 150.0)), None);
    }
}
