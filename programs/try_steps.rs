//! crates: fault arena geom_api geom_shape geom_model step_file geom_source virtual_topo prep model_samples
//! build: release
//! Does every step of `prep` with a STEP file, each from the start, with limits that follow the model's size: `try_steps FILE`. It says what
//! each one did and what it couldn't do, and stops with a panic where a model says something wrong of itself.

use std::time::Instant;

use fault::Fault;
use geom_api::Geometry;
use geom_api::vector::distance;
use prep::{Kind, Limits, Work, diagnose};

type Step<'a> = (&'a str, &'a dyn Fn(&mut Work) -> Vec<Fault>);

fn faults<T>(failed: Vec<(T, Fault)>) -> Vec<Fault> {
    failed.into_iter().map(|(_, fault)| fault).collect()
}

fn main() {
    let path = std::env::args().nth(1).expect("a STEP file");
    let name = path.rsplit('/').next().unwrap_or(&path);
    let text = std::fs::read(&path).expect("the file can be read");
    let import = match geom_source::read_open(&text, None, 0.0) {
        Ok(import) => import,
        Err(fault) => {
            println!("{}: refused: {}", name, fault);
            return;
        }
    };
    let [low, high] = import.model.bounds();
    let size = distance(low, high);
    let work = Work::new(import.model, import.open);
    model_samples::fits("as read", work.model());
    let start = Instant::now();
    let mut found: Vec<(&str, usize)> = Vec::new();
    for finding in diagnose(work.model(), import.metres, work.open(), Limits::for_size(size / 20.0, 1e-7 * size)) {
        match found.iter_mut().find(|known| known.0 == finding.fault.reason.0) {
            Some(known) => known.1 += 1,
            None => found.push((finding.fault.reason.0, 1)),
        }
    }
    println!("{}: size {:.3}, diagnosed in {:.2} s: {:?}", name, size, start.elapsed().as_secs_f64(), found);
    let steps: [Step; 9] = [
        ("sew", &|work| work.sew(1e-6 * size).err().into_iter().collect()),
        ("holes", &|work| faults(work.remove_features(Kind::Hole, size / 5.0))),
        ("bosses", &|work| faults(work.remove_features(Kind::Boss, size / 5.0))),
        ("fillets", &|work| faults(work.remove_fillets(size / 20.0))),
        ("chamfers", &|work| faults(work.remove_chamfers(size / 20.0))),
        ("same faces", &|work| faults(work.merge_same_faces(1e-6 * size))),
        ("smooth edges", &|work| faults(work.merge_smooth_edges(1.0))),
        ("short edges", &|work| faults(work.remove_short_edges(size / 400.0))),
        ("slivers", &|work| faults(work.remove_slivers(size / 400.0))),
    ];
    for (step, act) in steps {
        let mut work = work.clone();
        let start = Instant::now();
        let failed = act(&mut work);
        let seconds = start.elapsed().as_secs_f64();
        model_samples::fits(step, work.model());
        let change = work.changes().last().map_or(String::from("nothing to do"), |change| change.to_string());
        println!("  {}: {:.2} s, {} failed; {}", step, seconds, failed.len(), change);
        for fault in failed.iter().take(4) {
            println!("    {}", fault);
        }
    }
}
