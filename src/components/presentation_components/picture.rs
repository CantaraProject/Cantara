//! Picture and PDF slides.

use super::*;

#[component]
pub(super) fn SimplePictureSlideComponent(
    picture_slide: SimplePictureSlide,
    #[props(default)] transition: String,
    /// Whether this is the slide of a running presentation rather than a
    /// picture of a slide. See [`office::OfficeSlide`].
    #[props(default)]
    live: bool,
) -> Element {
    let path = get_picture_path(&picture_slide);

    if let Some(place) = crate::logic::office::Place::of(&path) {
        return rsx! {
            office::OfficeSlide { place, transition, live }
        };
    }

    // Check if this is a PDF; the path may contain a #page=N fragment
    let base_path = path.split('#').next().unwrap_or(&path).to_string();
    let is_pdf = base_path.to_lowercase().ends_with(".pdf");

    if is_pdf {
        let page_num: u32 = path
            .split("#page=")
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);

        return rsx! {
            div { style: "width: 100%; height: 100%; display: flex; align-items: center; justify-content: center; z-index: 2;",
                PdfPageCanvas { pdf_path: base_path, page_num, transition }
            }
        };
    }

    // The picture goes to the page inline. A file system path in `src` is not
    // something a web view can fetch, which is why every picture slide showed
    // the broken-image placeholder — see [`crate::logic::images`]. A viewer in
    // the network is given a name to fetch it by instead.
    let Some(source) = crate::logic::contexts::picture_address(&path) else {
        log::warn!("could not read the picture {path}");
        return rsx! {
            div { style: "width: 100%; height: 100%; z-index: 2;" }
        };
    };

    rsx! {
        div { style: "{PICTURE_FRAME_STYLE}",
            img {
                src: "{source}",
                style: "{PICTURE_STYLE}",
            }
        }
    }
}

/// The box the whole projection is drawn in: the window, and nothing of the
/// surrounding page.
///
/// `all: initial` because this window shows a design and not an application —
/// nothing PicoCSS puts on a page belongs on a wall. The full width and height
/// because everything inside is sized as a share of it: a `.presentation` given
/// `height: 100%` against a parent with no height is a `.presentation` of no
/// height, and what that looks like is a black strip across the top of an
/// otherwise white screen.
///
/// Shared with `crate::logic::measure` — which is behind the `test-harness`
/// feature, so it is named here rather than linked — which opens a window to check that
/// the projection is drawn correctly. Written out there as well, it came up
/// 1264×377 in a 1280×720 window and reported that as fine — a measuring rig
/// reproducing the very failure it is meant to detect.
pub(crate) const PRESENTATION_WINDOW_STYLE: &str =
    "all: initial; margin: 0; width: 100%; height: 100%;";

/// The box a picture is fitted into: the whole cell, centred.
///
/// Shared with [`crate::components::stream_render`], which turns a PDF page
/// into a picture for the network — a page *is* a picture there, so it has to
/// be fitted the same way rather than by a second set of rules that happen to
/// look similar.
pub(crate) const PICTURE_FRAME_STYLE: &str = "width: 100%; height: 100%; display: flex; align-items: center; \
     justify-content: center; z-index: 2;";

/// The picture itself: as large as the slide allows, never distorted.
///
/// `max-width` alone only ever shrinks, so a picture smaller than the slide was
/// left sitting in the middle at its own size instead of filling the screen.
/// `object-fit: contain` is what keeps the proportions while it does.
pub(crate) const PICTURE_STYLE: &str = "width: 100%; height: 100%; object-fit: contain;";

/// Which document a slide shows a page of, if it shows one.
///
/// A PDF is the one kind of slide whose element is kept from one page to the
/// next: the canvas holds the page that is up until the next has been drawn,
/// so the identity of the element on the stage is the *document* rather than
/// the slide. Everything else — text, and a picture, which is inlined into the
/// page and arrives with it — is there as soon as it is drawn and gets an
/// element per slide.
pub(super) fn pdf_document_of(content: &SlideContent) -> Option<String> {
    match content {
        SlideContent::PdfPage(page) => Some(page.pdf_path.clone()),
        SlideContent::SimplePicture(picture) => {
            crate::logic::pdf::pdf_page_of(&get_picture_path(picture)).map(|(document, _)| document)
        }
        _ => None,
    }
}

