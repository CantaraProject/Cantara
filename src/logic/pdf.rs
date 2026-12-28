//! Talking to the PDF viewer that lives in the page.
//!
//! The rendering itself is in `assets/pdf_viewer.js`, loaded once per window.
//! What is left on this side is small on purpose: saying where the file can be
//! read — or handing it over once, where it cannot — and asking for a page. Everything a caller sends is a few dozen
//! bytes — where the whole rendering program used to be re-sent as source text
//! on every draw.
//!
//! Two kinds of caller:
//!
//! - A view that shows a page draws it into a canvas of its own; see
//!   [`crate::components::presentation_components::PdfPageCanvas`].
//! - Anything that needs a page as a *picture* — the pptx export, and streaming
//!   later — asks [`page_image`], which draws it with nothing on screen.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use dioxus::prelude::*;

/// The viewer, loaded once per window by whichever root renders PDFs.
pub const PDF_VIEWER_JS: Asset = asset!(
    "/assets/pdf_viewer.js",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);

/// PDF.js, and the worker it hands the parsing to.
///
/// The web build has an older one, which runs in browsers that do not have
/// what the newer one asks for. It comes from the server's own address like the
/// rest of the page: a script from somewhere else could do whatever the person
/// logged in may do.
#[cfg(not(target_arch = "wasm32"))]
pub const PDFJS_LIB: Asset = asset!(
    "/node_modules/pdfjs-dist/build/pdf.min.mjs",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);
#[cfg(not(target_arch = "wasm32"))]
pub const PDFJS_WORKER: Asset = asset!(
    "/node_modules/pdfjs-dist/build/pdf.worker.min.mjs",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);
#[cfg(target_arch = "wasm32")]
pub const PDFJS_LIB: Asset = asset!(
    "/node_modules/pdfjs-dist-web/build/pdf.min.mjs",
    AssetOptions::js().with_minify(false)
);
#[cfg(target_arch = "wasm32")]
pub const PDFJS_WORKER: Asset = asset!(
    "/node_modules/pdfjs-dist-web/build/pdf.worker.min.mjs",
    AssetOptions::js().with_minify(false)
);

fn pdfjs_urls() -> (String, String) {
    (format!("{PDFJS_LIB}"), format!("{PDFJS_WORKER}"))
}

/// A JavaScript string literal, so a path with a quote or a backslash in it —
/// which every Windows path has — cannot break the call.
fn js(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

/// Wraps a call so it waits for the viewer to have been loaded.
///
/// The script tag is put into the head by an effect, and a call can be made
/// before the browser has run it. Rather than have every caller worry about
/// that, the wait is here: a tenth of a second at worst, once per window.
fn call(body: &str) -> String {
    format!(
        "for (var i = 0; i < 100 && !window.cantaraPdf; i++) {{ \
             await new Promise(function (r) {{ setTimeout(r, 20); }}); \
         }}\n\
         if (!window.cantaraPdf) return {{ error: 'the PDF viewer was not loaded' }};\n\
         {body}"
    )
}

/// The bytes of a PDF, wherever the build keeps them.
fn read_pdf(path: &str) -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::logic::settings::RepositoryType::web_read_file(path)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read(path).ok()
    }
}

/// How much of a document is fetched at a time from this computer, and over
/// the internet. A page is a handful of pieces fetched side by side: large
/// enough that their number does not add up, small enough that little is
/// fetched that the page does not need.
const LOCAL_CHUNK: u32 = 1024 * 1024;
#[cfg(any(target_arch = "wasm32", feature = "network"))]
const REMOTE_CHUNK: u32 = 128 * 1024;

/// Where the page can read the document itself, and in what pieces.
///
/// A large document takes many seconds to cross into the page as text, and
/// has to be read whole before its first page can be drawn. Read from an
/// address, only what the page needs is fetched before it is drawn.
///
/// `None` where there is no such address: a document in the memory of the
/// browser build, and the window of the phone app.
fn address_of(path: &str) -> Option<(String, u32)> {
    // A document of a shared presentation stays on the server.
    #[cfg(target_arch = "wasm32")]
    {
        crate::logic::server::media_url(path).map(|url| (url, REMOTE_CHUNK))
    }
    #[cfg(feature = "network")]
    {
        let remote = crate::logic::console_host::ConsoleHost::current().is_remote();
        if !remote && cfg!(not(feature = "desktop")) {
            return None;
        }
        // The version is part of the address, so that a document exported
        // again while Cantara is open is opened again rather than read half
        // old and half new.
        let metadata = std::fs::metadata(path).ok()?;
        let changed = metadata
            .modified()
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|since| since.as_millis())
            .unwrap_or_default();
        // A browser on the network asks the server its console came from;
        // the address on this machine's own interface is no use to it.
        let (url, chunk) = if remote {
            (crate::logic::video::video_url(path), REMOTE_CHUNK)
        } else {
            (crate::logic::video::video_source_url(path), LOCAL_CHUNK)
        };
        Some((format!("{url}?v={changed}-{}", metadata.len()), chunk))
    }
    #[cfg(not(any(target_arch = "wasm32", feature = "network")))]
    {
        let _ = path;
        None
    }
}

