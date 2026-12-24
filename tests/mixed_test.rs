//! crates: arena exact fault geom_api geom_shape geom_model virtual_topo prep assembly mesh_core skin survey mesh_tet mesh_mixed pipeline io meshcheck checked model_samples
//! build: release
//! Bodies of several families in one mesh: groups, views, pyramids, and ties that the mesh gets.

use arena::Id;
use assembly::{Side, share, tie, tolerance_of};
use checked::{Checked, Trouble, mesh_checked};
use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::vector::{Vector, add, distance, scale};
use geom_api::{Body, Geometry, View};
use geom_model::Model;
use mesh_core::{Entity, Mesh, Shape};
use mesh_mixed::{Near, Parts, Tied, groups};
use model_samples::{boxed, together, touching};
use pipeline::{Filling, Order, Request};
use prep::Work;

struct Random(u64);

impl Random {
    /// From -1 to 1
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    fn point(&mut self) -> Vector {
        [self.next(), self.next(), self.next()]
    }
}

/// The nearest triangle is the one that a look at all of them finds.
fn near() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for round in 0..40 {
        let size = [0.05, 0.3, 2.0][round % 3];
        let triangles: Vec<[Vector; 3]> = (0..1 + 7 * round).map(|_| {
            let at = random.point();
            [0; 3].map(|_| add(at, scale(random.point(), size)))
        }).collect();
        let near = Near::new(triangles.clone());
        for _ in 0..50 {
            let point = scale(random.point(), 2.5);
            let (far, at, number) = near.nearest(point).expect("there are some");
            let truth = triangles.iter().map(|&triangle| distance(mesh_mixed::on_triangle(point, triangle), point)).fold(f64::INFINITY, f64::min);
            assert!((far - truth).abs() < 1e-12 && (distance(at, point) - far).abs() < 1e-12, "{} and not {}", far, truth);
            assert!((distance(mesh_mixed::on_triangle(point, triangles[number as usize]), point) - far).abs() < 1e-12);
            // No place on the triangle is nearer.
            let [a, b, c] = triangles[number as usize];
            for i in 0..=8 {
                for j in 0..=8 - i {
                    let (s, t) = (i as f64 / 8.0, j as f64 / 8.0);
                    let place = add(scale(a, 1.0 - s - t), add(scale(b, s), scale(c, t)));
                    assert!(distance(place, point) >= far - 1e-12);
                }
            }
        }
    }
    assert!(Near::new(Vec::new()).nearest([0.0; 3]).is_none());
}

fn body(number: usize) -> Id<Body> {
    Id::new(number)
}

/// A model that has some bodies of another one looks the same, and knows the numbers there.
fn views() {
    for sample in touching() {
        let model = shared(&sample.model);
        let all = model.topology();
        let every: Vec<Id<Body>> = all.bodies.ids().collect();
        let whole = View::new(&model, &every);
        let own = whole.topology();
        assert_eq!([own.bodies.len(), own.faces.len(), own.edges.len(), own.vertices.len()], [all.bodies.len(), all.faces.len(), all.edges.len(), all.vertices.len()]);
        assert!(all.faces.ids().all(|face| whole.face(face) == face) && own.faults().is_empty(), "{}", sample.name);
        for one in every {
            let view = View::new(&model, &[one]);
            let own = view.topology();
            assert!(own.bodies.len() == 1 && own.faults().is_empty(), "{}: {:?}", sample.name, own.faults());
            assert_eq!(view.body(body(0)), one);
            assert_eq!(view.volume(body(0)), model.volume(one));
            let faces = all.shells.items().iter().flat_map(|shell| &shell.faces).count();
            assert!(own.faces.len() < faces);
            for face in own.faces.ids() {
                let there = view.face(face);
                assert_eq!(view.own_face(there), Some(face));
                assert_eq!(own.faces[face].name, all.faces[there].name);
                assert!(own.sides(face).contains(&Some(body(0))) && all.sides(there).contains(&Some(one)));
                let uv = view.face_range(face).map(|range| 0.3 * range.low + 0.7 * range.high);
                assert_eq!(view.on_face(face, uv).point, model.on_face(there, uv).point);
                let edges = |ring: &geom_api::Loop| ring.edges.iter().map(|step| view.edge(step.edge)).collect::<Vec<_>>();
                let mine: Vec<_> = own.faces[face].loops.iter().map(edges).collect();
                let theirs: Vec<_> = all.faces[there].loops.iter().map(|ring| ring.edges.iter().map(|step| step.edge).collect::<Vec<_>>()).collect();
                assert_eq!(mine, theirs);
            }
            for edge in own.edges.ids() {
                let there = view.edge(edge);
                assert_eq!(view.own_edge(there), Some(edge));
                assert_eq!(own.edges[edge].ends.map(|ends| ends.map(|end| view.vertex(end))), all.edges[there].ends);
                let t = 0.4 * view.edge_range(edge).low + 0.6 * view.edge_range(edge).high;
                assert_eq!(view.on_edge(edge, t).point, model.on_edge(there, t).point);
            }
            assert!(own.vertices.ids().all(|vertex| view.own_vertex(view.vertex(vertex)) == Some(vertex)));
            let other = all.bodies.ids().find(|&other| other != one).expect("there are two");
            assert_eq!(view.own_body(other), None);
            let last = own.faces.len() - 1;
            let told = view.told(Fault::new(NOT_SUPPORTED, Subject::Face(last as u32), String::new()));
            assert_eq!(told.subject, Subject::Face(view.face(Id::new(last)).number()));
            assert!(told.place.is_some());
        }
    }
}

