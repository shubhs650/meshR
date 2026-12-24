//! Tetrahedra in solids

use fault::{Fault, NOT_SUPPORTED, Subject};
use fit::Furthest;
use geom_api::{BodyKind, Geometry};
use mesh_core::Mesh;
use mesh_tet::{Options, Recovery, Volume};
use optimise::Goals;
use skin::Skin;

use crate::{Clock, Made, Order, Request, closeness, frame, look};

/// What there is of a mesh of solids beside the mesh
pub struct Filled {
    pub volume: Volume,
    pub recovery: Recovery,
    pub improved: optimise::Outcome,
}

/// Meshes every body of the model with tetrahedra. The same model and request give the same mesh.
pub fn mesh_solids(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let bodies = &geometry.topology().bodies;
    if let Some(body) = bodies.ids().find(|&body| bodies[body].kind != BodyKind::Solid) {
        let detail = String::from("only solids can be meshed with tetrahedra, and this body is a sheet or a wire");
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
    }
    let mut clock = Clock::new();
    let sizes = look(geometry, request)?;
    clock.done("sizes");
    let mut skin = Skin::new(frame(geometry, request.order)?);
    mesh_line::mesh_edges(geometry, &sizes, &mut skin)?;
    mesh_surface::mesh_faces(geometry, &sizes, &mut skin)?;
    clock.done("surfaces");
    let mut volume = mesh_tet::fill(geometry, skin, &sizes, Options { limit: request.limit })?;
    clock.done("volumes");
    let improved = optimise::optimise(&mut volume, Goals::default());
    clock.done("quality");
    let (mesh, curved, furthest) = elements(geometry, &volume, request, &[])?;
    clock.done("elements");
    let recovery = volume.recovery.clone();
    let filled = Some(Filled { volume, recovery, improved });
    Ok(Made { mesh, estimate: sizes.estimate, thinnest: sizes.thinnest, curved, furthest, filled, steps: clock.steps })
}

/// The mesh of a volume, with its nodes found to be on the geometry
fn elements(
    geometry: &dyn Geometry, volume: &Volume, request: &Request, asked: &[[u32; 2]],
) -> Result<(Mesh, Option<high_order::Outcome>, Option<Furthest>), Fault> {
    let (mut mesh, curved) = match request.order {
        Order::First => (volume.into_mesh(geometry)?, None),
        Order::Second => {
            let (mesh, outcome) = high_order::second_order(geometry, volume, request.give, asked)?;
            (mesh, Some(outcome))
        }
    };
    mesh.groups = request.groups.clone();
    mesh.materials = request.materials.clone();
    for &(body, material) in &request.bodies {
        mesh.regions.iter_mut().filter(|region| region.body == body.number()).for_each(|region| region.material = material);
    }
    let given: Vec<(u32, f64)> = curved.iter().flat_map(|outcome| &outcome.given).map(|given| (given.node, given.distance)).collect();
    let furthest = fit::check(geometry, &mesh, closeness(geometry, &mesh), &given)?;
    Ok((mesh, curved, furthest))
}

impl Made {
    /// Makes the elements again, with the middle nodes of some sides closer to the straight ones. `asked` has each side as often as it
    /// is to give way. Only solids need that.
    pub fn straighten(&mut self, geometry: &dyn Geometry, request: &Request, asked: &[[u32; 2]]) -> Result<(), Fault> {
        if let Some(filled) = &self.filled {
            (self.mesh, self.curved, self.furthest) = elements(geometry, &filled.volume, request, asked)?;
        }
        Ok(())
    }
}

