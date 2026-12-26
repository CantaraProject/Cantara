//! A presentation window that fills a screen.
//!
//! Everywhere but on a Mac that is what the platform calls full screen. A Mac
//! means something else by it: the window gets a Space of its own and is taken
//! there by an animation of most of a second. Whatever is asked of the window
//! meanwhile is lost, so that one sent to another screen stopped being full
//! screen and stayed where it was, and one opened for the beamer filled the
//! operator's screen instead. Here it is a window without a frame that is as
//! large as the screen, over the menu bar and the Dock, and it is so at once.
//!
//! The menu bar and the Dock are hidden for the whole program while there is
//! such a window; they come out when the pointer goes to the edge.

use crate::logic::screens::MonitorInfo;
use dioxus::desktop::tao::monitor::MonitorHandle;
use dioxus::desktop::tao::window::Window;

/// The platform's own handle for a screen Cantara has described.
///
/// Matched on name *and* position: a name is frequently empty and frequently
/// shared between two identical screens (which is why nothing is stored by
/// name — see [`crate::logic::screens::screen_key`]), and two screens cannot
/// share a position.
fn handle_for(window: &Window, monitor: &MonitorInfo) -> Option<MonitorHandle> {
    window.available_monitors().find(|handle| {
        handle.name().unwrap_or_default() == monitor.name
            && (handle.position().x, handle.position().y) == monitor.position
    })
}

/// Puts a window that is not filling a screen onto `monitor`, as large as that.
pub fn go_to(window: &Window, monitor: &MonitorInfo) {
    use dioxus::desktop::tao::dpi::{PhysicalPosition, PhysicalSize};

    let position = PhysicalPosition::new(monitor.position.0, monitor.position.1);
    let size = PhysicalSize::new(monitor.size.0, monitor.size.1);

    // A Mac counts in points, and tao turns pixels into them by the screen the
    // window is on now. Between a laptop with two pixels to a point and a
    // beamer with one, that is the wrong place.
    #[cfg(target_os = "macos")]
    if let Some(handle) = handle_for(window, monitor) {
        let scale = handle.scale_factor();
        window.set_inner_size(size.to_logical::<f64>(scale));
        window.set_outer_position(position.to_logical::<f64>(scale));
        return;
    }

    window.set_outer_position(position);
    window.set_inner_size(size);
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::{MonitorInfo, go_to, handle_for};
    use dioxus::desktop::tao::window::{Fullscreen, Window};

    /// Fullscreen is dropped first and taken again afterwards. A window that
    /// is already fullscreen ignores a move — the compositor owns its geometry
    /// — so the only way onto another screen is to stop being fullscreen, go
    /// there, and ask again. The screen is named in the request as well as
    /// moved to, because on Wayland the position is a hint and the handle is
    /// not.
    pub fn fill(window: &Window, monitor: &MonitorInfo) {
        window.set_fullscreen(None);
        go_to(window, monitor);
        window.set_fullscreen(Some(Fullscreen::Borderless(handle_for(window, monitor))));
    }

    /// The platform sees to it that a full screen window is as large as the
    /// screen, also when that is another one than before.
    pub fn no_longer_fills(_window: &Window) -> bool {
        false
    }

    /// Fills the screen the window is on, or gives it back its frame.
    pub fn toggle(window: &Window) {
        window.set_fullscreen(match window.fullscreen() {
            Some(_) => None,
            None => Some(Fullscreen::Borderless(None)),
        });
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{MonitorInfo, go_to};
    use dioxus::desktop::tao::platform::macos::WindowExtMacOS;
    use dioxus::desktop::tao::window::Window;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions};
    use std::cell::Cell;

    thread_local! {
        /// How many windows fill a screen.
        ///
        /// tao remembers for each window whether the menu bar was there before
        /// it, and brings that back. The second window remembers that it was
        /// not, and would leave the program without one.
        static FILLING: Cell<usize> = const { Cell::new(0) };
    }

    fn there_are(filling: usize) {
        FILLING.set(filling);
        let Some(main_thread) = MainThreadMarker::new() else {
            return;
        };
        NSApplication::sharedApplication(main_thread).setPresentationOptions(if filling > 0 {
            NSApplicationPresentationOptions::AutoHideDock
                | NSApplicationPresentationOptions::AutoHideMenuBar
        } else {
            NSApplicationPresentationOptions::Default
        });
    }

    pub fn fill(window: &Window, monitor: &MonitorInfo) {
        leave(window);
        window.set_decorations(false);
        go_to(window, monitor);
        fill_this(window);
    }

    /// Fills the screen the window is on.
    pub fn fill_this(window: &Window) {
        if window.set_simple_fullscreen(true) {
            there_are(FILLING.get() + 1);
        }
    }

    fn leave(window: &Window) {
        if window.set_simple_fullscreen(false) {
            there_are(FILLING.get().saturating_sub(1));
        }
    }

    pub fn toggle(window: &Window) {
        if window.simple_fullscreen() {
            leave(window);
            // It was opened without a frame, and could not be told from one
            // that still fills the screen.
            window.set_decorations(true);
        } else {
            fill_this(window);
        }
    }

    /// Whether a window that should fill the screen it is on does not.
    ///
    /// When a screen is unplugged, macOS takes its windows to another one and
    /// leaves them as large as they were.
    pub fn no_longer_fills(window: &Window) -> bool {
        window.simple_fullscreen()
            && window.current_monitor().is_some_and(|monitor| {
                window.outer_size() != monitor.size()
                    || window.outer_position().ok() != Some(monitor.position())
            })
    }

    /// To be called when a window closes.
    pub fn closed(window: &Window) {
        if window.simple_fullscreen() {
            there_are(FILLING.get().saturating_sub(1));
        }
    }
}

pub use platform::*;
