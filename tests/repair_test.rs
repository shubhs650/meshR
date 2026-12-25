//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep model_samples
//! build: release
//! Models that are broken in one way each: what the diagnosis says of them, and what a repair makes of them.

use std::f64::consts::PI;

use fault::{Fault, Reason, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::{Vector, distance};
use geom_model::{Draft, Stretch, Trace};
use geom_shape::{Basic, Curve, Kind, Place, SplineCurve, Surface, Swept};
use model_samples::{Maker, Side, X, Y, Z, ball, check, counts, cylinder, fits, is_close, plane, reversed, scaled, state, volume, work};
use prep::{Limits, Work, diagnose};
use virtual_topo::{Deviation, merge_edges, merge_faces, split_edge, split_face, split_ring};

const LIMITS: Limits = Limits { edge: 0.01, width: 0.01, gap: 1e-6 };

/// The reasons of all findings, with how often each comes
fn reasons(work: &Work) -> Vec<(&'static str, usize)> {
    let mut all: Vec<(&'static str, usize)> = Vec::new();
    for finding in diagnose(work.model(), 0.1, work.open(), LIMITS) {
        assert!(finding.fault.place.is_some() || !work.open().is_empty(), "it says where: {}", finding.fault);
        let name = finding.fault.reason.0;
        match all.iter_mut().find(|known| known.0 == name) {
            Some(known) => known.1 += 1,
            None => all.push((name, 1)),
        }
    }
    all.sort();
    all
}

fn vertex_at(work: &Work, at: Vector) -> usize {
    let all = &work.model().topology().vertices;
    all.ids().find(|&vertex| distance(all[vertex].point, at) < 1e-6).expect("there is a vertex").index()
}

fn face_named(work: &Work, name: &str) -> usize {
    let all = &work.model().topology().faces;
    all.ids().find(|&face| all[face].name == name).unwrap_or_else(|| panic!("there is a face {}", name)).index()
}

/// Asserts that a step is refused with a reason and changes nothing.
fn is_refused(what: &str, work: &mut Work, reason: Reason, step: &mut dyn FnMut(&mut Work) -> Option<Fault>) {
    let before = (state(work), work.changes().len());
    let fault = step(work).unwrap_or_else(|| panic!("{}: it was done", what));
    assert!(fault.reason == reason && fault.place.is_some(), "{}: {}", what, fault);
    assert_eq!((state(work), work.changes().len()), before, "{}: nothing has changed", what);
}

fn single(maker: Maker, name: &str, inwards: &[usize]) -> Work {
    let mut maker = maker;
    maker.body(name, BodyKind::Solid, inwards);
    work(maker)
}

/// Faces that hang together nowhere, with edges and vertices off by up to a gap
fn sewing() {
    for (seed, gap) in [(1, 0.0), (2, 1e-7), (3, 1e-5), (4, 1e-3), (5, 1e-3), (6, 1e-3)] {
        // With no gap at all, the faces still have their own edges.
        let mut block = Maker::with_gaps(if gap == 0.0 { 1e-15 } else { gap }, seed);
        block.block([3.0, 2.0, 1.0], [Vec::new(), Vec::new()]);
        let mut round = Maker::with_gaps(gap.max(1e-15), seed);
        let outline = [
            Side::Straight([0.0, 0.0, 0.0]), Side::Straight([2.0, 0.0, 0.0]), Side::Around([2.0, 1.0, 0.0], [1.0, 1.0, 0.0], true),
            Side::Straight([1.0, 2.0, 0.0]), Side::Straight([0.0, 2.0, 0.0]),
        ];
        round.prism(&outline, 1.5);
        let mut shaft = Maker::with_gaps(gap.max(1e-15), seed);
        shaft.turned(&[(1.0, 0.0), (1.0, 1.0), (0.5, 1.0), (0.4, 2.0)]);
        let cone = PI / 3.0 * (0.25 + 0.2 + 0.16);
        for (name, maker, truth, area, expected) in [
            ("a block", block, 6.0, 22.0, [6, 12, 8]), ("a round corner", round, 1.5 * (3.0 + PI / 4.0), 20.0, [7, 15, 10]),
            ("a shaft", shaft, PI + cone, 20.0, [5, 4, 0]),
        ] {
            let mut maker = maker;
            maker.draft.tolerance = 2.0 * gap;
            for kind in [BodyKind::Solid, BodyKind::Sheet] {
                let what = format!("{} with gaps of {:.0e}, as {:?}", name, gap, kind);
                let mut own = maker.clone();
                own.body(name, kind, &[]);
                let mut work = work(own);
                assert_eq!(work.open().is_empty(), kind == BodyKind::Sheet, "{}: before", what);
                let before = state(&work);
                if gap > 0.0 {
                    let least = gap / 1000.0;
                    if kind == BodyKind::Solid {
                        is_refused(&what, &mut work, prep::NOT_SEWN, &mut |work| work.sew(least).err());
                    }
                }
                let moved = work.sew(2.0 * gap + 1e-12).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
                assert!(moved.distance <= 2.0 * gap + 1e-12 && moved.distance >= 0.2 * gap, "{}: {:?}", what, moved);
                assert_eq!(counts(work.model()), expected, "{}", what);
                let model = work.model();
                fits(&what, model);
                assert!(work.open().is_empty() && model.topology().faults().is_empty(), "{}: {:?}", what, work.open());
                let body = model.topology().bodies.ids().next().unwrap();
                assert!(model.topology().bodies[body].kind == BodyKind::Solid, "{}", what);
                let off = (volume(model) - truth).abs();
                assert!(off <= gap * area + 1e-9, "{}: the volume is off by {:.2e}", what, off);
                // Seen from elsewhere it is the same, but for the holes at vertices.
                let mut draft = model.draft();
                draft.centre = Some([10.0, -20.0, 30.0]);
                draft.faces.iter_mut().for_each(|face| face.known = None);
                let elsewhere = volume(&draft.finish().unwrap().model);
                let holes = 60.0 * counts(model)[2] as f64 * gap * gap;
                assert!((volume(model) - elsewhere).abs() <= holes + 1e-10, "{}: from elsewhere it is {} and not {}", what, elsewhere, volume(model));
                assert!(work.sew(0.1) == Ok(Deviation::default()) && work.changes().len() == 1, "{}: nothing is left to do", what);
                assert!(work.undo() && state(&work) == before, "{}: after a step back", what);
            }
        }
    }
}

/// Faces that turn the wrong way, an edge that meets two, rings that start at different places, and a face that isn't there
fn sewing_more() {
    let size = [3.0, 2.0, 1.0];
    for inwards in [vec![1], vec![0, 3, 4], vec![1, 2, 3, 4, 5], vec![0, 1, 2, 3, 4, 5]] {
        let mut maker = Maker::default();
        maker.block(size, [Vec::new(), Vec::new()]);
        maker.body("turned", BodyKind::Solid, &inwards);
        let all = inwards.len() == 6;
        let mut work = work(maker);
        assert_eq!(work.open().is_empty(), all, "{:?} look inwards", inwards);
        if all {
            assert_eq!(reasons(&work), [("inside-out", 1)]);
        }
        let before = state(&work);
        work.sew(0.0).unwrap();
        check(&format!("{:?} look inwards", inwards), &mut work, 6.0, [6, 12, 8], before);
    }

    // The side at y = 0 is two faces, and those below and above have one edge along both.
    let mut maker = Maker::default();
    let corners = [[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [0.0, 2.0]];
    maker.flat("below", &[3, 2, 1, 0].map(|k| [corners[k][0], corners[k][1], 0.0]), Vec::new());
    maker.flat("above", &corners.map(|[x, y]| [x, y, 1.0]), Vec::new());
    for (a, b) in [([0.0, 0.0], [1.0, 0.0]), ([1.0, 0.0], [3.0, 0.0]), (corners[1], corners[2]), (corners[2], corners[3]), (corners[3], corners[0])] {
        maker.flat("side", &[[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], 1.0], [a[0], a[1], 1.0]], Vec::new());
    }
    let mut parted = single(maker.clone(), "parted", &[]);
    let before = state(&parted);
    assert!(!parted.open().is_empty());
    assert!(reasons(&parted).len() >= 1);
    parted.sew(1e-9).unwrap();
    check("an edge along two faces", &mut parted, 6.0, [7, 15, 10], before);
    let mut sheet = maker.clone();
    sheet.draft.faces.pop();
    sheet.body("a box without a side", BodyKind::Sheet, &[]);
    let mut sheet = work(sheet);
    sheet.sew(1e-9).unwrap();
    assert_eq!(counts(sheet.model()), [6, 15, 10], "a box without a side");
    let body = sheet.model().topology().bodies.ids().next().unwrap();
    assert!(sheet.model().topology().bodies[body].kind == BodyKind::Sheet, "a box without a side stays a sheet");
    maker.draft.faces.pop();
    let mut hole = single(maker, "a solid without a side", &[]);
    is_refused("a solid without a side", &mut hole, prep::NOT_SEWN, &mut |work| work.sew(0.1).err());

    // Two rings that start on different sides
    let mut maker = Maker::default();
    let low = maker.circle([0.0; 3], Z, 1.0);
    maker.face("below", plane([0.0; 3], scaled(Z, -1.0)), vec![reversed(&[low])]);
    let (one, other) = (maker.circle_from([0.0; 3], Z, Y, 1.0), maker.circle_from([0.0, 0.0, 1.0], Z, Y, 1.0));
    maker.face("around", cylinder([0.0; 3], Z, 1.0), vec![vec![one], reversed(&[other])]);
    let back = maker.circle([0.0, 0.0, 1.0], scaled(Z, -1.0), 1.0);
    maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![reversed(&[back])]);
    let mut rings = single(maker, "rings", &[]);
    let before = state(&rings);
    rings.sew(1e-9).unwrap();
    check("rings that start at different places", &mut rings, PI, [3, 2, 0], before);
}

/// What mustn't be sewn, or not that way
fn sewing_rules() {
    // Rings that start on opposite sides
    let mut maker = Maker::default();
    let low = maker.circle([0.0; 3], Z, 1.0);
    maker.face("below", plane([0.0; 3], scaled(Z, -1.0)), vec![reversed(&[low])]);
    let (one, other) = (maker.circle_from([0.0; 3], Z, scaled(X, -1.0), 1.0), maker.circle([0.0, 0.0, 1.0], Z, 1.0));
    maker.face("around", cylinder([0.0; 3], Z, 1.0), vec![vec![one], reversed(&[other])]);
    maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![vec![other]]);
    let mut rings = single(maker, "rings", &[]);
    let before = state(&rings);
    rings.sew(1e-9).unwrap();
    check("rings that start on opposite sides", &mut rings, PI, [3, 2, 0], before);

    // Two corners that are too far apart to be one, although each is near the other's edges. A cut there would leave a tiny edge.
    let near = 0.01;
    let mut maker = Maker::with_gaps(1e-15, 7);
    maker.flat("left", &[[-1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 1.0, 0.0]], Vec::new());
    maker.flat("right", &[[0.8 * near, 0.8 * near, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
    maker.body("sheet", BodyKind::Sheet, &[]);
    let mut apart = work(maker);
    apart.sew(near).unwrap();
    assert_eq!(counts(apart.model()), [2, 8, 7], "only one corner is common");

    // A shaft with a flat side that is little wider than the tolerance. The arc and the chord of its ends have the same corners, and all of
    // the chord is near the arc's ends, but the arc isn't near the chord.
    let half = 0.00375f64;
    let corners = [half, -half].map(|y| [(1.0 - y * y).sqrt(), y, 0.0]);
    let outline = [Side::Around(corners[0], [0.0; 3], true), Side::Straight(corners[1])];
    for outline in [outline, [outline[1], outline[0]]] {
        let mut maker = Maker::with_gaps(1e-15, 8);
        maker.prism(&outline, 2.0);
        let mut flat = single(maker, "with a flat side", &[]);
        flat.sew(0.005).unwrap();
        fits("a shaft with a flat side", flat.model());
        assert_eq!(counts(flat.model()), [4, 6, 4]);
        let angle = 2.0 * half.asin();
        is_close("a shaft with a flat side", volume(flat.model()), 2.0 * PI - (angle - angle.sin()));
    }
}

/// Steps that fail for some of their items, and groups that can't come along
fn steps() {
    let block = || {
        let mut maker = Maker::default();
        maker.block([3.0, 2.0, 1.0], [Vec::new(), Vec::new()]);
        single(maker, "a block", &[])
    };
    let cut = |draft: &mut Draft, edge: usize| {
        let range = draft.edges[edge].path.range();
        split_edge(draft, edge, (range.low + range.high) / 2.0, None).map(|_| Deviation::default())
    };
    let no = || Fault::new(prep::NOT_REMOVABLE, Subject::Request, String::from("it says no"));
    // An edit that fails halfway leaves nothing behind.
    let mut work = block();
    let failed = work.apply_each("cut", &[0, 1, 2], &mut |draft, &edge| {
        cut(draft, edge)?;
        if edge == 1 { Err(no()) } else { Ok(Deviation::default()) }
    });
    assert!(failed.len() == 1 && failed[0].0 == 1, "{:?}", failed);
    assert_eq!(counts(work.model()), [6, 14, 10], "two edges are cut");
    // One that needs what a later one does is tried again.
    let mut work = block();
    let failed = work.apply_each("cut", &[12, 0], &mut |draft, &edge| if edge < draft.edges.len() { cut(draft, edge) } else { Err(no()) });
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(counts(work.model()), [6, 14, 10], "an edge is cut twice");
    // Nothing at all is no step.
    let failed = work.apply_each("cut", &[0], &mut |_, _| Err(no()));
    assert!(failed.len() == 1 && work.changes().len() == 1);

    // A load on one half of a face mustn't grow onto the other half, but one on a vertex may stand for both ends of a short edge.
    let mut work = block();
    let above = face_named(&work, "above");
    let ends = [[0.0, 0.0, 1.0], [3.0, 2.0, 1.0]].map(|at| vertex_at(&work, at));
    work.apply("cut", &mut |draft| split_face(draft, above, ends[0], ends[1], 0).map(|_| Deviation::default())).unwrap();
    work.add_to_group("load", &[Subject::Face(above as u32)]).unwrap();
    let before = state(&work);
    let failed = work.merge_same_faces(1e-9);
    assert!(failed.len() == 1 && failed[0].1.reason == prep::GROUP_MIXED, "{:?}", failed);
    assert_eq!(state(&work), before);
    let mut work = block();
    work.apply("cut", &mut |draft| split_edge(draft, 0, 0.002, None).map(|_| Deviation::default())).unwrap();
    let end = work.model().topology().edges.ids().next().unwrap();
    let end = work.model().topology().edges[end].ends.unwrap()[0];
    work.add_to_group("support", &[Subject::Vertex(end.number())]).unwrap();
    assert!(work.remove_short_edges(0.01).is_empty());
    assert!(work.changes().len() == 2 && work.groups()[0].members.len() == 1, "{:?}", work.groups());
}

/// Narrow faces that are what they should be, and one that hides a trap
fn narrow_faces() {
    // The four faces around a thin plate
    let mut maker = Maker::default();
    maker.block([3.0, 2.0, 0.004], [Vec::new(), Vec::new()]);
    let mut plate = single(maker, "a plate", &[]);
    let before = state(&plate);
    let failed = plate.remove_slivers(0.01);
    assert!(failed.len() == 4 && failed.iter().all(|(_, fault)| fault.reason == prep::NOT_REMOVABLE), "{:?}", failed);
    assert_eq!(state(&plate), before);

    // A step in a shaft, whose narrow face has a slit
    let mut maker = Maker::default();
    maker.turned(&[(1.0, 0.0), (1.0, 1.0), (1.004, 1.0), (1.004, 2.0)]);
    let mut slit = single(maker, "a step", &[]);
    let step = face_named(&slit, "ring 1");
    slit.apply("cut", &mut |draft| {
        let rings: Vec<usize> = draft.faces[step].loops.iter().map(|ring| ring[0].0).collect();
        let ends = [split_ring(draft, rings[0], 0.0, None)?, split_ring(draft, rings[1], 0.0, None)?];
        split_face(draft, step, ends[0], ends[1], 0).map(|_| Deviation::default())
    }).unwrap();
    let failed = slit.remove_slivers(0.01);
    assert!(failed.is_empty(), "{:?}", failed);
    fits("a shaft without its step", slit.model());
    assert_eq!(counts(slit.model())[0], 4, "a shaft without its step");
    assert!((volume(slit.model()) - PI * (1.0 + 1.004f64.powi(2))).abs() < 1e-3, "{}", volume(slit.model()));

    // A step with a narrow round face above it that comes back a little. If the step alone went, the round face would have to go around
    // the whole ring of which it is a part.
    let (a, b, c) = ([1.004, 0.0], [1.002, 0.001], 0.3f64);
    let half = distance([a[0], a[1], 0.0], [b[0], b[1], 0.0]) / 2.0;
    let out = [(b[1] - a[1]) / (2.0 * half), (a[0] - b[0]) / (2.0 * half)];
    let deep = (c * c - half * half).sqrt();
    let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0 - deep * out[k]);
    let mut maker = Maker::default();
    let rings = [[1.0, -1.0], [1.0, 0.0], a, b, [1.002, 1.0]].map(|[radius, z]| maker.circle([0.0, 0.0, z], Z, radius));
    let torus = Surface::Basic(Basic { place: Place::at([0.0, 0.0, middle[1]]), kind: Kind::Torus { major: middle[0], minor: c } });
    let between = |k: usize| vec![vec![rings[k]], reversed(&rings[k + 1..k + 2])];
    maker.face("below", plane([0.0, 0.0, -1.0], scaled(Z, -1.0)), vec![reversed(&rings[..1])]);
    maker.face("shaft", cylinder([0.0; 3], Z, 1.0), between(0));
    maker.face("step", plane([0.0; 3], scaled(Z, -1.0)), vec![reversed(&rings[2..3]), vec![rings[1]]]);
    maker.face("round", torus, between(2));
    maker.face("collar", cylinder([0.0; 3], Z, 1.002), between(3));
    maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![vec![rings[4]]]);
    let mut trap = single(maker, "a trap", &[]);
    let whole = volume(trap.model());
    let mut held = trap.clone();
    held.add_to_group("load", &[Subject::Face(3)]).unwrap();
    let mut failed = held.remove_slivers(0.01);
    failed.sort_by_key(|(face, _)| *face);
    assert!(held.changes().is_empty() && failed.len() == 2, "{:?}", failed);
    assert_eq!([failed[0].1.reason, failed[1].1.reason], [prep::NOT_REMOVABLE, prep::GROUP_LOST]);
    let failed = trap.remove_slivers(0.01);
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(counts(trap.model())[0], 4, "both narrow faces go");
    assert!((volume(trap.model()) - whole).abs() < 1e-3, "the volume was {} and is {}", whole, volume(trap.model()));
}

/// A prism over a square of side 2, one of whose corners is cut by very little
fn small_things() {
    let side = 0.004;
    let mut maker = Maker::default();
    maker.prism(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0 - side, 0.0], [2.0 - side, 2.0, 0.0], [0.0, 2.0, 0.0]].map(Side::Straight), 1.0);
    let mut work = single(maker, "with a sliver", &[]);
    assert_eq!(reasons(&work), [("short-edge", 2), ("sliver-face", 1)]);
    let before = state(&work);
    assert!(work.remove_slivers(0.001).is_empty() && work.changes().is_empty(), "it is wider than that");
    let failed = work.remove_slivers(0.01);
    assert!(failed.is_empty() && work.changes().len() == 1, "{:?}", failed);
    let last = &work.changes()[0];
    assert!(last.deviation.distance > 0.001 && last.deviation.distance < 0.01, "{}", last);
    assert!(last.removed.iter().any(|gone| gone.subject == Subject::Face(4)), "{:?}", last.removed);
    assert!(reasons(&work).iter().all(|found| found.0 == "gap"), "{:?}", reasons(&work));
    assert_eq!(counts(work.model()), [6, 12, 8], "without the sliver");
    assert!((volume(work.model()) - 4.0).abs() < 2.0 * side, "without the sliver: {}", volume(work.model()));
    assert!(work.undo() && state(&work) == before);

    // A step in an edge between two flat faces that goes nowhere
    let mut maker = Maker::default();
    maker.prism(&[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]].map(Side::Straight), 1.0);
    let mut work = single(maker, "with a short edge", &[]);
    let edge = work.model().topology().edges.ids().next().unwrap().index();
    work.apply("cut", &mut |draft| split_edge(draft, edge, 0.002, None).map(|_| Deviation::default())).unwrap();
    assert_eq!(counts(work.model()), [6, 13, 9]);
    assert_eq!(reasons(&work), [("short-edge", 1)]);
    let before = state(&work);
    let mut merged = work.clone();
    let failed = work.remove_short_edges(0.01);
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(counts(work.model()), [6, 12, 8]);
    assert!((volume(work.model()) - 4.0).abs() < 0.005 && (work.changes()[1].deviation.distance - 0.004).abs() < 1e-9, "{}", work.changes()[1]);
    assert!(work.undo() && state(&work) == before);
    let failed = merged.merge_smooth_edges(1.0);
    assert!(failed.is_empty(), "{:?}", failed);
    check("a cut edge that is one again", &mut merged, 4.0, [6, 12, 8], before);
}

