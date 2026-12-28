//! How far a sweep is from one with layers of one thickness, square to the sides around them

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use geom_api::vector::{Vector, between, distance, dot, length, sub};
use geom_api::{Edge, Face, Geometry};
use mesh_surface::Outline;

use crate::sweep::{Pair, Rim, Sweep};
use crate::view::View;

/// The strain is 1 if layers lean by this, as the tangent of an angle: 20 degrees,
pub(crate) const LEAN: f64 = 0.36;
/// or if the ends or the layers are off a right angle with the sides by this many degrees,
pub(crate) const SLANT: f64 = 50.0;
/// or if the body is this many times as thick at one place as at another,
pub(crate) const UNEVEN: f64 = 5.0;
/// or if two of its sides are this many times as far apart at one end as at the other.
pub(crate) const PINCH: f64 = 2.2;

/// How badly the elements of a sweep will be shaped, with elements of about some size: up to 1 is good enough. `slant` is by how many degrees the
/// ends are off a right angle with the sides. An error is an edge where the elements would have to be on the wrong side of a face, and by how many
/// degrees their sides are off the way into it.
pub fn strain(view: &View, sweep: &Sweep, slant: f64, size: f64) -> Result<f64, (Id<Edge>, f64)> {
    let geometry = view.geometry;
    let rims: Vec<(Vec<f64>, Vec<Id<Edge>>)> = sweep.rims.iter().map(|rim| steps(geometry, rim)).collect();
    // The way through the middle of the body, and those along its rims
    let area = sweep.caps.iter().flatten().map(|&face| geometry.area(face).value).sum::<f64>() / 2.0;
    let mut ways: Vec<f64> = rims.iter().map(|rim| rim.0.iter().sum()).collect();
    ways.push(geometry.volume(sweep.body).value / area);
    let above: BTreeMap<Id<Edge>, Pair> = sweep.rungs.iter().map(|pair| (pair.edges[0], *pair)).collect();
    let climbs: Vec<Climb> = sweep.rims.iter().map(|rim| Climb::new(view, rim, &above)).collect();
    let rails: Vec<Vec<Rail>> = climbs.iter().map(Climb::rails).collect();
    let long = |rail: &Rail| rail.points.windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>();
    let all = ways.iter().copied().chain(climbs.iter().flat_map(|climb| climb.places().map(|place| long(&climb.rail(place)))));
    let [least, most] = all.fold([f64::INFINITY, 0.0f64], |[least, most], way| [least.min(way), most.max(way)]);
    let (tilt, narrow) = between_ends(view, &climbs, &rails, &rims, size);
    let slant = slant.max(tilt).max(slant_inside(view, sweep)?);
    let pinch = pinch(&climbs).max(narrow);
    Ok((lean(geometry, &rims, size) / LEAN).max(slant / SLANT).max((most / least - 1.0) / (UNEVEN - 1.0)).max((pinch - 1.0) / (PINCH - 1.0)))
}

/// By how many degrees the ways through a body are off right angles with its ends, at edges inside of these. An error is as for `strain`.
pub fn slant_inside(view: &View, sweep: &Sweep) -> Result<f64, (Id<Edge>, f64)> {
    let area = sweep.caps.iter().flatten().map(|&face| view.geometry.area(face).value).sum::<f64>() / 2.0;
    // A way that is short for how wide the body is goes straight.
    if view.geometry.volume(sweep.body).value / area >= area.sqrt() {
        return Ok(0.0);
    }
    let (own, edge) = skew(view, sweep);
    match edge.filter(|_| own >= 90.0) {
        Some(edge) => Err((edge, own)),
        // The layer around it and what is inside share the angle.
        None => Ok(if sweep.is_wrapped { own / 2.0 } else { own }),
    }
}

