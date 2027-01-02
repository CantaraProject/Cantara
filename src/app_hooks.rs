//! What the root component does besides providing contexts and drawing the
//! router: each a hook of its own, called once from [`App`](crate::App).
//!
//! A hook here is defined in every build and does nothing in a build it has
//! nothing to do in, so that `App` calls them without a `cfg` and reads as a
//! list of what the program keeps running.

use crate::logic;
use crate::logic::library::{self, CopyIndex};
use crate::logic::library_progress::{Progress, Snapshot};
use crate::logic::parallel::in_background;
use crate::logic::states::{LibraryRefresh, RunningPresentation, SelectedItemRepresentation};
use crate::logic::{settings::Settings, sourcefiles::SourceFile};
use dioxus::prelude::*;

/// Follows the system's light or dark theme where the web view cannot.
pub fn use_system_theme() {
    // On Linux (especially GNOME), system theme detection might fail in the WebView.
    // We explicitly detect it and set the data-theme attribute for PicoCSS.
    #[cfg(all(feature = "desktop", target_os = "linux"))]
    use_effect(move || match dark_light::detect() {
        Ok(mode) => match mode {
            dark_light::Mode::Dark => {
                let _ =
                    document::eval("document.documentElement.setAttribute('data-theme', 'dark')");
            }
            dark_light::Mode::Light => {
                let _ =
                    document::eval("document.documentElement.setAttribute('data-theme', 'light')");
            }
            _ => {}
        },
        Err(e) => {
            log::error!("Failed to detect system theme: {e}");
            let _ = document::eval("document.documentElement.setAttribute('data-theme', 'light')");
        }
    });

    // On Android the page cannot go by `prefers-color-scheme`: the web view
    // takes it from the app's theme rather than from the system. So the
    // system is asked, and asked again every two seconds, because switching
    // dark mode while Cantara is open does not restart it and nothing else
    // would tell the page. See [`logic::system_theme`].
    #[cfg(target_os = "android")]
    use_future(move || async move {
        let mut shown: Option<bool> = None;
        // A `None` means Java could not be asked, which will not change; the
        // DayNight theme in Dioxus.toml is left to do what it can, without a
        // line in the log every two seconds.
        while let Some(dark) = logic::system_theme::is_dark() {
            if shown != Some(dark) {
                let theme = if dark { "dark" } else { "light" };
                let _ = document::eval(&format!(
                    "document.documentElement.setAttribute('data-theme', '{theme}')"
                ));
                shown = Some(dark);
            }
            logic::timer::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
}

/// Remembers the main window's size and whether it is maximised.
pub fn use_main_window_size_memory() {
    // Keeps track of how large the window is, so that the next start can open
    // it the same way. Every window of the program reports through the same
    // handler, so the events of the presentation and of a separate presenter
    // console have to be told apart from this one's — otherwise going
    // fullscreen for a presentation would be remembered as the main window's
    // size. See [`logic::window_state`].
    #[cfg(feature = "desktop")]
    {
        use dioxus::desktop::tao::event::{Event as WindowingEvent, WindowEvent};

        let main_window_id = dioxus::desktop::window().id();
        dioxus::desktop::use_wry_event_handler(move |event, _| {
            let WindowingEvent::WindowEvent {
                window_id, event, ..
            } = event
            else {
                return;
            };
            if *window_id != main_window_id {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    let window = dioxus::desktop::window();
                    let maximized = window.is_maximized();
                    let size = (!maximized).then(|| {
                        let logical = window.inner_size().to_logical::<f64>(window.scale_factor());
                        (logical.width, logical.height)
                    });
                    logic::window_state::record(size, maximized);
                }
                // The last resize before the window closes is the one the user
                // meant to keep, and it is usually inside the interval the
                // periodic write skips.
                WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                    logic::window_state::flush();
                }
                _ => {}
            }
        });
    }
}

/// Takes files dropped onto the window into the running order.
#[cfg_attr(
    not(feature = "desktop"),
    allow(unused_variables, reason = "only the desktop hands refused drops back")
)]
pub fn use_dropped_files(
    source_files: Signal<Vec<SourceFile>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) {
    // A file dragged onto the window is always taken by the page, wherever it
    // is let go, so that the web view never opens it in Cantara's place. And
    // should the web view set out to open one all the same, the main window
    // refuses and hands the file over here, to be added like any other drop.
    // See [`logic::file_drop`].
    use_effect(|| {
        let _ = document::eval(logic::file_drop::GUARD_SCRIPT);
    });
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        use futures_util::StreamExt;
        let Some(mut refused) = logic::file_drop::take_receiver() else {
            return;
        };
        while let Some(path) = refused.next().await {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            crate::components::selection_components::source_items::add_file_at_path(
                path,
                &name,
                source_files,
                selected_items,
            );
        }
    });
}

