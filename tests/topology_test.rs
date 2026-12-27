//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep model_samples
//! build: release
//! Cuts and merges of faces and edges, at which the shape stays as it is, and those that have to be refused.

use std::f64::consts::PI;

use fault::{Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::{Vector, add, cross, distance, sub};
use geom_model::Draft;
use geom_shape::{Basic, Curve, Kind, Path, Place, SplineCurve, Surface, Turned};
use model_samples::{Maker, Side, X, Z, check, counts, fits, is_close, plane, reversed, scaled, state, volume, work};
use prep::Work;
use virtual_topo::{Deviation, NOT_JOINABLE, Region, divide_face, merge_edges, merge_faces, plan_edge_merge, plan_face_merge, split_edge, split_face, split_ring};

/// Does one edit that moves nothing.
fn edit(work: &mut Work, step: &mut dyn FnMut(&mut Draft) -> Result<(), Fault>) {
    work.apply("edit", &mut |draft| step(draft).map(|_| Deviation::default())).unwrap_or_else(|fault| panic!("it can be done: {}", fault));
}

fn vertex_at(work: &Work, at: Vector) -> usize {
    let all = &work.model().topology().vertices;
    all.ids().find(|&vertex| distance(all[vertex].point, at) < 1e-6).expect("there is a vertex").index()
}

/// Asserts that a draft refuses something because of its form.
fn is_refused<T>(what: &str, result: Result<T, Fault>) {
    match result {
        Ok(_) => panic!("{}: it was done", what),
        Err(fault) => assert!(fault.reason == NOT_JOINABLE && fault.place.is_some(), "{}: {}", what, fault),
    }
}

/// A flat sheet
fn sheet(corners: &[Vector]) -> Work {
    let mut maker = Maker::default();
    maker.flat("sheet", corners, Vec::new());
    maker.body("sheet", BodyKind::Sheet, &[]);
    work(maker)
}

const SQUARE: [Vector; 4] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];

fn edges() {
    // Two edges meet at each corner of a sheet, and it stays a corner.
    let mut work = sheet(&SQUARE);
    is_refused("a corner", plan_edge_merge(&work.model().draft(), 1, 5.0));
    assert!(work.merge_smooth_edges(1.0).is_empty() && work.changes().is_empty());

    // How far a vertex is from its curve stays known, whichever of two edges had it.
    for (moved, name) in [(0, "the first"), (1, "the second")] {
        let mut work = sheet(&SQUARE);
        edit(&mut work, &mut |draft| {
            split_edge(draft, 0, 0.5, None)?;
            draft.vertices[moved].point[1] -= 1e-4;
            for edge in 0..draft.edges.len() {
                if draft.edges[edge].ends.contains(&moved) {
                    draft.edges[edge].off += 1e-4;
                    draft.edge_changed(edge);
                }
            }
            Ok(())
        });
        fits("a moved corner", work.model());
        let middle = vertex_at(&work, [1.0, 0.0, 0.0]);
        edit(&mut work, &mut |draft| merge_edges(draft, middle, 1.0).map(|_| ()));
        assert_eq!(counts(work.model()), [1, 4, 4]);
        fits(&format!("an edge that was off at {} part", name), work.model());
    }

    // A cone stands with its tip on the middle of an edge, so the vertex there has to stay.
    let mut maker = Maker::default();
    let corners = [[-1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 2.0, 0.0], [-1.0, 2.0, 0.0]];
    maker.flat("sheet", &corners, Vec::new());
    let ring = maker.circle([0.0, 0.0, 1.0], Z, 0.5);
    let cone = Surface::Basic(Basic { place: Place::at([0.0, 0.0, 1.0]), kind: Kind::Cone { radius: 0.5, slope: 0.5 } });
    let face = maker.face("cone", cone, vec![reversed(&[ring])]);
    maker.draft.faces[face].inner.push(1);
    maker.body("sheet", BodyKind::Sheet, &[]);
    let mut work = model_samples::work(maker);
    assert_eq!(counts(work.model()), [2, 6, 5], "one vertex is a corner and a tip");
    is_refused("a corner at a tip", plan_edge_merge(&work.model().draft(), vertex_at(&work, [0.0; 3]), 1.0));
    assert!(work.merge_smooth_edges(1.0).is_empty() && work.changes().is_empty());

    // A ring that starts elsewhere is another path, so its face is measured again.
    let mut maker = Maker::default();
    maker.turned(&[(1.0, 0.0), (1.0, 2.0)]);
    maker.body("shaft", BodyKind::Solid, &[]);
    let mut work = model_samples::work(maker);
    let before = state(&work);
    edit(&mut work, &mut |draft| split_ring(draft, 0, 1.0, None).map(|_| ()));
    check("a ring that starts elsewhere", &mut work, 2.0 * PI, before.1, before);

    // A hole touches the outline at a corner, and goes. The corner stays, although a closed edge was there.
    let mut maker = Maker::default();
    let mut corners = SQUARE.to_vec();
    corners.insert(1, [1.0, 0.0, 0.0]);
    let hole = maker.circle_from([1.0, 0.5, 0.0], Z, scaled([0.0, 1.0, 0.0], -1.0), 0.5);
    maker.flat("sheet", &corners, vec![reversed(&[hole])]);
    maker.body("sheet", BodyKind::Sheet, &[]);
    let mut work = model_samples::work(maker);
    assert_eq!(counts(work.model()), [1, 6, 5]);
    edit(&mut work, &mut |draft| {
        draft.faces[0].loops.pop();
        draft.faces[0].known = None;
        Ok(())
    });
    assert_eq!(counts(work.model()), [1, 5, 5]);
}

