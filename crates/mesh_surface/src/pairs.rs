//! Joins triangles in pairs. `docs/algorithms/quad-mesh.md` describes the method.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use geom_api::Geometry;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};

use crate::flat::{NONE, after, before};
use crate::patch::{Node, Patch};

/// The least sine of the angles of a quadrilateral, which makes them 30 to 150 degrees
const LEAST: f64 = 0.5;

/// What pairs need that are only made to leave fewer triangles, and how many others may change for two of them. Halves of squares that are joined
/// the wrong way have 0.707, so rows of squares don't lean over, but a few of them may.
const GOOD: [(f64, usize); 3] = [(0.75, 12), (0.6, 3), (0.5, 6)];

/// How many rounds of moving nodes there are
const ROUNDS: usize = 8;

/// After those, nodes of elements with a lower sine than this look for a better place in all directions, in so many rounds.
const POOR: f64 = 0.7;
const CLIMBS: usize = 16;

/// The elements of a face, by nodes of its patch, counterclockwise around the normal
pub(crate) struct Cells {
    pub quads: Vec<[u32; 4]>,
    pub triangles: Vec<[u32; 3]>,
}

/// The least sine of the angles of a polygon, seen along the normals at its corners. It is negative if one of them turns the wrong way.
pub(crate) fn sines(corners: &[Vector], normals: &[Option<Vector>]) -> f64 {
    let count = corners.len();
    (0..count).map(|k| {
        let (u, v) = (sub(corners[(k + 1) % count], corners[k]), sub(corners[(k + count - 1) % count], corners[k]));
        let Some(normal) = normals[k] else { return 1.0 };
        let sine = dot(cross(u, v), normal) / (length(u) * length(v));
        if sine.is_finite() { sine } else { -1.0 }
    }).fold(1.0, f64::min)
}

impl Patch {
    fn sines(&self, nodes: &[u32]) -> f64 {
        let corners: Vec<Vector> = nodes.iter().map(|&node| self.nodes[node as usize].at).collect();
        let normals: Vec<Option<Vector>> = nodes.iter().map(|&node| self.nodes[node as usize].normal).collect();
        sines(&corners, &normals)
    }

    /// The least sine, or less if one side is more than twice as long as another
    fn worth(&self, nodes: &[u32]) -> f64 {
        let at = |k: usize| self.nodes[nodes[k % nodes.len()] as usize].at;
        let sides = (0..nodes.len()).map(|k| distance(at(k), at(k + 1)));
        let (short, long) = sides.fold((f64::INFINITY, 0.0f64), |ends, side| (ends.0.min(side), ends.1.max(side)));
        self.sines(nodes).min(2.0 * short / long)
    }

    /// What a triangle and its neighbour are together, and how good that is
    fn pair(&self, cell: u32, side: usize, goes_on: &[bool]) -> Option<(u32, [u32; 4], f64)> {
        let code = self.neighbour(cell, side);
        if code == NONE || self.is_at_tip(cell) || self.is_at_tip(code / 4) {
            return None;
        }
        let here = self.cells[cell as usize];
        let nodes = [here[side], here[after(side)], self.cells[code as usize / 4][code as usize % 4], here[before(side)]];
        // Around a narrow tube, two triangles may have the same nodes.
        if nodes[0] == nodes[2] {
            return None;
        }
        // Two sides on one smooth stretch of the boundary have no angle between them.
        let is_outer = [(cell, before(side)), (code / 4, after(code as usize % 4)), (code / 4, before(code as usize % 4)), (cell, after(side))]
            .map(|(cell, side)| self.is_outer(cell, side));
        if (0..4).any(|k| goes_on[nodes[k] as usize] && is_outer[k] && is_outer[(k + 3) % 4]) {
            return None;
        }
        Some((code / 4, nodes, self.sines(&nodes)))
    }

    /// The best pairs first, and then those that leave fewer triangles alone
    /// Quadrilaterals have an angle where the boundary doesn't go straight on.
    pub fn pairs(&self, goes_on: &[bool]) -> Cells {
        let count = self.cells.len();
        let alive: Vec<u32> = (0..count as u32).filter(|&cell| self.is_alive(cell)).collect();
        let mut all: Vec<(f64, u32, u32)> = Vec::new();
        for &cell in &alive {
            all.extend((0..3).filter_map(|side| self.pair(cell, side, goes_on)).filter(|pair| cell < pair.0 && pair.2 >= LEAST).map(|pair| (pair.2, cell, pair.0)));
        }
        // Rounding doesn't choose between equal ones.
        all.sort_by(|a, b| ((b.0 * 1e6).round()).total_cmp(&(a.0 * 1e6).round()).then((a.1, a.2).cmp(&(b.1, b.2))));
        let mut mate = vec![NONE; count];
        for (_, one, other) in all {
            if mate[one as usize] == NONE && mate[other as usize] == NONE {
                (mate[one as usize], mate[other as usize]) = (other, one);
            }
        }
        let mut seen = vec![0u32; count];
        let mut round = 0;
        for (good, deep) in GOOD {
            for &start in &alive {
                round += 1;
                if mate[start as usize] == NONE {
                    self.rejoin(start, goes_on, good, deep, &mut mate, &mut seen, round);
                }
            }
        }
        let mut cells = Cells { quads: Vec::new(), triangles: Vec::new() };
        for &cell in &alive {
            let other = mate[cell as usize];
            if other == NONE {
                cells.triangles.push(self.cells[cell as usize]);
            } else if cell < other {
                let best = (0..3).filter_map(|side| self.pair(cell, side, goes_on)).filter(|pair| pair.0 == other).max_by(|a, b| a.2.total_cmp(&b.2));
                cells.quads.push(best.expect("they are neighbours").1);
            }
        }
        cells
    }

