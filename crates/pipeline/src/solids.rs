//! Tetrahedra in solids

use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use geom_api::{Geometry, View};
use mesh_core::{Frame, Mesh};
use mesh_mixed::Taken;
use mesh_tet::{COINCIDENT, Options, SKIN_CROSSES, Volume};
use optimise::Goals;
use size_field::Sizes;
use skin::Skin;

use crate::{Clock, Order, Request, clash};

/// Tetrahedra can't take over a face as hexahedra have it.
pub const FACE_NOT_KEPT: Reason = Reason("face-not-kept");

/// Fills all bodies of a view with tetrahedra, onto what a mesh has on their faces already.
pub(crate) fn fill(view: &View, sizes: &dyn Sizes, frame: Frame, request: &Request, before: &Mesh, clock: &mut Clock) -> Result<(Volume, Taken), Fault> {
    let mut skin = Skin::new(frame);
    let taken = Taken::from(before, view, &mut skin);
    if request.order == Order::Second && !taken.nodes.is_empty() {
        let detail = String::from(
            "it shares faces, edges or vertices with a body of hexahedra, and between those and tetrahedra of second order no solver has an element: `tie` the two bodies"
        );
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(0), detail));
    }
    crew::begin("triangles on the surface");
    mesh_line::mesh_edges(view, sizes, &mut skin)?;
    mesh_surface::mesh_faces(view, sizes, &mut skin)?;
    clock.done("surfaces");
    crew::begin("tetrahedra");
    let kept = if view.topology().bodies.len() > 1 { Some(skin.clone()) } else { None };
    let explained = |fault: Fault| match &kept {
        Some(skin) if [SKIN_CROSSES, COINCIDENT].contains(&fault.reason) => clash::explain(view, skin, fault),
        _ => fault,
    };
    let mut volume = mesh_tet::fill(view, skin, sizes, Options { limit: request.limit }).map_err(explained)?;
    clock.done("volumes");
    crew::begin("the quality of the tetrahedra");
    optimise::optimise(&mut volume, Goals::default());
    if let Some([a, b, c]) = taken.lost(&volume.skin) {
        let at = geom_api::vector::scale(geom_api::vector::add(geom_api::vector::add(volume.skin.position(a), volume.skin.position(b)), volume.skin.position(c)), 1.0 / 3.0);
        let detail = String::from("tetrahedra would have to divide a face that they share with hexahedra: smaller elements may help, or a tie");
        return Err(Fault::new(FACE_NOT_KEPT, Subject::Request, detail).at(at));
    }
    clock.done("quality");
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
