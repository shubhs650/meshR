//! crates: exact fault geom_api geom_analytic size_field mesh_core skin mesh_tet optimise samples io meshcheck
//! build: release
//! The skins of sample meshes, filled with tetrahedra of several sizes and improved. Each step passes the checker, wherever
//! the model is and however its skin is numbered. What can't be filled is refused with its reason.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use exact::Point;
use fault::{Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, distance, scale};
use mesh_core::Mesh;
use mesh_tet::{Cell, GONE, Options, TOO_COARSE, Tets, Volume, fill, fill_skin};
use optimise::{Goals, optimise};
use samples::{Flat, Random, Turned, any_place, mesh_at, shuffled, skin_of};
use size_field::{Sizes, Uniform};
use skin::{Skin, Spot};

fn checked(name: &str, volume: &Volume, geometry: &dyn Geometry) -> meshcheck::Accepted {
    volume.tets.check().unwrap_or_else(|what| panic!("{}: {}", name, what));
    let mesh = volume.into_mesh(geometry).unwrap();
    match meshcheck::check(io::native(&mesh).as_bytes()) {
        Ok(accepted) => {
            // Every triangle of the skin is a facet, and there are no others.
            assert_eq!(accepted.solid.as_ref().map(|solid| solid.facets), Some(volume.skin.triangles.len()));
            accepted
        }
        Err(found) => panic!("{}: {} found, first {}", name, found.count, found.first[0]),
    }
}

/// The same before `optimise`, which takes away the elements that are all but flat. The checker looks at these last, after all of its other rules.
fn checked_before(name: &str, volume: &Volume, geometry: &dyn Geometry) {
    volume.tets.check().unwrap_or_else(|what| panic!("{}: {}", name, what));
    let mesh = volume.into_mesh(geometry).unwrap();
    assert_eq!(mesh.facets.len(), volume.skin.triangles.len());
    if let Err(found) = meshcheck::check(io::native(&mesh).as_bytes()) {
        let other = found.first.iter().find(|refusal| refusal.reason != "flat-element");
        assert!(other.is_none(), "{}: {} found, among them {}", name, found.count, other.unwrap());
    }
}

/// Small at one point, and larger with the distance from it
struct Graded {
    at: Vector,
    least: f64,
}

impl Sizes for Graded {
    fn at(&self, point: Vector) -> f64 {
        self.least + 0.3 * distance(self.at, point)
    }
}

/// The smallest angle of each mesh after `optimise`, and how many nodes recovery took
struct Found {
    angles: Vec<f64>,
    elements: usize,
    splits: usize,
    inner: usize,
    nodes: usize,
    /// How many meshes had edges to compare with the size
    even: usize,
}

