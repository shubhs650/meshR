//! crates: arena exact fault geom_api geom_shape geom_model virtual_topo prep assembly mesh_core skin survey mesh_tet mesh_mixed pipeline io meshcheck checked model_samples
//! build: release
//! Bodies of several families in one mesh: groups, views, pyramids, and ties that the mesh gets.

use std::collections::BTreeSet;

use arena::Id;
use assembly::{Side, share, tie, tolerance_of};
use checked::{Checked, Trouble, mesh_checked};
use fault::{BODIES_OVERLAP, Fault, NOT_SUPPORTED, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub};
use geom_api::{Body, Geometry, View};
use geom_model::Model;
use mesh_core::{Entity, Facet, Frame, Measure, Mesh, Region, Shape};
use mesh_mixed::{Near, Parts, Taken, Tied, groups};
use model_samples::{alone, bar, boxed, holed, hollowed, together, touching, whole_ball};
use pipeline::{Filling, Order, Request, Steps, TOO_CLOSE};
use prep::Work;
use skin::Skin;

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
    assert_eq!(list(groups(&row, &[1, 1, 1, 1], &[], &[])), [(1, vec![0, 1, 2, 3])]);
    assert_eq!(list(groups(&row, &[2, 0, 2, 1], &[], &[])), [(0, vec![1]), (1, vec![3]), (2, vec![0, 2])]);
    assert_eq!(Parts::new(&row, 0, &[]).count(), 4);
    assert_eq!(Parts::new(&shared(&row), 0, &[]).count(), 2);

    // The middle one is tied to both of the others, which may be together.
    let mut work = Work::new(row.clone(), Vec::new());
    let side = |bodies: &[usize]| Side { bodies: bodies.to_vec(), faces: Vec::new() };
    tie(&mut work, [&side(&[1]), &side(&[0, 2])], tolerance_of(&row)).unwrap();
    let numbers = |side: &Vec<usize>| side.iter().map(|&face| face as u32).collect::<Vec<u32>>();
    let ties: Vec<Tied> = work.ties().iter().map(|tie| Tied { sides: tie.sides.each_ref().map(numbers), tolerance: tie.tolerance }).collect();
    assert_eq!(ties.len(), 2);
    assert_eq!(list(groups(work.model(), &[1; 4], &ties, &[])), [(1, vec![0, 2, 3]), (1, vec![1])]);
    assert_eq!(list(groups(work.model(), &[1, 0, 1, 1], &ties, &[])), [(0, vec![1]), (1, vec![0, 2, 3])]);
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

    // Two that have nothing but a corner in common are meshed together, since they need the same node there.
    let cube_at = |name: &str, at: Vector| boxed(name, &[[at, at.map(|x| x + 1.0)]]);
    let around = shared(&together(&[boxed("middle", &[[[0.0; 3], [2.0, 2.0, 2.0]]]), cube_at("a", [1.0, 1.0, 2.0]), cube_at("b", [2.0, 0.0, 1.0])]));
    let own = [1, 2].map(|one| View::new(&around, &[body(one)]));
    let has = |view: &View, vertex| view.own_vertex(vertex).is_some();
    assert!(around.topology().vertices.ids().any(|vertex| own.iter().all(|view| has(view, vertex))), "they have a corner in common");
    assert!(!around.topology().edges.ids().any(|edge| own.iter().all(|view| view.own_edge(edge).is_some())), "they have no edge in common");
    assert_eq!(list(groups(&around, &[2, 0, 0], &[], &[])), [(0, vec![1, 2]), (2, vec![0])]);

    // A sheet of two faces that have nothing in common falls apart, and a solid doesn't: its cavity belongs to it.
    let two = alone("two", &|maker| {
        for z in [0.0, 1.0] {
            maker.flat("plate", &[[0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z]], Vec::new());
        }
        maker.body("two", geom_api::BodyKind::Sheet, &[]);
    });
    assert_eq!(Parts::new(&two, 0, &[]).count(), 2);
    assert_eq!(Parts::new(&hollowed("block", [2.0; 3], [1.0; 3], 0.5), 0, &[]).count(), 1);

    // The last two share a face, so they stay together, and the first one is tied to one of them.
    let (model, ties) = tied(&together(&[cube("a", 0.0), cube("b", 1.0), cube("c", 2.0)])).unwrap();
    assert_eq!(list(groups(&model, &[0; 3], &ties, &[])), [(0, vec![0]), (0, vec![1, 2])]);
}