fn shared(model: &Model) -> Model {
    let mut work = Work::new(model.clone(), Vec::new());
    let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
    share(&mut work, &bodies, tolerance_of(model)).expect("they touch");
    work.model().clone()
}

/// The first body on one side, and all others on the other one
fn tied(model: &Model) -> Result<(Model, Vec<Tied>), Fault> {
    let mut work = Work::new(model.clone(), Vec::new());
    let count = model.topology().bodies.len();
    if count > 2 {
        share(&mut work, &(1..count).collect::<Vec<usize>>(), tolerance_of(model))?;
    }
    let side = |bodies: Vec<usize>| Side { bodies, faces: Vec::new() };
    tie(&mut work, [&side(vec![0]), &side((1..count).collect())], tolerance_of(model))?;
    let numbers = |side: &Vec<usize>| side.iter().map(|&face| face as u32).collect::<Vec<u32>>();
    let ties = work.ties().iter().map(|tie| Tied { sides: tie.sides.each_ref().map(numbers), tolerance: tie.tolerance }).collect();
    Ok((work.model().clone(), ties))
}

/// Bodies of one kind stay together unless they are tied.
fn grouping() {
    let cube = |name: &str, x: f64| boxed(name, &[[[x, 0.0, 0.0], [x + 1.0, 1.0, 1.0]]]);
    let row = together(&[cube("a", 0.0), cube("b", 1.0), cube("c", 2.0), cube("d", 5.0)]);
    let list = |groups: Vec<(usize, Vec<Id<Body>>)>| groups.into_iter().map(|(kind, bodies)| (kind, bodies.iter().map(|body| body.index()).collect())).collect::<Vec<(usize, Vec<usize>)>>();
    assert_eq!(list(groups(&row, &[1, 1, 1, 1], &[])), [(1, vec![0, 1, 2, 3])]);
    assert_eq!(list(groups(&row, &[2, 0, 2, 1], &[])), [(0, vec![1]), (1, vec![3]), (2, vec![0, 2])]);
    assert_eq!(Parts::new(&row, 0, &[]).count(), 4);
    assert_eq!(Parts::new(&shared(&row), 0, &[]).count(), 2);

    // The middle one is tied to both of the others, which may be together.
    let mut work = Work::new(row.clone(), Vec::new());
    let side = |bodies: &[usize]| Side { bodies: bodies.to_vec(), faces: Vec::new() };
    tie(&mut work, [&side(&[1]), &side(&[0, 2])], tolerance_of(&row)).unwrap();
    let numbers = |side: &Vec<usize>| side.iter().map(|&face| face as u32).collect::<Vec<u32>>();
    let ties: Vec<Tied> = work.ties().iter().map(|tie| Tied { sides: tie.sides.each_ref().map(numbers), tolerance: tie.tolerance }).collect();
    assert_eq!(ties.len(), 2);
    assert_eq!(list(groups(work.model(), &[1; 4], &ties)), [(1, vec![0, 2, 3]), (1, vec![1])]);
    assert_eq!(list(groups(work.model(), &[1, 0, 1, 1], &ties)), [(0, vec![1]), (1, vec![0, 2, 3])]);
    let joined: Vec<[Entity; 2]> = ties.iter().map(|tie| tie.sides.each_ref().map(|side| Entity::Face(side[0]))).collect();
    assert_eq!(Parts::new(work.model(), 0, &joined).count(), 2);
    assert_eq!(Parts::new(work.model(), 0, &joined[1..]).count(), 3);
    let mut both = Parts::new(work.model(), 0, &joined[1..]);
    let with_first: Vec<bool> = (0..work.model().topology().bodies.len() as u32).map(|body| both.are_one(Entity::Body(0), Entity::Body(body))).collect();
    assert!(with_first[0] && with_first.iter().any(|is_one| !is_one), "{:?}", with_first);
    // Two points more, one of which holds the first body
    let count = work.model().topology().vertices.len() as u32;
    let [one, other] = [count, count + 1].map(Entity::Vertex);
    assert_eq!(Parts::new(work.model(), 2, &joined).count(), 4);
    assert_eq!(Parts::new(work.model(), 2, &[&joined[..], &[[one, joined[0][0]]]].concat()).count(), 3);
    assert_eq!(Parts::new(work.model(), 2, &[&joined[..], &[[one, joined[0][0]], [one, other]]].concat()).count(), 2);

    // The last two share a face, so they stay together, and the first one is tied to one of them.
    let (model, ties) = tied(&together(&[cube("a", 0.0), cube("b", 1.0), cube("c", 2.0)])).unwrap();
    assert_eq!(list(groups(&model, &[0; 3], &ties)), [(0, vec![0]), (0, vec![1, 2])]);
}

