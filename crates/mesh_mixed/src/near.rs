//! How far points are from a surface of triangles

use std::collections::HashMap;

use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub};

type Cell = [i64; 3];

/// Triangles in cells about as large as they are
pub struct Near {
    triangles: Vec<[Vector; 3]>,
    size: f64,
    cells: HashMap<Cell, Vec<u32>>,
    /// The cells between which there are any
    ends: [Cell; 2],
}

/// The nearest point of a triangle
pub fn on_triangle(point: Vector, [a, b, c]: [Vector; 3]) -> Vector {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(point, a));
    let normal = cross(u, v);
    let size = dot(normal, normal);
    if size > 0.0 {
        let (s, t) = (dot(cross(w, v), normal) / size, dot(cross(u, w), normal) / size);
        if s >= 0.0 && t >= 0.0 && s + t <= 1.0 {
            return add(a, add(scale(u, s), scale(v, t)));
        }
    }
    let on_side = |[p, q]: [Vector; 2]| {
        let way = sub(q, p);
        let long = dot(way, way);
        let part = if long > 0.0 { (dot(sub(point, p), way) / long).clamp(0.0, 1.0) } else { 0.0 };
        add(p, scale(way, part))
    };
    let places = [[a, b], [b, c], [c, a]].map(on_side);
    places.into_iter().min_by(|p, q| distance(*p, point).total_cmp(&distance(*q, point))).unwrap_or(a)
}

impl Near {
    pub fn new(triangles: Vec<[Vector; 3]>) -> Near {
        let long = triangles.iter().map(|&[a, b, c]| distance(a, b).max(distance(b, c)).max(distance(c, a)));
        let size = (long.sum::<f64>() / triangles.len().max(1) as f64).max(f64::MIN_POSITIVE);
        let mut near = Near { triangles, size, cells: HashMap::new(), ends: [[i64::MAX; 3], [i64::MIN; 3]] };
        for (number, triangle) in near.triangles.iter().enumerate() {
            let cells = triangle.map(|at| at.map(|x| (x / size).floor() as i64));
            let [low, high] = [0, 1].map(|end| [0, 1, 2].map(|k| {
                let all = cells.map(|cell| cell[k]);
                all.into_iter().fold(all[0], |a, b| if end == 0 { a.min(b) } else { a.max(b) })
            }));
            near.ends = [[0, 1, 2].map(|k| near.ends[0][k].min(low[k])), [0, 1, 2].map(|k| near.ends[1][k].max(high[k]))];
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        near.cells.entry([x, y, z]).or_default().push(number as u32);
                    }
                }
            }
        }
        near
    }

    /// The nearest point on any triangle, how far it is, and the triangle. None if there is no triangle
    pub fn nearest(&self, point: Vector) -> Option<(f64, Vector, u32)> {
        let own = point.map(|x| (x / self.size).floor() as i64);
        let mut best: Option<(f64, Vector, u32)> = None;
        if self.triangles.is_empty() {
            return None;
        }
        // Cells in shells around the point's own. What is k shells away is at least k - 1 cells far.
        let last = (0..3).map(|k| (own[k] - self.ends[0][k]).abs().max((self.ends[1][k] - own[k]).abs())).fold(0, i64::max);
        let first = (0..3).map(|k| (self.ends[0][k] - own[k]).max(own[k] - self.ends[1][k])).fold(0, i64::max);
        for ring in first..=last {
            if best.is_some_and(|best| best.0 <= (ring - 1) as f64 * self.size) {
                break;
            }
            let [low, high] = [0, 1].map(|end| [0, 1, 2].map(|k| if end == 0 { (own[k] - ring).max(self.ends[0][k]) } else { (own[k] + ring).min(self.ends[1][k]) }));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    let is_side = (x - own[0]).abs() == ring || (y - own[1]).abs() == ring;
                    let mut z = low[2];
                    while z <= high[2] {
                        if !is_side && (z - own[2]).abs() != ring {
                            // Straight on to the far side of the shell
                            z = if z < own[2] + ring { own[2] + ring } else { high[2] + 1 };
                            continue;
                        }
                        for &number in self.cells.get(&[x, y, z]).into_iter().flatten() {
                            let at = on_triangle(point, self.triangles[number as usize]);
                            let far = distance(at, point);
                            if best.is_none_or(|best| (far, number) < (best.0, best.2)) {
                                best = Some((far, at, number));
                            }
                        }
                        z += 1;
                    }
                }
            }
        }
        best
    }
}
