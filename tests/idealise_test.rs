//! crates: section arena fault geom_api geom_shape geom_model virtual_topo prep idealise model_samples
//! build: release
//! Thin solids become the sheets that they should, and others are refused.

use std::f64::consts::TAU;

use arena::Id;
use fault::Subject;
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use geom_api::{BodyKind, Edge, Geometry};
use geom_shape::{Basic, Kind, Place, Surface};
use geom_model::{Draft, Model};
use idealise::{Limits, Thinned, thin};
use model_samples::{Maker, ThinSample, reversed, thick_solids, thin_solids};
use prep::Work;
use section::Section;
use virtual_topo::Region;

/// Free edges, and edges with three or more sides of faces
fn counts(thinned: &Thinned) -> [usize; 2] {
    let mut uses = vec![0; thinned.draft.edges.len()];
    thinned.draft.faces.iter().flat_map(|face| face.loops.iter().flatten()).for_each(|step| uses[step.0] += 1);
    [uses.iter().filter(|&&uses| uses == 1).count(), uses.iter().filter(|&&uses| uses > 2).count()]
}

/// Checks at places of each face that the solid's faces are where thickness and offset say, and that edges stand for edges nearby.
fn check_places(name: &str, sample: &ThinSample, thinned: &Thinned) {
    let (solid, sheet) = (sample.model.draft(), &thinned.draft);
    let [low, high] = sample.model.bounds();
    let middle = scale(add(low, high), 0.5);
    for (face, plate) in thinned.plates.iter().enumerate() {
        let shape = &sheet.faces[face];
        let sign = if sheet.bodies[0].shells[0][face].1 { 1.0 } else { -1.0 };
        let trace = sheet.trace(&shape.loops, &shape.surface);
        let places = [7, 70].into_iter().map(|count| virtual_topo::places(&shape.surface, &trace, count)).find(|places| !places.is_empty());
        let places = places.unwrap_or_else(|| panic!("{}: face {} has no places", name, face));
        for at in places.into_iter().map(|uv| shape.surface.at(uv)) {
            for (faces, side) in [(&plate.front, 0.5), (&plate.back, -0.5)] {
                let far = (side - plate.offset) * plate.thickness;
                let goal = add(at.point, scale(at.normal, sign * far));
                let away = faces.iter().map(|&other| solid.faces[other].surface.project(goal).distance).fold(f64::INFINITY, f64::min);
                assert!(away <= 1e-9, "{}: a side of face {} is {:.3e} from where it should be at {:?}", name, face, away, at.point);
            }
            if sample.is_around {
                assert!(sign * dot(at.normal, sub(at.point, middle)) > 0.0, "{}: face {} looks inwards", name, face);
            }
        }
    }
    let largest = thinned.plates.iter().map(|plate| plate.thickness).fold(0.0, f64::max);
    for (edge, from) in thinned.edges.iter().enumerate() {
        let middle = |draft: &Draft, edge: usize| {
            let path = &draft.edges[edge].path;
            path.at((path.range().low + path.range().high) / 2.0).point
        };
        let at = middle(sheet, edge);
        for &other in from {
            let away = solid.edges[other].path.project(at).distance;
            assert!(away <= 1.5 * largest, "{}: edge {} stands for an edge that is {:.3e} away", name, edge, away);
        }
    }
    let used: Vec<bool> = (0..solid.faces.len()).map(|face| thinned.plates.iter().any(|plate| plate.front.contains(&face) || plate.back.contains(&face))).collect();
    for (face, is_side) in used.into_iter().enumerate() {
        assert!(is_side != thinned.ends.contains_key(&face), "{}: face {} has to be the side of a wall or an end", name, face);
    }
}

