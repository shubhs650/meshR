//! Fills solids with hexahedra by sweeping. `docs/algorithms/sweep.md` describes the method and its limits.

mod arc;
mod counts;
mod faces;
mod layers;
mod relax;
mod spread;
mod strain;
mod sweep;
mod turn;
mod view;

pub use counts::{COUNTS_DISAGREE, VERTICES_DISAGREE};
pub use layers::ENDS_DISAGREE;
pub use sweep::{Band, NOT_SWEPT, Pair, Rim, Sweep, sweep};
pub use turn::Turn;

use std::collections::{BTreeSet, HashMap};

use arena::Id;
use fault::{Fault, INTERNAL, Subject};
use geom_api::{Edge, Face, Geometry};
use mesh_core::{Corner, Entity, Facet, Frame, Mesh, Region, Section, Segment, Shape};
use mesh_surface::Outline;
use size_field::Sizes;
use skin::{Skin, Spot};

use layers::Brick;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The least number of layers between the source and the target of a body
    pub through: usize,
    /// Whether wedges may stay where a source isn't covered by quadrilaterals alone
    pub has_wedges: bool,
    pub is_second_order: bool,
}

/// About how many elements a mesh will have. `triangles` is how many each face would have.
pub fn estimate(geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], options: Options, triangles: &[f64]) -> Result<f64, Fault> {
    faces::estimate(geometry, sizes, sweeps, options.through, options.has_wedges, triangles)
}

/// The mesh of all bodies, with the material and the groups still to be set
pub struct Swept {
    pub mesh: Mesh,
    pub skin: Skin,
}

/// Finds a way to sweep each body into elements of about some size, or says which one has none.
pub fn sweeps(geometry: &dyn Geometry, size: f64) -> Result<Vec<Sweep>, Fault> {
    geometry.topology().bodies.ids().map(|body| sweep(geometry, body, size)).collect()
}

/// The faces and edges whose numbers of cells don't depend on how narrow they are, for the sizes: those between the ends of sweeps, and ends that get
/// a net.
pub fn layered(geometry: &dyn Geometry, sweeps: &[Sweep]) -> (Vec<Id<Face>>, Vec<Id<Edge>>) {
    let bands = || sweeps.iter().flat_map(|sweep| &sweep.rims).flat_map(|rim| rim.steps.iter().flatten());
    let mut faces: Vec<Id<Face>> = bands().map(|band| band.face).collect();
    let mut edges: Vec<Id<Edge>> = bands().filter_map(|band| match &band.outline {
        Outline::Corners([_, right, _, left]) => Some(right.iter().chain(left).map(|step| step.0).collect::<Vec<Id<Edge>>>()),
        Outline::Rings(_) => None,
    }).flatten().collect();
    let ends: BTreeSet<Id<Edge>> = sweeps.iter().flat_map(|sweep| &sweep.pairs).flat_map(|pair| pair.edges).collect();
    edges.retain(|edge| !ends.contains(edge));
    let nets = faces::nets(geometry, sweeps);
    edges.extend(nets.iter().flat_map(|&face| &geometry.topology().faces[face].loops).flat_map(|ring| &ring.edges).map(|step| step.edge));
    faces.extend(nets);
    faces.sort_unstable();
    faces.dedup();
    edges.sort_unstable();
    edges.dedup();
    (faces, edges)
}

/// Fills all bodies with hexahedra along the given ways. The nodes of faces that two bodies share are the same. `triangles` is how many each face
/// would have.
pub fn mesh(
    geometry: &dyn Geometry, sizes: &dyn Sizes, frame: Frame, sweeps: &[Sweep], options: Options, triangles: &[f64],
) -> Result<Swept, Fault> {
    let mut faces = faces::mesh(geometry, sizes, frame, sweeps, options.through, options.has_wedges, triangles)?;
    let truth = faces.skin.middles(geometry)?;
    let mut filled = layers::fill(geometry, &mut faces, sweeps, options.is_second_order.then_some(&truth))?;
    let mut skin = faces.skin;
    relax::relax(&mut skin, &mut filled, options.is_second_order.then_some(&truth))?;

    let topology = geometry.topology();
    let mut mesh = Mesh::new(skin.frame.clone());
    let section = mesh.add_section(Section::Solid);
    let regions: Vec<u32> = topology.bodies.ids().map(|body| {
        mesh.add_region(Region { body: body.number(), entity: Entity::Body(body.number()), material: 0, section })
    }).collect();
    skin.nodes.iter().for_each(|&node| {
        mesh.add_node(node);
    });
    // The middle nodes that are known, by the ends of their sides
    let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
    for Brick { low, high, body } in &filled.bricks {
        let mut nodes: Vec<u32> = low.iter().chain(high).copied().collect();
        let shape = match (low.len(), options.is_second_order) {
            (4, false) => Shape::Hex8,
            (4, true) => Shape::Hex20,
            (_, false) => Shape::Wedge6,
            (_, true) => Shape::Wedge15,
        };
        if options.is_second_order {
            for &[a, b] in shape.edges() {
                let side = [nodes[a].min(nodes[b]), nodes[a].max(nodes[b])];
                let node = match middles.get(&side) {
                    Some(&node) => node,
                    None => {
                        let place = truth.find(side[0], side[1]).or_else(|| filled.inside.get(&side).copied());
                        let detail = || format!("the side between nodes {} and {} has no middle", side[0], side[1]);
                        let place = place.ok_or_else(|| Fault::new(INTERNAL, Subject::Body(body.number()), detail()))?;
                        let node = mesh.add_node(mesh.frame.snap(place)?);
                        middles.insert(side, node);
                        node
                    }
                };
                nodes.push(node);
            }
        }
        mesh.add_element(shape, &nodes, regions[body.index()]);
    }
    let sides = topology.all_sides();
    for triangle in &skin.triangles {
        let [behind, before] = sides[triangle.face.index()].map(|body| body.map(|body| body.number()));
        mesh.facets.push(Facet::triangle(triangle.nodes, triangle.face.number(), before, behind));
    }
    for quad in &skin.quads {
        let [behind, before] = sides[quad.face.index()].map(|body| body.map(|body| body.number()));
        mesh.facets.push(Facet::quadrilateral(quad.nodes, quad.face.number(), before, behind));
    }
    mesh.segments.extend(skin.segments.iter().map(|segment| Segment { edge: segment.edge.number(), nodes: segment.nodes }));
    for (node, spot) in skin.spots.iter().enumerate() {
        if let Spot::Vertex(vertex) = spot {
            mesh.corners.push(Corner { vertex: vertex.number(), node: node as u32 });
        }
    }
    // All middles on the surface are the true ones.
    mesh.measures = skin.measures(geometry, &truth, options.is_second_order.then_some(&truth));
    Ok(Swept { mesh, skin })
}
