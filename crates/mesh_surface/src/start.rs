//! From the loops of a face to its first triangles.

use std::f64::consts::TAU;

use arena::Id;
use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use geom_api::vector::{cross, distance, dot, length, sub, unit};
use geom_api::{Face, Geometry, Range, is_tip};
use size_field::Sizes;
use skin::{Skin, Spot};

use crate::flat::{Cell, Clash, Flat, NONE, Place, after, before, side_of};
use crate::patch::{CLOSELY, LARGE, Node, Patch, TURN};

/// Segments of a face cross or touch in the face's parameters.
pub const LOOPS_CROSS: Reason = Reason("loops-cross");
/// The loops of a face don't say what is inside.
pub const OPEN_FACE: Reason = Reason("open-face");
/// A segment turns too far for the triangles beside it to look along the surface.
pub const TOO_LONG: Reason = Reason("segments-too-long");

/// The surface of a face bends without end somewhere, as where it folds back over itself, or has an edge inside.
pub const CREASED: Reason = Reason("creased-surface");

/// A triangle lower than this over its longest side, whose length is 1, is flat. On a cylinder, three nodes in a row that are 60 degrees apart rise by 0.29.
const FLAT: f64 = 0.25;
/// How long the larger side of the parameters is, in steps
const EXTENT: f64 = (1u64 << 36) as f64;

/// The cosine of the most that a first triangle may look away from the surface at its corners: 50 degrees
const ALONG: f64 = 0.642_787_609_686_539_3;

/// How far the surface may be from the middle of a side of a triangle that is much larger than wanted, as a part of the side. An arc that turns by 12
/// degrees at both ends is that far.
const BULGE: f64 = 0.053;

/// The columns of the grid in a periodic direction, so that it turns by 45 degrees at most between two
const COLUMNS: usize = 8;

/// The parameters as seen from a pole: u is the direction, and the way in v the distance. A straight line past the pole stays about straight there.
#[derive(Clone, Copy)]
struct Polar {
    v: f64,
    /// Whether v grows on the way from the pole
    inwards: f64,
    /// The least u
    low: f64,
}

impl Polar {
    fn at(&self, [u, v]: [f64; 2]) -> [f64; 2] {
        let far = (v - self.v) * self.inwards;
        // What is on the left stays there.
        [far * u.cos(), -self.inwards * far * u.sin()]
    }

    fn uv(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let u = (-self.inwards * y).atan2(x);
        [self.low + (u - self.low).rem_euclid(TAU), self.v + self.inwards * (x * x + y * y).sqrt()]
    }
}

/// How many steps of v are added up
const ROWS: usize = 4096;
/// At how many values of u
const AROUND: usize = 8;

/// The parameters as on Mercator's map: instead of v there is what grows as fast as u does on the surface, on average over u. So a triangle has nearly the
/// same shape on the map as on the surface, also where a ring is far narrower at its inside than at its outside.
struct Mercator {
    v: Range,
    /// The new parameter at equal steps of v
    rows: Vec<f64>,
}

impl Mercator {
    /// None if a value of v is without an end or shrinks to a point
    fn new(geometry: &dyn Geometry, face: Id<Face>) -> Option<Mercator> {
        let [u, v] = geometry.face_range(face);
        let (wide, high) = (u.high - u.low, v.high - v.low);
        if !(wide.is_finite() && high.is_finite()) {
            return None;
        }
        let mut rows = vec![0.0];
        for row in 0..ROWS {
            let own = v.low + high * (row as f64 + 0.5) / ROWS as f64;
            let ratios = (0..AROUND).map(|k| geometry.on_face(face, [u.low + wide * (k as f64 + 0.5) / AROUND as f64, own])).map(|on| length(on.dv) / length(on.du));
            let mean = ratios.sum::<f64>() / AROUND as f64;
            if !(mean > 0.0 && mean < 1e9) {
                return None;
            }
            rows.push(rows[row] + mean * high / ROWS as f64);
        }
        Some(Mercator { v, rows })
    }

    fn range(&self) -> Range {
        let high = self.rows[ROWS];
        Range { low: 0.0, high, period: self.v.period.map(|_| high) }
    }

