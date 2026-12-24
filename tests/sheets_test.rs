//! crates: arena exact fault geom_api geom_shape geom_model virtual_topo prep size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline io tet_rules meshcheck checked model_samples
//! build: release
//! Shells on sheets and beams on wires: the checker accepts them, and they have the joints, areas and lengths that the model was built with.

use arena::Id;
use checked::{Trouble, mesh_checked};
use fault::NOT_SUPPORTED;
use geom_api::vector::{cross, dot, sub};
use geom_api::{BodyKind, Geometry};
use mesh_core::{Entity, Section};
use model_samples::{SheetSample, sheets};
use pipeline::{NO_SECTION, Order, Request};
use survey::Wishes;

fn request(sample: &SheetSample, wishes: Wishes) -> Request {
    Request {
        faces: sample.faces.iter().enumerate().map(|(face, section)| (Id::new(face), section.clone(), 0)).collect(),
        edges: sample.edges.iter().map(|(edge, section)| (Id::new(*edge), section.clone(), 0)).collect(),
        ..Request::with(wishes)
    }
}

/// A bound below the normals of curved elements is one, and isn't far off: no sample is below it, and the least of many is near.
fn bounds() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    };
    let mut folded = 0;
    for round in 0..4000 {
        let count = 3 + round % 2;
        let (corners, by) = (&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][..], 0.3 * (round % 7) as f64 / 6.0);
        let corners: Vec<[f64; 3]> = (0..count).map(|k| [corners[k][0] + by * random(), corners[k][1] + by * random(), by * random()]).collect();
        let middles: Vec<[f64; 3]> = (0..count).map(|k| {
            [0, 1, 2].map(|x| (corners[k][x] + corners[(k + 1) % count][x]) / 2.0 + by * random())
        }).collect();
        let bound = high_order::least_normal(&corners, &middles);
        // The same from the shape functions, with differences for derivatives
        let nodes: Vec<[f64; 3]> = corners.iter().chain(&middles).copied().collect();
        let at = |x: f64, y: f64| -> [f64; 3] {
            let weights: Vec<f64> = if count == 3 {
                let z = 1.0 - x - y;
                vec![z * (2.0 * z - 1.0), x * (2.0 * x - 1.0), y * (2.0 * y - 1.0), 4.0 * z * x, 4.0 * x * y, 4.0 * y * z]
            } else {
                let (r, s) = (2.0 * x - 1.0, 2.0 * y - 1.0);
                let corner = |a: f64, b: f64| (1.0 + a * r) * (1.0 + b * s) * (a * r + b * s - 1.0) / 4.0;
                vec![
                    corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0), (1.0 - r * r) * (1.0 - s) / 2.0,
                    (1.0 - s * s) * (1.0 + r) / 2.0, (1.0 - r * r) * (1.0 + s) / 2.0, (1.0 - s * s) * (1.0 - r) / 2.0,
                ]
            };
            [0, 1, 2].map(|k| nodes.iter().zip(&weights).map(|(node, weight)| weight * node[k]).sum())
        };
        let straight = if count == 3 {
            cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]))
        } else {
            cross(sub(corners[2], corners[0]), sub(corners[3], corners[1])).map(|x| x / 2.0)
        };
        let mut least = f64::INFINITY;
        for i in 0..=8 {
            for j in 0..=if count == 3 { 8 - i } else { 8 } {
                let (x, y, h) = (i as f64 / 8.0, j as f64 / 8.0, 1e-5);
                let slope = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|k| (b[k] - a[k]) / (2.0 * h));
                let normal = cross(slope(at(x - h, y), at(x + h, y)), slope(at(x, y - h), at(x, y + h)));
                least = least.min(dot(normal, straight) / dot(straight, straight));
            }
        }
        assert!(bound <= least + 1e-6, "round {}: a normal has {} of the straight one, and the bound is {}", round, least, bound);
        assert!(bound >= least - 12.0 * by, "round {}: a bound of {} for {}", round, bound, least);
        if by == 0.0 {
            assert!((bound - 1.0).abs() < 1e-12, "round {}: a straight element has the bound {}", round, bound);
        }
        folded += if least < 0.0 { 1 } else { 0 };
    }
    assert!(folded > 200, "only {} were folded", folded);
}

