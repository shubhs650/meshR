//! crates: arena exact geom_api geom_shape geom_model geom_source size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline io fault tet_rules meshcheck checked
//! build: release
//! Meshes the solids of a STEP file and writes them for solvers: `mesh_step FILE SIZE SMALLEST TURN ORDER OUTPUT`. SIZE and SMALLEST are
//! lengths in the file's unit, or parts of the diagonal of the model's box, such as `1/20`. ORDER is 1 or 2. It writes OUTPUT.mesh, OUTPUT.inp and
//! OUTPUT.vtk, or nothing for `-`. The checker reads the mesh before anything is written. The line it prints says what came of it.
use std::process::ExitCode;
use std::time::Instant;

use arena::Id;
use fault::Subject;
use geom_api::Geometry;
use geom_api::vector::distance;
use checked::{Trouble, mesh_checked};
use pipeline::{Order, Request};
use survey::Wishes;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let [_, file, size, smallest, turn, order, output] = &args[..] else {
        eprintln!("usage: mesh_step FILE SIZE SMALLEST TURN ORDER OUTPUT");
        return ExitCode::from(2);
    };
    let name = file.rsplit('/').next().unwrap_or(file);
    let text = match std::fs::read(file) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{}: {}", file, error);
            return ExitCode::from(2);
        }
    };
    let start = Instant::now();
    let refused = |step: &str, fault: fault::Fault| {
        println!("refused {} by {} after {:.2} s: {}", name, step, start.elapsed().as_secs_f64(), fault);
        ExitCode::from(1)
    };
    let import = match geom_source::read(&text) {
        Ok(import) => import,
        Err(fault) => return refused("import", fault),
    };
    let [low, high] = import.model.bounds();
    let [size, smallest] = [size, smallest].map(|size| match size.strip_prefix("1/") {
        Some(part) => distance(low, high) / part.parse::<f64>().expect("a size is a length or a part"),
        None => size.parse().expect("a size is a length or a part"),
    });
    let mut wishes = Wishes::new(size);
    wishes.smallest = smallest;
    wishes.turn = turn.parse::<f64>().expect("TURN is a number");
    let order = if order == "2" { Order::Second } else { Order::First };
    let checked = match mesh_checked(&import.model, &Request { order, limit: 5_000_000, ..Request::with(wishes) }) {
        Ok(checked) => checked,
        Err(Trouble::Refused(found)) => {
            println!("CHECK refused {} after {:.2} s: {}", name, start.elapsed().as_secs_f64(), Trouble::Refused(found));
            return ExitCode::from(3);
        }
        Err(Trouble::Fault(mut fault)) => {
            // The name in the file, by which a user finds it
            let topology = import.model.topology();
            let name = match fault.subject {
                Subject::Face(face) => topology.faces.get(Id::new(face as usize)).map(|face| &face.name),
                Subject::Edge(edge) => topology.edges.get(Id::new(edge as usize)).map(|edge| &edge.name),
                Subject::Body(body) => topology.bodies.get(Id::new(body as usize)).map(|body| &body.name),
                _ => None,
            };
            if let Some(name) = name {
                fault.detail = format!("{}: {}", name, fault.detail);
            }
            return refused("mesh", fault);
        }
    };
    let made = &checked.made;
    let steps: Vec<String> = made.steps.iter().map(|(name, time)| format!("{} {:.2}", name, time)).collect();
    let given = made.curved.as_ref().filter(|curved| !curved.given.is_empty()).map_or(String::new(), |curved| {
        let furthest = curved.given.iter().map(|given| given.distance).fold(0.0, f64::max);
        format!("; {} middle nodes up to {:.1e} off the surface, so that nothing folds, in {} rounds", curved.given.len(), furthest, checked.rounds)
    });
    // In cubic millimetres, for whoever compares it with other programs
    let volume: f64 = import.model.topology().bodies.ids().map(|body| import.model.volume(body).value).sum();
    let millimetres = import.metres * 1000.0;
    println!(
        "meshed {}: volume {:?} mm3, {} elements, {:.2} of the estimate, furthest node {:.1e} of size {:.3}, {:.2} s: {}{}",
        name, volume * millimetres * millimetres * millimetres, made.mesh.element_count(), made.mesh.element_count() as f64 / made.estimate,
        made.furthest.map_or(0.0, |furthest| furthest.distance), size, start.elapsed().as_secs_f64(), steps.join(", "), given,
    );
    if output != "-" {
        let input = match io::abaqus(&made.mesh) {
            Ok(input) => input,
            Err(fault) => return refused("writing", fault),
        };
        for (kind, text) in [("mesh", checked.text.clone()), ("inp", input), ("vtk", io::vtk(&made.mesh))] {
            std::fs::write(format!("{}.{}", output, kind), text).expect("OUTPUT can be written");
        }
    }
    ExitCode::SUCCESS
}