fn count(mesh: &Mesh, shape: Shape) -> usize {
    mesh.blocks().iter().filter(|block| block.shape() == shape).map(|block| block.len()).sum()
}

#[derive(Default)]
struct Tally {
    meshes: usize,
    elements: usize,
    pyramids: usize,
    ties: usize,
    worst: f64,
}

fn accepted(what: &str, model: &Model, request: &Request) -> Checked {
    match mesh_checked(model, request) {
        Ok(checked) => checked,
        Err(Trouble::Fault(fault)) => panic!("{}: {}", what, fault),
        Err(Trouble::Refused(found)) => panic!("{}: {} found by the checker, first {}", what, found.count, found.first[0]),
    }
}

/// Each body in turn has hexahedra if it can be swept, and all others have tetrahedra.
fn mixes(tally: &mut Tally) {
    for sample in touching() {
        let bodies = sample.model.topology().bodies.len();
        let [low, high] = sample.model.bounds();
        let long = distance(low, high);
        let common = shared(&sample.model);
        for one in 0..bodies {
            for size in [0.11 * long, 0.05 * long] {
                let request = |order: Order, model: &Model| {
                    let is_swept = pipeline::strain(model, body(one), size).is_ok_and(|strain| strain < 2.0);
                    let fillings = if is_swept { vec![(body(one), Filling::HexesAndWedges)] } else { Vec::new() };
                    (is_swept, Request { order, fillings, ..Request::new(size) })
                };
                let (is_swept, wish) = request(Order::First, &common);
                let what = format!("{}, body {} of {}, size {:.3}", sample.name, one, bodies, size);
                let checked = accepted(&what, &common, &wish);
                let mesh = &checked.made.mesh;
                // A pyramid for each quadrilateral between the two
                let quads = mesh.facets.iter().filter(|facet| facet.corners().len() == 4 && facet.front.is_some() && facet.back.is_some()).count();
                let other = |facet: &&mesh_core::Facet| [facet.front, facet.back].contains(&Some(one as u32));
                let between = mesh.facets.iter().filter(other).filter(|facet| facet.corners().len() == 4 && facet.front.is_some() && facet.back.is_some()).count();
                assert!(quads == between && count(mesh, Shape::Pyramid5) == quads, "{}: {} pyramids on {} quadrilaterals", what, count(mesh, Shape::Pyramid5), quads);
                assert!(is_swept || quads == 0, "{}", what);
                assert_eq!(mesh.parts, Some(1), "{}", what);
                let worst = checked.accepted.solid.as_ref().expect("it is solid").quality.scaled_jacobian.value;
                // Where a round pad touches an edge, tetrahedra are as flat as the gap beside them.
                if quads > 0 {
                    tally.worst = tally.worst.min(worst);
                }
                tally.pyramids += quads;
                tally.elements += mesh.element_count();
                tally.meshes += 1;

                // The same with a tie between the first body and the others, which still share faces
                if one > 0 && bodies > 2 {
                    continue;
                }
                let Ok((apart, ties)) = tied(&sample.model) else { continue };
                for order in [Order::First, Order::Second] {
                    let what = format!("{}, tied, {:?}", what, order);
                    let (_, wish) = request(order, &apart);
                    let checked = accepted(&what, &apart, &Request { ties: ties.clone(), ..wish });
                    let mesh = &checked.made.mesh;
                    assert!(mesh.ties.len() == ties.len() && mesh.parts == Some(1) && count(mesh, Shape::Pyramid5) == 0, "{}", what);
                    check_ties(&what, mesh, long);
                    tally.ties += ties.len();
                    tally.elements += mesh.element_count();
                    tally.meshes += 1;
                }
            }
        }
    }
}

