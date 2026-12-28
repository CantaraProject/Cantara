//! Checking, in the program itself, what the detail view does to the files of a
//! library: turning a classic song into a `.song.yml`, and deleting one from
//! some of the places it lies in. Also that Ctrl+F leads to the search field.
//!
//! The browser tests cannot do this: a browser has no folders to write into.
//! The library is made for the check, see [`super::start_check`].
//!
//! Run with `cantara --test-harness library`, under a display.

use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::start_check::{fail, home, launch, until};

const SONG: &str = "#title: Lob\n#author: Somebody\n\nLobe den Herren\n\nRefrain:\nKommet zuhauf\n";

fn folders() -> [PathBuf; 2] {
    ["gemeinde", "jugend"].map(|name| home().join(name))
}

/// Opens the program, makes the check and exits with whether it held.
pub fn run() -> ! {
    let [first, second] = folders();
    for folder in [&first, &second] {
        if std::fs::create_dir_all(folder).is_err()
            || std::fs::write(folder.join("Lob.song"), SONG).is_err()
            || std::fs::write(folder.join("Anderes.song"), "#title: Anderes\n\nText\n").is_err()
        {
            fail("the library could not be made");
        }
    }
    launch(&[("Gemeinde", &first), ("Jugend", &second)], Driven)
}

/// Which files called `name` there are, in the first and the second folder.
fn there(name: &str) -> [bool; 2] {
    folders().map(|folder| folder.join(name).is_file())
}

async fn files_are(what: &str, name: &str, expected: [bool; 2]) {
    for _ in 0..200 {
        if there(name) == expected {
            return;
        }
        crate::logic::timer::sleep(Duration::from_millis(30)).await;
    }
    fail(&format!("{what}: {name} is in {:?}", there(name)));
}

/// Like [`until`], for a script that does something before it returns true: it
/// does so once and no more. On a busy machine the page's answer can get lost,
/// and the script is then asked again — for a dialog that it has closed itself,
/// say.
async fn act(what: &str, script: &str) {
    static ACTS: AtomicU32 = AtomicU32::new(0);
    let act = ACTS.fetch_add(1, Ordering::Relaxed);
    until(
        what,
        &format!(
            r#"window.__acts ??= new Set();
               if (window.__acts.has({act})) return true;
               const done = (() => {{ {script} }})();
               if (done) window.__acts.add({act});
               return done;"#
        ),
    )
    .await;
}

/// Clicks what `selector` finds, once it is there.
async fn click(selector: &str) {
    act(
        &format!("there is no {selector}"),
        &format!(
            r#"const found = document.querySelector({});
               if (!found || found.disabled) return false;
               found.click();
               return true;"#,
            serde_json::json!(selector)
        ),
    )
    .await;
}

#[component]
fn Driven() -> Element {
    use_future(|| async {
        click("#view-mode-toggle").await;
        // One entry for the two files that are the same. The selection has such
        // a list as well, where a click does something else.
        act(
            "the library was not shown",
            r#"if (!document.querySelector(".detail-pane")) return false;
               const items = [...document.querySelectorAll(".selection_item")];
               const song = items.find((item) => item.textContent.trim() === "Lob");
               if (items.length !== 2 || !song) return false;
               song.click();
               return true;"#,
        )
        .await;

        until(
            "Ctrl+F did not lead to the search field",
            r#"document.body.dispatchEvent(new KeyboardEvent("keydown",
                   { key: "f", ctrlKey: true, bubbles: true, cancelable: true }));
               return document.activeElement === document.getElementById("searchinput");"#,
        )
        .await;
        println!("  ok    Ctrl+F leads to the search field");

        // The editor, and in it the button that converts.
        act(
            "a classic song cannot be edited",
            r#"const buttons = [...document.querySelectorAll(".detail-header-actions button")];
               const edit = buttons.find((button) => /^(Edit|Bearbeiten)$/.test(button.textContent.trim()));
               edit?.click();
               return !!edit;"#,
        )
        .await;
        click("#convert-song").await;
        click(".cantara-dialog-actions button:last-child").await;
        files_are("converting", "Lob.song.yml", [true, true]).await;
        files_are("converting", "Lob.song", [false, false]).await;
        println!("  ok    the song was converted in both places, and the original is gone");

        // The page is only then about the new file when its text is shown.
        until(
            "the converted song is not what is open",
            r#"const text = document.querySelector(".detail-editor-textarea");
               return !!text && text.value.startsWith("version:")
                   && !document.querySelector(".cantara-dialog")
                   && !document.querySelector('#convert-song');"#,
        )
        .await;

        // Nothing is ticked at first, so nothing is deleted by accident.
        click("#delete-element").await;
        act(
            "the places were not offered, or were ticked already",
            r#"const boxes = [...document.querySelectorAll(".cantara-dialog-choices input")];
               if (boxes.length !== 2 || boxes.some((box) => box.checked)) return false;
               if (!document.querySelector(".cantara-dialog-actions button:last-child").disabled) return false;
               boxes[0].click();
               return true;"#,
        )
        .await;
        click(".cantara-dialog-actions button:last-child").await;
        files_are("deleting in one place", "Lob.song.yml", [false, true]).await;
        println!("  ok    the song was deleted where it was to be");

        // The one that is left is what is open now, and is asked about by
        // itself. Again not before the page is about it.
        crate::logic::timer::sleep(Duration::from_millis(500)).await;
        click("#delete-element").await;
        until(
            "it was not asked before deleting",
            r#"return !!document.querySelector(".cantara-dialog[role=alertdialog]");"#,
        )
        .await;
        click(".cantara-dialog-actions button:last-child").await;
        files_are("deleting the last one", "Lob.song.yml", [false, false]).await;
        files_are("the other song", "Anderes.song", [true, true]).await;
        until(
            "the deleted song is still in the list",
            r#"const items = [...document.querySelectorAll(".selection_item")];
               return items.length === 1 && !document.querySelector('#delete-element');"#,
        )
        .await;
        println!("  ok    the last one is gone as well, and from the list");
        let _ = std::fs::remove_dir_all(home());
        std::process::exit(0);
    });

    rsx! {
        crate::App {}
    }
}
