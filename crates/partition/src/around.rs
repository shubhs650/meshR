//! Cuts around a pipe, a boss or a pocket that isn't round: along a ring of faces that all run in one direction. `docs/algorithms/cut-around.md` has the method.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

use fault::{Fault, Subject};
use geom_api::BodyKind;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::{Draft, DraftBody, DraftEdge, DraftFace, DraftVertex};
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use virtual_topo::Region;

use crate::overlap::part_common;
use crate::{CUT_UNCLEAR, NOTHING_TO_CUT};

/// Faces run in a direction if the sine of the angle between both is less than this.
const ALONG: f64 = 1e-7;
/// The most faces of a ring
const MOST: usize = 64;
/// Lines into the material are this part of the ring's length beside its faces.
const BESIDE: f64 = 1e-3;
/// How many lines are tried beside each face
const LINES: usize = 5;

/// One face of a ring, as it goes on along the ring's direction
#[derive(Clone, Debug)]
struct Wall {
    face: usize,
    surface: Surface,
    /// Its line across the direction, at height 0, and whether that runs as the ring does
    path: Path,
    is_forward: bool,
}

/// Faces that close around a direction. The walls come counterclockwise, seen against it.
#[derive(Clone, Debug)]
pub struct Ring {
    way: Vector,
    walls: Vec<Wall>,
    /// Where each wall begins, at height 0
    corners: Vec<Vector>,
    /// Whether the material is on the inner side of the walls, as for a boss
    is_boss: bool,
    long: f64,
}

/// The direction of a straight edge
fn way_of(draft: &Draft, edge: usize) -> Option<Vector> {
    let path = &draft.edges[edge].path;
    let points = path.points();
    let size: f64 = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    let plain = path.plain(1e-7 * size)?;
    if !matches!(plain.curve(), Curve::Line { .. }) {
        return None;
    }
    unit(sub(plain.point(plain.range().high), plain.point(plain.range().low)))
}

/// Whether a surface looks the same all along a direction
fn runs_along(surface: &Surface, way: Vector) -> bool {
    match surface {
        Surface::Basic(Basic { place, kind: Kind::Plane }) => dot(place.z, way).abs() < ALONG,
        Surface::Basic(Basic { place, kind: Kind::Cylinder { .. } }) => length(cross(place.z, way)) < ALONG,
        _ => false,
    }
}

/// The place at height 0
fn flat(at: Vector, way: Vector) -> Vector {
    sub(at, scale(way, dot(at, way)))
}

/// The part of a face's line from one place to another, by way of a third one
fn line_of(surface: &Surface, way: Vector, [from, to]: [Vector; 2], by: Vector) -> Option<(Path, bool)> {
    let Surface::Basic(Basic { place, kind }) = surface else { return None };
    match *kind {
        Kind::Plane => Some((Path::new(Curve::Line { start: from, direction: sub(to, from) }, [0.0, 1.0], false), true)),
        Kind::Cylinder { radius } => {
            let place = Place::along(flat(place.origin, way), way, place.x)?;
            let angle = |at: Vector| {
                let [x, y, _] = place.local(at);
                y.atan2(x)
            };
            let after = |angle: f64, from: f64| (angle - from).rem_euclid(TAU);
            let [a, b, c] = [from, to, by].map(angle);
            // Counterclockwise from one end the third place comes before the other end, or it is the other way.
            let is_forward = after(c, a) < after(b, a);
            let (low, turn) = if is_forward { (a, after(b, a)) } else { (b, after(a, b)) };
            Some((Path::new(Curve::Ellipse { place, radii: [radius; 2] }, [low, low + turn], false), is_forward))
        }
        _ => None,
    }
}