    /// Looks for another triangle that is alone, along a way on which every second side is one inside of a pair. If each pair on it is replaced by the
    /// next one, both have a mate.
    #[allow(clippy::too_many_arguments)]
    fn rejoin(&self, start: u32, goes_on: &[bool], good: f64, most: usize, mate: &mut [u32], seen: &mut [u32], round: u32) {
        // Each triangle that lost its mate, from which one it came, and how far it is
        let mut queue = VecDeque::from([(start, 0)]);
        let mut came = std::collections::HashMap::new();
        seen[start as usize] = round;
        while let Some((cell, deep)) = queue.pop_front() {
            for side in 0..3 {
                let Some((next, _, quality)) = self.pair(cell, side, goes_on) else { continue };
                if quality < good || seen[next as usize] == round {
                    continue;
                }
                seen[next as usize] = round;
                let lost = mate[next as usize];
                if lost == NONE {
                    let (mut one, mut other) = (cell, next);
                    loop {
                        let before = mate[one as usize];
                        (mate[one as usize], mate[other as usize]) = (other, one);
                        if one == start {
                            return;
                        }
                        (one, other) = (came[&one], before);
                    }
                }
                if deep < most && seen[lost as usize] != round {
                    seen[lost as usize] = round;
                    came.insert(lost, cell);
                    queue.push_back((lost, deep + 1));
                }
            }
        }
    }

    /// Moves nodes between their neighbours, unless that makes the worst element around them worse.
    pub fn even_out(&mut self, geometry: &dyn Geometry, cells: &Cells) {
        let mut around: Vec<Vec<(u32, bool)>> = vec![Vec::new(); self.nodes.len()];
        for (number, quad) in cells.quads.iter().enumerate() {
            quad.iter().for_each(|&node| around[node as usize].push((number as u32, true)));
        }
        for (number, triangle) in cells.triangles.iter().enumerate() {
            triangle.iter().for_each(|&node| around[node as usize].push((number as u32, false)));
        }
        let nodes_of = |&(number, is_quad): &(u32, bool)| -> Vec<u32> {
            if is_quad { cells.quads[number as usize].to_vec() } else { cells.triangles[number as usize].to_vec() }
        };
        for round in 0..ROUNDS + CLIMBS {
            for node in 0..self.nodes.len() as u32 {
                let own = &around[node as usize];
                if own.is_empty() || !self.may_move(node) {
                    continue;
                }
                let elements: Vec<Vec<u32>> = own.iter().map(nodes_of).collect();
                let now = elements.iter().map(|element| self.worth(element)).fold(1.0, f64::min);
                let old = self.nodes[node as usize].at;
                let goals: Vec<Vector> = if round < ROUNDS {
                    // Each neighbour is there twice, once for each element at the side between them.
                    let (mut sum, mut count) = ([0.0; 3], 0.0);
                    for element in &elements {
                        let place = element.iter().position(|&other| other == node).expect("it is one of its corners");
                        for step in [1, element.len() - 1] {
                            sum = add(sum, self.nodes[element[(place + step) % element.len()] as usize].at);
                            count += 1.0;
                        }
                    }
                    let way = sub(scale(sum, 1.0 / count), old);
                    vec![add(old, way), add(old, scale(way, 0.4))]
                } else if now < POOR {
                    let on = geometry.on_face(self.face(), self.nodes[node as usize].uv);
                    let Some(x) = unit(on.du) else { continue };
                    let y = cross(on.normal, x);
                    let far = self.nodes[node as usize].size * [0.2, 0.1, 0.05, 0.02][round % 4];
                    let ways = (0..8).map(|k| (TAU * k as f64 / 8.0).sin_cos());
                    ways.map(|(s, c)| add(old, add(scale(x, far * c), scale(y, far * s)))).collect()
                } else {
                    continue;
                };
                // The first of the means that does no harm, and the best of the other places if it is better
                let mut best = (now, self.nodes[node as usize].clone());
                for goal in goals {
                    let on = geometry.project_to_face(self.face(), goal);
                    if distance(on.point, old) == 0.0 {
                        break;
                    }
                    let normal = Some(geometry.on_face(self.face(), on.uv).normal);
                    let before = self.nodes[node as usize].clone();
                    self.nodes[node as usize] = Node { at: on.point, uv: on.uv, normal, ..before.clone() };
                    let worst = elements.iter().map(|element| self.worth(element)).fold(1.0, f64::min);
                    let next = std::mem::replace(&mut self.nodes[node as usize], before);
                    if worst > best.0 || round < ROUNDS && worst >= best.0 {
                        best = (worst, next);
                        if round < ROUNDS {
                            break;
                        }
                    }
                }
                self.nodes[node as usize] = best.1;
            }
        }
    }
}
