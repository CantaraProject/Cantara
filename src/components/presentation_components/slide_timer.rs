//! Moving on to the next slide after a while.

use crate::logic::settings::{AfterLastSlide, SlideTimerSettings};
use crate::logic::states::RunningPresentation;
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
    let wait = use_memo(move || {
        if !fires() {
            return None;
        }
        let running = running_presentation.read();
        let settings = running.get_current_timer_settings()?;
        Some((running.position.clone(), settings))
    });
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
        let task = spawn(async move {
            crate::logic::timer::sleep(Duration::from_secs(u64::from(seconds))).await;
            let is_last = running_presentation.peek().is_last_slide_in_chapter();
            match settings.after_last_slide {
                AfterLastSlide::RestartCurrentChapter if is_last => {
                    running_presentation.write().restart_current_chapter();
                }
                _ => running_presentation.write().next_slide(),
            }
        });
        waiting.set(Some(task));
    });
}