/// Cuts and merges of faces and edges, which leave the shape as it is
fn virtual_edges() {
    let mut maker = Maker::default();
    maker.block([3.0, 2.0, 1.0], [Vec::new(), Vec::new()]);
    let mut work = single(maker, "a block", &[]);
    let whole = state(&work);
    let above = face_named(&work, "above");
    let [a, b, c] = [[0.0, 0.0, 1.0], [3.0, 2.0, 1.0], [3.0, 0.0, 1.0]].map(|at| vertex_at(&work, at));
    work.add_to_group("load", &[Subject::Face(above as u32)]).unwrap();
    work.apply("cut above", &mut |draft| split_face(draft, above, a, b, 0).map(|_| Deviation::default())).unwrap();
    let cut = state(&work);
    assert_eq!(cut.1, [7, 13, 8]);
    is_close("cut above", cut.0, 6.0);
    assert_eq!(work.groups()[0].members.len(), 2, "both parts carry the load");
    is_refused("a cut along an edge", &mut work, virtual_topo::NOT_JOINABLE, &mut |work| {
        work.apply("cut", &mut |draft| split_face(draft, above, a, c, 0).map(|_| Deviation::default())).err()
    });
    // One of two parts can't lose the load, nor a face beside them get it.
    let side = face_named(&work, "side 0");
    is_refused("faces with an edge", &mut work, virtual_topo::NOT_JOINABLE, &mut |work| {
        work.apply("merge", &mut |draft| merge_faces(draft, above, side, 1e-6).map(|done| done.1)).err()
    });
    let failed = work.merge_same_faces(1e-9);
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(work.groups()[0].members.len(), 1, "one face carries the load again");
    assert_eq!(work.changes()[1].joined.len(), 1, "{:?}", work.changes()[1].joined);
    check("one face above again", &mut work, 6.0, whole.1, cut);
    is_refused("a corner", &mut work, virtual_topo::NOT_JOINABLE, &mut |work| {
        work.apply("merge", &mut |draft| merge_edges(draft, a, 5.0).map(|_| Deviation::default())).err()
    });

    // A cylinder of two halves
    let mut maker = Maker::default();
    maker.prism(&[Side::Around([1.0, 0.0, 0.0], [0.0; 3], true), Side::Around([-1.0, 0.0, 0.0], [0.0; 3], true)], 2.0);
    let mut work = single(maker, "halves", &[]);
    let halves = state(&work);
    assert_eq!(halves.1, [4, 6, 4]);
    let failed = work.merge_same_faces(1e-9);
    assert!(failed.is_empty(), "{:?}", failed);
    assert_eq!(counts(work.model()), [3, 4, 4], "one face around");
    let failed = work.merge_smooth_edges(1.0);
    assert!(failed.is_empty(), "{:?}", failed);
    let round = state(&work);
    assert_eq!(round.1, [3, 2, 0], "whole rings");
    is_close("a cylinder of halves", round.0, 2.0 * PI);

    // And back: a cut along it needs a vertex on each ring, and the second cut parts the face.
    let around = work.model().topology().faces.ids().find(|&face| matches!(&work.model().shape(face).surface, Surface::Basic(basic) if matches!(basic.kind, geom_shape::Kind::Cylinder { .. }))).unwrap().index();
    work.apply("halve", &mut |draft| {
        let rings: Vec<usize> = draft.faces[around].loops.iter().map(|ring| ring[0].0).collect();
        let mut ends = Vec::new();
        for &ring in &rings {
            for x in [X, scaled(X, -1.0)] {
                let z = draft.edges[ring].path.at(0.0).point[2];
                let on = draft.edges[ring].path.project([x[0], 0.0, z]);
                if x[0] > 0.0 {
                    ends.push(split_ring(draft, ring, on.t, None)?);
                } else {
                    let t = (draft.edges[ring].path.range().low + draft.edges[ring].path.range().high) / 2.0;
                    ends.push(split_edge(draft, ring, t, None)?.1);
                }
            }
        }
        let (_, none) = split_face(draft, around, ends[0], ends[2], 0)?;
        assert!(none.is_none(), "one cut opens the ring");
        let (_, new) = split_face(draft, around, ends[1], ends[3], 0)?;
        assert!(new.is_some(), "the second one parts it");
        Ok(Deviation::default())
    }).unwrap();
    let last = &work.changes()[work.changes().len() - 1];
    assert!(last.added.len() >= 4, "{:?}", last.added);
    check("two halves again", &mut work, 2.0 * PI, halves.1, round);
}

