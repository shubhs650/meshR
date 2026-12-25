//! Cuts every side in two, and all triangles and quadrilaterals into quadrilaterals

use std::collections::HashMap;

use arena::Id;
use fault::Fault;
use geom_api::vector::Vector;
use geom_api::{Face, Geometry};

use crate::middles::{centre, halfway};
use crate::{Quad, Segment, Skin, Spot, thin};

impl Skin {
    /// The same skin with half as long sides, and with quadrilaterals alone. New nodes are on the true curves and surfaces.
    pub fn halved(&self, geometry: &dyn Geometry) -> Result<Skin, Fault> {
        let mut fine = Skin { segments: Vec::new(), triangles: Vec::new(), quads: Vec::new(), pairs: Vec::new(), ..self.clone() };
        let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
        for &segment in &self.segments {
            let [a, b] = segment.nodes;
            let t = halfway(geometry, segment.edge, self.ends(geometry, segment)?, [self.position(a), self.position(b)]);
            let node = fine.add_node(geometry.on_edge(segment.edge, t).point, Spot::Edge(segment.edge, t))?;
            middles.insert([a.min(b), a.max(b)], node);
            fine.segments.push(Segment { nodes: [a, node], edge: segment.edge });
            fine.segments.push(Segment { nodes: [node, b], edge: segment.edge });
        }
        let numbers: Vec<u32> = (0..self.nodes.len() as u32).collect();
        self.halve_into(geometry, &mut fine, &numbers, middles)?;
        Ok(fine)
    }

    /// Adds the cells of this skin to a finer one, cut in the same way. `numbers` are the finer one's for all nodes, and `middles` its nodes
    /// in the middle of sides, by the nodes of this one. Those that are missing are added.
    pub fn halve_into(&self, geometry: &dyn Geometry, fine: &mut Skin, numbers: &[u32], mut middles: HashMap<[u32; 2], u32>) -> Result<(), Fault> {
        let mut cut = |nodes: &[u32], face: Id<Face>, middle_of: &dyn Fn(&[Vector], &[Vector]) -> Vector| -> Result<(), Fault> {
            let count = nodes.len();
            let mut sides = Vec::with_capacity(count);
            for k in 0..count {
                let (a, b) = (nodes[k], nodes[(k + 1) % count]);
                let side = [a.min(b), a.max(b)];
                sides.push(match middles.get(&side) {
                    Some(&node) => node,
                    None => {
                        let node = fine.add_on_face(geometry, face, self.middle(a, b))?;
                        middles.insert(side, node);
                        node
                    }
                });
            }
            let corners: Vec<Vector> = nodes.iter().map(|&node| self.position(node)).collect();
            let between: Vec<Vector> = sides.iter().map(|&node| fine.position(node)).collect();
            let middle = fine.add_on_face(geometry, face, middle_of(&corners, &between))?;
            for k in 0..count {
                fine.quads.push(Quad { nodes: [numbers[nodes[k] as usize], sides[k], middle, sides[(k + count - 1) % count]], face });
            }
            Ok(())
        };
        for triangle in &self.triangles {
            cut(&triangle.nodes, triangle.face, &|corners, sides| centre([corners[0], corners[1], corners[2]], [sides[0], sides[1], sides[2]]))?;
        }
        for quad in &self.quads {
            cut(&quad.nodes, quad.face, &|corners, sides| {
                thin::centre([corners[0], corners[1], corners[2], corners[3]], [sides[0], sides[1], sides[2], sides[3]])
            })?;
        }
        Ok(())
    }
}