fn merges() {
    // One flat face above a block in two parts, the second of which has its normal inwards
    let mut maker = Maker::default();
    maker.flat("below", &[[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [3.0, 2.0, 0.0], [3.0, 0.0, 0.0]], Vec::new());
    maker.flat("above", &[[0.0, 0.0, 1.0], [3.0, 0.0, 1.0], [0.0, 2.0, 1.0]], Vec::new());
    let turned = maker.flat("above too", &[[0.0, 2.0, 1.0], [3.0, 2.0, 1.0], [3.0, 0.0, 1.0]], Vec::new());
    let around = [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]];
    for k in 0..4 {
        let ([x, y], [p, q]) = (around[k], around[(k + 1) % 4]);
        maker.flat("side", &[[x, y, 0.0], [p, q, 0.0], [p, q, 1.0], [x, y, 1.0]], Vec::new());
    }
    maker.body("block", BodyKind::Solid, &[turned]);
    let mut block = work(maker);
    let before = state(&block);
    assert_eq!(before, (6.0, [7, 13, 8]));
    let failed = block.merge_same_faces(1e-9);
    assert!(failed.is_empty() && block.changes().len() == 1, "{:?}", failed);
    check("faces whose normals differ", &mut block, 6.0, [6, 12, 8], before);

    // A triangle folded back over a square lies in the same plane, and isn't a part of the same face.
    let mut maker = Maker::default();
    maker.flat("square", &SQUARE, Vec::new());
    maker.flat("fold", &[[2.0, 2.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1.0, 0.0]], Vec::new());
    maker.body("folded", BodyKind::Sheet, &[]);
    let mut folded = work(maker);
    is_refused("a fold", plan_face_merge(&folded.model().draft(), 0, 1, 1e-6));
    assert!(folded.merge_same_faces(1e-6).is_empty() && folded.changes().is_empty());

    // A small face that is tilted a little gets the larger one's surface, however they are given.
    let mut maker = Maker::default();
    maker.flat("large", &[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 2.0, 0.0], [0.0, 2.0, 0.0]], Vec::new());
    maker.flat("small", &[[3.0, 0.0, 0.0], [4.0, 0.0, 1e-3], [4.0, 2.0, 1e-3], [3.0, 2.0, 0.0]], Vec::new());
    maker.body("bent", BodyKind::Sheet, &[]);
    let mut bent = work(maker);
    for (one, other) in [(0, 1), (1, 0)] {
        let plan = plan_face_merge(&bent.model().draft(), one, other, 0.01).unwrap();
        assert!((plan.kept, plan.gone) == (0, 1) && (plan.deviation.distance - 1e-3).abs() < 1e-7, "{:?}", plan);
    }
    assert!(bent.merge_same_faces(5e-4).is_empty() && bent.changes().is_empty(), "that is too much");
    assert!(bent.merge_same_faces(0.01).is_empty());
    assert!(counts(bent.model())[0] == 1 && (bent.changes()[0].deviation.distance - 1e-3).abs() < 1e-7, "{}", bent.changes()[0]);

    // A cone of two parts keeps its tip, and what is attached there.
    let mut maker = Maker::default();
    let [low, high] = [(0.0, 1.0), (0.4, 0.8)].map(|(z, radius)| maker.circle([0.0, 0.0, z], Z, radius));
    let cone = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Cone { radius: 1.0, slope: -0.5 } });
    maker.face("below", plane([0.0; 3], scaled(Z, -1.0)), vec![reversed(&[low])]);
    maker.face("foot", cone.clone(), vec![vec![low], reversed(&[high])]);
    maker.face("top", cone, vec![vec![high]]);
    maker.body("cone", BodyKind::Solid, &[]);
    for (at, larger) in [(0.4, "top"), (1.2, "foot")] {
        let mut maker = maker.clone();
        // The larger one of both parts is the top at first, and then the foot.
        let radius = 1.0 - at / 2.0;
        let mut moved = Maker::default();
        let ring = moved.circle([0.0, 0.0, at], Z, radius);
        maker.draft.edges[high.0].path = moved.draft.edges[ring.0].path.clone();
        maker.draft.vertices[1].point = [radius, 0.0, at];
        let mut cone = model_samples::work(maker);
        let before = state(&cone);
        assert_eq!(before.1, [3, 2, 1]);
        let tip = Subject::Vertex(vertex_at(&cone, [0.0, 0.0, 2.0]) as u32);
        cone.add_to_group("tip", &[tip]).unwrap();
        let failed = cone.merge_same_faces(1e-9);
        assert!(failed.is_empty(), "{}: {:?}", larger, failed);
        let change = &cone.changes()[0];
        assert!(change.added.is_empty() && change.joined[0].0.name == larger, "{:?}", change);
        check("a cone of two parts", &mut cone, 2.0 * PI / 3.0, [2, 1, 1], before);
    }
}

