//! Where a surface meets the edges and faces of a solid

use std::collections::BTreeMap;

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::Draft;
use geom_shape::{Basic, Kind, Path, Surface};
use virtual_topo::{Region, is_tip_or_pole};

use crate::CUT_UNCLEAR;
use crate::follow::{FEW_STEPS, Follow, STEPS, Touch, way};

/// What of the solid is at a spot
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Vertex(usize),
    Edge(usize),
    /// A pole of a face, at which it has no vertex
    Face(usize),
}

/// A place at which the surface meets an edge or a vertex
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub on: On,
    pub at: Vector,
}

/// A line on a face
#[derive(Clone, Debug)]
pub struct Line {
    pub face: usize,
    /// The spots at its ends, or None if it closes within the face
    pub ends: Option<[usize; 2]>,
    pub path: Path,
}

/// All places of a surface on the outside of a solid
#[derive(Clone, Debug, Default)]
pub struct Meeting {
    pub spots: Vec<Spot>,
    pub lines: Vec<Line>,
    /// Edges that lie in the surface
    pub within: Vec<usize>,
}

impl Meeting {
    /// The same with other numbers for vertices, edges and faces
    pub fn renumbered(&self, vertex: &dyn Fn(usize) -> usize, edge: &dyn Fn(usize) -> usize, face: &dyn Fn(usize) -> usize) -> Meeting {
        let on = |on: On| match on {
            On::Vertex(own) => On::Vertex(vertex(own)),
            On::Edge(own) => On::Edge(edge(own)),
            On::Face(own) => On::Face(face(own)),
        };
        Meeting {
            spots: self.spots.iter().map(|spot| Spot { on: on(spot.on), at: spot.at }).collect(),
            lines: self.lines.iter().map(|line| Line { face: face(line.face), ..line.clone() }).collect(),
            within: self.within.iter().map(|&own| edge(own)).collect(),
        }
    }
}

/// A solid and what cuts it
pub struct Cutter<'a> {
    pub draft: &'a Draft,
    /// The faces of the solid, and whether their normals point out of it
    pub sides: Vec<(usize, bool)>,
    pub surface: &'a Surface,
    /// What is this near is the same.
    pub near: f64,
    /// About how large the solid is
    pub size: f64,
    /// If there is something, there is one face only, and places where the surface only touches it are passed over. Lines may be missing there.
    known: Option<Known<'a>>,
}

/// What stays the same while one face after the other is drawn on
#[derive(Clone, Copy)]
pub struct Known<'a> {
    /// The face as it was before its edges were cut
    pub region: &'a Region<'a>,
    /// How many edges and faces need each vertex. Later ones are at the ends of lines.
    pub uses: &'a [usize],
    /// What is this near is the same.
    pub tolerance: f64,
}

/// How an edge lies to the surface
enum Lie {
    Within,
    /// Where it goes through, by its parameter
    Through(Vec<f64>),
}

/// A curve with points along it, by which places on it are found quickly
struct Trail {
    path: Path,
    points: Vec<(f64, Vector)>,
}

impl Trail {
    fn new(path: &Path) -> Trail {
        const PIECES: usize = 512;
        let range = path.range();
        let at = |k: usize| range.low + (range.high - range.low) * k as f64 / PIECES as f64;
        Trail { path: path.clone(), points: (0..=PIECES).map(|k| (at(k), path.point(at(k)))).collect() }
    }

    /// Whether the curve comes as near as this to a place
    fn passes(&self, place: Vector, near: f64) -> bool {
        // It may come as near between any two points that aren't farther away than from each other.
        self.points.windows(2).any(|pair| {
            let ([(low, a), (high, b)], long) = ([pair[0], pair[1]], distance(pair[0].1, pair[1].1));
            if distance(a, place).min(distance(b, place)) > long + near {
                return false;
            }
            let mut t = (low + high) / 2.0;
            for _ in 0..4 {
                let on = self.path.at(t);
                let speed = dot(on.first, on.first);
                if speed == 0.0 {
                    break;
                }
                t = (t - dot(sub(on.point, place), on.first) / speed).clamp(low, high);
            }
            distance(self.path.point(t), place) <= near
        })
    }
}

/// Pieces of an edge get no shorter than this part of it.
const FINE: f64 = 1.0 / 8192.0;

/// A piece of an edge that is shorter than this part of it and has its ends on both sides of the surface goes through it once.
const PLAIN: f64 = 1.0 / 128.0;

