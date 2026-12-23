//! crates: exact fault geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise samples io meshcheck
//! build: release
//! Meshes every sample shape from its geometry to a checked file: `fill_shapes SIZE [NAME...]`. SIZE is the largest
//! size, and all other wishes have their defaults.
use std::time::Instant;

use geom_analytic::Place;
use geom_api::Geometry;
use mesh_core::Frame;
use mesh_tet::{EDGES, Options, Tets};
use samples::{Sample, shapes};
use skin::Skin;
use survey::{Wishes, survey};

fn smallest_angle(tets: &Tets, tet: u32) -> f64 {
    use geom_api::vector::{cross, dot, length, sub};
    let corners = tets.corners(tet).map(|node| { let p = tets.node(node); [p.x() as f64, p.y() as f64, p.z() as f64] });
    let angles = EDGES.map(|[a, b, c, d]| {
        let edge = sub(corners[b], corners[a]);
        let (u, v) = (cross(edge, sub(corners[c], corners[a])), cross(edge, sub(corners[d], corners[a])));
        length(cross(u, v)).atan2(dot(u, v)).to_degrees()
    });
    angles.iter().fold(180.0, |least, &angle| angle.min(least))
}

fn run(sample: &Sample, size: f64) -> Result<String, String> {
    let model = &sample.model;
    let [low, high] = model.bounds();
    let mut times = Vec::new();
    let mut clock = Instant::now();
    let mut lap = || { let time = clock.elapsed().as_secs_f64(); clock = Instant::now(); times.push(format!("{:.3}", time)) };
    let sizes = survey(model, &Wishes::new(size)).map_err(|fault| fault.to_string())?;
    lap();
    let mut skin = Skin::new(Frame::around(low, high).map_err(|fault| fault.to_string())?);
    mesh_line::mesh_edges(model, &sizes, &mut skin).map_err(|fault| fault.to_string())?;
    mesh_surface::mesh_faces(model, &sizes, &mut skin).map_err(|fault| fault.to_string())?;
    let triangles = skin.triangles.len();
    lap();
    let mut volume = mesh_tet::fill(model, skin, &sizes, Options::default()).map_err(|fault| fault.to_string())?;
    lap();
    optimise::optimise(&mut volume, optimise::Goals::default());
    lap();
    let mesh = volume.into_mesh(model).map_err(|fault| fault.to_string())?;
    let text = io::native(&mesh);
    lap();
    let found = meshcheck::check(text.as_bytes());
    lap();
    let mut rows = [0usize; 6];
    let mut least = 180.0f64;
    for tet in volume.tets.all() {
        let angle = smallest_angle(&volume.tets, tet);
        least = least.min(angle);
        rows[[1.0, 5.0, 10.0, 15.0, 20.0].iter().position(|&end| angle < end).unwrap_or(5)] += 1;
    }
    let verdict = match found { Ok(_) => String::from("accepted"), Err(found) => format!("REFUSED: {}", found.first[0]) };
    Ok(format!(
        "{} triangles on the skin, {} tets ({:.2} of the estimate), thinnest wall {}, {}, smallest angle {:.1}, below 1, 5, 10, 15, 20: {:?}, added {} on and {} beside the skin, seconds {}",
        triangles, volume.tets.count(), volume.tets.count() as f64 / sizes.estimate, sizes.thinnest.map_or(String::from("none"), |least| format!("{:.4}", least.thickness)), verdict, least, &rows[..5], volume.recovery.splits, volume.recovery.inner, times.join(" ")
    ))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let size: f64 = args[1].parse().unwrap();
    for sample in shapes(Place::HOME) {
        if args.len() > 2 && !args[2..].iter().any(|name| name == sample.name) {
            continue;
        }
        let text = run(&sample, size).unwrap_or_else(|fault| format!("refused, {}", fault));
        println!("{} at {}: {}", sample.name, size, text);
    }
}
