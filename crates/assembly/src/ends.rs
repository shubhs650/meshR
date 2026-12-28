//! Where sheets and wires end on other bodies. `docs/algorithms/links.md` has the method.

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::BodyKind;
use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub, unit};
use geom_model::Draft;
use section::Section;
use virtual_topo::Region;

use crate::TOUCH_UNCLEAR;
use crate::overlay::is_apart;

/// An edge of a sheet or a vertex of a wire that rests on faces of other bodies
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    /// An edge or a vertex
    pub end: Subject,
    pub faces: Vec<usize>,
    /// How far it is from them at most
    pub away: f64,
    /// A place on it
    pub at: Vector,
    /// Whether what it covers goes from one edge of the faces to another
    pub is_flush: bool,
    /// Whether a wall goes on along a face here, or lies on it, and doesn't stand on it
    pub is_flat: bool,
}

/// What faces of sheets and edges of wires stand for
pub struct Sections<'a> {
    pub of_face: &'a dyn Fn(usize) -> Option<Section>,
    pub of_edge: &'a dyn Fn(usize) -> Option<Section>,
}

/// An edge is looked at in the middle of so many pieces.
const PLACES: usize = 9;

/// The most places at which an edge is looked at for all faces under it
const MOST_PLACES: usize = 3000;

/// What is covered may end this part of its width beside an edge that it is said to reach.
const FLUSH: f64 = 0.05;

/// A wall stands on a face up to this cosine of the angle between their normals, which is that of 30 degrees. More than that, and what it covers of the face is too narrow.
const STANDS: f64 = 0.8661;

/// A place on an end, and some on the outline of what is covered there
struct Print {
    at: Vector,
    around: Vec<Vector>,
}

impl Print {
    /// The middle of what is covered, and how far it goes from there
    fn middle(&self) -> (Vector, f64) {
        let sum = self.around.iter().fold([0.0; 3], |sum, &at| add(sum, at));
        let middle = scale(sum, 1.0 / self.around.len().max(1) as f64);
        (middle, self.around.iter().map(|&at| distance(at, middle)).fold(0.0, f64::max))
    }

    /// The outline, a little inside
    fn inside(&self) -> impl Iterator<Item = Vector> + '_ {
        let middle = self.middle().0;
        self.around.iter().map(move |&at| add(middle, scale(sub(at, middle), 1.0 - FLUSH)))
    }

    /// A pipe may stand around a hole. Then the middle of its end is on nothing, and all of its wall is on something: on what, and how far from it at most.
    fn around_a_hole<'a>(&self, draft: &Draft, near: &[&'a Floor<'a>]) -> Vec<(f64, &'a Floor<'a>)> {
        let mut found: Vec<(f64, &Floor)> = Vec::new();
        for point in self.inside() {
            let on = near.iter().filter_map(|&floor| {
                let on = draft.faces[floor.face].surface.project(point);
                (on.distance <= floor.reach && floor.region.has(on.uv)).then_some((on.distance, floor))
            });
            match on.min_by(|a, b| a.0.total_cmp(&b.0)) {
                Some(under) => found.push(under),
                None => return Vec::new(),
            }
        }
        // Each face counts as far away as the worst place.
        let away = found.iter().map(|under| under.0).fold(0.0, f64::max);
        found.into_iter().map(|under| (away, under.1)).collect()
    }

    /// Whether the end of a wall stands on a face here
    fn stands_on(&self, draft: &Draft, face: usize) -> bool {
        let [from, to] = self.around[..] else { return true };
        let surface = &draft.faces[face].surface;
        let normal = surface.at(surface.project(self.at).uv).normal;
        unit(sub(to, from)).is_none_or(|across| dot(across, normal).abs() <= STANDS)
    }
}

/// A face that something may rest on
struct Floor<'a> {
    body: usize,
    face: usize,
    region: Region<'a>,
    bounds: [Vector; 2],
    /// How far away things may be that rest on it
    reach: f64,
}

impl Floor<'_> {
    /// How far a point is from the face, if that is little enough and it is within the outline
    fn distance(&self, draft: &Draft, point: Vector, reach: f64) -> Option<f64> {
        let on = draft.faces[self.face].surface.project(point);
        let is_there = on.distance <= reach && (self.region.has(on.uv) || self.rim(point) <= reach);
        is_there.then_some(on.distance)
    }

    /// How far a point is from the nearest edge of the face
    fn rim(&self, point: Vector) -> f64 {
        self.region.nearest(point).map_or(f64::INFINITY, |near| near.1.distance)
    }
}

