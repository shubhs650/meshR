//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep partition model_samples step_samples
//! build: release
//! Cuts solids, and looks whether the pieces are what they should be.

use std::f64::consts::PI;

use fault::Fault;
use geom_api::Geometry;
use geom_api::vector::{Vector, scale};
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};
use model_samples::{Maker, changed, cylinder, fits, jumping, plane};
use partition::{CUT_UNCLEAR, Cut, NOT_PARTED, NOTHING_TO_CUT, cut};
use prep::Work;
use step_samples::Random;
use virtual_topo::Deviation;

const X: Vector = [1.0, 0.0, 0.0];
const Y: Vector = [0.0, 1.0, 0.0];
const Z: Vector = [0.0, 0.0, 1.0];

/// Cuts the first body of a model along a surface, all through or from the edges that a rule picks by their middles.
fn parted(model: &Model, surface: &Surface, from: &dyn Fn(Vector) -> bool) -> Result<Work, Fault> {
    let mut work = Work::new(model.clone(), Vec::new());
    let edges = model.topology().edges.ids().filter(|&edge| {
        let range = model.edge_range(edge);
        from(model.on_edge(edge, (range.low + range.high) / 2.0).point)
    }).map(|edge| edge.index()).collect();
    let plan = Cut { edges, ..Cut::through(surface.clone()) };
    work.apply("cut", &mut |draft| cut(draft, 0, &plan).map(|_| Deviation::default()))?;
    Ok(work)
}

struct Case {
    name: &'static str,
    model: Model,
    surface: Surface,
    from: fn(Vector) -> bool,
    /// The volumes of the pieces, in any order, with bodies that aren't cut
    pieces: Vec<f64>,
}

fn all(_: Vector) -> bool {
    false
}

fn solid(name: &str, build: &dyn Fn(&mut Maker)) -> Model {
    let mut maker = Maker::default();
    build(&mut maker);
    maker.finished(name)
}

/// The volume of a ring with a rectangle as its section
fn ring(inner: f64, outer: f64, height: f64) -> f64 {
    PI * (outer * outer - inner * inner) * height
}

