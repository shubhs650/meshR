//! Cuts a solid into layers that are straight prisms, and carries the lines on each end of one over to its other end. `docs/algorithms/layers.md`
//! has the method.

use std::collections::BTreeMap;

use assembly::{draw_on, is_free_ring, tolerance_of};
use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use prep::Work;
use virtual_topo::{Deviation, split_edge, split_ring};

use crate::decompose::{EVEN, INNER, angle_at};
use crate::lines::middle;
use crate::steps::sides;
use crate::{Cut, NO_CUTS, NOT_PARTED, NOTHING_TO_CUT, cut};

/// A flat face is square to the direction if the sine of the angle between that and its normal is less than this.
const SQUARE: f64 = 1e-6;

/// The most cuts of one solid
const MOST: usize = 200;

/// How high a point is
fn height(way: Vector, at: Vector) -> f64 {
    dot(at, way)
}

/// If a face is flat and square to the direction: how high it is, and whether its normal is along the direction
fn level(draft: &Draft, face: usize, way: Vector) -> Option<(f64, bool)> {
    let own = &draft.faces[face];
    let Surface::Basic(Basic { place, kind: Kind::Plane }) = &own.surface else { return None };
    if length(cross(place.z, way)) > SQUARE {
        return None;
    }
    let &(edge, _) = own.loops.first()?.first()?;
    let path = &draft.edges[edge].path;
    Some((height(way, path.point(path.range().low)), dot(place.z, way) > 0.0))
}

/// The edges of a flat face that have an inner corner
fn inner_edges(draft: &Draft, sides: &[(usize, bool)], face: usize) -> Vec<usize> {
    let edges = draft.faces[face].loops.iter().flatten().map(|step| step.0);
    edges.filter(|&edge| angle_at(draft, sides, edge).is_some_and(|found| found.0 >= INNER)).collect()
}

/// The directions along which a solid may be made of layers: the normals of flat faces that have an inner corner on their outline, those with the most
/// such edges first, and then those of other flat faces along which one side goes over into another
pub(crate) fn directions(draft: &Draft, body: usize) -> Vec<Vector> {
    let sides = sides(draft, body);
    let mut found: Vec<(Vector, usize)> = Vec::new();
    for &(face, _) in &sides {
        let Surface::Basic(Basic { place, kind: Kind::Plane }) = &draft.faces[face].surface else { continue };
        let count = inner_edges(draft, &sides, face).len();
        match found.iter_mut().find(|known| length(cross(known.0, place.z)) <= SQUARE) {
            Some(known) => known.1 += count,
            None => found.push((place.z, count)),
        }
    }
    let near = 1e-7 * size(draft, &sides);
    found.retain(|&(way, count)| count > 0 || level_edge(draft, &sides, way, near).is_some());
    found.sort_by_key(|known| std::cmp::Reverse(known.1));
    found.into_iter().map(|known| known.0).collect()
}

/// Any direction square to another one
fn across(way: Vector) -> Vector {
    let least = (0..3).min_by(|&a, &b| way[a].abs().total_cmp(&way[b].abs())).expect("there are three");
    let mut x = [0.0; 3];
    x[least] = 1.0;
    unit(cross(way, x)).expect("they aren't along each other")
}

/// The longest side of the box around a solid's vertices and the points of its edges
fn size(draft: &Draft, sides: &[(usize, bool)]) -> f64 {
    let points = sides.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).flat_map(|step| draft.edges[step.0].path.points());
    let [low, high] = points.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]);
    (0..3).map(|k| high[k] - low[k]).fold(0.0, f64::max)
}

/// The lowest edges between two faces at the side that stay at one height and don't go over into each other smoothly, and that height
fn level_edge(draft: &Draft, sides: &[(usize, bool)], way: Vector, near: f64) -> Option<(f64, Vec<usize>)> {
    let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
    for &(face, _) in sides.iter().filter(|side| level(draft, side.0, way).is_none()) {
        draft.faces[face].loops.iter().flatten().for_each(|step| *uses.entry(step.0).or_default() += 1);
    }
    let mut found: Vec<(f64, usize)> = uses.into_iter().filter(|own| own.1 == 2).filter_map(|(edge, _)| {
        let heights = draft.edges[edge].path.points().into_iter().map(|at| height(way, at));
        let [low, high] = heights.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], at| [low.min(at), high.max(at)]);
        let is_corner = || angle_at(draft, sides, edge).is_some_and(|found| (found.0 - 180.0).abs() >= EVEN);
        (high - low <= near && is_corner()).then_some((low, edge))
    }).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let low = found.first()?.0;
    Some((low, found.into_iter().filter(|own| own.0 - low <= near).map(|own| own.1).collect()))
}