/// How many times as far apart two rims are at one end of the sweep as at the other, at most, where they are the closest to each other. What is less
/// than `LITTLE` above the answer may be left out.
fn pinch(climbs: &[Climb]) -> f64 {
    let spans: Vec<Span> = climbs.iter().map(Span::new).collect();
    let mut most = 1.0f64;
    for (k, one) in spans.iter().enumerate() {
        for other in &spans[k + 1..] {
            for end in [0, 1] {
                if one.most(other, end) < most + LITTLE {
                    continue;
                }
                let apart = |places: [f64; 2]| [end, 1 - end].map(|end| distance(one.climb.ends(places[0])[end], other.climb.ends(places[1])[end]));
                let [near, far] = apart(closest(one, other, end));
                most = most.max(far / near);
            }
        }
    }
    most
}

const LITTLE: f64 = 1e-6;

/// Many places of a rim, and boxes that hold all of them
struct Span<'c, 'b, 'a> {
    climb: &'c Climb<'b, 'a>,
    places: Vec<f64>,
    /// Where the places are at the two ends of the sweep
    points: [Vec<Vector>; 2],
    around: [[Vector; 2]; 2],
    /// A box for the ways from the one end to the other
    ways: [Vector; 2],
}

/// A box that holds a curve on which these points are. Between two of them it doesn't leave them by more than the largest step.
fn held(points: &[Vector]) -> [Vector; 2] {
    let step = points.windows(2).map(|pair| distance(pair[0], pair[1])).fold(0.0, f64::max);
    [(-1.0, f64::min as fn(f64, f64) -> f64), (1.0, f64::max)].map(|(side, further)| {
        [0, 1, 2].map(|k| points.iter().map(|point| point[k]).fold(-side * f64::INFINITY, further) + side * step)
    })
}

impl<'c, 'b, 'a> Span<'c, 'b, 'a> {
    fn new(climb: &'c Climb<'b, 'a>) -> Span<'c, 'b, 'a> {
        let places: Vec<f64> = climb.places().collect();
        let (low, high): (Vec<Vector>, Vec<Vector>) = places.iter().map(|&place| climb.ends(place)).map(|[low, high]| (low, high)).unzip();
        let ways: Vec<Vector> = low.iter().zip(&high).map(|(&low, &high)| sub(high, low)).collect();
        Span { climb, places, around: [held(&low), held(&high)], ways: held(&ways), points: [low, high] }
    }

    /// `pinch` for two rims is no more than this: they are as far apart as at this end, and further by the difference of their ways.
    fn most(&self, other: &Span, end: usize) -> f64 {
        let ([low, high], [others_low, others_high]) = (self.around[end], other.around[end]);
        let near = length([0, 1, 2].map(|k| (others_low[k] - high[k]).max(low[k] - others_high[k]).max(0.0)));
        let [low, high] = self.ways;
        let [others_low, others_high] = other.ways;
        let further = length([0, 1, 2].map(|k| (others_high[k] - low[k]).abs().max((high[k] - others_low[k]).abs())));
        if near > 0.0 { 1.0 + further / near } else { f64::INFINITY }
    }
}

/// How many places of each edge are compared before the best two are refined
const ROUGH: usize = 32;
/// How often the reach of that is halved
const FINER: usize = 10;

/// The places of two rims that are the closest to each other at one end of the sweep
fn closest(one: &Span, other: &Span, end: usize) -> [f64; 2] {
    let mut best = ([0.0; 2], f64::INFINITY);
    for (&a, &from) in one.places.iter().zip(&one.points[end]) {
        for (&b, &to) in other.places.iter().zip(&other.points[end]) {
            let apart = distance(from, to);
            if apart < best.1 {
                best = ([a, b], apart);
            }
        }
    }
    let (one, other) = (one.climb, other.climb);
    let mut reach = 0.5 / ROUGH as f64;
    for _ in 0..FINER {
        let [a, b] = best.0;
        for (up, along) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let places = [one.kept(a + up * reach), other.kept(b + along * reach)];
            let apart = distance(one.ends(places[0])[end], other.ends(places[1])[end]);
            if apart < best.1 {
                best = (places, apart);
            }
        }
        reach *= 0.5;
    }
    best.0
}

