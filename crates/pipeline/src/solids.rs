//! Tetrahedra in solids

use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use geom_api::vector::{add, distance, scale};
use geom_api::{Geometry, View};
use mesh_core::{Frame, Mesh};
use mesh_mixed::Taken;
use mesh_tet::{COINCIDENT, Options, SIDES_DISAGREE, SKIN_CROSSES, Volume};
use optimise::Goals;
use size_field::Sizes;
use skin::{Quad, Skin, Triangle};

use crate::{Clock, Order, Request, clash};

/// Tetrahedra can't take over a face as hexahedra have it.
pub const FACE_NOT_KEPT: Reason = Reason("face-not-kept");

/// Quadrilaterals on all faces, with those that are there already. The skin has two triangles for each that is new.
fn cells_on(view: &View, sizes: &dyn Sizes, skin: &mut Skin) -> Result<Vec<[u32; 4]>, Fault> {
    let mut cells = skin.pairs.clone();
    mesh_surface::mesh_faces_with_quads(view, sizes, skin)?;
    for Quad { nodes: [a, b, c, d], face } in std::mem::take(&mut skin.quads) {
        let long = |p: u32, q: u32| distance(skin.position(p), skin.position(q));
        let [p, q, r, s] = if long(a, c) <= long(b, d) { [a, b, c, d] } else { [b, c, d, a] };
        skin.triangles.extend([[p, q, r], [p, r, s]].map(|nodes| Triangle { nodes, face }));
        cells.push([p, q, r, s]);
    }
    Ok(cells)
}

/// Fills all bodies of a view with tetrahedra, onto what a mesh has on their faces already. With `is_mostly` hexahedra take the place of most of them.
pub(crate) fn fill(view: &View, sizes: &dyn Sizes, frame: Frame, request: &Request, is_mostly: bool, before: &Mesh, clock: &mut Clock) -> Result<(Volume, Taken), Fault> {
    let mut skin = Skin::new(frame);
    let taken = Taken::from(before, view, &mut skin);
    if request.order == Order::Second && is_mostly {
        let detail = String::from("hexahedra and tetrahedra in one body need pyramids between them, and solvers have none with nodes in the middle of their sides");
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(0), detail));
    }
    if request.order == Order::Second && !taken.nodes.is_empty() {
        let detail = String::from(
            "it shares faces, edges or vertices with a body of hexahedra, and between those and tetrahedra of second order no solver has an element: `tie` the two bodies"
        );
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(0), detail));
    }
    crew::begin("triangles on the surface");
    let given = skin.pairs.len();
    let mut cells = Vec::new();
    if is_mostly {
        mesh_line::mesh_edges_in_rows(view, sizes, &mut skin)?;
        cells = cells_on(view, sizes, &mut skin)?;
        // The volume has to keep them for now, with one of both diagonals.
        skin.pairs.clone_from(&cells);
    } else {
        mesh_line::mesh_edges(view, sizes, &mut skin)?;
        mesh_surface::mesh_faces(view, sizes, &mut skin)?;
    }
    clock.done("surfaces");
    crew::begin("tetrahedra");
    let kept = if view.topology().bodies.len() > 1 { Some(skin.clone()) } else { None };
    let explained = |fault: Fault| match &kept {
        Some(skin) if [SKIN_CROSSES, COINCIDENT].contains(&fault.reason) => clash::explain(view, skin, fault),
        Some(skin) if fault.reason == SIDES_DISAGREE => clash::nested(view, skin, fault),
        _ => fault,
    };
    let mut volume = mesh_tet::fill_skin(view, skin).map_err(explained)?;
    if is_mostly {
        crew::begin("rows of hexahedra");
        volume.skin.pairs.truncate(given);
        let rows = combine::Rows::new(volume, &cells, &taken.triangles(), sizes, combine::Options::up_to(request.limit.min(request.on_the_way)))?;
        clock.done("rows of hexahedra");
        crew::begin("tetrahedra between hexahedra");
        volume = rows.finish(sizes, request.limit)?.0;
        clock.done("volumes and quality");
    } else {
        mesh_tet::refine(&mut volume, sizes, Options { limit: request.limit })?;
        clock.done("volumes");
        crew::begin("the quality of the tetrahedra");
        optimise::optimise(&mut volume, Goals::default());
        clock.done("quality");
    }
    if let Some([a, b, c]) = taken.lost(&volume.skin) {
        let at = scale(add(add(volume.skin.position(a), volume.skin.position(b)), volume.skin.position(c)), 1.0 / 3.0);
        let detail = String::from("tetrahedra would have to divide a face that they share with hexahedra: smaller elements may help, or a tie");
        return Err(Fault::new(FACE_NOT_KEPT, Subject::Request, detail).at(at));
    }
    Ok((volume, taken))
}

/// The mesh of a volume
pub(crate) fn elements(
    geometry: &dyn Geometry, volume: &Volume, request: &Request, asked: &[[u32; 2]],
) -> Result<(Mesh, Option<high_order::Outcome>), Fault> {
    match request.order {
        Order::First => Ok((volume.into_mesh(geometry)?, None)),
        Order::Second => {
            let (mesh, outcome) = high_order::second_order(geometry, volume, request.give, asked)?;
            Ok((mesh, Some(outcome)))
        }
    }
}
