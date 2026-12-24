//! New faces, and the pieces on both sides of them

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::vector::{Vector, cross, distance, dot, scale, sub, unit};
use geom_model::{Draft, DraftBody, DraftEdge, DraftFace, DraftVertex};
use geom_shape::Surface;
use virtual_topo::{Region, Ring, cells, split_edge, split_ring};

use crate::lines::{Cutter, Line, Meeting, On, middle};
use crate::{CUT_UNCLEAR, Cut, NOT_PARTED, NOTHING_TO_CUT};

/// Adds vertices and edges for some lines, and cuts the edges at their ends. Gives the edge of each line.
fn draw(draft: &mut Draft, meeting: &Meeting, lines: &[usize], rings: &BTreeSet<usize>, names: &str) -> Result<BTreeMap<usize, usize>, Fault> {
    let ends: BTreeSet<usize> = lines.iter().filter_map(|&line| meeting.lines[line].ends).flatten().collect();
    let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
    let mut on_edges: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &spot in &ends {
        match meeting.spots[spot].on {
            On::Vertex(vertex) => {
                vertices.insert(spot, vertex);
            }
            On::Edge(edge) => on_edges.entry(edge).or_default().push(spot),
            On::Face(_) => {
                vertices.insert(spot, draft.vertices.len());
                draft.vertices.push(DraftVertex { name: format!("{} at a pole", names), point: meeting.spots[spot].at, from: Vec::new() });
            }
        }
    }
    for (edge, mut spots) in on_edges {
        if rings.contains(&edge) {
            let first = spots.remove(0);
            let t = draft.edges[edge].path.project(meeting.spots[first].at).t;
            vertices.insert(first, split_ring(draft, edge, t, None)?);
        }
        // From the end to the start, so that what is left keeps its number
        let place = |draft: &Draft, spot: usize| draft.edges[edge].path.project(meeting.spots[spot].at).t;
        let mut places: Vec<(f64, usize)> = spots.iter().map(|&spot| (place(draft, spot), spot)).collect();
        places.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, spot) in places {
            let t = place(draft, spot);
            vertices.insert(spot, split_edge(draft, edge, t, None)?.1);
        }
    }
    let mut edges = BTreeMap::new();
    for &number in lines {
        let Line { face, ends, path } = &meeting.lines[number];
        let ends = match ends {
            Some(ends) => ends.map(|end| vertices[&end]),
            None => {
                draft.vertices.push(DraftVertex { name: format!("on {}", names), point: path.at(path.range().low).point, from: Vec::new() });
                [draft.vertices.len() - 1; 2]
            }
        };
        let off = [(path.range().low, ends[0]), (path.range().high, ends[1])].map(|(t, end)| distance(path.at(t).point, draft.vertices[end].point));
        let name = format!("{} on {}", names, draft.faces[*face].name);
        edges.insert(number, draft.edges.len());
        draft.edges.push(DraftEdge { name, ends, path: path.clone(), off: off[0].max(off[1]), from: Vec::new(), length: None });
    }
    Ok(edges)
}

impl Cutter<'_> {
    /// Whether the material is on the left of an edge or a line, as one goes along it on the cutting surface. None if that isn't clear
    fn has_material(&self, meeting: &Meeting, line: Option<usize>, edge: usize, is_forward: bool) -> Option<bool> {
        let path = line.map_or_else(|| &self.draft.edges[edge].path, |line| &meeting.lines[line].path);
        let on = path.at(middle(path));
        let normal = unit(self.surface.at(self.surface.project(on.point).uv).normal)?;
        let along = unit(if is_forward { on.first } else { scale(on.first, -1.0) })?;
        let left = cross(normal, along);
        if let Some(line) = line {
            let &(face, is_out) = self.sides.iter().find(|side| side.0 == meeting.lines[line].face)?;
            let surface = &self.draft.faces[face].surface;
            let out = dot(unit(surface.at(surface.project(on.point).uv).normal)?, left);
            return (out.abs() > 1e-3).then_some((out > 0.0) != is_out);
        }
        // The angle from one face through the material to the other one, around the edge
        let mut faces = Vec::new();
        for &(face, is_out) in &self.sides {
            for &step in self.draft.faces[face].loops.iter().flatten().filter(|step| step.0 == edge) {
                faces.push((self.beside(face, step, middle(path))?, is_out));
            }
        }
        let [((n, a), is_out), ((_, b), _)] = faces[..] else { return None };
        let into = scale(n, if is_out { -1.0 } else { 1.0 });
        let angle = |way: Vector| {
            let angle = dot(way, into).atan2(dot(way, a));
            if angle < -1e-3 { angle + std::f64::consts::TAU } else { angle }
        };
        let (wide, at) = (angle(b), angle(left));
        // Next to a face it is that face itself.
        Some(at > 1e-3 && at < wide - 1e-3)
    }
}

