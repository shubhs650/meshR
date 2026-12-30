//! New faces of straight lines between two rows of edges, across a wall. `docs/algorithms/cut-from.md` has the method.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, distance, dot, length, scale, sub, unit};
use geom_model::{Draft, DraftEdge};
use geom_shape::{Curve, Path, Surface};
use virtual_topo::{Region, divide_face};

use crate::decompose::Corner;
use crate::lines::middle;
use crate::pieces::{Panel, part, part_edge};
use crate::ruled::ruled;
use crate::steps::sides;
use crate::{CUT_UNCLEAR, NOTHING_TO_CUT};

/// How near to the edges the faces go, as a part of the size of the solid
const EXACT: f64 = 1e-7;

/// The least angle between the lines and the faces beside their ends, in degrees. Whoever takes the cut has to see whether its pieces are any good.
const SHARP: f64 = 10.0;

/// Where a search looks for walls, the lines are at most this part of the first row's length.
pub(crate) const WIDE: f64 = 0.25;

/// A line may end at a vertex that is this near to where it should, as a part of the line, so that no short edges come of it.
const SNAP: f64 = 0.1;

/// A row has a corner where it turns by more than this, in radians: 20 degrees.
const CORNER: f64 = 0.35;

/// At how many places along each face it is seen whether the lines run through the material alone
const PLACES: usize = 6;

/// Edges that follow one another, each with whether the row runs as it does. A place on a row is the number of the edge, and the part of that edge before it.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    steps: Vec<(usize, bool)>,
    closes: bool,
    /// Whether it is an edge that closes without a vertex that others need
    is_free: bool,
}

/// Whether an edge closes and nothing else needs the vertex where it starts
fn is_free(draft: &Draft, edge: usize) -> bool {
    let [start, end] = draft.edges[edge].ends;
    let is_other = |other: usize| other != edge && draft.edges[other].ends.contains(&start);
    start == end && draft.edges[edge].path.range().period.is_some() && !(0..draft.edges.len()).any(is_other) && !draft.faces.iter().any(|face| face.inner.contains(&start))
}

impl Row {
    fn new(draft: &Draft, steps: Vec<(usize, bool)>, closes: bool) -> Row {
        let is_free = matches!(steps[..], [(edge, _)] if is_free(draft, edge));
        Row { steps, closes, is_free }
    }

    pub(crate) fn edges(&self) -> BTreeSet<usize> {
        self.steps.iter().map(|step| step.0).collect()
    }

    pub(crate) fn closes(&self) -> bool {
        self.closes
    }

    fn turned(&self) -> Row {
        Row { steps: self.steps.iter().rev().map(|&(edge, is_forward)| (edge, !is_forward)).collect(), ..*self }
    }

    fn count(&self) -> f64 {
        self.steps.len() as f64
    }

    /// The places of its vertices
    fn vertices(&self) -> Vec<usize> {
        if self.is_free { Vec::new() } else { (0..self.steps.len() + usize::from(!self.closes)).collect() }
    }

    fn vertex(&self, draft: &Draft, at: usize) -> usize {
        let end = |k: usize, is_start: bool| {
            let (edge, is_forward) = self.steps[k];
            draft.edges[edge].ends[usize::from(is_forward != is_start)]
        };
        if at < self.steps.len() { end(at, true) } else if self.closes { end(0, true) } else { end(at - 1, false) }
    }

    /// The parameter on an edge of the row, by the part of it that comes before
    fn parameter(&self, draft: &Draft, step: usize, part: f64) -> f64 {
        let (edge, is_forward) = self.steps[step];
        let range = draft.edges[edge].path.range();
        range.low + (range.high - range.low) * if is_forward { part } else { 1.0 - part }
    }