    fn at(&self, v: f64) -> f64 {
        let part = (v - self.v.low) / (self.v.high - self.v.low) * ROWS as f64;
        // Whole turns of a ring
        let turns = if self.v.period.is_some() { (part / ROWS as f64).floor() } else { 0.0 };
        let part = part - turns * ROWS as f64;
        let row = (part.max(0.0) as usize).min(ROWS - 1);
        turns * self.rows[ROWS] + self.rows[row] + (part - row as f64) * (self.rows[row + 1] - self.rows[row])
    }

    fn v(&self, at: f64) -> f64 {
        let turns = if self.v.period.is_some() { (at / self.rows[ROWS]).floor() } else { 0.0 };
        let at = at - turns * self.rows[ROWS];
        let row = self.rows.partition_point(|&row| row <= at).clamp(1, ROWS) - 1;
        let part = turns * ROWS as f64 + row as f64 + (at - self.rows[row]) / (self.rows[row + 1] - self.rows[row]);
        self.v.low + part / ROWS as f64 * (self.v.high - self.v.low)
    }
}

/// What the plane of the first triangles shows
enum View {
    Parameters,
    Polar(Polar),
    Mercator(Mercator),
}

impl View {
    fn at(&self, uv: [f64; 2]) -> [f64; 2] {
        match self {
            View::Parameters => uv,
            View::Polar(polar) => polar.at(uv),
            View::Mercator(map) => [uv[0], map.at(uv[1])],
        }
    }

    fn uv(&self, own: [f64; 2]) -> [f64; 2] {
        match self {
            View::Parameters => own,
            View::Polar(polar) => polar.uv(own),
            View::Mercator(map) => [own[0], map.v(own[1])],
        }
    }
}

/// From the parameters to integers
struct Chart {
    view: View,
    origin: [f64; 2],
    /// Steps for each unit
    scale: [f64; 2],
    period: [Option<i64>; 2],
}

impl Chart {
    fn place(&self, uv: [f64; 2]) -> Place {
        let own = self.view.at(uv);
        [0, 1].map(|k| {
            let at = ((own[k] - self.origin[k]) * self.scale[k]).round() as i64;
            self.period[k].map_or(at, |period| at.rem_euclid(period))
        })
    }

    fn uv(&self, place: Place) -> [f64; 2] {
        let own = [0, 1].map(|k| self.origin[k] + place[k] as f64 / self.scale[k]);
        self.view.uv(own)
    }
}

/// An end of the range of v
#[derive(Clone, Copy)]
struct End {
    /// The row of the grid
    v: f64,
    /// Where the surface shrinks to a point, if it does
    pole: Option<f64>,
}

struct Loops {
    /// The skin's number of each node, once
    nodes: Vec<u32>,
    uv: Vec<[f64; 2]>,
    /// Pairs of places in `nodes`, with the face on the left
    segments: Vec<[usize; 2]>,
}

fn loops_of(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>]) -> Loops {
    let mut loops = Loops { nodes: Vec::new(), uv: Vec::new(), segments: Vec::new() };
    let mut known = std::collections::HashMap::new();
    let mut number = |node: u32, loops: &mut Loops| {
        *known.entry(node).or_insert_with(|| {
            loops.nodes.push(node);
            loops.uv.push(geometry.project_to_face(face, skin.position(node)).uv);
            loops.nodes.len() - 1
        })
    };
    for ring in &geometry.topology().faces[face].loops {
        for step in &ring.edges {
            let segments = &by_edge[step.edge.index()];
            for k in 0..segments.len() {
                let [a, b] = if step.is_forward { segments[k] } else { let [a, b] = segments[segments.len() - 1 - k]; [b, a] };
                let pair = [number(a, &mut loops), number(b, &mut loops)];
                loops.segments.push(pair);
            }
        }
    }
    loops
}

