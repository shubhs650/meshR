//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep assembly partition mesh_hex mesh_core survey pipeline checked meshcheck job model_samples
//! build: release
//! Vertices that solids lack across from others. What is missing is worked out by hand, and the solids are filled with hexahedra afterwards.

use arena::Id;
use assembly::{share, tolerance_of};
use checked::mesh_checked;
use fault::{Fault, Subject};
use geom_api::vector::{Vector, distance};
use geom_api::{Body, Edge, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};
use mesh_core::Shape;
use model_samples::{Side, X, Z, alone, bar, boxed, changed, cylinder, place, plane, reversed, together, volume};
use partition::{NO_CUTS, WORK, cut_corners, decompose};
use pipeline::{Filling, Lack, Order, Request, Steps};
use prep::Work;
use survey::Wishes;

/// A solid with vertices on some of its edges, each at a part of the way between the edge's ends
fn parted(model: Model, at: &[(Vector, Vector, f64)]) -> Model {
    let mut draft = model.draft();
    for &(from, to, part) in at {
        let is_it = |edge: &usize| {
            let ends = draft.edges[*edge].ends.map(|end| draft.vertices[end].point);
            [[from, to], [to, from]].iter().any(|wanted| (0..2).all(|k| distance(ends[k], wanted[k]) < 1e-9))
        };
        let edge = (0..draft.edges.len()).find(is_it).expect("there is such an edge");
        let point = [0, 1, 2].map(|k| from[k] + part * (to[k] - from[k]));
        let t = draft.edges[edge].path.project(point).t;
        virtual_topo::split_edge(&mut draft, edge, t, None).expect("the place is within the edge");
    }
    draft.finish().expect("it is closed").model
}

/// The places that a solid lacks at first by the best way to sweep it, in order
fn lacks(model: &Model) -> Vec<Vector> {
    let mut found: Vec<Vector> = match pipeline::lacking(model, Id::new(0)).into_iter().next() {
        Some(Lack::Vertices(list)) => list.into_iter().map(|own| own.at).collect(),
        Some(Lack::Lines(lines)) => panic!("no line is missing, and these are said to be: {:?}", lines),
        None => Vec::new(),
    };
    found.sort_by(|a, b| a.partial_cmp(b).expect("they are numbers"));
    found
}

fn are(what: &str, found: &[Vector], should: &[Vector]) {
    let is_same = found.len() == should.len() && found.iter().zip(should).all(|(a, b)| distance(*a, *b) < 1e-6);
    assert!(is_same, "{}: {:?} is missing and not {:?}", what, found, should);
}

/// A round bar of radius 1 and height 1 with vertices at these angles on its lower and its upper rim. If `cup` isn't 0, it has a conical cup of this depth above.
fn rims(below: &[f64], above: &[f64], cup: f64) -> Model {
    alone("bar", &|maker| {
        let mut ring = |z: f64, angles: &[f64]| -> Vec<_> {
            let ends: Vec<Vector> = angles.iter().map(|angle| [angle.to_radians().cos(), angle.to_radians().sin(), z]).collect();
            (0..ends.len()).map(|k| maker.arc([0.0, 0.0, z], Z, ends[k], ends[(k + 1) % ends.len()])).collect()
        };
        let (low, high) = (ring(0.0, below), ring(1.0, above));
        maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&low)]);
        let inwards = if cup == 0.0 {
            maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![high.clone()]);
            Vec::new()
        } else {
            // The normal of a cone points away from its axis, which is into the solid here.
            let cone = Surface::Basic(Basic { place: Place::at([0.0, 0.0, 1.0]), kind: Kind::Cone { radius: 1.0, slope: 1.0 / cup } });
            vec![maker.face("cup", cone, vec![reversed(&high)])]
        };
        maker.face("side", cylinder([0.0; 3], Z, 1.0), vec![low, reversed(&high)]);
        maker.body("bar", geom_api::BodyKind::Solid, &inwards);
    })
}