    /// The point at a place on an edge of the row, and how it moves with the part
    fn on(&self, draft: &Draft, step: usize, part: f64) -> (Vector, Vector) {
        let (edge, is_forward) = self.steps[step];
        let path = &draft.edges[edge].path;
        let range = path.range();
        let on = path.at(self.parameter(draft, step, part));
        (on.point, scale(on.first, (range.high - range.low) * if is_forward { 1.0 } else { -1.0 }))
    }

    /// Of a place, the number of the edge that ends or starts there, and the part of it
    fn split(&self, place: f64, is_after: bool) -> Option<(usize, f64)> {
        let count = self.steps.len();
        let whole = place.floor();
        let (step, part) = if is_after || place > whole { (whole as usize, place - whole) } else if whole > 0.0 { (whole as usize - 1, 1.0) } else { (count, 1.0) };
        match (is_after, self.closes) {
            (_, _) if step < count => Some((step, part)),
            (true, true) => Some((step - count, part)),
            (false, true) => Some((count - 1, part)),
            _ => None,
        }
    }

    fn point(&self, draft: &Draft, place: f64) -> Vector {
        let (step, part) = self.split(place, true).or_else(|| self.split(place, false)).expect("a place on the row");
        self.on(draft, step, part).0
    }

    /// The directions of the row before and after a place
    fn ways(&self, draft: &Draft, place: f64) -> [Option<Vector>; 2] {
        [false, true].map(|is_after| self.split(place, is_after).and_then(|(step, part)| unit(self.on(draft, step, part).1)))
    }

    /// How it runs on at a vertex: the mean of both directions, and how far it turns there. An open end counts as turning all the way.
    fn turn(&self, draft: &Draft, vertex: usize) -> Option<(Vector, f64)> {
        match self.ways(draft, vertex as f64) {
            [Some(before), Some(after)] => Some((unit(add(before, after))?, dot(before, after).clamp(-1.0, 1.0).acos())),
            [Some(way), None] | [None, Some(way)] => Some((way, f64::INFINITY)),
            _ => None,
        }
    }

    /// The place nearest to a point, and how far that is
    fn nearest(&self, draft: &Draft, point: Vector) -> (f64, f64) {
        let on = self.steps.iter().enumerate().map(|(step, &(edge, is_forward))| {
            let path = &draft.edges[edge].path;
            let (range, on) = (path.range(), path.project(point));
            let part = (on.t - range.low) / (range.high - range.low);
            let part = if range.period.is_some() { part.rem_euclid(1.0) } else { part };
            (step as f64 + if is_forward { part } else { 1.0 - part }, on.distance)
        });
        on.min_by(|a, b| a.1.total_cmp(&b.1)).expect("a row has edges")
    }

    pub(crate) fn long(&self, draft: &Draft) -> f64 {
        let own = |edge: usize| draft.edges[edge].path.points().windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>();
        self.steps.iter().map(|step| own(step.0)).sum()
    }

    /// The place to which a straight line leads from a point, so that it leans equally to a direction there and to the row. At a corner of the row that may be so for some
    /// direction between those on both sides.
    fn across(&self, draft: &Draft, from: Vector, way: Vector) -> Option<f64> {
        const STEPS: f64 = 8.0;
        let lean = |(step, part): (usize, f64)| {
            let (point, first) = self.on(draft, step, part);
            Some(dot(sub(point, from), add(way, unit(first)?)))
        };
        let count = self.count();
        let (mut place, wide) = self.nearest(draft, from);
        for _ in 0..(8.0 * STEPS) as usize {
            let [before, after] = [false, true].map(|is_after| self.split(place, is_after));
            let leans = [before.map_or(Some(f64::NEG_INFINITY), lean)?, after.map_or(Some(f64::INFINITY), lean)?];
            if leans[0] <= 0.0 && leans[1] >= 0.0 {
                return Some(place);
            }
            let is_ahead = leans[1] < 0.0;
            let (step, part) = if is_ahead { after? } else { before? };
            let by = wide / STEPS / length(self.on(draft, step, part).1);
            let next = if is_ahead { (part + by).min(1.0) } else { (part - by).max(0.0) };
            if (lean((step, next))? >= 0.0) == is_ahead {
                let (mut low, mut high) = if is_ahead { (part, next) } else { (next, part) };
                for _ in 0..60 {
                    let half = (low + high) / 2.0;
                    if lean((step, half))? < 0.0 { low = half } else { high = half }
                }
                return Some((step as f64 + high) % if self.closes { count } else { f64::INFINITY });
            }
            place = step as f64 + next;
            if self.closes && place >= count {
                place -= count;
            }
        }
        None
    }