/// Fetches what the running order and the designs need from a server.
pub fn use_server_files_fetched(
    settings: Signal<Settings>,
    source_files: Signal<Vec<SourceFile>>,
    selected_items: Signal<Vec<SelectedItemRepresentation>>,
) {
    // A picture, PDF or video from a server library that is not kept whole on
    // this computer is fetched the moment it is put into the running order,
    // so that the service has it before it starts. See
    // [`logic::server::ensure_local`].
    //
    // The designs' background pictures as well: a presentation opened in a
    // browser tab of its own is handed the picture from this one, and can only
    // be handed what is here. Which files come from a server is only known
    // once the libraries have been scanned, so the scan's result is read too,
    // for this to look again when it lands.
    //
    // An element of the running order may carry a design of its own — for the
    // projection or for the stream, perhaps one imported and never added to
    // the settings — and its picture is fetched as well.
    use_effect(move || {
        let _ = source_files.read();
        let items = selected_items.read();
        let settings = settings.read();
        let item_designs = items.iter().flat_map(|item| {
            item.presentation_design_option
                .iter()
                .chain(item.stream_design_option.iter())
        });
        let backgrounds = settings
            .presentation_designs
            .iter()
            .chain(item_designs)
            .filter_map(|design| design.presentation_design_settings.template())
            .filter_map(|template| template.background_image.as_ref())
            .map(|picture| picture.as_source().path.to_string_lossy().to_string());
        let wanted: Vec<String> = items
            .iter()
            .map(|item| item.source_file.path.to_string_lossy().to_string())
            .chain(backgrounds)
            .filter(|path| logic::server::needs_fetch(path))
            .collect();
        drop(settings);
        drop(items);
        if !wanted.is_empty() {
            spawn(async move {
                logic::server::ensure_local(&wanted).await;
            });
        }
    });
}

/// Sends changes made to files from a server, once it can be reached.
pub fn use_pending_server_changes(mut library_refresh: LibraryRefresh) {
    // Changes to files from a server go there as soon as it can be reached.
    // See [`logic::server::pending`].
    {
        use_future(move || async move {
            loop {
                if logic::server::pending::flush().await {
                    library_refresh.request();
                }
                logic::timer::sleep(std::time::Duration::from_secs(15)).await;
            }
        });
    }
}

/// Keeps a presentation shared through a Cantara server in step: told what
/// changed here, and given what a controller changed there, with the pictures
/// and documents its slides show. The same polling loop as the remote
/// console's, for the same reasons. See [`logic::server::session`].
///
/// In every build, without a `cfg` of its own. The switch that starts a share
/// is offered wherever somebody can be logged in to a server, and a build that
/// offers it without this opens a session nothing is ever sent to: its
/// viewers wait for a presentation that is already running. That is what
/// Android did. While nothing is shared, a round is one look at a lock.
pub fn use_server_session(mut shared_presentations: Signal<Vec<RunningPresentation>>) {
    use_future(move || async move {
        loop {
            logic::timer::sleep(std::time::Duration::from_millis(50)).await;
            if logic::server::session::status().is_none() {
                continue;
            }
            if let Some(theirs) = logic::server::session::drain() {
                let running = !shared_presentations.peek().is_empty();
                if running {
                    shared_presentations.write()[0] = theirs;
                }
            }
            logic::server::session::publish(shared_presentations.peek().first());
            // Beside this loop, not in it: a large document takes a while to
            // go up, and the slide changes have to go on reaching the viewers
            // meanwhile.
            spawn(logic::server::session::upload_media());
        }
    });
}

/// Keeps a view for other devices in the settings for as long as something is
/// being shared, whatever is deleted from the list of views meanwhile.
pub fn use_view_for_other_devices(mut settings: Signal<Settings>) {
    use_effect(move || {
        let missing = settings.read().network_views().is_empty();
        if missing && crate::components::sharing_components::is_sharing() {
            settings.write().ensure_network_view();
            settings.peek().save();
        }
    });
}