/// Findings that no other case has
fn findings() {
    let mut maker = Maker::default();
    maker.block([3.0, 2.0, 1.0], [Vec::new(), Vec::new()]);
    let good = single(maker.clone(), "good", &[]);
    assert_eq!(reasons(&good), []);
    let found = diagnose(good.model(), 1e-4, good.open(), LIMITS);
    assert!(found.len() == 1 && found[0].fault.reason.0 == "odd-size" && (found[0].measure / (1e-4 * 14f64.sqrt()) - 1.0).abs() < 0.05, "{:?}", found);
    assert_eq!(diagnose(good.model(), 1000.0, good.open(), LIMITS).len(), 1, "kilometres");

    // The same block again, as another body, has all of it twice.
    maker.body("one", BodyKind::Solid, &[]);
    let mut twin = Maker::default();
    twin.block([3.0, 2.0, 1.0], [Vec::new(), Vec::new()]);
    let [faces, edges, vertices] = [maker.draft.faces.len(), maker.draft.edges.len(), maker.draft.vertices.len()];
    let twin = twin.draft.clone();
    maker.draft.vertices.extend(twin.vertices.iter().cloned());
    for edge in &twin.edges {
        let mut edge = edge.clone();
        edge.ends = edge.ends.map(|end| end + vertices);
        maker.draft.edges.push(edge);
    }
    for face in &twin.faces {
        let mut face = face.clone();
        face.loops.iter_mut().flatten().for_each(|step| step.0 += edges);
        maker.draft.faces.push(face);
    }
    assert_eq!(maker.draft.faces.len(), 2 * faces);
    maker.body("other", BodyKind::Solid, &[]);
    assert_eq!(reasons(&work(maker)), [("duplicate-edge", 12), ("duplicate-face", 6), ("duplicate-vertex", 8)]);

    // A round cave between two rings, which comes out through two sides
    let mut maker = Maker::default();
    let centre = [2.0, 0.6, 0.5];
    let rings = [0.0, 1.0].map(|z| maker.circle([centre[0], centre[1], z], Z, 0.5));
    maker.block([4.0, 1.2, 1.0], [vec![vec![rings[0]]], vec![reversed(&rings[1..])]]);
    let cave = maker.face("cave", ball(centre, Z, 0.5f64.sqrt()), vec![vec![rings[0]], reversed(&rings[1..])]);
    let work = single(maker, "a cave", &[cave]);
    assert_eq!(reasons(&work), [("faces-cross", 2)]);
}

