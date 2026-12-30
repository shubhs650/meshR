//! How far a sweep is from one with layers of one thickness, square to the sides around them

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use geom_api::{ACROSS, Edge, Face, Geometry, Vertex};
use mesh_surface::Outline;

use crate::arc::Arc;
use crate::sweep::{Pair, Rim, Sweep};
use crate::view::View;

/// The strain is 1 if layers lean by this, as the tangent of an angle: 20 degrees,
pub(crate) const LEAN: f64 = 0.36;
/// or if the ends or the layers are off a right angle with the sides by this many degrees,
pub(crate) const SLANT: f64 = 50.0;
/// or if the body is this many times as thick at one place as at another,
pub(crate) const UNEVEN: f64 = 5.0;
/// or this many times if it goes around an axis. Elements near the axis are short then, but they lean nowhere.
const AROUND: f64 = 30.0;
/// or if two of its sides are this many times as far apart at one end as at the other,
pub(crate) const PINCH: f64 = 2.2;
/// or an edge inside its ends and a side, or two such edges, this many times. An outline that nearly touches a hole needs small elements, but good ones fit there.
const CLOSE: f64 = 5.0;
/// or if the ends have a corner of this many degrees at a line that was drawn inside of them, since the elements there are as narrow.
const CORNER: f64 = 30.0;

/// A face within an end of a long body that is so many degrees off a right angle with the ways up is doubted, since it nearly goes along them. Of
/// trial meshes of shafts with a conical hole in each end, those with 70 degrees had scaled Jacobians of 0.33 and those with 75 of 0.29. With 90, as
/// in the cylinder that a centre drill leaves, it was 0.12, or elements were turned over.
const STEEP: f64 = 80.0;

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
    let tracks: Vec<Track> = climbs.iter().map(Track::Rim).chain(inside(view, sweep).into_iter().map(|pair| Track::Inside(view, pair))).collect();
    let pinch = pinch(&tracks).max((narrow - 1.0) / (PINCH - 1.0));
    let uneven = if goes_around(geometry, sweep) { AROUND } else { UNEVEN };
    Ok((lean(geometry, &rims, size) / LEAN).max(slant / SLANT).max((most / least - 1.0) / (uneven - 1.0)).max(pinch))
}

/// The edges that lead up the sides
pub fn ups(sweep: &Sweep) -> impl Iterator<Item = &(Id<Edge>, bool)> {
    sweep.bands().filter_map(|band| match &band.outline {
        Outline::Corners(sides) => Some([&sides[1], &sides[3]]),
        Outline::Rings(_) => None,
    }).flatten().flatten()
}

/// Whether all edges that lead up the sides are parts of circles around one axis
pub fn goes_around(geometry: &dyn Geometry, sweep: &Sweep) -> bool {
    let mut axis: Option<[Vector; 2]> = None;
    let mut ups = ups(sweep).peekable();
    ups.peek().is_some() && ups.all(|step| {
        let strand = Arc::new(geometry, step.0);
        let [start, first, middle, last, end] = [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| strand.point(part));
        // The circle through three of the points
        let [a, b] = [sub(middle, start), sub(end, start)];
        let normal = cross(a, b);
        let double = 2.0 * dot(normal, normal);
        if double.sqrt() <= 1e-6 * length(a) * length(b) {
            return false;
        }
        let to = add(scale(cross(cross(a, b), a), dot(b, b) / double), scale(cross(b, cross(a, b)), dot(a, a) / double));
        let (centre, radius) = (add(start, to), length(to));
        let is_round = [first, last].iter().all(|&at| (distance(at, centre) - radius).abs() <= 1e-4 * radius && dot(sub(at, centre), normal).abs() <= 1e-4 * radius * length(normal));
        let [at, way] = *axis.get_or_insert([centre, scale(normal, 1.0 / length(normal))]);
        let off = length(cross(sub(centre, at), way));
        is_round && off <= 1e-4 * (radius + distance(centre, at)) && length(cross(normal, way)) <= 1e-4 * length(normal)
    })
}

/// By how many degrees the ways through a body are off right angles with its ends, at edges inside of these. An error is as for `strain`.
pub fn slant_inside(view: &View, sweep: &Sweep) -> Result<f64, (Id<Edge>, f64)> {
    let area = sweep.caps.iter().flatten().map(|&face| view.geometry.area(face).value).sum::<f64>() / 2.0;
    let (own, edge) = skew(view, sweep);
    // Layers of a body that is long for how wide it is have room to turn on the way. Where an end is nearly as steep as the sides that may not be enough.
    let is_long = view.geometry.volume(sweep.body).value / area >= area.sqrt();
    if is_long && own < STEEP {
        return Ok(0.0);
    }
    match edge.filter(|_| own >= 90.0 && !is_long) {
        Some(edge) => Err((edge, own)),
        // The layer around it and what is inside share the angle.
        None => Ok(if sweep.is_wrapped { own / 2.0 } else { own }),
    }
}

