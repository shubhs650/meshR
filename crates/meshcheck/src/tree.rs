//! Finds the pairs of boxes that touch.

use std::ops::Range;

use exact::Point;

/// A box along the axes
#[derive(Clone, Copy)]
pub struct Bounds {
    pub low: [i64; 3],
    pub high: [i64; 3],
}

impl Bounds {
    pub fn of(points: &[Point]) -> Bounds {
        let steps: Vec<[i64; 3]> = points.iter().map(|point| [point.x(), point.y(), point.z()]).collect();
        Bounds::of_steps(steps.iter())
    }

    pub(crate) fn of_steps<'a>(points: impl Iterator<Item = &'a [i64; 3]>) -> Bounds {
        let mut bounds = Bounds { low: [i64::MAX; 3], high: [i64::MIN; 3] };
        for at in points {
            for k in 0..3 {
                bounds.low[k] = bounds.low[k].min(at[k]);
                bounds.high[k] = bounds.high[k].max(at[k]);
            }
        }
        bounds
    }

    fn with(self, other: Bounds) -> Bounds {
        let mut both = self;
        for k in 0..3 {
            both.low[k] = both.low[k].min(other.low[k]);
            both.high[k] = both.high[k].max(other.high[k]);
        }
        both
    }

    /// Whether they share a point. A border counts.
    pub fn touches(&self, other: &Bounds) -> bool {
        (0..3).all(|k| self.low[k] <= other.high[k] && other.low[k] <= self.high[k])
    }
}

/// How many boxes a leaf holds
const LEAF: usize = 4;

/// Boxes in an order that keeps neighbours together, under a binary tree of boxes around them
pub struct Tree {
    /// The number of each box, in the tree's order
    order: Vec<u32>,
    boxes: Vec<Bounds>,
    /// The box around each range of the order that `cut` leads to. The root is 1, and `n` has `2n` and `2n + 1` below.
    around: Vec<Bounds>,
}

/// Spreads 21 bits so that two others fit between each.
fn spread(number: u64) -> u64 {
    let mut bits = number & 0x1f_ffff;
    for (shift, mask) in [
        (32, 0x1f_0000_0000_ffff),
        (16, 0x1f_0000_ff00_00ff),
        (8, 0x100f_00f0_0f00_f00f),
        (4, 0x10c3_0c30_c30c_30c3),
        (2, 0x1249_2492_4924_9249),
    ] {
        bits = (bits | bits << shift) & mask;
    }
    bits
}

impl Tree {
    pub fn new(boxes: &[Bounds]) -> Tree {
        // A Morton code takes the top 21 bits of each coordinate, which has 41 with its sign.
        let code = |bounds: &Bounds| {
            let part = |k: usize| spread((((bounds.low[k] + bounds.high[k]) / 2 + exact::LIMIT) >> 20) as u64);
            part(0) << 2 | part(1) << 1 | part(2)
        };
        let mut order: Vec<(u64, u32)> = boxes.iter().enumerate().map(|(k, bounds)| (code(bounds), k as u32)).collect();
        order.sort_unstable();
        let order: Vec<u32> = order.into_iter().map(|(_, number)| number).collect();
        let boxes: Vec<Bounds> = order.iter().map(|&number| boxes[number as usize]).collect();
        let nowhere = Bounds { low: [i64::MAX; 3], high: [i64::MIN; 3] };
        let mut tree = Tree { order, around: vec![nowhere; 2 * boxes.len().next_power_of_two()], boxes };
        if !tree.boxes.is_empty() {
            tree.build(1, 0, tree.boxes.len());
        }
        tree
    }

    fn build(&mut self, node: usize, start: usize, end: usize) -> Bounds {
        let bounds = if end - start <= LEAF {
            self.boxes[start..end].iter().copied().reduce(Bounds::with).expect("a leaf has a box")
        } else {
            let cut = (start + end) / 2;
            self.build(2 * node, start, cut).with(self.build(2 * node + 1, cut, end))
        };
        self.around[node] = bounds;
        bounds
    }

    /// Calls `found` with the number of each box that touches this one.
    pub fn touching(&self, bounds: &Bounds, mut found: impl FnMut(u32)) {
        let mut open = vec![(1, 0, self.boxes.len())];
        while let Some((node, start, end)) = open.pop() {
            if start == end || !self.around[node].touches(bounds) {
                continue;
            }
            if end - start > LEAF {
                let cut = (start + end) / 2;
                open.extend([(2 * node, start, cut), (2 * node + 1, cut, end)]);
                continue;
            }
            (start..end).filter(|&place| self.boxes[place].touches(bounds)).for_each(|place| found(self.order[place]));
        }
    }

    /// Calls `found` once for each pair that touches, with the numbers in increasing order.
    pub fn pairs(&self, found: impl FnMut(u32, u32)) {
        self.pairs_from(0..self.boxes.len(), found);
    }

    /// Those pairs of which the box that comes first in the tree is at one of these places
    pub(crate) fn pairs_from(&self, places: Range<usize>, mut found: impl FnMut(u32, u32)) {
        let mut open = Vec::new();
        for place in places {
            let bounds = &self.boxes[place];
            open.push((1, 0, self.boxes.len()));
            while let Some((node, start, end)) = open.pop() {
                // Those before `place` have met it already.
                if end <= place + 1 || !self.around[node].touches(bounds) {
                    continue;
                }
                if end - start > LEAF {
                    let cut = (start + end) / 2;
                    open.push((2 * node, start, cut));
                    open.push((2 * node + 1, cut, end));
                    continue;
                }
                for other in start.max(place + 1)..end {
                    if self.boxes[other].touches(bounds) {
                        let (one, two) = (self.order[place], self.order[other]);
                        found(one.min(two), one.max(two));
                    }
                }
            }
        }
    }
}
