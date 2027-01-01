//! How far reading the library has got.
//!
//! The reading happens on threads, which cannot write to a signal. They count
//! here instead, and [`crate::app_hooks::use_library_scan`] looks every now
//! and then and tells the views, see [`crate::logic::contexts::LibraryProgress`].
//!
//! Every scan counts for itself: one that has been overtaken by another goes
//! on for a while, and must not count into the newer one's.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// What is being done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// The library is not there yet.
    Reading,
    /// It is, and its texts are being read for the search.
    Indexing,
}

/// How far it is at one moment, for a view to show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Snapshot {
    pub stage: Stage,
    pub done: usize,
    /// Nought for as long as nobody knows, which is while the network is asked
    /// or a folder is listed.
    pub total: usize,
}

impl Snapshot {
    /// How many tenths are done: often enough to look again at something that
    /// depends on it, and not with every file.
    pub fn tenths(&self) -> usize {
        (self.done * 10).checked_div(self.total).unwrap_or(0)
    }
}

#[derive(Default, Debug)]
struct Counts {
    done: AtomicUsize,
    total: AtomicUsize,
    indexing: AtomicBool,
    finished: AtomicBool,
}

/// The counter of one scan. Its clones count together.
#[derive(Clone, Default, Debug)]
pub struct Progress(Arc<Counts>);

impl Progress {
    /// There are `steps` more to do than was known.
    pub fn expect(&self, steps: usize) {
        self.0.total.fetch_add(steps, Ordering::Relaxed);
    }

    /// One of them is done.
    pub fn step(&self) {
        self.0.done.fetch_add(1, Ordering::Relaxed);
    }

    /// Exactly `steps` are left, whatever was expected.
    pub fn expect_only(&self, steps: usize) {
        let done = self.0.done.load(Ordering::Relaxed);
        self.0.total.store(done + steps, Ordering::Relaxed);
    }

    /// The library is there, and its texts come next.
    pub fn begin_indexing(&self) {
        self.0.total.store(0, Ordering::Relaxed);
        self.0.done.store(0, Ordering::Relaxed);
        self.0.indexing.store(true, Ordering::Relaxed);
    }

    /// Nothing more will be counted.
    pub fn finish(&self) {
        self.0.finished.store(true, Ordering::Relaxed);
    }

    /// How far it is, or `None` once it is over.
    pub fn now(&self) -> Option<Snapshot> {
        if self.0.finished.load(Ordering::Relaxed) {
            return None;
        }
        let total = self.0.total.load(Ordering::Relaxed);
        Some(Snapshot {
            stage: if self.0.indexing.load(Ordering::Relaxed) {
                Stage::Indexing
            } else {
                Stage::Reading
            },
            done: self.0.done.load(Ordering::Relaxed).min(total),
            total,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_is_counted_from_its_beginning_to_its_end() {
        let progress = Progress::default();
        let of_a_thread = progress.clone();
        let now = |stage, done, total| Some(Snapshot { stage, done, total });
        assert_eq!(progress.now(), now(Stage::Reading, 0, 0));

        of_a_thread.expect(4);
        of_a_thread.step();
        assert_eq!(progress.now(), now(Stage::Reading, 1, 4));

        // Fewer than was thought.
        progress.expect_only(1);
        progress.step();
        assert_eq!(progress.now(), now(Stage::Reading, 2, 2));

        progress.begin_indexing();
        assert_eq!(progress.now(), now(Stage::Indexing, 0, 0));
        progress.finish();
        assert_eq!(progress.now(), None);
    }

    #[test]
    fn nothing_known_is_no_tenths() {
        let at = |done, total| {
            Snapshot {
                stage: Stage::Indexing,
                done,
                total,
            }
            .tenths()
        };
        assert_eq!((at(0, 0), at(5, 30), at(30, 30)), (0, 1, 10));
    }
}