fn cap(radius: f64, height: f64) -> f64 {
    PI * height * height * (3.0 * radius - height) / 3.0
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |name: &'static str, model: &Model, surface: Surface, from: fn(Vector) -> bool, pieces: &[f64]| {
        cases.push(Case { name, model: model.clone(), surface, from, pieces: pieces.to_vec() });
    };
    let block = solid("block", &|maker| maker.boxes("block", &[[[0.0; 3], [2.0, 1.0, 0.5]]]));
    add("a block across", &block, plane([0.5, 0.0, 0.0], X), all, &[0.25, 0.75]);
    add("a block at an angle", &block, plane([1.0, 0.5, 0.0], [1.0, 0.5, 0.0]), all, &[0.5, 0.5]);
    add("a block through two of its edges", &block, plane([0.0; 3], [1.0, -2.0, 0.0]), all, &[0.5, 0.5]);
    add("a block through one edge", &block, plane([0.0; 3], [1.0, -1.0, 0.0]), all, &[0.25, 0.75]);
    add("a block through three corners", &block, plane([2.0, 0.0, 0.0], [0.5, 1.0, 2.0]), all, &[1.0 / 6.0, 5.0 / 6.0]);
    add("a corner of a block", &block, cylinder([0.0; 3], Z, 0.4), all, &[PI * 0.04 * 0.5, 1.0 - PI * 0.04 * 0.5]);
    add("a round piece of a block", &block, cylinder([0.8, 0.5, 0.0], Z, 0.3), all, &[PI * 0.09 * 0.5, 1.0 - PI * 0.09 * 0.5]);

    let tube = solid("tube", &|maker| maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 2.0], [0.9, 2.0]]));
    let whole = ring(0.9, 1.0, 2.0);
    add("a tube across", &tube, plane([0.0, 0.0, 0.5], Z), all, &[0.25 * whole, 0.75 * whole]);
    add("a tube along its axis", &tube, plane([0.0; 3], [0.6, 0.8, 0.0]), all, &[0.5 * whole, 0.5 * whole]);
    add("a tube at an angle", &tube, plane([0.0, 0.0, 1.0], [0.3, 0.1, 1.0]), all, &[0.5 * whole, 0.5 * whole]);
    // Lines that are all but upright on the tube. Where they are is as uncertain as they are wide, once a turn is added.
    for (name, tilt) in [("a tube along its axis, but for 1e-8", 1e-8), ("a tube along its axis, but for 1e-7", 1e-7), ("a tube along its axis, but for 1e-6", 1e-6), ("a tube along its axis, but for 1e-5", 1e-5)] {
        add(name, &tube, plane([0.0, 0.0, 1.0], [-0.6, -0.8, tilt]), all, &[0.5 * whole, 0.5 * whole]);
        add(name, &tube, plane([0.0, 0.0, 1.0], [0.8, -0.6, tilt]), all, &[0.5 * whole, 0.5 * whole]);
    }
    add("a tube within its wall", &tube, cylinder([0.0; 3], Z, 0.95), all, &[ring(0.9, 0.95, 2.0), ring(0.95, 1.0, 2.0)]);
    let thin = solid("tube", &|maker| maker.hoop("tube", &[[0.999, 0.0], [1.0, 0.0], [1.0, 2.0], [0.999, 2.0]]));
    let whole = ring(0.999, 1.0, 2.0);
    add("a thin tube across", &thin, plane([0.0, 0.0, 0.5], Z), all, &[0.25 * whole, 0.75 * whole]);
    add("a thin tube along its axis", &thin, plane([0.0; 3], X), all, &[0.5 * whole, 0.5 * whole]);

    let collar = solid("collar", &|maker| {
        maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 1.0], [1.2, 1.0], [1.2, 1.2], [1.0, 1.2], [1.0, 2.0], [0.9, 2.0]]);
    });
    add("a collar off its tube", &collar, cylinder([0.0; 3], Z, 1.0), all, &[ring(0.9, 1.0, 2.0), ring(1.0, 1.2, 0.2)]);
    add("a tube below its collar", &collar, plane([0.0, 0.0, 1.0], Z), |at| at[2] == 1.0 && at[0].hypot(at[1]) < 1.1, &[ring(0.9, 1.0, 1.0), ring(0.9, 1.0, 1.0) + ring(1.0, 1.2, 0.2)]);

    let lug = solid("lug", &|maker| maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]]));
    add("a lug off its plate", &lug, plane([0.0, 0.0, 0.1], Z), all, &[0.2, 0.4 * 0.2 * 0.3]);
    add("a plate below its lug", &lug, plane([0.8, 0.0, 0.0], X), |at| at[2] == 0.1 && at[0] == 0.8, &[0.08, 0.12 + 0.024]);

    let ball = solid("ball", &|maker| {
        maker.face("ball", model_samples::ball([0.0; 3], Z, 1.0), Vec::new());
        maker.body("ball", geom_api::BodyKind::Solid, &[]);
    });
    let half = 2.0 * PI / 3.0;
    add("a ball below its middle", &ball, plane([0.0, 0.0, -0.4], Z), all, &[cap(1.0, 0.6), 2.0 * half - cap(1.0, 0.6)]);
    add("a ball through its poles", &ball, plane([0.0; 3], X), all, &[half, half]);
    add("a ball beside its poles", &ball, plane([0.3, 0.0, 0.0], X), all, &[cap(1.0, 0.7), 2.0 * half - cap(1.0, 0.7)]);

    // A ring without an edge, and one of its halves, whose face then has three lines around its tube
    let torus = solid("torus", &|maker| {
        maker.face("ring", Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major: 2.0, minor: 0.5 } }), Vec::new());
        maker.body("ring", geom_api::BodyKind::Solid, &[]);
    });
    let whole = 2.0 * PI * PI * 2.0 * 0.25;
    add("a ring through its axis", &torus, plane([0.0; 3], [0.6, 0.8, 0.0]), all, &[0.5 * whole, 0.5 * whole]);
    add("a ring across its axis", &torus, plane([0.0; 3], Z), all, &[0.5 * whole, 0.5 * whole]);
    let halves = parted(&torus, &plane([0.0; 3], X), &all).unwrap_or_else(|fault| panic!("{}", fault)).model().clone();
    add("half a ring through its axis", &halves, plane([0.0; 3], Y), all, &[0.25 * whole, 0.25 * whole, 0.5 * whole]);
    let sixth = plane([0.0; 3], [0.5, 0.75f64.sqrt(), 0.0]);
    add("a third of half a ring", &halves, sixth, all, &[whole / 6.0, whole / 3.0, 0.5 * whole]);

    let head = model_samples::head_solid(1.0, 0.05, 1.8, 0.3, 0.2);
    let whole = model_samples::volume(&head);
    add("a head through its axis", &head, plane([0.0; 3], [0.6, -0.8, 0.0]), all, &[0.5 * whole, 0.5 * whole]);
    add("the skirt of a head", &head, plane([0.0, 0.0, 0.15], Z), all, &[ring(1.0, 1.05, 0.15), whole - ring(1.0, 1.05, 0.15)]);

    // A hollow box with a lug outside: the hollow belongs to the box. Cut through both, there are two pieces and no hollow.
    let hollow = solid("hollow", &|maker| {
        maker.boxes("outer", &[[[0.0; 3], [2.0, 1.0, 1.0]], [[0.8, 0.4, 0.5], [1.2, 0.6, 1.3]]]);
        let outer = maker.draft.bodies.pop().expect("a body");
        maker.boxes("inner", &[[[0.1; 3], [1.9, 0.9, 0.9]]]);
        let inner = maker.draft.bodies.pop().expect("a body");
        let count = outer.shells[0].len();
        let inwards: Vec<usize> = inner.shells[0].iter().filter(|side| side.0 >= count).map(|side| side.0).collect();
        maker.shells("box", &[count, inwards.len()], &inwards);
    });
    let walls = 2.0 - 1.8 * 0.8 * 0.8;
    add("a lug off a hollow box", &hollow, plane([0.0, 0.0, 1.0], Z), all, &[0.4 * 0.2 * 0.3, walls]);
    add("a hollow box in halves", &hollow, plane([1.0, 0.0, 0.0], X), all, &[0.5 * walls + 0.012, 0.5 * walls + 0.012]);
    cases
}

