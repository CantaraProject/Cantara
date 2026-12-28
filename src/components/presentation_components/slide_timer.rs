//! Moving on to the next slide after a while.

use crate::logic::contexts::use_shared_presentations;
use crate::logic::settings::{AfterLastSlide, SlideTimerSettings};
use crate::logic::states::{RunningPresentation, RunningPresentationPosition};
use dioxus::core::Task;
use dioxus::prelude::*;
use std::time::Duration;

/// Moves the presentation on whenever its slide has been up for as long as its
/// chapter says, while `fires` says that this view is the one to do so.
///
/// The wait begins anew with a slide or with other settings, and with nothing
/// else. A running presentation changes all the time — a window reports its
/// size, a video where it is, a Markdown slide how far it is scrolled — and
/// if each of these began it anew, the slide would never go.
///
/// The wait is one of the program and not of the page. A web view slows its
/// timers down, or stops them, while its window is covered or not in front;
/// that is what the presentation is as soon as somebody works at the computer
/// it runs on.
pub(crate) fn use_slide_timer(
    mut running_presentation: Signal<RunningPresentation>,
    fires: impl Fn() -> bool + 'static,
) {
    use_timer(
        move || wait_of(&running_presentation.read()).filter(|_| fires()),
        move |after| running_presentation.write().advance_by_timer(after),
    );
}

/// Moves the shared presentation on while no window or page of this program
/// shows it to an audience.
///
/// That is how a phone presents: its screen has the console, and the slides are
/// on the network. It is the same on a computer whose only view is the one in
/// the network. The preview in the console leaves the timer to the screen it is
/// a preview of, so without this nobody would see to it.
///
/// For the layout of the routes and not for the console, because the
/// presentation goes on while somebody is back in the selection.
pub(crate) fn use_timer_without_a_screen(page_shows_it: bool) {
    let mut shared = use_shared_presentations();
    let mut shown_here = use_signal(|| page_shows_it);
    if *shown_here.peek() != page_shows_it {
        shown_here.set(page_shows_it);
    }
    #[cfg(feature = "desktop")]
    let windows = use_context::<crate::components::window_host::OpenWindows>();
    #[cfg(feature = "desktop")]
    let in_a_window = move || windows.show_the_presentation();
    // In a browser it is in a tab of its own, or somebody else's altogether.
    #[cfg(not(feature = "desktop"))]
    let in_a_window = || cfg!(target_arch = "wasm32");

    use_timer(
        move || {
            if shown_here() || in_a_window() {
                return None;
            }
            shared.read().first().and_then(wait_of)
        },
        move |after| {
            if let Some(running) = shared.write().first_mut() {
                running.advance_by_timer(after);
            }
        },
    );
}

/// What a wait is for: the slide that is up, and what the timer is set to.
type Wait = (Option<RunningPresentationPosition>, SlideTimerSettings);

fn wait_of(running: &RunningPresentation) -> Option<Wait> {
    Some((
        running.position.clone(),
        running.get_current_timer_settings()?,
    ))
}

fn use_timer(
    wait: impl Fn() -> Option<Wait> + 'static,
    advance: impl FnMut(AfterLastSlide) + Copy + 'static,
) {
    let wait = use_memo(wait);
    let mut waiting: Signal<Option<Task>> = use_signal(|| None);

    use_effect(move || {
        let wait = wait();
        if let Some(before) = *waiting.peek() {
            before.cancel();
        }
        let Some((_, settings)) = wait else {
            return;
        };
        let seconds = SlideTimerSettings::usable_seconds(settings.timer_seconds);
        let mut advance = advance;
        let task = spawn(async move {
            crate::logic::timer::sleep(Duration::from_secs(u64::from(seconds))).await;
            advance(settings.after_last_slide);
        });
        waiting.set(Some(task));
    });
}