fn cuts() {
    // An L, whose hollow corner is on the straight way between two others, or whose cut would run outside
    let corners = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
    let mut work = sheet(&corners);
    let at = |work: &Work, k: usize| vertex_at(work, corners[k]);
    for (from, to, why) in [(1, 5, "through a corner"), (2, 4, "outside")] {
        is_refused(why, split_face(&mut work.model().draft(), 0, at(&work, from), at(&work, to), 0));
    }
    let (from, to) = (at(&work, 0), at(&work, 3));
    edit(&mut work, &mut |draft| split_face(draft, 0, from, to, 0).map(|_| ()));
    assert_eq!(counts(work.model()), [2, 7, 6]);
    for face in work.model().topology().faces.ids() {
        is_close("half of an L", work.model().area(face).value, 1.5);
    }

    // A round hole all but touches the middle of the cut, or lies on one side of it.
    let from_cut = |away: f64| [1.0 + away * 0.5f64.sqrt(), 1.0 - away * 0.5f64.sqrt(), 0.0];
    for (radius, away) in [(0.3, 0.3 + 1e-8), (0.3, 0.5), (0.3, -0.5)] {
        let mut maker = Maker::default();
        let hole = maker.circle(from_cut(away), Z, radius);
        maker.flat("sheet", &SQUARE, vec![reversed(&[hole])]);
        maker.body("sheet", BodyKind::Sheet, &[]);
        let mut work = model_samples::work(maker);
        let [from, to] = [0, 2].map(|k| vertex_at(&work, SQUARE[k]));
        if away.abs() < 0.31 {
            is_refused("beside a hole", split_face(&mut work.model().draft(), 0, from, to, 0));
            continue;
        }
        edit(&mut work, &mut |draft| split_face(draft, 0, from, to, 0).map(|_| ()));
        let model = work.model();
        assert_eq!(counts(model), [2, 6, 4]);
        for face in model.topology().faces.ids() {
            let has_hole = model.topology().faces[face].loops.len() == 2;
            is_close("a part of a sheet with a hole", model.area(face).value, 2.0 - if has_hole { PI * radius * radius } else { 0.0 });
            let mut on_hole = from_cut(away);
            on_hole[0] += radius;
            let on = model.project_to_face(face, on_hole);
            let ring = model.topology().faces[face].loops.last().unwrap();
            let near = ring.edges.iter().map(|step| model.project_to_edge(step.edge, on_hole).distance).fold(f64::INFINITY, f64::min);
            assert!(on.distance < 1e-9 && has_hole == (near < 1e-9), "the hole is where it was");
            // A place on the other side from the hole belongs to the part without it.
            assert_eq!(model.is_within(face, model.project_to_face(face, from_cut(-away)).uv), !has_hole);
        }
    }

    // A cut around a cylinder, by turns
    for turns in [0, 1, -2] {
        let mut maker = Maker::default();
        maker.turned(&[(1.0, 0.0), (1.0, 2.0)]);
        maker.body("shaft", BodyKind::Solid, &[]);
        let mut shaft = model_samples::work(maker);
        edit(&mut shaft, &mut |draft| {
            let ends = [split_ring(draft, 0, 0.0, None)?, split_ring(draft, 1, 0.0, None)?];
            split_face(draft, 2, ends[0], ends[1], turns).map(|_| ())
        });
        let model = shaft.model();
        fits("a shaft with a cut", model);
        assert_eq!(counts(model), [3, 3, 2]);
        is_close("a shaft with a cut", volume(model), 2.0 * PI);
        let cut = model.topology().edges.ids().last().unwrap();
        let around = 2.0 * PI * turns as f64;
        is_close(&format!("a cut with {} turns", turns), model.length(cut).value, (4.0 + around * around).sqrt());
    }

    // What isn't on the face, or is all of it
    let mut maker = Maker::default();
    maker.prism(&SQUARE.map(Side::Straight), 1.0);
    maker.body("block", BodyKind::Solid, &[]);
    let block = model_samples::work(maker);
    let mut draft = block.model().draft();
    let above = vertex_at(&block, [0.0, 0.0, 1.0]);
    is_refused("a vertex that isn't there", split_face(&mut draft, 0, 0, above, 0));
    is_refused("faces that don't meet", merge_faces(&mut draft, 0, 1, 10.0));
    is_refused("a face with itself", merge_faces(&mut draft, 0, 0, 10.0));
}

