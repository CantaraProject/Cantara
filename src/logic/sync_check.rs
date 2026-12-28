//! Checking, in a real window, that what one surface of a service changes
//! reaches the others.
//!
//! The presentation window, the presenter console and the console's preview
//! of a Markdown slide each hold their own copy of the running presentation
//! and keep it in step with the shared one. Playwright reaches no desktop
//! window, and a test that renders markup without a web view cannot say
//! whether an effect or a listener in the page ever runs. These open one, as
//! [`crate::logic::measure`] does, and check:
//!
//! - `scroll`: a Markdown slide follows the shared scroll position, and
//!   scrolling it moves the shared position;
//! - `slides`: the console's "next" reaches the shared presentation and the
//!   presentation page, and a change made in the presentation page reaches the
//!   shared presentation and the console;
//! - `timer`: the slides move on by themselves, one at a time, and a change
//!   that is not one of the slide does not make them wait anew;
//! - `timer-alone`: they do so as well where only the console is on a screen,
//!   as on a phone.
//!
//! Both pages are drawn in one window. That is not a shortcut: every window
//! is part of the one `VirtualDom` (see [`crate::components::window_host`]),
//! and the keeping in step is between components, not between windows.
//!
//! Run with `cantara --test-harness scroll`, `… slides`, `… timer`
//! or `… timer-alone`, under a display.

use dioxus::prelude::*;
use std::time::Duration;

use crate::components::monitor_view::DesignedPresentation;
use crate::components::presentation_components::PresentationRole;
use crate::logic::contexts::SharedPresentations;
use crate::logic::sourcefiles::SourceFileType;
use crate::logic::states::RunningPresentation;

/// Where the first check moves the shared position to, and the second the
/// slide itself. Far enough apart, and far enough from the top, that neither
/// can be met by accident.
const FROM_ELSEWHERE: f64 = 150.0;
const BY_HAND: f64 = 400.0;

/// How close a position has to come: the page rounds scroll offsets to
/// device pixels.
const CLOSE_ENOUGH: f64 = 3.0;

/// How long the other side is given to follow.
const PATIENCE: Duration = Duration::from_secs(5);

fn say(line: &str) {
    println!("{line}");
}

/// A Markdown slide long enough to scroll through, in a service standing on it.
fn markdown_service() -> RunningPresentation {
    let paragraphs: Vec<String> = (1..=80)
        .map(|n| format!("Paragraph {n}: a line of a long Markdown document."))
        .collect();
    let slides = crate::logic::presentation::slides_from_markdown(&paragraphs.join("\n\n"));
    crate::logic::fixtures::service_of(slides, "Notes.md", SourceFileType::Markdown)
}

/// Which check [`run`] makes.
#[derive(Clone, Copy)]
pub enum Check {
    Scroll,
    Slides,
    Timer,
    TimerAlone,
}

impl Check {
    /// The check a harness argument names.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "scroll" => Some(Check::Scroll),
            "slides" => Some(Check::Slides),
            "timer" => Some(Check::Timer),
            "timer-alone" => Some(Check::TimerAlone),
            _ => None,
        }
    }
}

/// Opens the window, makes the check and exits with whether it held.
pub fn run(check: Check) -> ! {
    crate::logic::window_platform::prepare();

    let window = dioxus::desktop::tao::window::WindowBuilder::new()
        .with_title("Cantara — keeping in step")
        .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(800.0, 450.0))
        .with_resizable(false);

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                .with_window(window)
                .with_menu(None),
        )
        .launch(match check {
            Check::Scroll => Scrolling,
            Check::Slides => Slides,
            Check::Timer => Timed,
            Check::TimerAlone => TimedAlone,
        });

    std::process::exit(0)
}

/// The scroll offset of the Markdown slide in the page, if it is there.
async fn page_position() -> Option<f64> {
    document::eval(
        r#"
        const el = document.querySelector(".markdown-slide");
        return el ? el.scrollTop : null;
        "#,
    )
    .await
    .ok()
    .and_then(|value| value.as_f64())
}

