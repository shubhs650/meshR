//! crates: crew
//! build: release
//! The same results with any number of threads

use crew::{map, processors, try_map, use_threads};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Work that takes longer for some numbers than for others
fn spin(number: usize) -> u64 {
    let mut x = number as u64 + 1;
    for _ in 0..(number * 7919) % 5000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    }
    x
}

fn main() {
    for threads in [0, 1, 2, 3, 8, 40] {
        use_threads(threads);
        for count in [0, 1, 2, 3, 7, 1000] {
            let wanted: Vec<u64> = (0..count).map(spin).collect();
            assert_eq!(map(count, &spin), wanted, "{} tasks on {} threads", count, threads);
            assert_eq!(try_map(count, &|number| Ok::<u64, usize>(spin(number))), Ok(wanted.clone()));
            // The first failure counts, whichever thread finds one first.
            for first in [0, 1, 5, 400] {
                let found = try_map(count, &|number| {
                    let result = spin(number);
                    if number >= first && number % 5 == first % 5 { Err(number) } else { Ok(result) }
                });
                assert_eq!(found, if first < count { Err(first) } else { Ok(wanted.clone()) }, "{} tasks on {} threads, and {} fails", count, threads, first);
            }
        }
        // Tasks that share out their own work never have more threads than allowed, and those are free again afterwards.
        let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let inner = |number: usize| {
            most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            let result = spin(number);
            now.fetch_sub(1, Ordering::SeqCst);
            result
        };
        for _ in 0..20 {
            let sums = map(6, &|k| map(50, &|number| inner(50 * k + number)).into_iter().fold(0, u64::wrapping_add));
            let wanted: Vec<u64> = (0..6).map(|k| (0..50).map(|number| spin(50 * k + number)).fold(0, u64::wrapping_add)).collect();
            assert_eq!(sums, wanted, "tasks in tasks on {} threads", threads);
        }
        let most = most.load(Ordering::SeqCst);
        assert!(most <= threads.max(1), "{} at once on {} threads", most, threads);
        // Each of these waits for the others, so they only end if all of them are at work at once.
        let begun = AtomicUsize::new(0);
        map(threads.max(1), &|_| {
            begun.fetch_add(1, Ordering::SeqCst);
            let start = Instant::now();
            while begun.load(Ordering::SeqCst) < threads.max(1) {
                assert!(start.elapsed().as_secs() < 60, "only {} at once on {} threads", begun.load(Ordering::SeqCst), threads);
                sleep(Duration::from_millis(1));
            }
        });
    }
    assert!(processors() >= 1);
    println!("crew: ok, {} processors here", processors());
}