/// Places on a band around a torus, wherever its parameters start
fn bands() {
    let (major, minor, count) = (2.0, 0.5, 6);
    for number in 0..12 {
        let start = number as f64 * PI / 6.0;
        // A quarter of the tube all along the ring, a quarter of the ring all around the tube, as in an elbow, and all but a cut
        for (name, wide) in [("along", PI / 2.0), ("elbow", PI / 2.0), ("cut", 2.0 * PI)] {
            let mut maker = Maker::default();
            let ends = [start, start + wide];
            let loops = if name == "elbow" {
                let rings = ends.map(|u| maker.circle_from(scaled([u.cos(), u.sin(), 0.0], major), [u.sin(), -u.cos(), 0.0], Z, minor));
                // A ring that turns from z towards the outside. The face is on its left where the elbow starts.
                vec![reversed(&rings[..1]), vec![rings[1]]]
            } else {
                let rings = ends.map(|v| maker.circle([0.0, 0.0, minor * v.sin()], Z, major + minor * v.cos()));
                vec![vec![rings[0]], reversed(&rings[1..])]
            };
            let torus = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major, minor } });
            let trace = maker.draft.trace(&loops, &torus);
            let places = virtual_topo::places(&torus, &trace, count);
            assert_eq!(places.len(), count * count, "{} from {}", name, start);
            let k = if name == "elbow" { 0 } else { 1 };
            for uv in places {
                let on = (uv[k] - start).rem_euclid(2.0 * PI);
                assert!(on < wide, "{} from {}: {:?}", name, start, uv);
            }
            maker.face("band", torus, loops);
            maker.body(name, BodyKind::Sheet, &[]);
            let model = maker.draft.clone().finish().unwrap().model;
            let face = model.topology().faces.ids().next().unwrap();
            let part = wide / (2.0 * PI);
            // The outer half of the tube is longer than the inner one.
            let more = if name == "along" { minor * minor * 2.0 * PI * (ends[1].sin() - ends[0].sin()) } else { 0.0 };
            is_close(name, model.area(face).value, 4.0 * PI * PI * major * minor * part + more);
        }
    }
}

/// A ball with a cut in it is still all of a ball, wherever its poles are.
fn cut_balls() {
    let (one, other) = ([0.6, 0.0, 0.8], [0.8, 0.0, -0.6]);
    for (axis, end, name) in [
        (Z, other, "along a meridian"), ([0.0, 1.0, 0.0], other, "around the axis"), ([0.48, 0.6, 0.64], other, "askew"),
        (one, other, "from a pole"), (one, scaled(one, -1.0), "from pole to pole"),
    ] {
        let mut maker = Maker::default();
        let (edge, _) = maker.arc([0.0; 3], [0.0, 1.0, 0.0], one, end);
        maker.face("ball", model_samples::ball([0.0; 3], axis, 1.0), vec![vec![(edge, true), (edge, false)]]);
        maker.body(name, BodyKind::Solid, &[]);
        is_close(name, volume(work(maker).model()), 4.0 / 3.0 * PI);
    }
}