/// What a mesh of one body leaves for the next one, and that a loss of it is noticed
fn taken() {
    let model = shared(&together(&[boxed("a", &[[[0.0; 3], [1.0; 3]]]), boxed("b", &[[[0.0, 0.0, 1.0], [1.0, 1.0, 2.0]]])]));
    for (filling, pairs) in [(Filling::Tets, false), (Filling::Hexes, true)] {
        let mesh = accepted("two cubes", &model, &Request { filling, ..Request::new(0.4) }).made.mesh;
        let view = View::new(&model, &[body(1)]);
        let mut skin = Skin::new(mesh.frame.clone());
        let taken = Taken::from(&mesh, &view, &mut skin);
        assert!(!skin.triangles.is_empty() && skin.pairs.is_empty() != pairs, "{:?}: {} triangles, {} pairs", filling, skin.triangles.len(), skin.pairs.len());
        assert_eq!(taken.lost(&skin), None);
        for place in 0..skin.triangles.len() {
            let mut other = skin.clone();
            let gone = other.triangles.remove(place);
            let mut gone = gone.nodes;
            gone.sort_unstable();
            assert_eq!(taken.lost(&other), Some(gone), "{:?}: triangle {}", filling, place);
        }
        // A pyramid needs tetrahedra behind it, and not the hexahedron on whose side it would stand.
        if let Some(quad) = mesh.facets.iter().find_map(|facet| <[u32; 4]>::try_from(facet.corners()).ok()) {
            let fault = mesh_mixed::pyramids(&mesh, &[quad]).err().expect("there is a hexahedron");
            assert!(fault.reason == mesh_mixed::NO_PYRAMID && fault.detail.contains("more than tetrahedra"), "{}", fault);
        } else {
            assert_eq!(filling, Filling::Tets);
        }
    }
}

/// What follows something already can't be on the first side of a tie, even if it has more nodes.
fn held_sides() {
    let (model, ties) = tied(&together(&[boxed("a", &[[[0.0; 3], [1.0; 3]]]), boxed("b", &[[[0.0, 0.0, 1.0], [1.0, 1.0, 2.0]]])])).unwrap();
    let mut wish = Request { ties: ties.clone(), ..Request::new(0.5) };
    let fine = Id::new(ties[0].sides[0][0] as usize);
    wish.wishes.faces.push((fine, 0.1));
    let mesh = accepted("two cubes", &model, &wish).made.mesh;
    assert_eq!(mesh.ties[0].first, [fine.number()], "the finer side follows");
    let nodes = |face: u32| mesh.facets.iter().filter(|facet| facet.face == face).flat_map(|facet| facet.corners().iter().copied()).collect::<BTreeSet<u32>>();
    let [one, other] = [mesh.ties[0].first[0], mesh.ties[0].second[0]];
    for (held, first) in [(BTreeSet::new(), one), (nodes(one), other), (nodes(other), one)] {
        let mut again = mesh.clone();
        again.ties.clear();
        mesh_mixed::tie(&mut again, &ties, &held);
        assert_eq!(again.ties[0].first, [first], "with {} nodes that follow something", held.len());
    }
}

/// Six times the volume of all elements
fn volume_of(mesh: &Mesh) -> f64 {
    let tet = |[a, b, c, d]: [Vector; 4]| {
        let [x, y, z] = [b, c, d].map(|at| sub(at, a));
        dot(cross(x, y), z)
    };
    let of = |nodes: &[u32]| match nodes.iter().map(|&node| mesh.position(node)).collect::<Vec<Vector>>()[..] {
        [a, b, c, d] => tet([a, b, c, d]),
        // The mean of both ways to divide the base
        [a, b, c, d, top] => 0.5 * (tet([a, b, c, top]) + tet([a, c, d, top]) + tet([b, c, d, top]) + tet([b, d, a, top])),
        _ => panic!("{:?} is another element", nodes),
    };
    mesh.blocks().iter().flat_map(|block| (0..block.len()).map(|element| of(block.nodes(element)))).sum()
}

