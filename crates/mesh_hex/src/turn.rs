//! Which places of two edges or loops are across from each other

use std::f64::consts::PI;

use arena::Id;
use geom_api::vector::{Vector, distance, dot, scale};
use geom_api::{Edge, Face, Geometry};
use mesh_surface::{Side, Way};

use crate::arc::Arc;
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

/// A loop as one curve
struct Chain<'a> {
    arcs: Vec<(Arc<'a>, bool)>,
    /// How much of its length is behind at the start of each edge
    starts: Vec<f64>,
}

impl<'a> Chain<'a> {
    fn new(geometry: &'a dyn Geometry, side: &[(Id<Edge>, bool)]) -> Chain<'a> {
        let arcs: Vec<(Arc, bool)> = side.iter().map(|&(edge, is_forward)| (Arc::new(geometry, edge), is_forward)).collect();
        let whole: f64 = arcs.iter().map(|arc| arc.0.length()).sum();
        let mut starts = vec![0.0];
        for (arc, _) in &arcs {
            starts.push(starts[starts.len() - 1] + arc.length() / whole);
        }
        Chain { arcs, starts }
    }

    /// The edge and the part of its length at a part of the loop
    fn place(&self, part: f64) -> (usize, f64) {
        let part = part - part.floor();
        let k = self.starts[1..].partition_point(|&start| start <= part).min(self.arcs.len() - 1);
        let own = ((part - self.starts[k]) / (self.starts[k + 1] - self.starts[k])).clamp(0.0, 1.0);
        (k, if self.arcs[k].1 { own } else { 1.0 - own })
    }

    fn point(&self, part: f64) -> Vector {
        let (k, own) = self.place(part);
        self.arcs[k].0.point(own)
    }

    /// The direction of the loop at a part of it
    fn along(&self, part: f64) -> Vector {
        let (k, own) = self.place(part);
        let (arc, is_forward) = &self.arcs[k];
        scale(arc.along(own), if *is_forward { 1.0 } else { -1.0 })
    }

    fn length(&self) -> f64 {
        self.arcs.iter().map(|arc| arc.0.length()).sum()
    }

    fn has_vertex(&self) -> bool {
        !self.arcs[0].0.is_ring
    }
}

/// The least of a function that repeats after 1
fn least(value: &dyn Fn(f64) -> f64) -> f64 {
    let at = |k: usize| k as f64 / TURNS as f64;
    let mut best = (value(0.0), 0);
    for k in 1..TURNS {
        let own = value(at(k));
        // The first of several that are as good
        if own < best.0 * (1.0 - 1e-9) {
            best = (own, k);
        }
    }
    // The golden section
    let ratio = (5.0f64.sqrt() - 1.0) / 2.0;
    let (mut low, mut high) = (at(best.1) - at(1), at(best.1) + at(1));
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
/// body. `far` measures the way between a place of the first loop and one of the second. None if vertices aren't across from each other.
fn paired(one: &Chain, other: &Chain, far: &dyn Fn(f64, f64) -> f64) -> Option<(f64, Vec<Pair>)> {
    let count = one.arcs.len();
    if other.arcs.len() != count {
        return None;
    }
    let sum = |shift: f64| (0..PLACES).map(|k| k as f64 / PLACES as f64).map(|part| far(part, shift - part).powi(2)).sum::<f64>() / PLACES as f64;
    let shift = least(&sum);
    let way = sum(shift).sqrt();
    if count == 1 && !(one.has_vertex() && other.has_vertex()) {
        // The places by the loops' own ways, which may be against those of the edges
        let ways = [one.arcs[0].1, other.arcs[0].1];
        let shift = if ways[1] { shift } else { 1.0 - shift };
        let turn = Turn { is_back: ways[0] == ways[1], shift: if ways[0] { shift } else { shift + if ways[1] { -1.0 } else { 1.0 } } };
        return Some((way, vec![Pair { edges: [one.arcs[0].0.edge, other.arcs[0].0.edge], turn: Turn { shift: turn.shift.rem_euclid(1.0), ..turn } }]));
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
        let ((a, a_way), (b, b_way)) = (&one.arcs[k], &other.arcs[(first + 2 * count - k - 1) % count]);
        Pair { edges: [a.edge, b.edge], turn: Turn::plain(a_way != b_way) }
    });
    Some((way, pairs.collect()))
}

/// Pairs the two loops of a face by the shortest ways on it.
pub fn turned(geometry: &dyn Geometry, face: Id<Face>, low: &Side, high: &Side) -> Option<Vec<Pair>> {
    let (one, other, way) = (Chain::new(geometry, low), Chain::new(geometry, high), Way::new(geometry, face));
    let from: Vec<_> = (0..PLACES).map(|k| k as f64 / PLACES as f64).map(|part| way.start(one.point(part), one.along(part))).collect();
    let far = |part: f64, across: f64| way.length(&from[(part * PLACES as f64).round() as usize % PLACES], &way.on(other.point(across)));
    paired(&one, &other, &far).map(|found| found.1)
}

/// Pairs two loops of faces on opposite sides of a body by their distance, which comes first.
pub fn matched(view: &View, one: (Id<Face>, usize), other: (Id<Face>, usize)) -> Option<(f64, Vec<Pair>)> {
    let sides = [one, other].map(|(face, ring)| view.ring(face, ring).iter().map(|step| (step.edge, step.is_forward)).collect::<Side>());
    let [a, b] = sides.each_ref().map(|side| Chain::new(view.geometry, side));
    let from: Vec<Vector> = (0..PLACES).map(|k| a.point(k as f64 / PLACES as f64)).collect();
    let far = |part: f64, across: f64| distance(from[(part * PLACES as f64).round() as usize % PLACES], b.point(across));
    let (way, pairs) = paired(&a, &b, &far)?;
    // Faces on different sides of the loops don't belong together, however near they are.
    let inward = |chain: &Chain, face: Id<Face>, edge: Id<Edge>, part: f64| {
        let (arc, is_forward) = chain.arcs.iter().find(|arc| arc.0.edge == edge)?;
        view.inward(face, edge, *is_forward, arc.at(part)).map(|found| found.0)
    };
    let pair = &pairs[0];
    let (into, beyond) = (inward(&a, one.0, pair.edges[0], 0.5)?, inward(&b, other.0, pair.edges[1], pair.turn.of(0.5))?);
    let angle = dot(into, beyond).clamp(-1.0, 1.0).acos();
    Some((way + a.length() * (angle / PI), pairs))
}
