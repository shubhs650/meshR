//! crates: cli
//! build: release
//! The command line. `crates/cli` has all of it, so that it is proved memory-safe like the rest of the engine.

fn main() -> std::process::ExitCode {
    cli::meshr(std::env::args().skip(1).collect())
}
