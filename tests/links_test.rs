//! crates: arena assembly checked fault geom_api geom_model geom_shape mesh_core model_samples pipeline
//! build: release
//! Shells and beams that end on other bodies

use std::collections::BTreeSet;

use arena::Id;
use assembly::{End, Sections, TOUCH_UNCLEAR, ends, tolerance_of};
use checked::{Checked, Trouble, mesh_checked};
use fault::{Fault, Subject};
use geom_api::Geometry;
use geom_api::vector::distance;
use geom_model::Model;
use geom_shape::Place;
use mesh_core::{Entity, Mesh, Reach, Section};
use model_samples::{Standing, X, boxed, flat, line, moved, standing, together, tube_beam, wall};
use pipeline::{Cells, Filling, Linked, Order, Request};

/// The sections of all faces and edges, by the names of their bodies
fn sections(model: &Model, named: &[(&'static str, Section)]) -> [Vec<Option<Section>>; 2] {
    let all = model.topology();
    let mut found = [vec![None; all.faces.len()], vec![None; all.edges.len()]];
    for body in all.bodies.items() {
        let own = named.iter().find(|own| own.0 == body.name).map(|own| own.1.clone());
        body.shells.iter().flat_map(|shell| &all.shells[*shell].faces).for_each(|side| found[0][side.face.index()] = own.clone());
        body.edges.iter().for_each(|edge| found[1][edge.index()] = own.clone());
    }
    found
}

fn found(model: &Model, named: &[(&'static str, Section)], within: Option<f64>) -> Result<Vec<End>, Fault> {
    let [faces, edges] = sections(model, named);
    let sections = Sections { of_face: &|face| faces[face].clone(), of_edge: &|edge| edges[edge].clone() };
    ends(&model.draft(), &sections, tolerance_of(model), within, &|_, _| true, &|_, _| true)
}

fn places() -> Vec<(Place, f64, u64)> {
    vec![(Place::at([0.0; 3]), 1.0, 0), (Place::along([31.0, -7.0, 12.0], [0.3, 0.5, 0.8], [1.0, 0.2, 0.0]).unwrap(), 250.0, 7)]
}

/// All samples have the ends that they were built with, also elsewhere and in another order.
fn find() -> usize {
    let mut count = 0;
    for sample in standing() {
        for (place, size, seed) in places() {
            let sample = moved(&sample, &place, size, seed);
            let what = format!("{}, {} times as large", sample.name, size);
            let ends = found(&sample.model, &sample.sections, None).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            let faces: BTreeSet<usize> = ends.iter().flat_map(|end| end.faces.iter().copied()).collect();
            let away = ends.iter().map(|end| end.away).fold(0.0, f64::max);
            assert_eq!([ends.len(), ends.iter().filter(|end| end.is_flush).count(), faces.len()], [sample.ends, sample.flush, sample.floors], "{}: {:?}", what, ends);
            assert!((away - sample.away).abs() < 1e-6 * size, "{}: {} away and not {}", what, away, sample.away);
            count += ends.len();
        }
    }
    count
}

fn linked(end: &End) -> Linked {
    let entity = match &end.end {
        Subject::Edge(edge) => Entity::Edge(*edge),
        Subject::Vertex(vertex) => Entity::Vertex(*vertex),
        other => panic!("{} can't be an end", other),
    };
    Linked { end: entity, faces: end.faces.iter().map(|&face| face as u32).collect(), away: end.away, is_flush: end.is_flush }
}

/// What the sample asks for, with all ends linked
fn request(sample: &Standing, size: f64) -> Request {
    let [faces, edges] = sections(&sample.model, &sample.sections);
    let links = found(&sample.model, &sample.sections, None).expect("ends").iter().map(linked).collect();
    let faces = faces.into_iter().enumerate().filter_map(|(number, section)| Some((Id::new(number), section?, 0))).collect();
    let edges = edges.into_iter().enumerate().filter_map(|(number, section)| Some((Id::new(number), section?, 0))).collect();
    Request { faces, edges, links, ..Request::new(size) }
}

fn accepted(what: &str, model: &Model, request: &Request) -> Checked {
    match mesh_checked(model, request) {
        Ok(checked) => checked,
        Err(Trouble::Fault(fault)) => panic!("{}: {}", what, fault),
        Err(Trouble::Refused(found)) => panic!("{}: {} found by the checker, first {}", what, found.count, found.first[0]),
    }
}

/// How far what an end covers goes from its line or point at most
fn reach(section: &Section) -> f64 {
    match section {
        Section::Shell { thickness, offset } => thickness * (0.5 + offset.abs()),
        Section::Beam { profile, offset, .. } => {
            let [low, high] = profile.bounds();
            [low[0], high[0]].into_iter().flat_map(|x| [low[1], high[1]].map(|y| (x + offset[0]).hypot(y + offset[1]))).fold(0.0, f64::max)
        }
        _ => 0.0,
    }
}

/// How far the furthest node that is held is from its holder, and how many are held
fn holds(mesh: &Mesh) -> (f64, usize) {
    let mut worst = (0.0f64, 0);
    for link in &mesh.links {
        let Reach::Nodes(nodes) = &link.reach else { panic!("a link holds faces") };
        worst.1 += nodes.len();
        worst.0 = nodes.iter().map(|&node| distance(mesh.position(node), mesh.position(link.node))).fold(worst.0, f64::max);
    }
    worst
}

/// Every sample with every kind of element, coarse and fine
fn mesh() -> (usize, usize) {
    let (mut count, mut held) = (0, 0);
    for sample in standing() {
        for (place, size, seed) in places() {
            let sample = moved(&sample, &place, size, seed);
            for (order, cells, filling) in [(Order::First, Cells::MostlyQuads, Filling::Tets), (Order::Second, Cells::MostlyQuads, Filling::Tets), (Order::Second, Cells::Triangles, Filling::Tets)] {
                for part in [0.4, 0.15] {
                    let wish = Request { order, cells, filling, ..request(&sample, part * size) };
                    let what = format!("{}, {} times as large, {:?}, {:?}, elements of {}", sample.name, size, order, cells, part);
                    let checked = accepted(&what, &sample.model, &wish);
                    let mesh = &checked.made.mesh;
                    assert_eq!(mesh.parts, Some(1), "{}", what);
                    let (far, nodes) = holds(mesh);
                    let wide = sample.sections.iter().map(|own| reach(&own.1)).fold(0.0, f64::max);
                    assert!(far < 1.5 * part * size + wide, "{}: a node follows another one that is {} away", what, far);
                    held += nodes;
                    count += 1;
                }
            }
        }
    }
    (count, held)
}

fn main() {
    let ends = find();
    let (meshes, held) = mesh();
    println!("links: ok, {} ends, {} meshes in which {} nodes are held", ends, meshes, held);
}
