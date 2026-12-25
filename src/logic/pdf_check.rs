//! Checking, in a real window, that the page reads a PDF from its address.
//!
//! How a page is allowed to read a file of this computer differs between the
//! web views, and one that is not allowed to does not fail: the document is
//! handed over as text instead, as [`crate::logic::pdf`] says, and all there
//! is to notice is that a large one takes a long time. Playwright reaches no
//! desktop window, so this opens one, has a page drawn, and says how long that
//! took and which way the document came.
//!
//! Run with `cantara --test-harness pdf [file]`, under a display, in a build
//! made by `dx` — without it the window has no PDF.js to load.

use dioxus::prelude::*;

use crate::logic::pdf;

/// Opens the window, makes the check and exits with whether it held.
pub fn run() -> ! {
    crate::logic::window_platform::prepare();

    let window = dioxus::desktop::tao::window::WindowBuilder::new()
        .with_title("Cantara — reading a PDF")
        .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(800.0, 450.0));

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                .with_window(window)
                .with_menu(None),
        )
        .launch(Reading);

    std::process::exit(0)
}

#[component]
fn Reading() -> Element {
    use_future(|| async {
        let path = std::env::args()
            .nth(3)
            .unwrap_or_else(crate::logic::fixtures::pdf_path);
        println!("reading {path}");

        let started = std::time::Instant::now();
        let drawn = pdf::show("page", &path, 1, "").await;
        let took = started.elapsed().as_millis();
        if !drawn {
            println!("  FAIL  the first page was not drawn");
            std::process::exit(1);
        }
        println!("  ok    the first page was drawn after {took} ms");

        if !pdf::was_read_from_address(&path).await {
            println!("  FAIL  the document was handed over whole");
            std::process::exit(1);
        }
        println!("  ok    the page read the document itself");
        std::process::exit(0);
    });

    rsx! {
        document::Script { src: pdf::PDF_VIEWER_JS }
        crate::components::video_host::VideoAssetHost {}
        div { class: "presentation", style: "width: 100vw; height: 100vh;",
            canvas { id: "page" }
        }
    }
}
