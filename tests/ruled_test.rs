//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep partition mesh_core mesh_surface survey pipeline checked meshcheck model_samples
//! build: release
//! Surfaces of straight lines between two edges, against the rule for the lines, and wide nozzles that are cut along them.

use std::f64::consts::{PI, TAU};

use arena::Id;
use checked::mesh_checked;
use geom_api::vector::{Vector, add, distance, dot, length, scale, sub, unit};
use geom_api::{Body, BodyKind, Geometry};
use geom_model::Model;
use geom_shape::{Curve, Path, Surface};
use mesh_surface::Way;
use model_samples::{Neck, X, Y, Z, alone, fits, place, shell_with_neck, volume};
use partition::{CUT_UNCLEAR, Cut, NOT_PARTED, NOTHING_TO_CUT, cut, cut_from, decompose, ruled};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use survey::Wishes;
use virtual_topo::Deviation;

fn arc(centre: Vector, axis: Vector, start: Vector, radii: [f64; 2], range: [f64; 2]) -> Path {
    Path::new(Curve::Ellipse { place: place(centre, axis, start), radii }, range, range[1] - range[0] == TAU)
}

fn ring(height: f64, axis: Vector, start: Vector, radii: [f64; 2]) -> Path {
    arc([0.0, 0.0, height], axis, start, radii, [0.0, TAU])
}

/// The surface between two edges has to go through both of them, with lines that lean equally to both. `is_on` says how far a place is from where all lines have to be.
fn is_between(what: &str, [from, to]: [&Path; 2], off: &dyn Fn(Vector) -> f64) {
    const NEAR: f64 = 1e-7;
    let surface = ruled(from, to, NEAR).unwrap_or_else(|| panic!("no surface between {}", what));
    let Surface::Free(_) = &surface else { panic!("{} have another kind of surface", what) };
    let closes = from.range().period.is_some();
    assert!(surface.range()[0].period.is_some() == closes && surface.range()[1].period.is_none(), "{}", what);
    for (side, path) in [from, to].into_iter().enumerate() {
        let range = path.range();
        for k in 0..=200 {
            let on = surface.project(path.point(range.low + (range.high - range.low) * k as f64 / 200.0));
            assert!(on.distance < 5.0 * NEAR && (on.uv[1] - side as f64).abs() < 1e-5, "{}: {} is off by {:e}, at {:?}", what, k, on.distance, on.uv);
        }
    }
    let range = surface.range()[0];
    for k in 0..200 {
        let u = range.low + (range.high - range.low) * (k as f64 + 0.37) / 200.0;
        let [a, b] = [0.0, 1.0].map(|v| surface.at([u, v]));
        let way = sub(b.point, a.point);
        for v in [-0.05, 0.3, 0.5, 1.05] {
            let at = surface.at([u, v]).point;
            assert!(distance(at, add(a.point, scale(way, v))) < 1e-9, "{}: the line at {} is bent", what, u);
            assert!(off(at) < 1e-4, "{}: {:?} is off by {:e}", what, at, off(at));
        }
        if closes {
            let both = add(unit(a.du).expect("it has a direction"), unit(b.du).expect("it has a direction"));
            let lean = dot(way, both) / length(way);
            assert!(lean.abs() < 2e-3, "{}: the line at {} leans by {}", what, u, lean);
        }
    }
    if !closes {
        // The lines at both ends lead from end to end, and the surface goes on for a twentieth of the first edge.
        for (own, across, end) in [(from.range().low, to.range().low, range.low), (from.range().high, to.range().high, range.high)] {
            let ends = [from.point(own), to.point(across)];
            let places = ends.map(|end| surface.project(end).uv);
            assert!((places[0][0] - places[1][0]).abs() < 1e-6, "{}: the ends {:?} are at {:?}", what, ends, places);
            let past = (end - places[0][0]).abs();
            assert!((past - 0.05 * (range.high - range.low) / 1.1).abs() < 0.1 * past, "{}: it goes on by {}", what, past);
        }
    }
}