/// Fills one skin, and fills it with nodes inside and improves it.
fn run(name: &str, skin: Skin, geometry: &dyn Geometry, sizes: &dyn Sizes, found: &mut Found) {
    let nodes = skin.nodes.len();
    let plain = fill_skin(geometry, skin.clone()).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    checked_before(name, &plain, geometry);
    found.splits += plain.recovery.splits;
    found.inner += plain.recovery.inner;
    found.nodes += nodes;
    assert_eq!(plain.skin.nodes.len(), nodes + plain.recovery.splits);
    assert!(plain.skin.nodes[..nodes] == skin.nodes[..]);
    // What a split adds is on the true curve or surface.
    for node in nodes..plain.skin.nodes.len() {
        let at = plain.skin.position(node as u32);
        let away = match plain.skin.spots[node] {
            Spot::Edge(edge, _) => geometry.project_to_edge(edge, at).distance,
            Spot::Face(face, _) => geometry.project_to_face(face, at).distance,
            _ => panic!("{}: a new node is on no edge or face", name),
        };
        assert!(away < 1e3 * plain.skin.frame.step(), "{}: a new node is {} away from its surface", name, away);
    }

    let volume_skin = skin.clone();
    let mut volume = fill(geometry, skin, sizes, Options::default()).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    checked_before(name, &volume, geometry);
    // Where the skin has edges of about that size, too. Shorter ones have shorter ones next to them.
    let is_even = volume.skin.triangles.iter().all(|triangle| {
        let [a, b, c] = triangle.nodes.map(|node| volume.skin.position(node));
        [[a, b], [b, c], [c, a]].iter().all(|&[from, to]| distance(from, to) > 0.4 * sizes.at(from))
    });
    // Away from the skin and from what recovery added, edges have the wanted length.
    let first = plain.tets.nodes().len() as u32;
    let place = |node: u32| volume.skin.frame.position(volume.tets.node(node));
    if is_even {
        found.even += 1;
        for tet in volume.tets.all() {
            let corners = volume.tets.corners(tet);
            if corners.iter().any(|&node| node < first) {
                continue;
            }
            let middle = scale(corners.iter().fold([0.0; 3], |sum, &node| geom_api::vector::add(sum, place(node))), 0.25);
            for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
                let part = distance(place(corners[i]), place(corners[j])) / sizes.at(middle);
                assert!(0.45 < part && part < 2.0, "{}: an edge is {} times the wanted size", name, part);
            }
        }
    }

    // The same again gives the same.
    if nodes < 1000 {
        let again = fill(geometry, volume_skin, sizes, Options::default()).unwrap();
        assert!(io::native(&again.into_mesh(geometry).unwrap()) == io::native(&volume.into_mesh(geometry).unwrap()));
    }

    let before = volume.clone();
    // A little of it makes nothing worse either, when there is no time to mend it again.
    for rounds in [[0, 0], [1, 0], [0, 1]] {
        let mut volume = before.clone();
        let outcome = optimise(&mut volume, Goals { rounds, ..Goals::default() });
        assert!(outcome.worst[1] >= outcome.worst[0], "{} after {:?}: {:?}", name, rounds, outcome);
    }
    let outcome = optimise(&mut volume, Goals::default());
    let accepted = checked(name, &volume, geometry);
    assert!(outcome.worst[1] >= outcome.worst[0], "{}: {:?}", name, outcome);
    assert!(volume.skin.triangles == before.skin.triangles && volume.skin.nodes == before.skin.nodes);
    assert!(volume.tets.nodes()[..volume.skin.nodes.len()] == volume.skin.nodes[..]);
    // The checker sees the same as the outcome says.
    let angle = accepted.solid.unwrap().quality.smallest_angle.value.min(180.0 - accepted.solid.unwrap().quality.largest_angle.value);
    assert!((angle.to_radians().sin() - outcome.worst[1]).abs() < 1e-9, "{}: {} and {:?}", name, angle, outcome);
    found.angles.push(angle);
    found.elements += accepted.elements;
}

/// The name, the wanted size, the least of the smallest angles after `optimise`, and how to make it. The skins of the cylinder,
/// flat and thin shapes and the sharp wedges have no better angles themselves, or almost.
type Case = (&'static str, f64, f64, Box<dyn Fn() -> (Mesh, Box<dyn Geometry>) + Send + Sync>);

fn cases() -> Vec<Case> {
    fn case<G: Geometry + 'static>(name: &'static str, size: f64, least: f64, make: impl Fn() -> (Mesh, G) + Send + Sync + 'static) -> Case {
        (name, size, least, Box::new(move || { let (mesh, model) = make(); (mesh, Box::new(model)) }))
    }
    vec![
        case("block of 6", 1.0, 15.0, || samples::block_model(1, [1.0, 2.0, 3.0])),
        case("block", 0.4, 12.0, || samples::block_model(5, [1.0, 2.0, 3.0])),
        case("cube", 0.17, 12.0, || samples::block_model(6, [1.0; 3])),
        // Its nodes are numbered in rows, and the skin's diagonals are all the same.
        case("cube in rows", 0.1, 15.0, || samples::block_model(15, [1.0; 3])),
        case("flat block", 0.2, 0.2, || samples::block_model(6, [1.0, 1.0, 0.03])),
        case("hollow block", 0.4, 12.0, || samples::hollow_block_model(3)),
        case("coarse cylinder", 0.6, 12.0, || samples::cylinder_model(2)),
        case("cylinder", 0.2, 2.0, || samples::cylinder_model(6)),
        case("coarse ball", 0.5, 18.0, || samples::ball_model(2)),
        case("ball", 0.14, 12.0, || samples::ball_model(8)),
        case("hollow ball", 0.25, 12.0, || samples::hollow_ball_model(5, 0.6, 2)),
        case("thin hollow ball", 0.1, 12.0, || samples::hollow_ball_model(12, 0.98, 1)),
        case("coarse thin hollow ball", 0.3, 5.0, || samples::hollow_ball_model(5, 0.98, 1)),
        case("thin tube", 0.1, 2.5, || samples::tube_model([64, 1, 24], 0.99, 3.0)),
        case("coarse thin tube", 0.3, 0.3, || samples::tube_model([24, 1, 8], 0.99, 3.0)),
        case("ring", 0.25, 12.0, || samples::ring_model(4)),
        case("two blocks", 0.2, 15.0, || samples::two_blocks_model(4)),
        case("wedge of 30 degrees", 0.2, 15.0, || samples::wedge_model(5, 30.0)),
        case("wedge of 10 degrees", 0.2, 8.0, || samples::wedge_model(5, 10.0)),
        case("wedge of 1 degree", 0.2, 0.7, || samples::wedge_model(5, 1.0)),
    ]
}

