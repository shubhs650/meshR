//! Sizes that start from points and grow with the distance.

use geom_api::vector::{Vector, distance};

use crate::Sizes;

/// A point where elements should have a certain size
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub point: Vector,
    pub size: f64,
}

#[derive(Clone, Copy)]
struct Node {
    low: Vector,
    high: Vector,
    /// The least size of a source inside
    least: f64,
}

/// At each point, the least over all sources of `size + growth * distance`, and never more than `largest`. So the size
/// changes by at most `growth` for a step of 1, whatever the sources are.
pub struct Field {
    growth: f64,
    largest: f64,
    sources: Vec<Source>,
    /// The root is 1, and k has 2k and 2k + 1 below it. Each node has half of its parent's sources.
    nodes: Vec<Node>,
}

const LEAF: usize = 8;

impl Field {
    /// Sources whose size isn't positive are taken as `smallest`, and so are smaller ones.
    pub fn new(mut sources: Vec<Source>, growth: f64, smallest: f64, largest: f64) -> Field {
        for source in sources.iter_mut() {
            source.size = if source.size > smallest { source.size } else { smallest };
        }
        sources.retain(|source| source.size < largest);
        let all = Field::build(sources, growth, largest);
        // What another source makes smaller anyway only costs time.
        let needed: Vec<Source> =
            all.sources.iter().copied().filter(|source| all.at(source.point) > 0.999 * source.size).collect();
        if needed.len() < all.sources.len() { Field::build(needed, growth, largest) } else { all }
    }

    fn build(sources: Vec<Source>, growth: f64, largest: f64) -> Field {
        let nowhere = Node { low: [f64::INFINITY; 3], high: [f64::NEG_INFINITY; 3], least: f64::INFINITY };
        let nodes = vec![nowhere; 2 * sources.len().max(1).next_power_of_two()];
        let mut field = Field { growth, largest, sources, nodes };
        let count = field.sources.len();
        if count > 0 {
            field.split(1, 0, count);
        }
        field
    }

    fn split(&mut self, node: usize, start: usize, end: usize) {
        let part = &mut self.sources[start..end];
        let mut around = Node { low: [f64::INFINITY; 3], high: [f64::NEG_INFINITY; 3], least: f64::INFINITY };
        for source in part.iter() {
            for k in 0..3 {
                around.low[k] = around.low[k].min(source.point[k]);
                around.high[k] = around.high[k].max(source.point[k]);
            }
            around.least = around.least.min(source.size);
        }
        self.nodes[node] = around;
        if end - start <= LEAF {
            return;
        }
        let width = |k: usize| around.high[k] - around.low[k];
        let axis = if width(0) >= width(1) && width(0) >= width(2) { 0 } else if width(1) >= width(2) { 1 } else { 2 };
        let half = (end - start) / 2;
        part.select_nth_unstable_by(half, |a, b| {
            a.point[axis].total_cmp(&b.point[axis]).then(a.size.total_cmp(&b.size))
        });
        self.split(2 * node, start, start + half);
        self.split(2 * node + 1, start + half, end);
    }

    pub fn len(&self) -> usize {
        self.sources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// The least that a source of the node can give at the point
    fn bound(&self, node: usize, point: Vector) -> f64 {
        let Node { low, high, least } = self.nodes[node];
        let mut squared = 0.0;
        for k in 0..3 {
            let away = (low[k] - point[k]).max(point[k] - high[k]).max(0.0);
            squared += away * away;
        }
        least + self.growth * squared.sqrt()
    }

    fn search(&self, node: usize, start: usize, end: usize, point: Vector, best: &mut f64) {
        if end - start <= LEAF {
            for source in &self.sources[start..end] {
                *best = best.min(source.size + self.growth * distance(source.point, point));
            }
            return;
        }
        let half = start + (end - start) / 2;
        let (first, second) = (self.bound(2 * node, point), self.bound(2 * node + 1, point));
        let left = (2 * node, start, half, first);
        let right = (2 * node + 1, half, end, second);
        for (node, start, end, bound) in if first <= second { [left, right] } else { [right, left] } {
            if bound < *best {
                self.search(node, start, end, point, best);
            }
        }
    }
}

impl Sizes for Field {
    fn at(&self, point: Vector) -> f64 {
        let mut best = self.largest;
        if !self.sources.is_empty() {
            self.search(1, 0, self.sources.len(), point, &mut best);
        }
        best
    }
}
