//! Which places of two edges or loops are across from each other

use std::f64::consts::PI;
use std::rc::Rc;

use arena::Id;
use geom_api::vector::{Vector, add, distance, dot, scale};
use geom_api::{Edge, Face, Geometry};
use mesh_surface::{PIECES, Side, Way};

use crate::arc::Arc;
use crate::spread::{Sides, Spread};
use crate::sweep::Pair;
use crate::view::View;

/// From a part of one edge's length to that of another one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// Whether one grows while the other falls
    pub is_back: bool,
    pub shift: f64,
}

impl Turn {
    pub const NONE: Turn = Turn { is_back: false, shift: 0.0 };

    /// Between edges that start and end across from each other
    pub fn plain(is_same_way: bool) -> Turn {
        Turn { is_back: !is_same_way, shift: if is_same_way { 0.0 } else { 1.0 } }
    }

    pub fn of(self, part: f64) -> f64 {
        self.shift + if self.is_back { -part } else { part }
    }

    /// This one, and then another one
    pub fn then(self, next: Turn) -> Turn {
        Turn { is_back: self.is_back != next.is_back, shift: next.of(self.shift) }
    }

    pub fn back(self) -> Turn {
        Turn { is_back: self.is_back, shift: if self.is_back { self.shift } else { -self.shift } }
    }
}

/// How far two vertices may be from being across from each other, as a part of the way between them
const ASKEW: f64 = 0.35;

/// How many places of a loop are compared
const PLACES: usize = 16;
/// How many ways to turn it are tried before the best one is refined
const TURNS: usize = 48;

/// How much what keeps the rings between two loops from looking like the first one counts beside the length of the ways, both squared. A loop with ridges
/// fits another one in several turns, and only one of them leads along the ridges.
const SHAPE: f64 = 100.0;

/// Into how many equal parts an edge is cut to find its points quickly
const CUTS: usize = 128;

/// An edge with the points between equal parts of it
pub struct Strand<'a> {
    pub arc: Arc<'a>,
    points: Vec<Vector>,
}

impl<'a> Strand<'a> {
    pub fn new(geometry: &'a dyn Geometry, edge: Id<Edge>) -> Strand<'a> {
        let arc = Arc::new(geometry, edge);
        let points = (0..=CUTS).map(|k| arc.point(k as f64 / CUTS as f64)).collect();
        Strand { arc, points }
    }

    /// A point, by the cubic through the four nearest known ones. That is far closer than places have to be across from each other.
    pub fn point(&self, part: f64) -> Vector {
        let at = if self.arc.is_ring { part - part.floor() } else { part } * CUTS as f64;
        let first = (at.floor() as usize).clamp(1, CUTS - 2) - 1;
        let t = at - first as f64;
        let weights = [-(t - 1.0) * (t - 2.0) * (t - 3.0) / 6.0, t * (t - 2.0) * (t - 3.0) / 2.0, -t * (t - 1.0) * (t - 3.0) / 2.0, t * (t - 1.0) * (t - 2.0) / 6.0];
        weights.iter().zip(&self.points[first..]).fold([0.0; 3], |sum, (&weight, &point)| add(sum, scale(point, weight)))
    }
}

/// A loop as one curve
struct Chain<'a> {
    strands: Vec<(Rc<Strand<'a>>, bool)>,
    /// How much of its length is behind at the start of each edge
    starts: Vec<f64>,
}

impl<'a> Chain<'a> {
    fn new(side: &[(Id<Edge>, bool)], strand: &dyn Fn(Id<Edge>) -> Rc<Strand<'a>>) -> Chain<'a> {
        let strands: Vec<(Rc<Strand>, bool)> = side.iter().map(|&(edge, is_forward)| (strand(edge), is_forward)).collect();
        let whole: f64 = strands.iter().map(|own| own.0.arc.length()).sum();
        let mut starts = vec![0.0];
        for (own, _) in &strands {
            starts.push(starts[starts.len() - 1] + own.arc.length() / whole);
        }
        Chain { strands, starts }
    }

    /// The edge and the part of its length at a part of the loop
    fn place(&self, part: f64) -> (usize, f64) {
        let part = part - part.floor();
        let k = self.starts[1..].partition_point(|&start| start <= part).min(self.strands.len() - 1);
        let own = ((part - self.starts[k]) / (self.starts[k + 1] - self.starts[k])).clamp(0.0, 1.0);
        (k, if self.strands[k].1 { own } else { 1.0 - own })
    }

    fn point(&self, part: f64) -> Vector {
        let (k, own) = self.place(part);
        self.strands[k].0.point(own)
    }

    /// The direction of the loop at a part of it
    fn along(&self, part: f64) -> Vector {
        let (k, own) = self.place(part);
        let (strand, is_forward) = &self.strands[k];
        scale(strand.arc.along(own), if *is_forward { 1.0 } else { -1.0 })
    }

    /// The part of the loop that is nearest to a point
    fn nearest(&self, geometry: &dyn Geometry, point: Vector) -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for (k, (strand, is_forward)) in self.strands.iter().enumerate() {
            let on = geometry.project_to_edge(strand.arc.edge, point);
            if on.distance < best.0 {
                let own = strand.arc.part(on.t);
                best = (on.distance, self.starts[k] + (self.starts[k + 1] - self.starts[k]) * if *is_forward { own } else { 1.0 - own });
            }
        }
        best.1
    }

