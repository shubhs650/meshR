//! Draws the edges within one end of a solid on the other end, across from where they are. `docs/algorithms/across.md` has the method.

use std::collections::{BTreeMap, BTreeSet};

use assembly::draw_on;
use geom_api::ACROSS;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::{Curve, Onto, Path, SplineCurve, Surface};
use virtual_topo::Region;

use crate::decompose::is_same;

/// The least angle that a face may have in a corner at a line that was drawn, in degrees, unless a face at the line that it comes from has one like it
const NARROW: f64 = 30.0;

/// An edge of a draft to be drawn on some faces
#[derive(Clone, Debug)]
pub(crate) struct Drawn {
    pub edge: usize,
    pub faces: Vec<usize>,
    /// Where it belongs there: places from its start to its end, or once around
    pub places: Vec<Vector>,
}

/// How often the directions of a curve are set right. Each time what they are off is less than half.
const ROUNDS: usize = 50;

/// The cubic spline through places at equal steps, which bends evenly over each of them
fn through(places: &[Vector], is_closed: bool) -> Option<Path> {
    let last = places.len() - 1;
    // Three times the step from the place before to the one after
    let wide = |before: usize, after: usize| scale(sub(places[after], places[before]), 3.0);
    let mut ways: Vec<Vector> = vec![[0.0; 3]; last + 1];
    for _ in 0..ROUNDS {
        for k in 0..=last {
            ways[k] = match k {
                0 if is_closed => scale(sub(add(wide(0, 1), wide(last - 1, last)), add(ways[last - 1], ways[1])), 0.25),
                0 => scale(sub(wide(0, 1), ways[1]), 0.5),
                _ if k == last && is_closed => ways[0],
                _ if k == last => scale(sub(wide(last - 1, last), ways[last - 1]), 0.5),
                _ => scale(sub(wide(k - 1, k + 1), add(ways[k - 1], ways[k + 1])), 0.25),
            };
        }
    }
    let mut points = vec![places[0]];
    let mut knots = vec![0.0; 4];
    for k in 0..last {
        points.extend([add(places[k], scale(ways[k], 1.0 / 3.0)), sub(places[k + 1], scale(ways[k + 1], 1.0 / 3.0)), places[k + 1]]);
        knots.extend([(k + 1) as f64; 3]);
    }
    knots.push(last as f64);
    Some(Path::new(Curve::Spline(SplineCurve::new(3, knots, &points, None)?), [0.0, last as f64], is_closed))
}

/// The points of a surface that are nearest to those of a path, if these are the places where it belongs, and otherwise a curve through the places
pub(crate) fn onto(path: &Path, surface: &Surface, places: &[Vector], tolerance: f64) -> Option<Path> {
    let range = path.range();
    let nearest = |path: &Path, near: f64| {
        let limits = [path.range().low, path.range().high];
        let on = Path::new(Curve::Onto(Box::new(Onto { curve: path.curve().clone(), surface: surface.clone() })), limits, range.period.is_some());
        on.plain(near).or_else(|| on.spline(near))
    };
    let is_there = |straight: &Path, (k, at): (usize, &Vector)| {
        let is_end = range.period.is_none() && (k == 0 || k + 1 == places.len());
        let there = if is_end { straight.point(if k == 0 { straight.range().low } else { straight.range().high }) } else { straight.project(*at).point };
        distance(there, *at) <= 0.5 * tolerance
    };
    let straight = nearest(path, 1e-3 * tolerance).filter(|straight| places.iter().enumerate().all(|place| is_there(straight, place)));
    straight.or_else(|| nearest(&through(places, range.period.is_some())?, 0.1 * tolerance))
}

/// The faces of a list that are on one surface and have a line on them. None if it goes over to another one.
fn below(draft: &Draft, regions: &BTreeMap<usize, Region>, line: &Drawn, near: f64) -> Option<Vec<usize>> {
    // It may end on an edge between two faces, and a place on such an edge may be in none of them.
    let on: Vec<usize> = line.places[1..line.places.len() - 1].iter().filter_map(|&at| {
        let there = line.faces.iter().map(|&face| (face, draft.faces[face].surface.project(at))).filter(|(face, there)| regions[face].has(there.uv));
        Some(there.min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))?.0)
    }).collect();
    let first = *on.first()?;
    let own = &draft.faces[first].surface;
    let is_with = |other: usize| {
        let paths: Vec<Path> = draft.faces[other].loops.iter().flatten().map(|step| draft.edges[step.0].path.clone()).collect();
        other == first || is_same(&draft.faces[other].surface, own, &paths, near)
    };
    let faces: Vec<usize> = line.faces.iter().copied().filter(|&other| is_with(other)).collect();
    on.iter().all(|other| faces.contains(other)).then_some(faces)
}