/// Keeps every browser watching over the network in step with the
/// presentation.
#[cfg_attr(
    not(feature = "network"),
    allow(
        unused_variables,
        reason = "only a build with a network side publishes"
    )
)]
pub fn use_network_publishing(settings: Signal<Settings>) {
    // Keeps every browser watching over the network in step with the
    // presentation.
    //
    // Here rather than in the presentation window, because this is the window
    // that outlives it: a viewer who opens the address between two services
    // is told to wait rather than met with a dead connection, which is the
    // whole reason the server stays up while the switch is on.
    //
    // Publishing is cheap and does nothing at all when streaming is off, so
    // this may follow every change without asking first.
    //
    // Only where there *is* a network side, which the desktop and the phone
    // have and the browser has not. See [`logic::network_host`].
    #[cfg(feature = "network")]
    {
        // Counts up when streaming is switched on or off — see
        // [`logic::contexts::StreamGeneration`].
        let stream_generation: Signal<u64> =
            use_context_provider(|| logic::contexts::StreamGeneration(Signal::new(0))).0;
        let running_presentations: Signal<Vec<RunningPresentation>> =
            crate::logic::contexts::use_shared_presentations();

        // The pictures still to be drawn and handed over, the most urgent
        // first. Made anew with every slide change, so that a jump across the
        // running order puts what is there now to the front.
        let mut pictures: Signal<std::collections::VecDeque<(String, String)>> =
            use_signal(std::collections::VecDeque::new);

        use_effect(move || {
            // Read before deciding, both of them. An effect subscribes to
            // what it *reads*, so returning early on "streaming is off" before
            // touching a signal meant this effect subscribed to nothing at all
            // and never ran a second time — the server sat on its opening
            // "nothing is running" for the rest of the session. And switching
            // streaming on is not a change to the presentation, so the switch
            // bumps a counter of its own to bring this back round.
            let _ = stream_generation();
            let presentations = running_presentations.read().clone();

            // What is running, for both services at once: the network
            // server works out from it what a viewer is shown and hands the
            // same value to the console. See [`logic::network_server`].
            // What the helper is serving, kept in step with the settings.
            //
            // The list is settled when the switch is thrown, and a view added
            // or re-addressed during a service would otherwise never reach the
            // helper: its address would answer "not found", and an address the
            // helper did not know would be shown some other view's slides.
            // Cheap and quiet when nothing has changed — see `serve_views`.
            #[cfg(feature = "network")]
            logic::network_host::serve_views(settings.read().served_views());

            #[cfg(feature = "network")]
            logic::network_host::publish(presentations.first());

            #[cfg(feature = "network")]
            if logic::network_host::is_viewer_enabled() {
                // The pictures, which are the one thing the network server
                // cannot work out for itself: a PDF page is drawn by this
                // window's web view, and that process has not got one.
                //
                // Which pictures are wanted is decided from the same state the
                // server will build, by the same function, so the names match
                // without either side being told them.
                // Every view the phones can reach, not just one of them.
                //
                // This asked for one stream view — the singular, from before a
                // service could be streamed at several addresses at once — and
                // collected the pictures of that view alone. A second network
                // view with a division of its own has slides the first never
                // shows, so its pictures were never rendered or sent: the
                // markup at that address named `media/<id>`, the server had
                // nothing under it, and the viewer got an empty box. Which
                // address it happened to be depended on the order of the view
                // list, which is not a thing anybody would think to check.
                //
                // `served_views` is the same list the helper is offering, so
                // the pictures and the addresses cannot disagree about which
                // views exist.
                let divisions: Vec<logic::states::Division> = settings
                    .read()
                    .served_views()
                    .iter()
                    .map(|view| logic::states::Division::View(view.id))
                    .collect();
                // The projection's as well: a stage monitor shows its slides
                // the way the wall does, background included.
                let divisions: Vec<_> = divisions
                    .into_iter()
                    .chain([logic::states::Division::Projection])
                    .collect();

                pictures.set(
                    presentations
                        .first()
                        .map(|running| {
                            logic::stream::protocol::pictures_by_urgency(running, &divisions)
                        })
                        .unwrap_or_default()
                        .into(),
                );
            }
        });

        use_future(move || async move {
            loop {
                // Looked at first: taking from an empty queue is a write too.
                let waiting = !pictures.peek().is_empty();
                let next = waiting
                    .then(|| pictures.write_unchecked().pop_front())
                    .flatten();
                let Some((id, source)) = next else {
                    logic::timer::sleep(std::time::Duration::from_millis(50)).await;
                    continue;
                };
                if logic::network_host::media_wanted([id.clone()]).is_empty() {
                    continue;
                }
                if let Some((bytes, content_type)) = render_for_stream(&source).await {
                    logic::network_host::publish_media(id.clone(), bytes, content_type);
                }
                logic::network_host::media_rendered(&id);
            }
        });

        // A clock does not change when the presentation does.
        //
        // A monitor view served over the network is HTML rendered when
        // something changes, and the passing of a second is not a change — so
        // its clock and its chapter timer stood still between slides. This
        // brings them round. It costs nothing unless a view being served
        // actually shows the time; see `refresh_time_widgets`.
        #[cfg(feature = "network")]
        use_future(move || async move {
            loop {
                logic::timer::sleep(std::time::Duration::from_millis(1000)).await;
                logic::network_host::refresh_time_widgets();
            }
        });

        // ── The remote console ───────────────────────────────────────────
        //
        // A remote console's clicks arrive on the thread that reads the
        // helper, and reach the presentation through a channel drained here.
        // Polled rather than awaited: a message sent from that thread wakes
        // this task's `Waker` from outside the `VirtualDom`'s event loop, and
        // what the operator saw when this awaited the channel was a remote
        // console that showed everything and changed nothing. Draining is
        // `try_recv` until empty — a burst of clicks is one write to the
        // signal.
        //
        // The same round publishes what is up, so that a change the effect
        // above did not run for still reaches the viewers. Sending twice
        // costs nothing: `publish` compares before it writes.
        //
        #[cfg(feature = "network")]
        use_future(move || async move {
            let mut running_presentations = running_presentations;

            loop {
                logic::timer::sleep(std::time::Duration::from_millis(50)).await;

                if logic::remote_console::has_commands() {
                    let mut presentations = running_presentations.peek().clone();
                    if logic::remote_console::drain(&mut presentations) {
                        running_presentations.set(presentations);
                    }
                }

                logic::network_host::publish(running_presentations.peek().first());
            }
        });

        // A video moves by itself, and nothing about the presentation changes
        // while it does — so the effect above does not run again, and every
        // viewer is left with the position the slide came up with. That is
        // what a phone opening the address in the middle of a video was told:
        // "nought, and playing", which it obediently seeked to.
        //
        // Twice a second, and only while there is a video to talk about. The
        // page leaves its own playback alone until it is more than half a
        // second out — `VIDEO_DRIFT` in `assets/stream_viewer.html` — so
        // telling it more often than that is traffic with nothing to show for
        // it, and every viewer is downloading the video itself at the same
        // time.
        #[cfg(feature = "network")]
        use_future(move || async move {
            // What was last said, so a video that is paused — or a service
            // with no video in it at all — says nothing at all.
            let mut last: Option<(u64, bool)> = None;

            loop {
                logic::timer::sleep(std::time::Duration::from_millis(500)).await;

                // Also for a console elsewhere, which shows it as well. Said
                // again from the start when somebody starts sharing anew.
                if !logic::network_host::is_sharing() {
                    last = None;
                    continue;
                }

                let position = running_presentations
                    .peek()
                    .first()
                    .and_then(logic::video::published_for);

                // Hundredths of a second: finer than that is below what the page
                // acts on, and comparing floats for equality would never find
                // two the same.
                let now = position.map(|(at, _, playing)| ((at * 100.0) as u64, playing));
                if last == now {
                    continue;
                }

                last = now;
                // What is made of it — whether the slide that is up is a video
                // at all — is worked out where the state is built, which is in
                // the network server. This says only where the video has got
                // to.
                logic::network_host::publish_video_position(position);
            }
        });
    }
}