/// The strain from narrow corners that the ends have at lines drawn inside of them, or 0 if there are none. Wider ones say nothing about how elements lean, and corners at
/// lines that the geometry has itself are there whatever is cut.
pub fn narrow_inside(view: &View, sweep: &Sweep) -> f64 {
    let edges = &view.geometry.topology().edges;
    let within: BTreeSet<Id<Edge>> = inside(view, sweep).iter().flat_map(|pair| pair.edges).filter(|&edge| edges[edge].name.starts_with(ACROSS)).collect();
    let mut strain = 0.0f64;
    for &face in sweep.caps.iter().flatten().filter(|_| !within.is_empty()) {
        for ring in view.rings(face) {
            let steps = view.ring(face, ring);
            let is_inside = |k: usize| within.contains(&steps[k % steps.len()].edge);
            for (k, angle) in view.corners(face, ring).iter().enumerate() {
                if let Some(angle) = angle.filter(|&angle| angle < CORNER && (is_inside(k) || is_inside(k + steps.len() - 1))) {
                    strain = strain.max(CORNER / angle.max(1.0));
                }
            }
        }
    }
    strain
}

/// The edges inside the source with those across from them
fn inside<'s>(view: &View, sweep: &'s Sweep) -> Vec<&'s Pair> {
    let source: BTreeSet<Id<Face>> = sweep.caps.iter().map(|cap| cap[0]).collect();
    sweep.pairs.iter().filter(|pair| view.beside(pair.edges[0]).is_some_and(|beside| beside.faces.iter().all(|side| source.contains(&side.0)))).collect()
}

/// What goes from the source to the target: a whole rim, or an edge inside the ends
enum Track<'c, 'b, 'a> {
    Rim(&'c Climb<'b, 'a>),
    Inside(&'c View<'a>, &'c Pair),
}

impl Track<'_, '_, '_> {
    /// Where a place is at the two ends of the sweep
    fn ends(&self, place: f64) -> [Vector; 2] {
        match self {
            Track::Rim(climb) => climb.ends(place),
            Track::Inside(view, pair) => [view.strand(pair.edges[0]).point(place), view.strand(pair.edges[1]).point(pair.turn.of(place))],
        }
    }

    fn places(&self) -> Vec<f64> {
        match self {
            Track::Rim(climb) => climb.places().collect(),
            Track::Inside(..) => (0..ROUGH).map(|k| (k as f64 + 0.5) / ROUGH as f64).collect(),
        }
    }

    /// A place that may be past the last one or before the first one
    fn kept(&self, place: f64) -> f64 {
        match self {
            Track::Rim(climb) => climb.kept(place),
            Track::Inside(view, pair) if view.geometry.topology().edges[pair.edges[0]].ends.is_none() => place.rem_euclid(1.0),
            Track::Inside(..) => place.clamp(0.0, 1.0),
        }
    }

    /// The vertices at the source
    fn vertices(&self) -> BTreeSet<Id<Vertex>> {
        let (view, edges) = match self {
            Track::Rim(climb) => (climb.view, climb.low.clone()),
            Track::Inside(view, pair) => (*view, vec![pair.edges[0]]),
        };
        edges.into_iter().filter_map(|edge| view.geometry.topology().edges[edge].ends).flatten().collect()
    }
}

/// The strain from two rims or edges that are further apart at one end of the sweep than at the other, at most, where they are the closest to each other. Those that
/// meet are left out. What is less than `LITTLE` above the answer may be too, and so may an edge that is less than `SMALL` times as far away, since there may be
/// hundreds of them.
fn pinch(tracks: &[Track]) -> f64 {
    let spans: Vec<Span> = tracks.iter().map(Span::new).collect();
    let mut most = 0.0f64;
    for (k, one) in spans.iter().enumerate() {
        for other in &spans[k + 1..] {
            let (least, limit) = if let (Track::Rim(_), Track::Rim(_)) = (one.track, other.track) { (1.0, PINCH) } else { (SMALL, CLOSE) };
            for end in [0, 1] {
                if one.most(other, end) < least.max(1.0 + (limit - 1.0) * most + LITTLE) || !one.vertices.is_disjoint(&other.vertices) {
                    continue;
                }
                let apart = |places: [f64; 2]| [end, 1 - end].map(|end| distance(one.track.ends(places[0])[end], other.track.ends(places[1])[end]));
                let [near, far] = apart(closest(one, other, end));
                most = most.max((far / near - 1.0) / (limit - 1.0));
            }
        }
    }
    most
}

