//! Nodes in rows along the boundary, so that quadrilaterals fit between them. `docs/algorithms/quad-mesh.md` describes the method.

use std::collections::VecDeque;

use fault::Fault;
use geom_api::Geometry;
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use size_field::Sizes;

use crate::flat::{NONE, after, before};
use crate::patch::{Node, Patch};

/// How close a new node may come to others, in wanted sizes
const ROOM: f64 = 0.7;

/// A triangle needs another node if the radius of its circle is larger than this part of the wanted size. Half a square has 0.707.
const HOLE: f64 = 1.05;

/// Where rows begin on the boundary. They meet elsewhere then, and leave other cells where they do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Begin {
    /// The part of the nodes on the boundary that come last
    pub from: f64,
    /// Whether nodes take their turns the other way around
    pub is_back: bool,
}

/// The ones to try. The first is the usual one, and the second one differs the most from it.
pub const BEGINS: [Begin; 4] =
    [Begin { from: 0.0, is_back: false }, Begin { from: 0.6, is_back: true }, Begin { from: 0.0, is_back: true }, Begin { from: 0.6, is_back: false }];

const X: Vector = [1.0, 0.0, 0.0];
const Y: Vector = [0.0, 1.0, 0.0];

/// The part of a direction in the plane across a normal
fn turned(way: Vector, normal: Vector) -> Option<Vector> {
    unit(sub(way, scale(normal, dot(way, normal))))
}

/// The one of four directions a quarter turn apart that is closest to another direction
fn closest(way: Vector, to: Vector, normal: Vector) -> Vector {
    let other = cross(normal, way);
    let (along, across) = (dot(way, to), dot(other, to));
    if along.abs() >= across.abs() { scale(way, along.signum()) } else { scale(other, across.signum()) }
}

impl Patch {
    /// The direction of the rows at each node of the boundary
    fn first_ways(&self) -> Vec<Option<Vector>> {
        let mut ways: Vec<Option<Vector>> = vec![None; self.nodes.len()];
        for cell in 0..self.cells.len() as u32 {
            for k in 0..3 {
                if !self.is_alive(cell) || !self.is_outer(cell, k) {
                    continue;
                }
                let [a, b] = [after(k), before(k)].map(|k| self.cells[cell as usize][k]);
                let along = sub(self.nodes[b as usize].at, self.nodes[a as usize].at);
                for node in [a, b] {
                    let Some(normal) = self.nodes[node as usize].normal else { continue };
                    let Some(way) = turned(along, normal) else { continue };
                    let way = match ways[node as usize] {
                        Some(old) => unit(add(old, closest(way, old, normal))).unwrap_or(old),
                        None => way,
                    };
                    ways[node as usize] = Some(way);
                }
            }
        }
        ways
    }

    /// Adds nodes in rows until the triangles have the wanted sizes.
    pub fn refine_in_rows(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, begin: Begin) -> Result<(), Fault> {
        self.prepare(geometry, sizes)?;
        let mut ways = self.first_ways();
        let mut first: Vec<u32> = (0..self.nodes.len() as u32).filter(|&node| ways[node as usize].is_some()).collect();
        let later = (begin.from * first.len() as f64) as usize;
        first.rotate_left(later);
        if begin.is_back {
            first.reverse();
        }
        let mut queue = VecDeque::from(first);
        let (mut open, mut ring) = (Vec::new(), Vec::new());
        loop {
            self.go_on(geometry, sizes, &mut ways, &mut queue, &mut open, &mut ring)?;
            let large = (0..self.cells.len() as u32).filter(|&cell| self.is_alive(cell) && self.ratio(cell) > HOLE && !self.is_at_tip(cell));
            let mut large: Vec<(f64, u32, [u32; 3])> = large.map(|cell| (self.ratio(cell), cell, self.cells[cell as usize])).collect();
            large.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            let count = self.nodes.len();
            for (_, cell, corners) in large {
                for corner in 0..3 {
                    if self.cells[cell as usize] != corners {
                        break;
                    }
                    let Some((node, near)) = self.seed(geometry, sizes, cell, corner)? else { continue };
                    let Some(normal) = node.normal else { continue };
                    let way = ways[corners[corner] as usize].unwrap_or_else(|| geometry.on_face(self.face(), node.uv).du);
                    if self.insert(near, node, &mut open, &mut ring) {
                        ways.push(turned(way, normal).or_else(|| turned(cross(normal, X), normal)).or_else(|| turned(Y, normal)));
                        queue.push_back(self.nodes.len() as u32 - 1);
                        self.go_on(geometry, sizes, &mut ways, &mut queue, &mut open, &mut ring)?;
                    }
                }
            }
            if self.nodes.len() == count {
                return Ok(());
            }
        }
    }