/// By how many degrees a way is off the one that leads from a face straight into the material
fn off(view: &View, face: Id<Face>, at: Vector, way: Vector) -> f64 {
    (-dot(view.normal(face, at), way) / length(way)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// By how many degrees the straight ways between edges inside the source and those inside the target are off right angles with these ends, at most, and
/// at which edge
fn skew(view: &View, sweep: &Sweep) -> (f64, Option<Id<Edge>>) {
    let ends = [0, 1].map(|end| sweep.caps.iter().map(|cap| cap[end]).collect::<BTreeSet<Id<Face>>>());
    let mut most = (0.0f64, None);
    for pair in &sweep.pairs {
        let [Some(from), Some(to)] = pair.edges.map(|edge| view.beside(edge).map(|beside| beside.faces.map(|side| side.0))) else { continue };
        if !from.iter().all(|face| ends[0].contains(face)) {
            continue;
        }
        for place in 0..PLACES {
            let part = (place as f64 + OFF) / PLACES as f64;
            let (one, other) = (view.strand(pair.edges[0]).point(part), view.strand(pair.edges[1]).point(pair.turn.of(part)));
            let (up, down) = (sub(other, one), sub(one, other));
            let own = from.iter().map(|&face| (off(view, face, one, up), Some(pair.edges[0]))).chain(to.iter().map(|&face| (off(view, face, other, down), Some(pair.edges[1]))));
            most = own.fold(most, |most, own| if own.0 > most.0 { own } else { most });
        }
    }
    most
}

/// How many places of each edge are looked at
const PLACES: usize = 8;
/// Where the first one is, as a part of the step between two. Halfway, a nozzle's edge on a shell is as high as on average, everywhere.
const OFF: f64 = 0.25;

/// A way up along a rim: the points where its steps end, and the faces between them
struct Rail {
    points: Vec<Vector>,
    faces: Vec<Id<Face>>,
}

/// The ways up along a rim
struct Climb<'b, 'a> {
    view: &'b View<'a>,
    /// The edges at the source
    low: Vec<Id<Edge>>,
    /// The face above each edge
    beyond: BTreeMap<Id<Edge>, Id<Face>>,
    above: &'b BTreeMap<Id<Edge>, Pair>,
}

impl<'b, 'a> Climb<'b, 'a> {
    fn new(view: &'b View<'a>, rim: &Rim, above: &'b BTreeMap<Id<Edge>, Pair>) -> Climb<'b, 'a> {
        let mut beyond: BTreeMap<Id<Edge>, Id<Face>> = BTreeMap::new();
        let low = |outline: &Outline| match outline {
            Outline::Corners([low, ..]) | Outline::Rings([low, _]) => low.iter().map(|step| step.0).collect::<Vec<_>>(),
        };
        for band in rim.steps.iter().flatten() {
            low(&band.outline).into_iter().for_each(|edge| drop(beyond.insert(edge, band.face)));
        }
        Climb { view, low: rim.steps[0].iter().flat_map(|band| low(&band.outline)).collect(), beyond, above }
    }

    /// The way that starts at a place: the number of an edge at the source and a part of it
    fn rail(&self, place: f64) -> Rail {
        let k = (place.floor() as usize).min(self.low.len() - 1);
        let (mut edge, mut part) = (self.low[k], place - k as f64);
        let mut rail = Rail { points: vec![self.view.strand(edge).point(part)], faces: Vec::new() };
        while let (Some(&face), Some(pair)) = (self.beyond.get(&edge), self.above.get(&edge)) {
            (edge, part) = (pair.edges[1], pair.turn.of(part));
            rail.points.push(self.view.strand(edge).point(part));
            rail.faces.push(face);
        }
        rail
    }

    /// The edges at the target
    fn high(&self) -> Vec<Id<Edge>> {
        let last = |mut edge: Id<Edge>| {
            while let (true, Some(pair)) = (self.beyond.contains_key(&edge), self.above.get(&edge)) {
                edge = pair.edges[1];
            }
            edge
        };
        self.low.iter().map(|&edge| last(edge)).collect()
    }

    /// Many places
    fn places(&self) -> impl Iterator<Item = f64> + use<> {
        (0..self.low.len() * ROUGH).map(|k| (k as f64 + 0.5) / ROUGH as f64)
    }

    fn ends(&self, place: f64) -> [Vector; 2] {
        let points = self.rail(place).points;
        [points[0], points[points.len() - 1]]
    }

    /// A place that may be past the last one or before the first one
    fn kept(&self, place: f64) -> f64 {
        place.rem_euclid(self.low.len() as f64)
    }

    fn rails(&self) -> Vec<Rail> {
        (0..self.low.len() * PLACES).map(|k| self.rail((k as f64 + OFF) / PLACES as f64)).collect()
    }
}

/// Where a step of a rim ends: by how many degrees the layers from there to the nearest rim are off right angles with the sides, and how many times as
/// far the two are apart at an end of the sweep as there, or there as at an end. The most of both.
fn between_ends(view: &View, climbs: &[Climb], rails: &[Vec<Rail>], rims: &[(Vec<f64>, Vec<Id<Edge>>)], size: f64) -> (f64, f64) {
    if rims.len() < 2 || rims.iter().all(|rim| rim.0.len() < 2) {
        return (0.0, 1.0);
    }
    let highs: Vec<Vec<Id<Edge>>> = climbs.iter().map(Climb::high).collect();
    let mut most = 0.0f64;
    let mut narrow = 1.0f64;
    for (i, (steps, _)) in rims.iter().enumerate() {
        let ends = heights(steps, size);
        for (level, end) in ends.iter().enumerate().take(steps.len()).skip(1) {
            for rail in rails[i].iter().filter(|rail| rail.faces.len() == steps.len()) {
                let from = rail.points[level];
                // The nearest place of another rim at the same layer
                let mut best: Option<(f64, Vector, Vec<Id<Face>>)> = None;
                for (j, (others, _)) in rims.iter().enumerate().filter(|(j, _)| *j != i) {
                    // A side with one step follows the others.
                    let part = if others.len() == 1 { end[1] } else { at(&heights(others, size), end[0]) };
                    let whole: f64 = others.iter().sum();
                    let mut below = 0.0;
                    let step = others.iter().position(|step| {
                        below += step / whole;
                        part <= below + 1e-9
                    }).unwrap_or(others.len() - 1);
                    let own = 1.0 - (below - part) * whole / others[step];
                    for other in rails[j].iter().filter(|other| other.faces.len() == others.len()) {
                        let chord = between(other.points[step], other.points[step + 1], own);
                        if best.as_ref().is_some_and(|best| distance(chord, from) > 1.5 * best.0 + distance(other.points[step], other.points[step + 1])) {
                            continue;
                        }
                        let to = view.geometry.project_to_face(other.faces[step], chord).point;
                        let far = distance(from, to);
                        if best.as_ref().is_none_or(|best| far < best.0) {
                            // At the end of a step it touches the next face too.
                            let next = (own > 0.99 && step + 1 < others.len()).then(|| other.faces[step + 1]);
                            best = Some((far, to, std::iter::once(other.faces[step]).chain(next).collect()));
                        }
                    }
                }
                let Some((far, to, faces)) = best else { continue };
                for (at, is_high) in [(rail.points[0], false), (rail.points[rail.points.len() - 1], true)] {
                    let others = (0..climbs.len()).filter(|&j| j != i).flat_map(|j| if is_high { &highs[j] } else { &climbs[j].low });
                    let room = others.map(|&edge| view.geometry.project_to_edge(edge, at).distance).fold(f64::INFINITY, f64::min);
                    narrow = narrow.max(far / room).max(room / far);
                }
                let way = sub(to, from);
                for face in [rail.faces[level - 1], rail.faces[level]] {
                    most = most.max(off(view, face, from, way));
                }
                for face in faces {
                    most = most.max(off(view, face, to, sub(from, to)));
                }
            }
        }
    }
    (most, narrow)
}

/// How long each step of a rim is on the way from source to target, and points along the rim's lowest side
fn steps(geometry: &dyn Geometry, rim: &Rim) -> (Vec<f64>, Vec<Id<Edge>>) {
    let long = |side: &mesh_surface::Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
    let mut low = Vec::new();
    let steps = rim.steps.iter().enumerate().map(|(k, bands)| {
        let of_band = bands.iter().map(|band| {
            let (below, height) = match &band.outline {
                Outline::Corners([below, one, _, other]) => (below, 0.5 * (long(one) + long(other))),
                Outline::Rings([below, above]) => (below, geometry.area(band.face).value / (0.5 * (long(below) + long(above)))),
            };
            if k == 0 {
                low.extend(below.iter().map(|step| step.0));
            }
            height
        });
        let heights: Vec<f64> = of_band.collect();
        heights.iter().sum::<f64>() / heights.len() as f64
    }).collect();
    (steps, low)
}

/// Where the layers end on a rim, as parts of the way from source to target, if each step has layers of one height
fn heights(steps: &[f64], size: f64) -> Vec<[f64; 2]> {
    let whole: f64 = steps.iter().sum();
    let counts: Vec<f64> = steps.iter().map(|step| (step / size).round().max(1.0)).collect();
    let count: f64 = counts.iter().sum();
    let mut at = [0.0; 2];
    let mut ends = vec![at];
    for (step, layers) in steps.iter().zip(&counts) {
        at = [at[0] + layers / count, at[1] + step / whole];
        ends.push(at);
    }
    ends
}

fn at(ends: &[[f64; 2]], part: f64) -> f64 {
    let k = ends.partition_point(|end| end[0] < part).clamp(1, ends.len() - 1);
    let ([a, x], [b, y]) = (ends[k - 1], ends[k]);
    x + (y - x) * ((part - a) / (b - a)).clamp(0.0, 1.0)
}

/// The tangent of the angle by which a layer leans at the most between two rims, with elements of about some size. 0 if only one has more than one step
fn lean(geometry: &dyn Geometry, rims: &[(Vec<f64>, Vec<Id<Edge>>)], size: f64) -> f64 {
    let mut most: f64 = 0.0;
    for (i, (steps, edges)) in rims.iter().enumerate() {
        for (other_steps, other_edges) in &rims[i + 1..] {
            // A side with one step follows the others.
            if steps.len() == 1 || other_steps.len() == 1 {
                continue;
            }
            let ends = [heights(steps, size), heights(other_steps, size)];
            let high = 0.5 * (steps.iter().sum::<f64>() + other_steps.iter().sum::<f64>());
            let off = ends.iter().flatten().map(|end| (at(&ends[0], end[0]) - at(&ends[1], end[0])).abs()).fold(0.0, f64::max) * high;
            let points = edges.iter().flat_map(|&edge| {
                let range = geometry.edge_range(edge);
                (0..12).map(move |k| geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 12.0).point)
            });
            let near = |point: Vector| other_edges.iter().map(|&edge| {
                let range = geometry.edge_range(edge);
                // Close enough for this
                (0..48).map(|k| distance(point, geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 48.0).point)).fold(f64::INFINITY, f64::min)
            }).fold(f64::INFINITY, f64::min);
            let apart = points.map(near).fold(f64::INFINITY, f64::min);
            most = most.max(off / apart.max(1e-9 * high));
        }
    }
    most
}