/// What the edge of a sheet covers, at so many places: as wide as the wall is thick
fn under_edge(draft: &Draft, edge: usize, face: usize, section: &Section, places: usize) -> Vec<Print> {
    let &Section::Shell { thickness, offset } = section else { return Vec::new() };
    let (path, surface) = (&draft.edges[edge].path, &draft.faces[face].surface);
    let range = path.range();
    (0..places).map(|k| {
        let at = path.point(range.low + (range.high - range.low) * (k as f64 + 0.5) / places as f64);
        let normal = surface.at(surface.project(at).uv).normal;
        Print { at, around: [-0.5, 0.5].map(|side| add(at, scale(normal, (side - offset) * thickness))).to_vec() }
    }).collect()
}

/// The same once in each length of the wall's thickness, so that no face is missed that is wider than that along the edge. The mesh has elements of that size there, so the nodes of a
/// narrower face are on the edges that it shares with others.
fn all_under_edge(draft: &Draft, edge: usize, face: usize, section: &Section) -> Vec<Print> {
    let &Section::Shell { thickness, .. } = section else { return Vec::new() };
    let long: f64 = draft.edges[edge].path.points().windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    under_edge(draft, edge, face, section, ((long / thickness).ceil() as usize).clamp(PLACES, MOST_PLACES))
}

/// What the end of a wire covers
fn under_vertex(draft: &Draft, edge: usize, vertex: usize, section: &Section) -> Vec<Print> {
    let (at, path) = (draft.vertices[vertex].point, &draft.edges[edge].path);
    let Section::Beam { profile, direction, offset } = section else { return vec![Print { at, around: Vec::new() }] };
    let along = path.at(path.project(at).t).first;
    let second = unit(cross(along, *direction)).unwrap_or([0.0; 3]);
    let first = unit(cross(second, along)).unwrap_or([0.0; 3]);
    let place = |x: f64, y: f64| add(at, add(scale(first, offset[0] + x), scale(second, offset[1] + y)));
    let [low, high] = profile.bounds();
    let around = (0..8).map(|k| {
        let (sin, cos) = (std::f64::consts::FRAC_PI_4 * k as f64).sin_cos();
        // On the circle, or at the corners of the rectangle and between them
        let grown = |x: f64| if profile.is_round() { x } else { (x * 1.5).clamp(-1.0, 1.0) };
        let part = |x: f64, axis: usize| (low[axis] + high[axis]) / 2.0 + grown(x) * (high[axis] - low[axis]) / 2.0;
        place(part(cos, 0), part(sin, 1))
    });
    vec![Print { at, around: around.collect() }]
}

