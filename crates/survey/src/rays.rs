//! Which triangles a ray meets

use geom_api::vector::{Vector, cross, dot, sub};

const LEAF: usize = 4;

#[derive(Clone, Copy)]
struct Node {
    low: Vector,
    high: Vector,
}

/// A tree of boxes. The root is 1, and k has 2k and 2k + 1 below it. Each node has half of its parent's triangles.
pub struct Rays {
    corners: Vec<[Vector; 3]>,
    order: Vec<u32>,
    nodes: Vec<Node>,
}

const NOWHERE: Node = Node { low: [f64::INFINITY; 3], high: [f64::NEG_INFINITY; 3] };

impl Rays {
    pub fn new(corners: Vec<[Vector; 3]>) -> Rays {
        let count = corners.len();
        let nodes = vec![NOWHERE; 2 * count.max(1).next_power_of_two()];
        let mut rays = Rays { corners, order: (0..count as u32).collect(), nodes };
        rays.split(1, 0, count);
        rays
    }

    fn split(&mut self, node: usize, start: usize, end: usize) {
        let mut around = NOWHERE;
        for &triangle in &self.order[start..end] {
            for corner in self.corners[triangle as usize] {
                for k in 0..3 {
                    around.low[k] = around.low[k].min(corner[k]);
                    around.high[k] = around.high[k].max(corner[k]);
                }
            }
        }
        self.nodes[node] = around;
        if end - start <= LEAF {
            return;
        }
        let width = |k: usize| around.high[k] - around.low[k];
        let axis = if width(0) >= width(1) && width(0) >= width(2) { 0 } else if width(1) >= width(2) { 1 } else { 2 };
        let half = (end - start) / 2;
        let corners = &self.corners;
        let place = |triangle: u32| corners[triangle as usize].iter().map(|corner| corner[axis]).sum::<f64>();
        self.order[start..end].select_nth_unstable_by(half, |&a, &b| place(a).total_cmp(&place(b)).then(a.cmp(&b)));
        self.split(2 * node, start, start + half);
        self.split(2 * node + 1, start + half, end);
    }

    /// Every triangle on the ray, with its distance, from `behind` the start up to `most` after it
    pub fn hits(&self, start: Vector, way: Vector, [behind, most]: [f64; 2], hits: &mut Vec<(f64, u32)>) {
        hits.clear();
        self.visit(1, 0, self.corners.len(), start, way, [behind, most], hits);
        hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &self, node: usize, first: usize, last: usize, start: Vector, way: Vector, [behind, most]: [f64; 2], hits: &mut Vec<(f64, u32)>,
    ) {
        let around = &self.nodes[node];
        let (mut enter, mut leave) = (-behind, most);
        for k in 0..3 {
            if way[k] == 0.0 {
                if start[k] < around.low[k] || start[k] > around.high[k] {
                    return;
                }
                continue;
            }
            let (a, b) = ((around.low[k] - start[k]) / way[k], (around.high[k] - start[k]) / way[k]);
            // A little room for rounding
            let room = 1e-12 * (a.abs() + b.abs());
            enter = enter.max(a.min(b) - room);
            leave = leave.min(a.max(b) + room);
        }
        if !(enter <= leave) {
            return;
        }
        if last - first <= LEAF {
            for &triangle in &self.order[first..last] {
                if let Some(far) = meet(self.corners[triangle as usize], start, way) && far >= -behind && far <= most {
                    hits.push((far, triangle));
                }
            }
            return;
        }
        let half = first + (last - first) / 2;
        self.visit(2 * node, first, half, start, way, [behind, most], hits);
        self.visit(2 * node + 1, half, last, start, way, [behind, most], hits);
    }
}

/// How far along the line it meets the triangle. Sides count, with a little room, so that none slips between two triangles.
fn meet([a, b, c]: [Vector; 3], start: Vector, way: Vector) -> Option<f64> {
    let (ab, ac, to) = (sub(b, a), sub(c, a), sub(start, a));
    let turned = cross(way, ac);
    let volume = dot(ab, turned);
    if volume == 0.0 {
        return None;
    }
    let u = dot(to, turned) / volume;
    let other = cross(to, ab);
    let v = dot(way, other) / volume;
    if u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 { Some(dot(ac, other) / volume) } else { None }
}