/// The ring of faces around a direction that a face belongs to, if there is one
fn ring_at(draft: &Draft, sides: &[(usize, bool)], beside: &BTreeMap<usize, Vec<usize>>, start: usize, way: Vector, near: f64) -> Option<Ring> {
    // Where edges run along the direction, and what is across from them
    let rails = |face: usize| -> Vec<(Vector, usize)> {
        let edges = draft.faces[face].loops.iter().flatten().map(|step| step.0);
        let along = edges.filter(|&edge| way_of(draft, edge).is_some_and(|own| length(cross(own, way)) < ALONG));
        along.flat_map(|edge| beside[&edge].iter().filter(move |&&other| other != face).map(move |&other| (flat(draft.edges[edge].path.points()[0], way), other))).collect()
    };
    let mut found: Vec<(usize, [Vector; 2])> = Vec::new();
    let own = rails(start);
    let first = own.first()?.0;
    let (mut face, mut from) = (start, first);
    loop {
        if found.len() == MOST || found.iter().any(|one| one.0 == face) || !runs_along(&draft.faces[face].surface, way) {
            return None;
        }
        let mut ends: Vec<(Vector, usize)> = rails(face).into_iter().filter(|rail| distance(rail.0, from) > near).collect();
        let to = ends.first()?.0;
        // A face with more places than two isn't a plain wall.
        if ends.iter().any(|end| distance(end.0, to) > near) {
            return None;
        }
        found.push((face, [from, to]));
        ends.retain(|end| runs_along(&draft.faces[end.1].surface, way));
        if distance(to, first) <= near && found.len() > 1 {
            break;
        }
        face = ends.iter().map(|end| end.1).find(|&next| found.iter().all(|one| one.0 != next)).or_else(|| ends.iter().map(|end| end.1).find(|&next| next == start))?;
        if face == start {
            if distance(to, first) > near {
                return None;
            }
            break;
        }
        from = to;
    }
    let mut walls: Vec<Wall> = Vec::new();
    let mut out: Option<bool> = None;
    let mut points: Vec<Vector> = Vec::new();
    for &(face, ends) in &found {
        let own = &draft.faces[face];
        let by = Region::new(draft, &own.surface, &own.loops).places(3).into_iter().next()?;
        let (path, is_forward) = line_of(&own.surface, way, ends, flat(by, way))?;
        let mut along = path.points();
        if !is_forward {
            along.reverse();
        }
        points.extend(along);
        walls.push(Wall { face, surface: own.surface.clone(), path, is_forward });
    }
    let mut corners: Vec<Vector> = found.iter().map(|one| one.1[0]).collect();
    let around: Vector = points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| cross(sub(*a, points[0]), sub(*b, points[0]))).fold([0.0; 3], add);
    if dot(around, way) < 0.0 {
        walls.reverse();
        walls.iter_mut().for_each(|wall| wall.is_forward = !wall.is_forward);
        corners.reverse();
        // Each wall begins now where it ended.
        corners.rotate_right(1);
    }
    let long = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    for wall in &walls {
        let is_out = sides.iter().find(|side| side.0 == wall.face)?.1;
        let is_boss = is_out == looks_out(wall, way);
        if *out.get_or_insert(is_boss) != is_boss {
            return None;
        }
    }
    // Parts of one round pipe need none of this.
    let is_one = walls.iter().all(|wall| {
        let points = wall.path.points();
        [points[0], points[points.len() / 2], points[points.len() - 1]].iter().all(|&at| walls[0].surface.project(at).distance <= near)
    });
    if is_one { None } else { Some(Ring { way, walls, corners, is_boss: out?, long }) }
}

/// Whether the normal of a wall's surface points out of the ring
fn looks_out(wall: &Wall, way: Vector) -> bool {
    let at = wall.path.at((wall.path.range().low + wall.path.range().high) / 2.0);
    let along = if wall.is_forward { at.first } else { scale(at.first, -1.0) };
    dot(wall.surface.at(wall.surface.project(at.point).uv).normal, cross(along, way)) > 0.0
}

/// All rings of a solid's faces that aren't round
pub fn rings(draft: &Draft, sides: &[(usize, bool)], near: f64) -> Vec<Ring> {
    let mut beside: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(face, _) in sides {
        draft.faces[face].loops.iter().flatten().for_each(|step| beside.entry(step.0).or_default().push(face));
    }
    let mut found: Vec<Ring> = Vec::new();
    for &(face, _) in sides {
        let mut ways: Vec<Vector> = Vec::new();
        for (edge, _) in draft.faces[face].loops.iter().flatten() {
            let Some(way) = way_of(draft, *edge) else { continue };
            if runs_along(&draft.faces[face].surface, way) && ways.iter().all(|known| length(cross(*known, way)) >= ALONG) {
                ways.push(way);
            }
        }
        for way in ways {
            let is_known = |ring: &Ring| length(cross(ring.way, way)) < ALONG && ring.has(draft, face);
            if !found.iter().any(is_known) {
                found.extend(ring_at(draft, sides, &beside, face, way, near));
            }
        }
    }
    found
}

/// Where a straight line meets a surface, by the way along it from its start, between two of these
fn crossings(surface: &Surface, from: Vector, way: Vector, [low, high]: [f64; 2]) -> Vec<f64> {
    let away = |t: f64| {
        let at = add(from, scale(way, t));
        let on = surface.project(at);
        if dot(sub(at, on.point), surface.at(on.uv).normal) < 0.0 { -on.distance } else { on.distance }
    };
    let shortest = 1e-9 * (high - low);
    let mut found = Vec::new();
    let count = 16;
    let stops: Vec<(f64, f64)> = (0..=count).map(|k| low + (high - low) * k as f64 / count as f64).map(|t| (t, away(t))).collect();
    let mut todo: Vec<[(f64, f64); 2]> = stops.windows(2).rev().map(|pair| [pair[0], pair[1]]).collect();
    while let Some([a, b]) = todo.pop() {
        let is_through = (a.1 < 0.0) != (b.1 < 0.0);
        let long = b.0 - a.0;
        if !is_through && (a.1.abs() + b.1.abs() >= long || long < 1e-4 * (high - low)) {
            continue;
        }
        if long <= shortest {
            found.push((a.0 + b.0) / 2.0);
            continue;
        }
        let half = (a.0 + b.0) / 2.0;
        let half = (half, away(half));
        todo.push([half, b]);
        todo.push([a, half]);
    }
    found
}

