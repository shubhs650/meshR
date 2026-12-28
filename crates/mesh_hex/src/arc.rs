//! Edges by their length: the parameter at each part of it, and the other way round

use arena::Id;
use geom_api::vector::{Vector, length};
use geom_api::{Edge, Geometry};

/// Into how many pieces an edge is cut at least. Gauss's rule is used in each.
const PIECES: usize = 64;

/// A piece is halved while the speed of the parameter changes by more than this factor within it, as at a knot of a spline. The rule would count the length on one side of
/// the knot with the speed of the other, and nodes would come out at the same place.
const EVEN: f64 = 1.1;

/// How often a piece is halved at most, so that one with a knot within it gets shorter than anything that matters
const HALVINGS: usize = 24;

/// Gauss's rule with 5 points between -1 and 1
const GAUSS: [[f64; 2]; 5] = [
    [0.0, 0.568_888_888_888_888_9],
    [-0.538_469_310_105_683_1, 0.478_628_670_499_366_5],
    [0.538_469_310_105_683_1, 0.478_628_670_499_366_5],
    [-0.906_179_845_938_664, 0.236_926_885_056_189_1],
    [0.906_179_845_938_664, 0.236_926_885_056_189_1],
];

pub struct Arc<'a> {
    geometry: &'a dyn Geometry,
    pub edge: Id<Edge>,
    /// Parameters, and the lengths up to them, for the ends of all pieces
    table: Vec<[f64; 2]>,
    /// Whether it has no vertex, so that it can begin anywhere
    pub is_ring: bool,
}

impl<'a> Arc<'a> {
    pub fn new(geometry: &'a dyn Geometry, edge: Id<Edge>) -> Arc<'a> {
        let range = geometry.edge_range(edge);
        let is_ring = geometry.topology().edges[edge].ends.is_none();
        let mut arc = Arc { geometry, edge, table: vec![[range.low, 0.0]], is_ring };
        let mut speed = arc.speed(range.low);
        for piece in 1..=PIECES {
            let t = if piece == PIECES { range.high } else { range.low + (range.high - range.low) * piece as f64 / PIECES as f64 };
            speed = arc.add(speed, t, HALVINGS);
        }
        arc
    }

    /// Puts the way from the last entry to a parameter into the table, in as many pieces as it needs. Takes the speed at the last entry and gives the one at the parameter.
    fn add(&mut self, speed: f64, to: f64, halvings: usize) -> f64 {
        let [from, sum] = self.table[self.table.len() - 1];
        let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
        let speeds = GAUSS.map(|[at, _]| self.speed(middle + half * at));
        let last = self.speed(to);
        let [least, most] = speeds.iter().fold([speed.min(last), speed.max(last)], |[least, most], &own| [least.min(own), most.max(own)]);
        if most > EVEN * least && halvings > 0 && from < middle && middle < to {
            let speed = self.add(speed, middle, halvings - 1);
            return self.add(speed, to, halvings - 1);
        }
        self.table.push([to, sum + GAUSS.iter().zip(&speeds).map(|(rule, speed)| rule[1] * speed).sum::<f64>() * half]);
        last
    }

    fn speed(&self, t: f64) -> f64 {
        length(self.geometry.on_edge(self.edge, t).first)
    }

    /// The length between two parameters within a piece
    fn between(&self, from: f64, to: f64) -> f64 {
        let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
        GAUSS.iter().map(|[at, weight]| weight * self.speed(middle + half * at)).sum::<f64>() * half
    }

    pub fn length(&self) -> f64 {
        self.table[self.table.len() - 1][1]
    }

    /// The parameter where some part of the length is behind. A ring goes on past its end.
    pub fn at(&self, part: f64) -> f64 {
        let part = if self.is_ring { part - part.floor() } else { part };
        if part <= 0.0 || part >= 1.0 {
            return self.table[if part <= 0.0 { 0 } else { self.table.len() - 1 }][0];
        }
        let wanted = part * self.length();
        let piece = self.table.partition_point(|entry| entry[1] <= wanted).clamp(1, self.table.len() - 1);
        let ([mut low, start], [mut high, end]) = (self.table[piece - 1], self.table[piece]);
        let (from, rest) = (low, wanted - start);
        let mut t = low + (high - low) * (rest / (end - start));
        // Newton's steps, kept between bounds
        for _ in 0..50 {
            let off = self.between(from, t) - rest;
            if off.abs() <= 1e-15 * self.length() {
                break;
            }
            if off > 0.0 { high = t } else { low = t }
            let next = t - off / self.speed(t);
            let next = if next > low && next < high { next } else { (low + high) / 2.0 };
            if (next - t).abs() <= f64::EPSILON * t.abs() {
                break;
            }
            t = next;
        }
        t
    }

    /// The part of the length that is behind at a parameter
    pub fn part(&self, t: f64) -> f64 {
        let piece = self.table.partition_point(|entry| entry[0] <= t).clamp(1, self.table.len() - 1);
        let [from, start] = self.table[piece - 1];
        ((start + self.between(from, t)) / self.length()).clamp(0.0, 1.0)
    }

    /// The direction of the edge there, of any length
    pub fn along(&self, part: f64) -> Vector {
        self.geometry.on_edge(self.edge, self.at(part)).first
    }

    pub fn point(&self, part: f64) -> Vector {
        self.geometry.on_edge(self.edge, self.at(part)).point
    }
}