/// Draws lines on the faces that they name. None if one of them can't be there.
pub(crate) fn draw_lines(draft: &mut Draft, lines: &[Drawn], tolerance: f64) -> Option<()> {
    let targets: Vec<Vec<usize>> = {
        let regions: BTreeMap<usize, Region> = lines.iter().flat_map(|line| &line.faces).collect::<BTreeSet<&usize>>().into_iter().map(|&face| {
            (face, Region::new(draft, &draft.faces[face].surface, &draft.faces[face].loops))
        }).collect();
        lines.iter().map(|line| below(draft, &regions, line, tolerance)).collect::<Option<_>>()?
    };
    // What lies beside the solid may have such a corner, and then no line can do without it.
    let is_line = |edge: usize| lines.iter().any(|line| line.edge == edge);
    let rings = (0..draft.faces.len()).flat_map(|face| draft.faces[face].loops.iter().map(move |ring| (face, ring)));
    let known = rings.filter(|(_, ring)| ring.iter().any(|step| is_line(step.0))).map(|(face, ring)| narrowest(draft, face, ring, &is_line));
    let least = NARROW.min(known.fold(f64::INFINITY, f64::min) - 1.0);
    let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
    let mut groups: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    for (line, faces) in lines.iter().zip(targets) {
        let surface = draft.faces[faces[0]].surface.clone();
        let own = draft.edges[line.edge].clone();
        let path = onto(&own.path, &surface, &line.places, tolerance)?;
        let limits = [path.range().low, path.range().high];
        let new = [0, 1].map(|k| {
            *vertices.entry(own.ends[k]).or_insert_with(|| {
                let name = format!("{}{}", ACROSS, draft.vertices[own.ends[k]].name);
                draft.vertices.push(DraftVertex { name, point: path.point(limits[k]), from: Vec::new() });
                draft.vertices.len() - 1
            })
        });
        let number = draft.edges.len();
        let off = [0, 1].map(|k| distance(draft.vertices[new[k]].point, path.point(limits[k]))).into_iter().fold(0.0, f64::max);
        if off > tolerance {
            return None;
        }
        draft.edges.push(DraftEdge { name: format!("{}{}", ACROSS, own.name), ends: new, path, off, from: Vec::new(), length: None });
        match groups.iter_mut().find(|group| group.0 == faces) {
            Some(group) => group.1.push(number),
            None => groups.push((faces, vec![number])),
        }
    }
    let old = draft.faces.len();
    for (faces, lines) in groups {
        draw_on(draft, &faces, &lines, tolerance).ok()?;
        // Lines that cross others at a flat angle, or nearly touch them, leave no room for elements.
        let parts = faces.into_iter().chain(old..draft.faces.len());
        let is_new = |edge: usize| draft.edges[edge].name.starts_with(ACROSS);
        if parts.flat_map(|face| draft.faces[face].loops.iter().map(move |ring| (face, ring))).any(|(face, ring)| narrowest(draft, face, ring, &is_new) < least) {
            return None;
        }
    }
    Some(())
}

/// The narrowest corner of a loop of a face at some edges, in degrees
fn narrowest(draft: &Draft, face: usize, ring: &[(usize, bool)], counts: &dyn Fn(usize) -> bool) -> f64 {
    let surface = &draft.faces[face].surface;
    // Which way a loop goes at an end of one of its edges
    let way = |(edge, is_forward): (usize, bool), is_start: bool| {
        let path = &draft.edges[edge].path;
        let range = path.range();
        let on = path.at(if is_forward == is_start { range.low } else { range.high });
        (on.point, scale(on.first, if is_forward { 1.0 } else { -1.0 }))
    };
    let corners = (0..ring.len()).filter_map(|k| {
        let [one, other] = [ring[(k + ring.len() - 1) % ring.len()], ring[k]];
        if ring.len() == 1 || !counts(one.0) && !counts(other.0) {
            return None;
        }
        let ((at, before), (_, after)) = (way(one, false), way(other, true));
        let normal = surface.at(surface.project(at).uv).normal;
        Some(180.0 - dot(cross(before, after), normal).atan2(dot(before, after) * length(normal)).to_degrees())
    });
    corners.fold(f64::INFINITY, f64::min)
}
