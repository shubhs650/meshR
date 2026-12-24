//! Takes a model to a mesh: sizes, edges, faces, and then tetrahedra or hexahedra for solids, or shells and beams for sheets and wires.
//!
//! What comes out still has to pass `meshcheck`, which reads the written file and knows nothing of all this.

mod bricks;
mod hinge;
mod sheets;
mod solids;

use std::collections::BTreeSet;
use std::time::Instant;

use arena::Id;
use fault::{BAD_REQUEST, Fault, NOT_SUPPORTED, Subject};
use fit::Furthest;
use geom_api::{Body, BodyKind, Edge, Face, Geometry, located};
use mesh_core::{Frame, Group, MATERIAL, Mesh, Section};
use mesh_tet::{Options, TOO_MANY};
use survey::{Survey, Thinnest, Wishes};

pub use bricks::{Way, mesh_bricks, strain, ways};
pub use sheets::{BEHIND_AXIS, NO_SECTION, OFF_PLANE, WRONG_SECTION, mesh_sheets};
pub use solids::{Filled, mesh_solids};

/// Straight edges, or a node in the middle of each on the true curve or surface
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    First,
    Second,
}

/// What to cover the faces of sheets with
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cells {
    Triangles,
    /// Quadrilaterals, and triangles where none fit
    MostlyQuads,
    /// Quadrilaterals alone
    Quads,
}

/// What to fill solids with
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    Tets,
    /// Hexahedra alone
    Hexes,
    /// Hexahedra, and wedges where the end of a sweep isn't covered by quadrilaterals alone
    HexesAndWedges,
}

/// What to make
#[derive(Clone, Debug)]
pub struct Request {
    pub wishes: Wishes,
    pub order: Order,
    pub cells: Cells,
    pub filling: Filling,
    /// Entities of the geometry under a name, which the mesh passes on
    pub groups: Vec<Group>,
    /// The most elements that the mesh may have
    pub limit: usize,
    /// How far the middle node of a side may leave the true surface where a curved element would fold, as a part of the side's length
    pub give: f64,
    /// The names of materials, to which the numbers below point
    pub materials: Vec<String>,
    /// The materials of solids. Others have the first one.
    pub bodies: Vec<(Id<Body>, u32)>,
    /// The section and the material of each face of a sheet
    pub faces: Vec<(Id<Face>, Section, u32)>,
    /// The section and the material of each edge of a wire
    pub edges: Vec<(Id<Edge>, Section, u32)>,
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
        Request {
            wishes, order: Order::First, cells: Cells::MostlyQuads, filling: Filling::Tets, groups: Vec::new(), limit: Options::default().limit, give: GIVE,
            materials: vec![String::from(MATERIAL)], bodies: Vec::new(), faces: Vec::new(), edges: Vec::new(),
        }
    }

    /// Passes groups and the materials of solids on to a mesh.
    fn give_to(&self, mesh: &mut Mesh) {
        mesh.groups = self.groups.clone();
        mesh.materials = self.materials.clone();
        for &(body, material) in &self.bodies {
            mesh.regions.iter_mut().filter(|region| region.body == body.number()).for_each(|region| region.material = material);
        }
    }
}

/// A mesh and how it came about
pub struct Made {
    pub mesh: Mesh,
    /// The number of elements that was expected before meshing
    pub estimate: f64,
    pub thinnest: Option<Thinnest>,
    /// For elements of second order
    pub curved: Option<high_order::Outcome>,
    /// The surface node that is furthest from its CAD face
    pub furthest: Option<Furthest>,
    /// What there is besides, for solids
    pub filled: Option<Filled>,
    /// Each step's name and time in seconds
    pub steps: Vec<(&'static str, f64)>,
}

/// What a model consists of
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Makeup {
    Solids,
    /// Sheets and wires
    Thin,
}

/// Whether a model is meshed with solid elements or with shells and beams. Both together are for a later phase.
pub fn makeup(geometry: &dyn Geometry) -> Result<Makeup, Fault> {
    let bodies = &geometry.topology().bodies;
    let is_solid = |body: &Id<Body>| bodies[*body].kind == BodyKind::Solid;
    match (bodies.ids().find(is_solid), bodies.ids().find(|body| !is_solid(body))) {
        (Some(_), Some(body)) => {
            let detail = String::from("solids can't be meshed together with sheets or wires, and this body isn't a solid");
            Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail))
        }
        (None, Some(_)) => Ok(Makeup::Thin),
        _ => Ok(Makeup::Solids),
    }
}

