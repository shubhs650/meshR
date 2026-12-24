//! crates: fault step_file
//! build: release
//! Reads STEP files and counts their entities: `step_count FILE...`
use std::time::Instant;

fn main() {
    let mut failed = 0;
    for path in std::env::args().skip(1) {
        let text = std::fs::read(&path).expect("the file can be read");
        let start = Instant::now();
        match step_file::File::read(&text) {
            Ok(file) => println!("{} {} {:.3} s", file.entities().len(), path, start.elapsed().as_secs_f64()),
            Err(fault) => {
                failed += 1;
                println!("refused {}: {}", path, fault);
            }
        }
    }
    std::process::exit(if failed > 0 { 1 } else { 0 });
}
