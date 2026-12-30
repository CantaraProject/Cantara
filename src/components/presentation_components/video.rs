//! Video slides.

use super::*;

/// Marks a rendering whose video is a *picture of* the one that is playing.
///
/// Handed down through the context rather than as a prop for the same reason
/// [`PresentationRole`] is: the thing that asks sits several layers below the
/// view that knows the answer, and everything in between has no business
/// carrying it. Provided by the console's overview around the thumbnail of the
/// slide that is up; read in [`VideoSlideComponent`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MirrorsTheVideo;

/// Marks a window that shows a presentation of another computer — see
/// [`crate::logic::remote`].
///
/// Which window makes the sound, and where the video is, are this computer's
/// own business everywhere else in this file, and a presentation of its own may
/// be running at the same time. Such a window keeps out of all of that: it goes
/// by what the other computer says about its video.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VideoElsewhere {
    /// Whether it is heard here.
    pub audible: bool,
}

/// Where the video of a presentation elsewhere is, as last heard.
fn position_elsewhere(presentations: Signal<Vec<RunningPresentation>>) -> Option<(f64, bool)> {
    let presentations = presentations.try_peek().ok()?;
    let video = &presentations.first()?.video;
    Some((video.position, video.playing))
}

/// Plays the video of a video slide.
///
/// The playing is the web view's own: a `<video>` element, fed by the handler
/// in [`crate::logic::video`]. Cantara decodes nothing and draws no frames
/// itself — the engine the rest of the program is drawn by already does that,
/// with the machine's video hardware behind it.
///
/// Which window makes the sound is not a property of the slide but of the
/// machine: a presenter console and a projection window are two pages playing
/// the same file, and both unmuted is the same audio twice, a few dozen
/// milliseconds apart. One of them owns it and the rest are muted; the rule is
/// in [`crate::logic::video`].
#[component]
pub(super) fn VideoSlideComponent(
    video_slide: VideoSlide,
    /// Where the playback of this video stands, shared with every other window
    /// showing the presentation. `None` for a preview that belongs to no
    /// running service — the design editor's sample slide.
    running_presentation: Option<Signal<RunningPresentation>>,
) -> Element {
    use crate::logic::video::{AudioOwner, audio_generation, claim_audio, owns_audio};

    let source = crate::logic::video::video_source_url(&video_slide.video_path);
    let mime = crate::logic::sourcefiles::mime_type_of_video(&video_slide.video_path);

    // What this window is. Anything that did not say — the design selector's
    // preview, a thumbnail — is a follower and never makes a sound.
    let role: PresentationRole = try_consume_context().unwrap_or(PresentationRole::Follower);

    // The projection asks for the sound each time it draws a video. It does not
    // get it while a console is open; see [`crate::logic::video::claim_audio`],
    // where that rule lives.
    let elsewhere = use_hook(try_consume_context::<VideoElsewhere>);
    let shared = use_hook(|| {
        try_consume_context::<crate::logic::contexts::SharedPresentations>().map(|shared| shared.0)
    })
    .filter(|_| elsewhere.is_some());

    let mut audio_changed: Signal<u64> = use_signal(audio_generation);
    use_effect(move || {
        if elsewhere.is_some() {
            return;
        }
        if role == PresentationRole::Audience {
            claim_audio(AudioOwner::Projection);
        }
        // A console opening or closing changes the answer under a window that
        // is already showing the video, so it is looked for rather than
        // assumed. See [`crate::logic::timer`] for why the wait is not a script.
        spawn(async move {
            loop {
                crate::logic::timer::sleep(std::time::Duration::from_millis(250)).await;
                let generation = audio_generation();
                if generation != *audio_changed.peek() {
                    audio_changed.set(generation);
                }
            }
        });
    });
    // Read while rendering: that is what subscribes this element to it.
    let _ = audio_changed();

    let makes_the_sound = match (elsewhere, role) {
        (Some(elsewhere), _) => elsewhere.audible,
        (None, role) => match role {
            PresentationRole::Audience => owns_audio(AudioOwner::Projection),
            PresentationRole::Follower => owns_audio(AudioOwner::Console),
            // A preview running by itself is an illustration of a setting, not the
            // service. It is never the thing the room hears.
            PresentationRole::SelfRunning => false,
        },
    };

    // Whether this is the slide the service is on, or a picture of one.
    //
    // The overview draws every slide of the whole running order at once, each
    // through `StaticSlideRendererComponent`, which has no running presentation
    // to hand down — and that is the difference. Without it every video in the
    // service began playing the moment the overview was opened, twenty of them
    // at once, none of them the slide anybody was looking at.
    let is_live = running_presentation.is_some();

    // …and whether this picture of one is meant to move.
    //
    // The thumbnail of the slide that is up, in the console's overview: a
    // still of a video that is playing says nothing about what the room is
    // watching, so that one follows the video instead of showing its first
    // frame. Every other thumbnail is still a still — twenty decoders for
    // slides nobody is looking at is what the rule above is there to prevent.
    //
    // It is not the live element: it takes no commands, makes no sound, and is
    // not what the console reports the position from. It is pulled onto the
    // published position a few times a second, exactly as a following *window*
    // is. See [`crate::logic::video::mirror_script`].
    let mirrors = !is_live && try_consume_context::<MirrorsTheVideo>().is_some();

    if mirrors {
        use_effect(move || {
            spawn(async move {
                loop {
                    crate::logic::timer::sleep(std::time::Duration::from_millis(250)).await;
                    // Nobody is playing anything, so there is nothing to
                    // follow — the thumbnail keeps the frame it is on.
                    let at = match shared {
                        Some(shared) => position_elsewhere(shared),
                        None => crate::logic::video::published_position()
                            .map(|(position, _, playing)| (position, playing)),
                    };
                    let Some((position, playing)) = at else {
                        continue;
                    };
                    let script = crate::logic::video::mirror_script(position, playing);
                    let _ = document::eval(&script).await;
                }
            });
        });
    }

    // The slide says how the video starts; from then on the running
    // presentation says what it is doing, and every window follows the same
    // value. See [`crate::logic::states::VideoPlayback`].
    if let Some(mut running_presentation) = running_presentation {
        let autostart = video_slide.autostart;

        // Opening the slide is what starts the video — not the page being
        // built. The component is created when the presentation reaches this
        // slide and dropped when it leaves, so those are the two moments.
        use_hook(move || {
            // Elsewhere it may have been playing for a while.
            if elsewhere.is_some() {
                return;
            }
            spawn(async move {
                let mut state = running_presentation.write();
                state.video.playing = autostart;
                state.video.position = 0.0;
                state.video.duration = 0.0;
                // A jump belonging to the video that was up before this one
                // must not be carried out on this one.
                state.video.seek_to = None;
            });
        });

        // Leaving the slide stops it. A video that went on playing behind the
        // next slide would still be heard in the room, and would still be
        // holding the file open.
        use_drop(move || {
            if elsewhere.is_some() {
                return;
            }
            if let Ok(mut state) = running_presentation.try_write() {
                state.video.playing = false;
                state.video.position = 0.0;
            }
            // …and the machine forgets where it was, so the next video does not
            // start measured against this one's clock.
            crate::logic::video::forget_position();
        });

        // What has been *asked* of the video, as against where it has got to.
        //
        // A memo over those four fields on purpose. Reading the running
        // presentation whole would subscribe this to the position as well, and
        // the position is written several times a second — so the script below
        // would be built and run at that rate, assigning volume and calling
        // `play()` on an element that was already doing both.
        let commands = use_memo(move || {
            let playback = &running_presentation.read().video;
            (
                playback.playing,
                playback.muted,
                playback.volume,
                playback.seek_to,
            )
        });

        // The last jump this window has carried out. A seek is a command that
        // happens *once*: the value stays in the running presentation after it
        // has been obeyed, and re-applying it would pull the video back to the
        // mark every time it played half a second past it — which is a video
        // that will not leave the spot it was sent to.
        let mut applied_seek: Signal<u64> = use_signal(|| 0);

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

            let script = crate::logic::video::control_script(
                playing,
                // A window that is not the one making the sound is muted
                // whatever the operator set, so that only one of them is heard.
                muted || !makes_the_sound,
                volume,
                seek,
            );
            spawn(async move {
                let _ = document::eval(&script).await;
            });
        });

        // A window that is not the one playing follows the one that is.
        //
        // Two `<video>` elements started at the same moment do not stay
        // together: two decoders on two clocks, one of them a scaled-down
        // preview. Left alone they are seconds apart within a few minutes, and
        // the console showing a different moment than the wall is the one thing
        // the console must not do.
        use_effect(move || {
            if makes_the_sound || elsewhere.is_some() {
                return;
            }
            spawn(async move {
                loop {
                    crate::logic::timer::sleep(std::time::Duration::from_millis(500)).await;
                    let Some((published, _, _)) = crate::logic::video::published_position() else {
                        // Nobody is playing, so there is nothing to follow.
                        continue;
                    };
                    let Ok(value) = document::eval(&crate::logic::video::report_script()).await
                    else {
                        continue;
                    };
                    let Some(report) = value.as_array() else {
                        // The slide moved on; this window has no video left.
                        return;
                    };
                    let own = report.first().and_then(|v| v.as_f64()).unwrap_or(0.0);

                    if crate::logic::video::should_correct(own, published) {
                        let script = crate::logic::video::seek_script(published);
                        let _ = document::eval(&script).await;
                    }
                }
            });
        });

        // …and asking it back where it has got to. Only the window that owns
        // the sound reports: it is the one actually playing, and two windows
        // writing the position would fight over it several times a second.
        use_effect(move || {
            if !makes_the_sound || elsewhere.is_some() {
                return;
            }
            spawn(async move {
                loop {
                    crate::logic::timer::sleep(std::time::Duration::from_millis(250)).await;
                    let Ok(value) = document::eval(&crate::logic::video::report_script()).await
                    else {
                        continue;
                    };
                    let Some(report) = value.as_array() else {
                        // No video on screen any more: the slide moved on. The
                        // published position goes with it, so the next video
                        // does not start against this one's clock.
                        crate::logic::video::forget_position();
                        return;
                    };
                    let position = report.first().and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let duration = report.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let playing = report.get(2).and_then(|v| v.as_bool()).unwrap_or(false);

                    // For the other windows, which follow this one. Kept out
                    // of the running presentation on purpose — see
                    // [`crate::logic::video::publish_position`].
                    crate::logic::video::publish_position(position, duration, playing);

                    let mut state = running_presentation.write();
                    state.video.position = position;
                    state.video.duration = duration;
                    // A video that ran to its end has stopped by itself, and
                    // the button in the console has to say so rather than
                    // offering to pause something that is not moving.
                    //
                    // Only that case: mirroring the element's paused state in
                    // general would undo a play the operator has just asked
                    // for, in the quarter second before the element gets round
                    // to starting.
                    let ran_out = state.video.playing
                        && !playing
                        && duration > 0.0
                        && position >= duration - 0.25;
                    if ran_out {
                        state.video.playing = false;
                    }
                }
            });
        });
    }

    // A video elsewhere is heard of only now and then, and a little late. So it
    // plays on here by itself, and is only put right when there is news that
    // it is somewhere else.
    if let (Some(shared), Some(mut running_presentation)) = (shared, running_presentation) {
        use_effect(move || {
            spawn(async move {
                let mut heard = f64::NAN;
                loop {
                    crate::logic::timer::sleep(std::time::Duration::from_millis(250)).await;
                    let Ok(value) = document::eval(&crate::logic::video::report_script()).await
                    else {
                        continue;
                    };
                    let Some(report) = value.as_array() else {
                        return;
                    };
                    let number = |at: usize| report.get(at).and_then(|v| v.as_f64());
                    let own = number(0).unwrap_or(0.0);
                    let duration = number(1).unwrap_or(0.0);
                    {
                        let Ok(mut state) = running_presentation.try_write() else {
                            return;
                        };
                        state.video.position = own;
                        state.video.duration = duration;
                    }
                    let Some((theirs, _)) = position_elsewhere(shared) else {
                        continue;
                    };
                    let is_news = theirs != heard;
                    heard = theirs;
                    if is_news && duration > 0.0 && crate::logic::video::should_correct(own, theirs)
                    {
                        let script = crate::logic::video::seek_script(theirs);
                        let _ = document::eval(&script).await;
                    }
                }
            });
        });
    }

    rsx! {
        video {
            // The live one is marked apart from the thumbnails: the scripts
            // that play, pause and seek reach the element by selector, and
            // the overview puts a `.slide-video` on screen for every slide of
            // the service. Without this they would command whichever of those
            // happened to come first in the document. The mirror is marked
            // apart from both — it is told where to be rather than asked to
            // go anywhere.
            class: if is_live {
                "slide-video slide-video-live"
            } else if mirrors {
                "slide-video slide-video-mirror"
            } else {
                "slide-video"
            },
            // Only where this is the slide the service is on. In the overview
            // it is a picture of a slide, and a picture does not play — the
            // one that moves is started by the script that keeps it level with
            // the video it is a picture of.
            autoplay: is_live && video_slide.autostart,
            r#loop: is_live && video_slide.looping,
            // One window per machine makes the sound, and the rest are silent —
            // two playing the same file tens of milliseconds apart is a
            // flanging echo rather than a louder video. A mirror is silent
            // whatever else is true: it is in the same window as the one that
            // *is* making the sound.
            muted: mirrors || !makes_the_sound,
            // No browser chrome. The presentation is a projection, and a
            // playback bar across the bottom of it belongs to the operator's
            // screen rather than to the room's.
            controls: false,
            playsinline: true,
            // A thumbnail wants the first frame and nothing more; the slide
            // that is up wants to be ready to play, and so does the one
            // thumbnail that is following it. Twenty thumbnails each fetching
            // a whole film is what the overview would otherwise cost.
            preload: if is_live || mirrors { "auto" } else { "metadata" },
            source { src: "{source}", r#type: "{mime}" }
        }
    }
}