/// Every piece has the volume that it should, the model fits together, and one step back everything is as before.
fn pieces_are_right() -> usize {
    let cases = cases();
    let mut random = Random(11);
    let mut count = 0;
    for case in &cases {
        for seed in 0..3u64 {
            // The model as it is, and elsewhere in another size and order
            let (size, place) = (if seed == 0 { 1.0 } else { [700.0, 0.03][seed as usize - 1] }, random.place());
            let is_plain = seed == 0;
            let model = if is_plain { case.model.clone() } else { changed(&case.model, &place, size, seed) };
            let surface = if is_plain { case.surface.clone() } else { moved(&case.surface, &place, size) };
            let from = |at: Vector| {
                let local = if is_plain { at } else { scale(place.local(at), 1.0 / size) };
                (case.from)(local.map(|x| (x * 1e6).round() / 1e6))
            };
            let what = format!("{}, seed {}", case.name, seed);
            let mut work = parted(&model, &surface, &from).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            let now = work.model();
            assert!(work.open().is_empty() && now.topology().faults().is_empty(), "{}: {:?} {:?}", what, work.open(), now.topology().faults());
            fits(&what, now);
            let mut volumes: Vec<f64> = now.topology().bodies.ids().map(|body| now.volume(body).value / size.powi(3)).collect();
            let mut wanted = case.pieces.clone();
            volumes.sort_by(f64::total_cmp);
            wanted.sort_by(f64::total_cmp);
            let is_right = volumes.len() == wanted.len() && volumes.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 1e-7 * wanted.iter().sum::<f64>());
            let errors: Vec<f64> = now.topology().bodies.ids().map(|body| now.volume(body).error / size.powi(3)).collect();
            assert!(is_right, "{}: {:?} in place of {:?}, with errors {:?}", what, volumes, wanted, errors);
            let before = [model_samples::volume(&model), model.topology().faces.len() as f64];
            assert!(work.undo());
            assert_eq!([model_samples::volume(work.model()), work.model().topology().faces.len() as f64], before);
            count += 1;
        }
    }
    count
}

fn moved(surface: &Surface, place: &geom_shape::Place, size: f64) -> Surface {
    let Surface::Basic(own) = surface else { panic!("another surface") };
    let axes = geom_shape::Place {
        origin: place.point(scale(own.place.origin, size)), x: place.direction(own.place.x), y: place.direction(own.place.y), z: place.direction(own.place.z),
    };
    let kind = match own.kind {
        geom_shape::Kind::Cylinder { radius } => geom_shape::Kind::Cylinder { radius: size * radius },
        kind => kind,
    };
    Surface::Basic(geom_shape::Basic { place: axes, kind })
}