/// Scans the libraries whenever the repositories change or the editor asks.
pub fn use_library_scan(
    settings: Signal<Settings>,
    mut source_files: Signal<Vec<SourceFile>>,
    mut library_copies: Signal<CopyIndex>,
    mut library_loading: Signal<bool>,
    mut library_progress: Signal<Option<Snapshot>>,
    library_refresh: LibraryRefresh,
) {
    // Read the library here rather than in a view. Loaded by the selection
    // view, the list would stay empty for anyone who never opened it — and
    // the program may start in the detail view.
    //
    // Scanning is expensive: every file is read to fingerprint it and every PDF
    // is parsed for the search index, so this depends on the repositories alone
    // and not on the rest of the settings.
    let repositories = use_memo(move || settings.read().repositories.clone());
    let mut scan_generation: Signal<u64> = use_signal(|| 0);

    use_effect(move || {
        let repositories = repositories();
        // Subscribes this scan to the editor's requests as well; the value
        // itself means nothing beyond "something changed on disk".
        let _ = library_refresh.generation();

        // A scan takes seconds on a large library, so a second one can start
        // while the first is still running. Each claims a generation and only
        // publishes its result while that generation is still the current one
        // — otherwise a slow scan of the old repositories would land on top of
        // a finished scan of the new ones.
        //
        // `peek` rather than a read: this effect must not subscribe to the
        // counter it writes itself. The value has to be copied out of the
        // guard as well, since a borrow cannot be held across the `await`.
        let generation = *scan_generation.peek() + 1;
        scan_generation.set(generation);
        library_loading.set(true);

        let progress = Progress::default();
        spawn(show_progress(
            progress.clone(),
            library_progress,
            move || *scan_generation.peek() == generation,
        ));

        spawn(async move {
            let (files, mut copies) = loop {
                let edits = library_copies.peek().edits;
                let found = Settings::library_of_async(&repositories, &progress).await;
                let grouped = in_background(move || library::group(found)).await;
                if *scan_generation.peek() != generation {
                    return;
                }
                // A file that was changed in the editor meanwhile may have
                // been read before the change, and what is the same element
                // would be decided by what is no longer in it.
                if library_copies.peek().edits == edits {
                    break grouped.unwrap_or_else(|| {
                        log::error!("the library could not be put together");
                        Default::default()
                    });
                }
            };
            copies.edits = library_copies.peek().edits;
            // Before anybody can search for what is new.
            let filling = crate::logic::search::Filling::begin();
            progress.begin_indexing();
            library_progress.set(None);
            library_copies.set(copies);
            source_files.set(files.clone());
            library_loading.set(false);

            // The list of pictures shows scaled-down copies, which are made on
            // background threads. Started here rather than when that list is
            // first drawn, so that they are usually there by the time anyone
            // looks — see [`logic::images`].
            crate::logic::images::prepare_thumbnails(
                files
                    .iter()
                    .filter(|file| file.file_type == logic::sourcefiles::SourceFileType::Image)
                    .map(|file| file.path.clone())
                    .collect(),
            );

            let counted = progress.clone();
            in_background(move || filling.fill(&files, &counted)).await;
            progress.finish();
            if *scan_generation.peek() == generation {
                library_progress.set(None);
            }
        });
    });
}

