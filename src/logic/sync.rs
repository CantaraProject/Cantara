//! Keeping the presentation tab and the presenter console of the web build in
//! step, through localStorage.
//!
//! Each tab writes what changed in it under a key of its own and looks at the
//! other's key every now and then. What it finds there may be old: the other
//! tab has not looked yet, or is in the background, where a browser slows its
//! timers down. So every state carries a [`Stamp`], and a tab only takes over
//! one that is newer than what it has. Without it a click was undone by the
//! state from before the click.
//!
//! [`TabSync`] decides what to send and what to take over. The storage and the
//! timer are in `components::presentation_components::kept_in_step`.

// Built for the tests as well, which do not touch the storage.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use super::states::RunningPresentation;
use serde::{Deserialize, Serialize};

/// localStorage key holding the serialized [`RunningPresentation`](super::states::RunningPresentation)
/// that is loaded by a newly-opened presentation tab.
pub const SYNC_KEY_PRESENTATION: &str = "cantara-sync-presentation";

/// localStorage key set to `"true"` while a synced presentation session is active.
pub const SYNC_KEY_ACTIVE: &str = "cantara-sync-active";

/// localStorage key set to `"true"` to signal that the presentation should quit.
pub const SYNC_KEY_QUIT: &str = "cantara-sync-quit";

/// localStorage key holding the last [`SyncedState`] the presentation tab sent.
pub const SYNC_KEY_POSITION: &str = "cantara-sync-position";

/// localStorage key holding the last [`SyncedState`] the presenter console sent.
pub const SYNC_KEY_POSITION_FROM_CONSOLE: &str = "cantara-sync-position-from-console";

/// localStorage key holding base64-encoded VFS file data (e.g. PDFs) needed by
/// the presentation tab. The value is a JSON map of `{ path: base64_data }`.
pub const SYNC_KEY_FILES: &str = "cantara-sync-files";

/// localStorage key holding where the videos and documents that are not in the
/// VFS are fetched from, as a JSON map of `{ path: url }`. They are of a server
/// library, and only the tab that listed it knows its addresses.
#[cfg(target_arch = "wasm32")]
pub const SYNC_KEY_MEDIA: &str = "cantara-sync-media";

/// localStorage key holding where the video on the slide is, as the tab that
/// plays it says. See [`crate::logic::video`].
#[cfg(target_arch = "wasm32")]
pub const SYNC_KEY_VIDEO: &str = "cantara-sync-video";

/// The two tabs that are kept in step.
///
/// The order matters: when both change something at the same moment, the later
/// one here wins, so that both tabs settle on the same state. That is the
/// console, where somebody is driving.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Side {
    Presentation,
    Console,
}

/// How new a state is: the count of changes before it, and who made the last.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub struct Stamp {
    number: u64,
    side: Side,
}

/// A state as one tab sends it to the other.
#[derive(Clone, Serialize, Deserialize)]
pub struct SyncedState {
    pub stamp: Stamp,
    pub presentation: RunningPresentation,
}

impl SyncedState {
    /// A state that is newer than `newest`, which is the newest one there is.
    pub fn after(
        newest: Option<&SyncedState>,
        side: Side,
        presentation: RunningPresentation,
    ) -> Self {
        let number = newest.map_or(0, |state| state.stamp.number) + 1;
        SyncedState {
            stamp: Stamp { number, side },
            presentation,
        }
    }
}

/// What one tab knows about the state the two share.
pub struct TabSync {
    side: Side,
    stamp: Stamp,
    /// The state as it was last sent or taken over. What differs from it was
    /// changed in this tab.
    known: RunningPresentation,
}

impl TabSync {
    /// Starts from the state both tabs were opened with.
    pub fn new(side: Side, known: RunningPresentation) -> Self {
        TabSync {
            side,
            stamp: Stamp {
                number: 0,
                side: Side::Presentation,
            },
            known,
        }
    }

    /// What to send now that this tab shows `now`, if anything.
    ///
    /// A state taken over from the other tab is not sent back. A report — how
    /// far a slide is scrolled, where a video stands — is sent without a new
    /// number: it comes several times a second, and would otherwise outrun a
    /// pause pressed in the other tab.
    pub fn send(&mut self, now: &RunningPresentation) -> Option<SyncedState> {
        if *now == self.known {
            return None;
        }
        if !now.eq_ignoring_scroll(&self.known) {
            self.stamp = Stamp {
                number: self.stamp.number + 1,
                side: self.side,
            };
        }
        self.known = now.clone();
        Some(SyncedState {
            stamp: self.stamp,
            presentation: now.clone(),
        })
    }

