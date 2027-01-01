//! What the address the web build is opened with asks of it.
//!
//! `?presentation=same-tab` shows a presentation in the tab it was started in,
//! without a presenter console, whatever the settings say. It is for pages
//! that embed Cantara in a frame: a browser gives the frame a storage of its
//! own, apart from the one of a tab with the same address. A presentation
//! opened in a new tab therefore never learns what was started in the frame,
//! and shows nothing, or what was left behind by an earlier one.

// Built for the tests as well, which have no address.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[cfg(target_arch = "wasm32")]
use std::sync::OnceLock;

/// The router drops the parameters with the first change of the page, so what
/// they said is kept here.
#[cfg(target_arch = "wasm32")]
static SAME_TAB: OnceLock<bool> = OnceLock::new();

/// Reads the address. Has to be called before the router starts.
#[cfg(target_arch = "wasm32")]
pub fn remember() {
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    let _ = SAME_TAB.set(asks_for_same_tab(&query));
}

/// Whether presentations are to stay in the tab they are started in.
#[cfg(target_arch = "wasm32")]
pub fn presents_in_same_tab() -> bool {
    SAME_TAB.get().copied().unwrap_or(false)
}

/// Whether `query`, with or without its question mark, has the parameter.
fn asks_for_same_tab(query: &str) -> bool {
    query
        .trim_start_matches('?')
        .split('&')
        .any(|parameter| parameter == "presentation=same-tab")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_parameter_itself_asks_for_the_same_tab() {
        assert!(asks_for_same_tab("?presentation=same-tab"));
        assert!(asks_for_same_tab("?lang=de&presentation=same-tab"));
        for other in [
            "",
            "?",
            "?presentation",
            "?presentation=new-tab",
            "?my-presentation=same-tab",
        ] {
            assert!(!asks_for_same_tab(other), "{other}");
        }
    }
}
