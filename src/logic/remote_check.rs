//! Checking, in the program itself, that a presentation of another Cantara is
//! found by its address, drawn in windows of this one, and controlled from
//! them.
//!
//! The other Cantara is the test harness, started as a program of its own; the
//! two only know each other over the network. See
//! `docs/specs/0014-remote-presentations.md`.
//!
//! Run with `cantara --test-harness remote`, under a display and from the
//! source folder.

use dioxus::prelude::*;
use std::io::{Read, Write};
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::live_windows::{WindowTarget, handles};
use super::start_check::{home, launch, until};

const PATIENCE: Duration = Duration::from_secs(15);

const CONTROL: &str = "127.0.0.1:8431";
const SHARED_AT: &str = "127.0.0.1:8430";
const PASSWORD: &str = "check";

/// The other Cantara.
static OTHER: Mutex<Option<Child>> = Mutex::new(None);

fn stop_the_other() {
    if let Ok(mut other) = OTHER.lock()
        && let Some(mut other) = other.take()
    {
        let _ = tell_the_other("/stop");
        let _ = other.kill();
        let _ = other.wait();
    }
    let _ = std::fs::remove_dir_all(home());
}

fn fail(why: &str) -> ! {
    stop_the_other();
    super::start_check::fail(why)
}

fn tell_the_other(command: &str) -> Option<String> {
    let mut socket = std::net::TcpStream::connect(CONTROL).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    write!(socket, "GET {command} HTTP/1.1\r\nHost: {CONTROL}\r\n\r\n").ok()?;
    // It hangs up without having read all of the request, which may arrive as
    // an error after the answer.
    let mut answer = Vec::new();
    let _ = socket.read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer).into_owned();
    answer.starts_with("HTTP/1.1 200").then_some(answer)
}

/// Opens the program, makes the check and exits with whether it held.
pub fn run() -> ! {
    let other = std::env::current_exe()
        .and_then(|program| Command::new(program).arg(super::harness::FLAG).spawn());
    match (other, OTHER.lock()) {
        (Ok(started), Ok(mut other)) => *other = Some(started),
        _ => fail("the other Cantara did not start"),
    }
    let asked = Instant::now();
    while tell_the_other("/show?service=words").is_none() {
        if asked.elapsed() > PATIENCE {
            fail("the other Cantara does not answer");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    for command in ["/team-on", &format!("/console-on?password={PASSWORD}")] {
        if tell_the_other(command).is_none() {
            fail("the other Cantara did not share its pages");
        }
    }
    launch(&[], Driven)
}

/// What `script` answers in the window of `kind`, once it is not empty.
async fn answer_of(windows_before: usize, script: &str, why: &str) -> String {
    let asked = Instant::now();
    loop {
        let window = handles()
            .into_iter()
            .filter(|(target, ..)| matches!(target, WindowTarget::Remote(_)))
            .nth(windows_before);
        if let Some((_, _, window)) = window {
            let (answer, answered) = futures_channel::oneshot::channel();
            let answer = Mutex::new(Some(answer));
            let _ = window
                .webview
                .evaluate_script_with_callback(script, move |said| {
                    if let Some(answer) = answer.lock().ok().and_then(|mut answer| answer.take()) {
                        let _ = answer.send(said);
                    }
                });
            let said = answered.await.unwrap_or_default();
            let said = serde_json::from_str::<String>(&said).unwrap_or_default();
            if !said.is_empty() {
                return said;
            }
        }
        if asked.elapsed() > PATIENCE {
            fail(why);
        }
        super::timer::sleep(Duration::from_millis(50)).await;
    }
}

/// Types `address` into the search field and takes the offer it is about.
async fn open_by_address(address: &str) {
    let typed = serde_json::to_string(address).unwrap_or_default();
    until(
        "nothing was offered for the address",
        &format!(
            r#"const field = document.getElementById("searchinput");
               if (!field) return false;
               if (field.value !== {typed}) {{
                   field.value = {typed};
                   field.dispatchEvent(new Event("input", {{ bubbles: true }}));
               }}
               return document.querySelectorAll(".search-remote-title").length === 5;"#
        ),
    )
    .await;
    // Long enough to be seen, and photographed.
    super::timer::sleep(Duration::from_millis(500)).await;
    let _ = document::eval(r#"document.querySelector(".search-remote-title").click();"#).await;
}

/// The words on the slide of a presentation window, other than `before`.
async fn words(before: &str, why: &str) -> String {
    let before = serde_json::to_string(before).unwrap_or_default();
    answer_of(
        0,
        &format!(
            r#"(() => {{
                   const slide = document.querySelector(".remote-page");
                   const words = slide ? slide.innerText.trim() : "";
                   return words === {before} ? "" : words;
               }})()"#
        ),
        why,
    )
    .await
}

#[component]
fn Driven() -> Element {
    use_future(|| async {
        open_by_address(SHARED_AT).await;
        let first = words("", "the presentation is not in its window").await;
        println!("  ok    the presentation is drawn here");

        if tell_the_other("/next").is_none() {
            fail("the other Cantara does not move on");
        }
        let second = words(&first, "the next slide did not arrive").await;
        println!("  ok    it follows the other computer");

        open_by_address(&format!("{SHARED_AT}/console")).await;
        answer_of(
            1,
            &format!(
                r#"(() => {{
                       const field = document.querySelector("input[type=password]");
                       if (!field) return "";
                       field.value = "{PASSWORD}";
                       field.dispatchEvent(new Event("input", {{ bubbles: true }}));
                       setTimeout(() => field.form.requestSubmit(), 200);
                       return "asked";
                   }})()"#
            ),
            "nobody asked for the password of the console",
        )
        .await;
        answer_of(
            1,
            r#"(() => {
                   const counter = document.querySelector(".slide-counter");
                   if (!counter) return "";
                   // Back, as the slide after this one is empty.
                   counter.previousElementSibling.click();
                   return "clicked";
               })()"#,
            "the console did not open",
        )
        .await;
        words(&second, "the console did not move the other computer").await;
        println!("  ok    its console controls the other computer");

        open_by_address(&format!("{SHARED_AT}/teamview")).await;
        answer_of(
            2,
            r#"document.querySelector(".team-stage") ? "there" : """#,
            "the team view did not open",
        )
        .await;
        println!("  ok    the team view is there");
        super::timer::sleep(Duration::from_millis(500)).await;

        stop_the_other();
        std::process::exit(0);
    });

    rsx! { crate::App {} }
}
