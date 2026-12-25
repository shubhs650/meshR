//! crates: fault geom_api facets mesh_core skin mesh_tet optimise fit io meshcheck
//! build: release
//! Fills a closed surface of triangles from an STL file with tetrahedra: `fill_facets FILE [OUTPUT]`. The last line says what came of it, for
//! `tests/outside/facet_files.py`. The mesh goes to OUTPUT in the native format. With `skin` for OUTPUT, it stops once the tetrahedra have all triangles.
use std::time::Instant;

use facets::{Facets, read_stl};
use geom_api::Geometry;
use geom_api::vector::{cross, distance, dot, length, sub};
use mesh_tet::{EDGES, Options, Recovery, Tets};

/// How fast elements may grow away from the surface
const GROWTH: f64 = 0.3;

fn smallest_angle(tets: &Tets, tet: u32) -> f64 {
    let corners = tets.corners(tet).map(|node| { let p = tets.node(node); [p.x() as f64, p.y() as f64, p.z() as f64] });
    let angles = EDGES.map(|[a, b, c, d]| {
        let edge = sub(corners[b], corners[a]);
        let (u, v) = (cross(edge, sub(corners[c], corners[a])), cross(edge, sub(corners[d], corners[a])));
        length(cross(u, v)).atan2(dot(u, v)).to_degrees()
    });
    angles.iter().fold(180.0, |least, &angle| angle.min(least))
}

struct Clock(Instant, Vec<String>);

impl Clock {
    fn lap(&mut self, name: &str) {
        self.1.push(format!("{} {:.2}", name, self.0.elapsed().as_secs_f64()));
        self.0 = Instant::now();
    }
}

fn run(path: &str, output: Option<&String>, clock: &mut Clock) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("no-file: {}", error))?;
    let told = |fault: fault::Fault| fault.to_string();
    let (points, triangles) = read_stl(&bytes).map_err(told)?;
    let model = Facets::new(points, triangles).map_err(told)?;
    clock.lap("read");
    let [low, high] = model.bounds();
    let sizes = model.sizes(GROWTH, 0.2 * distance(low, high));
    let skin = model.skin().map_err(told)?;
    clock.lap("sizes");
    if output.is_some_and(|output| output == "skin") {
        let volume = mesh_tet::fill_skin(&model, skin).map_err(told)?;
        clock.lap("skin");
        let Recovery { missing_edges, missing_triangles, splits, inner } = volume.recovery;
        return Ok(format!(
            "{} triangles, {} tets; missing were {} edges and {} triangles; {} nodes added on the surface and {} beside it, smallest angle 0",
            model.triangles().len(), volume.tets.count(), missing_edges, missing_triangles, splits, inner
        ));
    }
    let mut volume = mesh_tet::fill(&model, skin, &sizes, Options::default()).map_err(told)?;
    clock.lap("fill");
    optimise::optimise(&mut volume, optimise::Goals::default());
    clock.lap("optimise");
    let mesh = volume.into_mesh(&model).map_err(told)?;
    fit::check(&model, &mesh, 1e-9 * distance(low, high) + 2.0 * mesh.frame.step(), &[]).map_err(told)?;
    let text = io::native(&mesh);
    clock.lap("write");
    if let Some(output) = output {
        std::fs::write(output, &text).map_err(|error| format!("no-file: {}", error))?;
    }
    meshcheck::check(text.as_bytes()).map_err(|found| format!("NOT ACCEPTED: {}", found.first[0]))?;
    clock.lap("check");
    let (mut least, mut poor) = (180.0f64, 0usize);
    for tet in volume.tets.all() {
        let angle = smallest_angle(&volume.tets, tet);
        least = least.min(angle);
        poor += usize::from(angle < 10.0);
    }
    Ok(format!(
        "{} triangles, {} tets, {} nodes added on the surface and {} beside it, smallest angle {:.3}, {} below 10 degrees",
        model.triangles().len(), volume.tets.count(), volume.recovery.splits, volume.recovery.inner, least, poor
    ))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut clock = Clock(Instant::now(), Vec::new());
    let (word, text) = match run(&args[1], args.get(2), &mut clock) {
        Ok(text) => ("meshed", text),
        Err(text) => ("refused", text.replace('\n', " ")),
    };
    println!("{}: {}; seconds: {}", word, text, clock.1.join(", "));
}