/// The first triangles of a face. They use all of its segments, and look along its surface. If `is_strict`, long sides may not turn by more than 60 degrees
/// either.
pub(crate) fn first_triangles(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], is_strict: bool,
) -> Result<Patch, Fault> {
    let ranges = geometry.face_range(face);
    let is_around = ranges[0].period.is_some_and(|period| (period - TAU).abs() < 1e-9) && ranges[1].period.is_none();
    let polars = [(ranges[1].low, 1.0), (ranges[1].high, -1.0)].map(|(v, inwards)| {
        let on = (is_around && v.is_finite()).then(|| geometry.on_face(face, [ranges[0].low, v]))?;
        (length(on.du) <= 1e-9 * length(on.dv)).then_some(Polar { v, inwards, low: ranges[0].low })
    });
    let from = |polar: Polar| laid(geometry, sizes, skin, face, by_edge, View::Polar(polar), is_strict, false).ok();
    let first = laid(geometry, sizes, skin, face, by_edge, View::Parameters, is_strict, false);
    if !matches!(&first, Err(fault) if fault.reason == TOO_LONG) {
        return first;
    }
    // Beside a pole, a short segment leads through many values of u, and is far from straight in the parameters.
    let last = || laid(geometry, sizes, skin, face, by_edge, View::Mercator(Mercator::new(geometry, face)?), is_strict, false).ok();
    // The rim of a narrow hole that leans has all its nodes nearly in a row, and only a node further in keeps triangles from joining three of them.
    let behind = || laid(geometry, sizes, skin, face, by_edge, View::Parameters, is_strict, true).ok();
    polars.into_iter().flatten().find_map(from).or_else(last).or_else(behind).map_or(first, Ok)
}