/// Cuts a solid along its ends with inner corners until there is none left, and gives the pieces.
fn cut_levels(draft: &mut Draft, body: usize, way: Vector) -> Result<Vec<usize>, Fault> {
    let mut open = vec![body];
    let mut done = Vec::new();
    let mut count = 0;
    while let Some(body) = open.pop() {
        let sides = sides(draft, body);
        let ends = || sides.iter().filter_map(|&(face, _)| Some((face, level(draft, face, way)?.0)));
        // From flat ends first. What is left is cut where one side goes over into another, as where a hole begins to widen.
        let near = 1e-7 * size(draft, &sides);
        let flat = ends().map(|(face, high)| (high, inner_edges(draft, &sides, face))).find(|found| !found.1.is_empty());
        let (high, own) = match flat.or_else(|| level_edge(draft, &sides, way, near)) {
            Some(found) => found,
            None => {
                done.push(body);
                continue;
            }
        };
        count += 1;
        if count > MOST {
            let detail = format!("{} has more than {} layers", draft.bodies[body].name, MOST);
            return Err(Fault::new(NO_CUTS, Subject::Body(body as u32), detail));
        }
        let at = draft.edges[own[0]].path.point(draft.edges[own[0]].path.range().low);
        let place = Place::along(at, way, across(way)).expect("the other direction is square to it");
        let surface = Surface::Basic(Basic { place, kind: Kind::Plane });
        let mut edges: Vec<usize> = ends().filter(|end| (end.1 - high).abs() <= near).flat_map(|end| inner_edges(draft, &sides, end.0)).collect();
        edges.extend(own);
        edges.sort();
        edges.dedup();
        let mut trial = draft.clone();
        let pieces = match cut(&mut trial, body, &Cut { edges, ..Cut::through(surface.clone()) }) {
            Err(fault) if [NOT_PARTED, NOTHING_TO_CUT].contains(&fault.reason) => {
                trial = draft.clone();
                cut(&mut trial, body, &Cut::through(surface))?
            }
            other => other?,
        };
        *draft = trial;
        open.extend(pieces);
    }
    Ok(done)
}

/// Whether a line that ends at a sloped side is led on to that side at the other end, where the solid is wider
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lead {
    Never,
    Always,
    /// Always, and there was such a line
    Did,
}

/// A straight prism: its faces at the bottom and the top, and how high these are. None if a solid's ends are at more than two heights.
struct Prism {
    body: usize,
    ends: [Vec<usize>; 2],
    heights: [f64; 2],
}

impl Prism {
    fn of(draft: &Draft, body: usize, way: Vector, near: f64) -> Option<Prism> {
        let mut ends = [Vec::new(), Vec::new()];
        let mut heights: [Option<f64>; 2] = [None; 2];
        for (face, is_out) in sides(draft, body) {
            let Some((high, is_along)) = level(draft, face, way) else { continue };
            let end = if is_along == is_out { 1 } else { 0 };
            if (*heights[end].get_or_insert(high) - high).abs() > near {
                return None;
            }
            ends[end].push(face);
        }
        let [Some(low), Some(high)] = heights else { return None };
        (high > low).then_some(Prism { body, ends, heights: [low, high] })
    }

    /// The edges between two faces of one end
    fn lines(&self, draft: &Draft, end: usize) -> Vec<usize> {
        let mut uses: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &face in &self.ends[end] {
            draft.faces[face].loops.iter().flatten().for_each(|step| uses.entry(step.0).or_default().push(face));
        }
        uses.into_iter().filter(|(_, faces)| matches!(faces[..], [one, other] if one != other)).map(|own| own.0).collect()
    }

