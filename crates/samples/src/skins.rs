//! Skins made from sample meshes, so that volume meshing can be tested without surface meshing.

use std::collections::BTreeMap;

use geom_api::Geometry;
use geom_api::vector::{cross, distance, dot, sub};
use mesh_core::Mesh;
use skin::{Segment, Skin, Spot, Triangle};

use crate::Random;

/// The facets of the mesh as a skin. Each node goes on the vertex, edge or face that it is on.
pub fn skin_of(mesh: &Mesh, geometry: &dyn Geometry) -> Skin {
    let topology = geometry.topology();
    let mut skin = Skin::new(mesh.frame.clone());
    let close = 1e4 * mesh.frame.step();
    let mut numbers: BTreeMap<u32, u32> = BTreeMap::new();
    let mut sides: BTreeMap<[u32; 2], u32> = BTreeMap::new();
    for facet in &mesh.facets {
        let face = topology.faces.ids().nth(facet.face as usize).unwrap();
        let mut nodes = [0; 3];
        for (k, &node) in facet.corners().iter().enumerate() {
            nodes[k] = *numbers.entry(node).or_insert_with(|| {
                let at = mesh.position(node);
                let vertex = topology.vertices.ids().find(|&vertex| distance(topology.vertices[vertex].point, at) < close);
                let on_edge = || {
                    topology.edges.ids().find_map(|edge| {
                        let on = geometry.project_to_edge(edge, at);
                        if on.distance < close { Some(Spot::Edge(edge, on.t)) } else { None }
                    })
                };
                let spot = match vertex {
                    Some(vertex) => Spot::Vertex(vertex),
                    None => on_edge().unwrap_or_else(|| Spot::Face(face, geometry.project_to_face(face, at).uv)),
                };
                skin.nodes.push(mesh.nodes()[node as usize]);
                skin.spots.push(spot);
                skin.nodes.len() as u32 - 1
            });
        }
        let [a, b, c] = nodes.map(|node| skin.position(node));
        let normal = geometry.on_face(face, geometry.project_to_face(face, a).uv).normal;
        if dot(cross(sub(b, a), sub(c, a)), normal) < 0.0 {
            nodes.swap(1, 2);
        }
        skin.triangles.push(Triangle { nodes, face });
        for k in 0..3 {
            let (one, other) = (nodes[k], nodes[(k + 1) % 3]);
            let known = *sides.entry([one.min(other), one.max(other)]).or_insert(facet.face);
            if known == facet.face {
                continue;
            }
            // Between two faces: on the edge that both ends are on, and if there are two, that is closest to its middle
            let middle = skin.middle(one, other);
            let away = |edge, at| geometry.project_to_edge(edge, at).distance;
            let has = |edge| [one, other].iter().all(|&node| away(edge, skin.position(node)) < close);
            let edge = topology
                .edges
                .ids()
                .filter(|&edge| has(edge))
                .min_by(|&p, &q| away(p, middle).total_cmp(&away(q, middle)))
                .unwrap();
            let at = |node| geometry.project_to_edge(edge, skin.position(node)).t;
            let mut step = at(other) - at(one);
            if let Some(period) = geometry.edge_range(edge).period {
                step -= (step / period).round() * period;
            }
            let segment = Segment { nodes: if step > 0.0 { [one, other] } else { [other, one] }, edge };
            if !skin.segments.contains(&segment) {
                skin.segments.push(segment);
            }
        }
    }
    skin
}

/// The same skin with its nodes and triangles in another order
pub fn shuffled(skin: &Skin, random: &mut Random) -> Skin {
    let mut other = skin.clone();
    let places = random.shuffled(skin.nodes.len());
    for (old, &new) in places.iter().enumerate() {
        other.nodes[new] = skin.nodes[old];
        other.spots[new] = skin.spots[old];
    }
    let new = |node: u32| places[node as usize] as u32;
    other.triangles = random.shuffled(skin.triangles.len()).iter().map(|&k| skin.triangles[k]).collect();
    for triangle in other.triangles.iter_mut() {
        let start = random.below(3);
        triangle.nodes = [0, 1, 2].map(|k| new(triangle.nodes[(start + k) % 3]));
    }
    for segment in other.segments.iter_mut() {
        segment.nodes = segment.nodes.map(new);
    }
    other
}
