//! Fillets and chamfers: strips between two faces, which go on until they meet

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, Subject};
use geom_api::vector::{Vector, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Geometry, SurfacePoint};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::{Basic, Crossing, Curve, Kind, Path, Place, Surface, corner};
use virtual_topo::Deviation;

use crate::NOT_REMOVABLE;
use crate::repair::beside;
use crate::work::Work;

/// The cosine of the angle between two faces that go on into each other
const SMOOTH: f64 = 0.9998;

/// Edges in a row on a loop that lead to the same face
struct Run {
    steps: Vec<(usize, bool)>,
    face: usize,
    long: f64,
    /// The largest curvature in the middle of its edges
    bend: f64,
    /// The cosine of the angle between the outward normals on both sides
    turn: f64,
}

impl Run {
    /// Whether the faces turn by 10 to 80 degrees here, as at a chamfer
    fn is_slanted(&self) -> bool {
        self.turn > 0.17 && self.turn < 0.985
    }
}

/// A strip between two faces that don't go away, with the edges at both
struct Strip {
    face: usize,
    rails: [Run; 2],
    is_ring: bool,
}

fn surface_at(draft: &Draft, face: usize, point: Vector) -> SurfacePoint {
    let surface = &draft.faces[face].surface;
    surface.at(surface.project(point).uv)
}

/// Out of the body
fn normal(draft: &Draft, face: usize, point: Vector) -> Vector {
    let is_outward = draft.sides(face).first().is_none_or(|side| side.1);
    scale(surface_at(draft, face, point).normal, if is_outward { 1.0 } else { -1.0 })
}

/// The point of an edge at a part of its way
fn point_of(draft: &Draft, edge: usize, part: f64) -> Vector {
    let path = &draft.edges[edge].path;
    let range = path.range();
    path.at(range.low + part * (range.high - range.low)).point
}

/// The runs of a loop. None if an edge isn't between two faces
fn runs(draft: &Draft, face: usize, ring: &[(usize, bool)]) -> Option<Vec<Run>> {
    let mut runs: Vec<Run> = Vec::new();
    for &(edge, is_forward) in ring {
        let sides = draft.faces_at(edge);
        let other = match sides[..] {
            [a, b] if a == face => b,
            [a, b] if b == face => a,
            _ => return None,
        };
        let points: Vec<Vector> = (0..=8).map(|k| point_of(draft, edge, k as f64 / 8.0)).collect();
        let long = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
        let at = points[4];
        let path = &draft.edges[edge].path;
        let on = path.at((path.range().low + path.range().high) / 2.0);
        let speed = length(on.first);
        let bend = length(cross(on.first, on.second)) / (speed * speed * speed);
        let turn = dot(normal(draft, face, at), normal(draft, other, at));
        match runs.last_mut().filter(|run| run.face == other) {
            Some(run) => {
                run.steps.push((edge, is_forward));
                run.long += long;
                run.bend = run.bend.max(bend);
                run.turn = run.turn.min(turn);
            }
            None => runs.push(Run { steps: vec![(edge, is_forward)], face: other, long, bend, turn }),
        }
    }
    // The loop may start in the middle of a run.
    if runs.len() > 1 && runs[0].face == runs[runs.len() - 1].face {
        let mut last = runs.pop().expect("there are two");
        let first = &mut runs[0];
        last.steps.append(&mut first.steps);
        first.steps = last.steps;
        first.long += last.long;
        first.bend = first.bend.max(last.bend);
        first.turn = first.turn.min(last.turn);
    }
    Some(runs)
}

