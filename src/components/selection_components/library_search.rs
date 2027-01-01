//! Searching the library while somebody types, without the window waiting.
//!
//! Every letter starts a search on threads of its own and gives up the one
//! before it. So what is listed can belong to an earlier query for a moment.
//! Whoever acts on the list by the keyboard asks [`LibrarySearch::is_settled`]
//! first, see [`ResultPicker::take_typed`](super::search_ui::ResultPicker::take_typed).

use crate::logic::contexts::use_library_progress;
use crate::logic::parallel::in_background;
use crate::logic::search::{SearchResult, search_while};
use crate::logic::sourcefiles::SourceFile;
use dioxus::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many hits are listed at first, and how many more each time more are
/// asked for. A single letter is in every name of the library, and thousands of
/// hits take longer to draw than to find.
pub(crate) const HITS_AT_A_TIME: usize = 50;

/// What is typed, what it finds, and which hit the keyboard is on, so that
/// Enter takes one without a click.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct LibrarySearch {
    pub(crate) query: Signal<String>,

    /// Everything that was found, of which [`shown`](Self::shown) are listed.
    pub(crate) results: Signal<Vec<SearchResult>>,

    /// The query the results are for.
    answered: Signal<String>,

    pub(crate) shown: Signal<usize>,

    /// Whether what is found is shown, which it is until somebody clicks
    /// beside it, and again when the search changes.
    pub(crate) open: Signal<bool>,

    pub(crate) active: Signal<usize>,

    /// The hit that is to be taken as soon as the search for what was typed is
    /// through.
    pub(crate) wanted: Signal<Option<usize>>,
}

impl LibrarySearch {
    /// Whether the results are those for what is in the field.
    pub(crate) fn is_settled(&self) -> bool {
        *self.query.read() == *self.answered.read()
    }
}

/// Searches the library whenever the query changes.
pub(crate) fn use_library_search(source_files: Signal<Vec<SourceFile>>) -> LibrarySearch {
    let mut search = LibrarySearch {
        query: use_signal(String::new),
        results: use_signal(Vec::new),
        answered: use_signal(String::new),
        shown: use_signal(|| HITS_AT_A_TIME),
        open: use_signal(|| false),
        active: use_signal(|| 0),
        wanted: use_signal(|| None),
    };
    // Whether the search that is running is still of use to anybody.
    let mut running: Signal<Arc<AtomicBool>> = use_signal(Default::default);

    // The library as the threads can have it, copied once and not per letter.
    let library: Memo<Arc<Vec<SourceFile>>> = use_memo(move || Arc::new(source_files()));

    // While the texts are still being read, a search finds only some of them,
    // so it is made again as more are there.
    let progress = use_library_progress();
    let read_so_far = use_memo(move || progress().map(|now| (now.stage, now.tenths())));

    use_effect(move || {
        let query = search.query.read();
        // A changed query is a different list, so the keyboard starts at its
        // best hit again — which is what lets a search just typed be taken with
        // Enter alone.
        search.active.set(0);
        search.shown.set(HITS_AT_A_TIME);
        search.open.set(!query.is_empty());
    });

    use_effect(move || {
        let query = search.query.read().clone();
        let library = library();
        let _ = read_so_far();

        running.peek().store(false, Ordering::Relaxed);
        if query.trim().is_empty() {
            search.results.set(Vec::new());
            search.answered.set(query);
            return;
        }
        let wanted = Arc::new(AtomicBool::new(true));
        running.set(wanted.clone());

        spawn(async move {
            let asked = (query.clone(), wanted.clone());
            let found = in_background(move || {
                let (query, wanted) = asked;
                search_while(&library, &query, || wanted.load(Ordering::Relaxed))
            })
            .await;
            if !wanted.load(Ordering::Relaxed) {
                return;
            }
            let found = found.flatten().unwrap_or_else(|| {
                log::error!("the search was not completed");
                Vec::new()
            });

            // The same query may find more than before, and the keyboard is to
            // stay on the hit it was moved to.
            let active = *search.active.peek();
            if active > 0 && *search.answered.peek() == query {
                let on =
                    (search.results.peek().get(active)).map(|hit| hit.source_file.path.clone());
                if let Some(now) = on.and_then(|path| position_of(&found, &path)) {
                    search.active.set(now);
                    if *search.shown.peek() <= now {
                        search.shown.set(now + 1);
                    }
                }
            }
            if *search.results.peek() != found {
                search.results.set(found);
            }
            search.answered.set(query);
        });
    });

    // With the page goes whoever waits.
    use_drop(move || running.peek().store(false, Ordering::Relaxed));

    search
}

fn position_of(results: &[SearchResult], path: &PathBuf) -> Option<usize> {
    results.iter().position(|hit| hit.source_file.path == *path)
}
