//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep partition assembly model_samples
//! build: release
//! Solids that touch: finds the common faces, shares or ties them, and refuses what can't be joined.

use std::collections::BTreeSet;

use assembly::{BODIES_OVERLAP, NOTHING_TOUCHES, STILL_JOINED, Side, TOUCHING_BODIES, TOUCH_UNCLEAR, check_joined, contacts, draw_on, share, tie, tolerance_of, unite};
use fault::{Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::Vector;
use geom_model::{DraftEdge, DraftVertex, Model};
use geom_shape::{Curve, Free, Path, Place, SplineCurve, SplineSurface, Surface};
use model_samples::{Maker, X, Y, Z, alone, bar, boxed, changed, counts, cylinder, fits, holed, is_close, jumping, plane, plugged, reversed, state, together, touching, volume, whole_ball};
use partition::cut_through;
use prep::Work;

fn all_bodies(work: &Work) -> Vec<usize> {
    (0..work.model().topology().bodies.len()).collect()
}

fn shared(work: &mut Work) -> Result<(), Fault> {
    let (bodies, tolerance) = (all_bodies(work), tolerance_of(work.model()));
    share(work, &bodies, tolerance)
}

fn side(bodies: &[usize]) -> Side {
    Side { bodies: bodies.to_vec(), faces: Vec::new() }
}

/// The area of all faces with a body on each side
fn common_area(model: &Model) -> f64 {
    let draft = model.draft();
    let all = &model.topology().faces;
    all.ids().filter(|face| draft.sides(face.index()).len() == 2).map(|face| model.area(face).value).sum()
}

/// Each body's volume, in any order
fn volumes(model: &Model) -> Vec<f64> {
    let mut all: Vec<f64> = model.topology().bodies.ids().map(|body| model.volume(body).value).collect();
    all.sort_by(f64::total_cmp);
    all
}

/// The entities of each body
fn entities(model: &Model, body: usize) -> [BTreeSet<usize>; 3] {
    let draft = model.draft();
    let faces: BTreeSet<usize> = draft.bodies[body].shells.iter().flatten().map(|side| side.0).collect();
    let edges: BTreeSet<usize> = faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect();
    let mut vertices: BTreeSet<usize> = edges.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
    vertices.extend(faces.iter().flat_map(|&face| draft.faces[face].inner.iter().copied()));
    [faces, edges, vertices]
}

fn is_near(what: &str, a: f64, b: f64, room: f64) {
    assert!((a - b).abs() <= room * b.abs(), "{}: {} and not {}", what, a, b);
}

/// All samples as they are, and moved, turned, in another size and with everything in another order
fn simple_shapes() -> usize {
    let mut count = 0;
    for sample in touching() {
        for round in 0..4u64 {
            let place = Place::along([3.0 * round as f64, -1.0, 0.5], [0.1 * round as f64, 0.2, 1.0], X).expect("a place");
            let size = [1.0, 1.0, 250.0, 0.01][round as usize];
            let model = if round == 0 { sample.model.clone() } else { changed(&sample.model, &place, size, 7 * round) };
            let what = format!("{}, round {}", sample.name, round);
            let mut work = Work::new(model.clone(), Vec::new());
            let found = contacts(&model.draft(), tolerance_of(&model), &|_, _| true).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            assert_eq!(found.len(), sample.contacts, "{}: {:?}", what, found);
            assert_eq!(check_joined(&work).map_err(|fault| fault.reason), Err(TOUCHING_BODIES), "{}", what);
            let before = state(&work);
            let old = volumes(&model);

            shared(&mut work).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            fits(&what, work.model());
            assert_eq!(counts(work.model()), sample.counts, "{}: faces, edges and vertices", what);
            assert!(work.model().topology().faults().is_empty(), "{}", what);
            is_near(&what, common_area(work.model()), sample.area * size * size, 1e-9);
            for (a, b) in volumes(work.model()).into_iter().zip(&old) {
                is_near(&what, a, *b, 1e-9);
            }
            assert!(check_joined(&work).is_ok(), "{}: {:?}", what, check_joined(&work));
            assert_eq!(shared(&mut work).map_err(|fault| fault.reason), Err(NOTHING_TOUCHES), "{}: a second time", what);
            assert!(work.undo() && state(&work) == before, "{}: a step back", what);
            count += 1;
        }
    }
    count
}

/// Two bodies tied, from separate faces and from shared ones. Both ways give the same model.
fn ties() -> usize {
    let mut count = 0;
    for sample in touching() {
        let bodies = sample.model.topology().bodies.len();
        if bodies != 2 {
            continue;
        }
        let mut work = Work::new(sample.model.clone(), Vec::new());
        let tolerance = tolerance_of(work.model());
        tie(&mut work, [&side(&[1]), &side(&[0])], tolerance).unwrap_or_else(|fault| panic!("{}: {}", sample.name, fault));
        let look = |work: &Work, what: &str| {
            let model = work.model();
            fits(what, model);
            is_close(what, volume(model), volume(&sample.model));
            let own = [0, 1].map(|body| entities(model, body));
            assert!((0..3).all(|k| own[0][k].is_disjoint(&own[1][k])), "{}: both have something in common", what);
            assert!(work.ties().len() == 1 && work.ties()[0].tolerance == tolerance, "{}: {:?}", what, work.ties());
            let sides = &work.ties()[0].sides;
            assert!(sides[0].iter().all(|face| own[1][0].contains(face)) && sides[1].iter().all(|face| own[0][0].contains(face)), "{}: {:?}", what, sides);
            for side in sides {
                let area: f64 = side.iter().map(|&face| model.area(arena::Id::new(face)).value).sum();
                is_near(what, area, sample.area, 1e-9);
            }
            assert!(check_joined(work).is_ok(), "{}: {:?}", what, check_joined(work));
        };
        look(&work, sample.name);
        let tied = counts(work.model());
        // The shared parts count twice now, with their outlines.
        assert!(tied.iter().zip(sample.counts).all(|(a, b)| *a >= b) && tied[0] > sample.counts[0], "{}: {:?}", sample.name, tied);
        assert!(work.undo(), "{}", sample.name);
        shared(&mut work).unwrap_or_else(|fault| panic!("{}: {}", sample.name, fault));
        tie(&mut work, [&side(&[1]), &side(&[0])], tolerance).unwrap_or_else(|fault| panic!("{}, once shared: {}", sample.name, fault));
        look(&work, &format!("{}, once shared", sample.name));
        assert_eq!(counts(work.model()), tied, "{}: both ways", sample.name);
        count += 2;
    }
    count
}

/// The area of everything, once for each side of a face that is in two bodies
fn outer_area(model: &Model) -> f64 {
    let (draft, all) = (model.draft(), &model.topology().faces);
    all.ids().map(|face| draft.sides(face.index()).len() as f64 * model.area(face).value).sum()
}

/// One solid of all that touch, from separate faces and from shared ones
fn unions() -> usize {
    let mut count = 0;
    for sample in touching() {
        for round in 0..3u64 {
            let place = Place::along([3.0 * round as f64, -1.0, 0.5], [0.1 * round as f64, 0.2, 1.0], X).expect("a place");
            let size = [1.0, 40.0, 0.01][round as usize];
            let model = if round == 0 { sample.model.clone() } else { changed(&sample.model, &place, size, 5 * round) };
            let what = format!("{}, round {}", sample.name, round);
            let mut work = Work::new(model.clone(), Vec::new());
            let (bodies, tolerance) = (all_bodies(&work), tolerance_of(&model));
            let mut seen: Vec<[usize; 3]> = Vec::new();
            for is_shared in [false, true] {
                if is_shared {
                    shared(&mut work).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
                }
                unite(&mut work, &bodies, tolerance).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
                let new = work.model();
                fits(&what, new);
                assert!(new.topology().faults().is_empty() && new.topology().bodies.len() == 1, "{}: {} bodies", what, new.topology().bodies.len());
                is_near(&what, volume(new), volume(&model), 1e-9);
                is_near(&what, outer_area(new), outer_area(&model) - 2.0 * sample.area * size * size, 1e-9);
                assert_eq!(common_area(new), 0.0, "{}", what);
                seen.push(counts(new));
                assert_eq!(unite(&mut work, &[0], tolerance).map_err(|fault| fault.reason), Err(NOTHING_TOUCHES), "{}: a second time", what);
                assert!(work.undo(), "{}", what);
                count += 1;
            }
            assert_eq!(seen[0], seen[1], "{}: both ways", what);
        }
    }

    // Two of three, and a pair beside another one. The outer shell comes first, whichever body has it.
    let row = |count: usize| together(&(0..count).map(|k| boxed(["a", "b", "c", "d"][k], &[[[k as f64, 0.0, 0.0], [k as f64 + 1.0, 1.0, 1.0]]])).collect::<Vec<Model>>());
    let names = |work: &Work| work.model().topology().bodies.items().iter().map(|body| body.name.clone()).collect::<Vec<String>>();
    let mut work = Work::new(row(4), Vec::new());
    unite(&mut work, &[0, 1], 1e-6).unwrap();
    assert_eq!(names(&work), ["a+b", "c", "d"]);
    assert_eq!(volumes(work.model()).iter().map(|x| x.round()).collect::<Vec<f64>>(), [1.0, 1.0, 2.0]);
    assert_eq!(check_joined(&work).map_err(|fault| fault.reason), Err(TOUCHING_BODIES));
    unite(&mut work, &[1, 2], 1e-6).unwrap();
    assert_eq!(names(&work), ["a+b", "c+d"]);
    unite(&mut work, &[0, 1], 1e-6).unwrap();
    assert_eq!((names(&work), counts(work.model())), (vec![String::from("a+b+c+d")], [18, 36, 20]));
    let mut work = Work::new(row(4), Vec::new());
    unite(&mut work, &[0, 1, 2, 3], 1e-6).unwrap();
    assert_eq!(names(&work), ["a+b+c+1 more"]);

    // What was said of a body can't be said of more than that one, and a face that is gone can't have a load.
    for (member, reason) in [(Subject::Body(0), "group-mixed"), (Subject::Face(work_face(&row(2))), "group-lost")] {
        let mut work = Work::new(row(2), Vec::new());
        work.add_to_group("OWN", &[member.clone()]).unwrap();
        assert_eq!(unite(&mut work, &[0, 1], 1e-6).map_err(|fault| fault.reason.0), Err(reason));
        if let Subject::Body(_) = member {
            work.add_to_group("OWN", &[Subject::Body(1)]).unwrap();
            unite(&mut work, &[0, 1], 1e-6).unwrap();
            assert_eq!(work.groups()[0].members, [Subject::Body(0)]);
        }
    }
    count
}

/// The face of the first of two boxes in a row on which the second one is
fn work_face(row: &Model) -> u32 {
    let all = &row.topology().faces;
    all.ids().find(|&face| row.on_face(face, row.project_to_face(face, [1.0, 0.5, 0.5]).uv).point == [1.0, 0.5, 0.5]).expect("it has one").number()
}

/// Names for faces that are divided, shared or copied
fn groups() {
    let model = together(&[boxed("base", &[[[0.0; 3], [2.0, 2.0, 1.0]]]), boxed("pad", &[[[0.0, 0.5, 1.0], [1.0, 1.5, 1.25]]])]);
    let flat = |model: &Model, body: usize, height: f64, is_low: bool| -> u32 {
        let own = entities(model, body)[0].clone();
        let found = own.into_iter().find(|&face| {
            let [low, high] = model.shape(arena::Id::new(face)).bounds;
            low[2] == high[2] && low[2] == height && is_low == (body == 1)
        });
        found.expect("a flat face") as u32
    };
    let start = || {
        let mut work = Work::new(model.clone(), Vec::new());
        work.add_to_group("top", &[Subject::Face(flat(&model, 0, 1.0, false))]).expect("a face");
        work.add_to_group("foot", &[Subject::Face(flat(&model, 1, 1.0, true))]).expect("a face");
        let along = |body: usize| {
            let on = |edge: &usize| {
                let range = model.edge_range(arena::Id::new(*edge));
                let [a, b] = [range.low, range.high].map(|t| model.on_edge(arena::Id::new(*edge), t).point);
                [a, b].iter().all(|at| at[0].abs() < 1e-9 && (at[2] - 1.0).abs() < 1e-9)
            };
            Subject::Edge(entities(&model, body)[1].iter().copied().find(|edge| on(edge)).expect("an edge") as u32)
        };
        work.add_to_group("long edge", &[along(0)]).expect("an edge");
        work.add_to_group("short edge", &[along(1)]).expect("an edge");
        work.add_to_group("bodies", &[Subject::Body(0), Subject::Body(1)]).expect("bodies");
        work
    };
    let sizes = |work: &Work| work.groups().iter().map(|group| {
        group.members.iter().map(|member| match *member {
            Subject::Face(face) => work.model().area(arena::Id::new(face as usize)).value,
            Subject::Edge(edge) => work.model().length(arena::Id::new(edge as usize)).value,
            _ => 1.0,
        }).sum::<f64>()
    }).collect::<Vec<f64>>();
    let look = |what: &str, work: &Work| {
        for (size, truth) in sizes(work).into_iter().zip([4.0, 1.0, 2.0, 1.0, 2.0]) {
            is_near(what, size, truth, 1e-12);
        }
    };
    let mut work = start();
    look("before", &work);
    shared(&mut work).expect("they touch");
    look("shared", &work);
    let top: BTreeSet<Subject2> = work.groups()[0].members.iter().map(number).collect();
    let foot: BTreeSet<Subject2> = work.groups()[1].members.iter().map(number).collect();
    assert!(foot.len() == 1 && foot.is_subset(&top), "the common face is in both groups");
    let mut work = start();
    let tolerance = tolerance_of(work.model());
    tie(&mut work, [&side(&[1]), &side(&[0])], tolerance).expect("they touch");
    look("tied", &work);
    let own = [0, 1].map(|body| entities(work.model(), body));
    for (group, body, kind) in [(0, 0, 0), (1, 1, 0), (2, 0, 1), (3, 1, 1)] {
        assert!(work.groups()[group].members.iter().all(|member| own[body][kind].contains(&(number(member) as usize))), "group {} is of its own body", group);
    }
    // A later step finds the tie's faces again.
    let faces: Vec<usize> = own[0][0].iter().copied().collect();
    let cut = geom_shape::Surface::Basic(geom_shape::Basic { place: Place::along([0.5, 0.0, 0.0], X, Y).expect("a place"), kind: geom_shape::Kind::Plane });
    partition::cut_through(&mut work, &[0, 1], &cut, "cut").expect("it goes through both");
    assert!(faces.len() < work.model().topology().faces.len());
    let model = work.model();
    for side in &work.ties()[0].sides {
        assert_eq!(side.len(), 2);
        is_near("a tie that was cut", side.iter().map(|&face| model.area(arena::Id::new(face)).value).sum(), 1.0, 1e-12);
    }
}

type Subject2 = u32;

fn number(member: &Subject) -> u32 {
    match *member {
        Subject::Body(number) | Subject::Face(number) | Subject::Edge(number) | Subject::Vertex(number) => number,
        _ => u32::MAX,
    }
}

/// Bodies that don't quite touch
fn gaps() {
    for gap in [1e-4, -1e-4] {
        let model = together(&[boxed("base", &[[[0.0; 3], [2.0, 2.0, 1.0]]]), bar("pad", [1.0, 1.0, 1.0 + gap], 0.5, 0.5), boxed("side", &[[[2.0 + gap, 0.0, 0.0], [3.0, 2.0 - gap, 1.0 + gap]]])]);
        let mut work = Work::new(model, Vec::new());
        // Bodies that overlap by more than the tolerance have a strip in common in the planes of their other sides.
        let reason = if gap > 0.0 { NOTHING_TOUCHES } else { BODIES_OVERLAP };
        assert_eq!(shared(&mut work).map_err(|fault| fault.reason), Err(reason), "a gap of {}", gap);
        assert_eq!(check_joined(&work).map_err(|fault| fault.reason), if gap > 0.0 { Ok(()) } else { Err(reason) }, "a gap of {}", gap);
        share(&mut work, &[0, 1, 2], 1e-3).unwrap_or_else(|fault| panic!("a gap of {}: {}", gap, fault));
        assert_eq!(counts(work.model()), [6 + 1 + 3 + 6 - 2, 12 + 2 + 12 - 4, 8 + 8 - 4], "a gap of {}", gap);
        let far = work.changes()[0].deviation.distance;
        assert!(far >= 0.99e-4 && far < 2e-4, "{} for a gap of {}", far, gap);
        // Only what is asked for
        assert!(work.undo());
        share(&mut work, &[0, 2], 1e-3).unwrap_or_else(|fault| panic!("a gap of {}: {}", gap, fault));
        assert_eq!(counts(work.model())[0], 6 + 3 + 6 - 1);
    }
}

/// A corner that points at an edge from a little further away than the tolerance stays apart from it. One that is nearer is on it.
fn corners() {
    // Edges and vertices: the block's edge has the corner on it, or two cuts.
    for (away, tolerance, count) in [(5e-3, 1e-3, [24, 16]), (5e-6, 1e-6, [24, 16]), (0.5e-3, 1e-3, [25, 16]), (-5e-3, 1e-3, [28, 18])] {
        // The square stands on its corner at x = 2 - away, beside the edge of the block's top.
        let half = 0.5f64.sqrt() / 2.0;
        let square = changed(&boxed("square", &[[[-0.25; 3], [0.25; 3]]]), &Place::along([2.0 - away - half, 1.0, 1.25], Z, [1.0, 1.0, 0.0]).expect("a place"), 1.0, 0);
        let mut work = Work::new(together(&[boxed("block", &[[[0.0; 3], [2.0, 2.0, 1.0]]]), square]), Vec::new());
        share(&mut work, &[0, 1], tolerance).unwrap_or_else(|fault| panic!("{} away: {}", away, fault));
        assert_eq!(counts(work.model())[1..], count, "{} away", away);
    }
}

/// A small face whose surface ends with it lies on a large one, on which the large one's own places can't tell that.
fn small_on_large() {
    let (small, large) = (boxed("small", &[[[30.0, 30.0, 1.0], [31.0, 31.0, 2.0]]]), boxed("large", &[[[0.0; 3], [100.0, 100.0, 1.0]]]));
    for bodies in [[small.clone(), large.clone()], [large, small]] {
        small_on_large_among(&bodies);
    }
}

fn small_on_large_among(bodies: &[Model]) {
    let mut draft = together(bodies).draft();
    let foot = (0..draft.faces.len()).find(|&face| {
        let edges = draft.faces[face].loops.iter().flatten().map(|step| step.0);
        edges.flat_map(|edge| draft.edges[edge].ends).all(|end| draft.vertices[end].point[0] > 29.0 && draft.vertices[end].point[2] == 1.0 && draft.vertices[end].point[0] < 32.0)
    }).expect("the small block has a foot");
    let up = draft.faces[foot].surface.at([0.0; 2]).normal[2];
    let corner = |u: f64, v: f64| if up > 0.0 { [30.0 + u, 30.0 + v, 1.0] } else { [30.0 + v, 30.0 + u, 1.0] };
    let knots = || vec![0.0, 0.0, 1.0, 1.0];
    let points = [vec![corner(0.0, 0.0), corner(0.0, 1.0)], vec![corner(1.0, 0.0), corner(1.0, 1.0)]];
    draft.faces[foot].surface = Surface::Free(Box::new(Free::new(SplineSurface::new([1, 1], [knots(), knots()], &points, None).expect("a surface"), [false; 2])));
    draft.faces[foot].known = None;
    let mut work = Work::new(draft.finish().expect("a model").model, Vec::new());
    shared(&mut work).unwrap_or_else(|fault| panic!("a small face on a large one: {}", fault));
    is_close("the common area", common_area(work.model()), 1.0);
}

/// A letter with a bent side stands on a plate. The bent surface ends at the plate, so it is nearest there for all other edges on the plate, wherever
/// they are, and still none of them is on it.
fn beyond_the_end() {
    for turn in 0..12 {
        let angle = 0.1 + turn as f64;
        let at = |x: f64, y: f64, z: f64| [40.0 + x * angle.cos() - y * angle.sin(), -30.0 + x * angle.sin() + y * angle.cos(), 22.5 + z];
        let plate = alone("plate", &|maker| {
            let (low, high) = (-1.0, 0.0);
            let corners = [[-9.0, -7.0], [8.0, -7.0], [8.0, 5.0], [1.0, 6.0], [-9.0, 5.0]];
            let on = |k: usize, z: f64| at(corners[k % 5][0], corners[k % 5][1], z);
            let hole = |maker: &mut Maker, z: f64| maker.circle(at(-4.0, -2.0, z), Z, 1.5);
            let [below, above] = [low, high].map(|z| hole(maker, z));
            maker.flat("below", &[4, 3, 2, 1, 0].map(|k| on(k, low)), vec![vec![below]]);
            maker.flat("above", &[0, 1, 2, 3, 4].map(|k| on(k, high)), vec![reversed(&[above])]);
            for k in 0..5 {
                maker.flat("side", &[on(k, low), on(k + 1, low), on(k + 1, high), on(k, high)], Vec::new());
            }
            let round = maker.face("hole", cylinder(at(-4.0, -2.0, 0.0), Z, 1.5), vec![vec![below], reversed(&[above])]);
            maker.body("plate", BodyKind::Solid, &[round]);
        });
        let letter = alone("letter", &|maker| {
            let ways: [&[[f64; 2]]; 4] = [&[[0.0, 0.0], [2.0, 0.0]], &[[2.0, 0.0], [2.8, 0.7], [2.0, 2.0]], &[[2.0, 2.0], [0.0, 2.0]], &[[0.0, 2.0], [0.0, 0.0]]];
            let points = |k: usize, z: f64| ways[k].iter().map(|&[x, y]| at(x, y, z)).collect::<Vec<Vector>>();
            let ring = |maker: &mut Maker, z: f64| (0..4).map(|k| {
                let points = points(k, z);
                let ends = [points[0], points[points.len() - 1]];
                if points.len() == 2 {
                    return maker.line(ends[0], ends[1]);
                }
                let curve = SplineCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &points, None).expect("a curve");
                let ends = ends.map(|end| maker.vertex(end));
                maker.edge(ends, Path::new(Curve::Spline(curve), [0.0, 1.0], false))
            }).collect::<Vec<(usize, bool)>>();
            let [foot, top] = [0.0, 0.2].map(|z| ring(maker, z));
            maker.face("foot", plane(at(0.0, 0.0, 0.0), [0.0, 0.0, -1.0]), vec![reversed(&foot)]);
            maker.face("top", plane(at(0.0, 0.0, 0.2), Z), vec![top]);
            for k in 0..4 {
                let [low, high] = [0.0, 0.2].map(|z| points(k, z));
                if low.len() == 2 {
                    maker.flat("side", &[low[0], low[1], high[1], high[0]], Vec::new());
                } else {
                    maker.patch("bent", &low.iter().zip(&high).map(|(&low, &high)| vec![low, high]).collect::<Vec<Vec<Vector>>>());
                }
            }
            maker.body("letter", BodyKind::Solid, &[]);
        });
        let mut work = Work::new(together(&[plate, letter]), Vec::new());
        shared(&mut work).unwrap_or_else(|fault| panic!("a letter on a plate, turn {}: {}", turn, fault));
        // The plate's top has the letter's outline now, so the bent side has that in common with it.
        check_joined(&work).unwrap_or_else(|fault| panic!("a letter that is joined to a plate, turn {}: {}", turn, fault));
        // The parabola adds two thirds of its triangle.
        is_near("the common area", common_area(work.model()), 4.0 + 2.0 / 3.0 * 0.8, 1e-9);
    }
}