fn surfaces() {
    let flat = |at: Vector| at[2].abs();
    let inner = ring(0.0, Z, X, [1.0, 1.0]);
    // A cone, also if the second circle runs the other way and starts elsewhere
    let cone = |at: Vector| (at[2] / 0.2 - (at[0].hypot(at[1]) - 1.0) / 0.3).abs();
    is_between("two circles", [&inner, &ring(0.2, Z, X, [1.3, 1.3])], &cone);
    is_between("two circles that run in opposite ways", [&inner, &ring(0.2, [0.0, 0.0, -1.0], [0.6, 0.8, 0.0], [1.3, 1.3])], &cone);
    is_between("two ellipses", [&ring(0.0, Z, X, [2.0, 1.0]), &ring(0.0, Z, X, [2.4, 1.3])], &flat);
    is_between("two ellipses, inwards", [&ring(0.0, Z, X, [2.4, 1.3]), &ring(0.0, Z, X, [2.0, 1.0])], &flat);
    let part = |radius: f64, from: f64, to: f64| arc([0.0; 3], Z, X, [radius, radius], [from, to]);
    is_between("two arcs", [&part(1.0, 0.2, 1.7), &part(1.3, 0.2, 1.7)], &flat);
    is_between("two arcs whose ends aren't across", [&part(1.0, 0.2, 1.7), &part(1.3, 0.25, 1.6)], &flat);

    let none = |what: &str, from: &Path, to: &Path| assert!(ruled(from, to, 1e-7).is_none(), "there is a surface between {}", what);
    none("a circle and an arc", &inner, &part(1.3, 0.2, 1.7));
    // For each step on the short one, the long one would have to go 50 times as far.
    none("a long arc and a short one", &part(1.0, 0.0, 1.5), &part(1.2, 0.7, 0.725));
    // Past the inner one by a twentieth of the width, the lines all go through the middle, and come out on the other side.
    none("two circles with too little room within", &ring(0.0, Z, X, [0.04, 0.04]), &inner);
    is_between("two circles with room within", [&ring(0.0, Z, X, [0.1, 0.1]), &inner], &flat);
    // Two sides of a square in another one: the lines at the corners lean by 45 degrees. Seen from a side, one that leans by 72 degrees isn't across.
    let side = |half: f64, by: f64| Path::new(Curve::Line { start: [-half + by, half, 0.0], direction: [2.0 * half, 0.0, 0.0] }, [0.0, 1.0], false);
    is_between("sides of two squares", [&side(1.0, 0.0), &side(0.6, 0.0)], &flat);
    is_between("a side of a square and a corner of another", [&side(1.0, 0.0), &side(0.1, 0.0)], &flat);
    none("sides that are far beside each other", &side(1.0, 0.0), &side(0.6, 0.85));
    none("circles that are square to each other", &inner, &ring(0.0, Y, X, [1.4, 1.4]));
}

/// Such a surface ends. The plane through the axis of a tube cuts it in halves, but a strip of it from the inside to the outside only cuts one side open, and one that ends within the wall is no cut
/// at all.
fn ends() {
    let tube = alone("tube", &|maker| maker.hoop("tube", &[[1.0, 0.0], [1.5, 0.0], [1.5, 2.0], [1.0, 2.0]]));
    // Not at an angle of 0, where the edges of the tube start
    let line = |radius: f64| Path::new(Curve::Line { start: [radius * 0.8, radius * 0.6, -0.1], direction: [0.0, 0.0, 2.2] }, [0.0, 1.0], false);
    for (from, to, should) in [(1.0, 1.5, NOT_PARTED), (1.0, 1.2, CUT_UNCLEAR), (0.2, 0.7, NOTHING_TO_CUT)] {
        let surface = ruled(&line(from), &line(to), 1e-7).expect("lines side by side");
        let mut work = Work::new(tube.clone(), Vec::new());
        let done = work.apply("cut", &mut |draft| cut(draft, 0, &Cut::through(surface.clone())).map(|_| Deviation::default()));
        let fault = done.err().unwrap_or_else(|| panic!("a strip from {} to {} cut a tube in two", from, to));
        assert!(fault.reason == should, "a strip from {} to {}: {}", from, to, fault);
    }
}

/// Half of a ring whose inner edge is lower than its outer one. In space, the middle between two places at its ends is as near to one end as to the other, but the way between them leads around.
fn ways_around() {
    let model = alone("strip", &|maker| {
        let at = |angle: f64, radius: f64, height: f64| [radius * angle.cos(), radius * angle.sin(), height];
        let rims = [(1.0, 0.0), (1.2, 0.6)].map(|(radius, height)| maker.arc([0.0, 0.0, height], Z, at(0.0, radius, height), at(PI, radius, height)));
        let sides = [PI, 0.0].map(|angle| maker.line(at(angle, 1.0, 0.0), at(angle, 1.2, 0.6)));
        let [low, high] = rims.map(|rim| maker.draft.edges[rim.0].path.clone());
        let surface = ruled(&low, &high, 1e-7).expect("half a cone");
        maker.face("strip", surface, vec![vec![rims[0], sides[0], (rims[1].0, !rims[1].1), (sides[1].0, !sides[1].1)]]);
        maker.body("strip", BodyKind::Sheet, &[]);
    });
    let way = Way::new(&model, Id::new(0));
    // All along the side, since only some places once went to the wrong end
    for k in 0..=64 {
        let part = k as f64 / 64.0;
        let (radius, height) = (1.0 + 0.2 * part, 0.6 * part);
        let start = way.start([radius, 0.0, height], [-0.2, 0.0, -0.6]);
        let end = way.on([-radius, 0.0, height]);
        let middle = way.at(&start, &end, 0.5).0;
        assert!(distance(middle, [0.0, radius, height]) < 1e-3, "the middle of the way at {} is {:?}", part, middle);
        let long = way.length(&start, &end) / radius;
        assert!(long > 3.1 && long < PI + 1e-6, "the way at {} is {} times as long as its radius", part, long);
    }
}