fn check(sample: &ThinSample) {
    let name = sample.name;
    let thinned = thin(&sample.model, 0, &Limits::default()).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    let area = |face: usize| thinned.draft.faces[face].known.as_ref().expect("it is measured").area.value;
    let mut found: Vec<[f64; 3]> = thinned.plates.iter().enumerate().map(|(face, plate)| [plate.thickness, plate.offset.abs(), area(face)]).collect();
    let mut wanted = sample.plates.clone();
    for list in [&mut found, &mut wanted] {
        list.sort_by_key(|plate| plate.map(|value| (value * 1e7).round() as i64));
    }
    let is_same = found.len() == wanted.len() && found.iter().zip(&wanted).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() <= 1e-9 * (1.0 + b[k])));
    assert!(is_same, "{}: {:?} in place of {:?}", name, found, wanted);
    assert_eq!(counts(&thinned), sample.counts, "{}: free edges and joints", name);
    check_places(name, sample, &thinned);
    let finished = thinned.draft.clone().finish().unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    assert_eq!(finished.model.topology().faces.len(), sample.plates.len(), "{}", name);
    model_samples::fits(name, &finished.model);
    // The step makes the same.
    let mut work = Work::new(sample.model.clone(), Vec::new());
    idealise::shells(&mut work, &[0], &Limits::default()).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    assert_eq!(model_samples::counts(work.model()), model_samples::counts(&finished.model), "{}", name);
}

/// Faces in a plane, with what is known of them at a point: how far their edges are, less than zero outside
/// A wall that varies goes on into two others: flush inside with the first one, and outside with the last one. All have the same reference surface,
/// whichever of its sides comes first in the file. With the mean of its thickness, it would be 0.0005 off at both ends.
fn varying() {
    let mut profile = vec![[0.5, 0.0], [0.52, 0.0], [0.52, 1.0], [0.5155, 1.0], [0.5145, 3.0], [0.5145, 4.0], [0.4945, 4.0], [0.4945, 3.0], [0.5, 3.0]];
    for first in 0..profile.len() {
        let mut maker = Maker::default();
        maker.hoop("varying", &profile);
        let finished = maker.draft.clone().finish().unwrap_or_else(|fault| panic!("varying: {}", fault));
        let thinned = thin(&finished.model, 0, &Limits::default()).unwrap_or_else(|fault| panic!("varying from corner {}: {}", first, fault));
        let mut found: Vec<[f64; 3]> = thinned.plates.iter().enumerate().map(|(face, plate)| {
            let area = thinned.draft.faces[face].known.as_ref().expect("it is measured").area.value;
            assert!(plate.range[0] <= plate.thickness + 1e-12 && plate.thickness <= plate.range[1] + 1e-12);
            [area / (TAU * 0.51), plate.thickness, plate.offset.abs() * plate.thickness]
        }).collect();
        found.sort_by(|a, b| a[2].total_cmp(&b[2]));
        // The varying wall is known on average only.
        let wanted = [([1.0, 0.02, 0.0], 1e-9), ([2.0, 0.015, 0.0025], 2e-5), ([1.0, 0.02, 0.0055], 1e-9)];
        let is_same = found.len() == 3 && found.iter().zip(&wanted).all(|(a, (b, off))| (a[0] - b[0]).abs() < 1e-9 && (1..3).all(|k| (a[k] - b[k]).abs() < *off));
        assert!(is_same, "varying from corner {}: {:?} in place of {:?}", first, found, wanted);
        assert_eq!(counts(&thinned), [2, 0], "varying: free edges and joints");
        profile.rotate_left(1);
    }
}

