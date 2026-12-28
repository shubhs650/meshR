//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep assembly partition mesh_hex mesh_core survey pipeline checked meshcheck model_samples
//! build: release
//! Vertices that solids lack across from others. What is missing is worked out by hand, and the solids are filled with hexahedra afterwards.

use arena::Id;
use assembly::{share, tolerance_of};
use checked::mesh_checked;
use geom_api::vector::{Vector, distance};
use geom_api::{Body, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};
use mesh_core::Shape;
use model_samples::{Side, X, Z, alone, bar, boxed, changed, cylinder, place, plane, reversed, together, volume};
use partition::{NO_CUTS, WORK, cut_corners, decompose};
use pipeline::{Filling, Order, Request, Steps};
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
    let mut found: Vec<Vector> = pipeline::lacking(model, Id::new(0)).into_iter().next().unwrap_or_default().into_iter().map(|own| own.1).collect();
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
    assert!(pipeline::lacking(&step, Id::new(0)).iter().flatten().all(|(_, at)| at[0] != 2.0), "{:?}", pipeline::lacking(&step, Id::new(0)));
}

struct Case {
    name: &'static str,
    parts: Vec<Model>,
    /// How many vertices are missing, if that is all. There may be more than one way.
    vertices: Option<&'static [usize]>,
}

fn cases() -> Vec<Case> {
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
        Case { name: "two plates", parts: vec![upper(), front(), block([0.0; 3], [4.0, 2.0, 1.0])], vertices: Some(&[2]) },
        // It hands them on to the next one, and that to the last. Or it gets them across its upper face, and then the upper plate needs two more above these.
        Case {
            name: "four plates",
            parts: vec![upper(), front(), block([0.0; 3], [4.0, 2.0, 1.0]), block([0.0, 0.0, -0.5], [4.0, 2.0, 0.0]), block([0.0, 0.0, -1.0], [4.0, 2.0, -0.5])],
            vertices: Some(&[4, 6]),
        },
        // A quarter of a sleeve on the upper one of two round bars. The rim at the lower end of the other one is a circle without any vertex.
        Case { name: "round bars", parts: vec![bar("bar", [0.0; 3], 1.0, 1.0), bar("bar", [0.0, 0.0, 1.0], 1.0, 1.0), sleeve()], vertices: Some(&[2]) },
        // The same with a conical cup in the lower one from below. Its tip is a vertex on no edge.
        Case { name: "round bars with a cup", parts: vec![changed(&rims(&[0.0, 180.0], &[0.0, 180.0], 0.3), &place([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], X), 1.0, 1), bar("bar", [0.0, 0.0, 1.0], 1.0, 1.0), sleeve()], vertices: Some(&[2]) },
        // A bracket on a wall, which has to be cut first
        Case {
            name: "bracket",
            parts: vec![boxed("bracket", &[
                [[0.0, 0.0, 0.0], [6.0, 0.3, 6.0]], [[1.5, 0.0, 2.0], [4.5, 2.0, 2.3]], [[2.0, 0.0, 2.0], [2.3, 1.6, 4.5]], [[3.6, 0.0, 2.0], [3.9, 1.6, 4.5]],
            ])],
            vertices: None,
        },
    ]
}

fn main() {
    single();
    let (mut elements, mut count) = (0, 0);
    let places = [(Place::HOME, 1.0), (place([31.0, -7.0, 12.0], [0.3, -0.5, 0.8], [1.0, 0.2, 0.1]), 25.0)];
    for Case { name, parts, vertices } in cases() {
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
            assert!(vertices.is_none() || by_cuts.as_ref().map_or_else(|fault| fault.reason == NO_CUTS, |cuts| !cuts.is_empty()), "{}: nothing was in the way", name);
            let done = cut_corners(&mut work, &bodies, &[&judge], &|model, body| pipeline::lacking(model, body), WORK, false).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            let now = work.model();
            assert!((volume(now) - volume(&model)).abs() < 1e-7 * volume(&model), "{}: another volume", name);
            if let Some(vertices) = vertices {
                let new = now.topology().vertices.ids().filter(|&vertex| now.topology().vertices[vertex].name.starts_with("across from a vertex")).count();
                assert!(vertices.contains(&new) && now.topology().bodies.len() == bodies.len() && done == [format!("{} vertices across from others", new)], "{}: {} vertices by {:?}", name, new, done);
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
