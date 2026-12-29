//! crates: arena assembly checked fault geom_api geom_model geom_shape mesh_core model_samples pipeline virtual_topo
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
use model_samples::{Standing, X, boxed, flat, holed, line, moved, standing, together, tube_beam, wall};
use pipeline::{Cells, Filling, LINK_TOO_COARSE, Linked, Order, Request};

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
            assert!(ends.iter().all(|end| !end.is_flat), "{}: {:?}", what, ends);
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

/// A plate that goes on from a thin block of hexahedra, with sides that aren't as long as the block's. Each row of the block's nodes through the wall is beside a node of the plate then, and
/// a plate whose nodes each hold one row slides along itself. The checker refuses that.
fn rows() -> usize {
    let mut count = 0;
    let model = together(&[boxed("block", &[[[0.0; 3], [2.0, 0.08, 1.0]]]), flat("plate", &[[0.0, 0.04, 1.0], [2.0, 0.04, 1.0], [2.0, 0.04, 1.8], [0.0, 0.04, 1.8]])]);
    let sample = Standing { model, sections: vec![("plate", wall(0.08))], ..standing().swap_remove(0) };
    let plate = Id::new(sample.model.topology().faces.len() - 1);
    for order in [Order::First, Order::Second] {
        // The last three are so fine that most nodes at the end hold none. Those at its corners are at the place of a node of the block.
        for own in [0.31, 0.24, 0.19, 0.17, 0.14, 0.11, 0.07, 0.055, 0.045, 0.035] {
            let mut wish = Request { order, filling: Filling::Hexes, ..request(&sample, 0.16) };
            wish.wishes.faces = vec![(plate, own)];
            let what = format!("a plate with sides of {} on hexahedra of 0.16, {:?}", own, order);
            let mesh = accepted(&what, &sample.model, &wish).made.mesh;
            assert!(!mesh.links.is_empty() && holds(&mesh).0 < 0.31 + 0.08, "{}", what);
            count += 1;
        }
    }
    count
}

/// A plate on a thick block that has vertices at the ends of the plate's edge, so that a node of each is in one place there whatever the sizes are
fn corners() -> usize {
    let mut draft = boxed("block", &[[[0.0; 3], [2.0, 1.0, 0.5]]]).draft();
    for x in [0.0, 2.0] {
        let point = [x, 0.4, 0.5];
        let edge = (0..draft.edges.len()).find(|&edge| distance(draft.edges[edge].path.project(point).point, point) < 1e-9).expect("an edge of the block goes through each");
        let t = draft.edges[edge].path.project(point).t;
        virtual_topo::split_edge(&mut draft, edge, t, None).expect("the place is within the edge");
    }
    let block = draft.finish().expect("it is closed").model;
    let model = together(&[block, flat("plate", &[[0.0, 0.4, 0.5], [2.0, 0.4, 0.5], [2.0, 0.4, 1.3], [0.0, 0.4, 1.3]])]);
    let mut count = 0;
    for thick in [0.08, 0.05] {
        let sample = Standing { model: model.clone(), sections: vec![("plate", wall(thick))], ..standing().swap_remove(0) };
        let plate = Id::new(sample.model.topology().faces.len() - 1);
        for (order, filling) in [(Order::First, Filling::Hexes), (Order::Second, Filling::Hexes), (Order::First, Filling::Tets), (Order::Second, Filling::Tets)] {
            for size in [0.08, 0.11, 0.16, 0.25, 0.4] {
                for own in [0.04, 0.07, 0.11, 0.16, 0.25, 0.4] {
                    let mut wish = Request { order, filling, ..request(&sample, size) };
                    wish.wishes.faces = vec![(plate, own)];
                    let what = format!("a plate of {} with sides of {} on {:?} of {}, {:?}", thick, own, filling, size, order);
                    match mesh_checked(&sample.model, &wish) {
                        Ok(_) => count += 1,
                        // Too few nodes of the block for so many of the plate, or for one so thin
                        Err(Trouble::Fault(fault)) if fault.reason == LINK_TOO_COARSE && (own < 0.5 * size || thick < 0.5 * size) => {}
                        Err(trouble) => panic!("{}: {}", what, trouble),
                    }
                }
            }
        }
    }
    assert!(count > 200, "only {} of 240 can be linked", count);
    count
}

