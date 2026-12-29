//! Faces

use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::Range;
use geom_api::vector::{Vector, distance, dot, length};
use geom_model::{Draft, DraftEdge, DraftFace, Trace, is_tip, turn_around};
use geom_shape::{Curve, Path, Straight, Surface};

use crate::{Deviation, NOT_JOINABLE};

fn no(draft: &Draft, face: usize, why: String) -> Fault {
    let name = &draft.faces[face].name;
    let start = draft.faces[face].loops.first().and_then(|ring| ring.first()).map(|&(edge, _)| {
        let path = &draft.edges[edge].path;
        path.point(path.range().low)
    });
    let fault = Fault::new(NOT_JOINABLE, Subject::Face(face as u32), format!("{}: {}", name, why));
    match start {
        Some(start) => fault.at(start),
        None => fault,
    }
}

/// The least and the greatest values of u and v on a face
pub(crate) fn extent(surface: &Surface, trace: &Trace) -> [[f64; 2]; 2] {
    let ranges = surface.range();
    let extent = trace.extent(ranges);
    [0, 1].map(|k| {
        let Range { low, high, period } = ranges[k];
        let [from, to] = extent[k];
        // A loop that is a hole in what goes all around says nothing about it either: a ball on a neck has both of its poles, and a face on a torus may have a single small hole.
        if let Some(period) = period.filter(|period| to >= from && to - from < (1.0 - 1e-6) * period) {
            let mut beyond = extent.map(|[from, to]| 0.5 * (from + to));
            beyond[k] += 0.5 * period;
            if trace.contains(surface, beyond) {
                return [low, high];
            }
        }
        // Loops may run past the ends of a period.
        let [least, greatest] = if period.is_some() { [f64::NEG_INFINITY, f64::INFINITY] } else { [low, high] };
        let is_known = from.is_finite() && to >= from;
        // A loop around a dome says nothing about how far the dome goes on, which is up to its pole.
        let has_end = |end: f64| {
            let beside = [ranges[0].low + 0.1, end + 1e-6 * ((from + to) / 2.0 - end)];
            end.is_finite() && k == 1 && is_tip_or_pole(surface, end) && (!is_known || trace.contains(surface, beside))
        };
        [
            if is_known && !has_end(low) { from.max(least) } else { low },
            if is_known && !has_end(high) { to.min(greatest) } else { high },
        ]
    })
}

/// Parameters of a face on a grid, within its loops
pub fn places(surface: &Surface, trace: &Trace, count: usize) -> Vec<[f64; 2]> {
    let ends = extent(surface, trace);
    if !ends.iter().flatten().all(|end| end.is_finite()) {
        return Vec::new();
    }
    let at = |k: usize, i: usize| ends[k][0] + (ends[k][1] - ends[k][0]) * (i as f64 + 0.5) / count as f64;
    let all = (0..count).flat_map(|i| (0..count).map(move |j| [at(0, i), at(1, j)]));
    all.filter(|&uv| trace.contains(surface, uv)).collect()
}

/// Whether the surface shrinks to a point at an end of v
pub fn is_tip_or_pole(surface: &Surface, v: f64) -> bool {
    let u = surface.range()[0];
    let Some(period) = u.period else { return false };
    let at = surface.at([u.low, v]);
    length(at.du) * period < 1e-6 * (length(at.dv) + length(at.du) * period) || is_tip(surface, at.point)
}

/// How far a face is from another surface: its edges and places within it. If that is more than `most`, it is only somewhere where that is so.
fn away(draft: &Draft, face: &DraftFace, surface: &Surface, most: f64) -> Deviation {
    // Mostly the middles of the edges tell, and following the edges on the surface takes much longer.
    let mut worst = Deviation::default();
    for &(edge, _) in face.loops.iter().flatten() {
        let path = &draft.edges[edge].path;
        let point = path.point((path.range().low + path.range().high) / 2.0);
        worst = worst.or(Deviation { distance: surface.project(point).distance, at: point });
        if worst.distance > most {
            return worst;
        }
    }
    let on_edges = draft.trace(&face.loops, surface);
    worst = worst.or(Deviation { distance: on_edges.off, at: on_edges.off_at });
    if worst.distance > most {
        return worst;
    }
    let trace = draft.trace(&face.loops, &face.surface);
    for uv in places(&face.surface, &trace, 12) {
        let point = face.surface.at(uv).point;
        worst = worst.or(Deviation { distance: surface.project(point).distance, at: point });
    }
    worst
}

/// How two faces become one
#[derive(Clone, Debug)]
pub struct FaceMerge {
    /// The face whose surface stays, and the other one
    pub kept: usize,
    pub gone: usize,
    /// Whether their normals look the opposite way
    is_turned: bool,
    shared: Vec<usize>,
    /// How far the other one is from the surface that stays
    pub deviation: Deviation,
}

