//! Takes a model to a mesh of its solids: sizes, edges, faces, tetrahedra, and then better ones.
//!
//! What comes out still has to pass `meshcheck`, which reads the written file and knows nothing of all this.

use std::time::Instant;

use fault::{BAD_REQUEST, Fault, NOT_SUPPORTED, Subject};
use fit::Furthest;
use geom_api::{BodyKind, Geometry};
use mesh_core::{Frame, Group, Mesh};
use mesh_tet::{Options, Recovery, TOO_MANY, Volume};
use optimise::Goals;
use skin::Skin;
use survey::{Thinnest, Wishes};

/// Straight edges, or a node in the middle of each on the true curve or surface
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    First,
    Second,
}

/// What to make
#[derive(Clone, Debug)]
pub struct Request {
    pub wishes: Wishes,
    pub order: Order,
    /// Entities of the geometry under a name, which the mesh passes on
    pub groups: Vec<Group>,
    /// The most elements that the mesh may have
    pub limit: usize,
    /// How far the middle node of a side may leave the true surface where a curved element would fold, as a part of the side's length
    pub give: f64,
}

/// The middle of a side that turns by 90 degrees may go all the way to the straight one. Sides turn that much only across fillets that are
/// smaller than the smallest wanted size.
const GIVE: f64 = 0.21;

impl Request {
    /// Elements up to this size, with the defaults for all else
    pub fn new(size: f64) -> Request {
        Request::with(Wishes::new(size))
    }

    pub fn with(wishes: Wishes) -> Request {
        Request { wishes, order: Order::First, groups: Vec::new(), limit: Options::default().limit, give: GIVE }
    }
}

/// A mesh and how it came about
pub struct Made {
    pub mesh: Mesh,
    pub volume: Volume,
    /// The number of elements that was expected before meshing
    pub estimate: f64,
    pub thinnest: Option<Thinnest>,
    pub recovery: Recovery,
    pub improved: optimise::Outcome,
    /// For elements of second order
    pub curved: Option<high_order::Outcome>,
    /// The surface node that is furthest from its CAD face
    pub furthest: Option<Furthest>,
    /// Each step's name and time in seconds
    pub steps: Vec<(&'static str, f64)>,
}

/// An estimate is right within this factor, so only one that is further above the limit is refused before meshing.
const SURELY: f64 = 2.0;

/// How far a surface node may be from its face, as a part of the model's size, beside rounding to the grid
const CLOSE: f64 = 1e-9;

/// Meshes every body of the model with tetrahedra. The same model and request give the same mesh.
pub fn mesh_solids(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let bodies = &geometry.topology().bodies;
    if bodies.ids().next().is_none() {
        return Err(Fault::new(BAD_REQUEST, Subject::Request, String::from("the model has no bodies")));
    }
    if let Some(body) = bodies.ids().find(|&body| bodies[body].kind != BodyKind::Solid) {
        let detail = String::from("only solids can be meshed with tetrahedra, and this body is a sheet or a wire");
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
    }
    if let Some(fault) = geometry.topology().faults().into_iter().next() {
        return Err(fault);
    }

    let mut steps = Vec::new();
    let mut clock = Instant::now();
    let mut done = |name| {
        steps.push((name, clock.elapsed().as_secs_f64()));
        clock = Instant::now();
    };
    let sizes = survey::survey(geometry, &request.wishes)?;
    if sizes.estimate > SURELY * request.limit as f64 {
        return Err(too_many(sizes.estimate, sizes.thinnest, request.limit));
    }
    done("sizes");
    let [low, high] = geometry.bounds();
    let frame = match request.order {
        Order::First => Frame::around(low, high)?,
        Order::Second => Frame::for_curves(low, high)?,
    };
    let mut skin = Skin::new(frame);
    mesh_line::mesh_edges(geometry, &sizes, &mut skin)?;
    mesh_surface::mesh_faces(geometry, &sizes, &mut skin)?;
    done("surfaces");
    let mut volume = mesh_tet::fill(geometry, skin, &sizes, Options { limit: request.limit })?;
    done("volumes");
    let improved = optimise::optimise(&mut volume, Goals::default());
    done("quality");
    let (mesh, curved, furthest) = elements(geometry, &volume, request, &[])?;
    done("elements");
    let recovery = volume.recovery.clone();
    Ok(Made { mesh, volume, estimate: sizes.estimate, thinnest: sizes.thinnest, recovery, improved, curved, furthest, steps })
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
    let [low, high] = geometry.bounds();
    let given: Vec<(u32, f64)> = curved.iter().flat_map(|outcome| &outcome.given).map(|given| (given.node, given.distance)).collect();
    let furthest = fit::check(geometry, &mesh, CLOSE * geom_api::vector::distance(low, high) + 2.0 * mesh.frame.step(), &given)?;
    Ok((mesh, curved, furthest))
}

impl Made {
    /// Makes the elements again, with the middle nodes of some sides closer to the straight ones. `asked` has each side as often as it
    /// is to give way.
    pub fn straighten(&mut self, geometry: &dyn Geometry, request: &Request, asked: &[[u32; 2]]) -> Result<(), Fault> {
        (self.mesh, self.curved, self.furthest) = elements(geometry, &self.volume, request, asked)?;
        Ok(())
    }
}

/// Refused before any time is spent, with what would help
fn too_many(estimate: f64, thinnest: Option<Thinnest>, limit: usize) -> Fault {
    let mut detail = format!("about {:.1e} elements would be needed, and the limit is {}", estimate, limit);
    let fault = |detail| Fault::new(TOO_MANY, Subject::Request, detail);
    match thinnest {
        Some(wall) => {
            detail += &format!(
                "; the thinnest wall measures {:.3e}, at face {}: a larger size there gives flatter elements, and shells need far fewer",
                wall.thickness, wall.face.number()
            );
            fault(detail).at(wall.at)
        }
        None => fault(detail),
    }
}
