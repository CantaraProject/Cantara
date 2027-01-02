//! Checking, in the program itself, that a video starts when its slide is
//! opened, that the windows show the same moment of it, that one of them is
//! heard, and that it stands still where it is paused.
//!
//! The presentation and the console are windows of their own here, each with a
//! page and a player of its own: what goes wrong between them does not go wrong
//! in one page that draws both.
//!
//! Run with `cantara --test-harness video`, or `video-alone` for a presentation
//! without a console, under a display and from the source folder.

use dioxus::prelude::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::live_windows::{WindowTarget, handles};
use super::start_check::{fail, home, launch_with, until};

const PATIENCE: Duration = Duration::from_secs(10);

/// How far two windows may be apart while the video plays: what they leave
/// uncorrected, and the time it takes to ask the one after the other.
const TOGETHER: f64 = super::video::DRIFT_TOLERANCE + 0.4;

const LOOK: &str = r#"(() => {
    const video = document.querySelector(".slide-video-live");
    if (!video) return null;
    return {
        at: video.currentTime,
        paused: video.paused,
        muted: video.muted,
        source: video.currentSrc.split("/").pop(),
        problem: video.error ? video.error.message : "",
    };
})()"#;

#[derive(serde::Deserialize, Clone, Debug)]
struct Seen {
    at: f64,
    paused: bool,
    muted: bool,
    source: String,
    problem: String,
}

pub fn run(console: bool) -> ! {
    let films = std::env::current_dir()
        .unwrap_or_default()
        .join("fixtures/video");
    if !films.is_dir() {
        fail("there is no fixtures/video/ here");
    }
    launch_with(
        &[("Films", &films)],
        console,
        if console { WithConsole } else { Alone },
    )
}

/// The video in the console, which is in the main window.
async fn in_console() -> Option<Seen> {
    let answer = document::eval(&format!("return {LOOK};")).await.ok()?;
    serde_json::from_value(answer).ok()
}

/// What `script` answers in the window the room sees.
async fn ask_the_room(script: &str) -> Option<String> {
    let (_, _, window) = handles()
        .into_iter()
        .find(|(target, ..)| matches!(target, WindowTarget::View(_)))?;
    let (answer, answered) = futures_channel::oneshot::channel();
    let answer = Mutex::new(Some(answer));
    window
        .webview
        .evaluate_script_with_callback(script, move |said| {
            if let Some(answer) = answer.lock().ok().and_then(|mut answer| answer.take()) {
                let _ = answer.send(said);
            }
        })
        .ok()?;
    answered.await.ok()
}

async fn in_room() -> Option<Seen> {
    serde_json::from_str(&ask_the_room(LOOK).await?).ok()
}

/// Looks at the windows until `holds` is true of what is in them.
async fn until_seen(console: bool, what: &str, holds: impl Fn(&[Seen]) -> bool) -> Vec<Seen> {
    let asked = Instant::now();
    loop {
        let room = in_room().await;
        let here = if console { in_console().await } else { None };
        let seen: Vec<Seen> = room.into_iter().chain(here).collect();
        if seen.len() == 1 + usize::from(console) && holds(&seen) {
            return seen;
        }
        if asked.elapsed() > PATIENCE {
            println!("        {seen:?}");
            fail(what);
        }
        super::timer::sleep(Duration::from_millis(100)).await;
    }
}

fn together(seen: &[Seen], slack: f64) -> bool {
    seen.windows(2)
        .all(|pair| (pair[0].at - pair[1].at).abs() <= slack)
}

async fn press(label: &str) {
    until(
        &format!("there is no “{label}”"),
        &format!(
            r#"const button = document.querySelector('[aria-label="{label}"]');
               if (button) button.click();
               return !!button;"#
        ),
    )
    .await;
}

async fn drive(console: bool) {
    until(
        "the library was not shown",
        r#"const videos = document.querySelector('.selection-sidebar [title="Videos"]');
           if (videos && !window.__videos) { window.__videos = true; videos.click(); }
           return document.querySelectorAll(".selection_item").length === 2;"#,
    )
    .await;
    until(
        "nothing could be selected",
        r#"if (!window.__clicked) {
               window.__clicked = true;
               document.querySelectorAll(".selection_item").forEach((item) => item.click());
           }
           const start = document.querySelector("button.primary.smaller-buttons");
           return !!start && !start.disabled;"#,
    )
    .await;
    super::timer::sleep(Duration::from_millis(500)).await;
    let _ = document::eval(r#"document.querySelector("button.primary.smaller-buttons").click();"#)
        .await;

    let seen = until_seen(console, "the video did not start by itself", |seen| {
        seen.iter().all(|video| !video.paused && video.at > 0.5)
    })
    .await;
    println!("  ok    it starts by itself ({:.1} s)", seen[0].at);
    if let Some(problem) = seen.iter().find(|video| !video.problem.is_empty()) {
        fail(&problem.problem);
    }

    super::timer::sleep(Duration::from_secs(2)).await;
    until_seen(console, "the windows show different moments", |seen| {
        seen.iter().all(|video| !video.paused && video.at > 2.0) && together(seen, TOGETHER)
    })
    .await;
    println!("  ok    it plays on, and every window shows the same");

    let seen = until_seen(console, "not exactly one window is heard", |seen| {
        seen.iter().filter(|video| !video.muted).count() == 1
    })
    .await;
    if console && !seen[0].muted {
        fail("the presentation is heard and not the console");
    }
    println!("  ok    one window is heard");

    if console {
        press("Forward ten seconds").await;
        until_seen(console, "the jump was not carried out", |seen| {
            seen.iter().all(|video| video.at > 11.0) && together(seen, TOGETHER)
        })
        .await;
        println!("  ok    it jumps in every window");

        press("Pause").await;
        let before = until_seen(console, "the windows are not paused alike", |seen| {
            seen.iter().all(|video| video.paused) && together(seen, 0.15)
        })
        .await;
        super::timer::sleep(Duration::from_secs(1)).await;
        until_seen(console, "the paused video has moved", |seen| {
            seen.iter()
                .all(|video| video.paused && (video.at - before[0].at).abs() < 0.15)
        })
        .await;
        println!(
            "  ok    it is paused at {:.2} s in every window",
            before[0].at
        );
    }

    // The next slide is another video, and the first was paused, or is still
    // playing.
    let first = seen[0].source.clone();
    let _ = ask_the_room(r#"document.querySelector(".presentation").click()"#).await;
    until_seen(console, "the next video did not start by itself", |seen| {
        seen.iter()
            .all(|video| video.source != first && !video.paused && video.at > 0.5 && video.at < 8.0)
    })
    .await;
    println!("  ok    the next one starts by itself, from its beginning");

    let _ = std::fs::remove_dir_all(home());
    std::process::exit(0);
}

#[component]
fn WithConsole() -> Element {
    use_future(|| drive(true));
    rsx! { crate::App {} }
}

#[component]
fn Alone() -> Element {
    use_future(|| drive(false));
    rsx! { crate::App {} }
}