fn found(work: &Work, limits: Limits) -> Vec<(&'static str, Subject, f64)> {
    diagnose(work.model(), 0.1, work.open(), limits).into_iter().map(|finding| (finding.fault.reason.0, finding.fault.subject, finding.measure)).collect()
}

/// What looks like faces that cross, and isn't, and what looks like nothing
fn close_calls() {
    // All of a shaft twice in one body: rounding puts one face now before and now behind the other.
    let outline = [Side::Around([1.0, 0.0, 0.0], [0.0; 3], true), Side::Around([-0.6, 0.8, 0.0], [0.0; 3], true)];
    let mut maker = Maker::with_gaps(1e-15, 5);
    maker.prism(&outline, 2.0);
    maker.prism(&outline, 2.0);
    maker.body("twice", BodyKind::Sheet, &[]);
    let all = found(&work(maker), LIMITS);
    assert!(all.iter().any(|found| found.0 == "duplicate-face") && all.iter().all(|found| found.0 != "faces-cross"), "{:?}", all);

    // Two faces with a common edge, which is a little off one of them, so that they cross beside it.
    let mut maker = Maker::default();
    maker.flat("level", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
    let tilted = maker.flat("tilted", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.1], [1.0, 1.0, 0.1], [0.0, 1.0, 0.0]], Vec::new());
    maker.draft.faces[tilted].surface = plane([0.06, 0.0, 0.0], [-0.1, 0.0, 1.0]);
    maker.draft.tolerance = 0.01;
    maker.body("a wedge", BodyKind::Sheet, &[tilted]);
    let wedge = work(maker);
    let all = found(&wedge, Limits { gap: 0.01, ..LIMITS });
    assert!(all.is_empty(), "{:?}", all);
    // With less patience, the gap is a finding of the face, and so is the crossing.
    let all = found(&wedge, Limits { gap: 1e-3, ..LIMITS });
    let gap = 0.006 / 1.01f64.sqrt();
    assert!(all.iter().any(|(name, subject, measure)| (*name, subject) == ("gap", &Subject::Face(1)) && (measure - gap).abs() < 1e-9), "{:?}", all);
    assert!(all.iter().any(|found| found.0 == "faces-cross"), "{:?}", all);

    // A vertex that is off its curves is a finding of the edges.
    let mut maker = Maker::default();
    maker.flat("level", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
    maker.draft.vertices[2].point[0] += 2e-3;
    maker.draft.edges.iter_mut().filter(|edge| edge.ends.contains(&2)).for_each(|edge| edge.off = 2e-3);
    maker.body("loose", BodyKind::Sheet, &[]);
    assert_eq!(found(&work(maker), LIMITS), [("gap", Subject::Edge(1), 2e-3), ("gap", Subject::Edge(2), 2e-3)]);

    // A face that ends goes past another one, just beside its end.
    let mut maker = Maker::default();
    let shelf = maker.flat("shelf", &[[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.5, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
    let line = Curve::Line { start: [0.0; 3], direction: X };
    maker.draft.faces[shelf].surface = Surface::Swept(Box::new(Swept::new(line, Y, [0.0, 0.5], false).unwrap()));
    let at = -9e-4;
    maker.flat("wall", &[[at, 0.0, -0.5], [at, 1.0, -0.5], [at, 1.0, 0.5], [at, 0.0, 0.5]], Vec::new());
    maker.body("beside", BodyKind::Sheet, &[]);
    let all = found(&work(maker), LIMITS);
    assert!(all.is_empty(), "{:?}", all);

    // A wall in the notch of an L, a tongue in a hole of a wall, and slopes that pass just beside the end of a plate
    let mut all: Vec<(String, Maker)> = Vec::new();
    let mut maker = Maker::default();
    maker.flat("L", &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 2.0, 0.0]], Vec::new());
    maker.flat("wall", &[[1.5, 1.3, -0.5], [1.5, 1.9, -0.5], [1.5, 1.9, 0.6], [1.5, 1.3, 0.6]], Vec::new());
    all.push((String::from("a wall in a notch"), maker));
    let mut maker = Maker::default();
    let hole = maker.circle([0.0; 3], X, 0.1);
    maker.flat("wall", &[[0.0, -1.0, -1.0], [0.0, 1.0, -1.0], [0.0, 1.0, 1.1], [0.0, -1.0, 1.1]], vec![reversed(&[hole])]);
    maker.flat("tongue", &[[-1.0, -0.09, 0.0], [1.0, -0.09, 0.0], [1.0, 0.09, 0.0], [-1.0, 0.09, 0.0]], Vec::new());
    all.push((String::from("a tongue in a hole"), maker));
    for k in 0..12 {
        let (low, high) = (-0.5 - 0.03 * k as f64, 0.6);
        let at = |y: f64, z: f64| [1.0 + 5e-4 + z, y, z];
        let mut maker = Maker::default();
        maker.flat("plate", &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
        maker.flat("slope", &[at(0.0, low), at(1.0, low), at(1.0, high), at(0.0, high)], Vec::new());
        all.push((format!("slope {}", k), maker));
    }
    for (name, mut maker) in all {
        maker.body(&name, BodyKind::Sheet, &[]);
        let all = found(&work(maker), LIMITS);
        assert!(all.is_empty(), "{}: {:?}", name, all);
    }

    // A strip whose profile folds back sharply has a crease, and one that only bends has none. Neither has a ridge, however sharp it is.
    // The control points of a cubic: where the outer ones lie on each other's side, it has a cusp.
    let cubic = |points: [Vector; 4]| SplineCurve::new(3, vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], &points, None).unwrap();
    let ridge = SplineCurve::new(1, vec![0.0, 0.0, 0.5, 1.0, 1.0], &[[0.0; 3], [0.5, 1.5, 0.0], [1.0, 0.0, 0.0]], None).unwrap();
    for (curve, is_creased) in [
        (cubic([[0.0; 3], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]), true),
        (cubic([[0.0; 3], [0.2, 1.0, 0.0], [0.8, 1.0, 0.0], [1.0, 0.3, 0.0]]), false),
        (ridge, false),
    ] {
        let mut maker = Maker::default();
        let steps = maker.strip(Curve::Spline(curve.clone()), [0.0, 1.0], 1.0);
        maker.face("strip", Surface::Swept(Box::new(Swept::new(Curve::Spline(curve), Z, [0.0, 1.0], false).unwrap())), vec![steps]);
        maker.body("strip", BodyKind::Sheet, &[]);
        let all = found(&work(maker), LIMITS);
        assert_eq!(all.iter().any(|found| found.0 == "creased-surface"), is_creased, "{:?}", all);
    }

    // Whitney's umbrella (u², uv, v) goes through itself from the origin on, wherever that is in the ranges of u and v.
    let umbrella = |[a, b]: [f64; 2], [low, high]: [f64; 2]| -> Vec<Vec<Vector>> {
        [(a * a, a), (a * b, (a + b) / 2.0), (b * b, b)].iter().map(|&(square, u)| [low, high].map(|v| [square, u * v, v]).to_vec()).collect()
    };
    // A hill that is steep on all sides has all directions, and looks fine from above.
    let hill = |high: f64| -> Vec<Vec<Vector>> {
        (0..5).map(|i| (0..5).map(|j| [i as f64, j as f64, if i == 2 && j == 2 { high } else { 0.0 }]).collect()).collect()
    };
    for (name, points, at) in [
        ("umbrella nearly beside itself", umbrella([-1.0, 0.8], [-0.013, 1.0]), Some([0.0; 3])),
        ("umbrella without its point", umbrella([-1.0, 0.8], [0.05, 1.0]), None),
        ("hill", hill(3.0), None),
        ("needle", hill(300.0), None),
    ].into_iter().chain((0..40).map(|k| {
        let [a, b] = [0.3 + 0.017 * k as f64, 0.3 + (0.31 * k as f64) % 0.7];
        ("umbrella", umbrella([-a, 1.0 - 0.5 * a], [-b, 5.0 * (1.0 - b)]), Some([0.0; 3]))
    })) {
        let mut maker = Maker::default();
        maker.patch(name, &points);
        maker.body(name, BodyKind::Sheet, &[]);
        let work = work(maker);
        let all = diagnose(work.model(), 0.1, work.open(), LIMITS);
        let creased = all.iter().find(|finding| finding.fault.reason == prep::CREASED_SURFACE);
        assert_eq!(creased.is_some(), at.is_some(), "{}: {:?}", name, all);
        if let (Some(creased), Some(at)) = (creased, at) {
            assert!(distance(creased.fault.place.unwrap(), at) < 1e-6, "{}: {}", name, creased.fault);
        }
    }

    // A face that goes around the origin on one side of it, where the surface is fine
    let corners = [[-0.8, 0.1], [0.2, 0.1], [0.2, -1.0], [0.8, -1.0], [0.8, 1.0], [-0.8, 1.0]];
    let sides: Vec<Vec<Vector>> = (0..6)
        .map(|k| {
            let [[a, low], [b, high]] = [corners[k], corners[(k + 1) % 6]];
            if a == b { umbrella([a, a], [low, high])[0].clone() } else { umbrella([a, b], [low, low]).iter().map(|line| line[0]).collect() }
        })
        .collect();
    let mut maker = Maker::default();
    maker.part_of_patch("half", &umbrella([-1.0, 1.0], [-1.0, 1.0]), &sides);
    maker.body("half", BodyKind::Sheet, &[]);
    let all = found(&work(maker), LIMITS);
    assert!(all.iter().all(|found| found.0 != "creased-surface"), "{:?}", all);
}

/// Whether a place is within a loop whose edges go a little too far, so that it goes back at each corner
fn within() {
    let corners = [[0.0, 0.0], [3.0, 0.0], [1.0, 2.0]];
    let mut ring = Vec::new();
    for k in 0..3 {
        let [a, b] = [corners[k], corners[(k + 1) % 3]];
        let beyond = |t: f64| [0, 1].map(|k| a[k] + t * (b[k] - a[k]));
        let next = corners[(k + 2) % 3];
        let start = [0, 1].map(|k| b[k] - 1e-9 * (next[k] - b[k]));
        ring.push(Stretch { edge: Some(k), samples: vec![(0.0, beyond(-1e-9)), (1.0, beyond(1.0 + 1e-9))] });
        ring.push(Stretch { edge: None, samples: vec![(0.0, beyond(1.0 + 1e-9)), (1.0, start)] });
    }
    let trace = Trace::new(vec![ring]);
    let surface = plane([0.0; 3], Z);
    for i in 0..15 {
        for j in 0..15 {
            let (x, y) = (-1.03 + 0.35 * i as f64, -1.07 + 0.3 * j as f64);
            let is_within = y > 0.0 && y < 2.0 * x && x + y < 3.0;
            assert_eq!(trace.contains(&surface, [x, y]), is_within, "({}, {})", x, y);
        }
    }
}

/// The area of a triangle that is a patch with one side drawn together to a point. Its other sides are drawn a little beside it, where the
/// patch ends, and there the nearest points stay at its end.
fn collapsed() {
    let tip = [0.3, 1.0, 0.0];
    let points = [vec![[0.0; 3], tip], vec![X, tip]];
    for off in [0.0, 1e-5, 1e-4, 1e-3] {
        let sides = [
            vec![[0.0; 3], X],
            vec![X, [0.65 + off, 0.5, off], tip],
            vec![tip, [0.15 - off, 0.5, off], [0.0; 3]],
        ];
        let mut maker = Maker::default();
        maker.part_of_patch("collapsed", &points, &sides);
        maker.body("collapsed", BodyKind::Sheet, &[]);
        let work = work(maker);
        let model = work.model();
        let area = model.area(model.topology().faces.ids().next().unwrap());
        assert!((area.value - 0.5).abs() < 1e-9, "{}: {:?}", off, area);
    }
}

fn main() {
    within();
    collapsed();
    sewing();
    sewing_more();
    sewing_rules();
    steps();
    narrow_faces();
    small_things();
    virtual_edges();
    findings();
    close_calls();
    println!("repair: ok");
}
