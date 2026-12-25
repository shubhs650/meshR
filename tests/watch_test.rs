//! crates: crew
//! build: release
//! Limits for time and memory: which runs end, and what they were at.
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

use crew::{Limits, Over, begin, finish, free, used, watched};

/// A run that is over goes on until its program ends, and this one has more to do.
static IS_ENOUGH: AtomicBool = AtomicBool::new(false);
static IS_WRITTEN: AtomicBool = AtomicBool::new(false);

fn wait(seconds: f64) {
    sleep(Duration::from_secs_f64(seconds));
}

/// Takes that many MB, and touches all of it
fn take(megabytes: usize) -> usize {
    let mut all: Vec<Vec<u8>> = Vec::new();
    while all.len() < megabytes && !IS_ENOUGH.load(Ordering::SeqCst) {
        all.push(vec![1; 1 << 20]);
        if all.len() % 10 == 0 {
            wait(0.002);
        }
    }
    all.iter().map(|part| part[part.len() / 2] as usize).sum()
}

fn main() {
    let before = used().unwrap();
    assert!(before > 0.1 && before < 100.0 && free().unwrap() > 300.0, "{} MB used, and {:?} free", before, free());
    let time = Limits { seconds: Some(0.3), megabytes: None };
    let memory = Limits { seconds: None, megabytes: Some(before + 200.0) };

    assert_eq!(watched(Limits::default(), || { wait(0.1); 7 }), Ok(7));
    assert_eq!(watched(Limits { seconds: Some(60.0), ..memory }, || take(50)), Ok(50));
    assert_eq!(watched(time, || { begin("the first part"); wait(0.1); begin("the second part"); wait(0.7); 1 }), Err(Over::Time(0.3, "the second part")));
    wait(0.7);
    // What has begun to write is left alone.
    assert_eq!(watched(time, || { finish(); wait(0.6); 2 }), Ok(2));
    assert_eq!(watched(memory, || { begin("a list"); take(2000) }), Err(Over::Memory(before + 200.0, "a list")));
    let now = used().unwrap();
    IS_ENOUGH.store(true, Ordering::SeqCst);
    assert!(now > before + 200.0 && now < before + 600.0, "{} MB used, from {}", now, before);
    wait(0.3);
    // One that would like to write after its time doesn't get to it.
    let late = watched(time, || {
        begin("work");
        wait(0.6);
        finish();
        IS_WRITTEN.store(true, Ordering::SeqCst);
        3
    });
    assert_eq!(late, Err(Over::Time(0.3, "work")));
    wait(0.6);
    assert!(!IS_WRITTEN.load(Ordering::SeqCst), "a run that was over wrote something");
    println!("watch: ok, 3 runs of 6 were ended, one at {:.0} MB with {:.0} allowed", now, before + 200.0);
}