fn run_case((name, size, least, make): &Case, random: &mut Random) -> Found {
    let mut found = Found { angles: Vec::new(), elements: 0, splits: 0, inner: 0, nodes: 0, even: 0 };
    let (mesh, model) = make();
    run(name, skin_of(&mesh, model.as_ref()), model.as_ref(), &Uniform(*size), &mut found);
    for round in 0..3 {
        let place = any_place(random);
        let (mesh, model) = make();
        let model = Turned::new(model, place);
        let mesh = mesh_at(&mesh, &model, &place);
        let skin = shuffled(&skin_of(&mesh, &model), random);
        let corner = skin.position(random.below(skin.nodes.len()) as u32);
        match round {
            0 => run(name, skin, &model, &Uniform(*size), &mut found),
            // Much finer than the skin, and much coarser
            1 => run(name, skin, &model, &Graded { at: corner, least: 0.3 * size }, &mut found),
            _ => run(name, skin, &model, &Uniform(20.0 * size), &mut found),
        }
    }
    assert!(found.angles.iter().all(|angle| angle >= least), "{}: {:?}", name, found.angles);
    found
}

/// Eight corners of a box, and its faces counterclockwise seen from outside
fn box_at(low: Vector, high: Vector) -> (Vec<Vector>, Vec<Vec<usize>>) {
    let points = (0..8).map(|k: usize| [0, 1, 2].map(|axis| if k >> axis & 1 == 1 { high[axis] } else { low[axis] })).collect();
    let faces = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    (points, faces.iter().map(|face| face.to_vec()).collect())
}

/// Boxes as one skin, with a body for each list of faces and whether their fronts are outside
fn boxes(all: &[[Vector; 2]], bodies: Vec<Vec<(usize, bool)>>) -> (Flat, Skin) {
    let (mut points, mut faces) = (Vec::new(), Vec::new());
    for &[low, high] in all {
        let first = points.len();
        let (more, sides) = box_at(low, high);
        points.extend(more);
        faces.extend(sides.into_iter().map(|face| face.into_iter().map(|k| k + first).collect::<Vec<usize>>()));
    }
    let model = Flat::new(points.clone(), faces.clone(), bodies);
    let [low, high] = model.bounds();
    let mut skin = Skin::new(mesh_core::Frame::around(low, high).unwrap());
    let vertices: Vec<_> = model.topology().vertices.ids().collect();
    for (k, &point) in points.iter().enumerate() { skin.add_node(point, skin::Spot::Vertex(vertices[k])).unwrap(); }
    for (face, corners) in model.topology().faces.ids().zip(&faces) {
        let [a, b, c, d] = [0, 1, 2, 3].map(|k| corners[k] as u32);
        for nodes in [[a, b, c], [a, c, d]] { skin.triangles.push(skin::Triangle { nodes, face }); }
    }
    for edge in model.topology().edges.ids() {
        let ends = model.topology().edges[edge].ends.unwrap().map(|end| vertices.iter().position(|&vertex| vertex == end).unwrap() as u32);
        skin.segments.push(skin::Segment { nodes: ends, edge });
    }
    (model, skin)
}

/// Two boxes, as one skin of 24 triangles
fn two_boxes(one: [Vector; 2], other: [Vector; 2], bodies: Vec<Vec<(usize, bool)>>) -> (Flat, Skin) {
    boxes(&[one, other], bodies)
}

