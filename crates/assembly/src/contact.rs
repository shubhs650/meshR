//! Which faces of different solids lie on each other

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::{BodyKind, Range};
use geom_api::vector::{Vector, distance};
use geom_model::Draft;
use geom_shape::Surface;
use virtual_topo::{Region, is_tip_or_pole};

use crate::overlay::{is_apart, overlay, same_place};
use crate::{BODIES_OVERLAP, TOUCH_UNCLEAR};

/// Two faces of two solids that have a part in common, with the solids on different sides of it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub bodies: [usize; 2],
    pub faces: [usize; 2],
    /// A place on both
    pub at: Vector,
}

/// A face of a solid
pub(crate) struct Side {
    body: usize,
    face: usize,
    is_outward: bool,
    /// Places on its edges and within it
    points: Vec<Vector>,
    pub(crate) bounds: [Vector; 2],
}

/// Places within a face in each direction
const PLACES: usize = 6;

pub(crate) fn side_of(draft: &Draft, body: usize, (face, is_outward): (usize, bool)) -> Side {
    let own = &draft.faces[face];
    let region = Region::new(draft, &own.surface, &own.loops);
    let mut points: Vec<Vector> = region.corners().copied().collect();
    let mut within = region.places(PLACES);
    if within.is_empty() {
        within.extend(region.circles().into_iter().map(|circle| circle.1));
    }
    points.extend(within);
    let [low, high] = points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
        [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]
    });
    // A curved face goes a little further than places on it.
    let room = if points.is_empty() { 0.0 } else { 0.1 * distance(low, high) };
    Side { body, face, is_outward, points, bounds: [low.map(|x| x - room), high.map(|x| x + room)] }
}

/// Whether a place is at an end of a surface that goes no further. What was nearest to it may be beyond.
fn is_at_end(surface: &Surface, uv: [f64; 2]) -> bool {
    let is_end = |range: &Range, at: f64| {
        let room = 1e-9 * (range.high - range.low);
        range.period.is_none() && range.low.is_finite() && range.high.is_finite() && (at <= range.low + room || at >= range.high - room)
    };
    let ranges = surface.range();
    (0..2).any(|k| is_end(&ranges[k], uv[k]) && !(k == 1 && is_tip_or_pole(surface, uv[k])))
}

/// Whether a face lies on a surface, as far as that goes
fn lies_on(side: &Side, surface: &Surface, tolerance: f64) -> bool {
    let mut count = 0;
    for &point in &side.points {
        let on = surface.project(point);
        if on.distance <= tolerance {
            count += 1;
        } else if !is_at_end(surface, on.uv) {
            return false;
        }
    }
    count > 2
}

/// Two faces with what they need, and nothing else
fn excerpt(draft: &Draft, faces: [usize; 2]) -> Draft {
    let mut small = Draft { uncertainty: draft.uncertainty, tolerance: draft.tolerance, ..Draft::default() };
    let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
    let mut edges: BTreeMap<usize, usize> = BTreeMap::new();
    for face in faces {
        let mut own = draft.faces[face].clone();
        for edge in own.loops.iter_mut().flatten().map(|step| &mut step.0) {
            *edge = *edges.entry(*edge).or_insert_with(|| {
                let mut copy = draft.edges[*edge].clone();
                copy.ends = copy.ends.map(|end| *vertices.entry(end).or_insert_with(|| {
                    small.vertices.push(draft.vertices[end].clone());
                    small.vertices.len() - 1
                }));
                small.edges.push(copy);
                small.edges.len() - 1
            });
        }
        for vertex in &mut own.inner {
            *vertex = *vertices.entry(*vertex).or_insert_with(|| {
                small.vertices.push(draft.vertices[*vertex].clone());
                small.vertices.len() - 1
            });
        }
        small.faces.push(own);
    }
    small
}

/// All faces of different solids that lie on each other in some part, and that aren't one face. `is_wanted` says which pairs of bodies and faces
/// matter. Refused if two solids have material on the same side of such a part.
pub fn contacts(draft: &Draft, tolerance: f64, is_wanted: &dyn Fn([usize; 2], [usize; 2]) -> bool) -> Result<Vec<Contact>, Fault> {
    let mut found = Vec::new();
    each_pair(draft, tolerance, is_wanted, &mut |_, contact| {
        found.extend(contact?);
        Ok(())
    })?;
    Ok(found)
}

/// Pairs of solids that touch or overlap beside a common face, also where it isn't clear how, with a place for each
pub fn touching(draft: &Draft, tolerance: f64, is_wanted: &dyn Fn([usize; 2]) -> bool) -> Vec<([usize; 2], Vector)> {
    let mut found: BTreeMap<[usize; 2], Vector> = BTreeMap::new();
    let mut put = |bodies: [usize; 2], contact: Result<Option<Contact>, Fault>| {
        let at = match contact {
            Ok(contact) => contact.map(|contact| contact.at),
            Err(fault) => Some(fault.place.unwrap_or(draft.bodies[bodies[0]].shells.iter().flatten().next().map_or([0.0; 3], |side| side_of(draft, 0, *side).points[0]))),
        };
        if let Some(at) = at {
            found.entry([bodies[0].min(bodies[1]), bodies[0].max(bodies[1])]).or_insert(at);
        }
        Ok(())
    };
    each_pair(draft, tolerance, &|bodies, _| is_wanted(bodies), &mut put).expect("nothing is refused here");
    found.into_iter().collect()
}