/// How often a face's parameters are divided in search of lines that close within it
const DEPTH: usize = 6;

/// The sine of the smallest angle between a line and an edge that it leaves
const ALONG: f64 = 5e-3;

/// Where the grid of a closed surface begins, as a part of its period. No model has a line there on purpose.
const SEAM: f64 = 0.381_966;

/// So many closed lines on one face that can't be followed are passed over at most, if any are.
const LOST: usize = 3;

pub fn middle(path: &Path) -> f64 {
    (path.range().low + path.range().high) / 2.0
}

impl<'a> Cutter<'a> {
    pub fn new(draft: &'a Draft, body: usize, surface: &'a Surface) -> Cutter<'a> {
        Cutter::with(draft, draft.bodies[body].shells.iter().flatten().copied().collect(), surface, None)
    }

    /// The same for one face. Whoever asks has to see for themselves whether lines are missing.
    pub fn of(draft: &'a Draft, side: (usize, bool), surface: &'a Surface, known: Known<'a>) -> Cutter<'a> {
        Cutter::with(draft, vec![side], surface, Some(known))
    }

    fn with(draft: &'a Draft, sides: Vec<(usize, bool)>, surface: &'a Surface, known: Option<Known<'a>>) -> Cutter<'a> {
        let mut cutter = Cutter { draft, sides, surface, near: 0.0, size: 0.0, known };
        let mut points: Vec<Vector> = Vec::new();
        for edge in cutter.edges() {
            points.extend(draft.edges[edge].path.points());
        }
        // A whole ball has no edge.
        for own in cutter.sides.iter().map(|side| &draft.faces[side.0]).filter(|face| face.loops.is_empty()) {
            points.extend(Region::new(draft, &own.surface, &own.loops).places(8));
        }
        let around = points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
            [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]
        });
        let mut off: f64 = 0.0;
        // Edges that aren't quite on their faces are not quite on the surface either.
        for &(face, _) in &cutter.sides {
            let face = &draft.faces[face];
            off = off.max(face.known.as_ref().map_or(0.0, |known| known.trace.off));
        }
        cutter.size = distance(around[0], around[1]);
        cutter.near = (3e-7 * cutter.size).max(4.0 * off).max(known.map_or(0.0, |known| known.tolerance));
        cutter
    }

    /// The edges of the solid, each once
    pub fn edges(&self) -> Vec<usize> {
        let mut edges: Vec<usize> = self.sides.iter().flat_map(|side| self.draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
        edges.sort();
        edges.dedup();
        edges
    }

    fn is_strict(&self) -> bool {
        self.known.is_none()
    }

    pub fn fault(&self, subject: Subject, detail: String, at: Vector) -> Fault {
        Fault::new(CUT_UNCLEAR, subject, detail).at(at)
    }

    /// How far a point is from the surface, and on its normal's side if positive
    pub fn away(&self, point: Vector) -> f64 {
        self.surface.away(point).0
    }

    /// Whether an edge closes and nothing else needs the vertex where it starts
    pub fn is_ring(&self, edge: usize) -> bool {
        let [start, end] = self.draft.edges[edge].ends;
        if let Some(known) = self.known {
            // Other faces may need the vertex.
            return self.draft.edges[edge].path.range().period.is_some() && known.uses.get(start) == Some(&1);
        }
        let is_other = |other: &usize| *other != edge && self.draft.edges[*other].ends.contains(&start);
        start == end && !self.edges().iter().any(is_other) && !self.sides.iter().any(|side| self.draft.faces[side.0].inner.contains(&start))
    }

    /// Whether a vertex is on the surface
    fn holds(&self, vertex: usize) -> bool {
        self.away(self.draft.vertices[vertex].point).abs() <= self.near
    }

    fn lie(&self, edge: usize, is_ring: bool) -> Result<Lie, Fault> {
        let entity = &self.draft.edges[edge];
        let path = &entity.path;
        let place = |t: f64| {
            let at = path.point(t);
            (t, at, self.away(at))
        };
        let points = path.points();
        let whole: f64 = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
        // Most edges are farther away than they are long. The pieces turn little, so the way along them is about the straight one.
        if self.away(points[points.len() / 2]).abs() > 1.05 * whole + 4.0 * self.near {
            return Ok(Lie::Through(Vec::new()));
        }
        let samples: Vec<(f64, Vector, f64)> = path.parameters().into_iter().zip(points).map(|(t, at)| (t, at, self.away(at))).collect();
        let is_near = |t: f64| place(t).2.abs() <= self.near;
        let range = path.range();
        if samples.iter().all(|sample| sample.2.abs() <= self.near) && (1..32).all(|k| is_near(range.low + (range.high - range.low) * k as f64 / 32.0)) {
            return Ok(Lie::Within);
        }
        let touching = |at: Vector| {
            self.fault(Subject::Edge(edge as u32), format!("the surface touches {} without a clear crossing", entity.name), at)
        };
        // Beside a vertex on the surface, the edge starts where it has left it.
        let mut ends = [range.low, range.high];
        for (side, vertex) in entity.ends.into_iter().enumerate().filter(|_| !is_ring) {
            if !self.holds(vertex) {
                continue;
            }
            let sign = if side == 0 { 1.0 } else { -1.0 };
            let mut by = FINE * (range.high - range.low);
            while place(ends[side] + sign * by).2.abs() <= 4.0 * self.near {
                by *= 2.0;
                if by > 0.1 * (range.high - range.low) {
                    if self.is_strict() {
                        return Err(touching(self.draft.vertices[vertex].point));
                    }
                    break;
                }
            }
            ends[side] += sign * by;
        }
        let mut stops = vec![place(ends[0])];
        // Places on the surface don't tell the sides apart.
        let is_clear = |place: &(f64, Vector, f64)| place.2.abs() > 2.0 * self.near;
        stops.extend(samples.into_iter().filter(|sample| sample.0 > ends[0] && sample.0 < ends[1] && is_clear(sample)));
        stops.push(place(ends[1]));
        let mut todo: Vec<[(f64, Vector, f64); 2]> = stops.windows(2).rev().map(|pair| [pair[0], pair[1]]).collect();
        let mut found = Vec::new();
        while let Some([a, b]) = todo.pop() {
            // The pieces turn little, so the way along them is about the straight one.
            let long = 1.05 * distance(a.1, b.1);
            let is_through = (a.2 < 0.0) != (b.2 < 0.0);
            // Beside the end of a surface, or behind the tip of a cone, the side changes without a way through.
            let far = a.2.abs() + b.2.abs();
            if far > long + 2.0 * self.near || !is_through && far >= long {
                continue;
            }
            if is_through && long <= PLAIN * whole {
                let (mut low, mut high) = (a, b);
                for _ in 0..200 {
                    let t = (low.0 + high.0) / 2.0;
                    if t <= low.0 || t >= high.0 {
                        break;
                    }
                    let at = place(t);
                    if (at.2 < 0.0) == (low.2 < 0.0) { low = at } else { high = at }
                }
                found.push((low.0 + high.0) / 2.0);
                continue;
            }
            if !is_through && long <= FINE * whole {
                if self.is_strict() && a.2.abs().min(b.2.abs()) <= self.near {
                    return Err(touching(a.1));
                }
                continue;
            }
            let half = [0.5, 0.47, 0.54, 0.43].map(|part| place(a.0 + part * (b.0 - a.0))).into_iter().find(is_clear);
            let half = half.unwrap_or_else(|| place((a.0 + b.0) / 2.0));
            // No place is between them, and they are still apart.
            if !(half.0 > a.0 && half.0 < b.0) {
                return Err(self.fault(Subject::Edge(edge as u32), format!("{} jumps from here to another place", entity.name), a.1));
            }
            todo.push([half, b]);
            todo.push([a, half]);
        }
        Ok(Lie::Through(found))
    }

    /// The normal of a face's surface at a place on one of its edges, and the direction there from the edge into the face
    pub fn beside(&self, face: usize, (edge, is_forward): (usize, bool), t: f64) -> Option<(Vector, Vector)> {
        let on = self.draft.edges[edge].path.at(t);
        let surface = &self.draft.faces[face].surface;
        let normal = unit(surface.at(surface.project(on.point).uv).normal)?;
        let inward = unit(cross(normal, on.first))?;
        Some((normal, if is_forward { inward } else { scale(inward, -1.0) }))
    }

    /// Whether a face lies in the surface
    fn is_within(&self, region: &Region) -> bool {
        region.corners().all(|&at| self.away(at).abs() <= self.near) && region.places(6).iter().all(|&at| self.away(at).abs() <= self.near)
    }

    /// Whether a line that leaves a spot next to an edge runs within the face, as seen from where it is clear of all edges. None if that is nowhere
    fn runs_within(&self, face: usize, region: &Region, from: Vector, way: Vector) -> Option<bool> {
        let surface = &self.draft.faces[face].surface;
        let follow = Follow { surfaces: [self.surface, surface], near: self.near, size: self.size, steps: if self.is_strict() { STEPS } else { FEW_STEPS } };
        let mut far = 30.0 * self.near;
        while far < 0.05 * self.size {
            let at = follow.touch(add(from, scale(way, far)), way)?.at;
            if region.nearest(at).is_none_or(|near| near.1.distance > 5.0 * self.near) {
                return Some(region.has(surface.project(at).uv));
            }
            far *= 2.0;
        }
        None
    }

    /// The directions in which lines leave a spot on a face
    fn starts(&self, face: usize, region: &Region, spot: &Spot, within: &[usize]) -> Result<Vec<Vector>, Fault> {
        let own = &self.draft.faces[face];
        let subject = Subject::Face(face as u32);
        let unclear = |why: &str| self.fault(subject.clone(), format!("the surface and {} {}", own.name, why), spot.at);
        let way = way([self.surface, &own.surface], spot.at);
        let both = |way: Vector| [way, scale(way, -1.0)];
        let normal = own.surface.at(own.surface.project(spot.at).uv).normal;
        match spot.on {
            _ if way.is_none() && !self.is_strict() => return Ok(Vec::new()),
            On::Face(_) => return way.map(|way| both(way).to_vec()).ok_or_else(|| unclear("only touch at its pole")),
            On::Vertex(vertex) if own.inner.contains(&vertex) => {
                return way.map(|way| both(way).to_vec()).ok_or_else(|| unclear("only touch at its tip"));
            }
            On::Edge(edge) => {
                let mut starts = Vec::new();
                for &step in own.loops.iter().flatten().filter(|step| step.0 == edge) {
                    let t = self.draft.edges[edge].path.project(spot.at).t;
                    let (Some(way), Some((_, inward))) = (way, self.beside(face, step, t)) else { return Err(unclear("only touch there")) };
                    let along = dot(way, inward);
                    if along.abs() < ALONG {
                        for way in both(way) {
                            match self.runs_within(face, region, spot.at, way) {
                                Some(true) => starts.push(way),
                                Some(false) => {}
                                None if self.is_strict() => return Err(unclear("meet along an edge there, or almost")),
                                None => {}
                            }
                        }
                        continue;
                    }
                    starts.push(if along > 0.0 { way } else { scale(way, -1.0) });
                }
                return Ok(starts);
            }
            On::Vertex(vertex) => {
                let mut starts = Vec::new();
                for ring in &own.loops {
                    for k in 0..ring.len() {
                        let (before, after) = (ring[(k + ring.len() - 1) % ring.len()], ring[k]);
                        let start = |(edge, is_forward): (usize, bool)| self.draft.edges[edge].ends[if is_forward { 0 } else { 1 }];
                        if start(after) != vertex {
                            continue;
                        }
                        // The directions in which both edges leave the vertex. The face is between them, counterclockwise from the one after.
                        let leaving = |(edge, is_from_start): (usize, bool)| {
                            let path = &self.draft.edges[edge].path;
                            let way = path.at(if is_from_start { path.range().low } else { path.range().high }).first;
                            unit(if is_from_start { way } else { scale(way, -1.0) })
                        };
                        let (Some(x), Some(last)) = (leaving(after), leaving((before.0, !before.1))) else { return Err(unclear("meet at a tip")) };
                        let Some(y) = unit(cross(normal, x)) else { return Err(unclear("meet where one has no normal")) };
                        let angle = |way: Vector| {
                            let angle = dot(way, y).atan2(dot(way, x));
                            if angle < 0.0 { angle + std::f64::consts::TAU } else { angle }
                        };
                        let wide = if before == after { std::f64::consts::PI } else { angle(last) };
                        // An edge within the surface is the line.
                        let is_edge = |edge: usize| within.contains(&edge);
                        let Some(way) = way else {
                            if is_edge(before.0) || is_edge(after.0) {
                                continue;
                            }
                            return Err(unclear("only touch there"));
                        };
                        for way in both(way) {
                            let turn = angle(way);
                            let from_edges = [turn.min(std::f64::consts::TAU - turn), (turn - wide).abs()];
                            if from_edges[0] < ALONG && is_edge(after.0) || from_edges[1] < ALONG && is_edge(before.0) {
                                continue;
                            }
                            let is_in = if from_edges[0].min(from_edges[1]) < ALONG {
                                let is_in = self.runs_within(face, region, spot.at, way);
                                is_in.or((!self.is_strict()).then_some(false)).ok_or_else(|| unclear("meet along an edge there, or almost"))?
                            } else {
                                turn < wide
                            };
                            if is_in {
                                starts.push(way);
                            }
                        }
                    }
                }
                Ok(starts)
            }
        }
    }

    /// Everything that the surface meets
    pub fn meeting(&self) -> Result<Meeting, Fault> {
        let mut all = Meeting::default();
        let edges = self.edges();
        let mut vertices: Vec<usize> = Vec::new();
        for &edge in &edges {
            let is_ring = self.is_ring(edge);
            if !is_ring {
                vertices.extend(self.draft.edges[edge].ends);
            }
            match self.lie(edge, is_ring)? {
                Lie::Within => all.within.push(edge),
                Lie::Through(places) => {
                    let path = &self.draft.edges[edge].path;
                    all.spots.extend(places.into_iter().map(|t| Spot { on: On::Edge(edge), at: path.point(t) }));
                }
            }
        }
        vertices.extend(self.sides.iter().flat_map(|side| self.draft.faces[side.0].inner.iter().copied()));
        vertices.sort();
        vertices.dedup();
        all.spots.extend(vertices.into_iter().filter(|&vertex| self.holds(vertex)).map(|vertex| Spot { on: On::Vertex(vertex), at: self.draft.vertices[vertex].point }));
        for &(face, _) in &self.sides {
            self.lines_on(face, &mut all)?;
        }
        Ok(all)
    }

    fn lines_on(&self, face: usize, all: &mut Meeting) -> Result<(), Fault> {
        let own = &self.draft.faces[face];
        let is_mine = |spot: &Spot| match spot.on {
            On::Edge(edge) => own.loops.iter().flatten().any(|step| step.0 == edge),
            On::Vertex(vertex) => own.inner.contains(&vertex) || own.loops.iter().flatten().any(|step| self.draft.edges[step.0].ends.contains(&vertex)),
            On::Face(other) => other == face,
        };
        // A plane that meets no edge of a flat face doesn't meet the face.
        let is_plane = |surface: &Surface| matches!(surface, Surface::Basic(Basic { kind: Kind::Plane, .. }));
        let is_met = || all.spots.iter().any(is_mine) || own.loops.iter().flatten().any(|step| all.within.contains(&step.0));
        if is_plane(self.surface) && is_plane(&own.surface) && !is_met() {
            return Ok(());
        }
        let new;
        let region = match self.known {
            Some(known) => known.region,
            None => {
                new = Region::new(self.draft, &own.surface, &own.loops);
                &new
            }
        };
        if self.is_within(region) {
            return Ok(());
        }
        // Poles without a vertex, at which lines have to end because all values of one parameter mean one point there
        let ranges = own.surface.range();
        for v in [ranges[1].low, ranges[1].high] {
            if !v.is_finite() || !is_tip_or_pole(&own.surface, v) {
                continue;
            }
            let at = own.surface.at([ranges[0].low, v]).point;
            let is_known = all.spots.iter().any(|spot| distance(spot.at, at) <= self.near);
            if !is_known && self.away(at).abs() <= self.near && region.has([ranges[0].low, v]) {
                all.spots.push(Spot { on: On::Face(face), at });
            }
        }
        let goals: Vec<(usize, Vector)> = all.spots.iter().enumerate().filter(|(_, spot)| is_mine(spot)).map(|(number, spot)| (number, spot.at)).collect();
        let follow = Follow { surfaces: [self.surface, &own.surface], near: self.near, size: self.size, steps: if self.is_strict() { STEPS } else { FEW_STEPS } };
        let lost = |at: Vector| {
            self.fault(Subject::Face(face as u32), format!("the line where the surface meets {} can't be followed further than here", own.name), at)
        };
        // Where lines ended that came from elsewhere, and the way back along them
        let mut ended: Vec<(usize, Vector)> = Vec::new();
        let first = all.lines.len();
        for &(number, _) in &goals {
            let spot = all.spots[number];
            for start in self.starts(face, region, &spot, &all.within)? {
                if ended.iter().any(|&(end, back)| end == number && dot(back, start) > 0.99) {
                    continue;
                }
                let followed = follow.to_goal(Touch { at: spot.at, way: start }, &goals).map_err(lost).and_then(|(points, end)| {
                    let path = follow.path(&points, end == number).ok_or_else(|| lost(spot.at))?;
                    let within = path.point(middle(&path));
                    if region.has(own.surface.project(within).uv) { Ok((path, end)) } else { Err(lost(within)) }
                });
                let (path, end) = match followed {
                    Ok(found) => found,
                    Err(fault) if self.is_strict() => return Err(fault),
                    Err(_) => continue,
                };
                let last = path.at(path.range().high).first;
                ended.extend(unit(scale(last, -1.0)).map(|back| (end, back)));
                all.lines.push(Line { face, ends: Some([number, end]), path });
            }
        }
        if is_plane(self.surface) && is_plane(&own.surface) {
            return self.is_followed(face, region, &goals, &all.lines[first..], &all.within);
        }
        // Lines that close within the face
        let within = own.loops.iter().flatten().filter(|step| all.within.contains(&step.0)).map(|step| &self.draft.edges[step.0].path);
        let mut known: Vec<Trail> = within.chain(all.lines[first..].iter().map(|line| &line.path)).map(Trail::new).collect();
        let (crossings, touches) = self.crossings(&own.surface, region);
        // The places of a touch are less certain than those of a crossing, since the surfaces are close all around it.
        let vague = 2.0 * (self.near * self.size).sqrt();
        for at in touches {
            let is_known = known.iter().any(|trail| trail.passes(at, vague)) || goals.iter().any(|goal| distance(goal.1, at) <= vague);
            if self.is_strict() && !is_known && region.has(own.surface.project(at).uv) {
                return Err(self.fault(Subject::Face(face as u32), format!("the surface touches {} here without going through it", own.name), at));
            }
        }
        let mut lost_rings = 0;
        for at in crossings {
            if known.iter().any(|trail| trail.passes(at, 100.0 * self.near)) || !region.has(own.surface.project(at).uv) {
                continue;
            }
            let ring = || -> Result<Path, Fault> {
                let way = way([self.surface, &own.surface], at).ok_or_else(|| lost(at))?;
                // It has to start right on both surfaces, or its two ends differ by a little.
                let from = follow.touch(at, way).ok_or_else(|| lost(at))?;
                let (points, _) = follow.to_goal(Touch { at: from.at, way }, &[(0, from.at)]).map_err(lost)?;
                let path = follow.path(&points, true).ok_or_else(|| lost(at))?;
                let is_free = |part: f64| {
                    let range = path.range();
                    region.has(own.surface.project(path.point(range.low + part * (range.high - range.low))).uv)
                };
                if [0.21, 0.43, 0.68, 0.9].into_iter().all(is_free) { Ok(path) } else { Err(lost(at)) }
            };
            let path = match ring() {
                Ok(path) => path,
                Err(fault) if self.is_strict() => return Err(fault),
                Err(_) => {
                    // Surfaces that nearly lie on each other cross in many places, and each one costs as much.
                    lost_rings += 1;
                    if lost_rings == LOST {
                        break;
                    }
                    continue;
                }
            };
            known.push(Trail::new(&path));
            all.lines.push(Line { face, ends: None, path });
        }
        Ok(())
    }

    /// Two planes meet in one straight line, and every part of it on a face goes from one place on the face's edges to the next one. So each two that follow each other have
    /// a line between them, or an edge, or nothing of the face.
    fn is_followed(&self, face: usize, region: &Region, goals: &[(usize, Vector)], lines: &[Line], within: &[usize]) -> Result<(), Fault> {
        let own = &self.draft.faces[face];
        let Some(way) = goals.iter().map(|goal| sub(goal.1, goals[0].1)).max_by(|a, b| length(*a).total_cmp(&length(*b))) else { return Ok(()) };
        let mut places: Vec<Vector> = goals.iter().map(|goal| goal.1).collect();
        places.sort_by(|a, b| dot(*a, way).total_cmp(&dot(*b, way)));
        let edges = own.loops.iter().flatten().filter(|step| within.contains(&step.0)).map(|step| &self.draft.edges[step.0].path);
        let known: Vec<&Path> = edges.chain(lines.iter().map(|line| &line.path)).collect();
        for pair in places.windows(2).filter(|pair| distance(pair[0], pair[1]) > 200.0 * self.near) {
            let at = scale(add(pair[0], pair[1]), 0.5);
            let is_known = || known.iter().any(|path| path.project(at).distance <= 100.0 * self.near);
            if self.is_strict() && region.has(own.surface.project(at).uv) && !is_known() {
                return Err(self.fault(Subject::Face(face as u32), format!("the line where the surface meets {} can't be followed further than here", own.name), at));
            }
        }
        Ok(())
    }

    /// Places where a face's surface goes through the cutting one, not too far from each other, and places where it only touches it
    fn crossings(&self, surface: &Surface, region: &Region) -> (Vec<Vector>, Vec<Vector>) {
        let mut extent = region.extent();
        for (own, range) in extent.iter_mut().zip(surface.range()) {
            let Some(period) = range.period else { continue };
            if own[1] >= own[0] + period {
                // All around it, a line just where the range starts would be between no two places, as with a plane through the middle of a ring.
                *own = [own[0] + SEAM * period, own[0] + (1.0 + SEAM) * period];
            }
        }
        let (mut found, mut touches) = (Vec::new(), Vec::new());
        const START: usize = 4;
        if !extent.iter().all(|own| (own[1] - own[0]).is_finite() && own[1] > own[0]) {
            return (found, touches);
        }
        let point = |i: f64, j: f64| {
            let [u, v] = [(0, i), (1, j)].map(|(k, part)| extent[k][0] + (extent[k][1] - extent[k][0]) * part);
            surface.at([u, v])
        };
        // The cells are about as wide as high in the end.
        let places = [0.0, 0.25, 0.5, 0.75, 1.0];
        let long = |at: &dyn Fn(f64) -> Vector| places.windows(2).map(|pair| distance(at(pair[0]), at(pair[1]))).sum::<f64>();
        let size = [long(&|i| point(i, 0.4).point), long(&|j| point(0.4, j).point)];
        let depth = size.map(|own| {
            let times = size[0].max(size[1]) / own.max(f64::MIN_POSITIVE);
            DEPTH - (times.log2().floor() as usize).min(DEPTH)
        });
        // The point, how far it is from the cutting surface, and how fast that changes at most on the way along the face
        let whole = depth.map(|depth| (START << depth) as f64);
        let at = |i: usize, j: usize| {
            let own = point(i as f64 / whole[0], j as f64 / whole[1]);
            let (away, normal) = self.surface.away(own.point);
            (own.point, away, length(sub(normal, scale(own.normal, dot(normal, own.normal)))))
        };
        let is_plain = [surface, self.surface].iter().all(|surface| matches!(surface, Surface::Basic(_) | Surface::Fan(_)));
        // Cells without a crossing, but close to the surface
        let mut close: Vec<[usize; 2]> = Vec::new();
        let mut corners: BTreeMap<[usize; 2], (Vector, f64, f64)> = BTreeMap::new();
        let first = depth.map(|depth| 1 << depth);
        let mut todo: Vec<([usize; 2], [usize; 2])> = (0..START).flat_map(|i| (0..START).map(move |j| ([i * first[0], j * first[1]], first))).collect();
        while let Some(([i, j], [wide, high])) = todo.pop() {
            let mut place = |i: usize, j: usize| *corners.entry([i, j]).or_insert_with(|| at(i, j));
            let around = [place(i, j), place(i + wide, j), place(i + wide, j + high), place(i, j + high)];
            if wide == 1 && high == 1 {
                // Through one of its sides, clearly
                let sides = [[0, 1], [1, 2]].map(|side| side.map(|k| around[k]));
                for [a, b] in sides {
                    if (a.1 < 0.0) != (b.1 < 0.0) && a.1.abs().max(b.1.abs()) > 10.0 * self.near {
                        found.extend(self.root(surface, [(a.0, a.1), (b.0, b.1)]));
                    }
                }
                if around.iter().all(|corner| (corner.1 < 0.0) == (around[0].1 < 0.0)) {
                    close.push([i, j]);
                }
                continue;
            }
            let half = [wide / 2, high / 2];
            let centre = place(i + half[0], j + half[1]);
            // A part that bends goes a little further than its corners.
            let radius = 1.3 * around.iter().map(|corner| distance(corner.0, centre.0)).fold(0.0, f64::max);
            if centre.1.abs() > radius {
                continue;
            }
            // Nearly parallel surfaces stay apart. Plain ones don't change their way much within a cell.
            let speed = around.iter().map(|corner| corner.2).fold(centre.2, f64::max);
            let change = around.iter().map(|corner| (corner.1 - centre.1).abs()).fold(0.0, f64::max);
            if is_plain && [wide, high] != first && centre.1.abs() > 1.5 * (radius * speed + change) + 10.0 * self.near {
                continue;
            }
            let parts = |from: usize, wide: usize| if wide > 1 { vec![(from, wide / 2), (from + wide / 2, wide / 2)] } else { vec![(from, 1)] };
            for (i, wide) in parts(i, wide) {
                todo.extend(parts(j, high).into_iter().map(|(j, high)| ([i, j], [wide, high])));
            }
        }
        for [i, j] in close {
            let own = corners[&[i, j]];
            // Only where none beside it is closer
            let beside = [[i + 1, j], [i, j + 1], [i.wrapping_sub(1), j], [i, j.wrapping_sub(1)]];
            if beside.iter().filter_map(|other| corners.get(other)).any(|other| other.1.abs() < own.1.abs() * (1.0 - 1e-6)) {
                continue;
            }
            let step = distance(own.0, corners[&[i + 1, j + 1]].0);
            touches.extend(self.touch(surface, own.0, step));
        }
        (found, touches)
    }

    /// The place near another one where a surface comes closest to the cutting one, if it touches it there
    fn touch(&self, surface: &Surface, from: Vector, step: f64) -> Option<Vector> {
        let mut at = surface.project(from).point;
        let sign = if self.away(at) < 0.0 { -1.0 } else { 1.0 };
        let mut far = sign * self.away(at);
        for _ in 0..30 {
            // The way along the surface on which the distance falls the fastest
            let normal = unit(surface.at(surface.project(at).uv).normal)?;
            let away = unit(self.surface.away(at).1)?;
            let slope = sub(away, scale(normal, dot(away, normal)));
            // Surfaces that aren't about parallel go through each other, or meet farther away.
            if length(slope) > 0.3 {
                return None;
            }
            let Some(way) = unit(slope) else { break };
            let place = |by: f64| {
                let place = surface.project(add(at, scale(way, by))).point;
                (sign * self.away(place), place)
            };
            // The lowest place of a parabola through three places
            let (low, high) = (place(-step).0, place(step).0);
            let bend = low + high - 2.0 * far;
            let by = if bend > 0.0 { (0.5 * step * (low - high) / bend).clamp(-2.0 * step, 2.0 * step) } else if low < high { -step } else { step };
            let (next, there) = place(by);
            if next >= far {
                break;
            }
            let gain = far - next;
            (far, at) = (next, there);
            if gain < 0.01 * self.near {
                break;
            }
        }
        (far <= 4.0 * self.near).then_some(at)
    }

    /// Between two near places of a surface on both sides of the cutting surface, the one where it goes through that. Each of the two comes with how far away it is.
    fn root(&self, surface: &Surface, [a, b]: [(Vector, f64); 2]) -> Option<Vector> {
        let (mut low, mut high) = (a, b);
        // By the line through both ends. An end that stays counts half as much each time, so that the other one gets there too, and where that doesn't halve the way in three steps, the middle does.
        let mut weights = [a.1.abs(), b.1.abs()];
        let (mut last, mut long) = (None, distance(a.0, b.0));
        for step in 1..=90 {
            let is_slow = step % 3 == 0 && {
                let before = std::mem::replace(&mut long, distance(low.0, high.0));
                long > 0.5 * before
            };
            let part = if is_slow { 0.5 } else { weights[0] / (weights[0] + weights[1]) };
            let place = surface.project(add(low.0, scale(sub(high.0, low.0), part))).point;
            let at = (place, self.away(place));
            if at.1.abs() <= 1e-3 * self.near {
                return (distance(at.0, a.0) <= 2.0 * distance(a.0, b.0)).then_some(at.0);
            }
            let is_low = (at.1 < 0.0) == (a.1 < 0.0);
            if is_low { low = at } else { high = at }
            weights[usize::from(!is_low)] = at.1.abs();
            if last == Some(is_low) {
                weights[usize::from(is_low)] *= 0.5;
            }
            last = Some(is_low);
            if distance(low.0, high.0) <= 0.1 * self.near {
                break;
            }
        }
        let at = scale(add(low.0, high.0), 0.5);
        (self.away(at).abs() <= self.near && distance(at, a.0) <= 2.0 * distance(a.0, b.0)).then_some(at)
    }
}
