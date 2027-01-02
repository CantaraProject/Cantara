//! Keeping a page's own copy of the running presentation in step with the
//! shared one.
//!
//! The presentation page and the presenter console each draw from a signal of
//! their own, so that a click redraws the page it was made in at once, and
//! write what changed into the shared presentation for everyone else.

use super::*;
use crate::logic::in_step::InStep;
#[cfg(target_arch = "wasm32")]
use crate::logic::sync::{Side, SyncedState, TabSync};

/// Two effects, one for each direction, and `on_ended` when the shared
/// presentation has been cleared.
///
/// There is one `VirtualDom` for every window (see
/// [`crate::components::window_host`]), so a change to the shared signal
/// reaches every page as it reaches any other subscriber. No loop has to
/// compare the two on a timer.
///
/// Which of the two copies is the newer one is not to be seen from comparing
/// them, because the effects of all pages run some time after what set them
/// off. What goes where is decided by [`InStep`].
///
/// Both directions compare with `eq_ignoring_scroll`: the scroll position of
/// a Markdown slide is kept in step by `MarkdownSlideComponent` itself, and a
/// scroll must not redraw the page or be taken for a change of slide. For the
/// same reason the shared scroll position is kept when this page's changes
/// are written back, so that a newer scroll is not overwritten by a stale
/// one.
///
/// `on_ended` is called after every guard is dropped. Navigating on the web
/// re-renders synchronously, and a read guard still held on the shared signal
/// would panic with "already borrowed".
///
/// The local→shared direction peeks at the shared signal, so that only a
/// change made on this page sets it off.
pub(crate) fn use_kept_in_step(
    mut shared: Signal<Vec<RunningPresentation>>,
    mut local: Signal<RunningPresentation>,
    mut on_ended: impl FnMut() + 'static,
) {
    let mut step = use_hook(|| CopyValue::new(InStep::new(local.peek().clone())));

    // shared → local, and the end of the presentation.
    use_effect(move || {
        let current = shared.read();
        if current.is_empty() {
            drop(current);
            on_ended();
            return;
        }
        let next = current
            .first()
            .and_then(|theirs| step.write().take(theirs, Some(&local.peek())));
        drop(current);
        if let Some(next) = next {
            local.set(next);
        }
    });

    // local → shared.
    use_effect(move || {
        let here = local.read();
        let next = shared
            .peek()
            .first()
            .and_then(|theirs| step.write().give(&here, theirs));
        drop(here);
        if let Some(next) = next
            && let Some(first) = shared.write().first_mut()
        {
            *first = next;
        }
    });
}

/// The newest state either tab of a synced presentation has sent.
#[cfg(target_arch = "wasm32")]
pub(crate) fn newest_synced_state() -> Option<SyncedState> {
    [SYNC_KEY_POSITION, SYNC_KEY_POSITION_FROM_CONSOLE]
        .into_iter()
        .filter_map(web_storage::read::<SyncedState>)
        .max_by_key(|state| state.stamp)
}

/// Keeps `local` in step with the other tab of the web build: the
/// presentation tab with the console, or the console with the presentation
/// tab. Does nothing where no presentation is shown in two tabs.
///
/// What is sent and what is taken over is decided by [`TabSync`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn use_kept_in_step_across_tabs(
    side: Side,
    mut shared: Signal<Vec<RunningPresentation>>,
    mut local: Signal<RunningPresentation>,
) {
    let active = use_hook(|| web_storage::flag(SYNC_KEY_ACTIVE));
    let mut sync = use_hook(|| CopyValue::new(TabSync::new(side, local.peek().clone())));
    let (own_key, other_key) = match side {
        Side::Presentation => (SYNC_KEY_POSITION, SYNC_KEY_POSITION_FROM_CONSOLE),
        Side::Console => (SYNC_KEY_POSITION_FROM_CONSOLE, SYNC_KEY_POSITION),
    };

    use_effect(move || {
        let now = local.read();
        if active && let Some(state) = sync.write().send(&now) {
            web_storage::write(own_key, &state);
        }
    });

    use_future(move || async move {
        if !active {
            return;
        }
        // A page that was loaded or opened again takes over where the
        // presentation has got to, whoever took it there.
        if let Some(state) = newest_synced_state()
            && let Some(taken) = sync.write().receive(state)
        {
            local.set(taken);
        }

        let mut last_seen = String::new();
        loop {
            let _ = document::eval("await new Promise(r => setTimeout(r, 150))").await;

            // Ended in the other tab. The console was not opened by a script
            // and stays, but goes back to the selection.
            if web_storage::flag(SYNC_KEY_QUIT) {
                shared.write().clear();
                if side == Side::Presentation {
                    let _ = document::eval("window.close()").await;
                }
                return;
            }

            let Some(json) = web_storage::text(other_key).filter(|json| *json != last_seen) else {
                continue;
            };
            let state = serde_json::from_str::<SyncedState>(&json);
            last_seen = json;
            let Ok(state) = state else { continue };
            // Files that were added to the presentation come with it. Before
            // the two states are compared: this takes a moment, in which
            // somebody may click.
            if side == Side::Presentation {
                fetch_synced_files().await;
            }

            // A change made a moment ago may not have been sent yet, and what
            // has arrived must not be mistaken for newer than it.
            let unsent = sync.write().send(&local.peek());
            if let Some(unsent) = unsent {
                web_storage::write(own_key, &unsent);
            }
            let taken = sync.write().receive(state);
            if let Some(taken) = taken {
                local.set(taken);
            }
        }
    });
}