/// Pyramids on a bent quadrilateral, with an edge along its ridge or along its valley. In the first case a tetrahedron of its four corners lies on it.
fn bent() {
    let frame = Frame::around([-2.0; 3], [2.0; 3]).unwrap();
    for bend in [0.1, 0.02, -0.1] {
        let mut mesh = Mesh::new(frame.clone());
        let places = [[-1.0, -1.0, bend], [1.0, -1.0, -bend], [1.0, 1.0, bend], [-1.0, 1.0, -bend], [0.1, 0.2, -1.0]];
        let [p, q, r, s, tip] = places.map(|at| mesh.add_node(frame.snap(at).unwrap()));
        let region = mesh.add_region(Region { entity: Entity::Body(0), body: 0, material: 0, section: 0 });
        let tets = if bend > 0.0 { vec![[p, q, r, s], [q, tip, r, s], [q, p, tip, s]] } else { vec![[p, q, r, tip], [p, r, s, tip]] };
        for mut tet in tets {
            let at = tet.map(|node| mesh.nodes()[node as usize]);
            if exact::orient(at[0], at[1], at[2], at[3]) < 0 {
                tet.swap(0, 1);
            }
            mesh.add_element(Shape::Tet4, &tet, region);
        }
        let mut facets = vec![[p, q, r], [p, r, s]];
        facets.extend([[p, q], [q, r], [r, s], [s, p]].map(|[a, b]| [b, a, tip]));
        mesh.facets = facets.into_iter().enumerate().map(|(face, nodes)| Facet::triangle(nodes, face.max(1) as u32, None, Some(0))).collect();
        mesh.measures = vec![Measure { entity: Entity::Body(0), value: 1.0, difference: 0.25, allowance: 0.0 }];
        let made = mesh_mixed::pyramids(&mesh, &[[p, q, r, s]]).unwrap_or_else(|fault| panic!("bent by {}: {}", bend, fault));
        assert_eq!([count(&made, Shape::Pyramid5), count(&made, Shape::Tet4)], [1, 4], "bent by {}", bend);
        assert!(made.facets.len() == 5 && made.facets[0].corners() == [p, q, r, s], "{:?}", made.facets);
        let more = (volume_of(&made) - volume_of(&mesh)) / 6.0;
        assert!((made.measures[0].difference - 0.25 - more).abs() < 1e-9 && more.abs() > 0.01 * bend.abs(), "bent by {}: {} and {}", bend, made.measures[0].difference, more);
    }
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
                    let is_swept = pipeline::strain(model, body(one), size, Steps::Even).is_ok_and(|strain| strain < 2.0);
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
            let mut nodes: Vec<u32> = mesh.facets.iter().filter(|facet| BTreeSet::contains(&faces, &facet.face)).flat_map(|facet| facet.corners().iter().copied()).collect();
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
    refuse("two bodies that touch without a word of it", &apart, Request::new(0.5), TOO_CLOSE);
    let block = || boxed("block", &[[[0.0; 3], [2.0, 2.0, 1.0]]]);
    let plate = || holed("plate", [2.0, 2.0, 1.0], [1.0, 1.0], 0.5);
    let own = |radius: f64| bar("bar", [1.0, 1.0, -0.4], radius, 2.0);
    refuse("two blocks that touch in a corner", &together(&[block(), boxed("other", &[[[2.0, 2.0, 1.0], [3.0; 3]]])]), Request::new(0.3), TOO_CLOSE);
    refuse("a bar as wide as its hole", &together(&[plate(), own(0.5)]), Request::new(0.3), TOO_CLOSE);
    refuse("a bar through a block", &together(&[block(), own(0.3)]), Request::new(0.3), BODIES_OVERLAP);
    refuse("a bar a little wider than its hole", &together(&[plate(), own(0.502)]), Request::new(0.3), BODIES_OVERLAP);
    refuse("a ball that goes a little into a block", &together(&[block(), whole_ball("ball", [1.0, 1.0, 1.49], 0.5)]), Request::new(0.3), BODIES_OVERLAP);
    count
}

/// Bodies with a narrow gap between them. The triangles beside it have to be small enough to stay on their own sides.
fn gaps() -> usize {
    let mut count = 0;
    for gap in [0.1, 0.02, 0.004, 0.0008] {
        // Seen from a hole, from a bar, and from both sides of a slit in one body
        let plate = holed("plate", [2.0, 2.0, 1.0], [1.0, 1.0], 0.5);
        let close = together(&[plate.clone(), bar("bar", [1.0, 1.0, -0.4], 0.5 - gap, 2.0)]);
        let aside = together(&[plate, bar("bar", [1.0 + 0.1 - gap, 1.0, -0.4], 0.4, 2.0)]);
        let ball = together(&[boxed("block", &[[[0.0; 3], [2.0, 2.0, 1.0]]]), whole_ball("ball", [1.0, 1.0, 1.5 + gap], 0.5)]);
        for (what, model) in [("a bar in a hole", close), ("a bar that is aside in its hole", aside), ("a ball above a block", ball)] {
            for order in [Order::First, Order::Second] {
                let request = Request { order, ..Request::new(0.3) };
                let what = format!("{} with a gap of {}, {:?}", what, gap, order);
                mesh_checked(&model, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
                count += 1;
            }
        }
    }
    count
}

fn main() {
    near();
    views();
    grouping();
    taken();
    held_sides();
    bent();
    let mut tally = Tally { worst: 1.0, ..Tally::default() };
    mixes(&mut tally);
    assert!(tally.pyramids > 1000 && tally.worst > 0.1, "{} pyramids, the worst scaled Jacobian is {}", tally.pyramids, tally.worst);
    let refused = refusals();
    let narrow = gaps();
    println!(
        "mixed: ok, {} meshes with {} elements, {} pyramids and {} ties, scaled Jacobians from {:.3}, {} with narrow gaps, {} kinds refused",
        tally.meshes, tally.elements, tally.pyramids, tally.ties, tally.worst, narrow, refused
    );
}