fn refusals() -> usize {
    let block = solid("block", &|maker| maker.boxes("block", &[[[0.0; 3], [2.0, 1.0, 0.5]]]));
    let tube = solid("tube", &|maker| maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 2.0], [0.9, 2.0]]));
    let on_edge = |at: Vector| at[2] == 0.0 && at[0].hypot(at[1]) > 0.99;
    let none = |_: Vector| false;
    let cases: Vec<(&str, &Model, Surface, &dyn Fn(Vector) -> bool, fault::Reason)> = vec![
        ("a plane beside it", &block, plane([3.0, 0.0, 0.0], X), &none, NOTHING_TO_CUT),
        ("the plane of a face", &block, plane([2.0, 0.0, 0.0], X), &none, NOTHING_TO_CUT),
        ("a plane that touches an edge", &block, plane([2.0, 1.0, 0.0], [1.0, 1.0, 0.0]), &none, NOTHING_TO_CUT),
        ("a plane that touches a corner", &block, plane([2.0, 1.0, 0.5], [1.0, 1.0, 1.0]), &none, NOTHING_TO_CUT),
        ("a cylinder that touches a side", &block, cylinder([1.0, 0.5, 0.0], Z, 0.5), &none, CUT_UNCLEAR),
        ("a plane that touches a tube", &tube, plane([1.0, 0.0, 0.0], X), &none, CUT_UNCLEAR),
        ("the side of a tube", &tube, cylinder([0.0; 3], Z, 1.0), &on_edge, NOTHING_TO_CUT),
    ];
    for (name, model, surface, from, reason) in &cases {
        match parted(model, surface, from) {
            Err(fault) => assert!(fault.reason == *reason, "{}: {}", name, fault),
            Ok(work) => panic!("{} makes {} pieces", name, work.model().topology().bodies.ids().count()),
        }
    }
    // A cut through one side of a frame leaves it in one piece.
    let frame = solid("frame", &|maker| {
        maker.boxes("frame", &[
            [[0.0; 3], [3.0, 1.0, 1.0]], [[0.0, 2.0, 0.0], [3.0, 3.0, 1.0]], [[0.0; 3], [1.0, 3.0, 1.0]], [[2.0, 0.0, 0.0], [3.0, 3.0, 1.0]],
            [[1.4, 0.0, 1.0], [1.6, 1.0, 1.5]],
        ]);
    });
    let fault = parted(&frame, &plane([1.4, 0.0, 0.0], X), &|at| at[0] == 1.4 && at[2] == 1.0).err().expect("it stays in one piece");
    assert!(fault.reason == NOT_PARTED, "{}", fault);
    // An edge that jumps over the plane has no place on it, however near one looks.
    let mut draft = solid("block", &|maker| maker.boxes("block", &[[[0.0, -1.0, -1.0], [2.2, 0.0, 0.0]]])).draft();
    let is_on = |at: Vector| at[1].abs().max(at[2].abs()) < 1e-9;
    let edge = (0..draft.edges.len()).find(|&edge| draft.edges[edge].ends.iter().all(|&end| is_on(draft.vertices[end].point))).expect("an edge on the axis");
    let is_forward = draft.vertices[draft.edges[edge].ends[0]].point[0] < 1.0;
    draft.edges[edge].path = jumping(is_forward);
    let fault = cut(&mut draft, 0, &Cut::through(plane([1.02, 0.0, 0.0], X))).expect_err("it can't be cut");
    assert!(fault.reason == CUT_UNCLEAR && fault.detail.contains("jumps") && fault.place.is_some_and(|at| (at[0] - 1.02).abs() < 0.021), "{}", fault);
    cases.len() + 2
}

/// A cut through one solid divides the face that it shares with another one, which stays closed.
fn neighbours_stay_closed() {
    let block = solid("block", &|maker| maker.boxes("block", &[[[0.0; 3], [2.0, 1.0, 0.5]]]));
    let mut work = Work::new(block, Vec::new());
    let mut once = |surface: Surface, body: usize| {
        let plan = Cut::through(surface);
        work.apply("cut", &mut |draft| cut(draft, body, &plan).map(|_| Deviation::default())).unwrap_or_else(|fault| panic!("{}", fault));
        fits("shared", work.model());
        assert!(work.open().is_empty());
        let all = work.model().topology();
        let mut sides: Vec<usize> = all.bodies.ids().map(|body| all.shells[all.bodies[body].shells[0]].faces.len()).collect();
        sides.sort();
        (sides, all.faces.len())
    };
    assert_eq!(once(plane([1.0, 0.0, 0.0], X), 0), (vec![6, 6], 11));
    assert_eq!(once(plane([0.0, 0.5, 0.0], Y), 0), (vec![6, 6, 7], 16));
    assert_eq!(once(plane([0.0, 0.5, 0.0], Y), 1), (vec![6; 4], 20));
}

fn main() {
    neighbours_stay_closed();
    println!("partition: {} cuts, {} refusals", pieces_are_right(), refusals());
}