    fn length(&self) -> f64 {
        self.strands.iter().map(|own| own.0.arc.length()).sum()
    }

    fn has_vertex(&self) -> bool {
        !self.strands[0].0.arc.is_ring
    }
}

/// The least of a function that repeats after 1. Between loops that are close together it has a narrow valley, and `guesses` are places in it. How wide
/// the valley is there follows from the value, by `reach`.
fn least(value: &dyn Fn(f64) -> f64, guesses: &[f64], reach: &dyn Fn(f64) -> f64) -> f64 {
    let even = (0..TURNS).map(|k| k as f64 / TURNS as f64);
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for (k, at) in even.chain(guesses.iter().copied()).enumerate() {
        let own = value(at);
        // The first of several that are as good
        if own < best.0 * (1.0 - 1e-9) {
            let wide = 1.0 / TURNS as f64;
            best = (own, at, if k < TURNS { wide } else { wide.min(reach(own)) });
        }
    }
    // The golden section
    let ratio = (5.0f64.sqrt() - 1.0) / 2.0;
    let (mut low, mut high) = (best.1 - best.2, best.1 + best.2);
    let (mut a, mut b) = (high - ratio * (high - low), low + ratio * (high - low));
    let (mut at_a, mut at_b) = (value(a), value(b));
    while high - low > 1e-9 {
        if at_a < at_b {
            (high, b, at_b) = (b, a, at_a);
            a = high - ratio * (high - low);
            at_a = value(a);
        } else {
            (low, a, at_a) = (a, b, at_b);
            b = low + ratio * (high - low);
            at_b = value(b);
        }
    }
    let shift = (low + high) / 2.0;
    // Models are often even, so a round part is meant if it is near.
    let round = (shift * 48.0).round() / 48.0;
    if (shift - round).abs() < 1e-5 { round.rem_euclid(1.0) } else { shift.rem_euclid(1.0) }
}

/// Pairs the edges of two loops, both given with the face between them on their left, or both as seen from outside on opposite sides of a
/// body. For a turn, `ways` gives the mean square of the ways between places of both loops, and what comes on top of it in the choice. `guesses` are
/// turns that may be right. None if vertices aren't across from each other.
fn paired(one: &Chain, other: &Chain, ways: &dyn Fn(f64) -> (f64, f64), guesses: &[f64]) -> Option<(f64, Vec<Pair>)> {
    let count = one.strands.len();
    if other.strands.len() != count {
        return None;
    }
    let sum = |shift: f64| {
        let (way, more) = ways(shift);
        way + more
    };
    let shift = least(&sum, guesses, &|value| value.sqrt() / other.length());
    let way = ways(shift).0.sqrt();
    if count == 1 && !(one.has_vertex() && other.has_vertex()) {
        // The places by the loops' own ways, which may be against those of the edges
        let ways = [one.strands[0].1, other.strands[0].1];
        let shift = if ways[1] { shift } else { 1.0 - shift };
        let turn = Turn { is_back: ways[0] == ways[1], shift: if ways[0] { shift } else { shift + if ways[1] { -1.0 } else { 1.0 } } };
        return Some((way, vec![Pair { edges: [one.strands[0].0.arc.edge, other.strands[0].0.arc.edge], turn: Turn { shift: turn.shift.rem_euclid(1.0), ..turn } }]));
    }
    // The vertex across from the first one
    let off = |k: usize| {
        let off = other.starts[k] - shift;
        off - off.round()
    };
    let first = (0..count).min_by(|&a, &b| off(a).abs().total_cmp(&off(b).abs()))?;
    let is_askew = (0..count).any(|k| {
        let off = other.starts[(first + count - k) % count] - (shift - one.starts[k]);
        (off - off.round()).abs() * other.length() > ASKEW * way
    });
    if is_askew {
        return None;
    }
    let pairs = (0..count).map(|k| {
        let ((a, a_way), (b, b_way)) = (&one.strands[k], &other.strands[(first + 2 * count - k - 1) % count]);
        Pair { edges: [a.arc.edge, b.arc.edge], turn: Turn::plain(a_way != b_way) }
    });
    Some((way, pairs.collect()))
}

/// Pairs the two loops of a face by the shortest ways on it between which the rings keep their shape.
pub fn turned<'a>(
    geometry: &'a dyn Geometry, face: Id<Face>, low: &Side, high: &Side, strand: &dyn Fn(Id<Edge>) -> Rc<Strand<'a>>,
) -> Option<Vec<Pair>> {
    let (one, other, way) = (Chain::new(low, strand), Chain::new(high, strand), Way::new(geometry, face));
    let parts: Vec<f64> = (0..PLACES).map(|k| k as f64 / PLACES as f64).collect();
    let from: Vec<_> = parts.iter().map(|&part| way.start(one.point(part), one.along(part))).collect();
    let ring: Vec<Vector> = from.iter().map(|start| start.on.point).collect();
    let spread = Spread::new(ring.clone(), &[true; PLACES], &Sides::new());
    let ways = |shift: f64| {
        let places: Vec<_> = parts.iter().zip(&from).map(|(&part, from)| way.places(from, &way.on(other.point(shift - part)))).collect();
        let long: f64 = places.iter().map(|places| places.windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>().powi(2)).sum();
        // By how much each ring isn't an affine image of the first one
        let off = (1..PIECES).map(|piece| {
            let own: Vec<Vector> = places.iter().map(|places| places[piece]).collect();
            let image = spread.affine(&own);
            ring.iter().zip(&own).map(|(&at, &own)| distance(image(at), own).powi(2)).sum::<f64>()
        }).fold(0.0, f64::max);
        (long / PLACES as f64, SHAPE * off / PLACES as f64)
    };
    let guesses: Vec<f64> = parts.iter().map(|&part| part + other.nearest(geometry, one.point(part))).collect();
    paired(&one, &other, &ways, &guesses).map(|found| found.1)
}