/// All free edges of sheets and free ends of wires that rest on faces of other bodies. `is_end` and `is_floor` say which ones matter, with the body of each.
/// `within` is how far away an end may be. Without it, that is the tolerance and half of a sheet's wall. Refused if an edge rests on them only in part.
pub fn ends(
    draft: &Draft, sections: &Sections, tolerance: f64, within: Option<f64>, is_end: &dyn Fn(usize, &Subject) -> bool, is_floor: &dyn Fn(usize, usize) -> bool,
) -> Result<Vec<End>, Fault> {
    let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
    draft.bodies.iter().flat_map(|body| body.shells.iter().flatten()).flat_map(|side| draft.faces[side.0].loops.iter().flatten()).for_each(|step| *uses.entry(step.0).or_default() += 1);
    let mut at_vertex: BTreeMap<usize, usize> = BTreeMap::new();
    draft.bodies.iter().flat_map(|body| &body.edges).flat_map(|&edge| draft.edges[edge].ends).for_each(|end| *at_vertex.entry(end).or_default() += 1);

    let mut all: Vec<(usize, Subject, Vec<Print>, Option<(usize, Section)>)> = Vec::new();
    for (number, body) in draft.bodies.iter().enumerate() {
        if body.kind == BodyKind::Sheet {
            for &(face, _) in body.shells.iter().flatten() {
                let Some(section) = (sections.of_face)(face) else { continue };
                for &(edge, _) in draft.faces[face].loops.iter().flatten().filter(|step| uses[&step.0] == 1) {
                    all.push((number, Subject::Edge(edge as u32), under_edge(draft, edge, face, &section, PLACES), Some((face, section.clone()))));
                }
            }
        }
        for &edge in &body.edges {
            let Some(section) = (sections.of_edge)(edge) else { continue };
            for end in draft.edges[edge].ends.into_iter().filter(|end| at_vertex[end] == 1) {
                all.push((number, Subject::Vertex(end as u32), under_vertex(draft, edge, end, &section), None));
            }
        }
    }
    all.retain(|(body, end, prints, _)| !prints.is_empty() && is_end(*body, end));
    if all.is_empty() {
        return Ok(Vec::new());
    }

    let mut floors: Vec<Floor> = Vec::new();
    for (number, body) in draft.bodies.iter().enumerate() {
        for &(face, _) in body.shells.iter().flatten().filter(|side| is_floor(number, side.0)) {
            let own = &draft.faces[face];
            let region = Region::new(draft, &own.surface, &own.loops);
            let mut points: Vec<Vector> = region.corners().copied().collect();
            points.extend(region.places(6));
            let [low, high] = points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
                [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]
            });
            let wall = match (sections.of_face)(face) {
                Some(Section::Shell { thickness, offset }) => thickness * (0.5 + offset.abs()),
                _ => 0.0,
            };
            let reach = within.unwrap_or(tolerance + 1.01 * wall);
            // A curved face goes a little further than places on it.
            let room = reach + if points.is_empty() { 0.0 } else { 0.1 * distance(low, high) };
            floors.push(Floor { body: number, face, region, bounds: [low.map(|x| x - room), high.map(|x| x + room)], reach });
        }
    }

    let mut found = Vec::new();
    for (body, end, prints, wall) in all {
        let near: Vec<&Floor> = floors.iter().filter(|floor| floor.body != body && prints.iter().any(|print| !is_apart(&[print.at, print.at], &floor.bounds))).collect();
        let mut faces: BTreeSet<usize> = BTreeSet::new();
        let (mut away, mut missing, mut there) = (0.0f64, None, None);
        for print in &prints {
            let mut under: Vec<(f64, &Floor)> = near.iter().filter_map(|&floor| Some((floor.distance(draft, print.at, floor.reach)?, floor))).collect();
            if under.is_empty() && matches!(end, Subject::Vertex(_)) {
                under = print.around_a_hole(draft, &near);
            }
            match under.iter().map(|under| under.0).min_by(f64::total_cmp) {
                Some(least) => {
                    there = there.or(Some(print.at));
                    away = away.max(least);
                    faces.extend(under.iter().map(|under| under.1.face));
                }
                None => missing = missing.or(Some(print.at)),
            }
        }
        let Some(at) = there else { continue };
        if let Some(missing) = missing {
            let detail = String::from("this edge rests on another body in one part, and not in another. A tolerance after `within` or a cut there may help");
            return Err(Fault::new(TOUCH_UNCLEAR, end, detail).at(missing));
        }
        // What it covers says which faces those are. A line along an edge would be on both sides of it.
        let mut covered: BTreeSet<usize> = BTreeSet::new();
        let further = match (&end, &wall) {
            (Subject::Edge(edge), Some((face, section))) => all_under_edge(draft, *edge as usize, *face, section),
            _ => Vec::new(),
        };
        for print in prints.iter().chain(&further).filter(|print| !print.around.is_empty()) {
            let (middle, wide) = print.middle();
            for point in [middle].into_iter().chain(print.inside()) {
                let under = floors.iter().filter(|floor| floor.body != body && !is_apart(&[print.at, print.at], &floor.bounds)).filter_map(|floor| {
                    let on = draft.faces[floor.face].surface.project(point);
                    (on.distance <= floor.reach + 0.5 * wide && floor.region.has(on.uv)).then_some((on.distance, floor.face))
                });
                covered.extend(under.min_by(|a, b| a.0.total_cmp(&b.0)).map(|found| found.1));
            }
        }
        if !covered.is_empty() {
            faces = covered;
        }
        let near: Vec<&Floor> = floors.iter().filter(|floor| floor.body != body && (faces.contains(&floor.face) || near.iter().any(|known| known.face == floor.face))).collect();
        let is_flush = prints.iter().all(|print| {
            let wide = print.middle().1;
            !print.around.is_empty() && print.around.iter().all(|&point| near.iter().any(|floor| faces.contains(&floor.face) && floor.rim(point) <= away + FLUSH * wide))
        });
        let is_flat = prints.iter().any(|print| {
            let mut under = near.iter().filter(|floor| faces.contains(&floor.face) && floor.distance(draft, print.at, floor.reach).is_some()).peekable();
            under.peek().is_some() && under.all(|floor| !print.stands_on(draft, floor.face))
        });
        found.push(End { end, faces: faces.into_iter().collect(), away, at, is_flush, is_flat });
    }
    Ok(found)
}