/// What single solids lack
fn single() {
    let block = || boxed("block", &[[[0.0; 3], [4.0, 2.0, 1.0]]]);
    assert!(lacks(&block()).is_empty(), "a block lacks nothing");
    // A vertex on one edge needs one more on the other side of one of the faces beside it. Swept from there to here, the block has the same outline at both ends.
    let one = parted(block(), &[([0.0; 3], [4.0, 0.0, 0.0], 0.25)]);
    are("a block with a vertex", &lacks(&one), &[[1.0, 2.0, 0.0]]);
    // Two that are nearly across from each other are taken for a pair, and two far apart need one more each. The faces are 1 high, and 0.35 of that is allowed.
    let near = parted(block(), &[([0.0; 3], [4.0, 0.0, 0.0], 0.25), ([0.0, 0.0, 1.0], [4.0, 0.0, 1.0], 0.3), ([0.0, 0.0, 1.0], [0.0, 2.0, 1.0], 0.5)]);
    assert!(lacks(&near).iter().all(|at| at[1] != 0.0 || at[0] == 0.0), "{:?}", lacks(&near));
    // Rims: from an angle on one of them to the same one on the other
    let at = |angle: f64, z: f64| [angle.to_radians().cos(), angle.to_radians().sin(), z];
    are("a bar with 2 and 3 vertices", &lacks(&rims(&[0.0, 180.0], &[0.0, 90.0, 180.0], 0.0)), &[at(90.0, 0.0)]);
    are("a bar with other vertices", &lacks(&rims(&[10.0, 180.0], &[10.0, 90.0], 0.0)), &[at(180.0, 1.0), at(90.0, 0.0)]);
    // A step isn't a vertex on a side, whatever is across from it.
    let step = boxed("step", &[[[0.0; 3], [4.0, 2.0, 1.0]], [[0.0; 3], [2.0, 2.0, 2.0]]]);
    let is_there = |lack: &Lack| matches!(lack, Lack::Vertices(list) if list.iter().any(|own| own.at[0] == 2.0));
    assert!(!pipeline::lacking(&step, Id::new(0)).iter().any(is_there), "{:?}", pipeline::lacking(&step, Id::new(0)));
}