fn laid(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], view: View, is_strict: bool, is_behind: bool,
) -> Result<Patch, Fault> {
    let subject = Subject::Face(face.number());
    let mut ranges = geometry.face_range(face);
    let mut loops = loops_of(geometry, skin, face, by_edge);

    // Vertices within the face, of which one may be a pole
    let mut inner = Vec::new();
    for &vertex in &geometry.topology().faces[face].points {
        let found = skin.spots.iter().position(|spot| *spot == Spot::Vertex(vertex));
        let node = found.ok_or_else(|| Fault::new(INTERNAL, subject.clone(), format!("vertex {} has no node", vertex.number())))?;
        inner.push(node as u32);
    }

    // How far a unit of each parameter goes, at the points of a grid
    let mut stretch = [0.0f64; 2];
    for i in 0..=4 {
        for j in 0..=4 {
            let at = |range: Range, step: usize| range.low + (range.high - range.low) * step as f64 / 4.0;
            let on = geometry.on_face(face, [at(ranges[0], i), at(ranges[1], j)]);
            stretch = [stretch[0].max(length(on.du)), stretch[1].max(length(on.dv))];
        }
    }
    if !(stretch[0] > 0.0 && stretch[1] > 0.0 && stretch[0].is_finite() && stretch[1].is_finite()) {
        return Err(Fault::new(NOT_SUPPORTED, subject, String::from("its parameters don't span a surface")));
    }
    let ends = if let View::Parameters = view { ends_of_v(geometry, face, ranges, stretch[0], &loops, skin)? } else { None };
    match &view {
        View::Parameters => {}
        View::Polar(_) => {
            stretch[0] = stretch[1];
            ranges = [Range { low: f64::NEG_INFINITY, high: f64::INFINITY, period: None }; 2];
        }
        View::Mercator(map) => {
            stretch[1] = stretch[0];
            ranges[1] = map.range();
        }
    }
    let seen: Vec<[f64; 2]> = loops.uv.iter().map(|&uv| view.at(uv)).collect();

    // The box of the grid
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for own in &seen {
        for k in 0..2 {
            low[k] = low[k].min(own[k]);
            high[k] = high[k].max(own[k]);
        }
    }
    let is_bare = loops.uv.is_empty();
    for k in 0..2 {
        if ranges[k].period.is_some() || is_bare {
            (low[k], high[k]) = (ranges[k].low, ranges[k].high);
        }
    }
    let room = 0.1 * ((high[0] - low[0]) * stretch[0]).max((high[1] - low[1]) * stretch[1]);
    for k in 0..2 {
        if ranges[k].period.is_none() {
            low[k] -= room / stretch[k];
            high[k] += room / stretch[k];
        }
    }
    if let Some(ends) = &ends {
        if ends[0].pole.is_some() { low[1] = ends[0].v; }
        if ends[1].pole.is_some() { high[1] = ends[1].v; }
    }
    for k in 0..2 {
        if let Some(period) = ranges[k].period {
            low[k] += clear_of(seen.iter().map(|own| own[k] - low[k]), period / COLUMNS as f64);
            high[k] = low[k] + period;
        }
    }

    let extent = ((high[0] - low[0]) * stretch[0]).max((high[1] - low[1]) * stretch[1]);
    let mut chart = Chart { view, origin: low, scale: [0.0; 2], period: [None; 2] };
    for k in 0..2 {
        chart.scale[k] = EXTENT / extent * stretch[k];
        if let Some(period) = ranges[k].period {
            // A whole number of steps
            let steps = (period * chart.scale[k]).round().max(1.0);
            chart.scale[k] = steps / period;
            chart.period[k] = Some(steps as i64);
        }
    }
    let far = [0, 1].map(|k| chart.period[k].unwrap_or(((high[k] - low[k]) * chart.scale[k]).round() as i64));
    let columns = [0, 1].map(|k| if chart.period[k].is_some() { COLUMNS } else { 1 });
    let mut flat = Flat::grid([0, 0], far, chart.period, columns);
    let helpers = [0, 1].map(|k| columns[k] + if chart.period[k].is_some() { 0 } else { 1 });
    let mut nodes: Vec<Node> = Vec::new();
    for j in 0..helpers[1] {
        for i in 0..helpers[0] {
            let place = [far[0] * i as i64 / columns[0] as i64, far[1] * j as i64 / columns[1] as i64];
            nodes.push(node_at(geometry, face, chart.uv(place)));
        }
    }

    let pole_of = |node: u32| {
        let at = skin.position(node);
        ends.iter().flatten().position(|end| {
            end.pole.is_some_and(|v| distance(geometry.on_face(face, [ranges[0].low, v]).point, at) <= 4.0 * skin.snapped + 1e-12 * extent)
        })
    };
    let mut tips = [None; 2];
    let mut pinned = Vec::new();
    for node in inner {
        match pole_of(node) {
            Some(end) => tips[end] = Some(node),
            None => pinned.push(node),
        }
    }
    let first = nodes.len() as u32;
    for &node in &pinned {
        loops.nodes.push(node);
        loops.uv.push(geometry.project_to_face(face, skin.position(node)).uv);
    }
    let places: Vec<Place> = loops.uv.iter().map(|&uv| chart.place(uv)).collect();
    // The skin's node that a clash is about, or where a helper is
    let clash = |clash: Clash, nodes: &[Node]| {
        let name = |k: u32| if k >= first { format!("node {}", loops.nodes[(k - first) as usize]) } else { String::from("a helper") };
        let (what, k) = match clash {
            Clash::Node(k) => (name(k), k),
            Clash::Segment(a, b) => (format!("the segment from {} to {}", name(a), name(b)), a),
            Clash::Lost => {
                return Fault::new(INTERNAL, subject.clone(), String::from("the search for a place got lost"));
            }
        };
        Fault::new(LOOPS_CROSS, subject.clone(), format!("the loops run into {}", what)).at(nodes[k as usize].at)
    };
    for (k, &place) in places.iter().enumerate() {
        flat.insert(place).map_err(|why| clash(why, &nodes))?;
        let mut node = node_at(geometry, face, loops.uv[k]);
        node.at = skin.position(loops.nodes[k]);
        node.number = Some(loops.nodes[k]);
        if let Spot::Vertex(_) = skin.spots[loops.nodes[k] as usize] {
            if is_tip(geometry, face, loops.uv[k], stretch.map(|stretch| 1e-7 * extent / stretch)) {
                node.normal = None;
            }
        }
        nodes.push(node);
    }

    let mut segments = Vec::new();
    for &[a, b] in &loops.segments {
        let end = flat.nearest(places[b], places[a]);
        let steps = [end[0] - places[a][0], end[1] - places[a][1]];
        let ends = [first + a as u32, first + b as u32];
        flat.fix(ends[0], ends[1], steps).map_err(|why| clash(why, &nodes))?;
        segments.push(ends);
    }
    flat.settle_all();
    let Some((mut left, right)) = sides_of(&flat, &segments) else {
        return Err(Fault::new(INTERNAL, subject, String::from("a segment got lost")));
    };
    if segments.is_empty() {
        left = (0..flat.cells.len() as u32).collect();
    }
    if !flat.keep(&left, &right) {
        return Err(Fault::new(OPEN_FACE, subject, String::from("what is inside of one loop is outside of another")));
    }

    straighten(geometry, sizes, face, &chart, extent, &mut flat, &mut nodes, &subject, is_strict, is_behind)?;
    close(geometry, face, flat, nodes, ends, ranges, far, tips, skin, &subject)
}

