//! crates: exact fault geom_api size_field mesh_core skin mesh_tet optimise samples io meshcheck
//! build: release
//! Skins whose nodes were pushed around on their curves and surfaces: long and flat triangles, and triangles that cross
//! others. Each one is either filled, and the checker accepts it, or refused with a reason that fits.

use std::collections::BTreeMap;
use std::thread;

use geom_api::Geometry;
use geom_api::vector::{Vector, add, distance, scale};
use mesh_core::Mesh;
use mesh_tet::{Options, fill};
use samples::{Random, Turned, any_place, mesh_at, shuffled, skin_of};
use size_field::Uniform;
use skin::{Skin, Spot};

/// Moves each node along its curve or surface by up to `most` times the distance to its closest neighbour.
fn push_around(skin: &mut Skin, geometry: &dyn Geometry, random: &mut Random, most: f64) {
    let mut near = vec![f64::INFINITY; skin.nodes.len()];
    for triangle in &skin.triangles {
        for k in 0..3 {
            let (one, other) = (triangle.nodes[k], triangle.nodes[(k + 1) % 3]);
            let apart = distance(skin.position(one), skin.position(other));
            for node in [one, other] { near[node as usize] = near[node as usize].min(apart); }
        }
    }
    for node in 0..skin.nodes.len() {
        let by = scale([0, 1, 2].map(|_| random.around(1000) as f64 / 1000.0), most * near[node]);
        let to = add(skin.position(node as u32), by);
        let (point, spot) = match skin.spots[node] {
            Spot::Edge(edge, _) => { let on = geometry.project_to_edge(edge, to); (on.point, Spot::Edge(edge, on.t)) }
            Spot::Face(face, _) => { let on = geometry.project_to_face(face, to); (on.point, Spot::Face(face, on.uv)) }
            _ => continue,
        };
        skin.nodes[node] = skin.frame.snap(point).unwrap();
        skin.spots[node] = spot;
    }
}

fn shape(kind: usize) -> (&'static str, Mesh, Box<dyn Geometry>, f64) {
    fn boxed<G: Geometry + 'static>(name: &'static str, (mesh, model): (Mesh, G), size: f64) -> (&'static str, Mesh, Box<dyn Geometry>, f64) {
        (name, mesh, Box::new(model), size)
    }
    match kind {
        0 => boxed("block", samples::block_model(3, [1.0, 1.0, 0.4]), 0.3),
        1 => boxed("hollow block", samples::hollow_block_model(2), 0.7),
        2 => boxed("cylinder", samples::cylinder_model(3), 0.4),
        3 => boxed("ball", samples::ball_model(3), 0.4),
        4 => boxed("hollow ball", samples::hollow_ball_model(3, 0.9, 1), 0.4),
        5 => boxed("tube", samples::tube_model([16, 1, 6], 0.95, 2.0), 0.4),
        6 => boxed("ring", samples::ring_model(2), 0.3),
        7 => boxed("two blocks", samples::two_blocks_model(3), 0.3),
        _ => boxed("wedge", samples::wedge_model(4, 10.0), 0.2),
    }
}

fn run(seed: u64, rounds: usize) -> BTreeMap<String, usize> {
    let mut random = Random(seed);
    let mut found = BTreeMap::new();
    for round in 0..rounds {
        let (name, mesh, model, size) = shape(round % 9);
        let place = any_place(&mut random);
        let model = Turned::new(model, place);
        let mut skin = shuffled(&skin_of(&mesh_at(&mesh, &model, &place), &model), &mut random);
        let most = [0.2, 0.5, 1.0, 2.0][random.below(4)];
        push_around(&mut skin, &model, &mut random, most);
        let what = match fill(&model, skin, &Uniform(size), Options::default()) {
            Ok(mut volume) => {
                optimise::optimise(&mut volume, optimise::Goals::default());
                volume.tets.check().unwrap();
                match volume.into_mesh(&model).map(|mesh| (volume.recovery.splits, meshcheck::check(io::native(&mesh).as_bytes()))) {
                    Err(fault) if fault.reason == mesh_tet::SKIN_FOLDS => fault.reason.0,
                    Err(fault) => panic!("{}", fault),
                    Ok((splits, Ok(_))) => if splits > 0 { "filled with splits" } else { "filled" },
                    Ok((_, Err(found))) => panic!("{} pushed by {} in round {} of {}: {}", name, most, round, seed, found.first[0]),
                }
            }
            Err(fault) => {
                let expected = [mesh_tet::NOT_RECOVERED, mesh_tet::SKIN_CROSSES, mesh_tet::TOO_COARSE, mesh_tet::COINCIDENT, mesh_tet::SIDES_DISAGREE];
                assert!(expected.contains(&fault.reason), "{} pushed by {} in round {} of {}: {}", name, most, round, seed, fault);
                fault.reason.0
            }
        };
        *found.entry(format!("{:4} {}", most, what)).or_insert(0) += 1;
    }
    found
}

fn main() {
    let threads: Vec<_> = (0..4).map(|seed| thread::spawn(move || run(300 + seed, 90))).collect();
    let mut all: BTreeMap<String, usize> = BTreeMap::new();
    for thread in threads {
        let Ok(found) = thread.join() else { unreachable!() };
        for (what, count) in found { *all.entry(what).or_insert(0) += count; }
    }
    for reason in ["skin-crosses", "skin-too-coarse", "skin-folds", "filled with splits"] {
        assert!(all.keys().any(|what| what.ends_with(reason)), "no skin was {}", reason);
    }
    println!("rough skins: ok");
    for (what, count) in all { println!("  pushed by {}: {}", what, count); }
}
