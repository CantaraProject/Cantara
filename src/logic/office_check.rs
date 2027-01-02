//! Checking, in a real window, that the slides of a presentation are drawn and
//! that what happens on them happens.
//!
//! The library that draws them loads its parsers as WebAssembly, in a worker,
//! from the program itself. Whether a web view allows that, and lets the page
//! read the presentation from its address, is something no browser test can
//! say. So this opens a window, goes through the pages of a service with
//! "next" and "previous", and looks at what is on the stage.
//!
//! Run with `cantara --test-harness office [file]`, under a display, in a build
//! made by `dx` — without it the window has nothing to draw with.

use dioxus::prelude::*;
use std::time::Duration;

use crate::components::monitor_view::DesignedPresentation;
use crate::components::presentation_components::PresentationRole;
use crate::logic::office::{Place, place_of, viewer};
use crate::logic::states::RunningPresentation;

const PATIENCE: Duration = Duration::from_secs(15);

/// Prints what the program says about it: a check that fails without a reason
/// is of little use.
struct Aloud;

impl log::Log for Aloud {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            println!("  {}  {}", record.level(), record.args());
        }
    }

    fn flush(&self) {}
}

/// Opens the window, makes the check and exits with whether it held.
pub fn run() -> ! {
    if log::set_logger(&Aloud).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    crate::logic::window_platform::prepare();

    let window = dioxus::desktop::tao::window::WindowBuilder::new()
        .with_title("Cantara — showing a presentation")
        .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(960.0, 540.0));

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                .with_window(window)
                .with_menu(None),
        )
        .launch(Showing);

    std::process::exit(0)
}

/// Whether the step of `place` takes any time. Something that just appears is
/// there at once, and has nothing to play.
fn effects_of(place: &Place) -> bool {
    crate::logic::office::deck(&place.path).is_some_and(|deck| {
        deck.pages.get(place.page - 1).is_some_and(|page| {
            page.drawn(place.step, true, "")
                .iter()
                .any(|layer| !layer.keyframes.is_empty())
        })
    })
}

/// What is on the stage, as the page itself says.
const LOOK: &str = r#"
    const pages = Array.from(document.querySelectorAll('.office-page'));
    const page = pages[0];
    if (!page) return { pages: 0 };
    const layers = Array.from(page.querySelectorAll('canvas'));
    const empty = layers.filter(function (canvas) {
        if (!canvas.width) return true;
        const small = document.createElement('canvas');
        small.width = small.height = 64;
        small.getContext('2d').drawImage(canvas, 0, 0, 64, 64);
        const data = small.getContext('2d').getImageData(0, 0, 64, 64).data;
        for (let i = 3; i < data.length; i += 4) if (data[i]) return false;
        return true;
    });
    return {
        pages: pages.length,
        page: Number(page.dataset.page),
        step: Number(page.dataset.step),
        drawn: page.hasAttribute('data-drawn'),
        animated: layers.filter((layer) => layer.getAnimations().length > 0).length,
        empty: empty.length,
        playing: layers.some((layer) =>
            layer.getAnimations().some((animation) => animation.playState !== 'finished')),
        visible: layers.filter(function (layer) {
            const style = getComputedStyle(layer);
            return style.visibility === 'visible' && Number(style.opacity) > 0;
        }).length,
        address: window.cantaraOffice.addressOf(page.dataset.office),
    };
"#;

async fn look() -> serde_json::Value {
    document::eval(LOOK).await.unwrap_or_default()
}

fn fail(what: &str, seen: &serde_json::Value) -> ! {
    println!("  FAIL  {what}: {seen}");
    std::process::exit(1);
}

/// Waits until the page of `place` is up, drawn and alone on the stage.
async fn arrived(place: &Place) -> serde_json::Value {
    let started = std::time::Instant::now();
    loop {
        let seen = look().await;
        if seen["page"] == place.page
            && seen["step"] == place.step
            && seen["drawn"] == true
            && seen["pages"] == 1
        {
            return seen;
        }
        if started.elapsed() > PATIENCE {
            fail(&format!("page {} never arrived", place.page), &seen);
        }
        crate::logic::timer::sleep(Duration::from_millis(50)).await;
    }
}

/// Counts the frames in which no page can be seen, for as long as the window
/// is open.
const WATCH: &str = r#"
    window.cantaraBlank = { frames: 0, pages: '' };
    (function look() {
        const pages = Array.from(document.querySelectorAll('.office-page'));
        if (!pages.some((page) => page.hasAttribute('data-drawn'))) {
            window.cantaraBlank.frames += 1;
            window.cantaraBlank.pages = pages.map((page) => page.dataset.page).join(', ');
        }
        requestAnimationFrame(look);
    })();
    return null;
