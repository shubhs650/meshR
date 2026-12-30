//! Covers the faces of a model with triangles, or with quadrilaterals and as few triangles as it can. `docs/algorithms/surface-mesh.md` and
//! `docs/algorithms/quad-mesh.md` describe the methods and their limits.

mod even;
mod flat;
mod mapped;
mod pairs;
mod patch;
mod rows;
mod start;
mod way;

pub use even::{even, untangle, worths};
pub use mapped::{Net, Outline, Side, alike, disc, map, map_disc, net_between_rings, net_between_sides, outline};
pub use rows::{BEGINS, Begin};
pub use start::{CREASED, LOOPS_CROSS, OPEN_FACE, TOO_LONG};
pub use way::{PIECES, Start, Way};

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;
use geom_api::{Face, Geometry};
use size_field::Sizes;
use skin::{Quad, Skin, Spot, Triangle};

/// The wanted size isn't a positive number at some point of a face.
pub const BAD_SIZE: Reason = Reason("bad-size");

pub(crate) fn bad_size(face: Id<Face>, at: Vector, size: f64) -> Fault {
    Fault::new(BAD_SIZE, Subject::Face(face.number()), format!("the wanted size is {}", size)).at(at)
}

/// Adds triangles on every face to a skin whose edges are meshed already. Its segments stay as they are, and so do faces that have triangles.
pub fn mesh_faces(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin) -> Result<(), Fault> {
    mesh_all(geometry, sizes, skin, false)
}

/// The same with quadrilaterals, and with triangles only where none fit
pub fn mesh_faces_with_quads(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin) -> Result<(), Fault> {
    mesh_all(geometry, sizes, skin, true)
}

fn mesh_all(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, has_quads: bool) -> Result<(), Fault> {
    let mut by_edge = vec![Vec::new(); geometry.topology().edges.len()];
    for segment in &skin.segments {
        by_edge[segment.edge.index()].push(segment.nodes);
    }
    let mut is_done = vec![false; geometry.topology().faces.len()];
    let faces = skin.triangles.iter().map(|triangle| triangle.face).chain(skin.quads.iter().map(|quad| quad.face));
    faces.for_each(|face| is_done[face.index()] = true);
    // Faces need only the nodes on their edges from each other. So each is meshed by itself, and then they get their numbers in order.
    let faces: Vec<Id<Face>> = geometry.topology().faces.ids().filter(|face| !is_done[face.index()]).collect();
    let covers = crew::try_map(faces.len(), &|k| cover(geometry, sizes, skin, faces[k], &by_edge, has_quads))?;
    for (face, cover) in faces.into_iter().zip(covers) {
        match cover {
            Cover::Net(net) => {
                let cells = net.add(skin, face)?;
                skin.quads.extend(cells.into_iter().map(|nodes| Quad { nodes, face }));
            }
            Cover::Patch(patch, cells) => add(skin, face, &patch, cells)?,
        }
    }
    Ok(())
}

/// What covers a face, before its nodes have numbers
enum Cover {
    Net(mapped::Net),
    Patch(patch::Patch, pairs::Cells),
}

fn cover(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], has_quads: bool) -> Result<Cover, Fault> {
    if has_quads {
        return match mapped::net_on(geometry, sizes, skin, face, by_edge) {
            Some(net) => Ok(Cover::Net(net)),
            None => with_quads(geometry, sizes, skin, face, by_edge, BEGINS[0]).map(|(patch, cells)| Cover::Patch(patch, cells)),
        };
    }
    let mut patch = refined(geometry, sizes, skin, face, by_edge, |patch| patch.refine(geometry, sizes))?;
    patch.improve(geometry, sizes)?;
    let triangles = (0..patch.cells.len() as u32).filter(|&cell| patch.is_alive(cell)).map(|cell| patch.cells[cell as usize]).collect();
    Ok(Cover::Patch(patch, pairs::Cells { quads: Vec::new(), triangles }))
}

/// Gives numbers to the new nodes of a patch, and adds its cells.
fn add(skin: &mut Skin, face: Id<Face>, patch: &patch::Patch, cells: pairs::Cells) -> Result<(), Fault> {
    let mut numbers = vec![u32::MAX; patch.nodes.len()];
    for nodes in cells.quads {
        let nodes = numbered(skin, face, patch, &mut numbers, nodes)?;
        skin.quads.push(Quad { nodes, face });
    }
    for nodes in cells.triangles {
        let nodes = numbered(skin, face, patch, &mut numbers, nodes)?;
        skin.triangles.push(Triangle { nodes, face });
    }
    Ok(())
}

/// Triangles of the wanted sizes on a face. If some are left that cut across a bend, it starts again from triangles that don't.
fn refined(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], refine: impl Fn(&mut patch::Patch) -> Result<(), Fault>,
) -> Result<patch::Patch, Fault> {
    let from = |is_strict: bool| {
        let mut patch = start::first_triangles(geometry, sizes, skin, face, by_edge, is_strict)?;
        refine(&mut patch).map(|()| patch)
    };
    let first = from(false)?;
    let count = first.shortcuts();
    if count == 0 {
        return Ok(first);
    }
    // The first one is no worse than its shortcuts if the other way leads nowhere.
    Ok(from(true).ok().filter(|patch| patch.shortcuts() < count).unwrap_or(first))
}

/// Covers one face with quadrilaterals, and with triangles only where none fit. `by_edge` has the segments of each edge along its parameter.
pub fn mesh_with_quads(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], begin: Begin,
) -> Result<(), Fault> {
    let (patch, cells) = with_quads(geometry, sizes, skin, face, by_edge, begin)?;
    add(skin, face, &patch, cells)
}

fn with_quads(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], begin: Begin,
) -> Result<(patch::Patch, pairs::Cells), Fault> {
    let mut patch = refined(geometry, sizes, skin, face, by_edge, |patch| patch.refine_in_rows(geometry, sizes, begin))?;
    let numbers: Vec<Option<u32>> = patch.nodes.iter().map(|node| node.number).collect();
    let cells = patch.pairs(&mapped::goes_on(geometry, skin, face, &numbers));
    patch.even_out(geometry, &cells);
    Ok((patch, cells))
}

/// The skin's numbers of some nodes of a patch. `numbers` has those that are known already.
fn numbered<const N: usize>(skin: &mut Skin, face: Id<Face>, patch: &patch::Patch, numbers: &mut [u32], mut nodes: [u32; N]) -> Result<[u32; N], Fault> {
    for corner in &mut nodes {
        let number = &mut numbers[*corner as usize];
        if *number == u32::MAX {
            let node = &patch.nodes[*corner as usize];
            *number = match node.number {
                Some(number) => number,
                None => skin.add_node(node.at, Spot::Face(face, node.uv))?,
            };
        }
        *corner = *number;
    }
    Ok(nodes)
}