fn look(sample: &SheetSample, order: Order, size: f64, turn: f64) -> (usize, f64) {
    let what = format!("{}, {:?}, size {}, turn {}", sample.name, order, size, turn);
    let request = Request { order, ..request(sample, Wishes { turn, ..Wishes::new(size) }) };
    let found = mesh_checked(&sample.model, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
    let (thin, accepted) = (found.accepted.thin.expect("it is thin"), &found.accepted);
    assert_eq!([thin.free_edges, thin.junctions, thin.free_ends, thin.parts], sample.counts, "{}", what);
    assert_eq!(accepted.is_second_order, order == Order::Second);
    // Middle nodes give way only where they have to, and as far as the report says.
    let given = found.made.curved.as_ref().map_or(0, |curved| curved.given.len());
    assert_eq!(given > 0, sample.name == "blade" && order == Order::Second, "{}: {} nodes gave way", what, given);
    for given in found.made.curved.iter().flat_map(|curved| &curved.given) {
        assert!(given.distance > 0.0 && given.distance < 0.1 * size, "{}: {:?}", what, given);
        assert_eq!(given.at, found.made.mesh.position(given.node), "{}", what);
    }

    // Each area and length is near the geometry's, which is near the formula's.
    let topology = sample.model.topology();
    assert_eq!(accepted.measures.len(), topology.faces.len() + sample.edges.len(), "{}", what);
    let sum = |faces: bool| accepted.measures[if faces { 0..topology.faces.len() } else { topology.faces.len()..accepted.measures.len() }]
        .iter().fold([0.0; 2], |sum, one| [sum[0] + one.of_mesh - one.difference, sum[1] + one.of_geometry]);
    let ([area, by_faces], [length, by_edges]) = (sum(true), sum(false));
    for (what_of, value, truth, geometry) in [("area", area, sample.area.unwrap_or(by_faces), by_faces), ("length", length, sample.length, by_edges)] {
        assert!((geometry - truth).abs() <= 1e-9 * truth, "{}: the {} is {} by the geometry, and {} by formula", what, what_of, geometry, truth);
        assert!((value - truth).abs() <= 0.01 * truth, "{}: the {} is {} in the mesh, and {} by formula", what, what_of, value, truth);
    }

    // Shells look where their body says, and 2D elements up.
    let mesh = &found.made.mesh;
    let shells = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Sheet).flat_map(|body| &topology.bodies[body].shells);
    let sides: Vec<_> = shells.flat_map(|&shell| &topology.shells[shell].faces).copied().collect();
    for block in mesh.blocks() {
        for element in 0..block.len() {
            let region = mesh.regions[block.region(element) as usize];
            let Entity::Face(face) = region.entity else { continue };
            assert_eq!(mesh.sections[region.section as usize], sample.faces[face as usize], "{}", what);
            let at: Vec<_> = block.nodes(element)[..3].iter().map(|&node| mesh.position(node)).collect();
            let normal = cross(sub(at[1], at[0]), sub(at[2], at[0]));
            let middle = [0, 1, 2].map(|k| (at[0][k] + at[1][k] + at[2][k]) / 3.0);
            let face = Id::new(face as usize);
            let truth = sample.model.on_face(face, sample.model.project_to_face(face, middle).uv).normal;
            let is_plane = !matches!(sample.faces[face.index()], Section::Shell { .. });
            let is_outward = is_plane || sides.iter().find(|side| side.face == face).unwrap().is_outward;
            let truth = if is_plane { [0.0, 0.0, 1.0] } else { truth };
            assert!((dot(normal, truth) > 0.0) == is_outward, "{}: element {} looks the wrong way", what, element);
        }
    }
    (accepted.elements, accepted.elements as f64 / found.made.estimate)
}

fn refused(what: &str, sample: &SheetSample, request: &Request, reason: fault::Reason) {
    match mesh_checked(&sample.model, request) {
        Err(Trouble::Fault(fault)) => assert_eq!(fault.reason, reason, "{}: {}", what, fault),
        Err(trouble) => panic!("{}: {}", what, trouble),
        Ok(_) => panic!("{}: it was meshed", what),
    }
}

fn main() {
    bounds();
    let samples = sheets();
    let (mut elements, mut worst) = (0, [f64::INFINITY, 0.0f64]);
    for sample in &samples {
        for order in [Order::First, Order::Second] {
            for (size, turn) in [(1.0, 45.0), (0.3, 30.0), (0.1, 20.0)] {
                let (count, ratio) = look(sample, order, size, turn);
                elements += count;
                if size < 0.2 {
                    worst = [worst[0].min(ratio), worst[1].max(ratio)];
                }
            }
        }
    }
    assert!(worst[0] > 0.6 && worst[1] < 1.6, "{:?} of the estimate", worst);

    // A shell node beside its face is noticed when the mesh is made.
    let ball = samples.iter().find(|sample| sample.name == "ball").unwrap();
    let mut mesh = pipeline::mesh(&ball.model, &request(ball, Wishes::new(0.5))).unwrap().mesh;
    assert!(fit::check(&ball.model, &mesh, 1e-6, &[]).is_ok());
    let at = mesh.position(7).map(|x| 1.00001 * x);
    mesh.set_node(7, mesh.frame.snap(at).unwrap());
    assert_eq!(fit::check(&ball.model, &mesh, 1e-6, &[]).unwrap_err().reason, fit::OFF_SURFACE);

    let table = samples.iter().find(|sample| sample.name == "table").unwrap();
    let whole = request(table, Wishes::new(0.3));
    refused("a face without a thickness", table, &Request { faces: Vec::new(), ..whole.clone() }, NO_SECTION);
    refused("a beam without a section", table, &Request { edges: whole.edges[1..].to_vec(), ..whole.clone() }, NO_SECTION);
    let (face, _, _) = whole.faces[0];
    refused("a face with a beam's section", table, &Request { faces: vec![(face, whole.edges[0].1.clone(), 0)], ..whole.clone() }, NO_SECTION);
    let mut draft = table.model.draft();
    draft.bodies[0].kind = BodyKind::Solid;
    let mixed = SheetSample { model: draft.finish().unwrap().model, faces: Vec::new(), edges: Vec::new(), ..sheets().pop().unwrap() };
    refused("a solid beside wires", &mixed, &whole, NOT_SUPPORTED);
    println!("sheets: ok, {} models, {} elements, {:.2} to {:.2} of the estimate", samples.len(), elements, worst[0], worst[1]);
}