/// The bytes as the page is given them: put down in the page directly where
/// this code runs in it, and as base64 inside the call where it does not.
#[cfg(target_arch = "wasm32")]
fn hand_over(path: &str, bytes: &[u8]) -> String {
    use wasm_bindgen::{JsCast, JsValue};

    let handed = (|| {
        let viewer =
            js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("cantaraPdf")).ok()?;
        let give = js_sys::Reflect::get(&viewer, &JsValue::from_str("give"))
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        give.call2(
            &viewer,
            &JsValue::from_str(path),
            &js_sys::Uint8Array::from(bytes),
        )
        .ok()
    })();
    match handed {
        Some(_) => "null".to_string(),
        None => js(&BASE64.encode(bytes)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn hand_over(_path: &str, bytes: &[u8]) -> String {
    js(&BASE64.encode(bytes))
}

/// Makes sure the window holds the document.
///
/// The page reads it from [`address_of`] if it can. Otherwise the file crosses
/// into the page once per window. Several callers may ask at the same time —
/// the presenter console's overview mounts every slide of a document at once —
/// and only one of them is told to hand the document over; the others wait in
/// the page until it is there.
pub async fn ensure_open(path: &str) -> bool {
    let (pdfjs, worker) = pdfjs_urls();
    let (url, chunk) = match address_of(path) {
        Some((url, chunk)) => (js(&url), chunk),
        None => ("null".to_string(), LOCAL_CHUNK),
    };
    let acquired = document::eval(&call(&format!(
        "return await window.cantaraPdf.acquire({}, {url}, {chunk}, {}, {});",
        js(path),
        js(&pdfjs),
        js(&worker),
    )))
    .await;

    match acquired {
        Ok(state) if state.get("ok").and_then(|ok| ok.as_bool()) == Some(true) => return true,
        Ok(state) if state.get("wanted").and_then(|wanted| wanted.as_bool()) == Some(true) => {}
        Ok(state) => {
            log::error!("could not open the PDF {path}: {state}");
            return false;
        }
        Err(error) => {
            log::error!("could not reach the PDF viewer for {path}: {error:?}");
            return false;
        }
    }

    let Some(bytes) = read_pdf(path) else {
        log::warn!("could not read the PDF {path}");
        let _ = document::eval(&call(&format!(
            "window.cantaraPdf.abandon({}); return {{}};",
            js(path)
        )))
        .await;
        return false;
    };

    let handover = document::eval(&call(&format!(
        "return await window.cantaraPdf.open({}, {}, {}, {});",
        js(path),
        hand_over(path, &bytes),
        js(&pdfjs),
        js(&worker),
    )))
    .await;

    match handover {
        Ok(result) if result.get("ok").and_then(|ok| ok.as_bool()) == Some(true) => true,
        Ok(result) => {
            log::error!(
                "could not open the PDF {path}: {}",
                result
                    .get("error")
                    .and_then(|error| error.as_str())
                    .unwrap_or("unknown")
            );
            false
        }
        Err(error) => {
            log::error!("could not open the PDF {path}: {error:?}");
            false
        }
    }
}

/// Whether the page reads the document from its address, rather than having
/// been handed it. For [`crate::logic::pdf_check`].
#[cfg(all(feature = "desktop", feature = "test-harness"))]
pub async fn was_read_from_address(path: &str) -> bool {
    document::eval(&call(&format!(
        "return {{ address: window.cantaraPdf.addressOf({}) }};",
        js(path)
    )))
    .await
    .is_ok_and(|state| {
        state
            .get("address")
            .is_some_and(|address| address.is_string())
    })
}

/// Draws a page onto a canvas that is on screen.
///
/// `transition` is the CSS class of the effect the slide should arrive with,
/// started at the moment the page appears. The canvas is not rebuilt between
/// the pages of one document — that is what keeps the previous page up until
/// the new one has been drawn — so there is no new element to start an
/// animation by itself.
pub async fn show(canvas_id: &str, path: &str, page: u32, transition: &str) -> bool {
    if !ensure_open(path).await {
        return false;
    }
    let drawn = document::eval(&call(&format!(
        "return await window.cantaraPdf.show({}, {}, {}, {});",
        js(canvas_id),
        js(path),
        page,
        js(transition)
    )))
    .await;

    match drawn {
        Ok(result) => result.get("drawn").and_then(|drawn| drawn.as_bool()) == Some(true),
        Err(error) => {
            log::error!("could not draw page {page} of {path}: {error:?}");
            false
        }
    }
}

/// Builds the scrolling document of the detail view over a container of empty
/// canvases.
pub async fn setup_scroll(container_id: &str, path: &str) -> bool {
    if !ensure_open(path).await {
        return false;
    }
    let built = document::eval(&call(&format!(
        "return await window.cantaraPdf.setupScroll({}, {});",
        js(container_id),
        js(path)
    )))
    .await;

    match built {
        Ok(result) => result.get("ok").and_then(|ok| ok.as_bool()) == Some(true),
        Err(error) => {
            log::error!("could not build the scrolling view of {path}: {error:?}");
            false
        }
    }
}

/// How wide a page is drawn for anything that is not being displayed.
///
/// The width a slide has on a full-HD screen, which is what a deck exported
/// from this presentation is meant to look like.
pub const EXPORT_WIDTH: u32 = 1920;

/// A page of a PDF as a `data:` URL, drawn with nothing on screen.
///
/// This is the operation that makes a page usable away from the presentation.
/// The pptx export needs every slide as a picture whether or not it is being
/// shown, and streaming will want the same; neither has a canvas to draw into
/// and neither should have to put one on screen to get a picture out.
///
/// Rendering happens in the window's own page, so a window has to exist — on
/// the desktop and on the web there always is one. It does *not* have to be
/// visible: a page renders just as well while the window is behind another one
/// or minimised, which is what the frame fallback in `pdf_viewer.js` is for.
pub async fn page_image(path: &str, page: u32, width: u32) -> Option<String> {
    if !ensure_open(path).await {
        return None;
    }
    let rendered = document::eval(&call(&format!(
        "return await window.cantaraPdf.pageImage({}, {}, {});",
        js(path),
        page,
        width
    )))
    .await;

    match rendered {
        Ok(result) => match result.get("data").and_then(|data| data.as_str()) {
            Some(data) => Some(data.to_string()),
            None => {
                log::warn!(
                    "could not render page {page} of {path}: {}",
                    result
                        .get("error")
                        .and_then(|error| error.as_str())
                        .unwrap_or("no picture came back")
                );
                None
            }
        },
        Err(error) => {
            log::error!("could not render page {page} of {path}: {error:?}");
            None
        }
    }
}

/// A picture slide's path, split into the document and the page it names.
///
/// A PDF added to a presentation becomes a picture slide whose path carries the
/// page as a fragment — `handout.pdf#page=2`. Anything else is an ordinary
/// picture and has no page.
pub fn pdf_page_of(path: &str) -> Option<(String, u32)> {
    let document = path.split('#').next().unwrap_or(path).to_string();
    if !document.to_lowercase().ends_with(".pdf") {
        return None;
    }
    let page = path
        .split("#page=")
        .nth(1)
        .and_then(|number| number.parse().ok())
        .unwrap_or(1);
    Some((document, page))
}

// ── How many pages a document has ────────────────────────────────────────────
//
// Asked by the field where a user says which pages to show, so that "page 7"
// on a one-page handout can be answered rather than silently ignored. Counting
// means opening and parsing the file, which a view must not do while it draws
// — the same rule the pictures follow. So the count is made on a background
// thread and read from here, and a view that has not got one yet simply says
// nothing about the range.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// The counts, by the path they were read from. `None` means the file could
/// not be read — remembered so it is not tried again on every draw.
static PAGE_COUNTS: OnceLock<Mutex<HashMap<PathBuf, Option<u32>>>> = OnceLock::new();

/// Counts up as counts arrive, so a view knows to look again. A background
/// thread cannot write to a signal; a counter it can.
static PAGE_COUNT_GENERATION: AtomicU64 = AtomicU64::new(0);

/// How many documents are still being counted.
static PAGE_COUNTS_OUTSTANDING: AtomicUsize = AtomicUsize::new(0);

fn page_counts() -> &'static Mutex<HashMap<PathBuf, Option<u32>>> {
    PAGE_COUNTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// How many pages the document has, if that has already been worked out.
///
/// Never reads a file. `None` means "not yet, or not readable", and a caller
/// draws that as no answer rather than as a wrong one.
pub fn page_count(path: &Path) -> Option<u32> {
    page_counts().lock().ok()?.get(path).copied().flatten()
}

/// Counts up as counts arrive.
pub fn page_count_generation() -> u64 {
    PAGE_COUNT_GENERATION.load(Ordering::Relaxed)
}

/// Whether any document is still being counted.
pub fn page_counts_in_progress() -> bool {
    PAGE_COUNTS_OUTSTANDING.load(Ordering::Relaxed) > 0
}

/// Works out the page count off the calling thread.
///
/// Returns at once, and does nothing for a document that has been counted
/// already — so a view may call it on every draw.
pub fn prepare_page_count(path: PathBuf) {
    {
        let Ok(mut counts) = page_counts().lock() else {
            return;
        };
        if counts.contains_key(&path) {
            return;
        }
        // Claimed straight away, so that two draws in a row do not both count
        // the same file. The entry is filled in when the answer is there.
        counts.insert(path.clone(), None);
    }
    PAGE_COUNTS_OUTSTANDING.fetch_add(1, Ordering::Relaxed);

    let count = move || {
        let found = read_page_count(&path);
        if let Ok(mut counts) = page_counts().lock() {
            counts.insert(path, found);
        }
        PAGE_COUNTS_OUTSTANDING.fetch_sub(1, Ordering::Relaxed);
        PAGE_COUNT_GENERATION.fetch_add(1, Ordering::Relaxed);
    };

    // A browser has no threads; there the file is already in memory and the
    // parsing is paid here and now.
    #[cfg(target_arch = "wasm32")]
    count();

    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(count);
}

/// When a file was changed and how long it is: what tells a count apart from
/// that of the file that has replaced it.
#[cfg(not(target_arch = "wasm32"))]
type Stamp = (Option<std::time::SystemTime>, u64);

/// How many pages the document has, read if need be.
///
/// Parsing a document of some megabytes takes a noticeable part of a second,
/// and every start and every update of a presentation asks for it. So a count
/// is kept for as long as the file stays the same.
#[cfg(not(target_arch = "wasm32"))]
pub fn pages_of(path: &Path) -> Result<u32, Box<dyn std::error::Error>> {
    static COUNTED: OnceLock<Mutex<HashMap<PathBuf, (Stamp, u32)>>> = OnceLock::new();
    let counted = COUNTED.get_or_init(Default::default);

    let about = std::fs::metadata(path)?;
    let stamp = (about.modified().ok(), about.len());
    if let Ok(counted) = counted.lock()
        && let Some((known, pages)) = counted.get(path)
        && *known == stamp
    {
        return Ok(*pages);
    }

    // Not under the lock: other documents are counted at the same time.
    let pages = u32::try_from(lopdf::Document::load(path)?.get_pages().len())?;
    if let Ok(mut counted) = counted.lock() {
        counted.insert(path.to_path_buf(), (stamp, pages));
    }
    Ok(pages)
}

/// Opens the document and counts its pages.
fn read_page_count(path: &Path) -> Option<u32> {
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = crate::logic::settings::RepositoryType::web_read_file(&path.to_string_lossy())?;
        let document = lopdf::Document::load_mem(&bytes).ok()?;
        u32::try_from(document.get_pages().len()).ok()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pages_of(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path with a backslash or a quote in it — which is to say every path on
    /// Windows — must not be able to break the call it is put into.
    #[test]
    fn a_path_cannot_break_the_call_it_goes_into() {
        assert_eq!(js(r"C:\Songs\a.pdf"), r#""C:\\Songs\\a.pdf""#);
        assert_eq!(js(r#"od"d.pdf"#), r#""od\"d.pdf""#);
    }

    /// The page a picture slide names, which is how a PDF reaches a
    /// presentation.
    #[test]
    fn a_picture_slide_names_a_document_and_a_page() {
        assert_eq!(
            pdf_page_of("handout.pdf#page=2"),
            Some(("handout.pdf".to_string(), 2))
        );
        // No page named is the first one.
        assert_eq!(
            pdf_page_of("handout.PDF"),
            Some(("handout.PDF".to_string(), 1))
        );
    }

    /// An ordinary picture is not a PDF page and must not be treated as one.
    #[test]
    fn a_picture_that_is_not_a_pdf_names_no_page() {
        assert_eq!(pdf_page_of("background.png"), None);
        assert_eq!(pdf_page_of(""), None);
    }

    /// Every call waits for the viewer rather than assuming the script tag has
    /// been run — it is put into the head by an effect, and a call can come
    /// first.
    #[test]
    fn a_call_waits_for_the_viewer() {
        let body = call("return 1;");

        assert!(body.contains("window.cantaraPdf"));
        assert!(body.ends_with("return 1;"));
    }
}
