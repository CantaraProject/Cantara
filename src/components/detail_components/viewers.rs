//! Looking at the elements that are not songs: pictures, PDFs, videos and
//! Markdown documents.

use crate::logic::presentation::markdown_to_html;
use crate::logic::sourcefiles::{SourceFile, read_source_file};
use dioxus::prelude::*;
use rust_i18n::t;

rust_i18n::i18n!("locales", fallback = "en");

#[component]
pub(super) fn ImageViewer(file: SourceFile) -> Element {
    // Inline rather than by path: see [`crate::logic::images`].
    let source = crate::logic::images::image_data_url(&file.path);

    rsx! {
        div { class: "detail-image",
            match source {
                Some(source) => rsx! { img { src: "{source}", alt: "{file.name}" } },
                None => rsx! { p { class: "detail-empty", {t!("detail.picture_unreadable").to_string()} } },
            }
        }
    }
}

/// A PDF, read the way a document is read: scrolled through, one page under
/// the next.
///
/// Not paged with a previous/next button, which is how one moves through
/// *slides*: nothing here is being presented, and looking something up in a
/// twenty-page handout that way is tedious. The pages are
/// drawn as they come near the viewport, so a long document costs no more to
/// open than a short one; the mechanics are in `cantaraPdf.setupScroll`.
///
#[component]
pub(super) fn PdfViewer(file: SourceFile) -> Element {
    let path = file.path.to_str().unwrap_or_default().to_string();

    // Counting the pages means parsing the document, so it is done once per
    // file and not on every render of this view.
    let pages = use_memo(use_reactive!(|file| {
        crate::logic::search::pdf_page_count(&file.path)
            .unwrap_or(1)
            .max(1)
    }));

    rsx! {
        div { class: "detail-pdf",
            crate::components::presentation_components::PdfScrollView {
                pdf_path: path,
                pages: pages(),
            }
        }
    }
}

/// A video, played from the pane it is opened in.
///
/// The same arrangement the presentation uses and for the same reasons: the
/// web view's own `<video>` element, fed by the handler in
/// [`crate::logic::video`], commanded by the scripts there, and operated
/// through the console's controls — see [`PlaybackControls`]. What is different
/// is that nothing else is watching. There is no second window to keep in step,
/// no audio to hand to whichever window the room hears, and no running
/// presentation to report the position into: this playback belongs to the pane
/// and ends with it.
///
/// It does not start by itself. Opening a file to see what is in it is not the
/// same as asking to hear it, and a library of clips clicked through one after
/// another would be one burst of sound after another.
#[component]
pub(super) fn VideoViewer(file: SourceFile) -> Element {
    use crate::logic::states::VideoPlayback;
    use crate::logic::video::{control_script, reload_script, report_script, video_source_url};

    let mut playback = use_signal(VideoPlayback::default);

    // The last jump that has been carried out. A seek is a command that happens
    // *once*: the value stays in the playback state after it has been obeyed,
    // and re-applying it would pull the video back to the mark every time it
    // played half a second past it. Same reasoning as in the slide's player.
    let mut applied_seek: Signal<u64> = use_signal(|| 0);

    // Opening a different file starts a fresh playback rather than continuing
    // the last one's — otherwise the next video would open half-played, at the
    // position of the one before it.
    //
    // And the element has to be told to look at the file it is now pointed at:
    // the pane is the same component throughout, so opening a second clip
    // changes an attribute rather than building a new player. See
    // [`crate::logic::video::reload_script`].
    // The count of jumps starts again with the fresh playback, so the mark of
    // which one has been carried out has to start again with it. Left as it was,
    // it would stand above every serial the new clip can produce and swallow its
    // seeks — the scrubber would move and the video would not.
    use_effect(use_reactive!(|file| {
        let _ = file;
        playback.set(VideoPlayback::default());
        applied_seek.set(0);
        spawn(async move {
            let _ = document::eval(&reload_script()).await;
        });
    }));

    // What has been *asked* of the video, as against where it has got to. A
    // memo over the four command fields on purpose: reading the playback whole
    // would subscribe this to the position as well, which is written several
    // times a second — so the script would be rebuilt and run at that rate.
    let commands = use_memo(move || {
        let playback = playback.read();
        (
            playback.playing,
            playback.muted,
            playback.volume,
            playback.seek_to,
        )
    });

    // Bringing the element into line with what has been asked of it.
    use_effect(move || {
        let (playing, muted, volume, seek_to) = commands();

        let seek = match seek_to {
            Some((seconds, serial)) if serial > *applied_seek.peek() => {
                applied_seek.set(serial);
                Some(seconds)
            }
            _ => None,
        };

        let script = control_script(playing, muted, volume, seek);
        spawn(async move {
            let _ = document::eval(&script).await;
        });
    });

    // …and asking it back where it has got to, so the scrubber and the clock
    // follow. See [`crate::logic::timer`] for why the wait is not a script.
    use_hook(move || {
        spawn(async move {
            loop {
                crate::logic::timer::sleep(std::time::Duration::from_millis(250)).await;
                let Ok(value) = document::eval(&report_script()).await else {
                    continue;
                };
                let Some(report) = value.as_array() else {
                    // No video on screen any more: the pane has moved on to
                    // something else, and there is nothing left to ask.
                    return;
                };
                let position = report.first().and_then(|v| v.as_f64()).unwrap_or(0.0);
                let duration = report.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let playing = report.get(2).and_then(|v| v.as_bool()).unwrap_or(false);

                let mut state = playback.write();
                state.position = position;
                state.duration = duration;
                // A video that ran to its end has stopped by itself, and the
                // button has to say so rather than offering to pause something
                // that is not moving. Only that case: mirroring the element's
                // paused state in general would undo a play that was just asked
                // for, in the quarter second before the element gets round to
                // starting.
                if state.playing && !playing && duration > 0.0 && position >= duration - 0.25 {
                    state.playing = false;
                }
            }
        });
    });

    let path = file.path.to_string_lossy().to_string();
    let source = video_source_url(&path);
    let mime = crate::logic::sourcefiles::mime_type_of_video(&path);

    rsx! {
        div { class: "detail-video",
            video {
                // The class the scripts find their element by. There is exactly
                // one in this window: the detail view and a running
                // presentation are two different routes, so a slide's player is
                // never on screen beside this one.
                class: "detail-video-element {crate::logic::video::LIVE_CLASS}",
                // The controls under it are Cantara's own, so that operating a
                // clip here looks like operating one during a service.
                controls: false,
                playsinline: true,
                preload: "metadata",
                source { src: "{source}", r#type: "{mime}" }
            }

            crate::components::presenter_console_components::PlaybackControls {
                playback: playback(),
                on_command: move |command| playback.write().apply(command),
            }
        }
    }
}

#[component]
pub(super) fn MarkdownViewer(file: SourceFile) -> Element {
    // As a message: a memo compares what it holds, and the error is shown and
    // nothing else.
    let content = use_memo(use_reactive!(
        |file| read_source_file(&file).map_err(|error| error.to_string())
    ));

    rsx! {
        match &*content.read() {
            Ok(text) => {
                let html = markdown_to_html(text);
                rsx! { div { class: "detail-markdown", dangerous_inner_html: "{html}" } }
            }
            Err(error) => rsx! { p { class: "detail-error", "{error}" } },
        }
    }
}