/// Loops through a pole have a step there that takes no way, on both sides and in both directions. A whole ball has two poles, and half of
/// one that turns around an axis has one.
fn poles() {
    let quarter = std::f64::consts::FRAC_PI_2;
    for kind in ["ball", "to the pole", "from the pole"] {
        for (turn, wide) in [(0.0f64, 0.5f64), (1.0, 2.0), (2.5, 3.5), (4.0, 6.0), (5.5, 3.5), (5.5, 6.0)] {
            for is_above in [true, false] {
                let name = format!("a sector from {} over {}, {}, above: {}", turn, wide, kind, is_above);
                let pole = if is_above { Z } else { scaled(Z, -1.0) };
                let (surface, is_outward) = if kind == "ball" { (model_samples::ball([0.0; 3], Z, 1.0), true) } else {
                    let is_to = kind == "to the pole";
                    let (from, to) = if is_to { (X, pole) } else { (pole, X) };
                    let curve = Curve::Ellipse { place: model_samples::place([0.0; 3], cross(from, to), from), radii: [1.0; 2] };
                    (Surface::Turned(Box::new(Turned::new(Place::at([0.0; 3]), curve, [0.0, quarter], false))), is_to == is_above)
                };
                let ends = [turn, turn + wide].map(|u| [u.cos(), u.sin(), 0.0]);
                let mut maker = Maker::default();
                let equator = maker.arc([0.0; 3], Z, ends[0], ends[1]);
                let sides = ends.map(|end| maker.arc([0.0; 3], cross(end, pole), end, pole));
                let ring = vec![equator, sides[1], (sides[0].0, !sides[0].1)];
                maker.face("sector", surface, vec![if is_above == is_outward { ring } else { reversed(&ring) }]);
                maker.body("sector", BodyKind::Sheet, &[]);
                let work = work(maker);
                let face = work.model().topology().faces.ids().next().unwrap();
                is_close(&name, work.model().area(face).value, wide);
                let shape = work.model().shape(face);
                assert_eq!(shape.trace.turns(shape.surface.range()), Some(vec![[0, 0]]), "{}: it doesn't go around the pole", name);
                fits(&name, work.model());
            }
        }
    }
}

/// Areas of the parts that a new line leaves of a sheet
fn divided(what: &str, maker: Maker, new: usize) -> Vec<f64> {
    let mut draft = maker.draft.clone();
    draft.tolerance = 1e-2;
    let reason = NOT_JOINABLE;
    let parts = divide_face(&mut draft, 0, &[new], reason).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
    let model = draft.finish().unwrap_or_else(|fault| panic!("{}: {}", what, fault)).model;
    assert_eq!(model.topology().faces.len(), parts.len(), "{}", what);
    let mut areas: Vec<f64> = model.topology().faces.ids().map(|face| model.area(face).value).collect();
    areas.sort_by(f64::total_cmp);
    areas
}