fn regions() -> usize {
    let mut maker = Maker::default();
    // A corner of 20 degrees at the origin
    let turn = 0.35f64;
    let [a, b] = [[2.0, 0.0, 0.0], [2.0 * turn.cos(), 2.0 * turn.sin(), 0.0]];
    maker.flat("wedge", &[[0.0; 3], a, b], Vec::new());
    let circle = |maker: &mut Maker, radius: f64, turn: f64| maker.circle_from([0.0; 3], [0.0, 0.0, 1.0], [turn.cos(), turn.sin(), 0.0], radius);
    let (outer, inner) = (circle(&mut maker, 1.0, 0.0), circle(&mut maker, 0.99, 0.2));
    maker.face("ring", model_samples::plane([0.0; 3], [0.0, 0.0, 1.0]), vec![vec![outer], reversed(&[inner])]);
    let arc = maker.arc([0.0; 3], [0.0, 0.0, 1.0], a, b);
    let sides = [maker.line([0.0; 3], a), maker.line(b, [0.0; 3])];
    maker.face("sector", model_samples::plane([0.0; 3], [0.0, 0.0, 1.0]), vec![vec![sides[0], arc, sides[1]]]);
    let draft = maker.draft.clone();

    let to_side = |point: Vector, [a, b]: [Vector; 2]| {
        let way = sub(b, a);
        let t = (dot(sub(point, a), way) / dot(way, way)).max(0.0).min(1.0);
        length(sub(point, add(a, scale(way, t))))
    };
    let far = |face: usize, point: Vector| {
        let [x, y, _] = point;
        let (radius, angle) = (length(point), y.atan2(x));
        match face {
            1 => (1.0 - radius).min(radius - 0.99),
            0 | 2 => {
                let is_between = angle > 0.0 && angle < turn;
                let legs = to_side(point, [[0.0; 3], a]).min(to_side(point, [[0.0; 3], b]));
                let to_last = if face == 0 { to_side(point, [a, b]) } else if is_between { (radius - 2.0).abs() } else { f64::INFINITY };
                let is_inside = is_between && if face == 0 { dot(cross(sub(b, a), sub(point, a)), [0.0, 0.0, 1.0]) > 0.0 } else { radius < 2.0 };
                legs.min(to_last) * if is_inside { 1.0 } else { -1.0 }
            }
            _ => unreachable!(),
        }
    };
    // The largest circles in them
    let half = (turn / 2.0).sin();
    let widths = [2.0 * (turn / 2.0).cos() * half / (1.0 + half), 0.005, 2.0 * half / (1.0 + half)];
    let mut state = 1u64;
    let mut random = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut count = 0;
    for (face, width) in widths.into_iter().enumerate() {
        let shape = &draft.faces[face];
        let region = Region::new(&draft, &shape.surface, &shape.loops);
        for number in 0..4000 {
            let point = if face == 1 || number % 2 == 0 {
                let (radius, angle) = (if face == 1 { 0.97 + 0.05 * random() } else { 1.97 + 0.05 * random() }, if face == 1 { TAU * random() } else { turn * random() });
                [radius * angle.cos(), radius * angle.sin(), 0.0]
            } else {
                [2.4 * random() - 0.2, random() - 0.2, 0.0]
            };
            let truth = far(face, point);
            if truth.abs() < 1e-9 {
                continue;
            }
            let found = region.nearest(point).expect("it has edges").1.distance;
            assert!((found - truth.abs()).abs() < 1e-9, "{}: {:?} is {} away from the edges, and not {}", shape.name, point, truth.abs(), found);
            assert_eq!(region.has(shape.surface.project(point).uv), truth > 0.0, "{}: {:?}, {} from the edges", shape.name, point, truth);
            count += 1;
        }
        let circles = region.circles();
        let widest = circles.iter().map(|circle| circle.0).fold(0.0, f64::max);
        assert!(widest <= width * (1.0 + 1e-6) && widest > 0.8 * width, "{}: a circle of {} in place of {}", shape.name, widest, width);
        for (radius, centre) in circles {
            let truth = far(face, centre);
            assert!((radius - truth).abs() <= 1e-9, "{}: a circle of {} at {:?}, which has {} around it", shape.name, radius, centre, truth);
        }
    }
    count
}