    /// Draws the lines of one end on the other one. The largest distance that something moved comes back.
    fn carry(&self, draft: &mut Draft, way: Vector, from: usize, tolerance: f64, leads_on: &mut Lead) -> Result<Deviation, Fault> {
        let to = 1 - from;
        let by = scale(way, self.heights[to] - self.heights[from]);
        let there = self.lines(draft, to);
        // What is there already
        let is_there = |edge: usize| {
            let path = &draft.edges[edge].path;
            let at = add(path.point(middle(path)), by);
            let ends = draft.edges[edge].ends.map(|end| add(draft.vertices[end].point, by));
            there.iter().any(|&other| {
                let others = draft.edges[other].ends.map(|end| draft.vertices[end].point);
                let is_near = |a: usize, b: usize| distance(ends[a], others[b]) <= tolerance;
                let is_ring = path.range().period.is_some() && draft.edges[other].path.range().period.is_some();
                (is_ring || is_near(0, 0) && is_near(1, 1) || is_near(0, 1) && is_near(1, 0)) && draft.edges[other].path.project(at).distance <= tolerance
            })
        };
        let lines: Vec<usize> = self.lines(draft, from).into_iter().filter(|&edge| !is_there(edge)).collect();
        if lines.is_empty() {
            return Ok(Deviation::default());
        }
        let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
        let mut copies = Vec::new();
        for line in lines {
            let own = draft.edges[line].clone();
            let mut path = moved(&own.path, by, tolerance).ok_or_else(|| {
                let detail = format!("{} has no form that can be moved", own.name);
                Fault::new(crate::CUT_UNCLEAR, Subject::Edge(line as u32), detail).at(own.path.point(middle(&own.path)))
            })?;
            let mut ends = own.ends;
            for (k, old) in own.ends.into_iter().enumerate() {
                let copy = add(draft.vertices[old].point, by);
                // It is one line with what leads on, because it is one on the other end.
                let on = if *leads_on == Lead::Never { None } else { self.wider(draft, way, from, old, tolerance) };
                if let Some(at) = on {
                    *leads_on = Lead::Did;
                    let straight = Path::new(Curve::Line { start: copy, direction: sub(at, copy) }, [0.0, 1.0], false);
                    path = if k == 0 { Path::joined(&[(&straight, false), (&path, true)], false) } else { Path::joined(&[(&path, true), (&straight, true)], false) };
                }
                ends[k] = *vertices.entry(old).or_insert_with(|| {
                    draft.vertices.push(DraftVertex { point: on.unwrap_or(copy), from: Vec::new(), ..draft.vertices[old].clone() });
                    draft.vertices.len() - 1
                });
            }
            copies.push(draft.edges.len());
            draft.edges.push(DraftEdge { ends, path, from: Vec::new(), length: None, ..own });
        }
        draw_on(draft, &self.ends[to], &copies, tolerance)
    }

    /// The edges of a face at the side that are on the outline of an end
    fn rim(&self, draft: &Draft, face: usize, end: usize) -> Vec<usize> {
        let on = |edge: usize| self.ends[end].iter().any(|&own| draft.faces[own].loops.iter().flatten().any(|step| step.0 == edge));
        draft.faces[face].loops.iter().flatten().map(|step| step.0).filter(|&edge| on(edge)).collect()
    }

    /// Where a line that ends at a sloped side has to go on to on the other end, if the solid is wider there
    fn wider(&self, draft: &Draft, way: Vector, from: usize, vertex: usize, tolerance: f64) -> Option<Vector> {
        let to = 1 - from;
        let by = scale(way, self.heights[to] - self.heights[from]);
        let at = draft.vertices[vertex].point;
        sides(draft, self.body).into_iter().filter(|side| self.ends.iter().all(|end| !end.contains(&side.0))).find_map(|(face, is_out)| {
            if !self.rim(draft, face, from).iter().any(|&edge| draft.edges[edge].ends.contains(&vertex)) {
                return None;
            }
            let surface = &draft.faces[face].surface;
            let normal = unit(surface.at(surface.project(at).uv).normal)?;
            // The way out leads back where the solid gets wider.
            if dot(normal, by) * if is_out { 1.0 } else { -1.0 } >= -SQUARE * length(by) {
                return None;
            }
            let there = self.rim(draft, face, to).into_iter().map(|edge| draft.edges[edge].path.project(add(at, by)));
            there.min_by(|a, b| a.distance.total_cmp(&b.distance)).filter(|found| found.distance > 2.0 * tolerance).map(|found| found.point)
        })
    }

