//! What volume meshing gives.

use fault::{Fault, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, between, cross, dot, scale, sub};
use mesh_core::{Corner, Entity, Facet, Mesh, Region, Section, Segment, Shape};
use skin::{Skin, Spot};

use crate::recover::Recovery;
use crate::tets::Tets;

/// A triangle of the skin looks into the body.
pub const SKIN_FOLDS: Reason = Reason("skin-folds");

/// The tetrahedra of all bodies. Each one's tag is its body.
#[derive(Clone)]
pub struct Volume {
    /// With the nodes that recovery added
    pub skin: Skin,
    /// The first nodes are the skin's, with the same numbers. The rest are inside of bodies.
    pub tets: Tets,
    pub recovery: Recovery,
}

impl Volume {
    /// Whether the node is on the surface of a body, where it has to stay
    pub fn is_on_skin(&self, node: u32) -> bool {
        (node as usize) < self.skin.nodes.len()
    }

    /// The mesh with its facets and what the geometry says of its measures.
    pub fn into_mesh(&self, geometry: &dyn Geometry) -> Result<Mesh, Fault> {
        let mut mesh = Mesh::new(self.skin.frame.clone());
        let section = mesh.add_section(Section::Solid);
        let topology = geometry.topology();
        let regions: Vec<u32> = topology
            .bodies
            .ids()
            .map(|body| {
                let entity = Entity::Body(body.number());
                mesh.add_region(Region { body: body.number(), entity, material: 0, section })
            })
            .collect();
        // Nodes inside that no element has any more are left out.
        let mut is_used = vec![false; self.tets.nodes().len()];
        for tet in self.tets.all() {
            for node in self.tets.corners(tet) {
                is_used[node as usize] = true;
            }
        }
        let mut numbers = vec![u32::MAX; is_used.len()];
        for (node, &point) in self.tets.nodes().iter().enumerate() {
            if is_used[node] {
                numbers[node] = mesh.add_node(point);
            }
        }
        for tet in self.tets.all() {
            let nodes = self.tets.corners(tet).map(|node| numbers[node as usize]);
            mesh.add_element(Shape::Tet4, &nodes, regions[self.tets.tag(tet) as usize]);
        }

        let sides: Vec<[Option<u32>; 2]> =
            topology.faces.ids().map(|face| topology.sides(face).map(|body| body.map(|body| body.number()))).collect();
        for triangle in &self.skin.triangles {
            let [behind, before] = sides[triangle.face.index()];
            let nodes = triangle.nodes.map(|node| numbers[node as usize]);
            mesh.facets.push(Facet::triangle(nodes, triangle.face.number(), before, behind));
            let corners = triangle.nodes.map(|node| self.skin.position(node));
            if !looks_along(geometry, triangle.face, corners) {
                let middle = scale(add(add(corners[0], corners[1]), corners[2]), 1.0 / 3.0);
                let detail = String::from("a triangle of the skin looks the other way than the surface below it");
                return Err(Fault::new(SKIN_FOLDS, Subject::Face(triangle.face.number()), detail).at(middle));
            }
        }
        for segment in &self.skin.segments {
            mesh.segments.push(Segment { edge: segment.edge.number(), nodes: segment.nodes.map(|node| numbers[node as usize]) });
        }
        for (node, spot) in self.skin.spots.iter().enumerate() {
            if let Spot::Vertex(vertex) = spot {
                mesh.corners.push(Corner { vertex: vertex.number(), node: numbers[node] });
            }
        }
        mesh.measures = self.skin.measures(geometry, &self.skin.middles(geometry)?, None);
        Ok(mesh)
    }
}

/// Whether the triangle looks the same way as the face below it, at a few points
fn looks_along(geometry: &dyn Geometry, face: arena::Id<geom_api::Face>, [a, b, c]: [Vector; 3]) -> bool {
    let normal = cross(sub(b, a), sub(c, a));
    let middle = scale(add(add(a, b), c), 1.0 / 3.0);
    // Not at a corner itself, since the tip of a cone has no normal. A triangle without an area fails too.
    [between(a, b, 0.5), between(b, c, 0.5), between(c, a, 0.5), middle, between(a, middle, 0.1)]
        .into_iter()
        .all(|at| dot(geometry.on_face(face, geometry.project_to_face(face, at).uv).normal, normal) > 0.0)
}