/// Whether two faces are parts of one, which a cut through a solid made. If both have the material on the same side, they lie beside each other then, however close their edges run.
fn are_of_one(draft: &Draft, bodies: [usize; 2], faces: [usize; 2]) -> bool {
    let [one, other] = faces.map(|face| &draft.faces[face]);
    let [first, second] = bodies.map(|body| draft.bodies[body].name.as_str());
    // Pieces are called by the solid's name with numbers after it, and the same part in the same place twice has the same name.
    let same = first.split('/').zip(second.split('/')).take_while(|both| both.0 == both.1).count();
    let is_numbered = |name: &str| name.split('/').count() > same && name.split('/').skip(same).all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    let first_name = |name: &str| -> String { name.split('+').next().unwrap_or_default().to_string() };
    first_name(&one.name) == first_name(&other.name) && same > 0 && is_numbered(first) && is_numbered(second) && format!("{:?}", one.surface) == format!("{:?}", other.surface)
}

/// Shows every pair of faces that may lie on each other to `see`, with what they have in common, until that refuses.
fn each_pair(
    draft: &Draft, tolerance: f64, is_wanted: &dyn Fn([usize; 2], [usize; 2]) -> bool, see: &mut dyn FnMut([usize; 2], Result<Option<Contact>, Fault>) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let solids = (0..draft.bodies.len()).filter(|&body| draft.bodies[body].kind == BodyKind::Solid);
    let mut sides: Vec<Side> = Vec::new();
    for body in solids {
        sides.extend(draft.bodies[body].shells.iter().flatten().map(|&side| side_of(draft, body, side)));
    }
    // A face that two solids have already isn't a contact of either with a third one, or that one would be in both.
    let mut count: BTreeMap<usize, usize> = BTreeMap::new();
    sides.iter().for_each(|side| *count.entry(side.face).or_default() += 1);
    let mut order: Vec<usize> = (0..sides.len()).filter(|&k| count[&sides[k].face] == 1).collect();
    order.sort_by(|&a, &b| sides[a].bounds[0][0].total_cmp(&sides[b].bounds[0][0]));
    let mut pairs: BTreeSet<[usize; 2]> = BTreeSet::new();
    for (place, &a) in order.iter().enumerate() {
        for &b in &order[place + 1..] {
            if sides[b].bounds[0][0] > sides[a].bounds[1][0] + tolerance {
                break;
            }
            let near = sides[a].bounds.map(|corner| corner);
            let near = [near[0].map(|x| x - tolerance), near[1].map(|x| x + tolerance)];
            if sides[a].body != sides[b].body && !is_apart(&near, &sides[b].bounds) {
                pairs.insert([a.min(b), a.max(b)]);
            }
        }
    }
    for [a, b] in pairs {
        let (one, other) = (&sides[a], &sides[b]);
        let (bodies, faces) = ([one.body, other.body], [one.face, other.face]);
        let surfaces = faces.map(|face| &draft.faces[face].surface);
        if !is_wanted(bodies, faces) || !(lies_on(other, surfaces[0], tolerance) || lies_on(one, surfaces[1], tolerance)) {
            continue;
        }
        if one.is_outward == other.is_outward && are_of_one(draft, bodies, faces) {
            continue;
        }
        let names = || format!("{} of {} and {} of {}", draft.faces[faces[0]].name, draft.bodies[bodies[0]].name, draft.faces[faces[1]].name, draft.bodies[bodies[1]].name);
        let mut trial = excerpt(draft, faces);
        let common = overlay(&mut trial, &[[0, 1]], tolerance).map(|(parts, _)| parts[&0].iter().find_map(|&p| parts[&1].iter().find_map(|&q| same_place(&trial, [p, q], tolerance))));
        see(bodies, match common {
            Err(fault) => Err(Fault { reason: TOUCH_UNCLEAR, subject: Subject::Face(faces[0] as u32), detail: format!("{}: {}", names(), fault.detail), ..fault }),
            Ok(Some((is_opposite, at))) if is_opposite != (one.is_outward == other.is_outward) => {
                let detail = format!("{} lie on each other with the material on the same side, so both bodies are there", names());
                Err(Fault::new(BODIES_OVERLAP, Subject::Body(bodies[0] as u32), detail).at(at))
            }
            Ok(common) => Ok(common.map(|(_, at)| Contact { bodies, faces, at })),
        })?;
    }
    Ok(())
}