/// What is done to a model
enum Done {
    /// It gets this many vertices and nothing else. There may be more than one way.
    Vertices(&'static [usize]),
    /// It gets this many lines, which vertices come with, and no cut. The middles of some of them are known, up to a distance.
    Lines(usize, Vec<Vector>, f64),
    /// It has to be cut too.
    Cuts,
}

struct Case {
    name: &'static str,
    parts: Vec<Model>,
    done: Done,
}

fn cases() -> Vec<Case> {
    let on = |angle: f64, height: f64| [angle.to_radians().cos(), angle.to_radians().sin(), height];
    let block = |low: Vector, high: Vector| boxed("block", &[[low, high]]);
    let upper = || block([0.0, 0.0, 1.0], [4.0, 2.0, 2.0]);
    let front = || block([1.0, -1.0, 1.0], [2.0, 0.0, 2.0]);
    let sleeve = || alone("sleeve", &|maker| {
        let sides = [
            Side::Straight([1.0, 0.0, 0.0]), Side::Around([1.5, 0.0, 0.0], [0.0; 3], true), Side::Straight([0.0, 1.5, 0.0]), Side::Around([0.0, 1.0, 0.0], [0.0; 3], false),
        ];
        let faces = maker.prism_between(&sides, [1.0, 2.0]);
        maker.body("sleeve", geom_api::BodyKind::Solid, &[faces[2 + 3]]);
    });
    vec![
        // The one in front touches only the upper plate, and has two corners on the edge that both plates share. So the lower one lacks two vertices on the edge below that, and nothing else.
        Case { name: "two plates", parts: vec![upper(), front(), block([0.0; 3], [4.0, 2.0, 1.0])], done: Done::Vertices(&[2]) },
        // It hands them on to the next one, and that to the last. Or it gets them across its upper face, and then the upper plate needs two more above these.
        Case {
            name: "four plates",
            parts: vec![upper(), front(), block([0.0; 3], [4.0, 2.0, 1.0]), block([0.0, 0.0, -0.5], [4.0, 2.0, 0.0]), block([0.0, 0.0, -1.0], [4.0, 2.0, -0.5])],
            done: Done::Vertices(&[4, 6]),
        },
        // A quarter of a sleeve on the upper one of two round bars. The rim at the lower end of the other one is a circle without any vertex.
        Case { name: "round bars", parts: vec![bar("bar", [0.0; 3], 1.0, 1.0), bar("bar", [0.0, 0.0, 1.0], 1.0, 1.0), sleeve()], done: Done::Vertices(&[2]) },
        // The same with a conical cup in the lower one from below. Its tip is a vertex on no edge.
        Case { name: "round bars with a cup", parts: vec![changed(&rims(&[0.0, 180.0], &[0.0, 180.0], 0.3), &place([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], X), 1.0, 1), bar("bar", [0.0, 0.0, 1.0], 1.0, 1.0), sleeve()], done: Done::Vertices(&[2]) },
        // A bracket on a wall, which has to be cut first
        Case {
            name: "bracket",
            parts: vec![boxed("bracket", &[
                [[0.0, 0.0, 0.0], [6.0, 0.3, 6.0]], [[1.5, 0.0, 2.0], [4.5, 2.0, 2.3]], [[2.0, 0.0, 2.0], [2.3, 1.6, 4.5]], [[3.6, 0.0, 2.0], [3.9, 1.6, 4.5]],
            ])],
            done: Done::Cuts,
        },
        // The outline of the upper block is drawn on the far side of the plate.
        Case { name: "boss", parts: vec![plate(), block([1.0, 0.5, 0.5], [2.0, 1.5, 1.5])], done: Done::Lines(4, vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [1.5, 0.5, 0.0], [1.5, 1.5, 0.0]], 1e-6) },
        // Two of its corners are on the outline of the plate. The far side gets vertices across from these first, and then three lines.
        Case { name: "boss at the side", parts: vec![plate(), block([1.0, 0.0, 0.5], [2.0, 1.0, 1.5])], done: Done::Lines(3, vec![[1.0, 0.5, 0.0], [2.0, 0.5, 0.0], [1.5, 1.0, 0.0]], 1e-6) },
        // Each side gets the lines of the other one. They cross at two places, and so each outline has six edges: 12 lines. Then a corner of each block is parted from the rest of
        // its foot by two of them, and these go on to its other end.
        Case { name: "bosses on both sides", parts: vec![plate(), block([1.0, 0.5, 0.5], [2.0, 1.5, 1.5]), block([1.5, 1.0, -1.0], [3.0, 1.8, 0.0])], done: Done::Lines(16, vec![[1.5, 1.25, 1.5], [1.75, 1.0, 0.5], [2.0, 0.75, 0.0], [2.0, 1.25, -1.0]], 1e-6) },
        // The outline of one of two blocks beside each other is 0.1 beside that of the one below. The three other lines of the second block end at the vertices of that, and move by less than 0.1.
        Case {
            name: "bosses beside each other",
            parts: vec![plate(), block([1.0, 0.5, 0.5], [2.0, 1.5, 1.5]), block([2.0, 0.5, 0.5], [3.0, 1.5, 1.5]), block([1.1, 0.5, -1.0], [2.1, 1.5, 0.0])],
            done: Done::Lines(3, vec![[2.575, 0.5, 0.0], [2.575, 1.5, 0.0], [3.05, 1.0, 0.0]], 0.05),
        },
        // The lines go on through the second plate.
        Case { name: "boss on two plates", parts: vec![plate(), block([0.0, 0.0, -0.5], [4.0, 2.0, 0.0]), block([1.0, 0.5, 0.5], [2.0, 1.5, 1.5])], done: Done::Lines(8, vec![[1.0, 1.0, 0.0], [1.0, 1.0, -0.5]], 1e-6) },
        // The sides of the plate lean, so its far side is wider. Two lines there begin at that one's edge, and are longer than those that they are across from.
        Case { name: "boss at a side that leans", parts: vec![leaning(), block([1.0, 0.2, 0.5], [2.0, 1.0, 1.5])], done: Done::Lines(3, vec![[1.0, 0.5, 0.0], [2.0, 0.5, 0.0], [1.5, 1.0, 0.0]], 1e-6) },
        // The outline goes over the edge between two surfaces on the far side. That edge is drawn on the near side first, and then each part of the outline has one surface below it. The block
        // itself is swept along that edge. The plate's end at x = 4.4 isn't square to its round side. The edge there is 0.3 beside the nearest place, and nothing is at x = 0, so a line at x moves by 0.3 x / 4.4 at most.
        Case { name: "boss over an edge", parts: vec![bent(), block([1.5, 0.5, 1.0], [2.5, 1.5, 2.0])], done: Done::Lines(9, vec![[1.93, 0.25, 1.0], [1.93, 1.0, 1.0], [1.93, 1.75, 1.0], [1.55, 1.0, 0.0], [1.81, 0.5, 0.0]], 0.07) },
        // Round walls: arcs and straight lines on the inside
        Case { name: "pad on a sleeve", parts: vec![sector([1.0, 1.4], [0.0, 90.0], [0.0, 2.0]), sector([1.4, 2.0], [25.0, 70.0], [0.5, 1.4])], done: Done::Lines(4, vec![on(25.0, 0.95), on(70.0, 0.95), on(47.5, 0.5), on(47.5, 1.4)], 1e-6) },
    ]
}