/// A flat box with pyramids on some of its narrow sides that have one top in the middle. On all four they part the tetrahedra above the top from those below, and it has to stay.
/// With three it moves.
fn one_top() {
    for count in [3, 4] {
        let (model, skin) = boxes(&[[[-1.0, -1.0, -0.2], [1.0, 1.0, 0.2]]], vec![(0..6).map(|face| (face, true)).collect()]);
        let mut volume = fill_skin(&model, skin).unwrap();
        let (tets, start) = (&mut volume.tets, Point::new(0, 0, 1 << 35).unwrap());
        let old: Vec<u32> = tets.all().collect();
        let top = tets.add_node(start);
        let with_top = |tets: &Tets, [a, b, c]: [u32; 3]| if tets.sign(a, b, c, top) > 0 { [a, b, c, top] } else { [a, c, b, top] };
        let new: Vec<[u32; 4]> = volume.skin.triangles.iter().map(|triangle| with_top(tets, triangle.nodes)).collect();
        assert!(tets.replace(&old, &new));
        let filled = tets.filled().to_vec();
        let mut cells = Vec::new();
        // Each face has two triangles, one after the other: a b c and a c d.
        for side in 0..count {
            filled[2 * side..][..2].iter().for_each(|&tet| tets.set_tag(tet, GONE));
            let [[a, b, c], [_, _, d]] = [0, 1].map(|k| volume.skin.triangles[2 * side + k].nodes);
            let is_forth = tets.sign(a, b, c, top) > 0;
            cells.push(Cell { nodes: if is_forth { vec![a, b, c, d, top] } else { vec![a, d, c, b, top] }, tag: 0 });
        }
        volume.take_out(cells);
        optimise(&mut volume, Goals::default());
        let tets = &volume.tets;
        for corners in tets.all().map(|tet| tets.corners(tet)) {
            let [a, b, c, d] = corners;
            assert!(tets.sign(a, b, c, d) > 0, "{} pyramids: {:?} is turned over", count, corners);
        }
        assert_eq!(tets.node(8) == start, count == 4, "{} pyramids", count);
    }
}

fn reason(geometry: &dyn Geometry, skin: Skin, sizes: &dyn Sizes, options: Options) -> Result<usize, Reason> {
    fill(geometry, skin, sizes, options).map(|volume| volume.tets.count()).map_err(|fault| fault.reason)
}

/// What can't be filled
fn refused() -> usize {
    let mut count = 0;
    let mut expect = |what: &str, found: Result<usize, Reason>, reasons: &[Reason]| {
        let is_expected = matches!(&found, Err(reason) if reasons.contains(reason));
        assert!(is_expected, "{}: {:?}", what, found.map_err(|reason| reason.0));
        count += 1;
    };
    let every = |first: usize, out: bool| (first..first + 6).map(move |face| (face, out));
    let whole = [[0.0; 3], [3.0; 3]];
    let (one, all) = (Uniform(1.0), Options::default());
    // The reason is the same for whatever numbers the nodes have.
    let mut random = Random(9);
    let mut always = |model: &dyn Geometry, skin: &Skin| {
        for _ in 0..100 {
            let skin = shuffled(skin, &mut random);
            let Err(fault) = fill(model, skin.clone(), &Uniform(1.0), Options::default()) else { panic!("filled") };
            if fault.reason != mesh_tet::SKIN_CROSSES { return Err(fault.reason); }
            // It names a node that there is, or one that a split added.
            assert!(matches!(fault.subject, Subject::Node(node) if node < 2000) && fault.place.is_some(), "{}", fault);
        }
        reason(model, skin.clone(), &Uniform(1.0), Options::default())
    };

    let inside = [[1.0; 3], [2.0; 3]];
    let hollow = || vec![every(0, true).chain(every(6, false)).collect::<Vec<_>>()];
    let (model, skin) = two_boxes(whole, inside, hollow());
    let good = reason(&model, skin.clone(), &one, all).unwrap_or_else(|reason| panic!("{}", reason.0));
    assert!(good > 24);
    let mut open = skin.clone();
    open.triangles.remove(3);
    expect("a triangle is missing outside", reason(&model, open, &one, all), &[mesh_tet::OPEN_SKIN]);
    let mut open = skin.clone();
    open.triangles.remove(15);
    expect("a triangle is missing inside", reason(&model, open, &one, all), &[mesh_tet::OPEN_SKIN]);
    let mut turned = skin.clone();
    turned.triangles[5].nodes.swap(0, 1);
    expect("a triangle is turned around", reason(&model, turned, &one, all), &[mesh_tet::SIDES_DISAGREE]);
    let mut twice = skin.clone();
    twice.nodes[9] = twice.nodes[8];
    expect("two nodes in one place", reason(&model, twice, &one, all), &[mesh_tet::COINCIDENT]);
    expect("too many elements", reason(&model, skin.clone(), &Uniform(0.1), Options { limit: 1000 }), &[mesh_tet::TOO_MANY]);
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        expect("no size", reason(&model, skin.clone(), &Uniform(size), all), &[mesh_tet::BAD_SIZE]);
    }
    // The inside of a cavity's faces is taken for material, as filling from outside would not notice.
    let (model, skin) = two_boxes(whole, inside, vec![every(0, true).chain(every(6, true)).collect()]);
    expect("a cavity inside out", reason(&model, skin, &one, all), &[mesh_tet::SIDES_DISAGREE]);
    let (model, skin) = two_boxes(whole, inside, vec![every(0, false).chain(every(6, true)).collect()]);
    expect("material outside", reason(&model, skin, &one, all), &[mesh_tet::SIDES_DISAGREE]);
    let through = [[1.0, 1.0, 2.0], [2.0, 2.0, 4.0]];
    let (model, skin) = two_boxes(whole, through, hollow());
    expect("a cavity through the wall", always(&model, &skin), &[mesh_tet::SKIN_CROSSES]);
    let (model, skin) = two_boxes(whole, through, vec![every(0, true).collect(), every(6, true).collect()]);
    expect("two bodies in one place", always(&model, &skin), &[mesh_tet::SKIN_CROSSES]);
    // A box on another without sharing the face: its corners are on the other's face, but not among its nodes.
    let (model, skin) = two_boxes(whole, [[1.0, 1.0, 3.0], [2.0, 2.0, 4.0]], vec![every(0, true).collect(), every(6, true).collect()]);
    expect("two bodies that touch but share nothing", always(&model, &skin), &[mesh_tet::SKIN_CROSSES]);
    count
}