impl Ring {
    /// The wall on which a place is, and where on its line
    fn wall_at(&self, at: Vector) -> Option<(&Wall, f64)> {
        let near = 1e-6 * self.long;
        self.walls.iter().find_map(|wall| {
            let on = wall.path.project(flat(at, self.way));
            (on.distance <= near && wall.surface.project(at).distance <= near).then_some((wall, on.t))
        })
    }

    /// Whether a face is one of the walls or goes on along one, as on the other side of a plate
    pub fn has(&self, draft: &Draft, face: usize) -> bool {
        let own = &draft.faces[face];
        self.walls.iter().any(|wall| wall.face == face) || {
            let places = if runs_along(&own.surface, self.way) { Region::new(draft, &own.surface, &own.loops).places(3) } else { Vec::new() };
            !places.is_empty() && places.into_iter().all(|at| self.wall_at(at).is_some())
        }
    }

    /// Whether another ring has the same walls and the material on the same side, as where bodies with one section lie on each other
    pub fn is_same(&self, other: &Ring) -> bool {
        let is_on = |wall: &Wall| [0.0, 0.5, 1.0].map(|part| wall.path.point(wall.path.range().low + part * (wall.path.range().high - wall.path.range().low))).iter().all(|&at| self.wall_at(at).is_some());
        self.is_boss == other.is_boss && (self.long - other.long).abs() <= 1e-6 * self.long && length(cross(self.way, other.way)) < ALONG && other.walls.iter().all(is_on)
    }

    /// One of its faces
    pub fn first(&self) -> usize {
        self.walls[0].face
    }