/// The parts of the cutting surface that become faces, each by its rings of lines and edges. Lines count from `first`.
fn new_faces(cutter: &Cutter, meeting: &Meeting, cut: &Cut) -> Result<(Surface, Vec<Vec<Vec<(Option<usize>, usize, bool)>>>), Fault> {
    let rings: BTreeSet<usize> = cutter.edges().into_iter().filter(|&edge| cutter.is_ring(edge)).collect();
    let mut all = cutter.draft.clone();
    let every: Vec<usize> = (0..meeting.lines.len()).collect();
    let edges = draw(&mut all, meeting, &every, &rings, "cut")?;
    let line_of: BTreeMap<usize, usize> = edges.iter().map(|(&line, &edge)| (edge, line)).collect();
    let used: Vec<usize> = meeting.within.iter().copied().chain(edges.values().copied()).collect();
    let (surface, parts) = cells(&all, &cut.surface, &used, CUT_UNCLEAR, "the lines where the surface meets the solid")?;
    let mut found = Vec::new();
    for rings in parts {
        let is_wanted = |edge: usize| cut.edges.contains(&edge) || all.edges[edge].ends.iter().any(|end| cut.vertices.contains(end));
        let is_there = cut.towards.is_empty() || rings.iter().flatten().any(|step| cut.towards.contains(&step.0));
        if !cut.is_everywhere() && !(is_there && rings.iter().flatten().any(|step| is_wanted(step.0))) {
            continue;
        }
        let mut sides = [0, 0];
        let mut at = None;
        for &(edge, is_forward) in rings.iter().flatten() {
            let path = &all.edges[edge].path;
            let place = path.at(middle(path)).point;
            match cutter.has_material(meeting, line_of.get(&edge).copied(), edge, is_forward) {
                Some(true) => sides[1] += 1,
                Some(false) => {
                    sides[0] += 1;
                    at = Some(place);
                }
                None => return Err(cutter.fault(Subject::Request, String::from("the surface only touches the solid along an edge here"), place)),
            }
        }
        match (sides, at) {
            ([0, 0], _) | ([_, 0], _) => {}
            ([0, _], _) => {
                let known = |(edge, is_forward): (usize, bool)| (line_of.get(&edge).copied(), edge, is_forward);
                found.push(rings.into_iter().map(|ring| ring.into_iter().map(known).collect()).collect());
            }
            (_, at) => {
                let detail = String::from("a part of the surface has material only on some of its sides, so a line on the solid is missing");
                return Err(cutter.fault(Subject::Request, detail, at.unwrap_or([0.0; 3])));
            }
        }
    }
    Ok((surface, found))
}

