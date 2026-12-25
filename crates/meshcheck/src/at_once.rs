//! Shares out checks that don't depend on each other among threads. The checker uses nothing of the engine but `exact`, so it has its own.

use std::num::NonZeroUsize;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// How many threads may work. 0 stands for as many as there are processors.
static THREADS: AtomicUsize = AtomicUsize::new(0);

/// Only time depends on it.
pub fn use_threads(threads: usize) {
    THREADS.store(threads, Ordering::SeqCst);
}

fn threads() -> usize {
    match THREADS.load(Ordering::SeqCst) {
        0 => thread::available_parallelism().map_or(1, NonZeroUsize::get),
        threads => threads,
    }
}

/// So many elements are one part. Parts don't depend on how many threads there are.
const PART: usize = 1024;

/// What `work` gives for each part of the numbers below `count`, in their order
pub(crate) fn in_parts<T: Send>(count: usize, work: &(dyn Fn(Range<usize>) -> T + Sync)) -> Vec<T> {
    let parts = count.div_ceil(PART);
    let part = |number: usize| work(number * PART..((number + 1) * PART).min(count));
    let helpers = threads().min(parts).max(1) - 1;
    if helpers == 0 {
        return (0..parts).map(part).collect();
    }
    let next = AtomicUsize::new(0);
    let take = || {
        let mut done: Vec<(usize, T)> = Vec::new();
        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            if number >= parts {
                return done;
            }
            done.push((number, part(number)));
        }
    };
    let mut all: Vec<(usize, T)> = thread::scope(|scope| {
        let others: Vec<_> = (0..helpers).map(|_| scope.spawn(&take)).collect();
        let mut all = take();
        for other in others {
            let Ok(done) = other.join() else { unreachable!() };
            all.extend(done);
        }
        all
    });
    all.sort_unstable_by_key(|one| one.0);
    all.into_iter().map(|one| one.1).collect()
}