/// A roof that is a cone up to its tip, beside a cube. The sheet's tip is where the middles of the two sides meet, and no other corner belongs to it.
fn roof() {
    let mut maker = Maker::default();
    maker.boxes("cube", &[[[5.0; 3], [6.0; 3]]]);
    let up = [0.0, 0.0, 1.0];
    let by = 0.02 * 2f64.sqrt();
    let radii = [1.0, 1.0 - by];
    let rims = radii.map(|radius| maker.circle([0.0; 3], up, radius));
    maker.face("foot", model_samples::plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&[rims[0]]), vec![rims[1]]]);
    let sides = [0, 1].map(|k| {
        let cone = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Cone { radius: radii[k], slope: -1.0 } });
        maker.face("roof", cone, vec![vec![rims[k]]])
    });
    maker.body("roof", BodyKind::Solid, &[sides[1]]);
    let mut work = model_samples::work(maker);
    idealise::shells(&mut work, &[1], &Limits::default()).unwrap_or_else(|fault| panic!("roof: {}", fault));
    let model = work.model();
    let all = model.topology();
    let sheet = all.faces.ids().last().expect("it has faces");
    let tips: Vec<Vector> = all.faces[sheet].points.iter().map(|&point| all.vertices[point].point).collect();
    assert!(tips.len() == 1 && length(sub(tips[0], [0.0, 0.0, 1.0 - 0.5 * by])) < 1e-9, "the roof has its tips at {:?}", tips);
    assert_eq!(all.vertices.len(), 9, "the cube has 8 corners, and the roof a tip");
    model_samples::fits("a roof beside a cube", model);
}

/// The numbers of the faces, or edges if there is no such face, that lie at a value of one coordinate
fn lying(model: &Model, along: usize, value: f64) -> [Vec<u32>; 2] {
    let all = model.topology();
    let is_on = |edge: Id<Edge>| {
        let range = model.edge_range(edge);
        (0..=4).all(|k| (model.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 4.0).point[along] - value).abs() < 1e-9)
    };
    let edges = all.edges.ids().filter(|&edge| is_on(edge)).map(|edge| edge.number()).collect();
    let faces = all.faces.ids().filter(|&face| all.faces[face].loops.iter().flat_map(|ring| &ring.edges).all(|step| is_on(step.edge)));
    [faces.map(|face| face.number()).collect(), edges]
}