/// Tells the views how far a scan is, a few times a second and until it is over
/// or `is_current` no longer. What is done sooner than that shows nothing,
/// rather than a bar that flashes up.
async fn show_progress(
    progress: Progress,
    mut shown: Signal<Option<Snapshot>>,
    is_current: impl Fn() -> bool,
) {
    loop {
        logic::timer::sleep(std::time::Duration::from_millis(200)).await;
        if !is_current() {
            return;
        }
        let Some(now) = progress.now() else {
            return;
        };
        if *shown.peek() != Some(now) {
            shown.set(Some(now));
        }
    }
}

/// A picture, as bytes a browser can be handed.
///
/// A PDF page, or a layer of a presentation's, has to be rendered first, which
/// happens in this window's own page and needs nothing to be on screen — the
/// same route the PowerPoint export takes. See [`logic::pdf::page_image`].
#[cfg(feature = "network")]
async fn render_for_stream(source: &str) -> Option<(Vec<u8>, &'static str)> {
    use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

    let layer = logic::office::layer_of(source);
    let data_url = if let Some((presentation, page, layer)) = layer {
        logic::office::viewer::layer_picture(&presentation, page, layer, STREAM_PICTURE_WIDTH)
            .await?
    } else if let Some((document, page)) = logic::pdf::pdf_page_of(source) {
        logic::pdf::page_image(&document, page, STREAM_PICTURE_WIDTH).await?
    } else {
        // On a thread of its own: scaling a photo keeps a phone busy for a
        // second, in which the operator could not change the slide.
        let path = std::path::PathBuf::from(source);
        let (tell, told) = futures_channel::oneshot::channel();
        std::thread::Builder::new()
            .name("cantara-picture".to_string())
            .spawn(move || tell.send(logic::images::picture_for_viewers(&path)))
            .ok()?;
        return told.await.ok().flatten();
    };

    // `data:{type};base64,{payload}` — the server wants the bytes, not the
    // wrapper a web view needs.
    let (declared, payload) = data_url.split_once(";base64,")?;
    let content_type = if declared.contains("jpeg") {
        "image/jpeg"
    } else {
        "image/png"
    };
    let bytes = BASE64.decode(payload).ok()?;
    Some((bytes, content_type))
}

/// How wide a picture is rendered for a viewer.
///
/// A phone is not a projector: a full-resolution page would be several
/// megabytes over a hall's wi-fi for no visible gain on a screen a few inches
/// across.
#[cfg(feature = "network")]
const STREAM_PICTURE_WIDTH: u32 = 1280;
