//! Spreading per-file work over the machine's cores.
//!
//! Reading a library is not one long computation but a few thousand
//! independent ones — hashing a file, parsing a PDF — and every one of them
//! spends most of its time waiting for the disk. Done one after the other that
//! is a visible pause at startup and whenever a repository changes; done a
//! handful at a time it is not.
//!
//! Only the native builds have threads at all: the web build runs on the
//! browser's single thread, and its libraries are already in memory rather
//! than on a disk to wait for.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The most threads a scan is spread over.
///
/// The work is dominated by waiting for the disk, so a few more threads than
/// cores would still help on an SSD — but on a spinning disk or a network
/// share they turn one sequential read into many competing seeks, which is
/// slower than not parallelising at all. This is the point where the two
/// cases are both served well enough.
const MAX_WORKERS: usize = 8;

/// Applies `work` to every item, several items at a time, and returns the
/// results in the order the items came in.
///
/// Work is handed out one item at a time rather than in equal blocks, because
/// the items are not equally expensive: one 200-page PDF among two thousand
/// songs would otherwise decide how long the whole scan takes.
///
/// A panic in `work` is passed on to the caller rather than swallowed — a
/// half-filled result would be indistinguishable from files that legitimately
/// have nothing to contribute.
pub fn map_parallel<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    map_parallel_within(items, MAX_WORKERS, work)
}

/// [`map_parallel`], but over at most `max_workers` threads.
///
/// Not every job should be allowed to take the whole machine. Work that runs
/// while the user is doing something else — scaling a library of photographs
/// down to list thumbnails, say — has to leave a core for the window to be
/// drawn on, or the program stops responding for as long as it lasts, which is
/// worse than the work taking longer.
pub fn map_parallel_within<T, R, F>(items: &[T], max_workers: usize, work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let workers = worker_count(items.len()).min(max_workers.max(1));
    if workers <= 1 {
        return items.iter().map(work).collect();
    }

    let next = AtomicUsize::new(0);
    let next = &next;
    let work = &work;

    let mut produced: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    let mut done: Vec<(usize, R)> = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else {
                            return done;
                        };
                        done.push((index, work(item)));
                    }
                })
            })
            .collect();

        let mut produced: Vec<(usize, R)> = Vec::with_capacity(items.len());
        for handle in handles {
            match handle.join() {
                Ok(done) => produced.extend(done),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        produced
    });

    produced.sort_by_key(|(index, _)| *index);
    produced.into_iter().map(|(_, value)| value).collect()
}

/// [`map_parallel`] for work that goes on while the window is in use: one core
/// is left for the window to be drawn and to answer on. With all of them taken
/// a computer with two or four stutters, even though nothing waits for the
/// work.
pub fn map_beside_the_window<T, R, F>(items: &[T], work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    map_parallel_within(items, cores.saturating_sub(1).clamp(1, MAX_WORKERS), work)
}

/// Does `work` on a thread of its own, so that the window goes on being drawn
/// and answers clicks in the meantime. `None` if the work panicked.
///
/// In the browser, which has no threads, it is done here and now.
pub async fn in_background<R: Send + 'static>(
    work: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
    #[cfg(target_arch = "wasm32")]
    return Some(work());

    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tell, told) = futures_channel::oneshot::channel();
        std::thread::Builder::new()
            .name("cantara-background".to_string())
            .spawn(move || {
                let _ = tell.send(work());
            })
            .ok()?;
        told.await.ok()
    }
}

/// How many threads to spread `items` over.
fn worker_count(items: usize) -> usize {
    if items <= 1 {
        return 1;
    }
    let cores = std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1);
    cores.clamp(1, MAX_WORKERS).min(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The results must line up with the items they came from, whichever
    /// thread happened to produce them first.
    #[test]
    fn results_keep_the_order_of_the_items() {
        let items: Vec<usize> = (0..1000).collect();

        let doubled = map_parallel(&items, |item| item * 2);

        assert_eq!(
            doubled,
            items.iter().map(|item| item * 2).collect::<Vec<_>>()
        );
    }

    /// Every item is handled exactly once — no item is claimed by two threads
    /// and none is left behind.
    #[test]
    fn every_item_is_handled_once() {
        let items: Vec<usize> = (0..1000).collect();
        let seen = AtomicUsize::new(0);

        map_parallel(&items, |_| {
            seen.fetch_add(1, Ordering::Relaxed);
        });

        assert_eq!(seen.load(Ordering::Relaxed), items.len());
    }

    /// Work that runs beside the user has to leave the machine something to
    /// draw the window with.
    #[test]
    fn a_capped_run_leaves_cores_free() {
        let items: Vec<usize> = (0..500).collect();

        let doubled = map_parallel_within(&items, 2, |item| item * 2);

        assert_eq!(
            doubled,
            items.iter().map(|item| item * 2).collect::<Vec<_>>()
        );
    }

    /// The degenerate cases must not need a thread at all.
    #[test]
    fn a_short_list_is_handled_without_threads() {
        assert_eq!(worker_count(0), 1);
        assert_eq!(worker_count(1), 1);
        assert!(worker_count(1000) <= MAX_WORKERS);

        assert!(map_parallel::<usize, usize, _>(&[], |item| *item).is_empty());
        assert_eq!(map_parallel(&[7], |item| item * 2), vec![14]);
    }
}