/// Faces that a line divides in ways that rounding makes hard to see. The lines of imported parts are like that.
fn divides() -> usize {
    let mut count = 0;
    // An arc leaves the lower side without a corner, so both are as high for a while. The sheet is far from the origin, in all four positions.
    for (x, y) in [(0.0, 17.5), (0.0, -17.5), (17.5, 0.0), (-500.0, 800.0)] {
        for turn in 0..4 {
            let angle = turn as f64 * PI / 2.0;
            let at = |u: f64, v: f64| {
                let (u, v) = (u - 1.0, v - 1.0);
                [x + (u * angle.cos() - v * angle.sin()).round(), y + (u * angle.sin() + v * angle.cos()).round(), 0.0]
            };
            let mut maker = Maker::default();
            maker.flat("sheet", &[at(0.0, 0.0), at(1.0, 0.0), at(2.0, 0.0), at(2.0, 1.0), at(2.0, 2.0), at(0.0, 2.0)], Vec::new());
            // The plane's own origin stays where all have it.
            maker.draft.faces[0].surface = plane([0.0; 3], Z);
            maker.body("sheet", BodyKind::Sheet, &[]);
            let (arc, _) = maker.arc(at(1.0, 1.0), Z, at(1.0, 0.0), at(2.0, 1.0));
            let areas = divided("an arc beside a side", maker, arc);
            assert!(areas.len() == 2 && (areas[0] - (1.0 - PI / 4.0)).abs() < 1e-9 && (areas[0] + areas[1] - 4.0).abs() < 1e-9, "at {} {}, turn {}: {:?}", x, y, turn, areas);
            count += 1;
        }
    }
    // A line that ends a little beside both vertices, before or behind them, across a leaning strip as wide as the way up
    let gap = 1e-3;
    for lean in [0.0, 0.3, -0.7] {
        for number in 0..81 {
            let step = |power: u32| ((number / 3usize.pow(power)) % 3) as f64 - 1.0;
            let corners = [[lean * 4.0, 0.0, 0.0], [lean * 4.0 + 1.0, 0.0, 0.0], [lean * 2.0 + 1.0, 2.0, 0.0], [1.0, 4.0, 0.0], [0.0, 4.0, 0.0], [lean * 2.4, 1.6, 0.0]];
            let mut maker = Maker::default();
            maker.flat("sheet", &corners, Vec::new());
            maker.body("sheet", BodyKind::Sheet, &[]);
            let ends = [2, 5].map(|k| maker.vertex(corners[k]));
            let start = add(corners[2], [gap * step(0), gap * step(1), 0.0]);
            let end = add(corners[5], [gap * step(2), gap * step(3), 0.0]);
            let path = Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false);
            let (line, _) = maker.edge(ends, path);
            let what = format!("a loose line, {} at a lean of {}", number, lean);
            let areas = divided(&what, maker, line);
            // The lower part is a quadrilateral, by the formula for polygons.
            let lower: Vec<Vector> = [0, 1, 2, 5].map(|k| corners[k]).to_vec();
            let part = (0..4).map(|k| cross(lower[k], lower[(k + 1) % 4])[2]).sum::<f64>() / 2.0;
            let expected = [part.min(4.0 - part), part.max(4.0 - part)];
            assert!(areas.len() == 2 && (0..2).all(|k| (areas[k] - expected[k]).abs() < 4.0 * gap), "{}: {:?} for {:?}", what, areas, expected);
            count += 1;
        }
    }
    count
}

/// Beyond a corner, the nearest place on the outline is the corner, and the edges there don't tell inside from outside. Edges that are splines
/// have it almost at their ends, and not quite.
fn beyond_corners() -> usize {
    let mut count = 0;
    for number in 0..24 {
        let angle = number as f64 * PI / 12.0 + 0.1;
        let turned = |[x, y]: [f64; 2]| [x * angle.cos() - y * angle.sin(), x * angle.sin() + y * angle.cos(), 0.0];
        // A flat strip with a blunt nose, as between two parts of a housing
        let outline = [[-10.0, 0.0], [10.0, 0.0], [10.02, 0.1], [9.9, 0.02], [-9.9, 0.02], [-10.02, 0.1]];
        let corners = outline.map(turned);
        let mut maker = Maker::default();
        let steps: Vec<(usize, bool)> = (0..6).map(|k| {
            let [a, b] = [corners[k], corners[(k + 1) % 6]];
            let points = [0.0, 0.31, 0.72, 1.0].map(|part| add(a, scaled(sub(b, a), part)));
            let curve = SplineCurve::new(3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], &points, None).expect("a curve");
            let ends = [maker.vertex(a), maker.vertex(b)];
            maker.edge(ends, Path::new(Curve::Spline(curve), [0.0, 1.0], false))
        }).collect();
        let surface = plane([0.0; 3], Z);
        let loops = vec![steps];
        let region = Region::new(&maker.draft, &surface, &loops);
        for corner in outline {
            for k in 0..64 {
                let way = k as f64 * PI / 32.0 + 0.01;
                for far in [0.001, 0.05, 2.0] {
                    let at = [corner[0] + far * way.cos(), corner[1] + far * way.sin()];
                    // Even and odd crossings of a ray along y
                    let crossings = (0..6).filter(|&k| {
                        let ([a, b], [c, d]) = (outline[k], outline[(k + 1) % 6]);
                        (a <= at[0]) != (c <= at[0]) && b + (at[0] - a) / (c - a) * (d - b) > at[1]
                    }).count();
                    let uv = surface.project(turned(at)).uv;
                    assert_eq!(region.has(uv), crossings % 2 == 1, "turned by {}: {:?} beside {:?}", angle, at, corner);
                    count += 1;
                }
            }
        }
    }
    count
}

fn main() {
    edges();
    merges();
    cuts();
    bands();
    cut_balls();
    poles();
    let (lines, places) = (divides(), beyond_corners());
    println!("topology: ok, {} faces divided by lines that are hard to follow, {} places around sharp corners", lines, places);
}