/// Which element on the stage a slide shares with others, if it does: the pages
/// of a document have one between them, which holds what is up until what comes
/// next has been drawn.
pub(super) fn shared_element_of(content: &SlideContent) -> Option<String> {
    match crate::logic::office::place_of(content) {
        Some(place) => Some(format!("office:{}", place.path)),
        None => pdf_document_of(content).map(|document| format!("pdf:{document}")),
    }
}

/// A page of a PDF, drawn by the viewer that lives in the page.
///
/// The element is deliberately kept between the pages of one document: what is
/// on it stays there until the next page has been drawn beside it and copied
/// across, so a slide change never shows an empty screen. That is also why the
/// effect the slide arrives with is started from `pdf_viewer.js` rather than by
/// a CSS class on a newly created element — there is no new element.
///
/// Everything about the rendering itself is in [`crate::logic::pdf`].
#[component]
pub(crate) fn PdfPageCanvas(
    pdf_path: String,
    page_num: u32,
    /// The CSS class of the configured effect, started when the page appears.
    /// Nothing chosen means nothing happens.
    #[props(default)]
    transition: String,
) -> Element {
    // One identity per mount. The element outlives a slide, so this must not
    // be derived from the page — the canvas holds the page that is up until
    // the next one has been drawn, and an id that moved with the page would
    // change under the effect that is drawing into it.
    //
    // The scope's number rather than a fresh [`Uuid`], for the reason spelled
    // out at [`AbcNotationRenderer`]: a random id makes every rendering of the
    // slide differ from the last, which turns the stream's "this has not
    // changed" check into "this changes every second". A scope id is stable
    // for the same tree and unique within it, so two pages of the same
    // document side by side on a stage monitor still get a canvas each.
    let canvas_id = use_hook(|| format!("pdf-canvas-{}", scope_handle()));

    // Drawn when the canvas appears *and* again whenever the page changes.
    // `onmounted` fires only when the element is created, and this element is
    // reused from one page to the next.
    {
        let canvas_id = canvas_id.clone();
        let pdf_path = pdf_path.clone();
        let transition = transition;
        use_effect(use_reactive!(|(pdf_path, page_num, transition)| {
            let canvas_id = canvas_id.clone();
            spawn(async move {
                crate::logic::pdf::show(&canvas_id, &pdf_path, page_num, &transition).await;
            });
        }));
    }

    rsx! {
        canvas {
            id: "{canvas_id}",
            // Which page this is, in the markup rather than only in the effect
            // above.
            //
            // The effect is what draws it *here*, with pdf.js, into a canvas.
            // A rendering made without a browser — the network stream, which
            // renders these components to HTML — can do neither, and carried
            // an empty box: a viewer saw the design's background and nothing
            // on it. With these the markup says which page it depicts, and
            // whoever displays it can put the picture of that page in its
            // place. See [`crate::components::stream_render`].
            "data-pdf": "{pdf_path}",
            "data-page": "{page_num}",
            // Not shown until a page has been drawn onto it, so an empty
            // canvas is never part of the picture.
            style: "display: block; max-width: 100%; max-height: 100%; visibility: hidden;",
        }
    }
}