"#;

/// Waits until the effects of `place` are over, and looks whether what can be
/// seen then is what the file says.
async fn ended_as_it_should(place: &Place) {
    let expected = crate::logic::office::deck(&place.path)
        .and_then(|deck| Some(deck.pages.get(place.page - 1)?.standing(place.step).len()));
    let started = std::time::Instant::now();
    loop {
        let seen = look().await;
        // Asked again rather than believed at once: a web view may say that an
        // animation is over a moment before the styles do.
        let visible = seen["visible"].as_u64().map(|count| count as usize);
        if seen["playing"] == false && visible == expected {
            return;
        }
        if started.elapsed() > PATIENCE {
            fail(
                &format!("not the {expected:?} layers there should be"),
                &seen,
            );
        }
        crate::logic::timer::sleep(Duration::from_millis(50)).await;
    }
}

fn place_on_wall(running: &RunningPresentation) -> Option<Place> {
    place_of(&running.get_current_slide()?.slide_content)
}

#[component]
fn Showing() -> Element {
    let mut running = use_signal(|| {
        let path = std::env::args()
            .nth(3)
            .unwrap_or_else(crate::logic::fixtures::presentation_path);
        println!("showing {path}");
        let mut running = crate::logic::fixtures::service_of_presentation(&path);
        running.jump_to(0, 0);
        running
    });
    use_context_provider(|| {
        crate::logic::contexts::SharedPresentations(Signal::new(vec![running.peek().clone()]))
    });

    use_future(move || async move {
        let slides = running.peek().presentation[0].slides.len();

        // Somebody who goes on faster than the pages can be drawn, before any
        // of them has been.
        let first = place_on_wall(&running.peek());
        if let Some(first) = first {
            arrived(&first).await;
        }
        let _ = document::eval(WATCH).await;
        for _ in 1..slides {
            running.write().next_slide();
            crate::logic::timer::sleep(Duration::from_millis(30)).await;
        }
        let last = place_on_wall(&running.peek());
        if let Some(last) = last {
            arrived(&last).await;
        }
        let blank = document::eval("return window.cantaraBlank;")
            .await
            .unwrap_or_default();
        if blank["frames"] != 0 {
            fail("the stage was empty between two pages", &blank);
        }
        println!("  ok    never empty, however fast");
        running.write().jump_to(0, 0);

        let mut before: Option<Place> = None;
        for _ in 0..slides {
            let Some(place) = place_on_wall(&running.peek()) else {
                fail("nothing is up", &serde_json::Value::Null);
            };
            let seen = arrived(&place).await;
            if seen["empty"] != 0 {
                fail("a layer was not drawn", &seen);
            }
            if !seen["address"].is_string() {
                fail("the presentation was handed over whole", &seen);
            }
            let same_page = before
                .as_ref()
                .is_some_and(|before| before.same_page(&place));
            if same_page && effects_of(&place) && seen["animated"] == 0 {
                fail("an effect did not play", &seen);
            }
            ended_as_it_should(&place).await;
            println!("  ok    page {}, step {}", place.page, place.step);
            before = Some(place);
            running.write().next_slide();
        }

        for _ in 1..slides {
            running.write().previous_slide();
            let Some(place) = place_on_wall(&running.peek()) else {
                fail("nothing is up", &serde_json::Value::Null);
            };
            let seen = arrived(&place).await;
            if seen["animated"] != 0 {
                fail("an effect played on the way back", &seen);
            }
            ended_as_it_should(&place).await;
        }
        println!("  ok    and all the way back");

        // What the stream and the export ask for, with nothing on screen.
        let on_wall = place_on_wall(&running.peek());
        if let Some(place) = on_wall {
            let layer = viewer::layer_picture(&place.path, place.page, 0, 640).await;
            let page = viewer::page_picture(&place.path, place.page, 0, 640).await;
            if [layer, page]
                .iter()
                .any(|picture| picture.as_ref().is_none_or(|data| data.len() < 1000))
            {
                fail("no picture came back", &serde_json::Value::Null);
            }
            println!("  ok    pictures for the stream and the export");
        }
        std::process::exit(0);
    });

    rsx! {
        document::Script { src: viewer::OFFICE_VIEWER_JS }
        crate::components::video_host::VideoAssetHost {}
        div { style: "position: fixed; inset: 0;",
            DesignedPresentation {
                running_presentation: running,
                role: PresentationRole::Audience,
            }
        }
    }
}