/// The side that follows has at least as many nodes, and the tolerance isn't more than the sides are apart.
fn check_ties(what: &str, mesh: &Mesh, long: f64) {
    for tie in &mesh.ties {
        let on = |faces: &[u32]| {
            let faces = faces.iter().copied().collect();
            let mut nodes: Vec<u32> = mesh.facets.iter().filter(|facet| std::collections::BTreeSet::contains(&faces, &facet.face)).flat_map(|facet| facet.corners().iter().copied()).collect();
            nodes.extend(mesh_mixed::middles(mesh, &faces).into_values());
            nodes.sort_unstable();
            nodes.dedup();
            nodes
        };
        let [first, second] = [on(&tie.first), on(&tie.second)];
        assert!(first.len() >= second.len(), "{}: {} nodes follow {}", what, first.len(), second.len());
        // A chord of 30 degrees is 1.7% of the radius off its arc. All samples but the balls are flat or have a radius below a quarter of their size.
        assert!(tie.tolerance < 0.03 * long, "{}: {}", what, tie.tolerance);
    }
}

fn refusals() -> usize {
    let mut count = 0;
    let mut refuse = |what: &str, model: &Model, request: Request, reason: fault::Reason| {
        match mesh_checked(model, &request) {
            Err(Trouble::Fault(fault)) => assert!(fault.reason == reason && fault.place.is_some(), "{}: {}", what, fault),
            Err(trouble) => panic!("{}: {}", what, trouble),
            Ok(_) => panic!("{}: it was meshed", what),
        }
        count += 1;
    };
    let cube = |name: &str, x: f64| boxed(name, &[[[x, 0.0, 0.0], [x + 1.0, 1.0, 1.0]]]);
    let pair = shared(&together(&[cube("a", 0.0), cube("b", 1.0)]));
    let own = |one: usize, filling: Filling| (body(one), filling);
    refuse("hexahedra beside tetrahedra of second order", &pair, Request { order: Order::Second, fillings: vec![own(1, Filling::Hexes)], ..Request::new(0.5) }, NOT_SUPPORTED);
    let both = vec![own(0, Filling::Hexes), own(1, Filling::HexesAndWedges)];
    refuse("wedges in one body only", &pair, Request { fillings: both, ..Request::new(0.5) }, NOT_SUPPORTED);
    let apart = together(&[cube("a", 0.0), cube("b", 1.0)]);
    refuse("two bodies that touch without a word of it", &apart, Request::new(0.5), mesh_tet::COINCIDENT);
    count
}

fn main() {
    near();
    views();
    grouping();
    let mut tally = Tally { worst: 1.0, ..Tally::default() };
    mixes(&mut tally);
    assert!(tally.pyramids > 1000 && tally.worst > 0.1, "{} pyramids, the worst scaled Jacobian is {}", tally.pyramids, tally.worst);
    let refused = refusals();
    println!(
        "mixed: ok, {} meshes with {} elements, {} pyramids and {} ties, scaled Jacobians from {:.3}, {} kinds refused",
        tally.meshes, tally.elements, tally.pyramids, tally.ties, tally.worst, refused
    );
}