    /// Between which heights the ring's material can be cut out of a solid: from where every line beside a wall has left it to where the first one comes in again
    fn heights(&self, draft: &Draft, sides: &[(usize, bool)]) -> Option<[f64; 2]> {
        let faces: Vec<(Region, &Surface)> = sides.iter().map(|side| &draft.faces[side.0]).map(|own| (Region::new(draft, &own.surface, &own.loops), &own.surface)).collect();
        let points: Vec<Vector> = sides.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).flat_map(|step| draft.edges[step.0].path.points()).collect();
        let bounds = points.iter().map(|&at| dot(at, self.way)).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], h| [low.min(h), high.max(h)]);
        let size = bounds[1] - bounds[0] + self.long;
        // The first place out of the solid and the first one in it again, up and down
        let mut ends = [[f64::NEG_INFINITY, f64::INFINITY], [f64::NEG_INFINITY, f64::INFINITY]];
        let mut count = 0;
        // A cut before this one may have divided the walls, so all faces are looked at.
        let along = sides.iter().map(|side| &draft.faces[side.0]).filter(|own| runs_along(&own.surface, self.way));
        let on_walls: Vec<Vec<(Vector, (&Wall, f64))>> = along.map(|own| {
            let places = Region::new(draft, &own.surface, &own.loops).places(5);
            let every = places.len().div_ceil(LINES).max(1);
            places.into_iter().filter_map(|at| Some((at, self.wall_at(at)?))).step_by(every).collect()
        }).collect();
        // Another solid may have a face in the plane of one wall.
        if !self.walls.iter().all(|wall| on_walls.iter().flatten().any(|place| place.1.0.face == wall.face)) {
            return None;
        }
        for places in on_walls {
            for (at, (wall, t)) in places {
                let on = wall.path.at(t);
                let out = unit(cross(if wall.is_forward { on.first } else { scale(on.first, -1.0) }, self.way))?;
                let start = add(at, scale(out, if self.is_boss { -1.0 } else { 1.0 } * BESIDE * self.long));
                let mut met: Vec<f64> = faces.iter().flat_map(|(region, surface)| {
                    let found = crossings(surface, start, self.way, [-2.0 * size, 2.0 * size]);
                    found.into_iter().filter(|&t| region.has(surface.project(add(start, scale(self.way, t))).uv)).collect::<Vec<f64>>()
                }).collect();
                met.sort_by(f64::total_cmp);
                met.dedup_by(|a, b| (*a - *b).abs() < 1e-6 * self.long);
                let height = dot(start, self.way);
                let mut above = met.iter().copied().filter(|&t| t > 0.0);
                let mut below = met.iter().rev().map(|t| -t).filter(|&t| t > 0.0);
                let (Some(up), Some(down)) = (above.next(), below.next()) else { continue };
                count += 1;
                ends[0] = [ends[0][0].max(height + up), above.next().map_or(ends[0][1], |t| ends[0][1].min(height + t))];
                ends[1] = [ends[1][0].max(down - height), below.next().map_or(ends[1][1], |t| ends[1][1].min(t - height))];
            }
        }
        if count == 0 {
            return None;
        }
        let end = |[out, again]: [f64; 2]| (again - out > 1e-3 * self.long).then(|| out + (0.5 * (again - out)).min(0.25 * self.long));
        Some([-end(ends[1])?, end(ends[0])?])
    }

    /// A solid between two heights, whose sides are the walls. It is the last body of the draft afterwards.
    fn build(&self, draft: &mut Draft, [low, high]: [f64; 2], name: &str, source: Subject) {
        let count = self.walls.len();
        let up = |by: f64| Place::HOME.moved(scale(self.way, by));
        let ends = [low, high].map(|height| {
            let first = draft.vertices.len();
            for (k, corner) in self.corners.iter().enumerate() {
                draft.vertices.push(DraftVertex { name: format!("{}, corner {}", name, k + 1), point: add(*corner, scale(self.way, height)), from: Vec::new() });
            }
            first
        });
        let mut edge = |path: Path, ends: [usize; 2]| {
            draft.edges.push(DraftEdge { name: format!("{}, edge", name), ends, path, off: 0.0, from: Vec::new(), length: None });
            draft.edges.len() - 1
        };
        let lines = [(low, ends[0]), (high, ends[1])].map(|(height, first)| -> Vec<usize> {
            let to = up(height);
            self.walls.iter().enumerate().map(|(k, wall)| {
                let path = Path::new(wall.path.curve().moved(&to, 1.0), [wall.path.range().low, wall.path.range().high], false);
                let (a, b) = (first + k, first + (k + 1) % count);
                edge(path, if wall.is_forward { [a, b] } else { [b, a] })
            }).collect()
        });
        let rails: Vec<usize> = (0..count).map(|k| {
            let start = add(self.corners[k], scale(self.way, low));
            edge(Path::new(Curve::Line { start, direction: scale(self.way, high - low) }, [0.0, 1.0], false), [ends[0] + k, ends[1] + k])
        }).collect();
        let mut sides = Vec::new();
        let mut face = |surface: Surface, ring: Vec<(usize, bool)>, is_out: bool| {
            sides.push((draft.faces.len(), is_out));
            draft.faces.push(DraftFace { name: String::from(name), source: source.clone(), label: String::from(name), surface, loops: vec![ring], inner: Vec::new(), from: Vec::new(), known: None });
        };
        for (k, wall) in self.walls.iter().enumerate() {
            let is_out = looks_out(wall, self.way);
            let mut ring = vec![(lines[0][k], wall.is_forward), (rails[(k + 1) % count], true), (lines[1][k], !wall.is_forward), (rails[k], false)];
            if !is_out {
                geom_model::turn_around(&mut ring);
            }
            face(wall.surface.clone(), ring, is_out);
        }
        for (own, height, is_out) in [(&lines[0], low, false), (&lines[1], high, true)] {
            let across = sub(self.corners[1], self.corners[0]);
            let place = Place::along(add(self.corners[0], scale(self.way, height)), self.way, across).expect("a wall is wide");
            face(Surface::Basic(Basic { place, kind: Kind::Plane }), own.iter().zip(&self.walls).map(|(&line, wall)| (line, wall.is_forward)).collect(), is_out);
        }
        draft.bodies.push(DraftBody { name: String::from(name), kind: BodyKind::Solid, shells: vec![sides], edges: Vec::new(), from: Vec::new() });
    }
}

/// Cuts a solid along the walls of a ring as they go on into the material, and gives the numbers of its pieces.
pub fn cut_around(draft: &mut Draft, body: usize, ring: &Ring, tolerance: f64) -> Result<Vec<usize>, Fault> {
    let name = draft.bodies[body].name.clone();
    let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
    let Some(heights) = ring.heights(draft, &sides) else {
        return Err(Fault::new(CUT_UNCLEAR, Subject::Body(body as u32), format!("the walls that go around in {} have no room beyond both ends", name)));
    };
    let mut trial = draft.clone();
    ring.build(&mut trial, heights, &format!("cut of {}", name), Subject::Body(body as u32));
    let tool = trial.bodies.len() - 1;
    let Some((next, pieces)) = part_common(&trial, body, tool, tolerance)? else {
        return Err(Fault::new(NOTHING_TO_CUT, Subject::Body(body as u32), format!("the walls that go around in {} don't go on into it", name)));
    };
    *draft = next;
    Ok(pieces)
}
