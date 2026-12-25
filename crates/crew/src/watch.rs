//! Limits for the time and the memory of a run. They end it, and never change what comes out of one that isn't ended.

use std::fs;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// What the run is at
struct State {
    /// None is the start. The prover can't take a text in a static's first value.
    stage: Option<&'static str>,
    /// Set once nothing may end it any more, such as while files are written
    is_past: bool,
    is_over: bool,
}

/// There is one run in a program.
static STATE: Mutex<State> = Mutex::new(State { stage: None, is_past: false, is_over: false });

/// How long to wait between two looks. New memory comes at less than 2 GB in a second, so what goes unnoticed is some 40 MB.
const PAUSE: Duration = Duration::from_millis(20);
/// Work that nests deep has as much room as on the main thread.
const STACK: usize = 8 << 20;

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Says what comes now, for a run that is ended there.
pub fn begin(stage: &'static str) {
    state().stage = Some(stage);
}

/// From here on, the run comes to its own end. If it is over already, this never returns.
pub fn finish() {
    let mut now = state();
    now.is_past = true;
    let is_over = now.is_over;
    drop(now);
    while is_over {
        thread::sleep(PAUSE);
    }
}

/// What a run may take at most
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    pub seconds: Option<f64>,
    pub megabytes: Option<f64>,
}

/// Why a run was ended
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    /// The time that it had, and what it was at
    Time(f64, &'static str),
    /// The memory in MB that it had
    Memory(f64, &'static str),
}

/// Does the work on another thread and waits for it, but no longer than the limits allow. After `Err`, the work still goes on, and the caller has to end the program.
pub fn watched<T: Send + 'static>(limits: Limits, work: impl FnOnce() -> T + Send + 'static) -> Result<T, Over> {
    if limits.seconds.is_none() && limits.megabytes.is_none() {
        return Ok(work());
    }
    *state() = State { stage: None, is_past: false, is_over: false };
    let start = Instant::now();
    let (sender, receiver) = mpsc::channel();
    let started = thread::Builder::new().stack_size(STACK).spawn(move || {
        // Nobody listens any more if the run is over.
        let _ = sender.send(work());
    });
    started.expect("a thread can start");
    loop {
        match receiver.recv_timeout(PAUSE) {
            Ok(result) => return Ok(result),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => unreachable!("a panic ends the program"),
        }
        let mut now = state();
        if now.is_past {
            continue;
        }
        let stage = now.stage.unwrap_or("the start");
        let over = match limits {
            Limits { seconds: Some(most), .. } if start.elapsed().as_secs_f64() > most => Over::Time(most, stage),
            Limits { megabytes: Some(most), .. } if used().is_some_and(|used| used > most) => Over::Memory(most, stage),
            _ => continue,
        };
        now.is_over = true;
        return Err(over);
    }
}

/// How many MB this program has in memory
pub fn used() -> Option<f64> {
    field("/proc/self/status", "VmRSS:")
}

/// How many MB the machine can still give, also inside of a container with a limit of its own
pub fn free() -> Option<f64> {
    let all = field("/proc/meminfo", "MemAvailable:")?;
    let number = |path: &str| fs::read_to_string(path).ok()?.trim().parse::<f64>().ok().map(|bytes| bytes / 1048576.0);
    let own = number("/sys/fs/cgroup/memory.max").zip(number("/sys/fs/cgroup/memory.current")).map(|(most, now)| most - now);
    Some(own.map_or(all, |own| all.min(own.max(0.0))))
}

/// A line of kB in a file of the system, in MB
fn field(path: &str, name: &str) -> Option<f64> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().find(|line| line.starts_with(name))?;
    line.split_whitespace().nth(1)?.parse::<f64>().ok().map(|kilobytes| kilobytes / 1024.0)
}