/// A thin plate beside a cube: only the plate becomes a sheet, and groups keep their places.
fn steps() {
    let mut maker = Maker::default();
    maker.boxes("cube", &[[[5.0; 3], [6.0; 3]]]);
    maker.boxes("plate", &[[[0.0, 0.0, -0.01], [2.0, 1.0, 0.01]], [[2.0, 0.0, -0.01], [2.5, 1.0, 0.02]], [[0.5, 0.4, 0.0], [0.51, 0.6, 0.3]]]);
    let mut work = model_samples::work(maker);
    let add = |work: &mut Work, name: &str, subject: fn(u32) -> Subject, numbers: Vec<u32>| {
        assert!(!numbers.is_empty(), "nothing for {}", name);
        work.add_to_group(name, &numbers.into_iter().map(subject).collect::<Vec<Subject>>()).unwrap_or_else(|fault| panic!("{}", fault));
    };
    let model = work.model().clone();
    for (name, along, value) in [("LOWER", 2, -0.01), ("UPPER", 2, 0.01), ("END", 0, 0.0), ("CUBE", 2, 6.0)] {
        add(&mut work, name, Subject::Face, lying(&model, along, value)[0].clone());
    }
    add(&mut work, "RIM", Subject::Edge, lying(&model, 0, 2.5)[1].clone());
    add(&mut work, "ALL", Subject::Body, vec![0, 1]);
    add(&mut work, "FOOT", Subject::Edge, model.topology().edges.ids().map(|edge| edge.number()).filter(|&edge| {
        // Where the narrow end of the rib stands on the plate
        let range = model.edge_range(Id::new(edge as usize));
        let at = model.on_edge(Id::new(edge as usize), (range.low + range.high) / 2.0).point;
        length(sub(at, [0.505, 0.4, 0.01])) < 1e-9
    }).collect());
    let before = (model_samples::counts(&model), work.groups().to_vec());
    let volume = model_samples::volume(&model);

    let fault = idealise::shells(&mut work, &[0], &Limits::default()).expect_err("a cube is no sheet");
    assert_eq!((fault.reason.0, fault.subject), ("not-thin", Subject::Face(0)));
    assert_eq!((model_samples::counts(work.model()), work.groups().to_vec()), before, "a step that is refused changes nothing");

    let change = idealise::shells(&mut work, &[1], &Limits::default()).unwrap_or_else(|fault| panic!("{}", fault)).clone();
    let model = work.model().clone();
    assert!((change.volume[0] - volume).abs() < 1e-12 && (change.volume[1] - volume).abs() < 1e-3 * volume, "{}", change);
    assert!(change.removed.is_empty() && change.added.is_empty(), "something stands for all that was there: {:?}", change.removed);
    // Each of the plate's 3 faces stands for two sides, and all lines and corners for some that were there. The cube is as before.
    let cube = change.joined.iter().filter(|(new, _)| matches!(new.subject, Subject::Face(face) if face < 6)).count();
    assert_eq!((change.joined.iter().filter(|(new, _)| matches!(new.subject, Subject::Face(_))).count(), cube), (3, 0));
    // The flush step is 0.03 thick, and its surface 0.005 below its middle.
    assert!((change.deviation.distance - 0.005).abs() < 1e-9 && change.deviation.at[0] > 2.0, "{}", change);
    let all = model.topology();
    assert_eq!(all.bodies.ids().map(|body| all.bodies[body].kind).collect::<Vec<BodyKind>>(), [BodyKind::Solid, BodyKind::Sheet]);
    let members = |name: &str| work.groups().iter().find(|group| group.name == name).expect("it is kept").members.clone();
    for (name, along, value, normal) in [("LOWER", 2, 0.0, -1.0), ("UPPER", 2, 0.0, 1.0), ("CUBE", 2, 6.0, 1.0)] {
        let mut found: Vec<u32> = members(name).into_iter().map(|member| {
            let (face, side) = match member {
                Subject::Face(face) => (face, 1.0),
                Subject::Back(face) => (face, -1.0),
                other => panic!("{} has {}", name, other),
            };
            let face = Id::new(face as usize);
            let ranges = model.face_range(face);
            let way = model.on_face(face, ranges.map(|range| (range.low + range.high) / 2.0)).normal;
            // As its body uses it
            let sides = all.bodies.ids().flat_map(|body| &all.bodies[body].shells).flat_map(|&shell| &all.shells[shell].faces);
            let is_outward = sides.into_iter().find(|own| own.face == face).expect("it is used").is_outward;
            assert_eq!(way[along] * side * if is_outward { 1.0 } else { -1.0 }, normal, "{}: {}", name, member);
            face.number()
        }).collect();
        found.sort();
        let wanted = lying(&model, along, value)[0].clone();
        // The step is flush below, so the thick part is below as well, and has another face above.
        assert_eq!(found, if name == "UPPER" { wanted.into_iter().filter(|&face| model.area(Id::new(face as usize)).value > 1.0).collect() } else { wanted }, "{}", name);
    }
    for (name, along, value) in [("END", 0, 0.0), ("RIM", 0, 2.5)] {
        let mut wanted: Vec<Subject> = lying(&model, along, value)[1].iter().map(|&edge| Subject::Edge(edge)).collect();
        assert_eq!(wanted.len(), 1);
        if name == "RIM" {
            // Two of its edges lead across the thickness.
            let ends = all.vertices.ids().filter(|&vertex| (all.vertices[vertex].point[along] - value).abs() < 1e-9);
            wanted.extend(ends.map(|vertex| Subject::Vertex(vertex.number())));
            assert_eq!(wanted.len(), 3);
        }
        let mut found = members(name);
        found.sort_by_key(|member| if let Subject::Vertex(vertex) = member { 1000 + vertex } else { 0 });
        assert_eq!(found, wanted, "{}", name);
    }
    // Nothing is left of the narrow foot but the point where the slit ends.
    let foot = members("FOOT");
    let [Subject::Vertex(foot)] = foot[..] else { panic!("{:?}", foot) };
    assert!(length(sub(all.vertices[Id::new(foot as usize)].point, [0.505, 0.4, 0.0])) < 1e-9);
    assert_eq!(members("ALL"), [Subject::Body(0), Subject::Body(1)]);
    for face in all.faces.ids() {
        let is_of_cube = face.index() < 6;
        let is_thick = all.faces[face].loops[0].edges.iter().all(|step| model.on_edge(step.edge, model.edge_range(step.edge).low).point[0] >= 2.0 - 1e-9);
        let wanted = match (is_of_cube, is_thick, model.area(face).value < 0.1) {
            (true, ..) => None,
            (_, true, _) => Some(0.03),
            (.., true) => Some(0.01),
            _ => Some(0.02),
        };
        let found = work.section_of_face(face.index()).map(|section| if let Section::Shell { thickness, .. } = section { *thickness } else { 0.0 });
        assert!(match (found, wanted) { (Some(a), Some(b)) => (a - b).abs() < 1e-9, (a, b) => a == b }, "{}: {:?} in place of {:?}", all.faces[face].name, found, wanted);
    }
    model_samples::fits("a sheet beside a cube", &model);
    let fault = idealise::shells(&mut work, &[1], &Limits::default()).expect_err("it is a sheet already");
    assert_eq!((fault.reason, fault.subject), (fault::BAD_REQUEST, Subject::Body(1)));
    let fault = idealise::beams(&mut work, &[1], &Limits::default()).expect_err("it is a sheet");
    assert_eq!((fault.reason, fault.subject), (fault::BAD_REQUEST, Subject::Body(1)));
    // The model can't change any more, but it can go back.
    let fault = work.remove_features_of(&[0]).expect_err("sections would be lost");
    assert_eq!(fault.reason, fault::NOT_SUPPORTED, "{}", fault);
    let left = work.remove_short_edges(10.0);
    assert!(!left.is_empty() && left.iter().all(|(_, fault)| fault.reason == fault::NOT_SUPPORTED));
    assert_eq!(work.changes().len(), 1);
    assert!(work.undo());
    assert_eq!((model_samples::counts(work.model()), work.groups().to_vec()), before);
    assert!(work.section_of_face(6).is_none());
}