/// The triangles to the left and to the right of each segment, which is a fixed side of both
fn sides_of(flat: &Flat, segments: &[[u32; 2]]) -> Option<(Vec<u32>, Vec<u32>)> {
    let mut wanted = std::collections::HashMap::new();
    for &[a, b] in segments {
        wanted.insert([a, b], ());
    }
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for (number, cell) in flat.cells.iter().enumerate() {
        for k in 0..3 {
            let ends = [cell.nodes[after(k)], cell.nodes[before(k)]];
            if cell.fixed[k] && wanted.contains_key(&ends) {
                left.push(number as u32);
                // A face may lie on both sides of a segment.
                let code = cell.across[k];
                if code != NONE && !wanted.contains_key(&[ends[1], ends[0]]) {
                    right.push(code / 4);
                }
            }
        }
    }
    if left.len() == segments.len() { Some((left, right)) } else { None }
}

/// Where to start a row of equal steps to stay as far as possible from all of these places. A torus has rows of helpers in both
/// directions, and circles of its loops like to be where the angle is a round one.
fn clear_of(places: impl Iterator<Item = f64>, step: f64) -> f64 {
    let mut places: Vec<f64> = places.map(|place| place.rem_euclid(step)).collect();
    places.sort_by(f64::total_cmp);
    let Some(&first) = places.first() else { return 0.0 };
    let ends = places[1..].iter().copied().chain([first + step]);
    let (_, middle) = places.iter().zip(ends).map(|(a, b)| (b - a, (a + b) / 2.0)).fold((0.0, 0.0), |best, one| {
        if one.0 > best.0 * (1.0 + 1e-9) { one } else { best }
    });
    middle.rem_euclid(step)
}

fn node_at(geometry: &dyn Geometry, face: Id<Face>, uv: [f64; 2]) -> Node {
    let on = geometry.on_face(face, uv);
    Node { at: on.point, normal: Some(on.normal), uv, size: 0.0, number: None }
}

/// Where the grid ends in v, if u is periodic and v isn't
fn ends_of_v(
    geometry: &dyn Geometry, face: Id<Face>, ranges: [Range; 2], stretch: f64, loops: &Loops, skin: &Skin,
) -> Result<Option<[End; 2]>, Fault> {
    let [u, v] = ranges;
    if u.period.is_none() || v.period.is_some() {
        return Ok(None);
    }
    let mut ends = [End { v: v.low, pole: None }, End { v: v.high, pole: None }];
    for (k, inwards) in [(0, 1.0), (1, -1.0)] {
        let at = ends[k].v;
        if length(geometry.on_face(face, [u.low, at]).du) > 1e-9 * stretch {
            continue;
        }
        let mut away = (v.high - v.low) / 6.0;
        for (uv, &node) in loops.uv.iter().zip(&loops.nodes) {
            let near = (uv[1] - at) * inwards;
            if near <= 1e-9 * (v.high - v.low) {
                let detail = String::from("a loop passes through the pole of the surface");
                return Err(Fault::new(NOT_SUPPORTED, Subject::Face(face.number()), detail).at(skin.position(node)));
            }
            away = away.min(near / 2.0);
        }
        ends[k] = End { v: at + inwards * away, pole: Some(at) };
    }
    Ok(Some(ends))
}

/// How well a triangle looks along the surface: the least cosine between its normal and those at its corners
fn along(nodes: &[Node], corners: [u32; 3]) -> f64 {
    let [a, b, c] = corners.map(|k| nodes[k as usize].at);
    let Some(normal) = unit(cross(sub(b, a), sub(c, a))) else { return -1.0 };
    corners.iter().filter_map(|&k| nodes[k as usize].normal).map(|n| dot(n, normal)).fold(1.0, f64::min)
}

