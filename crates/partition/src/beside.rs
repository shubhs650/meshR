//! Planes beside a hole that goes across a round bar. They leave a block with the hole in it, whose elements run along the hole, and what is beside the block is a bar again.

use geom_api::vector::{Vector, add, cross, dot, scale, sub, unit};
use geom_model::Draft;
use geom_shape::{Basic, Kind, Place, Surface};

/// The cosine between the axes of a hole and a bar is at most this: 45 degrees.
const ACROSS: f64 = 0.71;

/// How far the planes are from the bar's axis, as parts of its radius. At the nearer one a corner of the block has 120 degrees, and at the further one, the
/// bar beside it still has 30.
const NEAR: f64 = 0.5;
const FAR: f64 = 0.87;

/// The planes beside all holes across round bars in a solid, and what to call them
pub(crate) fn beside_holes(draft: &Draft, sides: &[(usize, bool)], tolerance: f64) -> Vec<(Surface, String)> {
    let cylinder = |face: usize| match &draft.faces[face].surface {
        Surface::Basic(Basic { place, kind: Kind::Cylinder { radius } }) => Some((place, *radius)),
        _ => None,
    };
    let edges = |face: usize| draft.faces[face].loops.iter().flatten().map(|step| step.0);
    let mut planes: Vec<(Place, String)> = Vec::new();
    for &(face, is_out) in sides {
        let Some((hole, radius)) = cylinder(face).filter(|(hole, _)| is_hole(draft, face, is_out, hole)) else { continue };
        for &(other, _) in sides {
            let Some((bar, outer)) = cylinder(other) else { continue };
            let lean = dot(hole.z, bar.z);
            if other == face || lean.abs() > ACROSS || !edges(face).any(|edge| edges(other).any(|own| own == edge)) {
                continue;
            }
            let (Some(aside), Some(along)) = (unit(cross(hole.z, bar.z)), unit(sub(bar.z, scale(hole.z, lean)))) else { continue };
            // How far the hole's axis passes from the bar's
            let off = dot(sub(hole.origin, bar.origin), aside);
            // Halfway between the hole and the bar's side
            let wide = (0.5 * (radius + outer)).clamp(NEAR * outer, FAR * outer);
            if off.abs() + radius >= wide {
                continue;
            }
            for side in [-wide, wide] {
                // Both planes run along the hole, so any point of its axis will do.
                for (from, normal) in [(add(hole.origin, scale(aside, side - off)), aside), (add(hole.origin, scale(along, side)), along)] {
                    let is_known = |known: &Place| dot(known.z, normal).abs() > 0.999_999 && dot(sub(from, known.origin), normal).abs() <= tolerance;
                    if !planes.iter().any(|(known, _)| is_known(known)) {
                        planes.extend(Place::along(from, normal, hole.z).map(|plane| (plane, format!("beside {}", draft.faces[face].name))));
                    }
                }
            }
        }
    }
    planes.into_iter().map(|(place, what)| (Surface::Basic(Basic { place, kind: Kind::Plane }), what)).collect()
}

/// Whether the material is around a cylinder and not in it
fn is_hole(draft: &Draft, face: usize, is_out: bool, place: &Place) -> bool {
    let Some(step) = draft.faces[face].loops.iter().flatten().next() else { return false };
    let path = &draft.edges[step.0].path;
    let on = path.point(path.range().low);
    let surface = &draft.faces[face].surface;
    let away: Vector = sub(on, place.origin);
    let outward = dot(surface.at(surface.project(on).uv).normal, sub(away, scale(place.z, dot(away, place.z)))) > 0.0;
    outward != is_out
}
