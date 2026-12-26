//! Planes that part features in different directions, like the holes of a plate from one through its side. `docs/algorithms/cut.md` has the method.

use geom_api::vector::{Vector, add, cross, dot, length, scale};
use geom_model::Draft;
use geom_shape::{Basic, Kind, Place, Surface};

use crate::steps::sides;

/// Directions are the same if the sine of the angle between them is less than this.
const SAME: f64 = 1e-6;

/// How many directions of planes are tried, and how many planes of one solid
const WAYS: usize = 6;
const MOST: usize = 24;

/// A face that isn't flat: the direction in which it could be swept, if any, and from where to where it goes along the direction of the planes
struct Feature<'a> {
    axis: Option<Vector>,
    from: f64,
    to: f64,
    name: &'a str,
}

fn is_along(a: Vector, b: Vector) -> bool {
    length(cross(a, b)) <= SAME
}

/// All planes square to a flat face that are halfway between two neighbouring features of a solid with different directions, each with what it is
pub(crate) fn between(draft: &Draft, body: usize) -> Vec<(Surface, String)> {
    let sides = sides(draft, body);
    let mut ways: Vec<Place> = Vec::new();
    for &(face, _) in &sides {
        if let Surface::Basic(Basic { place, kind: Kind::Plane }) = &draft.faces[face].surface {
            if !ways.iter().any(|way| is_along(way.z, place.z)) {
                ways.push(place.clone());
            }
        }
    }
    let mut planes = Vec::new();
    for plane in ways.into_iter().take(WAYS) {
        let way = plane.z;
        let mut features: Vec<Feature> = Vec::new();
        for &(face, _) in &sides {
            let own = &draft.faces[face];
            let axis = match &own.surface {
                Surface::Basic(Basic { kind: Kind::Plane, .. }) => continue,
                Surface::Basic(Basic { place, kind: Kind::Cylinder { .. } | Kind::Cone { .. } }) => Some(place.z),
                _ => None,
            };
            let points = own.loops.iter().flatten().flat_map(|step| draft.edges[step.0].path.points());
            let [from, to] = points.map(|at| dot(at, way)).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], at| [low.min(at), high.max(at)]);
            if from < to {
                features.push(Feature { axis, from, to, name: &own.name });
            }
        }
        let is_alike = |a: &Feature, b: &Feature| matches!((a.axis, b.axis), (Some(a), Some(b)) if is_along(a, b));
        features.sort_by(|a, b| a.from.total_cmp(&b.from));
        for (k, next) in features.iter().enumerate() {
            // What ends last before this one begins. Something else may go through the plane, and then the cut shows whether that matters.
            let before = features[..k].iter().filter(|other| other.to < next.from && !is_alike(other, next)).max_by(|a, b| a.to.total_cmp(&b.to));
            let Some(before) = before else { continue };
            // Only the first one of its kind that begins after that
            if features[..k].iter().any(|other| other.from > before.to && is_alike(other, next)) {
                continue;
            }
            let at = 0.5 * (before.to + next.from);
            let place = Place { origin: add(plane.origin, scale(way, at - dot(plane.origin, way))), ..plane.clone() };
            planes.push((Surface::Basic(Basic { place, kind: Kind::Plane }), format!("between {} and {}", before.name, next.name)));
        }
    }
    planes.truncate(MOST);
    planes
}
