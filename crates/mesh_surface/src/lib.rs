//! Covers the faces of a model with triangles. `docs/algorithms/surface-mesh.md` describes the method and its limits.

mod flat;
mod patch;
mod start;

pub use start::{CREASED, LOOPS_CROSS, OPEN_FACE, TOO_LONG};

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;
use geom_api::{Face, Geometry};
use size_field::Sizes;
use skin::{Skin, Spot, Triangle};

/// The wanted size isn't a positive number at some point of a face.
pub const BAD_SIZE: Reason = Reason("bad-size");

pub(crate) fn bad_size(face: Id<Face>, at: Vector, size: f64) -> Fault {
    Fault::new(BAD_SIZE, Subject::Face(face.number()), format!("the wanted size is {}", size)).at(at)
}

/// Adds triangles on every face to a skin whose edges are meshed already. Its segments stay as they are.
pub fn mesh_faces(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin) -> Result<(), Fault> {
    let mut by_edge = vec![Vec::new(); geometry.topology().edges.len()];
    for segment in &skin.segments {
        by_edge[segment.edge.index()].push(segment.nodes);
    }
    for face in geometry.topology().faces.ids() {
        mesh_face(geometry, sizes, skin, face, &by_edge)?;
    }
    Ok(())
}

fn mesh_face(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>],
) -> Result<(), Fault> {
    let mut patch = start::first_triangles(geometry, sizes, skin, face, by_edge)?;
    patch.refine(geometry, sizes)?;
    patch.improve(geometry, sizes)?;
    let mut numbers = vec![u32::MAX; patch.nodes.len()];
    for cell in 0..patch.cells.len() as u32 {
        if !patch.is_alive(cell) {
            continue;
        }
        let mut nodes = [0; 3];
        for (corner, node) in nodes.iter_mut().zip(patch.cells[cell as usize]) {
            let number = &mut numbers[node as usize];
            if *number == u32::MAX {
                let node = &patch.nodes[node as usize];
                *number = match node.number {
                    Some(number) => number,
                    None => skin.add_node(node.at, Spot::Face(face, node.uv))?,
                };
            }
            *corner = *number;
        }
        skin.triangles.push(Triangle { nodes, face });
    }
    Ok(())
}
