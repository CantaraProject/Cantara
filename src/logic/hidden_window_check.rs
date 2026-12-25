//! Checking, with real windows, that one nobody can see does not hold up the
//! others.
//!
//! The main window is hidden, as it is when it was minimised or the projection
//! covers it, and what a second window shows is then changed again and again.
//! Without [`crate::logic::window_edits`] the first of these changes never
//! arrives: that was the program standing still at the start of a
//! presentation.
//!
//! Run with `cantara --test-harness hidden`, under a display. To see it fail,
//! set `CANTARA_CHECK_WITHOUT_HEAD`.

use dioxus::desktop::{Window, WindowConfig, tao, window};
use dioxus::prelude::*;
use std::time::{Duration, Instant};

const CHANGES: u32 = 20;
/// For one change. A window that draws takes a few hundredths of a second.
const PATIENCE: Duration = Duration::from_secs(2);

fn head() -> String {
    match std::env::var_os("CANTARA_CHECK_WITHOUT_HEAD") {
        Some(_) => String::new(),
        None => crate::logic::window_edits::HEAD.to_string(),
    }
}

/// Opens the windows, makes the check and exits with whether it held.
pub fn run() -> ! {
    crate::logic::window_platform::prepare();

    // Not a task of the program, which stands still if the check fails.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(40));
        println!("  FAIL  the windows have stopped answering");
        std::process::exit(1);
    });

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(head())
                .with_window(tao::window::WindowBuilder::new().with_title("Cantara — hidden"))
                .with_menu(None),
        )
        .launch(Windows);
    std::process::exit(0)
}

#[component]
fn Windows() -> Element {
    let counter = use_signal(|| 0_u32);
    let shown = use_signal(|| None::<u32>);

    use_future(move || async move {
        let (mut counter, shown) = (counter, shown);
        let arrives = async |wanted: u32| {
            let asked = Instant::now();
            while *shown.peek() != Some(wanted) {
                if asked.elapsed() > PATIENCE {
                    return None;
                }
                crate::logic::timer::sleep(Duration::from_millis(5)).await;
            }
            Some(asked.elapsed())
        };

        // The second window has to be loaded first.
        let started = Instant::now();
        while arrives(0).await.is_none() {
            if started.elapsed() > Duration::from_secs(20) {
                println!("  FAIL  the second window did not open");
                std::process::exit(1);
            }
        }

        window().set_visible(false);
        crate::logic::timer::sleep(Duration::from_millis(500)).await;
        let hidden = document::eval("return document.hidden;").await;
        if hidden.ok().and_then(|value| value.as_bool()) != Some(true) {
            println!("  FAIL  the main window was not hidden, so nothing can be said");
            std::process::exit(1);
        }

        let mut slowest = Duration::ZERO;
        for change in 1..=CHANGES {
            counter.set(change);
            let Some(took) = arrives(change).await else {
                println!("  FAIL  change {change} did not reach the second window");
                std::process::exit(1);
            };
            slowest = slowest.max(took);
        }
        println!("  ok    {CHANGES} changes arrived, the slowest after {slowest:?}");
        std::process::exit(0);
    });

    rsx! {
        // Changed as well, so that this window has something to confirm.
        p { "{counter}" }
        Window {
            config: WindowConfig::new().with_custom_head(head()).with_menu(None),
            Second { counter, shown }
        }
    }
}

/// Reports what its page shows.
#[component]
fn Second(counter: Signal<u32>, shown: Signal<Option<u32>>) -> Element {
    use_future(move || async move {
        loop {
            let read = document::eval(
                r#"const el = document.getElementById("counter");
                   return el ? el.textContent : "";"#,
            )
            .await;
            let read = read
                .ok()
                .and_then(|value| value.as_str().and_then(|text| text.parse().ok()));
            if *shown.peek() != read {
                shown.set(read);
            }
            crate::logic::timer::sleep(Duration::from_millis(5)).await;
        }
    });
    rsx! {
        p { id: "counter", "{counter}" }
    }
}