/// The tips of two cones that become one face are one vertex, and a group that has either of them has that.
fn tips() {
    let model = together(&plugged());
    assert_eq!(model.topology().vertices.len(), 2, "each cone has a tip");
    for tip in 0..2 {
        let mut work = Work::new(model.clone(), Vec::new());
        work.add_to_group("TIP", &[Subject::Vertex(tip)]).expect("there is such a vertex");
        shared(&mut work).unwrap_or_else(|fault| panic!("tip {}: {}", tip, fault));
        assert_eq!(work.groups()[0].members, [Subject::Vertex(0)]);
    }
}

fn refusals() -> usize {
    let cube = |at: Vector, size: Vector| boxed("cube", &[[at, [at[0] + size[0], at[1] + size[1], at[2] + size[2]]]]);
    let unit = cube([0.0; 3], [1.0; 3]);
    let cases = [
        ("blocks apart", vec![unit.clone(), cube([0.0, 0.0, 1.1], [1.0; 3])], NOTHING_TOUCHES),
        ("blocks with an edge in common", vec![unit.clone(), cube([1.0, 0.0, 1.0], [1.0; 3])], NOTHING_TOUCHES),
        ("blocks with a corner in common", vec![unit.clone(), cube([1.0; 3], [1.0; 3])], NOTHING_TOUCHES),
        ("blocks beside each other in one plane", vec![unit.clone(), cube([1.5, 0.0, 0.0], [1.0; 3])], NOTHING_TOUCHES),
        ("faces that look at each other from one plane", vec![unit.clone(), cube([2.0, 0.0, 1.0], [1.0; 3])], NOTHING_TOUCHES),
        ("a pipe that lies on a plate", vec![cube([-1.0, -1.0, -0.2], [2.0, 2.0, 0.2]), changed(&bar("bar", [0.0; 3], 0.3, 1.0), &Place::along([0.0, 0.0, 0.3], X, Y).expect("a place"), 1.0, 3)], NOTHING_TOUCHES),
        ("a ball on a plate", vec![cube([-1.0, -1.0, -0.2], [2.0, 2.0, 0.2]), whole_ball("ball", [0.0, 0.0, 0.3], 0.3)], NOTHING_TOUCHES),
        ("a pin with room", vec![holed("plate", [2.0, 2.0, 0.5], [1.0, 1.0], 0.4), bar("pin", [1.0, 1.0, 0.0], 0.399, 0.5)], NOTHING_TOUCHES),
        ("the same block twice", vec![unit.clone(), unit.clone()], BODIES_OVERLAP),
        ("a block within another one, flush with its top", vec![cube([0.0; 3], [2.0, 2.0, 1.0]), cube([0.5, 0.5, 0.5], [0.5; 3])], BODIES_OVERLAP),
        ("the same ball twice", vec![whole_ball("a", [0.0; 3], 1.0), whole_ball("b", [0.0; 3], 1.0)], BODIES_OVERLAP),
        ("a third block on the face of two", vec![unit.clone(), cube([0.0, 0.0, 1.0], [1.0; 3]), cube([0.2, 0.2, 1.0], [0.5, 0.5, 2.0])], BODIES_OVERLAP),
        ("edges a little further apart than the tolerance", vec![unit.clone(), cube([3e-6 * 1.7, 0.1, 1.0], [0.5; 3])], TOUCH_UNCLEAR),
    ];
    let count = cases.len();
    for (what, models, reason) in cases {
        for seed in 0..3 {
            let model = together(&models);
            let model = if seed == 0 { model } else { changed(&model, &Place::along([0.3, 0.2, 5.0], [0.3, -0.2, 0.7], Z).expect("a place"), 1.0, seed) };
            let mut work = Work::new(model, Vec::new());
            let before = state(&work);
            let answer = shared(&mut work);
            assert_eq!(answer.as_ref().map_err(|fault| fault.reason), Err(reason), "{}: {:?}", what, answer);
            assert!(reason == NOTHING_TOUCHES || answer.as_ref().is_err_and(|fault| fault.place.is_some()), "{}: no place", what);
            assert!(state(&work) == before, "{}: something changed", what);
        }
    }
    // Two pieces with a sliver between them, whose top faces were one. Their edges there run beside each other, a little further apart than the tolerance.
    let mut work = Work::new(cube([0.0; 3], [2.0, 1.0, 1.0]), Vec::new());
    for (body, x) in [(0, 1.0), (1, 1.0 + 3e-6 * 1.7)] {
        cut_through(&mut work, &[body], &plane([x, 0.0, 0.0], X), "a plane").unwrap_or_else(|fault| panic!("a cut at {}: {}", x, fault));
    }
    assert!(work.model().topology().bodies.len() == 3);
    check_joined(&work).unwrap_or_else(|fault| panic!("pieces of one block: {}", fault));
    // Two bodies in one place, of which only the contact with a third one is asked for
    let doubled = together(&[cube([0.0; 3], [2.0, 1.0, 1.0]), cube([0.0, 0.0, 1.0], [1.0; 3]), cube([0.0, 0.0, 1.0], [1.0; 3])]);
    let mut work = Work::new(doubled, Vec::new());
    let fault = tie(&mut work, [&side(&[1, 2]), &side(&[0])], tolerance_of(&unit)).expect_err("two are in one place");
    assert_eq!(fault.reason, BODIES_OVERLAP);
    // Bodies that hang together through a third one
    let three = together(&[cube([0.0; 3], [2.0, 1.0, 1.0]), cube([0.0, 0.0, 1.0], [1.0; 3]), cube([1.0, 0.0, 1.0], [1.0; 3])]);
    let mut work = Work::new(three, Vec::new());
    let tolerance = tolerance_of(work.model());
    tie(&mut work, [&side(&[1]), &side(&[2])], tolerance).expect("two that touch");
    let fault = share(&mut work, &[0, 1, 2], tolerance).expect_err("the slab would join them");
    assert_eq!(fault.reason, STILL_JOINED);
    assert!(work.undo());
    share(&mut work, &[0, 1], tolerance).expect("two that touch");
    share(&mut work, &[0, 2], tolerance).expect("two that touch");
    let fault = tie(&mut work, [&side(&[1]), &side(&[2])], tolerance).expect_err("they hang together");
    assert_eq!(fault.reason, STILL_JOINED);
    // Two halves on a slab, with one tie to the slab for both
    assert!(work.undo() && work.undo());
    share(&mut work, &[1, 2], tolerance).expect("two that touch");
    tie(&mut work, [&side(&[1, 2]), &side(&[0])], tolerance).expect("they touch the slab");
    assert!(work.ties().len() == 1 && work.ties()[0].sides.iter().all(|side| side.len() == 2), "{:?}", work.ties());
    check_joined(&work).expect("all are joined");
    // A line that jumps over another one, which is longer, so that the search follows the one that jumps
    let mut draft = cube([0.0, -2.0, -1.0], [2.2, 3.0, 1.0]).draft();
    let top = draft.faces.iter().position(|face| face.surface.project([1.0, 0.0, 0.0]).distance < 1e-9).expect("a face at the top");
    let mut line = |path: Path| {
        let ends = [path.range().low, path.range().high].map(|t| {
            draft.vertices.push(DraftVertex { name: String::from("end"), point: path.point(t), from: Vec::new() });
            draft.vertices.len() - 1
        });
        draft.edges.push(DraftEdge { name: String::from("line"), ends, path, off: 0.0, from: Vec::new(), length: None });
        draft.edges.len() - 1
    };
    let lines = [Path::new(Curve::Line { start: [1.02, -2.0, 0.0], direction: [0.0, 3.0, 0.0] }, [0.0, 1.0], false), jumping(true)].map(&mut line);
    let count_before = draft.faces.len();
    draw_on(&mut draft, &[top], &lines[..1], 1e-6).expect("a line across it");
    assert_eq!(draft.faces.len(), count_before + 1);
    let fault = draw_on(&mut draft, &[top, count_before], &lines[1..], 1e-6).expect_err("it jumps");
    assert!(fault.reason == TOUCH_UNCLEAR && fault.detail.contains("jumps") && fault.place.is_some_and(|at| at[0] > 0.99 && at[0] < 1.05), "{}", fault);
    count + 3
}