/// Looks whether two faces that meet at an edge can become one: one's surface is the other's as well, up to `tolerance`.
pub fn plan_face_merge(draft: &Draft, one: usize, other: usize, tolerance: f64) -> Result<FaceMerge, Fault> {
    if one == other {
        return Err(no(draft, one, String::from("it can't be merged with itself")));
    }
    let shared: Vec<usize> = draft.faces[one].loops.iter().flatten().map(|step| step.0)
        .filter(|&edge| draft.faces[other].loops.iter().flatten().any(|step| step.0 == edge)).collect();
    if shared.is_empty() {
        return Err(no(draft, one, format!("it has no edge in common with {}", draft.faces[other].name)));
    }
    let [sides, others] = [one, other].map(|face| {
        let mut sides = draft.sides(face);
        sides.sort();
        sides
    });
    let turned: Vec<(usize, bool)> = {
        let mut turned: Vec<(usize, bool)> = others.iter().map(|&(body, is_outward)| (body, !is_outward)).collect();
        turned.sort();
        turned
    };
    let is_turned = if sides == others { false } else if sides == turned { true } else {
        return Err(no(draft, one, format!("it isn't between the same bodies as {}", draft.faces[other].name)));
    };
    // The normals beside a common edge
    let looks = |place: usize, face: usize| {
        let path = &draft.edges[place].path;
        let range = path.range();
        let surface = &draft.faces[face].surface;
        surface.at(surface.project(path.point((range.low + range.high) / 2.0)).uv).normal
    };
    // Mostly the faces meet at an angle, and that takes no measuring.
    if shared.iter().any(|&edge| dot(looks(edge, one), looks(edge, other)).abs() < 0.5) {
        return Err(no(draft, one, format!("{} is on another surface", draft.faces[other].name)));
    }
    let areas = [one, other].map(|face| draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value));
    let order = if areas[1] > areas[0] { [(other, one), (one, other)] } else { [(one, other), (other, one)] };
    let tried = order.map(|(kept, gone)| (kept, gone, away(draft, &draft.faces[gone], &draft.faces[kept].surface, tolerance)));
    let Some(&(kept, gone, deviation)) = tried.iter().find(|(_, _, deviation)| deviation.distance <= tolerance) else {
        let least = if tried[0].2.distance <= tried[1].2.distance { tried[0].2 } else { tried[1].2 };
        let why = format!("{} is {:.3e} from its surface, and {:.3e} is allowed", draft.faces[other].name, least.distance, tolerance);
        return Err(no(draft, one, why).at(least.at));
    };
    // Where the surfaces are the same, they have to look the same way too. A part that folds back lies on the surface as well.
    if shared.iter().any(|&edge| (dot(looks(edge, kept), looks(edge, gone)) < 0.0) != is_turned) {
        return Err(no(draft, one, format!("{} folds back over it", draft.faces[other].name)));
    }
    Ok(FaceMerge { kept, gone, is_turned, shared, deviation })
}

/// Makes one face of two, as `plan_face_merge` says. The larger one's surface stays. Comes back with the face's number in the draft, and how
/// far it now is from what it was.
pub fn merge_faces(draft: &mut Draft, one: usize, other: usize, tolerance: f64) -> Result<(usize, Deviation), Fault> {
    let FaceMerge { kept, gone, is_turned, shared, deviation } = plan_face_merge(draft, one, other, tolerance)?;
    let mut taken = draft.faces[gone].clone();
    if is_turned {
        taken.loops.iter_mut().for_each(|ring| turn_around(ring));
    }
    let face = &mut draft.faces[kept];
    face.known = None;
    face.loops.append(&mut taken.loops);
    face.inner.append(&mut taken.inner);
    face.from.append(&mut taken.from);
    draft.remove_face(gone);
    draft.faces[gone].loops.clear();
    draft.faces[gone].inner.clear();
    for edge in shared {
        draft.take_out(kept, edge);
    }
    Ok((kept, deviation))
}

/// Where a loop passes a vertex, in the parameters of the surface. None if no loop does, or more than one.
fn passes(draft: &Draft, face: usize, trace: &Trace, vertex: usize) -> Option<(usize, usize, [f64; 2])> {
    let mut found = Vec::new();
    for (number, ring) in draft.faces[face].loops.iter().enumerate() {
        let mut stretches = trace.loops[number].iter().filter(|stretch| stretch.edge.is_some());
        for (place, &(edge, is_forward)) in ring.iter().enumerate() {
            let stretch = stretches.next()?;
            if draft.edges[edge].ends[if is_forward { 0 } else { 1 }] == vertex {
                found.push((number, place, stretch.samples[0].1));
            }
        }
    }
    if let [one] = found[..] { Some(one) } else { None }
}