/// Divides a face along new edges in it, and gives all its parts.
fn divide(draft: &mut Draft, face: usize, new: &[usize]) -> Result<Vec<usize>, Fault> {
    let own = draft.faces[face].clone();
    let mut lines: Vec<usize> = own.loops.iter().flatten().map(|step| step.0).collect();
    lines.sort();
    lines.dedup();
    lines.extend_from_slice(new);
    let steps: BTreeSet<(usize, bool)> = own.loops.iter().flatten().copied().collect();
    let what = format!("the lines on {}", own.name);
    let (surface, parts) = cells(draft, &own.surface, &lines, CUT_UNCLEAR, &what)?;
    // Whatever has an old edge on the wrong side is outside of the face.
    let is_in = |rings: &Vec<Ring>| rings.iter().flatten().all(|step| new.contains(&step.0) || steps.contains(step));
    let mut parts: Vec<Vec<Ring>> = parts.into_iter().filter(is_in).collect();
    let count = parts.iter().flatten().flatten().filter(|step| !new.contains(&step.0)).count();
    if parts.is_empty() || count != own.loops.iter().map(|ring| ring.len()).sum::<usize>() {
        let at = draft.edges[new[0]].path.at(draft.edges[new[0]].path.range().low).point;
        return Err(Fault::new(CUT_UNCLEAR, Subject::Face(face as u32), format!("{} don't divide it into parts", what)).at(at));
    }
    // The first part stays where the face was.
    let mut inner = own.inner.clone();
    let mut faces = Vec::new();
    for (k, loops) in parts.drain(..).enumerate() {
        let region = Region::new(draft, &surface, &loops);
        let is_mine = |vertex: &usize| region.has(surface.project(draft.vertices[*vertex].point).uv);
        let (mine, others): (Vec<usize>, Vec<usize>) = inner.into_iter().partition(is_mine);
        inner = others;
        let name = if k == 0 { own.name.clone() } else { format!("{}+{}", own.name, k) };
        // A ball may have its poles elsewhere now, away from its edges.
        let part = DraftFace { name, surface: surface.clone(), loops, inner: mine, known: None, ..own.clone() };
        if k == 0 {
            draft.faces[face] = part;
            faces.push(face);
        } else {
            faces.push(draft.faces.len());
            draft.faces.push(part);
        }
    }
    // Vertices within the face at which new edges end are on its loops now.
    let ends: Vec<usize> = new.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
    faces.iter().for_each(|&part| draft.faces[part].inner.retain(|vertex| !ends.contains(vertex)));
    for shell in draft.bodies.iter_mut().flat_map(|body| &mut body.shells) {
        *shell = shell.iter().flat_map(|&(at, is_out)| if at == face { faces.iter().map(|&part| (part, is_out)).collect() } else { vec![(at, is_out)] }).collect();
    }
    Ok(faces)
}

/// Sets of numbers that belong together
struct Sets(Vec<usize>);