fn plate() -> Model {
    boxed("plate", &[[[0.0; 3], [4.0, 2.0, 0.5]]])
}

/// A plate that is 2 wide below and 1.6 above
fn leaning() -> Model {
    let sides = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.8, 0.5, 0.0], [0.2, 0.5, 0.0]].map(Side::Straight);
    changed(&alone("plate", &|maker| {
        maker.prism(&sides, 4.0);
        maker.body("plate", geom_api::BodyKind::Solid, &[]);
    }), &place([0.0; 3], X, [0.0, 1.0, 0.0]), 1.0, 1)
}

/// A plate that is 2 wide and 1 thick, and whose lower side is flat up to x = 2 and round beyond
fn bent() -> Model {
    let end = [2.0 + 8.0 * 0.3f64.sin(), 8.0 - 8.0 * 0.3f64.cos(), 0.0];
    let outline = [Side::Straight([0.0; 3]), Side::Around([2.0, 0.0, 0.0], [2.0, 8.0, 0.0], true), Side::Straight(end), Side::Straight([end[0], 1.0, 0.0]), Side::Straight([0.0, 1.0, 0.0])];
    changed(&alone("plate", &|maker| {
        maker.prism(&outline, 2.0);
        maker.body("plate", geom_api::BodyKind::Solid, &[]);
    }), &place([0.0, 2.0, 0.0], [0.0, -1.0, 0.0], X), 1.0, 1)
}

/// A part of a sleeve around z, between two radii, two angles in degrees and two heights
fn sector(radii: [f64; 2], angles: [f64; 2], heights: [f64; 2]) -> Model {
    let at = |radius: f64, angle: f64| [radius * angle.to_radians().cos(), radius * angle.to_radians().sin(), 0.0];
    alone("sector", &|maker| {
        let sides = [
            Side::Straight(at(radii[0], angles[0])), Side::Around(at(radii[1], angles[0]), [0.0; 3], true), Side::Straight(at(radii[1], angles[1])), Side::Around(at(radii[0], angles[1]), [0.0; 3], false),
        ];
        let faces = maker.prism_between(&sides, heights);
        maker.body("sector", geom_api::BodyKind::Solid, &[faces[2 + 3]]);
    })
}

/// Whether lines are drawn on some of these bodies, which share their faces, and what was done
fn draws(parts: &[Model]) -> (bool, Result<Vec<String>, fault::Fault>) {
    let model = together(parts);
    let mut work = Work::new(model.clone(), Vec::new());
    let bodies: Vec<usize> = (0..parts.len()).collect();
    share(&mut work, &bodies, tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}", fault));
    let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.3, Steps::Even);
    let done = cut_corners(&mut work, &bodies, &[&judge], &job::lacking, WORK, false);
    let now = work.model().topology();
    (now.edges.ids().any(|edge| now.edges[edge].name.starts_with("across from ")), done)
}

/// Two faces may lack a vertex on the edge between them at places that differ by less than what counts. It gets only one.
fn same_place() {
    let mut work = Work::new(boxed("block", &[[[0.0; 3], [4.0, 2.0, 1.0]]]), Vec::new());
    // This one wants a ninth vertex, and doesn't mind more.
    let judge = |model: &Model, body: Id<Body>| if model.topology().vertices.len() > 8 { Ok(0.5) } else { Err(Fault::new(NO_CUTS, Subject::Body(body.number()), String::from("it has 8"))) };
    let twice = |model: &Model, _: Id<Body>| {
        let edge = model.topology().edges.ids().next().expect("a block has edges");
        let range = model.edge_range(edge);
        let at = |part: f64| model.on_edge(edge, range.low + part * (range.high - range.low)).point;
        vec![partition::Lack::Vertices(vec![(edge, at(0.5)), (edge, at(0.5 + 1e-12)), (edge, at(0.5))])]
    };
    let done = cut_corners(&mut work, &[0], &[&judge], &twice, WORK, false).expect("one vertex is enough");
    assert!(work.model().topology().vertices.len() == 9, "{} vertices by {:?}", work.model().topology().vertices.len(), done);
}