/// What rests on something only in part, or not at all, and what can't be held
fn others() {
    let block = boxed("block", &[[[0.0; 3], [2.0, 2.0, 1.0]]]);
    let plate = |[from, to]: [f64; 2], z: f64| flat("plate", &[[from, 1.0, z], [to, 1.0, z], [to, 1.0, z + 0.8], [from, 1.0, z + 0.8]]);
    let own = [("plate", wall(0.08))];
    let on = |low: [f64; 2], z: f64, within: Option<f64>| found(&together(&[block.clone(), plate(low, z)]), &own, within);

    // One end of the plate is outside of the block.
    for range in [[1.0, 3.0], [-0.5, 1.0], [-0.5, 2.5]] {
        let fault = on(range, 1.0, None).unwrap_err();
        assert!(fault.reason == TOUCH_UNCLEAR && matches!(fault.subject, Subject::Edge(_)), "{:?}: {}", range, fault);
        let at = fault.place.expect("a place");
        assert!(at[2] == 1.0 && !(0.0..=2.0).contains(&at[0]), "{:?}: the place is {:?}", range, at);
    }
    // Above the block, and closed by the job
    assert_eq!(on([0.4, 1.5], 1.02, None), Ok(Vec::new()));
    assert_eq!(on([0.4, 1.5], 1.02, Some(0.01)), Ok(Vec::new()));
    let near = on([0.4, 1.5], 1.02, Some(0.05)).unwrap();
    assert!(near.len() == 1 && (near[0].away - 0.02).abs() < 1e-9, "{:?}", near);
    // Beside the block, in the same plane as its top
    assert_eq!(on([3.0, 4.0], 1.0, None), Ok(Vec::new()));

    // A plate that goes on from another one at a small angle doesn't stand on it, and neither does one that lies on a block.
    let first = flat("first", &[[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]]);
    for (angle, is_flat) in [(0.0f64, true), (15.0, true), (29.0, true), (31.0, false), (90.0, false), (120.0, false)] {
        let (sin, cos) = angle.to_radians().sin_cos();
        let next = flat("next", &[[1.0, 0.0, 1.0], [1.0 + cos, 0.0, 1.0 + sin], [1.0 + cos, 1.0, 1.0 + sin], [1.0, 1.0, 1.0]]);
        let both = found(&together(&[first.clone(), next]), &[("first", wall(0.08)), ("next", wall(0.08))], None).unwrap();
        assert!(both.len() == 2 && both.iter().all(|end| end.is_flat == is_flat), "{} degrees: {:?}", angle, both);
    }
    let within = flat("first", &[[0.3, 0.3, 1.0], [1.2, 0.3, 1.0], [1.2, 1.2, 1.0], [0.3, 1.2, 1.0]]);
    let lying = found(&together(&[block.clone(), within]), &[("first", wall(0.08))], None).unwrap();
    assert!(lying.len() == 4 && lying.iter().all(|end| end.is_flat), "{:?}", lying);

    // Above the edge of a block, a wall goes on along one of its faces and stands on the other one.
    for y in [0.0, 0.03] {
        let edge = flat("plate", &[[0.4, y, 1.0], [1.5, y, 1.0], [1.5, y, 1.8], [0.4, y, 1.8]]);
        let ends = found(&together(&[block.clone(), edge]), &own, None).unwrap();
        assert!(ends.len() == 1 && !ends[0].is_flat, "{} from the edge: {:?}", y, ends);
    }

    // Between two blocks on which it stands, it lies on the side of a third one.
    let row = boxed("row", &[[[0.0, -1.0, 0.0], [1.0, 1.0, 1.0]], [[1.0, 0.0, 0.0], [1.6, 1.0, 1.5]], [[1.6, -1.0, 0.0], [2.2, 1.0, 1.0]]]);
    let across = flat("plate", &[[0.2, 0.0, 1.0], [1.9, 0.0, 1.0], [1.9, 0.0, 1.8], [0.2, 0.0, 1.8]]);
    let partly = found(&together(&[row, across]), &own, None).unwrap();
    assert!(partly.len() == 1 && partly[0].is_flat, "{:?}", partly);

    // What isn't asked for isn't found.
    let model = together(&[block.clone(), plate([0.4, 1.5], 1.0)]);
    let [faces, edges] = sections(&model, &own);
    let known = Sections { of_face: &|face| faces[face].clone(), of_edge: &|edge| edges[edge].clone() };
    let some = |is_end: &dyn Fn(usize, &Subject) -> bool, is_floor: &dyn Fn(usize, usize) -> bool| ends(&model.draft(), &known, tolerance_of(&model), None, is_end, is_floor).unwrap();
    let all = some(&|_, _| true, &|_, _| true);
    let floor = all[0].faces[0];
    assert_eq!(all.len(), 1);
    assert_eq!(some(&|body, _| body == 1, &|body, face| body == 0 && face == floor), all);
    assert!(some(&|body, _| body == 0, &|_, _| true).is_empty() && some(&|_, _| true, &|_, face| face != floor).is_empty() && some(&|_, end| *end != all[0].end, &|_, _| true).is_empty());

    // A pipe that is no wider than a hole, or partly over it, or over the block's rim, doesn't stand on the block.
    for (at, radius, count) in [([1.0, 1.0], 0.29, 0), ([1.0, 1.0], 0.33, 1), ([1.04, 1.0], 0.33, 0), ([0.1, 1.0], 0.33, 1), ([-0.1, 1.0], 0.33, 0)] {
        let model = together(&[holed("block", [2.0, 2.0, 1.0], [1.0, 1.0], 0.3), line("pipe", &[[at[0], at[1], 1.0], [at[0], at[1], 3.0]])]);
        let ends = found(&model, &[("pipe", tube_beam(radius, X))], None).unwrap();
        assert!(ends.len() == count && ends.iter().all(|end| end.away == 0.0), "a pipe of {} at {:?}: {:?}", radius, at, ends);
    }

    // Three thin legs on one large element: nodes are left for one of them. That can't happen where the sizes at links are kept, so the ends are said to be flush.
    let floor = flat("floor", &[[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]]);
    let leg = |name: &str, x: f64| line(name, &[[x, 0.9, -0.05], [x, 0.9, -1.0]]);
    let legs = [("floor", wall(0.1)), ("a", tube_beam(0.02, X)), ("b", tube_beam(0.02, X)), ("c", tube_beam(0.02, X))];
    let model = together(&[floor, leg("a", 0.9), leg("b", 1.0), leg("c", 1.1)]);
    let [faces, edges] = sections(&model, &legs);
    let links = |is_flush: bool| found(&model, &legs, None).unwrap().iter().map(|end| Linked { is_flush, ..linked(end) }).collect();
    let faces: Vec<_> = faces.into_iter().enumerate().filter_map(|(number, section)| Some((Id::new(number), section?, 0))).collect();
    let edges: Vec<_> = edges.into_iter().enumerate().filter_map(|(number, section)| Some((Id::new(number), section?, 0))).collect();
    let request = |is_flush: bool| Request { faces: faces.clone(), edges: edges.clone(), links: links(is_flush), cells: Cells::Quads, ..Request::new(2.0) };
    assert_eq!(accepted("three legs", &model, &request(false)).made.mesh.links.len(), 3);
    match mesh_checked(&model, &request(true)) {
        Err(Trouble::Fault(fault)) => {
            assert!(fault.reason == LINK_TOO_COARSE && matches!(fault.subject, Subject::Vertex(_)), "{}", fault);
            assert!(fault.place.is_some_and(|at| (at[1] - 0.9).abs() < 1e-6 && (at[2] + 0.05).abs() < 1e-6), "{}", fault);
        }
        Err(Trouble::Refused(found)) => panic!("found by the checker: {}", found.first[0]),
        Ok(checked) => panic!("three legs on {} elements were accepted", checked.made.mesh.element_count()),
    }
}

fn main() {
    others();
    let ends = find();
    let (meshes, held) = mesh();
    let rows = rows();
    let corners = corners();
    println!("links: ok, {} ends, {} meshes in which {} nodes are held, {} on rows of hexahedra and {} with nodes in one place", ends, meshes, held, rows, corners);
}