/// A plate and a bar, in either order: each keeps its section when the other one gets its own.
fn both() {
    for is_plate_first in [true, false] {
        let mut maker = Maker::default();
        maker.boxes("plate", &[[[0.0, 0.0, -0.01], [2.0, 1.0, 0.01]]]);
        maker.boxes("bar", &[[[5.0, 0.0, 0.0], [5.1, 0.2, 3.0]]]);
        let mut work = model_samples::work(maker);
        // The kept body comes first after each step.
        let (first, second) = if is_plate_first { (0, 0) } else { (1, 0) };
        let limits = Limits::default();
        let mut step = |is_plate: bool, body: usize| {
            let done = if is_plate { idealise::shells(&mut work, &[body], &limits) } else { idealise::beams(&mut work, &[body], &limits) };
            done.unwrap_or_else(|fault| panic!("{}", fault)).volume
        };
        step(is_plate_first, first);
        let volume = step(!is_plate_first, second);
        assert!((volume[0] - 0.1).abs() < 1e-12 && (volume[1] - 0.1).abs() < 1e-12, "{:?}", volume);
        let all = work.model().topology();
        let mut sections: Vec<&'static str> = all.faces.ids().filter_map(|face| work.section_of_face(face.index())).map(|_| "face").collect();
        sections.extend(all.edges.ids().filter_map(|edge| work.section_of_edge(edge.index())).map(|_| "edge"));
        assert_eq!(sections, ["face", "edge"]);
    }
}

fn main() {
    varying();
    roof();
    steps();
    both();
    let count = regions();
    let samples = thin_solids();
    samples.iter().for_each(check);
    let refused = thick_solids();
    for (name, model, reason) in &refused {
        match thin(model, 0, &Limits::default()) {
            Ok(thinned) => panic!("{}: it became {} faces: {:?}", name, thinned.plates.len(), thinned.plates),
            Err(fault) => assert_eq!(fault.reason.0, *reason, "{}: {}", name, fault),
        }
    }
    println!("idealise: ok, {} thin solids, {} others and {} points beside edges", samples.len(), refused.len(), count);
}