/// Cuts a face along the line between two vertices on its loops that is straight in the parameters of its surface. If both are on one loop,
/// two faces come of it, and the new one's number comes back with that of the edge. If not, both sides of the new edge are the same face,
/// and the next cut may part it. Of the ways around a surface that closes, `turns` picks one: 0 is the shortest.
pub fn split_face(draft: &mut Draft, face: usize, from: usize, to: usize, turns: i32) -> Result<(usize, Option<usize>), Fault> {
    let surface = draft.faces[face].surface.clone();
    let trace = draft.trace(&draft.faces[face].loops, &surface);
    let ranges = surface.range();
    let mut ends = Vec::new();
    for vertex in [from, to] {
        let Some(end) = passes(draft, face, &trace, vertex) else {
            let why = format!("{} isn't on its loops, or more than once", draft.vertices[vertex].name);
            return Err(no(draft, face, why).at(draft.vertices[vertex].point));
        };
        ends.push(end);
    }
    if from == to {
        return Err(Fault::new(NOT_SUPPORTED, Subject::Face(face as u32), String::from("a cut that comes back to its start")));
    }
    let [(ring, start, a), (other, end, b)] = [ends[0], ends[1]];
    // The copy of the end that is nearest, and then as many turns on as asked for
    let b = [0, 1].map(|k| {
        let near = ranges[k].period.map_or(b[k], |period| b[k] + ((a[k] - b[k]) / period).round() * period);
        near + if k == 0 { ranges[0].period.unwrap_or(0.0) * turns as f64 } else { 0.0 }
    });
    let straight = Straight { surface: surface.clone(), from: a, to: b };
    // The line has to be inside of the face, away from all edges.
    let size = distance(draft.vertices[from].point, draft.vertices[to].point);
    for k in 1..64 {
        let uv = straight.uv(k as f64 / 64.0);
        let point = surface.at(uv).point;
        let is_free = draft.faces[face].loops.iter().flatten().all(|&(edge, _)| {
            draft.edges[edge].path.project(point).distance > 1e-6 * size
        });
        if !(is_free && trace.contains(&surface, uv)) {
            return Err(no(draft, face, String::from("the straight way between these vertices leaves it, or touches an edge")).at(point));
        }
    }
    let name = format!("cut of {}", draft.faces[face].name);
    let path = Path::new(Curve::Straight(Box::new(straight)), [0.0, 1.0], false);
    let off = [0.0, 1.0].iter().zip([from, to]).map(|(&t, vertex)| distance(path.point(t), draft.vertices[vertex].point)).fold(0.0, f64::max);
    let edge = draft.edges.len();
    draft.edges.push(DraftEdge { name, ends: [from, to], path, off, from: Vec::new(), length: None });
    draft.faces[face].known = None;
    let loops = &mut draft.faces[face].loops;
    if ring != other {
        // Along one loop to the cut, across, around the other one, and back
        let far = loops[other].clone();
        let own = &mut loops[ring];
        let mut whole = own[start..].to_vec();
        whole.extend_from_slice(&own[..start]);
        whole.push((edge, true));
        whole.extend_from_slice(&far[end..]);
        whole.extend_from_slice(&far[..end]);
        whole.push((edge, false));
        *own = whole;
        loops.remove(other);
        return Ok((edge, None));
    }
    let own = loops[ring].clone();
    let between = |start: usize, end: usize| {
        let mut part = Vec::new();
        let mut place = start;
        while place != end {
            part.push(own[place]);
            place = (place + 1) % own.len();
        }
        part
    };
    // From the start along the cut and on along the loop to the start, and the rest with the cut the other way
    let mut one = vec![(edge, true)];
    one.extend(between(end, start));
    let mut two = vec![(edge, false)];
    two.extend(between(start, end));
    let others: Vec<Vec<(usize, bool)>> = loops.iter().enumerate().filter(|(number, _)| *number != ring).map(|(_, ring)| ring.clone()).collect();
    let inner = std::mem::take(&mut draft.faces[face].inner);
    let bound = draft.trace(std::slice::from_ref(&one), &surface);
    let is_in_one = |point: Vector| bound.contains(&surface, surface.project(point).uv);
    let mut parts = [vec![one], vec![two]];
    for ring in others {
        let path = &draft.edges[ring[0].0].path;
        let range = path.range();
        let part = if is_in_one(path.point((range.low + range.high) / 2.0)) { 0 } else { 1 };
        parts[part].push(ring);
    }
    let (inner_one, inner_two): (Vec<usize>, Vec<usize>) = inner.into_iter().partition(|&vertex| is_in_one(draft.vertices[vertex].point));
    let [one, two] = parts;
    let mut second = draft.faces[face].clone();
    second.name = format!("{}+", second.name);
    second.loops = two;
    second.inner = inner_two;
    draft.faces[face].loops = one;
    draft.faces[face].inner = inner_one;
    let new = draft.faces.len();
    draft.faces.push(second);
    for shell in draft.bodies.iter_mut().flat_map(|body| &mut body.shells) {
        let sides: Vec<(usize, bool)> = shell.iter().filter(|side| side.0 == face).map(|side| (new, side.1)).collect();
        shell.extend(sides);
    }
    Ok((edge, Some(new)))
}
