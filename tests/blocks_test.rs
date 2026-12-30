//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep assembly partition mesh_hex mesh_core survey pipeline checked meshcheck job model_samples
//! build: release
//! Solids that can't be swept in any direction and get a block at each corner. How many blocks there are and how large follows by hand, and all are filled with hexahedra.

use std::f64::consts::PI;

use arena::Id;
use assembly::{share, tolerance_of};
use checked::mesh_checked;
use geom_api::vector::{Vector, add, cross, dot, sub};
use geom_api::{Body, BodyKind, Geometry};
use geom_model::Model;
use geom_shape::Place;
use mesh_core::Shape;
use model_samples::{Side, X, Y, Z, alone, ball, changed, cylinder, fits, place, plane, reversed, together, volume};
use partition::{NO_CUTS, WORK, cut_corners};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use survey::Wishes;

/// A convex solid with flat faces, each given by its corners in either direction
fn convex(name: &str, points: &[Vector], faces: &[&[usize]]) -> Model {
    let inside = points.iter().fold([0.0; 3], |sum, &point| add(sum, point.map(|x| x / points.len() as f64)));
    alone(name, &|maker| {
        for (k, face) in faces.iter().enumerate() {
            let mut own: Vec<Vector> = face.iter().map(|&k| points[k]).collect();
            if dot(cross(sub(own[1], own[0]), sub(own[2], own[0])), sub(own[0], inside)) < 0.0 {
                own.reverse();
            }
            maker.flat(&format!("side {}", k), &own, Vec::new());
        }
        maker.body(name, BodyKind::Solid, &[]);
    })
}

const FOUR: [&[usize]; 4] = [&[0, 1, 2], &[0, 1, 3], &[0, 2, 3], &[1, 2, 3]];

fn four(name: &str, points: [Vector; 4]) -> Model {
    convex(name, &points, &FOUR)
}

fn octahedron(heights: [f64; 3]) -> Model {
    let [a, b, c] = heights;
    let points = [[a, 0.0, 0.0], [0.0, b, 0.0], [-a, 0.0, 0.0], [0.0, -b, 0.0], [0.0, 0.0, c], [0.0, 0.0, -c]];
    let faces: Vec<[usize; 3]> = (0..4).flat_map(|k| [[k, (k + 1) % 4, 4], [k, (k + 1) % 4, 5]]).collect();
    convex("octahedron", &points, &faces.iter().map(|face| &face[..]).collect::<Vec<&[usize]>>())
}

/// Five triangles meet at each corner.
fn icosahedron() -> Model {
    let long = (1.0 + 5.0_f64.sqrt()) / 2.0;
    let points: Vec<Vector> = (0..12).map(|k| {
        let (one, other) = (if k & 1 == 0 { 1.0 } else { -1.0 }, if k & 2 == 0 { long } else { -long });
        [[0.0, one, other], [other, 0.0, one], [one, other, 0.0]][k / 4]
    }).collect();
    let is_near = |a: usize, b: usize| { let way = sub(points[a], points[b]); dot(way, way) < 4.1 };
    let faces: Vec<[usize; 3]> = (0..12).flat_map(|a| (a + 1..12).flat_map(move |b| (b + 1..12).map(move |c| [a, b, c]))).filter(|&[a, b, c]| is_near(a, b) && is_near(b, c) && is_near(c, a)).collect();
    assert!(faces.len() == 20);
    convex("icosahedron", &points, &faces.iter().map(|face| &face[..]).collect::<Vec<&[usize]>>())
}

/// Three flat sides and a round one, which have three edges each
fn eighth_of_ball() -> Model {
    alone("eighth", &|maker| {
        let ends = [X, Y, Z];
        let arcs: Vec<_> = (0..3).map(|k| maker.arc([0.0; 3], ends[(k + 2) % 3], ends[k], ends[(k + 1) % 3])).collect();
        for k in 0..3 {
            let (a, b) = (ends[k], ends[(k + 1) % 3]);
            // From outside the arc goes the other way round.
            let sides = vec![maker.line([0.0; 3], b), reversed(&arcs[k..k + 1])[0], maker.line(a, [0.0; 3])];
            maker.face(&format!("flat {}", k), plane([0.0; 3], ends[(k + 2) % 3].map(|x| -x)), vec![sides]);
        }
        maker.face("round", ball([0.0; 3], Z, 1.0), vec![arcs]);
        maker.body("eighth", BodyKind::Solid, &[]);
    })
}