/// Splits triangles until each looks along the surface. Those much larger than wanted have to do so more closely, since the
/// front finds its way between triangles only if they hardly bend.
#[allow(clippy::too_many_arguments)]
fn straighten(
    geometry: &dyn Geometry, sizes: &dyn Sizes, face: Id<Face>, chart: &Chart, extent: f64, flat: &mut Flat, nodes: &mut Vec<Node>,
    subject: &Subject, is_strict: bool, is_behind: bool,
) -> Result<(), Fault> {
    let start = nodes.len();
    let limit = 20_000 + 20 * start;
    let mut clean = 0;
    let mut cell = 0;
    while clean < flat.cells.len() {
        cell %= flat.cells.len();
        let here: Cell = flat.cells[cell];
        let span = |k: usize| {
            let [a, b] = [after(k), before(k)].map(|corner| nodes[here.nodes[corner] as usize].at);
            distance(a, b)
        };
        let longest = (0..3).filter(|&k| !here.fixed[k]).max_by(|&j, &k| span(j).total_cmp(&span(k)));
        let along = along(nodes, here.nodes);
        // How many times as long as wanted a side is
        let excess = |side: usize| {
            let on = geometry.on_face(face, nodes[here.nodes[after(side)] as usize].uv);
            span(side) / sizes.on_face(face, &on)
        };
        let middle_of = |side: usize| {
            let (a, b) = (here.places[after(side)], here.places[before(side)]);
            [(a[0] + b[0]).div_euclid(2), (a[1] + b[1]).div_euclid(2)]
        };
        // Where a surface leans out and comes back, the normals at the corners say nothing of what is between them.
        let off = |side: usize| {
            let [a, b] = [after(side), before(side)].map(|corner| nodes[here.nodes[corner] as usize].at);
            let way = sub(geometry.on_face(face, chart.uv(middle_of(side))).point, a);
            length(cross(way, sub(b, a))) / distance(a, b).powi(2).max(f64::MIN_POSITIVE)
        };
        let turned = (0..3).filter(|&k| !here.fixed[k]).filter_map(|side| {
            let [a, b] = [after(side), before(side)].map(|corner| nodes[here.nodes[corner] as usize].normal);
            Some((dot(a?, b?), side))
        });
        let turned = turned.filter(|side| is_strict && side.0 < TURN && excess(side.1) > 1.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let is_fine = turned.is_none() && longest.is_none_or(|side| along >= ALONG && excess(side) < LARGE);
        let furthest = if is_fine || turned.is_some() { turned } else if along < CLOSELY { None } else {
            (0..3).filter(|&k| !here.fixed[k]).map(|side| (off(side), side)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|side| side.0 > BULGE)
        };
        let is_fine = is_fine || along >= CLOSELY && furthest.is_none();
        if is_fine {
            clean += 1;
            cell += 1;
            continue;
        }
        clean = 0;
        let Some(side) = furthest.map(|side| side.1).or(longest) else {
            let at = nodes[here.nodes[0] as usize].at;
            return Err(Fault::new(TOO_LONG, subject.clone(), String::from("three segments make a triangle")).at(at));
        };
        let (a, b, middle) = (here.places[after(side)], here.places[before(side)], middle_of(side));
        let too_long = || {
            let normals = here.nodes.map(|node| nodes[node as usize].normal.unwrap_or([0.0; 3]));
            if span(side) < 1e-6 * extent && (0..3).any(|k| dot(normals[k], normals[after(k)]) < 0.99) {
                let detail = String::from("the surface has a fold or a crease there, on which no triangle can lie");
                return Fault::new(CREASED, subject.clone(), detail).at(nodes[here.nodes[after(side)] as usize].at);
            }
            let detail = String::from("no triangle beside it looks along the surface, so its segments turn too far");
            Fault::new(TOO_LONG, subject.clone(), detail).at(nodes[here.nodes[after(side)] as usize].at)
        };
        if nodes.len() > limit {
            let detail = format!("after {} more nodes some triangles still look along the surface, as beside a hole that is far thinner than its depth", nodes.len() - start);
            return Err(Fault::new(TOO_LONG, subject.clone(), detail).at(nodes[here.nodes[after(side)] as usize].at));
        }
        // The middle of such a triangle's long side is as near to the rim, so splitting that never ends.
        if let Some((height, behind)) = flat.behind(cell as u32).filter(|_| is_behind) {
            if height < FLAT && flat.insert(behind).is_ok() {
                nodes.push(node_at(geometry, face, chart.uv(behind)));
                continue;
            }
        }
        // Rounding may put it beside the side.
        if side_of(a, b, middle) == 0 {
            flat.split_side(cell as u32, side, middle);
        } else {
            // Its middle is one of its ends once the side is down to a step.
            flat.insert(middle).map_err(|_| too_long())?;
        }
        nodes.push(node_at(geometry, face, chart.uv(middle)));
    }
    Ok(())
}

/// Closes the ends at the poles, and forgets the parameters.
#[allow(clippy::too_many_arguments)]
fn close(
    geometry: &dyn Geometry, face: Id<Face>, flat: Flat, mut nodes: Vec<Node>, ends: Option<[End; 2]>,
    ranges: [Range; 2], far: Place, tips: [Option<u32>; 2], skin: &Skin, subject: &Subject,
) -> Result<Patch, Fault> {
    let mut cells: Vec<[u32; 3]> = flat.cells.iter().map(|cell| cell.nodes).collect();
    let mut across: Vec<[u32; 3]> = flat.cells.iter().map(|cell| cell.across).collect();
    let mut fixed: Vec<[bool; 3]> = flat.cells.iter().map(|cell| cell.fixed).collect();
    let mut poles = [None; 2];
    // Fans of both ends, which find their neighbours by the node that they start from
    let mut starts = std::collections::HashMap::new();
    for number in 0..flat.cells.len() {
        let here = &flat.cells[number];
        for k in 0..3 {
            if here.across[k] != NONE || here.fixed[k] {
                continue;
            }
            let (a, b) = (here.places[after(k)], here.places[before(k)]);
            let row = if a[1] == 0 && b[1] == 0 { 0 } else { 1 };
            let pole = ends.and_then(|ends| ends[row].pole).filter(|_| row == 0 || (a[1] == far[1] && b[1] == far[1]));
            let Some(v) = pole else {
                let detail = String::from("the face goes on beyond its loops");
                return Err(Fault::new(OPEN_FACE, subject.clone(), detail).at(nodes[here.nodes[after(k)] as usize].at));
            };
            let tip = *poles[row].get_or_insert_with(|| {
                let mut node = node_at(geometry, face, [ranges[0].low, v]);
                if let Some(number) = tips[row] {
                    // A cone has no normal at its tip.
                    let half_turn = geometry.on_face(face, [ranges[0].low + TAU / 2.0, v]).normal;
                    let is_smooth = node.normal.is_some_and(|normal| dot(normal, half_turn) > 0.999);
                    node = Node { at: skin.position(number), number: Some(number), ..node };
                    if !is_smooth {
                        node.normal = None;
                    }
                }
                nodes.push(node);
                nodes.len() as u32 - 1
            });
            let new = cells.len() as u32;
            let (from, to) = (here.nodes[after(k)], here.nodes[before(k)]);
            cells.push([tip, to, from]);
            across.push([4 * number as u32 + k as u32, NONE, NONE]);
            fixed.push([false; 3]);
            across[number][k] = 4 * new;
            starts.insert((row, to), new);
        }
    }
    // (tip, to, from) shares its side from `from` to the tip with the triangle that starts at `from`.
    for number in flat.cells.len()..cells.len() {
        let [tip, _, from] = cells[number];
        let row = if poles[0] == Some(tip) { 0 } else { 1 };
        let Some(&next) = starts.get(&(row, from)) else {
            return Err(Fault::new(OPEN_FACE, subject.clone(), String::from("the face doesn't close around its pole")));
        };
        across[number][1] = 4 * next + 2;
        across[next as usize][2] = 4 * number as u32 + 1;
    }
    for (row, tip) in tips.iter().enumerate() {
        if let (Some(number), None) = (tip, poles[row]) {
            let detail = format!("its node {} isn't inside of its loops", number);
            return Err(Fault::new(OPEN_FACE, subject.clone(), detail).at(skin.position(*number)));
        }
    }

    // Numbers without the helpers that are gone
    let mut numbers = vec![NONE; nodes.len()];
    let mut kept = Vec::new();
    for corner in cells.iter_mut().flatten() {
        let number = &mut numbers[*corner as usize];
        if *number == NONE {
            *number = kept.len() as u32;
            kept.push(nodes[*corner as usize].clone());
        }
        *corner = *number;
    }
    Ok(Patch::new(face, kept, cells, across, fixed))
}
