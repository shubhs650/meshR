//! Faces that are meshed already, as the skin of what comes beside them

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use geom_api::vector::distance;
use geom_api::{Geometry, View};
use mesh_core::Mesh;
use skin::{Segment, Skin, Spot, Triangle};

/// What of a skin was there before
#[derive(Default)]
pub struct Taken {
    /// The node in the mesh for each of the skin's
    pub nodes: BTreeMap<u32, u32>,
    /// Two triangles of the skin stand for each of these. The first and the third corner are the ends of the side between them.
    pub quads: Vec<[u32; 4]>,
    /// All triangles that were put in
    triangles: BTreeSet<[u32; 3]>,
}

fn sorted(mut nodes: [u32; 3]) -> [u32; 3] {
    nodes.sort_unstable();
    nodes
}

/// Puts nodes of a mesh into a skin, each once.
struct Putting<'a> {
    mesh: &'a Mesh,
    skin: &'a mut Skin,
    own: BTreeMap<u32, u32>,
    nodes: BTreeMap<u32, u32>,
}

impl Putting<'_> {
    fn put(&mut self, node: u32, spot: &dyn Fn([f64; 3]) -> Spot) -> u32 {
        if let Some(&known) = self.own.get(&node) {
            return known;
        }
        let number = self.skin.nodes.len() as u32;
        self.skin.nodes.push(self.mesh.nodes()[node as usize]);
        self.skin.spots.push(spot(self.mesh.position(node)));
        self.own.insert(node, number);
        self.nodes.insert(number, node);
        number
    }
}

impl Taken {
    /// Puts into an empty skin of some bodies what a mesh of first order has on their vertices, edges and faces.
    pub fn from(mesh: &Mesh, view: &View, skin: &mut Skin) -> Taken {
        let mut putting = Putting { mesh, skin, own: BTreeMap::new(), nodes: BTreeMap::new() };
        let (mut quads, mut triangles) = (Vec::new(), BTreeSet::new());
        for corner in &mesh.corners {
            if let Some(vertex) = view.own_vertex(Id::new(corner.vertex as usize)) {
                putting.put(corner.node, &|_| Spot::Vertex(vertex));
            }
        }
        for segment in &mesh.segments {
            if let Some(edge) = view.own_edge(Id::new(segment.edge as usize)) {
                let nodes = segment.nodes.map(|node| putting.put(node, &|at| Spot::Edge(edge, view.project_to_edge(edge, at).t)));
                putting.skin.segments.push(Segment { nodes, edge });
            }
        }
        for facet in &mesh.facets {
            let Some(face) = view.own_face(Id::new(facet.face as usize)) else { continue };
            let nodes: Vec<u32> = facet.corners().iter().map(|&node| putting.put(node, &|at| Spot::Face(face, view.project_to_face(face, at).uv))).collect();
            let long = |p: usize, q: usize| distance(putting.skin.position(nodes[p]), putting.skin.position(nodes[q]));
            let halves = match nodes[..] {
                [a, b, c] => vec![[a, b, c]],
                [a, b, c, d] => {
                    let [p, q, r, s] = if long(0, 2) <= long(1, 3) { [a, b, c, d] } else { [b, c, d, a] };
                    quads.push([p, q, r, s]);
                    vec![[p, q, r], [p, r, s]]
                }
                _ => Vec::new(),
            };
            // A facet turns as its face's normal looks, and so does a triangle of a skin.
            for nodes in halves {
                putting.skin.triangles.push(Triangle { nodes, face });
                triangles.insert(sorted(nodes));
            }
        }
        Taken { nodes: putting.nodes, quads, triangles }
    }

    /// The first of the triangles that isn't in a skin any more
    pub fn lost(&self, skin: &Skin) -> Option<[u32; 3]> {
        let now: BTreeSet<[u32; 3]> = skin.triangles.iter().map(|triangle| sorted(triangle.nodes)).collect();
        self.triangles.iter().find(|triangle| !now.contains(*triangle)).copied()
    }
}
