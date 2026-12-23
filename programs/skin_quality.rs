//! crates: arena fault geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface samples
//! Meshes the surface of a few shapes and prints how good the triangles are: `skin_quality SIZE`
use std::time::Instant;

use geom_analytic::{Bolts, Model, Nozzle, Place};
use geom_api::Geometry;
use geom_api::vector::{cross, distance, dot, length, sub};
use mesh_core::Frame;
use size_field::Uniform;
use skin::Skin;

fn shapes() -> Vec<(&'static str, Model)> {
    let mut all = Vec::new();
    let mut add = |name, build: &dyn Fn(&mut Model) -> geom_analytic::Part| {
        let mut model = Model::new();
        let part = build(&mut model);
        model.add_body(name, part);
        all.push((name, model));
    };
    add("block", &|m| m.block("b", Place::HOME, [1.0, 2.0, 3.0]).unwrap());
    add("cylinder", &|m| m.cylinder("c", Place::HOME, 1.0, 2.0).unwrap());
    add("cone", &|m| m.cone("c", Place::HOME, [1.0, 0.3], 2.0).unwrap());
    add("tip", &|m| m.cone("c", Place::HOME, [1.0, 0.0], 2.0).unwrap());
    add("ball", &|m| m.ball("b", Place::HOME, 1.0).unwrap());
    add("ring", &|m| m.ring("r", Place::HOME, 2.0, 0.6).unwrap());
    add("flange", &|m| m.flange("f", Place::HOME, 0.8, 2.0, 0.4, Bolts { count: 8, circle: 1.5, radius: 0.15, first: 0.1 }).unwrap());
    add("nozzle", &|m| {
        let shell = m.tube("s", Place::HOME, 1.0, 1.1, 4.0).unwrap();
        let (inside, outside) = (m.face("s.inside").unwrap(), m.face("s.outside").unwrap());
        m.nozzle(shell, "n", inside, outside, Nozzle { angle: 0.3, height: 2.0, offset: 0.0, inner: 0.4, outer: 0.5, length: 2.0 }).unwrap()
    });
    all
}

fn main() {
    let size: f64 = std::env::args().nth(1).map_or(0.2, |size| size.parse().unwrap());
    for (name, model) in shapes() {
        let [low, high] = model.bounds();
        let mut skin = Skin::new(Frame::around(low, high).unwrap());
        mesh_line::mesh_edges(&model, &Uniform(size), &mut skin).unwrap();
        let clock = Instant::now();
        if let Err(fault) = mesh_surface::mesh_faces(&model, &Uniform(size), &mut skin) {
            println!("{}: {}", name, fault);
            continue;
        }
        let time = clock.elapsed().as_secs_f64();
        let (mut smallest, mut angles, mut edges, mut area) = (180.0f64, [0usize; 7], 0.0, 0.0);
        for triangle in &skin.triangles {
            let at = triangle.nodes.map(|node| skin.position(node));
            let mut least = 180.0f64;
            for k in 0..3 {
                let (u, v) = (sub(at[(k + 1) % 3], at[k]), sub(at[(k + 2) % 3], at[k]));
                least = least.min(length(cross(u, v)).atan2(dot(u, v)).to_degrees());
                edges += distance(at[k], at[(k + 1) % 3]);
            }
            area += length(cross(sub(at[1], at[0]), sub(at[2], at[0]))) / 2.0;
            smallest = smallest.min(least);
            angles[(least / 10.0) as usize] += 1;
        }
        let truth: f64 = model.topology().faces.ids().map(|face| model.area(face).value).sum();
        println!(
            "{}: {} triangles in {:.3} s, edges {:.3} of the size, area {:+.3}%, smallest angle {:.1}, by tens {:?}",
            name, skin.triangles.len(), time, edges / (3 * skin.triangles.len()) as f64 / size, 100.0 * (area / truth - 1.0), smallest, angles
        );
    }
}