/// The triangles beside each side
fn beside(skin: &Skin) -> HashMap<[u32; 2], Vec<usize>> {
    let mut sides: HashMap<[u32; 2], Vec<usize>> = HashMap::new();
    for (number, triangle) in skin.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (triangle.nodes[k], triangle.nodes[(k + 1) % 3]);
            sides.entry([a.min(b), a.max(b)]).or_default().push(number);
        }
    }
    sides
}

/// The quadrilateral a, b, c, d of two triangles whose common side is the one from a to c, if they can take the other diagonal
fn quad(skin: &Skin, one: usize, k: usize, sides: &HashMap<[u32; 2], Vec<usize>>) -> Option<(usize, [u32; 4])> {
    let nodes = skin.triangles[one].nodes;
    let (a, c, d) = (nodes[k], nodes[(k + 1) % 3], nodes[(k + 2) % 3]);
    let users = &sides[&[a.min(c), a.max(c)]];
    let other = users.iter().copied().find(|&other| other != one)?;
    if users.len() != 2 || skin.triangles[other].face != skin.triangles[one].face {
        return None;
    }
    let b = skin.triangles[other].nodes.into_iter().find(|&node| node != a && node != c)?;
    let is_there = sides.contains_key(&[b.min(d), b.max(d)]);
    let corners = [a, b, c, d];
    skin::turn(corners.map(|node| skin.position(node)))?;
    if is_there { None } else { Some((other, corners)) }
}

/// The skin with many of its diagonals turned at random, and most of its triangles in pairs that may turn once more
fn mixed_up(skin: &Skin, random: &mut Random) -> Skin {
    let mut skin = skin.clone();
    let count = skin.triangles.len();
    for round in 0..4 {
        let mut sides = beside(&skin);
        let mut is_used = vec![false; count];
        for one in 0..count {
            let k = random.below(3);
            let found = if is_used[one] || round < 3 && random.below(2) == 0 { None } else { quad(&skin, one, k, &sides) };
            let Some((other, [a, b, c, d])) = found.filter(|found| !is_used[found.0]) else { continue };
            is_used[one] = true;
            is_used[other] = true;
            if round < 3 {
                skin.triangles[one].nodes = [b, c, d];
                skin.triangles[other].nodes = [b, d, a];
                // No other quadrilateral may take the same diagonal now.
                sides.insert([b.min(d), b.max(d)], vec![one, other]);
            } else {
                skin.pairs.push([a, b, c, d]);
            }
        }
    }
    skin
}