/// A face as a strip between two others, if it has that form. `is_going` tells which faces go away as well.
fn strip(draft: &Draft, face: usize, is_going: &dyn Fn(usize) -> bool) -> Option<Strip> {
    let loops = &draft.faces[face].loops;
    if let [one, other] = &loops[..] {
        let (mut one, mut other) = (runs(draft, face, one)?, runs(draft, face, other)?);
        let (Some(one), 0, Some(other), 0) = (one.pop(), one.len(), other.pop(), other.len()) else { return None };
        let is_free = one.face != other.face && !is_going(one.face) && !is_going(other.face);
        return is_free.then(|| Strip { face, rails: [one, other], is_ring: true });
    }
    let [ring] = &loops[..] else { return None };
    let mut runs = runs(draft, face, ring)?;
    if runs.len() != 4 {
        return None;
    }
    // Two opposite runs are the rails: those at which it goes on smoothly. If all four do, it leads to other fillets at its ends, and is most
    // bent there. If none does, those at which it is slanted, and then the longer ones.
    let rank = |k: usize| {
        let (one, other) = (&runs[k], &runs[k + 2]);
        let is_free = one.face != other.face && !is_going(one.face) && !is_going(other.face);
        let is_smooth = one.turn > SMOOTH && other.turn > SMOOTH;
        let kind = if is_smooth { 2 } else if one.is_slanted() && other.is_slanted() { 1 } else { 0 };
        is_free.then(|| (kind, if is_smooth { -one.bend - other.bend } else { one.long + other.long }))
    };
    let first = match (rank(0), rank(1)) {
        (Some(a), Some(b)) if a == b => return None,
        (Some(a), Some(b)) => if a > b { 0 } else { 1 },
        (Some(_), None) => 0,
        (None, Some(_)) => 1,
        (None, None) => return None,
    };
    let other = runs.remove(first + 2);
    let one = runs.remove(first);
    Some(Strip { face, rails: [one, other], is_ring: false })
}

/// The least radius with which a surface bends within a face, by samples
fn radius(draft: &Draft, face: usize) -> Option<[f64; 2]> {
    let shape = &draft.faces[face];
    let trace = draft.trace(&shape.loops, &shape.surface);
    let bends: Vec<f64> = virtual_topo::places(&shape.surface, &trace, 6).into_iter().filter_map(|uv| shape.surface.at(uv).bends())
        .map(|[a, b]| a.abs().max(b.abs())).collect();
    let (least, most) = bends.iter().fold((f64::INFINITY, 0.0f64), |(least, most), &bend| (least.min(bend), most.max(bend)));
    (!bends.is_empty() && least > 0.0).then(|| [1.0 / most, 1.0 / least])
}

/// Faces that hang together by their edges, each group with its numbers in order
fn groups(draft: &Draft, faces: &[usize]) -> Vec<Vec<usize>> {
    let mut left: Vec<usize> = faces.to_vec();
    let mut groups = Vec::new();
    while let Some(start) = left.pop() {
        let mut group = vec![start];
        let mut place = 0;
        while place < group.len() {
            for edge in draft.faces[group[place]].loops.iter().flatten().map(|step| step.0) {
                for other in draft.faces_at(edge) {
                    if let Some(found) = left.iter().position(|&face| face == other) {
                        left.remove(found);
                        group.push(other);
                    }
                }
            }
            place += 1;
        }
        group.sort();
        groups.push(group);
    }
    groups.sort();
    groups
}

impl Work {
    /// Takes away fillets whose radius is up to `most`, where the faces beside them can meet instead. Groups of faces that can't go come back
    /// with the reason.
    pub fn remove_fillets(&mut self, most: f64) -> Vec<(Vec<usize>, Fault)> {
        let draft = self.model().draft();
        let mut found: Vec<usize> = (0..draft.faces.len()).filter(|&face| {
            strip(&draft, face, &|_| false).is_some_and(|strip| strip.rails.iter().all(|rail| rail.turn > SMOOTH))
                && radius(&draft, face).is_some_and(|radius| radius[1] <= most * (1.0 + 1e-6))
        }).collect();
        // Corners between them
        loop {
            let more: Vec<usize> = (0..draft.faces.len()).filter(|face| !found.contains(face)).filter(|&face| {
                let [ring] = &draft.faces[face].loops[..] else { return false };
                let sides = runs(&draft, face, ring);
                sides.is_some_and(|runs| runs.len() > 2 && runs.iter().all(|run| run.turn > SMOOTH && found.contains(&run.face)))
                    && radius(&draft, face).is_some_and(|radius| radius[0] <= most * (1.0 + 1e-6))
            }).collect();
            if more.is_empty() {
                break;
            }
            found.extend(more);
        }
        let items = groups(&draft, &found);
        self.apply_each(&format!("remove fillets up to a radius of {:.3e}", most), &items, &mut |draft, faces| remove(draft, faces))
    }