/// The pieces of a cut are apart after a tie, and one again once they share.
fn round_trip() -> usize {
    let mut count = 0;
    for sample in model_samples::sweeps() {
        let Some(body) = sample.model.topology().bodies.ids().next() else { continue };
        let [low, high] = sample.model.bounds();
        for (k, way) in [X, Y, [0.36, 0.48, 0.8]].into_iter().enumerate() {
            let at = [0, 1, 2].map(|k| low[k] + 0.437 * (high[k] - low[k]));
            let plane = model_samples::plane(at, way);
            let mut work = Work::new(sample.model.clone(), Vec::new());
            if partition::cut_through(&mut work, &[body.index()], &plane, "cut").is_err() {
                continue;
            }
            let what = format!("{}, cut {}", sample.name, k);
            let cut = counts(work.model());
            let area = common_area(work.model());
            // Pieces that lie beside each other, and none that hangs together with another one through a third
            let bodies = work.model().topology().bodies.len();
            if bodies != 2 {
                continue;
            }
            let tolerance = tolerance_of(work.model());
            tie(&mut work, [&side(&[0]), &side(&[1])], tolerance).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            let mut again = Work::new(work.model().clone(), Vec::new());
            assert_eq!(check_joined(&again).map_err(|fault| fault.reason), Err(TOUCHING_BODIES), "{}", what);
            shared(&mut again).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            assert_eq!(counts(again.model()), cut, "{}: faces, edges and vertices", what);
            is_near(&what, common_area(again.model()), area, 1e-6);
            count += 1;
        }
    }
    count
}

fn main() {
    let shapes = simple_shapes();
    let tied = ties();
    groups();
    gaps();
    corners();
    small_on_large();
    beyond_the_end();
    tips();
    let refused = refusals();
    let cut = round_trip();
    let united = unions();
    println!("assembly: ok, {} models with shared faces, {} with ties, {} pairs that were cut and joined again, {} times one solid of several, {} kinds refused", shapes, tied, cut, united, refused);
}
