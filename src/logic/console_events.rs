//! Running the shared presenter console in the same process as the app.
//!
//! On the desktop the console has a process of its own, because Dioxus keeps
//! one event converter for the whole process and the window's and LiveView's
//! each abort on the other's events — see [`crate::logic::network_server`]. A
//! phone has no second program to start. There one converter goes in front of
//! both and asks the thread it is called on: LiveView draws its consoles on
//! threads of its own, on which no event of the window is ever converted.

use dioxus::html::*;
use dioxus_liveview::LiveViewPool;
use std::cell::Cell;
use std::sync::OnceLock;

/// What LiveView reads its events with.
static OF_THE_CONSOLE: OnceLock<Box<dyn HtmlEventConverter>> = OnceLock::new();

thread_local! {
    static DRAWS_A_CONSOLE: Cell<bool> = const { Cell::new(false) };
}

/// The threads the consoles are drawn on.
///
/// Made in `main`, before there is a window: making them puts LiveView's
/// converter in the place of whatever is there, and an event of the window
/// arriving just then would abort the app.
pub fn pool() -> LiveViewPool {
    static POOL: OnceLock<LiveViewPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool = LiveViewPool::new();
        update_event_converter(|of_the_console| {
            if let Some(converter) = of_the_console {
                let _ = OF_THE_CONSOLE.set(converter);
            }
            Box::new(Either {
                of_the_window: None,
            })
        });
        pool
    })
    .clone()
}

/// Goes in front of the converter the window has put in place. For the first
/// component of the app, which is drawn after that has happened and before
/// there is an event.
pub fn share_with_the_window() {
    update_event_converter(|of_the_window| Box::new(Either { of_the_window }));
}

/// Says that the thread this is called on draws a console.
pub fn this_thread_draws_a_console() {
    DRAWS_A_CONSOLE.set(true);
}

struct Either {
    of_the_window: Option<Box<dyn HtmlEventConverter>>,
}

impl Either {
    fn converter(&self) -> &dyn HtmlEventConverter {
        let of_the_console = OF_THE_CONSOLE.get();
        let (first, second) = if DRAWS_A_CONSOLE.get() {
            (of_the_console, self.of_the_window.as_ref())
        } else {
            (self.of_the_window.as_ref(), of_the_console)
        };
        match first.or(second) {
            Some(converter) => converter.as_ref(),
            // Both are only missing if Dioxus calls this before either
            // renderer exists, and then there is no event to convert.
            None => unreachable!("an event before there is anything to raise one"),
        }
    }
}

macro_rules! ask_the_right_one {
    ($($convert:ident -> $data:ident),* $(,)?) => {
        impl HtmlEventConverter for Either {
            $(fn $convert(&self, event: &PlatformEventData) -> $data {
                self.converter().$convert(event)
            })*
        }
    };
}

ask_the_right_one! {
    convert_animation_data -> AnimationData,
    convert_before_input_data -> BeforeInputData,
    convert_cancel_data -> CancelData,
    convert_clipboard_data -> ClipboardData,
    convert_composition_data -> CompositionData,
    convert_drag_data -> DragData,
    convert_focus_data -> FocusData,
    convert_form_data -> FormData,
    convert_image_data -> ImageData,
    convert_keyboard_data -> KeyboardData,
    convert_media_data -> MediaData,
    convert_mounted_data -> MountedData,
    convert_mouse_data -> MouseData,
    convert_pointer_data -> PointerData,
    convert_resize_data -> ResizeData,
    convert_scroll_data -> ScrollData,
    convert_selection_data -> SelectionData,
    convert_toggle_data -> ToggleData,
    convert_touch_data -> TouchData,
    convert_transition_data -> TransitionData,
    convert_visible_data -> VisibleData,
    convert_wheel_data -> WheelData,
}