    /// The edge from one place to the next vertex or a place before it, in the direction of the edge itself
    fn between(&self, draft: &Draft, start: f64, end: f64) -> Option<Side> {
        let (step, from) = self.split(start, true)?;
        let to = if end > start { end - step as f64 } else { end + self.count() - step as f64 };
        if to > 1.0 + if self.is_free { 1.0 } else { 0.0 } {
            return None;
        }
        let (edge, is_forward) = self.steps[step];
        let range = draft.edges[edge].path.range();
        let at = |part: f64| range.low + (range.high - range.low) * part;
        let mut ends = if is_forward { [from, to] } else { [1.0 - to, 1.0 - from] };
        if ends[0] < 0.0 {
            ends = ends.map(|part| part + 1.0);
        }
        Some(Side { edge, is_forward, path: draft.edges[edge].path.part(at(ends[0]), at(ends[1])) })
    }
}

/// Rows of edges, each as long as it gets. A vertex with more than two of them ends the rows there.
pub(crate) fn rows(draft: &Draft, edges: &[usize]) -> Vec<Row> {
    let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut rows = Vec::new();
    let mut left: BTreeSet<usize> = edges.iter().copied().collect();
    for &edge in &left {
        let [start, end] = draft.edges[edge].ends;
        if start != end {
            at.entry(start).or_default().push(edge);
            at.entry(end).or_default().push(edge);
        }
    }
    while let Some(first) = left.pop_first() {
        let mut steps = vec![(first, true)];
        let [start, mut end] = draft.edges[first].ends;
        if start == end {
            rows.push(Row::new(draft, steps, true));
            continue;
        }
        // On from the end, and then from the start
        for _ in 0..2 {
            while let Some(&next) = at[&end].iter().find(|&&edge| at[&end].len() == 2 && left.contains(&edge)) {
                left.remove(&next);
                let is_forward = draft.edges[next].ends[0] == end;
                end = draft.edges[next].ends[usize::from(is_forward)];
                steps.push((next, is_forward));
            }
            steps = steps.iter().rev().map(|&(edge, is_forward)| (edge, !is_forward)).collect();
            let (edge, is_forward) = steps[steps.len() - 1];
            end = draft.edges[edge].ends[usize::from(is_forward)];
        }
        let (edge, is_forward) = steps[0];
        let closes = draft.edges[edge].ends[usize::from(!is_forward)] == end && at[&end].len() == 2;
        rows.push(Row::new(draft, steps, closes));
    }
    rows
}