const LITTLE: f64 = 1e-6;
const SMALL: f64 = 1.2;

/// Many places of a rim or an edge, and boxes that hold all of them
struct Span<'t, 'c, 'b, 'a> {
    track: &'t Track<'c, 'b, 'a>,
    vertices: BTreeSet<Id<Vertex>>,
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

impl<'t, 'c, 'b, 'a> Span<'t, 'c, 'b, 'a> {
    fn new(track: &'t Track<'c, 'b, 'a>) -> Span<'t, 'c, 'b, 'a> {
        let places = track.places();
        let (low, high): (Vec<Vector>, Vec<Vector>) = places.iter().map(|&place| track.ends(place)).map(|[low, high]| (low, high)).unzip();
        let ways: Vec<Vector> = low.iter().zip(&high).map(|(&low, &high)| sub(high, low)).collect();
        Span { track, vertices: track.vertices(), places, around: [held(&low), held(&high)], ways: held(&ways), points: [low, high] }
    }

    /// They are no more than this many times as far apart at the other end: they are as far apart as at this end, and further by the difference of their ways.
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
/// How often the reach of that is halved, at most, and how often it is tried
const FINER: i32 = 10;
const OFTEN: usize = 40;

/// The places of two rims or edges that are the closest to each other at one end of the sweep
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
    let (one, other) = (one.track, other.track);
    let first = 0.5 / ROUGH as f64;
    let mut reach = first;
    for _ in 0..OFTEN {
        let ([a, b], before) = best;
        for (up, along) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let places = [one.kept(a + up * reach), other.kept(b + along * reach)];
            let apart = distance(one.ends(places[0])[end], other.ends(places[1])[end]);
            if apart < best.1 {
                best = (places, apart);
            }
        }
        // As far as it goes on getting closer, the steps stay long: those on one of the two may be much shorter than those on the other.
        if best.1 > (1.0 - 1e-3) * before {
            reach *= 0.5;
        }
        if reach < first * 0.5f64.powi(FINER) {
            break;
        }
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
            for (k, rail) in rails[i].iter().enumerate().filter(|(_, rail)| rail.faces.len() == steps.len()) {
                let from = rail.points[level];
                // The nearest place of another rim at the same layer
                let others = (0..rims.len()).filter(|&j| j != i).map(|j| {
                    let steps = &rims[j].0;
                    // A side with one step follows the others.
                    let part = if steps.len() == 1 { end[1] } else { at(&heights(steps, size), end[0]) };
                    Layer::new(&climbs[j], &rails[j], steps, part)
                });
                let Some((far, to, faces)) = nearest(view, &others.collect::<Vec<Layer>>(), from) else { continue };
                let (way, beside) = (sub(to, from), [rail.faces[level - 1], rail.faces[level]]);
                let along = sub(climbs[i].rail((k as f64 + OFF) / PLACES as f64 + BESIDE).points[level], from);
                let front = cross(along, sub(rail.points[steps.len()], rail.points[0]));
                let facing = beside.map(|face| -dot(view.normal(face, from), front)).into_iter().max_by(|a, b| a.abs().total_cmp(&b.abs())).expect("there are two");
                if dot(way, front) * facing <= 0.0 {
                    // Seen from here it is on the other side of a hole, and no layer goes there.
                    continue;
                }
                for (at, is_high) in [(rail.points[0], false), (rail.points[rail.points.len() - 1], true)] {
                    let others = (0..climbs.len()).filter(|&j| j != i).flat_map(|j| if is_high { &highs[j] } else { &climbs[j].low });
                    let room = others.map(|&edge| view.geometry.project_to_edge(edge, at).distance).fold(f64::INFINITY, f64::min);
                    narrow = narrow.max(far / room).max(room / far);
                }
                for face in beside {
                    most = most.max(off_with(view.normal(face, from), way, along));
                }
                for face in faces {
                    most = most.max(off(view, face, to, sub(from, to)));
                }
            }
        }
    }
    (most, narrow)
}

/// How far beside a place on an edge the next one is that tells in which direction the edge goes, as a part of it
const BESIDE: f64 = 1e-3;