/// Lines on one solid stay when another one is cut after it, although the faces beside them are on one plane.
fn one_after_the_other() {
    let block = |name: &str, low: Vector, high: Vector| boxed(name, &[[low, high]]);
    let more = [block("boss", [1.0, 0.5, 0.5], [2.0, 1.5, 1.5]), block("other plate", [0.0, 5.0, 0.0], [4.0, 7.0, 0.5]), block("other boss", [1.0, 5.5, 0.5], [2.0, 6.5, 1.5])];
    let model = together(&[&[plate()], &more[..]].concat());
    let mut work = Work::new(model.clone(), Vec::new());
    share(&mut work, &[0, 1, 2, 3], tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}", fault));
    let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.3, Steps::Even);
    for (bodies, count) in [([0, 1], 4), ([2, 3], 8)] {
        let done = cut_corners(&mut work, &bodies, &[&judge], &job::lacking, WORK, false).unwrap_or_else(|fault| panic!("{}", fault));
        let now = work.model().topology();
        let lines = now.edges.ids().filter(|&edge| now.edges[edge].name.starts_with("across from ")).count();
        assert!(lines == count && done == ["4 lines across from others"], "{} lines by {:?}", lines, done);
    }
}

/// Blocks on both sides of a plate. One side of the one below leans against those of the one above, and where these outlines cross at a flat angle, there is no room for
/// elements.
fn flat_angles() {
    for (angle, is_drawn) in [(10.0f64, false), (40.0, true)] {
        let off = 1.2 * angle.to_radians().tan();
        let below = alone("block", &|maker| {
            maker.prism_between(&[[1.75 - off, 0.3, 0.0], [3.6, 0.3, 0.0], [3.6, 2.7, 0.0], [1.75 + off, 2.7, 0.0]].map(Side::Straight), [-1.0, 0.0]);
            maker.body("block", geom_api::BodyKind::Solid, &[]);
        });
        let (has_lines, done) = draws(&[boxed("plate", &[[[0.0; 3], [4.0, 3.0, 0.4]]]), boxed("block", &[[[0.8, 0.6, 0.4], [1.75, 2.4, 1.4]]]), below]);
        assert!(has_lines == is_drawn, "outlines that cross at {} degrees: {:?}", angle, done);
    }
}