/// Pairs two loops of faces on opposite sides of a body by their distance, which comes first.
pub fn matched(view: &View, one: (Id<Face>, usize), other: (Id<Face>, usize)) -> Option<(f64, Vec<Pair>)> {
    let sides = [one, other].map(|(face, ring)| view.ring(face, ring).iter().map(|step| (step.edge, step.is_forward)).collect::<Side>());
    let [a, b] = sides.each_ref().map(|side| Chain::new(side, &|edge| view.strand(edge)));
    let from: Vec<Vector> = (0..PLACES).map(|k| a.point(k as f64 / PLACES as f64)).collect();
    let far = |shift: f64| from.iter().enumerate().map(|(k, &from)| distance(from, b.point(shift - k as f64 / PLACES as f64)).powi(2)).sum::<f64>();
    let (way, pairs) = paired(&a, &b, &|shift| (far(shift) / PLACES as f64, 0.0), &[])?;
    // Faces on different sides of the loops don't belong together, however near they are.
    let inward = |chain: &Chain, face: Id<Face>, edge: Id<Edge>, part: f64| {
        let (strand, is_forward) = chain.strands.iter().find(|own| own.0.arc.edge == edge)?;
        view.inward(face, edge, *is_forward, strand.arc.at(part)).map(|found| found.0)
    };
    let pair = &pairs[0];
    let (into, beyond) = (inward(&a, one.0, pair.edges[0], 0.5)?, inward(&b, other.0, pair.edges[1], pair.turn.of(0.5))?);
    let angle = dot(into, beyond).clamp(-1.0, 1.0).acos();
    Some((way + a.length() * (angle / PI), pairs))
}