/// A PDF as a document to read: every page under the last, in a column that
/// scrolls.
///
/// The pages are drawn as they come near the viewport rather than all at once
/// — a scanned score runs to hundreds of them — and the mechanics of that are
/// in `cantaraPdf.setupScroll`.
#[component]
pub(crate) fn PdfScrollView(pdf_path: String, pages: u32) -> Element {
    let mount_id = use_hook(Uuid::new_v4);
    let container_id = format!("pdf-scroll-{}", mount_id.as_simple());

    // Built when the view appears and again whenever the document changes.
    // `onmounted` cannot do the second part: opening another PDF gives this
    // component new props but the same container element, so the node is
    // updated rather than mounted and the view would go on showing whichever
    // document was opened first.
    {
        let container_id = container_id.clone();
        let pdf_path = pdf_path.clone();
        use_effect(use_reactive!(|(pdf_path, pages)| {
            // The page count is a dependency because the canvases for a longer
            // document have to exist before the view is built over them.
            let _ = pages;
            let container_id = container_id.clone();
            spawn(async move {
                crate::logic::pdf::setup_scroll(&container_id, &pdf_path).await;
            });
        }));
    }

    rsx! {
        div {
            id: "{container_id}",
            class: "pdf-scroll",
            for page in 1..=pages.max(1) {
                canvas {
                    // The document is part of the key, so the canvases of one
                    // PDF are never handed on to the next: a reused element
                    // still carries the page drawn into it.
                    key: "{pdf_path}-{page}",
                    class: "pdf-scroll-page",
                    "data-page": "{page}",
                }
            }
        }
    }
}

/// The inline copy of a picture, at the size a preview needs it.
///
/// For the views that can live without it for a moment — a thumbnail, the
/// design preview. Reading and encoding a background photograph while
/// rendering blocks the window, and a design with a large picture took seconds
/// to open because of it. Here nothing is read on the render: the picture is
/// asked for, `None` is drawn until it lands, and the view is redrawn when it
/// does. See [`crate::logic::images`].
///
/// The scaled-down copy is preferred over the full one. A design's background
/// is whatever photograph the user picked, and those come off a camera —
/// several thousand pixels across. On the wall that is the point; in a preview
/// four hundred pixels wide it is not, and it is not free either, because the
/// picture is not merely shown small but **rescaled on every paint**. Scrolling
/// a settings page past one asks for that sixty times a second, and where the
/// engine does not keep the scaled copy, the scroll stalls and then jumps to
/// catch up.
pub(super) fn use_inlined_picture(path: Option<PathBuf>) -> Option<String> {
    // The path arrives as a prop, which is not something an effect can watch,
    // so it is mirrored into a signal — as [`PresentationViewer`] does with
    // its presentation.
    let mut wanted: Signal<Option<PathBuf>> = use_signal(|| path.clone());
    if *wanted.peek() != path {
        wanted.set(path.clone());
    }

    // Counts up as pictures arrive. Read below, while rendering, because that
    // is what subscribes this view to it.
    let mut images_ready: Signal<u64> = use_signal(crate::logic::images::image_generation);
    let mut thumbnails_ready: Signal<u64> = use_signal(crate::logic::images::thumbnail_generation);

    // The small copy is the one that will be used; the full one is asked for
    // as well, so that something can be drawn while the scaling is still going
    // on and the preview is never blank.
    use_effect(move || {
        if let Some(path) = wanted() {
            crate::logic::images::prepare_thumbnails(vec![path]);
        }

        spawn(async move {
            loop {
                let generation = crate::logic::images::thumbnail_generation();
                if generation != *thumbnails_ready.peek() {
                    thumbnails_ready.set(generation);
                }
                if !crate::logic::images::thumbnails_in_progress() {
                    return;
                }
                let _ = document::eval("await new Promise(r => setTimeout(r, 100))").await;
            }
        });
    });

    use_effect(move || {
        let Some(path) = wanted() else {
            return;
        };
        if crate::logic::images::cached_image_data_url(&path).is_some() {
            return;
        }
        crate::logic::images::prepare_image_data_urls(vec![path]);

        // The encoding happens on a thread, which cannot write to a signal, so
        // the view looks for the result instead and stops as soon as it is in.
        spawn(async move {
            loop {
                let generation = crate::logic::images::image_generation();
                if generation != *images_ready.peek() {
                    images_ready.set(generation);
                }
                if !crate::logic::images::images_in_progress() {
                    return;
                }
                let _ = document::eval("await new Promise(r => setTimeout(r, 100))").await;
            }
        });
    });

    let _ = images_ready();
    let _ = thumbnails_ready();

    path.and_then(|path| {
        crate::logic::images::thumbnail(&path)
            .or_else(|| crate::logic::images::cached_image_data_url(&path))
    })
}