/// The place across from one of a row, by the rule for the lines between two others: how far they are from leaning equally to both rows goes evenly from one to the other. So a vertex on
/// a side that goes straight on changes nothing about the surface there.
fn among(draft: &Draft, rows: &[Row; 2], lines: &[[f64; 2]], own: usize, place: f64) -> Option<f64> {
    let (row, other) = (&rows[own], &rows[1 - own]);
    let by_place = |a: &&[f64; 2], b: &&[f64; 2]| a[own].total_cmp(&b[own]);
    let last = lines.iter().max_by(by_place)?;
    let first = lines.iter().min_by(by_place)?;
    let before = lines.iter().filter(|line| line[own] < place).max_by(by_place).unwrap_or(last);
    let after = lines.iter().filter(|line| line[own] > place).min_by(by_place).unwrap_or(first);
    let at = row.point(draft, place);
    let way = row.turn(draft, place as usize)?.0;
    let off = |line: &[f64; 2], is_after: bool| {
        let ways = [(row, line[own]), (other, line[1 - own])].map(|(row, place)| row.ways(draft, place)[usize::from(is_after)]);
        Some(dot(sub(other.point(draft, line[1 - own]), row.point(draft, line[own])), add(ways[0]?, ways[1]?)))
    };
    let far = [before, after].map(|line| distance(row.point(draft, line[own]), at));
    let (start, end) = (off(before, true)?, off(after, false)?);
    let goal = start + (end - start) * far[0] / (far[0] + far[1]);
    let (mut low, mut high) = (before[1 - own], after[1 - own]);
    if high <= low {
        if !other.closes {
            // The lines on both sides cross.
            return None;
        }
        high += other.count();
    }
    let on = |place: f64| if place >= other.count() && other.closes { place - other.count() } else { place };
    for _ in 0..60 {
        let half = (low + high) / 2.0;
        let lean = dot(sub(other.point(draft, on(half)), at), add(way, other.ways(draft, on(half))[1]?));
        if lean < goal { low = half } else { high = half }
    }
    Some(on(high))
}

/// A part of an edge
#[derive(Clone, Debug)]
struct Side {
    edge: usize,
    /// Whether its row runs as it does
    is_forward: bool,
    path: Path,
}

/// The lines at which faces between two rows meet, and what is between them
#[derive(Clone, Debug)]
pub(crate) struct Strip {
    rows: [Row; 2],
    /// The places on both rows where each line ends. None if there is one face all around
    lines: Vec<[f64; 2]>,
    /// The sides of each face on both rows. Face k is between line k and the next one.
    faces: Vec<[Side; 2]>,
}