    /// Takes away chamfers up to a width: flat or conical strips between two faces from which both turn away by 10 to 80 degrees.
    pub fn remove_chamfers(&mut self, wide: f64) -> Vec<(Vec<usize>, Fault)> {
        let draft = self.model().draft();
        let found: Vec<usize> = (0..draft.faces.len()).filter(|&face| {
            let is_plain = matches!(&draft.faces[face].surface, Surface::Basic(Basic { kind: Kind::Plane | Kind::Cone { .. }, .. }) | Surface::Fan(_));
            let area = self.model().area(Id::new(face)).value;
            is_plain && strip(&draft, face, &|_| false).is_some_and(|strip| {
                strip.rails.iter().all(Run::is_slanted) && 2.0 * area <= wide * strip.rails.iter().map(|rail| rail.long).sum::<f64>() * (1.0 + 1e-6)
            })
        }).collect();
        let items = groups(&draft, &found);
        self.apply_each(&format!("remove chamfers up to {:.3e} wide", wide), &items, &mut |draft, faces| remove(draft, faces))
    }

    /// Takes away the faces in the list, which are strips between two others, or lie between such strips.
    pub fn remove_strips(&mut self, faces: &[usize]) -> Result<Deviation, Fault> {
        let mut faces = faces.to_vec();
        faces.sort();
        faces.dedup();
        self.apply("remove strips", &mut |draft| remove(draft, &faces)).map(|change| change.deviation)
    }
}

/// Which vertices become one: the numbers of all, each leading to another one of its group or to itself
struct Together(BTreeMap<usize, usize>);

impl Together {
    fn first(&self, vertex: usize) -> usize {
        let mut at = vertex;
        while self.0[&at] != at {
            at = self.0[&at];
        }
        at
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.first(one), self.first(other));
        self.0.insert(one.max(other), one.min(other));
    }
}

/// The parameter at which the plane across a curve passes a point, near another parameter. The way there along the curve is about as long as
/// the straight one, and so never goes around a circle.
fn across(curve: &Curve, near: f64, point: Vector) -> Option<f64> {
    let mut t = near;
    let start = curve.at(near).point;
    let far = 2.0 * distance(start, point);
    for _ in 0..60 {
        let at = curve.at(t);
        let gap = sub(at.point, point);
        let slope = dot(at.first, at.first) + dot(gap, at.second);
        if !(slope > 0.0) {
            return None;
        }
        let step = dot(gap, at.first) / slope;
        if step.abs() * length(at.first) > far {
            return None;
        }
        t -= step;
        if step.abs() <= 1e-15 * (1.0 + t.abs()) {
            break;
        }
    }
    let is_near = (1..=8).all(|k| distance(curve.at(near + (t - near) * k as f64 / 8.0).point, start) <= far);
    is_near.then_some(t)
}

