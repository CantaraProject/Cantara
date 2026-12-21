//! A file dropped onto the window must never take the page away.
//!
//! The web view has a default for a file that is dropped on it: it opens the
//! file, the way a browser does — a PDF then fills the whole window in the web
//! view's own PDF viewer, and Cantara is gone until it is restarted. The page
//! is meant to prevent that by calling `preventDefault()` on `dragover` and
//! `drop`. But whether the web view thinks the page has taken the drop is
//! decided from the *last `dragover` it has heard back about*, and that is not
//! always the one the page answered: a drop over the search field (which the
//! Dioxus interpreter deliberately leaves to the browser), a quick drop that
//! overtakes the round trip to the web process, or GTK reporting the end of the
//! drag before the drop on Wayland all leave WebKit thinking nobody wanted the
//! file — and then it loads it. Which of these happens depends on timing,
//! which is why the PDF only *sometimes* opened.
//!
//! So the drop is guarded twice:
//!
//! 1. In the page, [`GUARD_SCRIPT`] accepts every drag that carries files, on
//!    any element, in the capture phase, so the web view always hears that the
//!    page wants it and hands it the `drop` event.
//! 2. Natively, the window's navigation handler ([`allow_navigation`]) refuses
//!    every navigation to a `file:` address. Should a drop still slip past the
//!    page, the web view's attempt to open the file is turned down, and the
//!    file is handed to the app instead ([`take_receiver`]) to be added to the
//!    selection — as if the page had taken it.

use std::path::PathBuf;

/// Accepts every drag that carries files, wherever in the window it is.
///
/// Runs in the capture phase on `window`, so that it is first and that no
/// element's own handler — the search field's included, which the Dioxus
/// interpreter leaves alone so that text can be dropped into it — can leave a
/// file drag unaccepted. Drags without files (text, or the reordering in the
/// selection, which uses pointer events and no native drag at all) are left
/// as they are. Only the default is prevented: the `drop` still reaches the
/// elements that add the file.
pub const GUARD_SCRIPT: &str = r#"
(function() {
    if (window._cantara_file_drop_guard) return;
    window._cantara_file_drop_guard = true;
    function carriesFiles(event) {
        var transfer = event.dataTransfer;
        if (!transfer) return false;
        var types = transfer.types;
        if (!types) return false;
        for (var i = 0; i < types.length; i++) {
            if (types[i] === 'Files' || types[i] === 'application/x-moz-file') return true;
        }
        return false;
    }
    function accept(event) {
        if (!carriesFiles(event)) return;
        event.preventDefault();
        if (event.type !== 'drop') {
            try { event.dataTransfer.dropEffect = 'copy'; } catch (e) {}
        }
    }
    window.addEventListener('dragenter', accept, true);
    window.addEventListener('dragover', accept, true);
    window.addEventListener('drop', accept, true);
})();
"#;

/// The local file a `file:` address names, or `None` if it is not one.
///
/// Accepts `file:///path`, `file://localhost/path` and, on Windows,
/// `file:///C:/path`; percent escapes are decoded. A query or fragment is not
/// part of the path.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
pub fn path_of_file_url(url: &str) -> Option<PathBuf> {
    let scheme_end = url.find(':')?;
    if !url[..scheme_end].eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = &url[scheme_end + 1..];
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    // The host, if any: only an empty one or `localhost` names this computer.
    let slash = rest.find('/')?;
    let (host, path) = (&rest[..slash], &rest[slash..]);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let decoded = percent_decode(path)?;
    // `/C:/Users/…` is `C:/Users/…` on Windows.
    let bytes = decoded.as_bytes();
    let decoded = if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        decoded[1..].to_string()
    } else {
        decoded
    };
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(decoded))
}

/// Decodes `%XX` escapes; `None` if the result is not UTF-8.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// Whether the main window's web view may go to `url`.
///
/// Called by the web view for every address that is not Cantara's own
/// (`dioxus://…`) and not a web address (which Dioxus opens in the browser).
/// A `file:` address is never allowed: the only way the page gets there is a
/// file dropped on the window that the page did not take, and the file is
/// passed on to be added to the selection instead. Everything else is left as
/// Dioxus would leave it.
#[cfg(feature = "desktop")]
pub fn allow_navigation(url: &str) -> bool {
    if url.len() < 5 || !url[..5].eq_ignore_ascii_case("file:") {
        return true;
    }
    match path_of_file_url(url) {
        Some(path) => {
            log::info!(
                "A dropped file was about to open in the web view; adding it instead: {}",
                path.display()
            );
            let _ = channel().0.unbounded_send(path);
        }
        None => log::warn!("Refused to navigate the main window to {url}"),
    }
    false
}