    /// Lets rows grow until no node can be added next to another.
    #[allow(clippy::too_many_arguments)]
    fn go_on(
        &mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, ways: &mut Vec<Option<Vector>>, queue: &mut VecDeque<u32>,
        open: &mut Vec<(u32, usize)>, ring: &mut Vec<(u32, usize)>,
    ) -> Result<(), Fault> {
        while let Some(node) = queue.pop_front() {
            self.offer(geometry, sizes, node, ways, queue, open, ring)?;
        }
        Ok(())
    }

    /// Tries the four places around a node.
    #[allow(clippy::too_many_arguments)]
    fn offer(
        &mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, node: u32, ways: &mut Vec<Option<Vector>>, queue: &mut VecDeque<u32>,
        open: &mut Vec<(u32, usize)>, ring: &mut Vec<(u32, usize)>,
    ) -> Result<(), Fault> {
        let Node { at, normal: Some(normal), size, .. } = self.nodes[node as usize].clone() else { return Ok(()) };
        let Some(way) = ways[node as usize] else { return Ok(()) };
        let across = cross(normal, way);
        for step in [way, across, scale(way, -1.0), scale(across, -1.0)] {
            // Halfway between the size here and the one there
            let mut long = size;
            let mut found = None;
            for _ in 0..2 {
                let on = geometry.project_to_face(self.face(), add(at, scale(step, long)));
                let there = self.size_at(geometry, sizes, on.uv)?;
                long = (size + there) / 2.0;
                found = Some((on, there));
            }
            let Some((on, there)) = found else { continue };
            let Some(near) = self.towards(node, on.point, ring) else { continue };
            if !self.is_free(near, on.point, ROOM * there.min(size)) {
                continue;
            }
            let own = geometry.on_face(self.face(), on.uv).normal;
            let new = Node { at: on.point, normal: Some(own), uv: on.uv, size: there, number: None };
            if self.insert(near, new, open, ring) {
                ways.push(turned(way, own).or(Some(way)));
                queue.push_back(self.nodes.len() as u32 - 1);
            }
        }
        Ok(())
    }

    /// The triangle that holds a point near a node, on the way from the node. None if the boundary is in the way.
    fn towards(&self, node: u32, to: Vector, ring: &mut Vec<(u32, usize)>) -> Option<u32> {
        self.around(node, ring);
        let at = self.nodes[node as usize].at;
        let normal = self.nodes[node as usize].normal?;
        let way = sub(to, at);
        // Between the two sides at the node
        let start = ring.iter().find(|&&(cell, corner)| {
            let [b, c] = [after(corner), before(corner)].map(|k| sub(self.nodes[self.cells[cell as usize][k] as usize].at, at));
            let size = length(way) * 1e-9;
            dot(cross(b, way), normal) >= -size * length(b) && dot(cross(way, c), normal) >= -size * length(c) && dot(add(b, c), way) > 0.0
        });
        self.walk(start?.0, to)
    }

    pub(crate) fn is_outer(&self, cell: u32, side: usize) -> bool {
        self.neighbour(cell, side) == NONE
    }
}