impl Strip {
    /// Puts a line at each vertex of both rows. None if they aren't across from each other
    pub(crate) fn new(draft: &Draft, from: &Row, to: &Row) -> Option<Strip> {
        if from.closes != to.closes {
            return None;
        }
        let mut to = to.clone();
        let is_against = match from.closes {
            // At one place, a corner may be the nearest one, and say nothing.
            true => (0..PLACES).map(|k| (k as f64 + 0.41) / PLACES as f64 * from.count()).filter_map(|place| {
                let across = to.nearest(draft, from.point(draft, place)).0;
                Some(dot(from.ways(draft, place)[1]?, to.ways(draft, across)[1]?))
            }).sum::<f64>() < 0.0,
            false => {
                let [own, other] = [from, &to].map(|row| [0.0, row.count()].map(|place| row.point(draft, place)));
                distance(own[0], other[1]) + distance(own[1], other[0]) < distance(own[0], other[0]) + distance(own[1], other[1])
            }
        };
        if is_against {
            to = to.turned();
        }
        let rows = [from.clone(), to];
        let mut lines: Vec<[f64; 2]> = if from.closes { Vec::new() } else { vec![[0.0; 2], [0, 1].map(|k| rows[k].count())] };
        // The sharpest corners first
        let mut corners: Vec<(usize, usize, Vector, f64)> = Vec::new();
        for (k, row) in rows.iter().enumerate() {
            for vertex in row.vertices() {
                let (way, turn) = row.turn(draft, vertex)?;
                corners.push((k, vertex, way, turn));
            }
        }
        corners.sort_by(|a, b| b.3.total_cmp(&a.3));
        // First those that find a corner across from them, though that one may find a place beside them
        for &(own, vertex, way, turn) in &corners {
            let is_free = |k: usize, vertex: usize| !lines.iter().any(|line| line[k] == vertex as f64);
            if turn > CORNER && is_free(own, vertex) {
                let place = rows[1 - own].across(draft, rows[own].point(draft, vertex as f64), way)?;
                if corners.iter().any(|other| other.0 != own && other.1 as f64 == place && other.3 > CORNER && is_free(1 - own, other.1)) {
                    lines.push(if own == 0 { [vertex as f64, place] } else { [place, vertex as f64] });
                }
            }
        }
        for (own, vertex, way, turn) in corners {
            let is_known = |k: usize, place: f64| lines.iter().any(|line| line[k] == place);
            if is_known(own, vertex as f64) {
                continue;
            }
            let from = rows[own].point(draft, vertex as f64);
            let other = &rows[1 - own];
            let mut place = if turn > CORNER || lines.is_empty() { other.across(draft, from, way)? } else { among(draft, &rows, &lines, own, vertex as f64)? };
            let point = other.point(draft, place);
            let away = |vertex: usize| distance(other.point(draft, vertex as f64), point);
            let free = other.vertices().into_iter().filter(|&vertex| !is_known(1 - own, vertex as f64));
            let near = free.map(|vertex| (away(vertex), vertex)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, vertex)) = near.filter(|near| near.0 <= SNAP * distance(from, point)) {
                place = vertex as f64;
            }
            lines.push(if own == 0 { [vertex as f64, place] } else { [place, vertex as f64] });
        }
        if from.closes && lines.len() == 1 {
            // A face would have to be on both sides of one line.
            return None;
        }
        lines.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let next = |k: usize| lines[(k + 1) % lines.len()];
        let count = if from.closes { lines.len() } else { lines.len() - 1 };
        // Lines that go the other way around on the second row would cross.
        let turns = (0..count).filter(|&k| next(k)[1] <= lines[k][1]).count();
        if turns != usize::from(from.closes && !lines.is_empty()) {
            return None;
        }
        let whole = || rows.iter().map(|row| Side { edge: row.steps[0].0, is_forward: row.steps[0].1, path: draft.edges[row.steps[0].0].path.clone() }).collect::<Vec<Side>>();
        let faces: Vec<[Side; 2]> = if lines.is_empty() {
            vec![whole().try_into().ok()?]
        } else {
            (0..count).map(|k| Some([rows[0].between(draft, lines[k][0], next(k)[0])?, rows[1].between(draft, lines[k][1], next(k)[1])?])).collect::<Option<_>>()?
        };
        Some(Strip { rows, lines, faces })
    }

    fn surfaces(&self, near: f64) -> Option<Vec<Surface>> {
        self.faces.iter().map(|[from, to]| ruled(&from.path, &to.path, near)).collect()
    }

    /// Whether straight lines lead through the material alone all along, and clearly between the faces at both ends
    fn is_clear<'a>(&self, draft: &'a Draft, sides: &[(usize, bool)], surfaces: &[Surface], regions: &[OnceCell<Region<'a>>], long: f64) -> bool {
        let mut lines = Vec::new();
        for ([from, to], surface) in self.faces.iter().zip(surfaces) {
            let range = from.path.range();
            for k in 0..PLACES {
                let start = from.path.point(range.low + (range.high - range.low) * (k as f64 + 0.41) / PLACES as f64);
                let u = surface.project(start).uv[0];
                lines.push((from.edge, to.edge, [0.0, 1.0].map(|v| surface.at([u, v]).point)));
            }
        }
        let is_inside = |edge: usize, at: Vector, way: Vector| {
            let Some(corner) = Corner::at(draft, sides, edge, draft.edges[edge].path.project(at).t) else { return false };
            let angle = corner.angle(way);
            angle > SHARP && angle < corner.wide - SHARP
        };
        lines.iter().all(|&(from, to, [start, end])| {
            let way = sub(end, start);
            length(way) <= long && is_inside(from, start, way) && is_inside(to, end, scale(way, -1.0))
        }) && lines.iter().all(|&(_, _, ends)| (0..sides.len()).all(|k| !crosses(draft, sides[k].0, &regions[k], ends)))
    }
}