/// Skins of quadrilaterals, whose diagonals may be either one, and hardly any are those that tetrahedra would have. Bringing them back breaks up some of the pairs.
/// The faces are flat, since on others a diagonal changes the area.
fn pairs() -> usize {
    let shapes: [(&str, fn() -> (Mesh, Box<dyn Geometry>)); 4] = [
        ("flat pairs", || { let (mesh, model) = samples::block_model(6, [1.0, 1.0, 0.03]); (mesh, Box::new(model)) }),
        ("pairs on a cube", || { let (mesh, model) = samples::block_model(6, [1.0; 3]); (mesh, Box::new(model)) }),
        ("pairs on a block", || { let (mesh, model) = samples::block_model(8, [1.0, 2.0, 3.0]); (mesh, Box::new(model)) }),
        ("pairs on a hollow block", || { let (mesh, model) = samples::hollow_block_model(3); (mesh, Box::new(model)) }),
    ];
    let mut count = 0;
    for (name, make) in shapes {
        let mut random = Random(317);
        for round in 0..60 {
            let place = any_place(&mut random);
            let (mesh, model) = make();
            let model = Turned::new(model, place);
            let skin = shuffled(&skin_of(&mesh_at(&mesh, &model, &place), &model), &mut random);
            let skin = mixed_up(&skin, &mut random);
            assert!(5 * skin.pairs.len() > skin.triangles.len(), "{}: only {} pairs", name, skin.pairs.len());
            match fill_skin(&model, skin) {
                Ok(volume) => {
                    checked_before(name, &volume, &model);
                    count += 1;
                }
                // Some of these skins are too bad to be mended by new nodes.
                Err(fault) => assert_eq!(fault.reason, TOO_COARSE, "{} {}: {}", name, round, fault),
            }
        }
    }
    assert!(count > 230, "only {} of 240 skins of pairs are filled", count);
    count
}

/// In a wedge of 1 degree the skin allows elements of 1 degree, but a node inside takes half of that. So this tells whether
/// `optimise` finds the way without one, whatever the numbers and the place. Returns the smallest angles.
fn thin_wedges() -> Vec<f64> {
    let mut random = Random(5);
    let angle = |_| {
        let place = any_place(&mut random);
        let (mesh, model) = samples::wedge_model(5, 1.0);
        let model = Turned::new(Box::new(model), place);
        let skin = shuffled(&skin_of(&mesh_at(&mesh, &model, &place), &model), &mut random);
        let mut volume = fill_skin(&model, skin).unwrap();
        optimise(&mut volume, Goals::default());
        checked("thin wedge", &volume, &model).solid.unwrap().quality.smallest_angle.value
    };
    (0..12).map(angle).collect()
}

fn main() {
    one_top();
    let refusals = refused();
    let wedges = thread::spawn(thin_wedges);
    let pairs = thread::spawn(pairs);
    let cases = Arc::new(cases());
    let next = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (cases, next) = (cases.clone(), next.clone());
            thread::spawn(move || {
                let mut done = Vec::new();
                loop {
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    if k >= cases.len() { return done; }
                    done.push((k, run_case(&cases[k], &mut Random(k as u64 + 1))));
                }
            })
        })
        .collect();
    let mut done = Vec::new();
    for thread in threads {
        let Ok(some) = thread.join() else { unreachable!() };
        done.extend(some);
    }
    done.sort_by_key(|&(k, _)| k);
    let (mut elements, mut splits, mut nodes) = (0, 0, 0);
    for (k, found) in &done {
        elements += found.elements;
        splits += found.splits;
        nodes += found.nodes;
        println!("  {:24} smallest angles {:5.2?}, {} elements, {} splits and {} nodes inside for {} nodes, {} even", cases[*k].0, found.angles, found.elements, found.splits, found.inner, found.nodes, found.even);
    }
    let Ok(angles) = wedges.join() else { unreachable!() };
    println!("  12 more wedges of 1 degree smallest angles {:.2?}", angles);
    assert!(angles.iter().all(|&angle| angle > 0.7));
    // A split changes the skin, and with it what others have made of it. Skins as good as these hardly need any.
    assert!(1000 * splits < nodes, "{} splits for {} nodes", splits, nodes);
    let Ok(pairs) = pairs.join() else { unreachable!() };
    println!(
        "mesh_tet and optimise: ok, {} meshes with {} elements, {} splits for {} nodes, {} skins of pairs, {} refusals", 8 * done.len(), elements, splits, nodes, pairs, refusals
    );
}
