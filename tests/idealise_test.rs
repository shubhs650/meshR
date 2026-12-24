//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep idealise mesh_core model_samples
//! build: release
//! Thin solids become the sheets that they should, and others are refused.

use std::f64::consts::TAU;

use geom_api::Geometry;
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use geom_model::Draft;
use idealise::{Limits, Region, Thinned, thin};
use model_samples::{Maker, ThinSample, reversed, thick_solids, thin_solids};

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
}

/// Faces in a plane, with what is known of them at a point: how far their edges are, less than zero outside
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

fn main() {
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