/// Whether a straight line goes through a face somewhere between its ends
fn crosses<'a>(draft: &'a Draft, face: usize, region: &OnceCell<Region<'a>>, [start, end]: [Vector; 2]) -> bool {
    const PARTS: usize = 8;
    let own = &draft.faces[face];
    let at = |part: f64| add(start, scale(sub(end, start), part));
    let ahead = |part: f64| {
        let on = own.surface.project(at(part));
        dot(sub(at(part), on.point), own.surface.at(on.uv).normal) > 0.0
    };
    let places: Vec<(f64, bool)> = (0..=PARTS).map(|k| 0.01 + 0.98 * k as f64 / PARTS as f64).map(|part| (part, ahead(part))).collect();
    places.windows(2).any(|pair| {
        let ([(mut low, side), (mut high, other)], size) = ([pair[0], pair[1]], distance(start, end));
        if side == other {
            return false;
        }
        for _ in 0..30 {
            let half = (low + high) / 2.0;
            if ahead(half) == side { low = half } else { high = half }
        }
        // Where the nearest place jumps from one side of a pipe to the other, the line isn't on it.
        let on = own.surface.project(at(low));
        on.distance <= 1e-6 * size && region.get_or_init(|| Region::new(draft, &own.surface, &own.loops)).has(on.uv)
    })
}

/// How large a solid is, about
fn size(draft: &Draft, sides: &[(usize, bool)]) -> f64 {
    let points = sides.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).flat_map(|step| draft.edges[step.0].path.points());
    let [low, high] = points.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]);
    distance(low, high)
}

/// The rows that may be across from one: whole loops of faces if it closes, and else what is between two of the vertices that are nearest to its ends on the faces there
pub(crate) fn beyond(draft: &Draft, sides: &[(usize, bool)], row: &Row) -> Vec<Row> {
    const NEAREST: usize = 3;
    let mut known: BTreeSet<BTreeSet<usize>> = BTreeSet::new();
    let mut found = Vec::new();
    let mut offer = |row: Row| if known.insert(row.edges()) { found.push(row) };
    let loops = || sides.iter().flat_map(|side| &draft.faces[side.0].loops);
    let first = |&(edge, is_forward): &(usize, bool)| draft.edges[edge].ends[usize::from(!is_forward)];
    if row.closes {
        loops().for_each(|ring| offer(Row::new(draft, ring.clone(), true)));
        return found;
    }
    let own = row.edges();
    let near = [0, row.steps.len()].map(|end| {
        let end = row.vertex(draft, end);
        let is_there = |side: &&(usize, bool)| {
            let steps = || draft.faces[side.0].loops.iter().flatten();
            steps().any(|step| first(step) == end) && !steps().any(|step| own.contains(&step.0))
        };
        let away = |vertex: usize| distance(draft.vertices[vertex].point, draft.vertices[end].point);
        let mut others: Vec<usize> = sides.iter().filter(is_there).flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(first).filter(|&vertex| vertex != end).collect();
        others.sort_by(|&a, &b| away(a).total_cmp(&away(b)).then(a.cmp(&b)));
        others.dedup();
        others.truncate(NEAREST);
        others
    });
    for ring in loops() {
        let places = |near: &[usize]| (0..ring.len()).filter(|&k| near.contains(&first(&ring[k]))).collect::<Vec<usize>>();
        let [starts, ends] = [places(&near[0]), places(&near[1])];
        for (&start, &end) in starts.iter().flat_map(|start| ends.iter().map(move |end| (start, end))).filter(|(start, end)| start != end) {
            for (from, to) in [(start, end), (end, start)] {
                let steps = (0..(to + ring.len() - from) % ring.len()).map(|k| ring[(from + k) % ring.len()]).collect();
                offer(Row::new(draft, steps, false));
            }
        }
    }
    found
}

