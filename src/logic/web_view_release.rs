//! Letting go of the web view of a window that has closed.
//!
//! On Linux, wry gives the page a way to talk to the program by connecting a
//! handler to the web view's content manager, and the handler holds the web
//! view. The web view holds its content manager, so the three keep each other
//! alive after the window has gone (`attach_ipc_handler`, wry 0.57), and with
//! them WebKit's network process, of which every window has one. A presentation
//! with three windows left three processes behind each time it was started.
//!
//! Disconnecting the handler breaks the circle. It is done a moment after the
//! window's page has gone, because the page still says things while it closes.

use dioxus::desktop::DesktopContext;
use dioxus::desktop::wry::WebViewExtUnix;
use std::time::Duration;
use webkit2gtk::WebViewExt;
use webkit2gtk::glib::{self, gobject_ffi, prelude::*, translate::*};

/// Long enough for a window to close, and of no consequence otherwise.
const CLOSED_BY_THEN: Duration = Duration::from_secs(5);

/// To be called when the page of `window` is dropped.
pub fn release(window: &DesktopContext) {
    let Some(manager) = window.webview.webview().user_content_manager() else {
        return;
    };
    glib::timeout_add_local_once(CLOSED_BY_THEN, move || {
        let object = manager.upcast_ref::<glib::Object>().as_ptr();
        // SAFETY: `manager` is alive here, the signal is one its class has, and
        // disconnecting by the signal alone needs neither of the pointers that
        // are null.
        unsafe {
            let signal = gobject_ffi::g_signal_lookup(
                c"script-message-received".as_ptr(),
                manager.type_().into_glib(),
            );
            gobject_ffi::g_signal_handlers_disconnect_matched(
                object,
                gobject_ffi::G_SIGNAL_MATCH_ID,
                signal,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
        }
    });
}
