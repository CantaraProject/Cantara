//! Two copies of the running presentation, and which changes go from one to
//! the other.
//!
//! Every page that shows a presentation has a copy of its own, so that a click
//! is drawn at once. What was clicked goes to the shared copy, and what others
//! did comes back from it — each a little later, and in whatever order the
//! pages get round to it. So two copies that differ do not say which of them
//! is the newer one. Taking the copy at hand for it is what lost presses: a
//! page took over a slide, got round to comparing when somebody had moved on
//! already, and wrote the slide it had just been given back over the new one.
//!
//! [`InStep`] therefore remembers what the two last had in common. What
//! differs from that here was changed here, and what differs from it there was
//! changed there.

use super::states::RunningPresentation;

impl RunningPresentation {
    /// This presentation with what was changed between `before` and `after`,
    /// and nothing else of `after`.
    ///
    /// Part by part, because more than one can change at a time: a window that
    /// measures itself must not take the slide back to the one it still shows.
    fn with_changes(&self, before: &Self, after: &Self) -> Self {
        let mut merged = self.clone();

        if after.presentation != before.presentation {
            merged.presentation = after.presentation.clone();
            merged.position = after.position.clone();
            merged.chapter_entered_at = after.chapter_entered_at;
        } else if after.position != before.position && self.presentation == before.presentation {
            // Not when the slides have been replaced in the meantime: the
            // number of a slide means nothing among others.
            merged.position = after.position.clone();
            merged.chapter_entered_at = after.chapter_entered_at;
            // The one that was up before has nothing to say about the video
            // of the slide that is up now.
            merged.video = after.video.clone();
        }
        if after.is_black_screen != before.is_black_screen {
            merged.is_black_screen = after.is_black_screen;
        }
        if after.presentation_layout != before.presentation_layout {
            merged.presentation_layout = after.presentation_layout;
        }
        if after.presentation_resolution != before.presentation_resolution {
            merged.presentation_resolution = after.presentation_resolution;
        }
        if !after.video.commands_eq(&before.video) {
            merged.video = after.video.clone();
        }
        merged
    }
}

/// What one copy knows of the other. See the module.
///
/// Everything here ignores how far a slide is scrolled, for the reason
/// [`RunningPresentation::eq_ignoring_scroll`] gives.
#[derive(Default)]
pub struct InStep {
    /// What the two last had in common. `None` while there was nothing.
    known: Option<RunningPresentation>,
}

impl InStep {
    pub fn new(known: RunningPresentation) -> Self {
        InStep { known: Some(known) }
    }

    /// Takes in how the other copy stands, and says what this one has to show
    /// now, if that is not what it shows already.
    ///
    /// What was changed here and has not been [given](Self::give) yet stays.
    pub fn take(
        &mut self,
        theirs: &RunningPresentation,
        here: Option<&RunningPresentation>,
    ) -> Option<RunningPresentation> {
        let next = match (&self.known, here) {
            (Some(known), Some(_)) if known.eq_ignoring_scroll(theirs) => return None,
            (Some(known), Some(here)) if !known.eq_ignoring_scroll(here) => {
                theirs.with_changes(known, here)
            }
            _ => theirs.clone(),
        };
        self.known = Some(theirs.clone());
        here.is_none_or(|here| !next.eq_ignoring_scroll(here))
            .then_some(next)
    }

    /// Whether something was changed here that the other copy has not been
    /// given. From now on it counts as given.
    pub fn changed(&mut self, here: &RunningPresentation) -> bool {
        let changed = !self
            .known
            .as_ref()
            .is_some_and(|known| known.eq_ignoring_scroll(here));
        if changed {
            self.known = Some(here.clone());
        }
        changed
    }

