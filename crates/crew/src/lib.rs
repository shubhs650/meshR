//! Work that several threads share. What comes out never depends on how many there are, or on which one was faster. `docs/algorithms/threads.md` has the method.

mod watch;

pub use watch::{Limits, Over, begin, finish, free, used, watched};

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// How many more threads may begin to help. Only time depends on it, so one number for the whole program does no harm, and tasks that share their own work out don't start too many.
static FREE: AtomicUsize = AtomicUsize::new(0);

/// Lets this many threads work at once, the calling one included. Without that call it is one. Not to be called while others work.
pub fn use_threads(threads: usize) {
    FREE.store(threads.max(1) - 1, Ordering::SeqCst);
}

/// How many processors the machine has for this program
pub fn processors() -> usize {
    thread::available_parallelism().map_or(1, NonZeroUsize::get)
}

/// Takes up to `most` of the free threads.
fn hire(most: usize) -> usize {
    let mut free = FREE.load(Ordering::SeqCst);
    loop {
        let taken = free.min(most);
        if taken == 0 {
            return 0;
        }
        match FREE.compare_exchange(free, free - taken, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return taken,
            Err(now) => free = now,
        }
    }
}

/// The results of `work` for 0 up to `count`, in that order. A thread that is done takes the next number, so long tasks don't hold up the others.
pub fn map<T: Send>(count: usize, work: &(dyn Fn(usize) -> T + Sync)) -> Vec<T> {
    let helpers = if count < 2 { 0 } else { hire(count - 1) };
    if helpers == 0 {
        return (0..count).map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let take = || {
        let mut done: Vec<(usize, T)> = Vec::new();
        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            if number >= count {
                return done;
            }
            done.push((number, work(number)));
        }
    };
    let mut all: Vec<Option<T>> = (0..count).map(|_| None).collect();
    thread::scope(|scope| {
        let others: Vec<_> = (0..helpers).map(|_| scope.spawn(&take)).collect();
        let mut put = |done: Vec<(usize, T)>| done.into_iter().for_each(|(number, result)| all[number] = Some(result));
        put(take());
        for other in others {
            let Ok(done) = other.join() else { unreachable!() };
            put(done);
            FREE.fetch_add(1, Ordering::SeqCst);
        }
    });
    all.into_iter().map(|result| result.expect("every number was taken")).collect()
}

/// The same for work that may fail. The failure with the least number counts, as if all had been done one after the other.
pub fn try_map<T: Send, E: Send>(count: usize, work: &(dyn Fn(usize) -> Result<T, E> + Sync)) -> Result<Vec<T>, E> {
    // Nobody begins with what comes after a failure.
    let failed = AtomicUsize::new(count);
    let all = map(count, &|number| {
        if number > failed.load(Ordering::Relaxed) {
            return None;
        }
        let result = work(number);
        if result.is_err() {
            failed.fetch_min(number, Ordering::Relaxed);
        }
        Some(result)
    });
    all.into_iter().map_while(|result| result).collect()
}