/// Waits until `reached` says yes, or [`PATIENCE`] is up.
async fn eventually(mut reached: impl AsyncFnMut() -> bool) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < PATIENCE {
        if reached().await {
            return true;
        }
        crate::logic::timer::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[component]
fn Scrolling() -> Element {
    say("checking the scroll position of a Markdown slide");
    let shared =
        use_context_provider(|| SharedPresentations(Signal::new(vec![markdown_service()]))).0;
    let running_presentation = use_signal(markdown_service);

    use_future(move || async move {
        let mut shared = shared;
        let mut failures = Vec::new();

        // The slide has to be drawn, and taller than its box, before there is
        // anything to scroll. The box is given a height here: the presentation
        // window gets it from `main.css`, which a binary built without `dx`
        // cannot serve — the measuring harness has the same limit — and this
        // checks the keeping in step, not the layout.
        let scrollable = eventually(async || {
            document::eval(
                r#"
                const el = document.querySelector(".markdown-slide");
                if (!el) { return false; }
                el.style.height = "300px";
                return el.scrollHeight > el.clientHeight + 500;
                "#,
            )
            .await
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
        })
        .await;
        if !scrollable {
            say("  FAIL  the Markdown slide was not drawn, or cannot be scrolled");
            std::process::exit(1);
        }

        // 1. From elsewhere into this window.
        if let Some(first) = shared.write().first_mut() {
            first.markdown_scroll_position = FROM_ELSEWHERE;
        }
        let followed = eventually(async || {
            page_position()
                .await
                .is_some_and(|position| (position - FROM_ELSEWHERE).abs() < CLOSE_ENOUGH)
        })
        .await;
        if followed {
            say("  ok    the slide follows the shared position");
        } else {
            let at = page_position().await;
            say(&format!(
                "  FAIL  the slide did not follow the shared position: it is at {at:?}"
            ));
            failures.push("page");
        }

        // 2. From this window out.
        let _ = document::eval(&format!(
            r#"document.querySelector(".markdown-slide").scrollTop = {BY_HAND};"#
        ))
        .await;
        let reported = eventually(async || {
            shared
                .peek()
                .first()
                .is_some_and(|rp| (rp.markdown_scroll_position - BY_HAND).abs() < CLOSE_ENOUGH)
        })
        .await;
        if reported {
            say("  ok    scrolling the slide moves the shared position");
        } else {
            let at = shared.peek().first().map(|rp| rp.markdown_scroll_position);
            say(&format!(
                "  FAIL  scrolling the slide did not reach the shared position: it is at {at:?}"
            ));
            failures.push("shared");
        }

        if failures.is_empty() {
            say("\nthe scroll position is kept in step both ways");
            std::process::exit(0);
        }
        std::process::exit(1);
    });

    rsx! {
        DesignedPresentation {
            running_presentation,
            design: None,
            role: PresentationRole::Audience,
        }
    }
}

/// Runs `script` in the page and gives back what it returned as text.
async fn page_text(script: &str) -> String {
    document::eval(script)
        .await
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// The presentation page and the console, side by side, on one service.
#[component]
fn Slides() -> Element {
    say("checking that the console and the presentation keep in step");
    let shared = use_context_provider(|| {
        SharedPresentations(Signal::new(vec![crate::logic::fixtures::song_service()]))
    })
    .0;
    use_context_provider(|| {
        crate::logic::settings::SettingsContext(Signal::new(
            crate::logic::settings::Settings::default(),
        ))
    });
    // A console in a window of its own, as on the desktop: it has no router,
    // and it is not a remote one, which was always kept in step by effects.
    use_context_provider(|| crate::logic::console_host::ConsoleHost::SeparateWindow);

    use_future(move || async move {
        let mut shared = shared;
        let mut failures = 0;
        let first_line = crate::logic::fixtures::FIRST_LINE;

        let drawn = eventually(async || {
            page_text(
                r##"
                const audience = document.getElementById("audience");
                const counter = document.querySelector("#console .slide-counter");
                return audience && counter ? "yes" : "";
                "##,
            )
            .await
                == "yes"
        })
        .await;
        if !drawn {
            say("  FAIL  the presentation page and the console were not both drawn");
            std::process::exit(1);
        }
        let counter = || {
            page_text(
                r##"return document.querySelector("#console .slide-counter").textContent.trim();"##,
            )
        };
        let starting_counter = counter().await;

        // 1. The console's "next": the button after the slide counter.
        let _ = document::eval(
            r##"document.querySelector("#console .slide-counter").nextElementSibling.click();"##,
        )
        .await;
        let reached = eventually(async || {
            page_text(r##"return document.getElementById("audience").innerText;"##)
                .await
                .contains(first_line)
        })
        .await;
        if reached {
            say("  ok    the console's next slide reaches the presentation page");
        } else {
            say(&format!(
                "  FAIL  the presentation page did not show the next slide (the console counts {})",
                counter().await
            ));
            failures += 1;
        }
        if counter().await == starting_counter {
            say("  FAIL  the console's own counter did not move");
            failures += 1;
        }

        // 2. The presentation page's black screen, toggled with its key.
        let _ = document::eval(
            r##"
            document.querySelector("#audience [tabindex]").dispatchEvent(
                new KeyboardEvent("keydown", { key: "b", bubbles: true }));
            "##,
        )
        .await;
        let shared_black =
            eventually(async || shared.peek().first().is_some_and(|rp| rp.is_black_screen)).await;
        if shared_black {
            say("  ok    the presentation page's black screen reaches the shared presentation");
        } else {
            say(
                "  FAIL  the presentation page's black screen did not reach the shared presentation",
            );
            failures += 1;
        }

        // 3. Back from the shared presentation, as another window would: the
        //    black screen off again, and both pages follow.
        if let Some(first) = shared.write().first_mut() {
            first.is_black_screen = false;
            first.next_slide();
        }
        let followed = eventually(async || {
            page_text(r##"return document.getElementById("audience").innerText;"##)
                .await
                .contains(crate::logic::fixtures::SECOND_LINE)
        })
        .await;
        if followed {
            say("  ok    a change to the shared presentation reaches the presentation page");
        } else {
            say("  FAIL  the presentation page did not follow the shared presentation");
            failures += 1;
        }

        if failures == 0 {
            say("\nthe console and the presentation keep in step");
            std::process::exit(0);
        }
        std::process::exit(1);
    });

    rsx! {
        div { id: "audience", style: "height: 50vh; overflow: hidden;",
            crate::components::presentation_components::PresentationPage {}
        }
        div { id: "console",
            crate::components::presenter_console_components::PresenterConsolePage {}
        }
    }
}

/// A service whose slides move on every two seconds.
fn timed_service() -> RunningPresentation {
    let mut running = crate::logic::fixtures::song_service();
    for chapter in &mut running.presentation {
        chapter.timer_settings_option = Some(crate::logic::settings::SlideTimerSettings {
            timer_seconds: 2,
            ..Default::default()
        });
    }
    running
}

/// Provides a service with a slide timer and settings to show it with, and
/// exits with whether its slides move on by themselves.
fn use_watched_timer() {
    let shared = use_context_provider(|| SharedPresentations(Signal::new(vec![timed_service()]))).0;
    use_context_provider(|| {
        crate::logic::settings::SettingsContext(Signal::new(
            crate::logic::settings::Settings::default(),
        ))
    });
    use_context_provider(|| crate::logic::console_host::ConsoleHost::SeparateWindow);

    use_future(move || async move {
        let mut shared = shared;
        let slide = move || {
            shared
                .peek()
                .first()
                .and_then(|running| running.position.as_ref())
                .map_or(0, |position| position.slide_total())
        };
        let mut seen = vec![slide()];
        let started = std::time::Instant::now();
        // Something else about the presentation changes the whole time, as it
        // does when a window is resized or a video reports where it is.
        let mut width = 800.0;
        while started.elapsed() < Duration::from_secs(9) {
            crate::logic::timer::sleep(Duration::from_millis(300)).await;
            width += 1.0;
            if let Some(first) = shared.write().first_mut() {
                first.presentation_resolution = (width as u32, 450);
            }
            let now = slide();
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        if seen.starts_with(&[0, 1, 2, 3]) {
            say(&format!("  ok    the slides went {seen:?}"));
            std::process::exit(0);
        }
        say(&format!(
            "  FAIL  the slides should have gone 0, 1, 2, 3 and went {seen:?}"
        ));
        std::process::exit(1);
    });
}

/// The presentation page and the console, on a service with a slide timer.
#[component]
fn Timed() -> Element {
    say("checking that the slides move on by themselves");
    use_watched_timer();

    rsx! {
        div { id: "audience", style: "height: 50vh; overflow: hidden;",
            crate::components::presentation_components::PresentationPage {}
        }
        div { id: "console",
            crate::components::presenter_console_components::PresenterConsolePage {}
        }
    }
}

/// The console on its own, with no window the audience sees.
#[component]
fn TimedAlone() -> Element {
    say("checking that the slides move on with nothing but the console");
    use_watched_timer();
    use_context_provider(|| crate::components::window_host::OpenWindows(Signal::new(vec![])));
    crate::components::presentation_components::use_timer_without_a_screen(false);

    rsx! {
        crate::components::presenter_console_components::PresenterConsolePage {}
    }
}
