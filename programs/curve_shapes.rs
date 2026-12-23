//! crates: exact fault geom_api geom_analytic mesh_core skin survey mesh_tet optimise high_order fit pipeline samples io tet_rules meshcheck
//! build: release
//! Meshes the sample shapes with second-order tetrahedra and checks the files: `curve_shapes SIZE TURN [NAME...]`.
use std::time::Instant;

use geom_analytic::Place;
use pipeline::{Order, Request, mesh_solids};
use samples::shapes;
use survey::Wishes;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [size, turn] = [1, 2].map(|k| args[k].parse::<f64>().unwrap());
    for sample in shapes(Place::HOME) {
        if args.len() > 3 && !args[3..].iter().any(|name| name == sample.name) {
            continue;
        }
        let request = Request { wishes: Wishes { turn, ..Wishes::new(size) }, order: Order::Second, ..Request::new(size) };
        let made = match mesh_solids(&sample.model, &request) {
            Ok(made) => made,
            Err(fault) => { println!("{}: refused, {}", sample.name, fault); continue }
        };
        let clock = Instant::now();
        let text = io::native(&made.mesh);
        let found = meshcheck::check(text.as_bytes());
        let time = clock.elapsed().as_secs_f64();
        let verdict = match &found {
            Ok(accepted) => {
                let body = &accepted.measures[0];
                let off = (body.of_mesh - body.of_geometry) / body.of_geometry;
                let worst = accepted.measures.iter().map(|m| (m.of_mesh - m.of_geometry).abs() / m.allowance).fold(0.0, f64::max);
                format!("accepted, volume {:+.1e} off, at most {:.2} of what is allowed", off, worst)
            }
            Err(found) => format!("REFUSED {} times: {}", found.count, found.first[0]),
        };
        println!("{}: {} tets, {:?}, {}, {:?}, check {:.3}", sample.name, made.mesh.element_count(), made.curved.unwrap(), verdict,
            made.steps.iter().map(|(name, time)| format!("{} {:.3}", name, time)).collect::<Vec<_>>().join(" "), time);
    }
}