    /// What the other copy, which is at `theirs`, has to become because of what
    /// was changed here.
    pub fn give(
        &mut self,
        here: &RunningPresentation,
        theirs: &RunningPresentation,
    ) -> Option<RunningPresentation> {
        let before = self.known.clone();
        if !self.changed(here) {
            return None;
        }
        let next = match before {
            Some(before) => theirs.with_changes(&before, here),
            None => here.clone(),
        };
        (!next.eq_ignoring_scroll(theirs)).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::fixtures;

    /// The shared presentation and the pages around it. What a page does about
    /// a change is done when the test says so, as effects run when they run.
    struct Room {
        shared: RunningPresentation,
        pages: Vec<(RunningPresentation, InStep)>,
    }

    impl Room {
        fn new(pages: usize) -> Self {
            let shared = fixtures::song_service();
            Room {
                pages: (0..pages)
                    .map(|_| (shared.clone(), InStep::new(shared.clone())))
                    .collect(),
                shared,
            }
        }

        fn take(&mut self, page: usize) {
            let (here, step) = &mut self.pages[page];
            if let Some(next) = step.take(&self.shared, Some(here)) {
                *here = next;
            }
        }

        fn give(&mut self, page: usize) {
            let (here, step) = &mut self.pages[page];
            if let Some(next) = step.give(here, &self.shared) {
                self.shared = next;
            }
        }

        fn settle(&mut self) {
            for _ in 0..3 {
                for page in 0..self.pages.len() {
                    self.give(page);
                    self.take(page);
                }
            }
        }

        fn slides(&self) -> Vec<usize> {
            std::iter::once(&self.shared)
                .chain(self.pages.iter().map(|(here, _)| here))
                .map(slide)
                .collect()
        }
    }

    fn slide(presentation: &RunningPresentation) -> usize {
        presentation
            .position
            .as_ref()
            .map_or(0, |position| position.slide_total())
    }

    #[test]
    fn a_change_reaches_the_other_pages() {
        let mut room = Room::new(3);
        room.pages[1].0.next_slide();
        room.settle();
        assert_eq!(room.slides(), [1; 4]);
    }

    /// The press that was lost: the second page has taken over the first
    /// slide, and gets round to the way back when the second is there.
    #[test]
    fn what_was_taken_over_is_not_given_back() {
        let mut room = Room::new(2);
        room.pages[0].0.next_slide();
        room.give(0);
        room.take(1);

        room.pages[0].0.next_slide();
        room.give(0);
        room.give(1);
        assert_eq!(slide(&room.shared), 2);
        room.settle();
        assert_eq!(room.slides(), [2; 3]);
    }

    /// A page is told of its first change when it has made the second.
    #[test]
    fn a_change_that_was_not_given_yet_is_kept() {
        let mut room = Room::new(1);
        room.pages[0].0.next_slide();
        room.give(0);
        room.pages[0].0.next_slide();
        room.take(0);
        room.settle();
        assert_eq!(room.slides(), [2; 2]);
    }

    /// Where the last video had got to is not where the next one begins.
    #[test]
    fn the_next_slide_takes_its_own_video_along() {
        let mut running = crate::logic::fixtures::film_service();
        running.next_slide();
        running.video.playing = false;
        running.video.position = 12.0;
        let before = running.clone();
        // This one waits to be started, as the one before it does by now.
        running.next_slide();
        let merged = before.with_changes(&before, &running);
        assert_eq!(merged.video, running.video);
    }

    /// A window that measures itself still shows the slide before.
    #[test]
    fn measuring_a_window_does_not_turn_the_slide_back() {
        let mut room = Room::new(2);
        room.pages[0].0.next_slide();
        room.give(0);
        room.pages[1].0.presentation_layout = Some((640.0, 360.0));
        room.give(1);
        room.settle();
        assert_eq!(room.slides(), [1; 3]);
        assert_eq!(room.pages[0].0.presentation_layout, Some((640.0, 360.0)));
    }

    /// The place in a service that is gone is no place in the new one.
    #[test]
    fn a_replaced_running_order_keeps_its_own_place() {
        let mut room = Room::new(1);
        room.pages[0].0.next_slide();
        room.shared.presentation[0].slides.truncate(2);
        let replaced = room.shared.presentation.clone();
        room.settle();
        assert_eq!(room.slides(), [0; 2]);
        assert!(room.shared.presentation == replaced);
        assert!(room.pages[0].0.presentation == replaced);
    }

    /// Whatever order the pages get round to it in, no press is lost.
    #[test]
    fn no_order_of_events_loses_a_press() {
        for seed in 1..=500u64 {
            let mut state = seed;
            let mut random = move |below: usize| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 33) as usize % below
            };
            let mut room = Room::new(3);
            let last = room
                .shared
                .presentation
                .iter()
                .map(|chapter| chapter.slides.len())
                .sum::<usize>()
                - 1;
            let mut presses = 0;
            for _ in 0..60 {
                let page = random(3);
                match random(4) {
                    // All in the console, which is the first page.
                    0 if presses < last => {
                        room.pages[0].0.next_slide();
                        presses += 1;
                    }
                    1 => room.pages[page].0.presentation_layout = Some((random(9) as f64, 1.0)),
                    2 => room.give(page),
                    _ => room.take(page),
                }
            }
            room.settle();
            assert_eq!(room.slides(), [presses; 4], "seed {seed}");
        }
    }
}