/// By how many degrees a way that starts at a side goes up or down the side, where it may also go along it. Without that it is `off`: the angle with the way straight into the material.
fn off_with(normal: Vector, way: Vector, along: Vector) -> f64 {
    let sideways = dot(way, along) / length(along);
    let into = -dot(way, normal);
    let up = (dot(way, way) - sideways * sideways - into * into).max(0.0).sqrt();
    up.atan2(into.hypot(sideways) * into.signum()).to_degrees()
}

/// One layer on the sides along a rim: where it is on each way up
struct Layer<'c, 'b, 'a> {
    climb: &'c Climb<'b, 'a>,
    rails: &'c [Rail],
    /// How many steps the rim has, and in which one the layer is
    count: usize,
    step: usize,
    /// How far up this step, as a part of it
    part: f64,
}

impl<'c, 'b, 'a> Layer<'c, 'b, 'a> {
    /// `part` is how far up the whole rim it is.
    fn new(climb: &'c Climb<'b, 'a>, rails: &'c [Rail], steps: &[f64], part: f64) -> Layer<'c, 'b, 'a> {
        let whole: f64 = steps.iter().sum();
        let mut below = 0.0;
        let step = steps.iter().position(|step| {
            below += step / whole;
            part <= below + 1e-9
        }).unwrap_or(steps.len() - 1);
        Layer { climb, rails, count: steps.len(), step, part: 1.0 - (below - part) * whole / steps[step] }
    }

    fn is_on(&self, rail: &Rail) -> bool {
        rail.faces.len() == self.count
    }

    fn point(&self, rail: &Rail) -> Vector {
        between(rail.points[self.step], rail.points[self.step + 1], self.part)
    }
}

/// The nearest place to a point on some layers: how far it is, where, and the faces there
fn nearest(view: &View, layers: &[Layer], from: Vector) -> Option<(f64, Vector, Vec<Id<Face>>)> {
    // For each edge at the source, which way up is the nearest of some, how far away the layer is there, and how far it goes from one of them to the next
    let mut some: Vec<(&Layer, usize, f64, f64)> = Vec::new();
    for layer in layers {
        for (edge, rails) in layer.rails.chunks(PLACES).enumerate() {
            let points: Vec<Vector> = rails.iter().filter(|rail| layer.is_on(rail)).map(|rail| layer.point(rail)).collect();
            if points.len() < rails.len() {
                continue;
            }
            let (k, far) = points.iter().map(|&point| distance(point, from)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).expect("there are some places on each edge");
            some.push((layer, edge * PLACES + k, far, points.windows(2).map(|pair| distance(pair[0], pair[1])).fold(0.0, f64::max)));
        }
    }
    some.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut best: Option<(f64, Vector, Vec<Id<Face>>)> = None;
    for (layer, k, mut far, wide) in some {
        let rail = &layer.rails[k];
        // The face may bulge from the straight line between its two edges.
        if best.as_ref().is_some_and(|best| far - wide > 1.5 * best.0 + distance(rail.points[layer.step], rail.points[layer.step + 1])) {
            continue;
        }
        let mut place = (k as f64 + OFF) / PLACES as f64;
        let (mut point, mut faces) = (layer.point(rail), rail.faces.clone());
        let mut reach = 0.5;
        while reach * wide > 1e-3 * far && reach > 1e-6 {
            for side in [-1.0, 1.0] {
                let other = layer.climb.kept(place + side * reach / PLACES as f64);
                let rail = layer.climb.rail(other);
                if layer.is_on(&rail) && distance(layer.point(&rail), from) < far {
                    (place, point, faces) = (other, layer.point(&rail), rail.faces);
                    far = distance(point, from);
                }
            }
            reach *= 0.5;
        }
        let to = view.geometry.project_to_face(faces[layer.step], point).point;
        let far = distance(from, to);
        if best.as_ref().is_none_or(|best| far < best.0) {
            // At the end of a step it touches the next face too.
            let next = (layer.part > 0.99 && layer.step + 1 < layer.count).then(|| faces[layer.step + 1]);
            best = Some((far, to, std::iter::once(faces[layer.step]).chain(next).collect()));
        }
    }
    best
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
            // Close enough for this: many places of the one and the nearest ones of the other, both ways, since one may have much longer edges
            let near = |from: &[Id<Edge>], to: &[Id<Edge>]| {
                let points = from.iter().flat_map(|&edge| {
                    let range = geometry.edge_range(edge);
                    (0..12).map(move |k| geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 12.0).point)
                });
                points.flat_map(|point| to.iter().map(move |&edge| geometry.project_to_edge(edge, point).distance)).fold(f64::INFINITY, f64::min)
            };
            let apart = near(edges, other_edges).min(near(other_edges, edges));
            most = most.max(off / apart.max(1e-9 * high));
        }
    }
    most
}
