//! What volume meshing gives.

use fault::{Fault, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, between, cross, dot, length, scale, sub};
use mesh_core::{Entity, Facet, Measure, Mesh, Region, Section, Shape};
use skin::Skin;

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

/// How far a set of facets is from the surface below it, and how much it turns away from it at most.
#[derive(Clone, Copy, Default)]
struct Away {
    distance: f64,
    turn: f64,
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

        let faces = topology.faces.ids().count();
        let mut away = vec![Away::default(); faces];
        let sides: Vec<[Option<u32>; 2]> =
            topology.faces.ids().map(|face| topology.sides(face).map(|body| body.map(|body| body.number()))).collect();
        for triangle in &self.skin.triangles {
            let [behind, before] = sides[triangle.face.index()];
            let nodes = triangle.nodes.map(|node| numbers[node as usize]);
            mesh.facets.push(Facet::triangle(nodes, triangle.face.number(), before, behind));
            let corners = triangle.nodes.map(|node| self.skin.position(node));
            let away = &mut away[triangle.face.index()];
            if !look(geometry, triangle.face, corners, away) {
                let middle = scale(add(add(corners[0], corners[1]), corners[2]), 1.0 / 3.0);
                let detail = String::from("a triangle of the skin looks the other way than the surface below it");
                return Err(Fault::new(SKIN_FOLDS, Subject::Face(triangle.face.number()), detail).at(middle));
            }
        }
        self.add_measures(geometry, &away, &mut mesh);
        Ok(mesh)
    }

    fn add_measures(&self, geometry: &dyn Geometry, away: &[Away], mesh: &mut Mesh) {
        let topology = geometry.topology();
        let rounding = 1e-9;
        for body in topology.bodies.ids() {
            let volume = geometry.volume(body);
            let mut allowance = rounding * volume.value + volume.error;
            for face in topology.faces.ids() {
                if topology.sides(face).contains(&Some(body)) {
                    allowance += 1.1 * away[face.index()].distance * geometry.area(face).value;
                }
            }
            mesh.measures.push(Measure { entity: Entity::Body(body.number()), value: volume.value, allowance });
        }
        // A flat face loses what lies between its curved edges and their chords, which are the next face's chords too.
        let gap = away.iter().fold(0.0f64, |most, away| most.max(away.distance));
        for face in topology.faces.ids() {
            let area = geometry.area(face);
            let edges = topology.faces[face].loops.iter().flat_map(|each| each.edges.iter());
            let around: f64 = edges.map(|entry| geometry.length(entry.edge).value).sum();
            let turned = rounding + 1.5 * away[face.index()].turn;
            let allowance = turned * area.value + area.error + 1.1 * gap * around;
            mesh.measures.push(Measure { entity: Entity::Face(face.number()), value: area.value, allowance });
        }
    }
}

/// Samples how far the triangle is from the face. False if it looks the other way.
fn look(geometry: &dyn Geometry, face: arena::Id<geom_api::Face>, [a, b, c]: [Vector; 3], away: &mut Away) -> bool {
    let normal = cross(sub(b, a), sub(c, a));
    let normal = scale(normal, 1.0 / length(normal));
    let middle = scale(add(add(a, b), c), 1.0 / 3.0);
    // Not at a corner itself, since the tip of a cone has no normal.
    for at in [between(a, b, 0.5), between(b, c, 0.5), between(c, a, 0.5), middle, between(a, middle, 0.1)] {
        let on = geometry.project_to_face(face, at);
        away.distance = away.distance.max(on.distance);
        let along = dot(geometry.on_face(face, on.uv).normal, normal);
        away.turn = away.turn.max(1.0 - along);
        // This is also false for what isn't a number, as in a triangle without any area.
        if !(along > 0.0) {
            return false;
        }
    }
    true
}