/// Two halves of a disc and a quarter of a ball between them. Each of the three has two edges.
fn quarter_of_ball() -> Model {
    alone("quarter", &|maker| {
        let (low, high) = ([0.0, 0.0, -1.0], Z);
        let axis = maker.line(low, high);
        let [one, other] = [(X, [0.0, -1.0, 0.0]), (Y, X)].map(|(by, around)| [maker.arc([0.0; 3], around, low, by), maker.arc([0.0; 3], around, by, high)]);
        maker.face("below", plane([0.0; 3], Y.map(|x| -x)), vec![vec![one[0], one[1], reversed(&[axis])[0]]]);
        maker.face("beside", plane([0.0; 3], X.map(|x| -x)), vec![vec![axis, reversed(&other)[0], reversed(&other)[1]]]);
        maker.face("round", ball([0.0; 3], Z, 1.0), vec![vec![other[0], other[1], reversed(&one)[0], reversed(&one)[1]]]);
        maker.body("quarter", BodyKind::Solid, &[]);
    })
}

/// What two bars of radius 1 that cross have in common, along x and along y. Four edges lead from the top to the bottom, and all four sides are flat there.
fn crossing_bars() -> Model {
    alone("crossing", &|maker| {
        let (low, high) = ([0.0, 0.0, -1.0], Z);
        let corners = [[1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [-1.0, -1.0, 0.0], [1.0, -1.0, 0.0]];
        let edges = corners.map(|corner| [maker.oval([0.0; 3], low, corner), maker.oval([0.0; 3], corner, high)]);
        for k in 0..4 {
            // The side between corner k and the next one is round about y first, and then about x.
            let axis = if k % 2 == 0 { X } else { Y };
            let back = reversed(&edges[k]);
            let next = edges[(k + 1) % 4];
            maker.face(&format!("side {}", k), cylinder([0.0; 3], axis, 1.0), vec![vec![next[0], next[1], back[0], back[1]]]);
        }
        maker.body("crossing", BodyKind::Solid, &[]);
    })
}

struct Case {
    name: &'static str,
    parts: Vec<Model>,
    volume: f64,
    /// The volumes of all blocks, or only how many there are
    blocks: Result<Vec<f64>, usize>,
    /// The least scaled Jacobian that its elements may have
    least: f64,
}

fn cases() -> Vec<Case> {
    let regular = [[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]];
    let low = [[0.0; 3], [2.0, 0.0, 0.0], [0.4, 1.8, 0.0]];
    let base = |z: f64| low.map(|[x, y, _]| [x, y, z]);
    let [a, b, c] = low;
    let prism = alone("prism", &|maker| {
        maker.prism_between(&base(0.0).map(Side::Straight), [-1.0, 0.0]);
        maker.body("prism", BodyKind::Solid, &[]);
    });
    let above = four("above", [a, b, c, [0.8, 0.6, 1.5]]);
    vec![
        // Whatever its shape, the four blocks are equally large: each edge, side and the solid itself are parted at their centres.
        Case { name: "regular tetrahedron", parts: vec![four("regular", regular)], volume: 8.0 / 3.0, blocks: Ok(vec![2.0 / 3.0; 4]), least: 0.65 },
        Case { name: "tetrahedron at a cube's corner", parts: vec![four("corner", [[0.0; 3], X, Y, Z])], volume: 1.0 / 6.0, blocks: Ok(vec![1.0 / 24.0; 4]), least: 0.35 },
        Case { name: "leaning tetrahedron", parts: vec![four("leaning", [a, b, c, [1.3, 1.1, 1.6]])], volume: 0.96, blocks: Ok(vec![0.24; 4]), least: 0.3 },
        // Two cuts make four tetrahedra of it.
        Case { name: "octahedron", parts: vec![octahedron([1.0, 1.0, 1.0])], volume: 4.0 / 3.0, blocks: Ok(vec![1.0 / 12.0; 16]), least: 0.3 },
        Case { name: "octahedron with three widths", parts: vec![octahedron([1.0, 1.2, 0.9])], volume: 4.0 / 3.0 * 1.08, blocks: Ok(vec![0.09; 16]), least: 0.25 },
        Case { name: "eighth of a ball", parts: vec![eighth_of_ball()], volume: PI / 6.0, blocks: Err(4), least: 0.6 },
        // A cut through the middle makes two eighths of it.
        Case { name: "quarter of a ball", parts: vec![quarter_of_ball()], volume: PI / 3.0, blocks: Err(8), least: 0.55 },
        // One cut through the middle, and others through the edges of each half, which has a flat corner on top.
        Case { name: "crossing bars", parts: vec![crossing_bars()], volume: 16.0 / 3.0, blocks: Err(32), least: 0.45 },
        // The lines on the side between them are the same for both.
        Case { name: "two tetrahedra", parts: vec![above.clone(), four("below", [a, b, c, [0.9, 0.5, -1.3]])], volume: 0.9 + 0.78, blocks: Ok([[0.225; 4], [0.195; 4]].concat()), least: 0.25 },
        // The prism is swept, with the lines of the blocks on both of its ends.
        Case { name: "tetrahedron on a prism", parts: vec![above, prism], volume: 0.9 + 1.8, blocks: Ok(vec![0.225, 0.225, 0.225, 0.225, 1.8]), least: 0.25 },
    ]
}

fn main() {
    let (mut elements, mut count) = (0, 0);
    let places = [(Place::HOME, 1.0), (place([31.0, -7.0, 12.0], [0.3, -0.5, 0.8], [1.0, 0.2, 0.1]), 25.0)];
    for Case { name, parts, volume: whole, blocks, least: limit } in cases() {
        for (k, (place, scale)) in places.iter().enumerate() {
            let model = changed(&together(&parts), place, *scale, 5 + k as u64);
            let mut work = Work::new(model.clone(), Vec::new());
            let bodies: Vec<usize> = (0..parts.len()).collect();
            if bodies.len() > 1 {
                share(&mut work, &bodies, tolerance_of(&model)).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            }
            let size = 0.25 * scale;
            let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, size, Steps::Even);
            let done = cut_corners(&mut work, &bodies, &[&judge], &job::lacking, WORK, false).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            assert!(done.iter().any(|step| step.ends_with("in blocks at their corners")), "{}: {:?}", name, done);
            let now = work.model();
            fits(name, now);
            let mut found: Vec<f64> = now.topology().bodies.ids().map(|body| now.volume(body).value / scale.powi(3)).collect();
            assert!((volume(now) / scale.powi(3) - whole).abs() < 1e-7 * whole, "{}: a volume of {} and not {}", name, volume(now) / scale.powi(3), whole);
            found.sort_by(f64::total_cmp);
            match &blocks {
                Ok(all) => {
                    let mut all = all.clone();
                    all.sort_by(f64::total_cmp);
                    let is_right = found.len() == all.len() && found.iter().zip(&all).all(|(own, wanted)| (own - wanted).abs() < 1e-6 * wanted);
                    assert!(is_right, "{}: blocks of {:?} and not {:?}", name, found, all);
                }
                Err(number) => assert!(found.len() == *number, "{}: {} blocks", name, found.len()),
            }
            for order in [Order::First, Order::Second] {
                let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
                let checked = mesh_checked(work.model(), &request).unwrap_or_else(|trouble| panic!("{}: {}", name, trouble));
                let mesh = &checked.made.mesh;
                let is_hexes = mesh.blocks().iter().all(|block| [Shape::Hex8, Shape::Hex20].contains(&block.shape()));
                let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
                assert!(is_hexes && least > limit, "{} {:?}: scaled Jacobians from {:.3}", name, order, least);
                elements += mesh.element_count();
            }
            count += 1;
        }
    }
    // What gets no blocks: too many sides at a corner, corners that are too narrow for elements, and sides that lie nearly on each other
    let needle = four("needle", [[0.0; 3], X, [0.0, 0.05, 0.0], [0.3, 0.02, 1.0]]);
    let leaf = four("leaf", [[0.0; 3], X, Y, [0.3, 0.3, 0.08]]);
    for (name, model) in [("icosahedron", icosahedron()), ("needle", needle), ("leaf", leaf)] {
        let mut work = Work::new(model, Vec::new());
        let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.25, Steps::Even);
        match cut_corners(&mut work, &[0], &[&judge], &job::lacking, WORK, false) {
            Err(fault) => assert!(fault.reason == NO_CUTS, "{}: {}", name, fault),
            Ok(done) => panic!("{} was cut: {:?}", name, done),
        }
    }
    println!("blocks: ok, {} models with {} hexahedra", count, elements);
}
