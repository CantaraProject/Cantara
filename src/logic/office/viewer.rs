//! Talking to the library in the page that draws a presentation's slides.
//!
//! The counterpart of [`crate::logic::pdf`], and built the same way: the page
//! holds what has been opened (`assets/office_viewer.js`), and what crosses
//! over is a few dozen bytes for each call. The presentation itself — the one
//! with a slide for each layer, [`Deck::layered`] — is read by the page from an
//! address where there is one, and handed over where there is not.

use dioxus::prelude::*;

use super::{Deck, deck};

/// The viewer, loaded once per window by whichever root renders slides.
pub const OFFICE_VIEWER_JS: Asset = asset!(
    "/assets/office_viewer.js",
    // Only dx's web build brings the esbuild that makes it smaller.
    AssetOptions::js().with_minify(cfg!(target_arch = "wasm32"))
);

/// The library that draws, put together by `packaging/scripts/bundle-office.mjs`.
///
/// A folder, because the program in it asks for its neighbours by their names:
/// the two parsers, which are WebAssembly, and a worker.
const OFFICE_LIB: Asset = asset!("/node_modules/cantara-office", AssetOptions::folder());

fn js(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

fn library() -> String {
    js(&format!("{OFFICE_LIB}/office.mjs"))
}

/// Wraps a call so it waits for the viewer to have been loaded: the script tag
/// is put into the head by an effect, and a call can come first.
fn call(body: &str) -> String {
    format!(
        "for (var i = 0; i < 100 && !window.cantaraOffice; i++) {{ \
             await new Promise(function (r) {{ setTimeout(r, 20); }}); \
         }}\n\
         if (!window.cantaraOffice) return {{ error: 'the slide viewer was not loaded' }};\n\
         {body}"
    )
}

/// Where the page can read the layered presentation itself.
///
/// `None` in a browser and in the window of the phone app, where there is no
/// such address: the file is in this program's memory and is handed over from
/// there.
#[cfg(feature = "network")]
fn address_of(path: &str) -> Option<String> {
    let remote = crate::logic::console_host::ConsoleHost::current().is_remote();
    if !remote && cfg!(not(feature = "desktop")) {
        return None;
    }
    // With the version in it, so that a presentation that was saved again
    // while Cantara is open is read again.
    let metadata = std::fs::metadata(path).ok()?;
    let changed = metadata
        .modified()
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_millis())
        .unwrap_or_default();
    // A browser on the network asks the server its console came from.
    let url = if remote {
        crate::logic::video::video_url(path)
    } else {
        crate::logic::video::video_source_url(path)
    };
    Some(format!("{url}?v={changed}-{}", metadata.len()))
}

#[cfg(not(feature = "network"))]
fn address_of(_path: &str) -> Option<String> {
    None
}

/// The bytes as the page is given them: put down in it directly where this
/// code runs in it, and as base64 inside the call where it does not.
fn hand_over(path: &str, deck: &Deck) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::{JsCast, JsValue};
        let handed = (|| {
            let viewer =
                js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("cantaraOffice"))
                    .ok()?;
            let give = js_sys::Reflect::get(&viewer, &JsValue::from_str("give"))
                .ok()?
                .dyn_into::<js_sys::Function>()
                .ok()?;
            give.call2(
                &viewer,
                &JsValue::from_str(path),
                &js_sys::Uint8Array::from(&*deck.layered),
            )
            .ok()
        })();
        if handed.is_some() {
            return "null".to_string();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = path;
    js(&BASE64.encode(&deck.layered))
}

/// Carries out a call and gives back what it says, unless that is an error.
async fn ask(body: &str, path: &str) -> Option<serde_json::Value> {
    match document::eval(&call(body)).await {
        Ok(answer) => match answer.get("error").and_then(|error| error.as_str()) {
            Some(error) => {
                log::error!("the slides of {path} cannot be drawn: {error}");
                None
            }
            None => Some(answer),
        },
        Err(error) => {
            log::error!("could not reach the slide viewer for {path}: {error:?}");
            None
        }
    }
}

fn says(answer: &serde_json::Value, name: &str) -> bool {
    answer.get(name).and_then(|value| value.as_bool()) == Some(true)
}