/// Refuses every `file:` address without passing the file on, for windows
/// that have no selection to add it to (the presentation windows).
#[cfg(feature = "desktop")]
pub fn allow_navigation_without_adding(url: &str) -> bool {
    !(url.len() >= 5 && url[..5].eq_ignore_ascii_case("file:"))
}

#[cfg(feature = "desktop")]
type Channel = (
    futures_channel::mpsc::UnboundedSender<PathBuf>,
    std::sync::Mutex<Option<futures_channel::mpsc::UnboundedReceiver<PathBuf>>>,
);

#[cfg(feature = "desktop")]
fn channel() -> &'static Channel {
    static CHANNEL: std::sync::OnceLock<Channel> = std::sync::OnceLock::new();
    CHANNEL.get_or_init(|| {
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        (sender, std::sync::Mutex::new(Some(receiver)))
    })
}

/// The files whose opening [`allow_navigation`] refused, to be added to the
/// selection. There is one receiver; the first caller gets it.
#[cfg(feature = "desktop")]
pub fn take_receiver() -> Option<futures_channel::mpsc::UnboundedReceiver<PathBuf>> {
    channel().1.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_file_url_names_its_path() {
        assert_eq!(
            path_of_file_url("file:///home/user/Advent/O%20Weisheit.pdf"),
            Some(PathBuf::from("/home/user/Advent/O Weisheit.pdf"))
        );
    }

    #[test]
    fn localhost_is_this_computer() {
        assert_eq!(
            path_of_file_url("file://localhost/tmp/a.pdf"),
            Some(PathBuf::from("/tmp/a.pdf"))
        );
    }

    #[test]
    fn umlauts_are_decoded() {
        assert_eq!(
            path_of_file_url("file:///tmp/Gr%C3%BC%C3%9Fe.pdf"),
            Some(PathBuf::from("/tmp/Grüße.pdf"))
        );
    }

    #[test]
    fn a_windows_drive_loses_its_leading_slash() {
        assert_eq!(
            path_of_file_url("file:///C:/Lieder/a.pdf"),
            Some(PathBuf::from("C:/Lieder/a.pdf"))
        );
    }

    #[test]
    fn query_and_fragment_are_not_part_of_the_path() {
        assert_eq!(
            path_of_file_url("file:///tmp/a.pdf#page=2"),
            Some(PathBuf::from("/tmp/a.pdf"))
        );
    }

    #[test]
    fn other_addresses_are_not_files() {
        assert_eq!(path_of_file_url("dioxus://index.html/"), None);
        assert_eq!(path_of_file_url("https://example.org/a.pdf"), None);
        assert_eq!(path_of_file_url("file://server/share/a.pdf"), None);
        assert_eq!(path_of_file_url("file:"), None);
    }

    #[test]
    fn a_stray_percent_is_kept() {
        assert_eq!(
            path_of_file_url("file:///tmp/100%.pdf"),
            Some(PathBuf::from("/tmp/100%.pdf"))
        );
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn file_navigation_is_refused_and_the_file_passed_on() {
        let mut receiver = take_receiver().expect("the receiver is taken once");
        assert!(!allow_navigation("file:///tmp/O%20Weisheit.pdf"));
        assert!(!allow_navigation("FILE:///tmp/b.pdf"));
        assert!(allow_navigation("about:blank"));
        assert!(allow_navigation("blob:dioxus://index.html/123"));
        assert_eq!(
            receiver.try_recv().unwrap(),
            PathBuf::from("/tmp/O Weisheit.pdf")
        );
        assert_eq!(receiver.try_recv().unwrap(), PathBuf::from("/tmp/b.pdf"));
        assert!(receiver.try_recv().is_err(), "nothing else was passed on");
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn presentation_windows_refuse_files_too() {
        assert!(!allow_navigation_without_adding("file:///tmp/a.pdf"));
        assert!(allow_navigation_without_adding("about:blank"));
    }
}
