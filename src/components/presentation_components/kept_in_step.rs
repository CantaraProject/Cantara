//! Keeping a page's own copy of the running presentation in step with the
//! shared one.
//!
//! The presentation page and the presenter console each draw from a signal of
//! their own, so that a click redraws the page it was made in at once, and
//! write what changed into the shared presentation for everyone else.

use super::*;

/// Two effects, one for each direction, and `on_ended` when the shared
/// presentation has been cleared.
///
/// There is one `VirtualDom` for every window (see
/// [`crate::components::window_host`]), so a change to the shared signal
/// reaches every page as it reaches any other subscriber. No loop has to
/// compare the two on a timer.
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
    // shared → local, and the end of the presentation.
    use_effect(move || {
        let current = shared.read();
        if current.is_empty() {
            drop(current);
            on_ended();
            return;
        }
        if let Some(rp) = current.first()
            && !rp.eq_ignoring_scroll(&local.peek())
        {
            let rp = rp.clone();
            drop(current);
            local.set(rp);
        }
    });

    // local → shared.
    use_effect(move || {
        let changed = local.read().clone();
        let current = shared.peek();
        if let Some(first) = current.first()
            && !first.eq_ignoring_scroll(&changed)
        {
            drop(current);
            if let Some(first) = shared.write().first_mut() {
                let mut merged = changed;
                merged.markdown_scroll_position = first.markdown_scroll_position;
                *first = merged;
            }
        }
    });
}
