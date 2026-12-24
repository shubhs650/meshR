//! How far the surface nodes of a mesh are from the geometry. The checker can't know this, since the file doesn't hold the geometry.

use std::collections::HashMap;

use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::Vector;
use mesh_core::{Entity, Mesh};

/// A node of a facet isn't on the facet's CAD face.
pub const OFF_SURFACE: Reason = Reason("node-off-surface");

/// The node that is furthest from its face
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Furthest {
    pub distance: f64,
    pub node: u32,
    pub face: u32,
    pub at: Vector,
}

/// Looks at all nodes of shells, all corners of facets, and the nodes in the middle of their sides if there are any. Refuses if one is further than
/// `tolerance`, and what the geometry itself is off by there, from the surface of its face. `given` lists the nodes that may be further
/// away, and by how much.
pub fn check(geometry: &dyn Geometry, mesh: &Mesh, tolerance: f64, given: &[(u32, f64)]) -> Result<Option<Furthest>, Fault> {
    let given: HashMap<u32, f64> = given.iter().copied().collect();
    let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
    for block in mesh.blocks().iter().filter(|block| block.shape().is_second_order()) {
        // Only edges between two nodes on the surface matter.
        let mut is_outer = vec![false; mesh.nodes().len()];
        for &node in mesh.facets.iter().flat_map(|facet| facet.corners()) {
            is_outer[node as usize] = true;
        }
        let shape = block.shape();
        for element in 0..block.len() {
            let nodes = block.nodes(element);
            for (place, &[a, b]) in shape.edges().iter().enumerate() {
                let (a, b) = (nodes[a], nodes[b]);
                if is_outer[a as usize] && is_outer[b as usize] {
                    middles.insert([a.min(b), a.max(b)], nodes[shape.corners() + place]);
                }
            }
        }
    }

    let faces: Vec<_> = geometry.topology().faces.ids().collect();
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for facet in &mesh.facets {
        let corners = facet.corners();
        if facet.face as usize >= faces.len() {
            let detail = format!("a facet is on face {}, and the geometry has {}", facet.face, faces.len());
            return Err(Fault::new(INTERNAL, Subject::Face(facet.face), detail));
        }
        for (k, &node) in corners.iter().enumerate() {
            pairs.push((facet.face, node));
            let next = corners[(k + 1) % corners.len()];
            pairs.extend(middles.get(&[node.min(next), node.max(next)]).map(|&middle| (facet.face, middle)));
        }
    }
    // Shells lie on their faces with all nodes.
    for block in mesh.blocks() {
        for element in 0..block.len() {
            if let Entity::Face(face) = mesh.regions[block.region(element) as usize].entity {
                pairs.extend(block.nodes(element).iter().map(|&node| (face, node)));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();

    let mut worst: Option<Furthest> = None;
    for (face, node) in pairs {
        let at = mesh.position(node);
        let distance = geometry.project_to_face(faces[face as usize], at).distance;
        let allowed = tolerance + geometry.looseness(faces[face as usize]) + given.get(&node).unwrap_or(&0.0);
        // A distance that isn't a number is no good either.
        if !(distance <= allowed) {
            let detail = format!("node {} is {:e} away from the face, and {:e} is allowed", node, distance, allowed);
            return Err(Fault::new(OFF_SURFACE, Subject::Face(face), detail).at(at));
        }
        if worst.is_none_or(|worst| distance > worst.distance) {
            worst = Some(Furthest { distance, node, face, at });
        }
    }
    Ok(worst)
}
