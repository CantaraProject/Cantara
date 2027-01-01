//! Checking, in the program itself, that the window goes on answering while a
//! large library is read and searched.
//!
//! A library of a few thousand songs is made for the check. While it is read,
//! and while somebody types into the search field, it is measured for how long
//! at a time the thread that draws the window does not get round to anything
//! else. What is measured depends on the machine, so the limit is a generous
//! one: it is there to notice work that has found its way back onto that
//! thread, not to compare computers.
//!
//! Run with `cantara --test-harness responsive [songs]`, under a display.

use dioxus::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::start_check::{fail, home, launch, until};

const SONGS: usize = 3000;

/// How long the window may stand still at once. Drawing a list of thousands of
/// songs is part of it, in a build that is not optimised.
const LONGEST_STANDSTILL: Duration = Duration::from_millis(1500);

/// The longest standstill since it was last asked for, in milliseconds.
static STANDSTILL: AtomicU64 = AtomicU64::new(0);

/// How many songs there are.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// Whether any part took too long. Said at the end, so that the other parts
/// are measured as well.
static FAILED: AtomicBool = AtomicBool::new(false);

const WORDS: [&str; 12] = [
    "gnade", "lobet", "herren", "singen", "freude", "himmel", "erde", "licht", "leben", "friede",
    "treue", "morgen",
];

/// A song with eight verses, no two songs with the same words.
fn song(number: usize) -> String {
    let mut yml =
        format!("version: 0.1\ntitle: Lied {number}\ntags:\n  author: Somebody\nparts:\n");
    for verse in 0..8 {
        yml.push_str("- type: stanza\n  contents:\n  - type: lyrics\n    content: |\n");
        for line in 0..6 {
            yml.push_str("      ");
            for word in 0..6 {
                let chosen = (number * 7 + verse * 5 + line * 3 + word * word) % WORDS.len();
                yml.push_str(WORDS[chosen]);
                yml.push(' ');
            }
            yml.push_str(&format!("w{number}\n"));
        }
    }
    yml
}

/// Opens the program, makes the check and exits with whether it held.
pub fn run(songs: Option<usize>) -> ! {
    let folder = home().join("lieder");
    if std::fs::create_dir_all(&folder).is_err() {
        fail("the library could not be made");
    }
    let songs = songs.unwrap_or(SONGS);
    MADE.store(songs, Ordering::Relaxed);
    for number in 0..songs {
        if std::fs::write(folder.join(format!("Lied {number}.song.yml")), song(number)).is_err() {
            fail("the library could not be made");
        }
    }
    launch(&[("Lieder", &folder)], Driven)
}

/// Measures the same in the page, which has a process of its own: it stands
/// still while it lays out what it was given to draw.
const WATCH_THE_PAGE: &str = r#"
    window.__standstill = 0;
    let before = performance.now();
    setInterval(() => {
        const now = performance.now();
        window.__standstill = Math.max(window.__standstill, now - before);
        before = now;
    }, 5);"#;

async fn report(what: &str) {
    let longest = Duration::from_millis(STANDSTILL.swap(0, Ordering::Relaxed));
    let page = document::eval(
        "const longest = window.__standstill; window.__standstill = 0; return Math.round(longest);",
    )
    .await
    .ok()
    .and_then(|longest| longest.as_u64())
    .map(Duration::from_millis);
    let held = longest <= LONGEST_STANDSTILL && page.is_some_and(|page| page <= LONGEST_STANDSTILL);
    if !held {
        FAILED.store(true, Ordering::Relaxed);
    }
    println!(
        "  {}  {what}: the program stood still for {longest:?} at most, its page for {page:?}",
        if held { "ok  " } else { "FAIL" }
    );
}

/// Types `query` letter by letter, faster than most people do.
async fn type_query(query: &str) {
    for end in 1..=query.len() {
        let _ = document::eval(&format!(
            r#"const field = document.getElementById("searchinput");
               field.value = {};
               field.dispatchEvent(new Event("input", {{ bubbles: true }}));"#,
            serde_json::json!(&query[..end])
        ))
        .await;
        crate::logic::timer::sleep(Duration::from_millis(60)).await;
    }
}

#[component]
fn Driven() -> Element {
    use_future(|| async {
        loop {
            let before = Instant::now();
            crate::logic::timer::sleep(Duration::from_millis(5)).await;
            STANDSTILL.fetch_max(before.elapsed().as_millis() as u64, Ordering::Relaxed);
        }
    });
    use_future(|| async {
        let started = Instant::now();
        let _ = document::eval(WATCH_THE_PAGE).await;
        until(
            "the library was not shown",
            r#"return document.querySelectorAll(".selection_item").length > 0;"#,
        )
        .await;
        println!(
            "        the library was there after {:?}",
            started.elapsed()
        );
        until(
            "the library was not shown to its end",
            &format!(
                r#"return document.querySelectorAll(".selection_item").length === {};"#,
                MADE.load(Ordering::Relaxed)
            ),
        )
        .await;
        println!("        and drawn to its end after {:?}", started.elapsed());
        report("reading the library").await;

        // At once, while the texts are still being read for the search.
        type_query("gnade lobet").await;
        until(
            "nothing was found",
            r#"return document.querySelectorAll(".search-result").length > 0;"#,
        )
        .await;
        report("searching at once").await;

        crate::logic::timer::sleep(Duration::from_secs(5)).await;
        report("preparing the search").await;
        type_query("freude w17").await;
        until(
            "the song was not found",
            r#"return document.querySelector(".search-result-title")?.textContent === "Lied 17"
                   || [...document.querySelectorAll(".search-result-title")]
                       .some((title) => title.textContent.trim() === "Lied 17");"#,
        )
        .await;
        report("searching").await;
        // Enter in the same breath as the last letter, while what is listed is
        // still the answer to the query before.
        let _ = document::eval(
            r#"const field = document.getElementById("searchinput");
               field.value = "Lied 42";
               field.dispatchEvent(new Event("input", { bubbles: true }));
               field.dispatchEvent(new KeyboardEvent("keydown",
                   { key: "Enter", bubbles: true, cancelable: true }));"#,
        )
        .await;
        until(
            "Enter did not take the song that was typed",
            r#"const taken = [...document.querySelectorAll(".selected-item-name")]
                   .map((name) => name.textContent.trim());
               return taken.length === 1 && taken[0] === "Lied 42"
                   && document.getElementById("searchinput").value === "";"#,
        )
        .await;
        println!("  ok    Enter takes what was typed, and not what was listed before");

        let _ = std::fs::remove_dir_all(home());
        std::process::exit(i32::from(FAILED.load(Ordering::Relaxed)));
    });

    rsx! {
        crate::App {}
    }
}