/// Whether all that has a section is in a body that can have it. Otherwise the section would be lost without a word.
fn check_sections(geometry: &dyn Geometry, request: &Request) -> Result<(), Fault> {
    let all = geometry.topology();
    let sheets = all.bodies.items().iter().filter(|body| body.kind == BodyKind::Sheet).flat_map(|body| &body.shells);
    let faces: BTreeSet<Id<Face>> = sheets.flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face).collect();
    let edges: BTreeSet<Id<Edge>> = all.bodies.items().iter().filter(|body| body.kind == BodyKind::Wire).flat_map(|body| &body.edges).copied().collect();
    let refuse = |subject: Subject, detail: &str| Err(Fault::new(BAD_REQUEST, subject, String::from(detail)));
    if let Some(own) = request.faces.iter().find(|own| !faces.contains(&own.0)) {
        return refuse(Subject::Face(own.0.number()), "it isn't a face of a sheet, so it can't have a section");
    }
    if let Some(own) = request.edges.iter().find(|own| !edges.contains(&own.0)) {
        return refuse(Subject::Edge(own.0.number()), "it isn't an edge of a wire, so it can't have a section");
    }
    Ok(())
}

/// How a model would be meshed
pub struct Plan {
    pub makeup: Makeup,
    /// About how many elements there would be
    pub estimate: f64,
    pub thinnest: Option<Thinnest>,
}

/// Finds out what `mesh` would do, as far as that is known without doing it.
pub fn plan(geometry: &dyn Geometry, request: &Request) -> Result<Plan, Fault> {
    planned(geometry, request).map_err(|fault| located(geometry, fault))
}

fn planned(geometry: &dyn Geometry, request: &Request) -> Result<Plan, Fault> {
    let makeup = makeup(geometry)?;
    let (sizes, estimate) = match makeup {
        Makeup::Thin => sheets::sized(geometry, request)?,
        Makeup::Solids if request.filling != Filling::Tets => {
            let (_, sizes, estimate) = bricks::sized(geometry, request)?;
            (sizes, estimate)
        }
        Makeup::Solids => {
            let sizes = look(geometry, request)?;
            let estimate = sizes.estimate;
            (sizes, estimate)
        }
    };
    Ok(Plan { makeup, estimate, thinnest: sizes.thinnest })
}

/// Meshes solids with tetrahedra or hexahedra, or sheets and wires with shells and beams. The same model and request give the same mesh.
pub fn mesh(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let made = makeup(geometry).and_then(|makeup| match makeup {
        Makeup::Thin => mesh_sheets(geometry, request),
        Makeup::Solids if request.filling != Filling::Tets => mesh_bricks(geometry, request),
        Makeup::Solids => mesh_solids(geometry, request),
    });
    made.map_err(|fault| located(geometry, fault))
}

/// An estimate is right within this factor, so only one that is further above the limit is refused before meshing.
const SURELY: f64 = 2.0;

/// How far a surface node may be from its face, as a part of the model's size, beside rounding to the grid
const CLOSE: f64 = 1e-9;

/// Times of steps
struct Clock {
    steps: Vec<(&'static str, f64)>,
    last: Instant,
}

impl Clock {
    fn new() -> Clock {
        Clock { steps: Vec::new(), last: Instant::now() }
    }

    fn done(&mut self, name: &'static str) {
        self.steps.push((name, self.last.elapsed().as_secs_f64()));
        self.last = Instant::now();
    }
}

/// Looks for faults of the model, and at how large its elements have to be.
fn look<'a>(geometry: &'a dyn Geometry, request: &Request) -> Result<Survey<'a>, Fault> {
    if geometry.topology().bodies.ids().next().is_none() {
        return Err(Fault::new(BAD_REQUEST, Subject::Request, String::from("the model has no bodies")));
    }
    if let Some(fault) = geometry.topology().faults().into_iter().next() {
        return Err(fault);
    }
    hinge::check_hinges(geometry)?;
    check_sections(geometry, request)?;
    let count = request.materials.len();
    let numbers = request.bodies.iter().map(|one| one.1).chain(request.faces.iter().map(|one| one.2)).chain(request.edges.iter().map(|one| one.2));
    if let Some(number) = numbers.into_iter().find(|&number| number as usize >= count) {
        return Err(Fault::new(BAD_REQUEST, Subject::Request, format!("there is no material {}, only {}", number, count)));
    }
    let sizes = survey::survey(geometry, &request.wishes)?;
    if sizes.estimate > SURELY * request.limit as f64 {
        return Err(too_many(sizes.estimate, sizes.thinnest, request.limit));
    }
    Ok(sizes)
}

fn frame(geometry: &dyn Geometry, order: Order) -> Result<Frame, Fault> {
    let [low, high] = geometry.bounds();
    match order {
        Order::First => Frame::around(low, high),
        Order::Second => Frame::for_curves(low, high),
    }
}

/// How far the nodes of a mesh may be from the surfaces
fn closeness(geometry: &dyn Geometry, mesh: &Mesh) -> f64 {
    let [low, high] = geometry.bounds();
    CLOSE * geom_api::vector::distance(low, high) + 2.0 * mesh.frame.step()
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