/// The edge between two faces that have these names
fn edge_between(model: &Model, names: [&str; 2]) -> usize {
    let topology = model.topology();
    let of = |name: &str| -> Vec<usize> {
        let faces = topology.faces.ids().filter(|&face| topology.faces[face].name == name);
        faces.flat_map(|face| topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter().map(|step| step.edge.index()))).collect()
    };
    let [one, other] = names.map(of);
    one.into_iter().find(|edge| other.contains(edge)).unwrap_or_else(|| panic!("{:?} don't meet", names))
}

struct Tee {
    /// How wide the nozzle is, as a part of the pipe
    part: f64,
    tilt: f64,
    /// With the cut along straight lines: the elements, and the least scaled Jacobian, about 95% of what it was when this was written
    ruled: (usize, f64),
    /// What the search finds, and the same for it. A nozzle that leans gets better elements from cuts square to a wall.
    cuts: &'static [&'static str],
    found: (usize, f64),
}

fn tee(&Tee { part, tilt, .. }: &Tee) -> Model {
    let c = tilt.to_radians().cos();
    shell_with_neck([0.9, 0.1, 3.0 + 4.0 * part / c], &Neck { bore: 0.9 * part, wall: 0.1 * part, out: 1.0 + 1.5 * tilt.to_radians().tan(), aside: 0.0, tilt, within: None, pad: None })
}

fn tees() {
    let mut wrong = 0;
    let all = [
        Tee { part: 0.86, tilt: 0.0, ruled: (1075, 0.5), cuts: &["along straight lines"], found: (1075, 0.5) },
        Tee { part: 0.97, tilt: 0.0, ruled: (1196, 0.48), cuts: &["along straight lines"], found: (1196, 0.48) },
        Tee { part: 0.9, tilt: 30.0, ruled: (1346, 0.35), cuts: &["square to outside"], found: (1346, 0.35) },
        Tee { part: 0.95, tilt: 45.0, ruled: (1746, 0.22), cuts: &["square to outside", "square to neck"], found: (1943, 0.36) },
    ];
    for own in &all {
        let what = format!("a nozzle of {} that leans by {}", own.part, own.tilt);
        let model = tee(own);
        let [foot, mouth] = [edge_between(&model, ["neck", "outside"]), edge_between(&model, ["bore", "inside"])];
        let rim = edge_between(&model, ["neck", "neck end"]);

        // By hand: one new face, and the far side of the pipe stays as it is.
        let mut work = Work::new(model.clone(), Vec::new());
        cut_from(&mut work, &[foot], &[rim, mouth]).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let now = work.model();
        fits(&what, now);
        let counts = |model: &Model| [model.topology().bodies.len(), model.topology().faces.len(), model.topology().edges.len()];
        let [bodies, faces, edges] = counts(&model);
        assert_eq!(counts(now), [bodies + 1, faces + 1, edges], "{}", what);
        assert!((volume(now) - volume(&model)).abs() < 1e-7 * volume(&model), "{}: the pieces have another volume", what);
        // The nozzle alone, up to somewhere in the wall of the pipe
        let least = now.topology().bodies.ids().map(|body| now.volume(body).value.abs()).fold(f64::INFINITY, f64::min);
        let tube = PI * own.part * own.part * (1.0 - 0.81) * (1.0 + 1.5 * own.tilt.to_radians().tan());
        assert!(least > tube && least < 1.8 * tube, "{}: the nozzle has {}, and its straight part {}", what, least, tube);

        let ruled = work;

        let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.2, Steps::Even);
        let mut work = Work::new(model.clone(), Vec::new());
        let cuts = decompose(&mut work, &[0], &judge).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let is_known = cuts.len() == own.cuts.len() && cuts.iter().zip(own.cuts).all(|(cut, known)| cut.starts_with(known));
        assert!(is_known, "{}: {:?}", what, cuts);
        for (model, (elements, worst)) in [(ruled.model(), own.ruled), (work.model(), own.found)] {
            for order in [Order::First, Order::Second] {
                let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(0.2)) };
                let checked = mesh_checked(model, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
                let count = checked.made.mesh.element_count();
                let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
                if count.abs_diff(elements) * 10 > elements || least < worst {
                    println!("{} {:?}: {} elements in place of {}, scaled Jacobians from {:.3}", what, order, count, elements, least);
                    wrong += 1;
                }
            }
        }
    }
    assert!(wrong == 0, "{} meshes have changed", wrong);

    let model = tee(&all[0]);
    let foot = edge_between(&model, ["neck", "outside"]);
    let refused = |to: &[usize]| {
        let mut work = Work::new(model.clone(), Vec::new());
        let fault = cut_from(&mut work, &[foot], to).expect_err("there is nothing to cut to");
        assert!(fault.place.is_some() && work.changes().is_empty() && volume(work.model()) == volume(&model), "{}", fault);
        fault.reason
    };
    assert!(refused(&[]) == NOTHING_TO_CUT && refused(&[foot]) == NOTHING_TO_CUT);
    // Lines to the end of the pipe go neither inwards nor outwards all along, and leave the material.
    let end = edge_between(&model, ["outside", "rim"]);
    let reason = refused(&[end]);
    assert!([CUT_UNCLEAR, NOTHING_TO_CUT].contains(&reason), "{}", reason);
}

fn main() {
    surfaces();
    ends();
    ways_around();
    tees();
    println!("ruled: ok");
}
