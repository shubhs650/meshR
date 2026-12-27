//! Which faces of different solids lie on each other

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::{BodyKind, Range};
use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub};
use geom_model::Draft;
use geom_shape::{Basic, Curve, Kind, Surface};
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

/// A face of a solid with places on it
pub struct Sampled {
    body: usize,
    face: usize,
    is_outward: bool,
    /// Places on its edges and within it
    points: Vec<Vector>,
    pub bounds: [Vector; 2],
}

/// Places within a face in each direction
const PLACES: usize = 6;

pub fn sampled(draft: &Draft, body: usize, (face, is_outward): (usize, bool)) -> Sampled {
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
    Sampled { body, face, is_outward, points, bounds: [low.map(|x| x - room), high.map(|x| x + room)] }
}

fn is_plane(surface: &Surface) -> bool {
    matches!(surface, Surface::Basic(Basic { kind: Kind::Plane, .. }))
}

impl Sampled {
    /// How far a face may go on beyond its places: not at all if it is flat with straight edges, and else by a part of its size
    fn room(&self, draft: &Draft, tolerance: f64) -> f64 {
        let own = &draft.faces[self.face];
        let is_straight = is_plane(&own.surface) && own.loops.iter().flatten().all(|step| matches!(draft.edges[step.0].path.curve(), Curve::Line { .. }));
        2.0 * tolerance + if is_straight { 0.0 } else { 0.1 * distance(self.bounds[0], self.bounds[1]) }
    }

    /// Whether a ball around a face is off a surface
    fn is_off(&self, surface: &Surface, room: f64) -> bool {
        let [low, high] = [0, 1].map(|end| [0, 1, 2].map(|k| self.points.iter().map(|at| at[k]).fold([f64::INFINITY, f64::NEG_INFINITY][end], [f64::min, f64::max][end])));
        !self.points.is_empty() && surface.project(scale(add(low, high), 0.5)).distance > 0.5 * distance(low, high) + room
    }

    /// Whether all of a face is clearly on one side of a plane
    fn is_beside(&self, plane: &Surface, room: f64) -> bool {
        let mut sides = self.points.iter().map(|&at| {
            let on = plane.project(at);
            if on.distance <= room { 0 } else if dot(sub(at, on.point), plane.at(on.uv).normal) > 0.0 { 1 } else { -1 }
        });
        let first = sides.next().unwrap_or(0);
        first != 0 && sides.all(|side| side == first)
    }

    /// The part of a line that is in the box around a face, as from and to
    fn part_of(&self, [at, way]: [Vector; 2], room: f64) -> [f64; 2] {
        let mut part = [f64::NEG_INFINITY, f64::INFINITY];
        for k in 0..3 {
            let low = self.points.iter().map(|point| point[k]).fold(f64::INFINITY, f64::min) - room;
            let high = self.points.iter().map(|point| point[k]).fold(f64::NEG_INFINITY, f64::max) + room;
            if way[k] == 0.0 {
                if at[k] < low || at[k] > high {
                    return [1.0, 0.0];
                }
                continue;
            }
            let ends = [(low - at[k]) / way[k], (high - at[k]) / way[k]];
            part = [part[0].max(ends[0].min(ends[1])), part[1].min(ends[0].max(ends[1]))];
        }
        part
    }
}

