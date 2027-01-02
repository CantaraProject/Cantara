//! Checking, in the program itself, that a presentation starts: that the
//! window goes on answering while it is prepared, that the notice comes and
//! goes, that both windows open, and that "next" still works once the main
//! window cannot be seen.
//!
//! The program is given settings of its own, in a folder that is made for the
//! check, with the songs and documents of `testfiles/` for a library.
//!
//! Run with `cantara --test-harness start`, under a display and from the
//! source folder.

use dioxus::desktop::{tao, window};
use dioxus::prelude::*;
use std::time::{Duration, Instant};

use crate::logic::live_windows::{WindowTarget, open_windows};
use crate::logic::settings::{Repository, Settings};

const PATIENCE: Duration = Duration::from_secs(15);

pub(super) fn fail(why: &str) -> ! {
    println!("  FAIL  {why}");
    std::process::exit(1)
}

/// The folder of the check's own settings.
pub(super) fn home() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("cantara-start-check-{}", std::process::id()))
}

/// Opens the program, makes the check and exits with whether it held.
pub fn run() -> ! {
    let library = std::env::current_dir()
        .unwrap_or_default()
        .join("testfiles");
    if !library.is_dir() {
        fail("there is no testfiles/ here");
    }
    launch(&[("Test", &library)], Driven)
}

/// Opens the program with settings of its own and the folders of `library`,
/// inside a component that drives it.
pub(super) fn launch(library: &[(&str, &std::path::Path)], driven: fn() -> Element) -> ! {
    launch_with(library, true, driven)
}

/// The same, with or without a presenter console beside the presentation.
pub(super) fn launch_with(
    library: &[(&str, &std::path::Path)],
    console: bool,
    driven: fn() -> Element,
) -> ! {
    crate::logic::window_platform::prepare();

    let home = home();
    if std::fs::create_dir_all(&home).is_err() {
        fail("there is no folder for the settings");
    }
    // Before anything reads them, and before there is a second thread.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", &home);
        std::env::set_var("LOCALAPPDATA", &home);
    }
    let mut settings = Settings::load();
    settings.wizard_completed = true;
    settings.show_presenter_console = console;
    settings.presenter_console_in_main_window = true;
    settings.repositories = library
        .iter()
        .map(|(name, folder)| {
            Repository::new_local_folder(name.to_string(), folder.to_string_lossy().into_owned())
        })
        .collect();
    settings.save();

    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        fail("the program has stopped answering");
    });

    dioxus::LaunchBuilder::new()
        .with_cfg(
            dioxus::desktop::Config::new()
                .with_custom_head(crate::logic::window_edits::HEAD.to_string())
                .with_window(tao::window::WindowBuilder::new().with_title("Cantara — check"))
                .with_menu(None),
        )
        .launch(driven);
    std::process::exit(0)
}

/// Waits until `script` returns true in the main window's page.
pub(super) async fn until(what: &str, script: &str) {
    let asked = Instant::now();
    loop {
        let answer = document::eval(script).await;
        if answer.ok().and_then(|value| value.as_bool()) == Some(true) {
            return;
        }
        if asked.elapsed() > PATIENCE {
            fail(what);
        }
        crate::logic::timer::sleep(Duration::from_millis(30)).await;
    }
}

#[component]
fn Driven() -> Element {
    use_future(|| async {
        until(
            "the library was not shown",
            r#"return document.querySelectorAll(".selection_item").length > 0;"#,
        )
        .await;
        // Everything that is in the list of songs, and what a start leaves
        // behind: whether the notice was there.
        until(
            "nothing could be selected",
            r#"if (!window.__clicked) {
                   window.__clicked = true;
                   document.querySelectorAll(".selection_item").forEach((item) => item.click());
                   window.__notice = false;
                   new MutationObserver(() => {
                       if (document.querySelector(".start-notice")) window.__notice = true;
                   }).observe(document.body, { childList: true, subtree: true });
               }
               const start = document.querySelector("button.primary.smaller-buttons");
               return !!start && !start.disabled;"#,
        )
        .await;
        crate::logic::timer::sleep(Duration::from_millis(500)).await;

        let started = Instant::now();
        let _ =
            document::eval(r#"document.querySelector("button.primary.smaller-buttons").click();"#)
                .await;
        while !open_windows()
            .iter()
            .any(|(target, _)| matches!(target, WindowTarget::View(_)))
        {
            if started.elapsed() > PATIENCE {
                fail("no presentation window opened");
            }
            crate::logic::timer::sleep(Duration::from_millis(20)).await;
        }
        until(
            "the console did not come up in the main window",
            r#"return !!document.querySelector(".slide-counter");"#,
        )
        .await;
        until(
            "the notice did not come, or did not go",
            r#"return window.__notice && !document.querySelector(".start-notice");"#,
        )
        .await;
        println!(
            "  ok    the presentation was there after {:?}",
            started.elapsed()
        );

        // As when the projection covers it, or somebody minimises it.
        window().set_visible(false);
        crate::logic::timer::sleep(Duration::from_millis(300)).await;
        until(
            "the console has stopped with its window hidden",
            r#"const counter = document.querySelector(".slide-counter");
               window.__first ??= counter.textContent;
               if (counter.textContent !== window.__first) return true;
               counter.nextElementSibling.click();
               return false;"#,
        )
        .await;
        println!("  ok    the next slide came with the main window hidden");
        let _ = std::fs::remove_dir_all(home());
        std::process::exit(0);
    });

    rsx! { crate::App {} }
}