fn remove(draft: &mut Draft, faces: &[usize]) -> Result<Deviation, Fault> {
    let is_going = |face: usize| faces.contains(&face);
    let start = faces.first().copied().unwrap_or(0);
    let (name, place) = (draft.faces[start].name.clone(), beside(draft, start));
    let no = |why: String| Fault::new(NOT_REMOVABLE, Subject::Face(start as u32), format!("{}: {}", name, why)).at(place);
    let mut strips = Vec::new();
    // Edges that go away: those at a rail, with the strip, which rail it is, and how the strip runs along it, and those that bring vertices
    // together
    let mut rails: BTreeMap<usize, (usize, usize, bool)> = BTreeMap::new();
    let mut crosses: Vec<usize> = Vec::new();
    for &face in faces {
        let all: Vec<usize> = draft.faces[face].loops.iter().flatten().map(|step| step.0).collect();
        if draft.sides(face).len() != 1 {
            return Err(no(format!("{} is between two bodies", draft.faces[face].name)));
        }
        match strip(draft, face, &is_going) {
            Some(strip) => {
                for (side, rail) in strip.rails.iter().enumerate() {
                    rail.steps.iter().for_each(|step| {
                        rails.insert(step.0, (strips.len(), side, step.1));
                    });
                }
                crosses.extend(all.iter().filter(|edge| !strip.rails.iter().any(|rail| rail.steps.iter().any(|step| step.0 == **edge))));
                strips.push(strip);
            }
            None => {
                // It lies between strips, and leads nowhere else.
                let is_between = all.iter().all(|&edge| draft.faces_at(edge).iter().all(|&face| is_going(face)));
                if !is_between {
                    return Err(no(format!("{} isn't a strip between two faces", draft.faces[face].name)));
                }
                crosses.extend(all);
            }
        }
    }

    // Vertices at one end of the strips become one.
    let gone: Vec<usize> = rails.keys().copied().chain(crosses.iter().copied()).collect();
    let mut together = Together(gone.iter().flat_map(|&edge| draft.edges[edge].ends).map(|end| (end, end)).collect());
    for &edge in &crosses {
        let ends = draft.edges[edge].ends;
        together.join(ends[0], ends[1]);
    }
    let is_ring_vertex = |vertex: usize| {
        strips.iter().filter(|strip| strip.is_ring).flat_map(|strip| &strip.rails).flat_map(|rail| &rail.steps).any(|step| draft.edges[step.0].ends.contains(&vertex))
    };
    // The faces that stay at each of these ends, and the edges that stay there, with the end that moves
    let mut ends: BTreeMap<usize, (Vec<usize>, Vec<(usize, usize)>, Vec<Vector>)> = BTreeMap::new();
    for &vertex in together.0.keys() {
        if is_ring_vertex(vertex) {
            let is_needed = (0..draft.edges.len()).any(|edge| {
                !rails.contains_key(&edge) && draft.edges[edge].ends.contains(&vertex) && !draft.faces_at(edge).is_empty()
            });
            if is_needed {
                return Err(no(format!("an edge ends at a closed rail, at {}", draft.vertices[vertex].name)));
            }
            continue;
        }
        let entry = ends.entry(together.first(vertex)).or_default();
        entry.2.push(draft.vertices[vertex].point);
        for edge in (0..draft.edges.len()).filter(|&edge| draft.edges[edge].ends.contains(&vertex)) {
            let sides: Vec<usize> = draft.faces_at(edge).into_iter().filter(|&face| !is_going(face)).collect();
            for &face in &sides {
                if !entry.0.contains(&face) {
                    entry.0.push(face);
                }
            }
            if !gone.contains(&edge) && !sides.is_empty() {
                entry.1.push((edge, if draft.edges[edge].ends[0] == vertex { 0 } else { 1 }));
            }
        }
    }

    // Where the faces that stay meet at each end
    let mut points: BTreeMap<usize, Vector> = BTreeMap::new();
    for (&end, (around, kept, from)) in &ends {
        let middle = scale(from.iter().fold([0.0; 3], |sum, point| [0, 1, 2].map(|k| sum[k] + point[k])), 1.0 / from.len() as f64);
        let wide = from.iter().map(|&point| distance(point, middle)).fold(0.0, f64::max);
        let surfaces: Vec<&Surface> = around.iter().map(|&face| &draft.faces[face].surface).collect();
        let near = (10.0 * draft.uncertainty).max(1e-7 * wide);
        let fits = |point: &Vector| surfaces.iter().all(|surface| surface.project(*point).distance <= near);
        let mut found = None;
        for i in 0..surfaces.len() {
            for j in i + 1..surfaces.len() {
                for k in j + 1..surfaces.len() {
                    found = found.or_else(|| corner([surfaces[i], surfaces[j], surfaces[k]], middle, 20.0 * wide).filter(fits));
                }
            }
        }
        // Two of them may go on into each other. Then the edge between them leads to the place.
        for &(edge, side) in kept {
            let range = draft.edges[edge].path.range();
            let near = if side == 0 { range.low } else { range.high };
            for surface in &surfaces {
                let meets = |found: &mut Option<Vector>| {
                    *found = found.or_else(|| geom_shape::meets(draft.edges[edge].path.curve(), surface, near, 20.0 * wide).map(|on| on.1).filter(fits));
                };
                meets(&mut found);
            }
        }
        // One strip follows another between the same two faces, so any place will do.
        if let (&[one, other], true, None) = (&surfaces[..], kept.is_empty(), found) {
            let step = strips.iter().flat_map(|strip| &strip.rails[0].steps).find(|step| {
                draft.edges[step.0].ends.iter().any(|&vertex| together.0.contains_key(&vertex) && together.first(vertex) == end)
            });
            let plane = step.and_then(|step| {
                let on = draft.edges[step.0].path.project(middle);
                let way = unit(draft.edges[step.0].path.at(on.t).first)?;
                let place = Place::along(on.point, way, [1.0, 0.0, 0.0]).or_else(|| Place::along(on.point, way, [0.0, 1.0, 0.0]))?;
                Some(Surface::Basic(Basic { place, kind: Kind::Plane }))
            });
            found = plane.and_then(|plane| corner([one, other, &plane], middle, 20.0 * wide)).filter(fits);
        }
        let Some(point) = found else {
            let names: Vec<&str> = around.iter().map(|&face| draft.faces[face].name.as_str()).collect();
            return Err(no(format!("the faces around its end don't meet in one point: {}", names.join(", "))).at(middle));
        };
        points.insert(end, point);
    }

    // The new edges
    let mut worst = Deviation::default();
    let mut new = Vec::new();
    for strip in &strips {
        let [one, other] = &strip.rails;
        let parts: Vec<(&Path, bool)> = one.steps.iter().map(|&(edge, is_forward)| (&draft.edges[edge].path, is_forward)).collect();
        let guide = Path::joined(&parts, strip.is_ring);
        let range = guide.range();
        let first = one.steps[0];
        let last = one.steps[one.steps.len() - 1];
        let vertices = [draft.edges[first.0].ends[if first.1 { 0 } else { 1 }], draft.edges[last.0].ends[if last.1 { 1 } else { 0 }]];
        let mut stretch = [range.low, range.high];
        let surfaces = [one, other].map(|rail| draft.faces[rail.face].surface.clone());
        let mut ends = vertices;
        if !strip.is_ring {
            ends = vertices.map(|vertex| together.first(vertex));
            for side in 0..2 {
                let t = across(guide.curve(), stretch[side], points[&ends[side]]);
                stretch[side] = t.ok_or_else(|| no(format!("{} has no end beside its new edge", draft.faces[strip.face].name)))?;
            }
        }
        if !(stretch[1] > stretch[0]) {
            return Err(no(format!("nothing is left of the edge in place of {}", draft.faces[strip.face].name)));
        }
        let is_flat = surfaces.iter().all(|surface| matches!(surface, Surface::Basic(Basic { kind: Kind::Plane, .. })));
        let path = if is_flat && !strip.is_ring {
            let [start, end] = ends.map(|end| points[&end]);
            Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false)
        } else {
            let crossing = Crossing { surfaces, guide: guide.curve().clone(), range: stretch };
            if !crossing.holds((10.0 * draft.uncertainty).max(1e-9 * one.long)) {
                let names = [one, other].map(|rail| draft.faces[rail.face].name.as_str());
                return Err(no(format!("{} and {} don't meet all along it", names[0], names[1])));
            }
            Path::new(Curve::Crossing(Box::new(crossing)), stretch, strip.is_ring)
        };
        let range = path.range();
        for k in 0..=8 {
            let at = path.at(range.low + (range.high - range.low) * k as f64 / 8.0).point;
            worst = worst.or(Deviation { distance: draft.faces[strip.face].surface.project(at).distance, at });
        }
        new.push((path, ends));
    }
    let first = draft.edges.len();
    for (strip, (path, ends)) in strips.iter().zip(new) {
        let name = format!("in place of {}", draft.faces[strip.face].name);
        let ends = if strip.is_ring {
            let point = path.at(path.range().low).point;
            draft.vertices.push(DraftVertex { name: format!("on {}", name), point, from: Vec::new() });
            [draft.vertices.len() - 1; 2]
        } else {
            ends
        };
        draft.edges.push(DraftEdge { name, ends, path, off: 0.0, from: Vec::new(), length: None });
    }

    // Edges that stay go on to the new vertices.
    for (&end, (around, kept, _)) in &ends {
        let point = points[&end];
        for &(edge, side) in kept {
            let path = &draft.edges[edge].path;
            let mut range = [path.range().low, path.range().high];
            let old = path.at(range[side]).point;
            let near = (10.0 * draft.uncertainty).max(1e-7 * distance(old, point));
            let t = across(path.curve(), range[side], point).filter(|&t| distance(path.curve().at(t).point, point) <= near);
            let longer = match t {
                Some(t) => {
                    range[side] = t;
                    if !(range[1] > range[0]) {
                        return Err(no(format!("nothing would be left of {}", draft.edges[edge].name)));
                    }
                    Path::new(path.curve().clone(), range, false)
                }
                None => {
                    // Its curve doesn't go on, but the faces beside it do.
                    let sides: Vec<usize> = draft.faces_at(edge).into_iter().filter(|face| around.contains(face)).collect();
                    let &[one, other] = &sides[..] else { return Err(no(format!("{} can't go on", draft.edges[edge].name))) };
                    let surfaces = [one, other].map(|face| draft.faces[face].surface.clone());
                    let guide = Curve::Line { start: old, direction: sub(point, old) };
                    let crossing = Crossing { surfaces, guide, range: [0.0, 1.0] };
                    if !crossing.holds(near) {
                        return Err(no(format!("{} can't go on", draft.edges[edge].name)));
                    }
                    let more = Path::new(Curve::Crossing(Box::new(crossing)), [0.0, 1.0], false);
                    if side == 1 { Path::joined(&[(path, true), (&more, true)], false) } else { Path::joined(&[(&more, false), (path, true)], false) }
                }
            };
            draft.edges[edge].path = longer;
            draft.edges[edge].ends[side] = end;
            draft.edge_changed(edge);
        }
        let vertex = &mut draft.vertices[end];
        vertex.point = point;
    }
    for (&vertex, _) in &together.0 {
        let first = together.first(vertex);
        if first != vertex {
            let from = std::mem::take(&mut draft.vertices[vertex].from);
            draft.vertices[first].from.extend(from);
        }
    }

    // The loops of the faces that stay
    for face in 0..draft.faces.len() {
        let is_touched = !is_going(face) && draft.faces[face].loops.iter().flatten().any(|step| gone.contains(&step.0));
        if !is_touched {
            continue;
        }
        let shape = &mut draft.faces[face];
        shape.known = None;
        for ring in &mut shape.loops {
            let mut steps: Vec<(usize, bool)> = Vec::new();
            for &(edge, is_forward) in ring.iter() {
                match rails.get(&edge) {
                    // The new edge runs along the first rail as the strip's loop does, and against that along the second one.
                    Some(&(strip, side, by_strip)) => {
                        let step = (first + strip, (side == 0) == (is_forward == by_strip));
                        if !steps.contains(&step) {
                            steps.push(step);
                        }
                    }
                    None if crosses.contains(&edge) => {}
                    None => steps.push((edge, is_forward)),
                }
            }
            *ring = steps;
        }
    }
    for &face in faces {
        draft.remove_face(face);
        draft.faces[face].loops.clear();
        draft.faces[face].inner.clear();
    }
    Ok(worst)
}
