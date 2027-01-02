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

/// How often a window looks after its video. The position the console shows and
/// the network is told comes from here, so this is also how fine that is.
const ROUND: std::time::Duration = std::time::Duration::from_millis(250);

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
    /// showing the presentation. `None` for a picture of the slide: in the
    /// overview, which draws every slide of the service at once, twenty videos
    /// must not begin to play because somebody opened it.
    running_presentation: Option<Signal<RunningPresentation>>,
) -> Element {
    let source = crate::logic::video::video_source_url(&video_slide.video_path);
    let mime = crate::logic::sourcefiles::mime_type_of_video(&video_slide.video_path);

    // What this window is. Anything that did not say — the design selector's
    // preview, a thumbnail — is a follower and never makes a sound.
    let role: PresentationRole = try_consume_context().unwrap_or(PresentationRole::Follower);
    let elsewhere = use_hook(try_consume_context::<VideoElsewhere>);
    let shared = use_hook(|| {
        try_consume_context::<crate::logic::contexts::SharedPresentations>().map(|shared| shared.0)
    })
    .filter(|_| elsewhere.is_some());

    let is_live = running_presentation.is_some();

    // …and whether this picture of one is meant to move.
    //
    // The thumbnail of the slide that is up, in the console's overview: a
    // still of a video that is playing says nothing about what the room is
    // watching, so that one follows the video instead of showing its first
    // frame. It is not the live element: it takes no commands, makes no sound,
    // and is not what the console reports the position from. See
    // [`crate::logic::video::mirror_script`].
    let mirrors = !is_live && try_consume_context::<MirrorsTheVideo>().is_some();

    if mirrors {
        use_effect(move || {
            spawn(async move {
                loop {
                    crate::logic::timer::sleep(ROUND).await;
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

    let mut missing = use_signal(|| false);
    let mut silenced = use_signal(|| false);

    if let Some(running_presentation) = running_presentation {
        let path = video_slide.video_path.clone();
        let mut player = use_hook(|| {
            CopyValue::new(Player::new(
                role,
                elsewhere,
                shared,
                path,
                &running_presentation.peek(),
            ))
        });

        // One round of looking after the video: what is asked of it goes to
        // the element, and how the element stands comes back.
        //
        // The same round for a command as for the passing of time. A command
        // that could not be carried out — the element not there yet, the file
        // not arrived, the browser refusing — is then simply carried out a
        // moment later, where it used to be lost: a video that was to start by
        // itself stood still until somebody clicked.
        let round = move || async move {
            let Some(wanted) = running_presentation
                .try_peek()
                .ok()
                .and_then(|running| player.write().wants(&running))
            else {
                return;
            };
            let script = crate::logic::video::stand_script(&wanted.wanted);
            let Ok(answer) = document::eval(&script).await else {
                return;
            };
            let Ok(standing) = serde_json::from_value::<crate::logic::video::Standing>(answer)
            else {
                return;
            };
            if *missing.peek() != standing.missing {
                missing.set(standing.missing);
            }
            if *silenced.peek() != standing.silenced {
                silenced.set(standing.silenced);
            }
            let Ok(mut now) = running_presentation
                .try_peek()
                .map(|running| running.video.clone())
            else {
                return;
            };
            let before = now.clone();
            player.write().heard(&wanted, &standing, &mut now);
            // Only when something is different: a paused video would otherwise
            // have everything that shows its position drawn again four times a
            // second.
            if now != before {
                let mut running_presentation = running_presentation;
                if let Ok(mut state) = running_presentation.try_write() {
                    state.video = now;
                }
            }
        };

        // What has been *asked* of the video, as against where it has got to,
        // which is written several times a second and must not set this off.
        let commands = use_memo(move || {
            let playback = &running_presentation.read().video;
            (
                playback.playing,
                playback.muted,
                playback.volume,
                playback.seek_to,
            )
        });
        use_effect(move || {
            let _ = commands();
            spawn(round());
        });
        use_hook(move || {
            spawn(async move {
                loop {
                    crate::logic::timer::sleep(ROUND).await;
                    round().await;
                }
            });
        });

        // The machine forgets where this video was, so that nothing starts
        // against its clock.
        use_drop(move || {
            if let Ok(player) = player.try_peek() {
                player.leave();
            }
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
            r#loop: is_live && video_slide.looping,
            // Silent, and not playing by itself, until the script says
            // otherwise. An `autoplay` here starts a video that has been
            // paused meanwhile, as soon as the browser has loaded it.
            muted: true,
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
        // For somebody who watches from elsewhere. Who presents it knows where
        // the file is, and the room need not read about it.
        if is_live && missing() && elsewhere.is_some() {
            p { class: "slide-video-notice", role: "status",
                { t!("presentation.video_not_here").to_string() }
            }
        } else if silenced() {
            // A click anywhere allows the sound; this is what says so. It must
            // not be taken for the click that goes to the next slide.
            button {
                class: "slide-video-notice",
                onclick: move |event: MouseEvent| event.stop_propagation(),
                { t!("presentation.video_sound").to_string() }
            }
        }
    }
}

/// What one window knows about the video on its slide.
struct Player {
    role: PresentationRole,
    elsewhere: Option<VideoElsewhere>,
    shared: Option<Signal<Vec<RunningPresentation>>>,
    path: String,
    /// The number of the slide. It changes while the slide is up when
    /// something is put in front of it.
    slide: usize,
    /// For how many rounds the number of the slide has been another one.
    renumbered: u8,
    /// Whether the video has been put where it was when this window came to
    /// it. Until then it stands at its beginning, which says nothing.
    resumed: bool,
    /// The last jump this window has carried out. A seek is a command that
    /// happens *once*: the value stays in the running presentation after it
    /// has been obeyed, and applying it again would pull the video back to the
    /// mark every time it had played past it.
    last_seek: u64,
    /// Whether this was the window that plays when it was last asked.
    played: bool,
    was_playing: bool,
    /// For how many rounds the video has stood at its end.
    ended: u8,
    /// Where a presentation elsewhere last said its video is. It says so only
    /// now and then, and the video plays on here meanwhile.
    heard: Option<(f64, bool)>,
}

/// What is asked of the element in one round, and why.
struct Round {
    wanted: crate::logic::video::Wanted,
    seek: Option<u64>,
    news: Option<(f64, bool)>,
    /// Whether this is the window that plays, as against one that follows.
    plays: bool,
    /// Where the window that is followed has the video, and how long it is.
    followed: Option<(f64, f64)>,
}

impl Player {
    fn new(
        role: PresentationRole,
        elsewhere: Option<VideoElsewhere>,
        shared: Option<Signal<Vec<RunningPresentation>>>,
        path: String,
        running: &RunningPresentation,
    ) -> Self {
        Player {
            role,
            elsewhere,
            shared,
            path,
            slide: running.current_video().map_or(0, |(slide, _)| slide),
            renumbered: 0,
            resumed: false,
            last_seek: running.video.seek_to.map_or(0, |(_, count)| count),
            played: false,
            was_playing: false,
            ended: 0,
            heard: None,
        }
    }

    /// Whether this is the window the video is heard from and whose position
    /// counts.
    ///
    /// Asked anew every time: a console that opens or closes changes the
    /// answer under a window that is showing the video already.
    fn plays(&self) -> bool {
        use crate::logic::video::{AudioOwner, claim_audio, owns_audio};

        match (self.elsewhere, self.role) {
            (Some(_), _) | (None, PresentationRole::SelfRunning) => false,
            (None, PresentationRole::Audience) => {
                // It does not get it while a console is open.
                claim_audio(AudioOwner::Projection);
                owns_audio(AudioOwner::Projection)
            }
            (None, PresentationRole::Follower) => owns_audio(AudioOwner::Console),
        }
    }

    /// Whether the video on the slide that is up is still this one.
    fn is_up(&mut self, running: &RunningPresentation) -> bool {
        match running.current_video() {
            Some((slide, video)) if video.video_path == self.path => {
                if slide == self.slide {
                    self.renumbered = 0;
                    return true;
                }
                // Either the slide has another number now, or the same video
                // is on the next slide too, which has a player of its own and
                // ends this one within a moment.
                self.renumbered += 1;
                if self.renumbered > 3 {
                    self.slide = slide;
                }
                false
            }
            _ => false,
        }
    }

    /// Where the window that plays has the video, or whoever presents it.
    fn others(&self, running: &RunningPresentation) -> Option<(f64, f64, bool)> {
        match (self.shared, self.role) {
            (Some(shared), _) => {
                position_elsewhere(shared).map(|(position, playing)| (position, 0.0, playing))
            }
            (None, PresentationRole::SelfRunning) => None,
            (None, _) => crate::logic::video::published_for(running),
        }
    }

    fn wants(&mut self, running: &RunningPresentation) -> Option<Round> {
        if !self.is_up(running) {
            return None;
        }
        let video = &running.video;
        let plays = self.plays();
        let audible = self.elsewhere.map_or(plays, |elsewhere| elsewhere.audible);
        let others = self.others(running);

        let seek = video.seek_to.filter(|(_, count)| *count > self.last_seek);
        let resuming = !self.resumed;
        let news = others
            .map(|(position, _, playing)| (position, playing))
            .filter(|now| resuming || self.heard != Some(*now));
        let (at, slack) = if let Some((seconds, _)) = seek {
            (Some(seconds), 0.0)
        } else if resuming {
            let at = others.map_or(video.position, |(position, ..)| position);
            ((at > 0.0).then_some(at), 0.0)
        } else if plays {
            (None, 0.0)
        } else {
            // A window next to the one that plays follows it. One far away
            // hears of it late and seldom, and is only put right by news.
            let at = news
                .filter(|_| self.elsewhere.is_some())
                .map(|(position, _)| position)
                .or_else(|| {
                    others
                        .filter(|_| self.elsewhere.is_none())
                        .map(|(position, ..)| position)
                });
            (at, crate::logic::video::tolerance(video.playing))
        };

        Some(Round {
            wanted: crate::logic::video::Wanted {
                playing: video.playing,
                muted: video.muted || !audible,
                volume: video.volume,
                at,
                slack,
                pressed: video.playing && !self.was_playing,
            },
            seek: seek.map(|(_, count)| count),
            news,
            plays,
            followed: others
                .filter(|_| !plays && self.elsewhere.is_none())
                .map(|(position, duration, _)| (position, duration)),
        })
    }

    /// Takes in how the element stands after a round, tells the other windows
    /// if this is the one that plays, and notes it in `video` for the
    /// controls.
    fn heard(
        &mut self,
        round: &Round,
        standing: &crate::logic::video::Standing,
        video: &mut crate::logic::states::VideoPlayback,
    ) {
        self.played = round.plays;
        if !standing.ready {
            // Nothing of it has been carried out; it is asked again.
            return;
        }
        self.resumed = true;
        self.was_playing = round.wanted.playing;
        if let Some(count) = round.seek {
            self.last_seek = count;
        }
        if round.news.is_some() {
            self.heard = round.news;
        }
        // Somebody has jumped meanwhile, and where the element was before
        // that is not news any more.
        if video
            .seek_to
            .is_some_and(|(_, count)| count > self.last_seek)
        {
            return;
        }

        if round.plays {
            crate::logic::video::publish_position(crate::logic::video::Playback {
                slide: self.slide,
                path: self.path.clone(),
                position: standing.position,
                duration: standing.duration,
                playing: standing.playing,
                at: crate::logic::timer::Timestamp::now(),
            });
            // A video that ran to its end has stopped by itself, and the
            // button in the console has to say so rather than offering to
            // pause something that is not moving. Not at once: whoever has
            // just pressed play on it has the next round to see it start.
            self.ended = if standing.ended && video.playing {
                self.ended + 1
            } else {
                0
            };
            if self.ended > 1 {
                video.playing = false;
                self.ended = 0;
            }
        }
        // The controls are about the video the room sees.
        (video.position, video.duration) = round
            .followed
            .unwrap_or((standing.position, standing.duration));
    }

    /// The slide is left.
    fn leave(&self) {
        if self.played {
            crate::logic::video::forget_position(self.slide);
        }
    }
}