    /// Gives the outline of one end a corner at each corner of the other end's outline, where that has none: along each side the same number of edges
    /// has to run below and above.
    fn carry_corners(&self, draft: &mut Draft, way: Vector, from: usize, tolerance: f64) -> Result<(), Fault> {
        let to = 1 - from;
        let by = scale(way, self.heights[to] - self.heights[from]);
        for (face, _) in sides(draft, self.body) {
            if self.ends.iter().any(|end| end.contains(&face)) {
                continue;
            }
            let [below, mut pieces] = [from, to].map(|end| self.rim(draft, face, end));
            let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
            below.iter().filter(|&&edge| !is_free_ring(draft, edge)).flat_map(|&edge| draft.edges[edge].ends).for_each(|end| *uses.entry(end).or_default() += 1);
            for corner in uses.into_iter().filter(|own| own.1 == 2).map(|own| own.0) {
                let at = add(draft.vertices[corner].point, by);
                let nearest = pieces.iter().map(|&edge| (edge, draft.edges[edge].path.project(at))).min_by(|a, b| a.1.distance.total_cmp(&b.1.distance));
                let Some((edge, found)) = nearest else { continue };
                if is_free_ring(draft, edge) {
                    split_ring(draft, edge, found.t, None)?;
                } else if draft.edges[edge].ends.iter().all(|&end| distance(draft.vertices[end].point, found.point) > 2.0 * tolerance) {
                    pieces.push(split_edge(draft, edge, found.t, None)?.0);
                }
            }
        }
        Ok(())
    }
}

fn moved(path: &Path, by: Vector, tolerance: f64) -> Option<Path> {
    let spline = match path.curve() {
        Curve::Crossing(_) | Curve::Straight(_) | Curve::Onto(_) | Curve::Chain(_) => Some(path.spline(1e-3 * tolerance)?),
        _ => None,
    };
    let path = spline.as_ref().unwrap_or(path);
    let range = path.range();
    Some(Path::new(path.curve().moved(&Place::at(by), 1.0), [range.low, range.high], range.period.is_some()))
}

/// Cuts a solid of a draft into layers square to a direction, and gives them the same lines on both ends.
pub(crate) fn layers(draft: &mut Draft, body: usize, way: Vector, tolerance: f64, leads_on: &mut Lead) -> Result<Deviation, Fault> {
    let name = draft.bodies[body].name.clone();
    let way = unit(way).ok_or_else(|| Fault::new(NOTHING_TO_CUT, Subject::Request, String::from("the direction has no length")))?;
    let pieces = cut_levels(draft, body, way)?;
    let mut prisms: Vec<(usize, Option<Prism>)> = pieces.into_iter().map(|piece| (piece, Prism::of(draft, piece, way, tolerance))).collect();
    let low = |prism: &Option<Prism>| prism.as_ref().map_or(f64::INFINITY, |prism| prism.heights[0]);
    prisms.sort_by(|a, b| low(&a.1).total_cmp(&low(&b.1)).then(a.0.cmp(&b.0)));
    let numbers: Vec<usize> = prisms.iter().map(|own| own.0).collect();
    if let [(_, only)] = &prisms[..] {
        if only.as_ref().is_none_or(|prism| (0..2).all(|end| prism.lines(draft, end).is_empty())) {
            let detail = format!("no flat face of {} square to the direction has an inner corner on its outline", name);
            return Err(Fault::new(NOTHING_TO_CUT, Subject::Body(body as u32), detail));
        }
    }
    let mut worst = Deviation::default();
    // Down and up again. What is drawn on one solid is on its neighbours as well, so each looks up its faces anew.
    let count = numbers.len();
    for (place, from) in (0..count).rev().map(|place| (place, 1)).chain((0..count).map(|place| (place, 0))) {
        if let Some(prism) = Prism::of(draft, numbers[place], way, tolerance) {
            worst = worst.or(prism.carry(draft, way, from, tolerance, leads_on)?);
        }
        // Its ends may have more faces now.
        if let Some(prism) = Prism::of(draft, numbers[place], way, tolerance) {
            prism.carry_corners(draft, way, from, tolerance)?;
        }
    }
    Ok(worst)
}

/// Cuts solids into layers by one step of the work, and is refused if none of them has any.
pub fn cut_layers(work: &mut Work, bodies: &[usize], way: Vector) -> Result<(), Fault> {
    let tolerance = tolerance_of(work.model());
    work.apply("cut into layers", &mut |draft| {
        let mut missed = None;
        let mut worst: Option<Deviation> = None;
        for &body in bodies {
            let mut trial = draft.clone();
            match layers(&mut trial, body, way, tolerance, &mut Lead::Always) {
                Ok(deviation) => {
                    *draft = trial;
                    worst = Some(worst.take().unwrap_or_default().or(deviation));
                }
                Err(fault) if fault.reason == NOTHING_TO_CUT => missed = Some(fault),
                Err(fault) => return Err(fault),
            }
        }
        match (worst, missed) {
            (None, Some(fault)) => Err(fault),
            (worst, _) => Ok(worst.unwrap_or_default()),
        }
    })?;
    Ok(())
}