    /// What this tab should show, now that the other one has sent `state`.
    /// `None` when that is what it shows already, or when `state` is old.
    ///
    /// Anything changed in this tab has to be [sent](Self::send) before.
    pub fn receive(&mut self, state: SyncedState) -> Option<RunningPresentation> {
        if state.stamp < self.stamp {
            return None;
        }
        let mut taken = if state.stamp > self.stamp {
            state.presentation
        } else {
            RunningPresentation {
                markdown_scroll_position: state.presentation.markdown_scroll_position,
                video: crate::logic::states::VideoPlayback {
                    position: state.presentation.video.position,
                    duration: state.presentation.video.duration,
                    ..self.known.video.clone()
                },
                ..self.known.clone()
            }
        };
        // Only the presentation tab measures its layout. A console that has
        // not heard of it yet must not take it away again.
        taken.presentation_layout = taken.presentation_layout.or(self.known.presentation_layout);
        self.stamp = state.stamp;
        if taken == self.known {
            return None;
        }
        self.known = taken.clone();
        Some(taken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::fixtures;

    /// Two tabs, and what each has written last.
    struct Tabs {
        shown: [RunningPresentation; 2],
        sync: [TabSync; 2],
        stored: [Option<SyncedState>; 2],
    }

    const TAB: usize = 0;
    const CONSOLE: usize = 1;

    impl Tabs {
        fn new() -> Self {
            let start = fixtures::song_service();
            Tabs {
                shown: [start.clone(), start.clone()],
                sync: [
                    TabSync::new(Side::Presentation, start.clone()),
                    TabSync::new(Side::Console, start),
                ],
                stored: [None, None],
            }
        }

        fn change(&mut self, tab: usize, change: impl FnOnce(&mut RunningPresentation)) {
            change(&mut self.shown[tab]);
            if let Some(state) = self.sync[tab].send(&self.shown[tab]) {
                self.stored[tab] = Some(state);
            }
        }

        fn look(&mut self, tab: usize) {
            if let Some(state) = self.stored[1 - tab].clone()
                && let Some(taken) = self.sync[tab].receive(state)
            {
                self.shown[tab] = taken;
                assert!(
                    self.sync[tab].send(&self.shown[tab]).is_none(),
                    "what was taken over is sent back"
                );
            }
        }

        fn slide(&self, tab: usize) -> usize {
            self.shown[tab]
                .position
                .as_ref()
                .map_or(0, |position| position.slide_total())
        }
    }

    /// The console has shown the first slide since it was opened. That is no
    /// news to a tab in which somebody has clicked already.
    #[test]
    fn a_tab_that_changed_nothing_sends_nothing() {
        let mut tabs = Tabs::new();
        tabs.change(CONSOLE, |_| {});
        assert!(tabs.stored[CONSOLE].is_none());
    }

    #[test]
    fn a_change_reaches_the_other_tab_both_ways() {
        let mut tabs = Tabs::new();
        tabs.change(TAB, RunningPresentation::next_slide);
        tabs.look(CONSOLE);
        assert_eq!(tabs.slide(CONSOLE), 1);

        tabs.change(CONSOLE, RunningPresentation::next_slide);
        tabs.look(TAB);
        assert_eq!(tabs.slide(TAB), 2);
    }

    /// The console moves on, the tab follows and then goes further by itself.
    /// What the console wrote is still in the storage and is old by now.
    #[test]
    fn an_old_state_does_not_undo_a_click() {
        let mut tabs = Tabs::new();
        tabs.change(CONSOLE, RunningPresentation::next_slide);
        tabs.look(TAB);
        tabs.change(TAB, RunningPresentation::next_slide);
        tabs.look(TAB);
        assert_eq!(tabs.slide(TAB), 2);
        tabs.look(CONSOLE);
        assert_eq!(tabs.slide(CONSOLE), 2);
    }

    #[test]
    fn both_tabs_settle_on_the_console_when_they_change_at_once() {
        let mut tabs = Tabs::new();
        tabs.change(TAB, RunningPresentation::next_slide);
        tabs.change(CONSOLE, RunningPresentation::toggle_black_screen);
        tabs.look(TAB);
        tabs.look(CONSOLE);
        for tab in [TAB, CONSOLE] {
            assert_eq!(tabs.slide(tab), 0);
            assert!(tabs.shown[tab].is_black_screen);
        }
    }

    /// A video reports where it stands all the time, also between the pause
    /// in the console and the moment the tab hears of it.
    #[test]
    fn a_report_does_not_undo_a_pause() {
        let mut tabs = Tabs::new();
        tabs.change(CONSOLE, |shown| shown.video.playing = true);
        tabs.look(TAB);

        tabs.change(CONSOLE, |shown| shown.video.playing = false);
        for second in 1..=5 {
            tabs.change(TAB, |shown| shown.video.position = f64::from(second));
        }
        tabs.look(CONSOLE);
        tabs.look(TAB);
        assert!(!tabs.shown[CONSOLE].video.playing);
        assert!(!tabs.shown[TAB].video.playing);

        tabs.change(TAB, |shown| shown.video.position = 6.0);
        tabs.look(CONSOLE);
        assert_eq!(tabs.shown[CONSOLE].video.position, 6.0);
    }

    /// A tab that was reloaded, or a console that was left and opened again,
    /// has counted nothing. It takes over the newest state there is, its own
    /// included, before it counts on.
    #[test]
    fn a_tab_that_starts_again_carries_on() {
        let mut tabs = Tabs::new();
        for _ in 0..3 {
            tabs.change(TAB, RunningPresentation::next_slide);
        }
        tabs.look(CONSOLE);

        let start = fixtures::song_service();
        tabs.sync[TAB] = TabSync::new(Side::Presentation, start);
        let newest = tabs.stored[TAB].clone().expect("the tab sent something");
        tabs.shown[TAB] = tabs.sync[TAB].receive(newest).expect("it is newer");
        assert_eq!(tabs.slide(TAB), 3);

        tabs.change(TAB, RunningPresentation::previous_slide);
        tabs.look(CONSOLE);
        assert_eq!(tabs.slide(CONSOLE), 2);
    }

    #[test]
    fn the_console_does_not_take_the_measured_layout_away() {
        let mut tabs = Tabs::new();
        tabs.change(TAB, |shown| {
            shown.presentation_layout = Some((800.0, 600.0))
        });
        tabs.change(CONSOLE, RunningPresentation::next_slide);
        tabs.look(TAB);
        assert_eq!(tabs.slide(TAB), 1);
        assert_eq!(tabs.shown[TAB].presentation_layout, Some((800.0, 600.0)));
    }
}
