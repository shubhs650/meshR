//! Takes a model to a mesh: sizes, edges, faces, and then tetrahedra or hexahedra for solids, or shells and beams for sheets and wires.
//!
//! What comes out still has to pass `meshcheck`, which reads the written file and knows nothing of all this.

mod bricks;
mod clash;
mod hinge;
mod pieces;
mod sheets;
mod solids;

use std::collections::BTreeSet;
use std::time::Instant;

use arena::Id;
use fault::{BAD_REQUEST, Fault, NOT_SUPPORTED, Subject};
use fit::Furthest;
use geom_api::{Body, BodyKind, Edge, Face, Geometry, located};
use mesh_core::{Entity, Frame, Group, MATERIAL, Mesh, Section};
use mesh_tet::{Options, TOO_MANY};
use survey::{Survey, Thinnest, Wishes};

pub use bricks::{Way, fits_together, lacking, strain, ways};
pub use mesh_hex::{Lack, Steps};
pub use clash::TOO_CLOSE;
pub use mesh_mixed::{LINK_TOO_COARSE, Linked, Overlap, Parts, Point, Sprung, Tied};
pub use pieces::Pieces;
pub use sheets::{BEHIND_AXIS, NO_SECTION, OFF_PLANE, WRONG_SECTION};
pub use solids::FACE_NOT_KEPT;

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
    /// Hexahedra in rows from the surface inwards, with wedges, pyramids and tetrahedra where those don't fit
    Mostly,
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
    /// Solids that are filled with something else
    pub fillings: Vec<(Id<Body>, Filling)>,
    /// Entities of the geometry under a name, which the mesh passes on
    pub groups: Vec<Group>,
    /// Faces of solids that are held together without being one
    pub ties: Vec<Tied>,
    /// Solids that may be where others are. Each is meshed by itself, and those that turn out to be in the same place are named in the mesh.
    pub loose: Vec<Id<Body>>,
    /// Edges of sheets and ends of wires that hold what they stand on
    pub links: Vec<Linked>,
    /// Nodes in no element, by their names
    pub points: Vec<Point>,
    pub springs: Vec<Sprung>,
    /// The most elements that the mesh may have
    pub limit: usize,
    /// The most tetrahedra of which hexahedra in rows may be made on the way, if that is less
    pub on_the_way: usize,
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
            wishes, order: Order::First, cells: Cells::MostlyQuads, filling: Filling::Tets, fillings: Vec::new(), groups: Vec::new(), ties: Vec::new(), loose: Vec::new(),
            links: Vec::new(), points: Vec::new(), springs: Vec::new(), limit: Options::default().limit, on_the_way: usize::MAX, give: GIVE, materials: vec![String::from(MATERIAL)], bodies: Vec::new(), faces: Vec::new(), edges: Vec::new(),
        }
    }

    /// What a solid is filled with
    pub fn filling_of(&self, body: Id<Body>) -> Filling {
        self.fillings.iter().rev().find(|own| own.0 == body).map_or(self.filling, |own| own.1)
    }

    /// What a face of a sheet or an edge of a wire stands for
    fn section_of(&self, entity: Entity) -> Option<Section> {
        match entity {
            Entity::Face(face) => self.faces.iter().find(|own| own.0.number() == face).map(|own| own.1.clone()),
            Entity::Edge(edge) => self.edges.iter().find(|own| own.0.number() == edge).map(|own| own.1.clone()),
            _ => None,
        }
    }

    /// What hangs together once all of this is done
    pub fn parts<'a>(&self, geometry: &'a dyn Geometry) -> Parts<'a> {
        let mut joined: Vec<[Entity; 2]> = self.ties.iter().map(|tie| tie.sides.each_ref().map(|side| Entity::Face(side[0]))).collect();
        joined.extend(self.links.iter().flat_map(|link| link.faces.iter().map(|&face| [link.end, Entity::Face(face)])));
        let place = |point: usize| Entity::Vertex((geometry.topology().vertices.len() + point) as u32);
        for (number, point) in self.points.iter().enumerate() {
            joined.extend(point.holds.iter().flat_map(|holds| &holds.1).map(|&face| [place(number), Entity::Face(face)]));
        }
        joined.extend(self.springs.iter().filter_map(|spring| Some([place(spring.point), place(spring.other?)])));
        Parts::new(geometry, self.points.len(), &joined)
    }

    /// Passes groups, ties, links, points and the materials of solids on to a mesh, and how many parts there have to be.
    fn give_to(&self, geometry: &dyn Geometry, mesh: &mut Mesh) -> Result<(), Fault> {
        mesh.groups = self.groups.clone();
        for &(body, material) in &self.bodies {
            mesh.regions.iter_mut().filter(|region| region.entity == Entity::Body(body.number())).for_each(|region| region.material = material);
        }
        let mut held = mesh_mixed::link(mesh, geometry, &self.links, &|entity| self.section_of(entity))?;
        held.extend(mesh_mixed::points(mesh, geometry, &self.points, &self.springs)?);
        mesh_mixed::tie(mesh, &self.ties, &held);
        mesh.parts = Some(self.parts(geometry).count());
        Ok(())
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
    /// Solids that are in the same place, by the mesh
    pub overlaps: Vec<Overlap>,
    /// Each step's name and time in seconds
    pub steps: Vec<(&'static str, f64)>,
    pub pieces: Pieces,
}

/// What a model consists of
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Makeup {
    Solids,
    /// Sheets and wires
    Thin,
    Both,
}

pub fn makeup(geometry: &dyn Geometry) -> Makeup {
    let bodies = geometry.topology().bodies.items();
    let has_solids = bodies.iter().any(|body| body.kind == BodyKind::Solid);
    let has_thin = bodies.iter().any(|body| body.kind != BodyKind::Solid);
    match (has_solids, has_thin) {
        (true, true) => Makeup::Both,
        (false, true) => Makeup::Thin,
        _ => Makeup::Solids,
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
#[derive(Clone, Debug)]
pub struct Plan {
    pub makeup: Makeup,
    /// About how many elements there would be
    pub estimate: f64,
    /// About how many tetrahedra hexahedra in rows would be made of
    pub on_the_way: f64,
    pub thinnest: Option<Thinnest>,
}

/// Finds out what `mesh` would do, as far as that is known without doing it.
pub fn plan(geometry: &dyn Geometry, request: &Request) -> Result<Plan, Fault> {
    let sized = pieces::sized(geometry, request).map_err(|fault| located(geometry, fault))?;
    Ok(Plan { makeup: makeup(geometry), estimate: sized.estimate, on_the_way: sized.on_the_way, thinnest: sized.thinnest })
}

/// About how many hexahedra and wedges of a size solids get that can be swept, or infinitely many if that can't be known
pub fn count(geometry: &dyn Geometry, size: f64) -> f64 {
    plan(geometry, &Request { filling: Filling::HexesAndWedges, ..Request::new(size) }).map_or(f64::INFINITY, |plan| plan.estimate)
}

/// Meshes solids with tetrahedra or hexahedra, and sheets and wires with shells and beams. The same model and request give the same mesh.
pub fn mesh(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    pieces::mesh(geometry, request).map_err(|fault| located(geometry, fault))
}

/// Meshes every body of the model with tetrahedra.
pub fn mesh_solids(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let bodies = &geometry.topology().bodies;
    if let Some(body) = bodies.ids().find(|&body| bodies[body].kind != BodyKind::Solid) {
        let detail = String::from("only solids can be meshed with tetrahedra, and this body is a sheet or a wire");
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
    }
    pieces::mesh(geometry, &Request { filling: Filling::Tets, fillings: Vec::new(), ..request.clone() })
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
    survey::survey(geometry, &Wishes { limit: SURELY * request.limit as f64, ..request.wishes.clone() })
}

/// With room for the points of the request
fn frame(geometry: &dyn Geometry, request: &Request) -> Result<Frame, Fault> {
    let [low, high] = request.points.iter().fold(geometry.bounds(), |[low, high], point| {
        [[0, 1, 2].map(|k| low[k].min(point.at[k])), [0, 1, 2].map(|k| high[k].max(point.at[k]))]
    });
    match request.order {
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