/// A narrow plate on a block whose outline ends at a flat angle in a corner of the plate. This angle is there whatever one does, so the line is carried across, and the worst
/// elements are as narrow as it is.
fn narrow() {
    for angle in [16.0f64, 28.0] {
        let what = format!("an outline that ends at {} degrees", angle);
        let off = 0.5 / angle.to_radians().tan();
        let below = alone("block", &|maker| {
            maker.prism_between(&[[0.0; 3], [4.0 - off, 0.0, 0.0], [4.0, 0.5, 0.0], [0.0, 0.5, 0.0]].map(Side::Straight), [-1.0, 0.0]);
            maker.body("block", geom_api::BodyKind::Solid, &[]);
        });
        let model = together(&[boxed("plate", &[[[0.0; 3], [4.0, 0.5, 1.0]]]), below]);
        let mut work = Work::new(model.clone(), Vec::new());
        share(&mut work, &[0, 1], tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.3, Steps::Even);
        let done = cut_corners(&mut work, &[0, 1], &[&judge], &job::lacking, WORK, false).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        assert!(done == ["1 lines across from others"], "{}: {:?}", what, done);
        let strain = judge(work.model(), Id::new(0)).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        assert!((strain - 30.0 / angle).abs() < 1e-6, "{}: a strain of {}", what, strain);
        let request = Request { order: Order::First, filling: Filling::Hexes, ..Request::with(Wishes::new(0.3)) };
        let checked = mesh_checked(work.model(), &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
        let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
        assert!(least > 0.95 * angle.to_radians().sin(), "{}: scaled Jacobians from {:.3}", what, least);
        // Between two such blocks both ends have the outline, and nothing is drawn. No cut could do without these corners, so they aren't held against the plate.
        let blocks = [("below", -1.0), ("above", 1.0)].map(|(name, low)| alone(name, &|maker| {
            maker.prism_between(&[[0.0; 3], [4.0 - off, 0.0, 0.0], [4.0, 0.5, 0.0], [0.0, 0.5, 0.0]].map(Side::Straight), [low, low + 1.0]);
            maker.body(name, geom_api::BodyKind::Solid, &[]);
        }));
        let [below, above] = blocks;
        let model = together(&[boxed("plate", &[[[0.0; 3], [4.0, 0.5, 1.0]]]), below, above]);
        let mut work = Work::new(model.clone(), Vec::new());
        share(&mut work, &[0, 1, 2], tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let done = cut_corners(&mut work, &[0, 1, 2], &[&judge], &job::lacking, WORK, false).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let strain = judge(work.model(), Id::new(0)).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        assert!(done.is_empty() && strain <= 1.0, "{} on both sides: {:?}, and a strain of {}", what, done, strain);
    }
}

fn main() {
    single();
    flat_angles();
    narrow();
    same_place();
    one_after_the_other();
    let (mut elements, mut count) = (0, 0);
    let places = [(Place::HOME, 1.0), (place([31.0, -7.0, 12.0], [0.3, -0.5, 0.8], [1.0, 0.2, 0.1]), 25.0)];
    for Case { name, parts, done: expected } in cases() {
        for (k, (place, scale)) in places.iter().enumerate() {
            let model = changed(&together(&parts), place, *scale, 7 + k as u64);
            let mut work = Work::new(model.clone(), Vec::new());
            let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
            if bodies.len() > 1 {
                share(&mut work, &bodies, tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            }
            let size = 0.3 * scale;
            let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, size, Steps::Even);
            // Without them something has to be cut.
            let mut alone = Work::new(work.model().clone(), Vec::new());
            let by_cuts = decompose(&mut alone, &bodies, &judge);
            let is_simple = || bodies.iter().all(|&body| judge(alone.model(), Id::new(body)).is_ok_and(|strain| strain <= 1.0));
            assert!(by_cuts.as_ref().map_or_else(|fault| fault.reason == NO_CUTS, |cuts| !cuts.is_empty() || !is_simple()), "{}: nothing was in the way", name);
            let done = cut_corners(&mut work, &bodies, &[&judge], &job::lacking, WORK, false).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            let now = work.model();
            assert!((volume(now) - volume(&model)).abs() < 1e-7 * volume(&model), "{}: another volume", name);
            let vertices = now.topology().vertices.ids().filter(|&vertex| now.topology().vertices[vertex].name.starts_with("across from a vertex")).count();
            let lines: Vec<Id<Edge>> = now.topology().edges.ids().filter(|&edge| now.topology().edges[edge].name.starts_with("across from ")).collect();
            let is_whole = now.topology().bodies.len() == bodies.len();
            let is_right = match &expected {
                Done::Vertices(counts) => is_whole && lines.is_empty() && counts.contains(&vertices) && done == [format!("{} vertices across from others", vertices)],
                Done::Lines(count, ..) => is_whole && lines.len() == *count && done == [format!("{} lines across from others", count)],
                Done::Cuts => !is_whole,
            };
            let found: Vec<Vector> = lines.iter().map(|&line| {
                let range = now.edge_range(line);
                now.on_edge(line, 0.5 * (range.low + range.high)).point
            }).collect();
            assert!(is_right, "{}: {} vertices and lines at {:?} by {:?}", name, vertices, found, done);
            if let Done::Lines(_, middles, off) = &expected {
                for &middle in middles {
                    let there = place.point(middle.map(|part| part * scale));
                    assert!(found.iter().any(|&at| distance(at, there) < off * scale), "{}: no line with its middle at {:?}, but at {:?}", name, there, found);
                }
            }
            // The same again finds nothing to do, and leaves the vertices.
            let all = [now.topology().vertices.len(), now.topology().edges.len()];
            let pieces: Vec<usize> = (0..now.topology().bodies.len()).collect();
            let again = cut_corners(&mut work, &pieces, &[&judge], &|_, _| Vec::new(), WORK, false).unwrap_or_else(|fault| panic!("{} again: {}", name, fault));
            assert!(again.is_empty() && all == [work.model().topology().vertices.len(), work.model().topology().edges.len()], "{}: {:?}", name, again);
            for order in [Order::First, Order::Second] {
                let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
                let checked = mesh_checked(work.model(), &request).unwrap_or_else(|trouble| panic!("{}: {}", name, trouble));
                let mesh = &checked.made.mesh;
                let is_hexes = mesh.blocks().iter().all(|block| [Shape::Hex8, Shape::Hex20].contains(&block.shape()));
                let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
                assert!(is_hexes && least > 0.55, "{} {:?}: scaled Jacobians from {:.3}", name, order, least);
                elements += mesh.element_count();
            }
            count += 1;
        }
    }
    println!("across: ok, {} models without cuts or with fewer, {} hexahedra", count, elements);
}