impl Sets {
    fn first(&self, mut at: usize) -> usize {
        while self.0[at] != at {
            at = self.0[at];
        }
        at
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.first(a), self.first(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// The shells of all pieces. `old` are the faces of the solid with whether their normals point out, and `new` are the new ones, which have a
/// piece on each side.
fn shells(draft: &Draft, old: &[(usize, bool)], new: &[usize]) -> Result<Vec<Vec<(usize, bool)>>, Fault> {
    // Sides of faces: an old one has one, which looks into the material, and a new one has two. First where its normal points.
    let count = old.len();
    let mut sets = Sets((0..count + 2 * new.len()).collect());
    let mut at_edge: BTreeMap<usize, Vec<(usize, bool, bool)>> = BTreeMap::new();
    let faces: Vec<usize> = old.iter().map(|side| side.0).chain(new.iter().copied()).collect();
    for (place, &face) in faces.iter().enumerate() {
        for &(edge, is_forward) in draft.faces[face].loops.iter().flatten() {
            at_edge.entry(edge).or_default().push((place, is_forward, place >= count));
        }
    }
    for (&edge, around) in &at_edge {
        let path = &draft.edges[edge].path;
        let on = path.at(middle(path));
        let unclear = |why: &str| Fault::new(CUT_UNCLEAR, Subject::Edge(edge as u32), format!("{}: {}", draft.edges[edge].name, why)).at(on.point);
        if let [(a, _, false), (b, _, false)] = around[..] {
            sets.join(a, b);
            continue;
        }
        let along = unit(on.first).ok_or_else(|| unclear("it has no direction"))?;
        let mut order = Vec::new();
        let mut axis: Option<(Vector, Vector)> = None;
        for &(place, is_forward, is_new) in around {
            let surface = &draft.faces[faces[place]].surface;
            let normal = unit(surface.at(surface.project(on.point).uv).normal).ok_or_else(|| unclear("a face has no normal there"))?;
            let inward = scale(cross(normal, along), if is_forward { 1.0 } else { -1.0 });
            let (x, y) = *axis.get_or_insert((inward, cross(along, inward)));
            let angle = dot(inward, y).atan2(dot(inward, x));
            // Which sides it turns to what comes after it and to what was before it, going counterclockwise around the edge
            let is_ahead = dot(normal, cross(along, inward)) > 0.0;
            let side = |is_front: bool| match is_new {
                true => Some(count + 2 * (place - count) + if is_front { 0 } else { 1 }),
                false => (is_front != old[place].1).then_some(place),
            };
            order.push((if angle < -1e-9 { angle + std::f64::consts::TAU } else { angle }, side(is_ahead), side(!is_ahead)));
        }
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        for k in 0..order.len() {
            let (from, to) = (&order[k], &order[(k + 1) % order.len()]);
            if order.len() > 1 && k + 1 < order.len() && to.0 - from.0 < 1e-3 {
                return Err(unclear("two faces leave it in the same direction"));
            }
            match (from.1, to.2) {
                (Some(a), Some(b)) => sets.join(a, b),
                (None, None) => {}
                _ => return Err(unclear("the faces around it don't agree on where the material is")),
            }
        }
    }
    let mut shells: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for (place, &side) in old.iter().enumerate() {
        shells.entry(sets.first(place)).or_default().push(side);
    }
    for (k, &face) in new.iter().enumerate() {
        // A piece in front of a face has the face's back outside.
        for (side, is_out) in [(0, false), (1, true)] {
            shells.entry(sets.first(count + 2 * k + side)).or_default().push((face, is_out));
        }
        if sets.first(count + 2 * k) == sets.first(count + 2 * k + 1) {
            let edge = draft.faces[face].loops[0][0].0;
            let path = &draft.edges[edge].path;
            let detail = String::from("the same piece is on both sides of the new face, so more cuts have to part it at once");
            return Err(Fault::new(NOT_PARTED, Subject::Request, detail).at(path.at(middle(path)).point));
        }
    }
    Ok(shells.into_values().collect())
}

/// Whether a closed shell has a point inside, by the nearest place on it. None if that is on an edge
fn holds(draft: &Draft, regions: &[(Region, &Surface, bool)], shell: &[(usize, bool)], point: Vector) -> Option<bool> {
    let mut best: Option<(f64, Option<bool>)> = None;
    let mut offer = |far: f64, is_in: Option<bool>| {
        if best.is_none_or(|best| far < best.0) {
            best = Some((far, is_in));
        }
    };
    for (region, surface, is_out) in regions {
        let on = surface.project(point);
        if region.has(on.uv) {
            let ahead = dot(sub(point, on.point), surface.at(on.uv).normal);
            offer(on.distance, Some((ahead > 0.0) != *is_out));
        }
    }
    for &(face, _) in shell {
        for &(edge, _) in draft.faces[face].loops.iter().flatten() {
            offer(draft.edges[edge].path.project(point).distance * (1.0 + 1e-9), None);
        }
    }
    best.and_then(|best| best.1)
}

/// Cuts a solid of a draft, and gives the numbers of its pieces. The first one has the solid's own number.
pub fn cut(draft: &mut Draft, body: usize, cut: &Cut) -> Result<Vec<usize>, Fault> {
    let name = draft.bodies[body].name.clone();
    let cutter = Cutter::new(draft, body, &cut.surface);
    let meeting = cutter.meeting()?;
    let (surface, parts) = new_faces(&cutter, &meeting, cut)?;
    if parts.is_empty() {
        let detail = format!("the surface doesn't go through {}{}", name, if cut.is_everywhere() { "" } else { " from there" });
        return Err(Fault::new(NOTHING_TO_CUT, Subject::Body(body as u32), detail));
    }
    let rings: BTreeSet<usize> = cutter.edges().into_iter().filter(|&edge| cutter.is_ring(edge)).collect();
    let old = cutter.sides.clone();

    // Only what bounds the new faces changes the old ones.
    let mut lines: Vec<usize> = parts.iter().flatten().flatten().filter_map(|step| step.0).collect();
    lines.sort();
    lines.dedup();
    let names = format!("cut of {}", name);
    let edges = draw(draft, &meeting, &lines, &rings, &names)?;
    let mut on_faces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    lines.iter().for_each(|line| on_faces.entry(meeting.lines[*line].face).or_default().push(edges[line]));
    let mut sides: Vec<(usize, bool)> = old.iter().copied().filter(|side| !on_faces.contains_key(&side.0)).collect();
    for (&face, own) in &on_faces {
        let is_out = old.iter().find(|side| side.0 == face).expect("the line is on a face of the solid").1;
        sides.extend(divide(draft, face, own)?.into_iter().map(|part| (part, is_out)));
    }
    let mut new = Vec::new();
    for rings in parts {
        let loops: Vec<Ring> = rings.into_iter().map(|ring| ring.into_iter().map(|(line, edge, is_forward)| (line.map_or(edge, |line| edges[&line]), is_forward)).collect()).collect();
        let label = if new.is_empty() { names.clone() } else { format!("{}+{}", names, new.len()) };
        new.push(draft.faces.len());
        draft.faces.push(DraftFace {
            name: label.clone(), source: Subject::Body(body as u32), label, surface: surface.clone(), loops, inner: Vec::new(), from: Vec::new(), known: None,
        });
    }

    let all = shells(draft, &sides, &new)?;
    let is_new = |shell: &Vec<(usize, bool)>| shell.iter().any(|side| new.contains(&side.0));
    let first: BTreeSet<usize> = draft.bodies[body].shells[0].iter().map(|side| side.0).collect();
    let (pieces, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(is_new);
    let mut pieces: Vec<Vec<Vec<(usize, bool)>>> = pieces.into_iter().map(|shell| vec![shell]).collect();
    // Hollows that no cut goes through
    for hollow in rest {
        let around: Vec<Vec<(Region, &Surface, bool)>> = pieces.iter().map(|piece| {
            piece[0].iter().map(|&(face, is_out)| (Region::new(draft, &draft.faces[face].surface, &draft.faces[face].loops), &draft.faces[face].surface, is_out)).collect()
        }).collect();
        let places: Vec<Vector> = hollow.iter().flat_map(|side| {
            let own = &draft.faces[side.0];
            Region::new(draft, &own.surface, &own.loops).places(3)
        }).collect();
        let owner = places.iter().find_map(|&place| {
            let is_in: Option<Vec<bool>> = around.iter().zip(&pieces).map(|(regions, piece)| holds(draft, regions, &piece[0], place)).collect();
            is_in.filter(|is_in| is_in.iter().filter(|is_in| **is_in).count() == 1).and_then(|is_in| is_in.iter().position(|is_in| *is_in))
        });
        let is_outside = hollow.iter().any(|side| first.contains(&side.0));
        let Some(owner) = owner.filter(|_| !is_outside) else {
            let detail = format!("it isn't clear which piece of {} has a hollow", name);
            return Err(Fault::new(CUT_UNCLEAR, Subject::Body(body as u32), detail));
        };
        pieces[owner].push(hollow);
    }
    let from = draft.bodies[body].clone();
    let mut numbers = Vec::new();
    for (k, shells) in pieces.into_iter().enumerate() {
        let piece = DraftBody { name: format!("{}/{}", name, k + 1), shells, ..from.clone() };
        if k == 0 {
            draft.bodies[body] = piece;
            numbers.push(body);
        } else {
            numbers.push(draft.bodies.len());
            draft.bodies.push(piece);
        }
    }
    Ok(numbers)
}