/// Makes sure the window holds the presentation. Several callers may ask at a
/// time; one of them is told to hand it over, and the others wait in the page.
pub async fn ensure_open(path: &str) -> bool {
    let url = address_of(path).map_or("null".to_string(), |url| js(&url));
    let library = library();
    let key = js(path);
    let Some(state) = ask(
        &format!("return await window.cantaraOffice.acquire({key}, {url}, {library});"),
        path,
    )
    .await
    else {
        return false;
    };
    if says(&state, "ok") {
        return true;
    }

    let Some(deck) = deck(path) else {
        let _ = document::eval(&call(&format!(
            "window.cantaraOffice.abandon({key}); return {{}};"
        )))
        .await;
        return false;
    };
    let bytes = hand_over(path, &deck);
    ask(
        &format!("return await window.cantaraOffice.open({key}, {bytes}, {library});"),
        path,
    )
    .await
    .is_some_and(|state| says(&state, "ok"))
}

/// Draws the layers of the page with this id, which is on screen. `next` are
/// the layers of the pages that come after it: drawn once nobody is waiting, so
/// that turning to them takes no time.
pub async fn draw(page_id: &str, path: &str, next: &[Vec<usize>]) -> bool {
    if !ensure_open(path).await {
        return false;
    }
    let next = serde_json::to_string(next).unwrap_or_else(|_| "[]".to_string());
    ask(
        &format!(
            "return await window.cantaraOffice.draw({}, {next});",
            js(page_id)
        ),
        path,
    )
    .await
    .is_some_and(|state| says(&state, "drawn"))
}

fn layers_of(path: &str, page: usize, step: usize) -> Option<String> {
    let deck = deck(path)?;
    let page = deck.pages.get(page.checked_sub(1)?)?;
    serde_json::to_string(&page.standing(step)).ok()
}

/// Draws a page as it stands after `step` onto the canvas with this id.
pub async fn still(canvas_id: &str, path: &str, page: usize, step: usize) -> bool {
    let Some(layers) = layers_of(path, page, step) else {
        return false;
    };
    if !ensure_open(path).await {
        return false;
    }
    ask(
        &format!(
            "return await window.cantaraOffice.still({}, {}, {layers});",
            js(canvas_id),
            js(path)
        ),
        path,
    )
    .await
    .is_some_and(|state| says(&state, "drawn"))
}

async fn picture(path: &str, layers: &str, width: u32) -> Option<String> {
    if !ensure_open(path).await {
        return None;
    }
    ask(
        &format!(
            "return await window.cantaraOffice.picture({}, {layers}, {width});",
            js(path)
        ),
        path,
    )
    .await?
    .get("data")?
    .as_str()
    .map(String::from)
}

/// A page as it stands after `step`, as a `data:` URL of a PNG, with nothing on
/// screen.
pub async fn page_picture(path: &str, page: usize, step: usize, width: u32) -> Option<String> {
    picture(path, &layers_of(path, page, step)?, width).await
}

/// One layer of a page by itself, transparent where it is empty. This is what
/// a viewer on the network is sent; the effects reach them as CSS.
#[cfg(feature = "network")]
pub async fn layer_picture(path: &str, page: usize, layer: usize, width: u32) -> Option<String> {
    let deck = deck(path)?;
    let index = deck
        .pages
        .get(page.checked_sub(1)?)?
        .layers
        .get(layer)?
        .index;
    let alone =
        serde_json::to_string(&[super::timeline::Standing::untouched(index, layer == 0)]).ok()?;
    picture(path, &alone, width).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Windows path has a backslash in it, and a file name may have a
    /// quote.
    #[test]
    fn a_path_cannot_break_the_call_it_goes_into() {
        assert_eq!(js(r#"C:\od"d.pptx"#), r#""C:\\od\"d.pptx""#);
    }

    #[test]
    fn a_still_is_the_page_after_its_effects() {
        let first = layers_of("testfiles/Animated.pptx", 2, 0).expect("the page is there");
        let last = layers_of("testfiles/Animated.pptx", 2, 3).expect("the page is there");
        let count = |layers: &str| layers.matches("\"index\"").count();
        assert!(count(&first) < count(&last), "{first}\n{last}");
        assert_eq!(layers_of("testfiles/Animated.pptx", 0, 0), None);
        assert_eq!(layers_of("testfiles/Animated.pptx", 99, 0), None);
    }
}
