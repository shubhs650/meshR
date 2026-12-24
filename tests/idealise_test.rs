//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep idealise mesh_core model_samples
//! build: release
//! Thin solids become the sheets that they should, and others are refused.

use geom_api::Geometry;
use geom_api::vector::{add, dot, scale, sub};
use geom_model::Draft;
use idealise::{Limits, Thinned, thin};
use model_samples::{ThinSample, thick_solids, thin_solids};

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
        let places = virtual_topo::places(&shape.surface, &sheet.trace(&shape.loops, &shape.surface), 7);
        assert!(!places.is_empty(), "{}: face {} has no places", name, face);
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

fn main() {
    let samples = thin_solids();
    samples.iter().for_each(check);
    let refused = thick_solids();
    for (name, model, reason) in &refused {
        match thin(model, 0, &Limits::default()) {
            Ok(thinned) => panic!("{}: it became {} faces: {:?}", name, thinned.plates.len(), thinned.plates),
            Err(fault) => assert_eq!(fault.reason.0, *reason, "{}: {}", name, fault),
        }
    }
    println!("idealise: ok, {} thin solids and {} others", samples.len(), refused.len());
}