/// The row across a wall from one with inner corners, if there is one among some. `sides` are the faces of the solid, and the lines are at most `wide` of the first row's length.
pub(crate) fn across(draft: &Draft, sides: &[(usize, bool)], from: &Row, rows: &[Row], wide: f64) -> Option<usize> {
    let long = wide * from.long(draft);
    let at = from.point(draft, 0.41 * from.count());
    let own = from.edges();
    let mut near: Vec<(f64, usize)> = Vec::new();
    for (number, other) in rows.iter().enumerate() {
        if other.closes != from.closes || !other.edges().is_disjoint(&own) {
            continue;
        }
        // The nearest end of a long edge isn't near enough if none of its points is.
        let points = other.steps.iter().flat_map(|step| draft.edges[step.0].path.points());
        if points.map(|point| distance(point, at)).fold(f64::INFINITY, f64::min) <= 2.0 * long {
            let away = other.nearest(draft, at).1;
            if away <= long {
                near.push((away, number));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let exact = EXACT * size(draft, sides);
    let regions: Vec<OnceCell<Region>> = sides.iter().map(|_| OnceCell::new()).collect();
    near.into_iter().map(|(_, number)| number).find(|&number| {
        let strip = Strip::new(draft, from, &rows[number]);
        let made = strip.and_then(|strip| Some((strip.surfaces(exact)?, strip)));
        made.is_some_and(|(surfaces, strip)| strip.is_clear(draft, sides, &surfaces, &regions, long))
    })
}

/// Cuts a solid between rows of edges, all of them at once, and gives the numbers of its pieces. The first one has the solid's own number.
pub(crate) fn cut_strips(draft: &mut Draft, body: usize, strips: &[Strip]) -> Result<Vec<usize>, Fault> {
    let name = draft.bodies[body].name.clone();
    let names = format!("cut of {}", name);
    let exact = EXACT * size(draft, &sides(draft, body));
    let refused = |edge: usize, at: Vector, detail: String| Fault::new(CUT_UNCLEAR, Subject::Edge(edge as u32), detail).at(at);
    let mut new: Vec<usize> = Vec::new();
    for strip in strips {
        let [from, to] = &strip.rows;
        let first = from.steps[0].0;
        let at = draft.edges[first].path.point(middle(&draft.edges[first].path));
        let Some(surfaces) = strip.surfaces(exact) else {
            return Err(refused(first, at, format!("{} isn't across from {} all along it", draft.edges[to.steps[0].0].name, draft.edges[first].name)));
        };
        // Vertices where lines end within edges, and what the edges are parted into
        let mut vertices: Vec<[usize; 2]> = vec![[0; 2]; strip.lines.len()];
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, row) in strip.rows.iter().enumerate() {
            let mut within: BTreeMap<usize, Vec<(usize, Vector)>> = BTreeMap::new();
            for (number, line) in strip.lines.iter().enumerate() {
                if line[k].fract() == 0.0 && !row.is_free {
                    vertices[number][k] = row.vertex(draft, line[k] as usize);
                } else {
                    within.entry(row.steps[line[k] as usize % row.steps.len()].0).or_default().push((number, row.point(draft, line[k])));
                }
            }
            for (edge, places) in within {
                let before = draft.edges.len();
                let points: Vec<Vector> = places.iter().map(|place| place.1).collect();
                for ((number, _), vertex) in places.iter().zip(part_edge(draft, edge, row.is_free, &points)?) {
                    vertices[*number][k] = vertex;
                }
                parts.insert(edge, std::iter::once(edge).chain(before..draft.edges.len()).collect());
            }
        }
        let mut across: Vec<usize> = Vec::new();
        for (number, &ends) in vertices.iter().enumerate() {
            let is_end = !from.closes && (number == 0 || number + 1 == vertices.len());
            across.push(line_between(draft, body, ends, is_end, exact, &names)?);
        }
        for (k, (own, surface)) in strip.faces.iter().zip(surfaces).enumerate() {
            let [(one, is_forward), (other, runs_back)] = [0, 1].map(|row| {
                let side: &Side = &own[row];
                let half = side.path.point(middle(&side.path));
                let away = |edge: usize| draft.edges[edge].path.project(half).distance;
                let edge = parts.get(&side.edge).into_iter().flatten().copied().min_by(|&a, &b| away(a).total_cmp(&away(b))).unwrap_or(side.edge);
                (edge, side.is_forward)
            });
            // The surface's first parameter runs as the first edge does, and the other one from there to the second.
            let back = (other, is_forward != runs_back);
            let loops = if across.is_empty() {
                vec![vec![(one, true)], vec![back]]
            } else {
                let mut lines = [across[k], across[(k + 1) % across.len()]];
                if !is_forward {
                    lines.reverse();
                }
                // A line that was there before may run the other way.
                let step = |line: usize, is_up: bool| {
                    let foot = draft.edges[one].ends[usize::from(is_up)];
                    (line, (draft.edges[line].ends[0] == foot) == is_up)
                };
                vec![vec![(one, true), step(lines[1], true), back, step(lines[0], false)]]
            };
            new.push(Panel { surface, loops }.add(draft, body, &names, new.len()));
        }
    }
    if new.is_empty() {
        return Err(Fault::new(NOTHING_TO_CUT, Subject::Body(body as u32), format!("no edges to cut {} from", name)));
    }
    let own = sides(draft, body);
    part(draft, body, &own, &new)
}

/// The straight edge between two vertices of a solid. One at the end of a strip is on a face, which it divides, unless there is one already.
fn line_between(draft: &mut Draft, body: usize, ends: [usize; 2], is_end: bool, near: f64, names: &str) -> Result<usize, Fault> {
    let [start, end] = ends.map(|end| draft.vertices[end].point);
    let path = Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false);
    let own = sides(draft, body);
    if is_end {
        let is_same = |edge: usize| {
            let entity = &draft.edges[edge];
            let is_between = entity.ends == ends || entity.ends == [ends[1], ends[0]];
            is_between && entity.path.points().into_iter().all(|point| path.project(point).distance <= 3.0 * near)
        };
        if let Some(edge) = own.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).find(|&edge| is_same(edge)) {
            return Ok(edge);
        }
    }
    let line = draft.edges.len();
    draft.edges.push(DraftEdge { name: format!("line {} of {}", line, names), ends, path, off: 0.0, from: Vec::new(), length: None });
    if is_end {
        let places = [0.1, 0.3, 0.5, 0.7, 0.9].map(|part| add(start, scale(sub(end, start), part)));
        let is_on = |face: usize| {
            let own = &draft.faces[face];
            let region = Region::new(draft, &own.surface, &own.loops);
            places.iter().all(|&place| { let on = own.surface.project(place); on.distance <= 3.0 * near && region.has(on.uv) })
        };
        let Some(face) = own.iter().map(|side| side.0).find(|&face| is_on(face)) else {
            let detail = String::from("the straight line across the wall at an end of these edges isn't on a face");
            return Err(Fault::new(CUT_UNCLEAR, Subject::Body(body as u32), detail).at(places[2]));
        };
        divide_face(draft, face, &[line], CUT_UNCLEAR)?;
    }
    Ok(line)
}

/// Each row of some edges with the one across from it among others, if all have one
pub(crate) fn strips(draft: &Draft, body: usize, from: &[usize], to: &[usize]) -> Result<Vec<Strip>, Fault> {
    let own = sides(draft, body);
    let others = rows(draft, to);
    let mut strips = Vec::new();
    for row in rows(draft, from) {
        let first = row.steps[0].0;
        let at = draft.edges[first].path.point(middle(&draft.edges[first].path));
        let strip = across(draft, &own, &row, &others, f64::INFINITY).and_then(|other| Strip::new(draft, &row, &others[other]));
        let detail = || format!("none of the other edges is across the wall from {} all along it", draft.edges[first].name);
        strips.push(strip.ok_or_else(|| Fault::new(CUT_UNCLEAR, Subject::Edge(first as u32), detail()).at(at))?);
    }
    Ok(strips)
}