/// Whether two faces surely don't cross. All of one may be off the other one's surface or on one side of its plane, or both are flat, and the line in which their
/// planes meet doesn't pass both of them in the same place.
pub fn are_beside(draft: &Draft, sides: [&Sampled; 2], tolerance: f64) -> bool {
    let surfaces = sides.map(|side| &draft.faces[side.face].surface);
    let rooms = sides.map(|side| side.room(draft, tolerance));
    if [[0, 1], [1, 0]].into_iter().any(|[one, other]| {
        sides[one].is_off(surfaces[other], rooms[one]) || is_plane(surfaces[other]) && sides[one].is_beside(surfaces[other], rooms[one])
    }) {
        return true;
    }
    if !surfaces.iter().all(|surface| is_plane(surface)) {
        return false;
    }
    let [one, other] = surfaces.map(|surface| surface.at([0.0; 2]));
    let way = cross(one.normal, other.normal);
    let size = dot(way, way);
    // Planes that hardly turn against each other meet far away or all over, and that isn't for this to say.
    if size < 1e-6 {
        return false;
    }
    let heights = [dot(one.point, one.normal), dot(other.point, other.normal)];
    let at = scale(add(scale(cross(other.normal, way), heights[0]), scale(cross(way, one.normal), heights[1])), 1.0 / size);
    let [a, b] = [0, 1].map(|k| sides[k].part_of([at, way], rooms[k]));
    a[0].max(b[0]) > a[1].min(b[1])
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

/// Whether one of two faces lies on the other one's surface, as far as that goes
pub fn are_on_one_surface(draft: &Draft, sides: [&Sampled; 2], tolerance: f64) -> bool {
    let surfaces = sides.map(|side| &draft.faces[side.face].surface);
    lies_on(sides[1], surfaces[0], tolerance) || lies_on(sides[0], surfaces[1], tolerance)
}

/// Whether a face lies on a surface, as far as that goes
fn lies_on(side: &Sampled, surface: &Surface, tolerance: f64) -> bool {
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
    each_pair(draft, &solids_of(draft), tolerance, is_wanted, &mut |_, contact| {
        if let Some((contact, is_same_side)) = contact? {
            if is_same_side {
                return Err(overlap(draft, &contact));
            }
            found.push(contact);
        }
        Ok(())
    })?;
    Ok(found)
}

/// Pairs of solids with faces that lie on each other and have the material on the same side, so that both solids are there. `is_wanted` says which pairs matter.
pub fn same_sided(draft: &Draft, solids: &[usize], tolerance: f64, is_wanted: &dyn Fn([usize; 2]) -> bool) -> Vec<[usize; 2]> {
    let mut found: BTreeSet<[usize; 2]> = BTreeSet::new();
    each_pair(draft, solids, tolerance, &|bodies, _| is_wanted(bodies), &mut |bodies, contact| {
        if let Ok(Some((_, true))) = contact {
            found.insert([bodies[0].min(bodies[1]), bodies[0].max(bodies[1])]);
        }
        Ok(())
    }).expect("nothing is refused here");
    found.into_iter().collect()
}

/// The parts that faces of two solids have in common, also where both solids are on the same side of it, and whether they are
pub(crate) fn on_each_other(draft: &Draft, bodies: [usize; 2], tolerance: f64) -> Result<Vec<Contact>, Fault> {
    let mut found = Vec::new();
    each_pair(draft, &bodies, tolerance, &|_, _| true, &mut |_, contact| {
        found.extend(contact?.map(|contact| contact.0));
        Ok(())
    })?;
    Ok(found)
}

fn solids_of(draft: &Draft) -> Vec<usize> {
    (0..draft.bodies.len()).filter(|&body| draft.bodies[body].kind == BodyKind::Solid).collect()
}

fn overlap(draft: &Draft, contact: &Contact) -> Fault {
    let detail = format!("{} lie on each other with the material on the same side, so both bodies are there. `overlap cut` lets one of them lose that part, and `overlap keep` meshes each by itself", names(draft, contact.bodies, contact.faces));
    Fault::new(BODIES_OVERLAP, Subject::Body(contact.bodies[0] as u32), detail).at(contact.at)
}

fn names(draft: &Draft, bodies: [usize; 2], faces: [usize; 2]) -> String {
    format!("{} of {} and {} of {}", draft.faces[faces[0]].name, draft.bodies[bodies[0]].name, draft.faces[faces[1]].name, draft.bodies[bodies[1]].name)
}

/// Pairs of solids that touch or overlap beside a common face, also where it isn't clear how, with a place for each
pub fn touching(draft: &Draft, tolerance: f64, is_wanted: &dyn Fn([usize; 2]) -> bool) -> Vec<([usize; 2], Vector)> {
    let mut found: BTreeMap<[usize; 2], Vector> = BTreeMap::new();
    let mut put = |bodies: [usize; 2], contact: Result<Option<(Contact, bool)>, Fault>| {
        let at = match contact {
            Ok(contact) => contact.map(|contact| contact.0.at),
            Err(fault) => Some(fault.place.unwrap_or(draft.bodies[bodies[0]].shells.iter().flatten().next().map_or([0.0; 3], |side| sampled(draft, 0, *side).points[0]))),
        };
        if let Some(at) = at {
            found.entry([bodies[0].min(bodies[1]), bodies[0].max(bodies[1])]).or_insert(at);
        }
        Ok(())
    };
    each_pair(draft, &solids_of(draft), tolerance, &|bodies, _| is_wanted(bodies), &mut put).expect("nothing is refused here");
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

/// Shows every pair of faces of some solids that may lie on each other to `see`, until that refuses. With each comes what they have in common, and whether both solids are on
/// the same side of it.
fn each_pair(
    draft: &Draft, solids: &[usize], tolerance: f64, is_wanted: &dyn Fn([usize; 2], [usize; 2]) -> bool,
    see: &mut dyn FnMut([usize; 2], Result<Option<(Contact, bool)>, Fault>) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let mut sides: Vec<Sampled> = Vec::new();
    for &body in solids {
        sides.extend(draft.bodies[body].shells.iter().flatten().map(|&side| sampled(draft, body, side)));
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
        let mut trial = excerpt(draft, faces);
        let common = overlay(&mut trial, &[[0, 1]], tolerance).map(|(parts, _)| parts[&0].iter().find_map(|&p| parts[&1].iter().find_map(|&q| same_place(&trial, [p, q], tolerance))));
        see(bodies, match common {
            Err(fault) => Err(Fault { reason: TOUCH_UNCLEAR, subject: Subject::Face(faces[0] as u32), detail: format!("{}: {}", names(draft, bodies, faces), fault.detail), ..fault }),
            Ok(common) => Ok(common.map(|(is_opposite, at)| (Contact { bodies, faces, at }, is_opposite != (one.is_outward == other.is_outward)))),
        })?;
    }
    Ok(())
}
