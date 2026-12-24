//! Shells on sheets and beams on wires. `docs/algorithms/sheet-mesh.md` describes the method.

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use fit::Furthest;
use geom_api::vector::{add, between, cross, distance, dot, scale, sub};
use geom_api::{BodyKind, Edge, Face, Geometry};
use high_order::{Given, Outcome};
use mesh_core::{Corner, Entity, Joint, Mesh, Region, Section, Segment, Shape};
use mesh_tet::TOO_MANY;
use skin::{Middles, Skin, Spot};
use survey::{BAD_WISH, Survey, Wishes};

use crate::{Cells, Clock, Made, Order, Request, closeness, frame, look};

/// Nobody said how thick a face is, or what section a beam has.
pub const NO_SECTION: Reason = Reason("no-section");
/// Elements in space, in a plane and around an axis can't be in one mesh.
pub const WRONG_SECTION: Reason = Reason("wrong-section");
/// A face for 2D elements isn't in the one plane that they all lie in.
pub const OFF_PLANE: Reason = Reason("off-plane");
/// A face that turns around the axis goes to its other side.
pub const BEHIND_AXIS: Reason = Reason("behind-axis");

/// How many elements a mesh of mostly quadrilaterals has for one of triangles with the same sizes
const PER_TRIANGLE: f64 = 0.5;

/// The most that a side of the coarse mesh turns, in degrees
const MOST_TURN: f64 = 60.0;

/// Twice the sizes, for a mesh whose sides are cut in two
fn coarse(wishes: &Wishes) -> Result<Wishes, Fault> {
    if !(2.0 * wishes.turn <= MOST_TURN) {
        let detail = format!("sides of quadrilaterals alone may turn by {} degrees at most, and {} are asked for", MOST_TURN / 2.0, wishes.turn);
        return Err(Fault::new(BAD_WISH, Subject::Request, detail));
    }
    Ok(Wishes {
        size: 2.0 * wishes.size,
        smallest: 2.0 * wishes.smallest,
        turn: 2.0 * wishes.turn,
        across: if wishes.across > 1.0 { wishes.across / 2.0 } else { wishes.across },
        faces: wishes.faces.iter().map(|&(face, size)| (face, 2.0 * size)).collect(),
        edges: wishes.edges.iter().map(|&(edge, size)| (edge, 2.0 * size)).collect(),
        vertices: wishes.vertices.iter().map(|&(vertex, size)| (vertex, 2.0 * size)).collect(),
        ..wishes.clone()
    })
}

/// What an entity has besides its shape
#[derive(Clone, Copy)]
struct Tags<'a> {
    body: u32,
    /// Whether its elements run as the geometry does
    is_along: bool,
    section: &'a Section,
    material: u32,
}

/// The sizes, with twice of them if all sides are cut in two later, and how many elements to expect
pub(crate) fn sized<'a>(geometry: &'a dyn Geometry, request: &Request) -> Result<(Survey<'a>, f64), Fault> {
    let is_halved = request.cells == Cells::Quads;
    let sizes = if is_halved { look(geometry, &Request { wishes: coarse(&request.wishes)?, ..request.clone() })? } else { look(geometry, request)? };
    let beams = sizes.estimate - sizes.on_sheets;
    let estimate = match request.cells {
        Cells::Triangles => beams + sizes.on_sheets,
        Cells::MostlyQuads => beams + PER_TRIANGLE * sizes.on_sheets,
        Cells::Quads => 2.0 * beams + 4.0 * PER_TRIANGLE * sizes.on_sheets,
    };
    Ok((sizes, estimate))
}

/// Meshes every sheet of the model with shells, and every wire with beams. The same model and request give the same mesh.
pub fn mesh_sheets(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let (faces, edges) = tags(geometry, request)?;
    let mut clock = Clock::new();
    let (sizes, estimate) = sized(geometry, request)?;
    clock.done("sizes");
    let mut skin = Skin::new(frame(geometry, request.order)?);
    if request.cells == Cells::Triangles {
        mesh_line::mesh_edges(geometry, &sizes, &mut skin)?;
        mesh_surface::mesh_faces(geometry, &sizes, &mut skin)?;
    } else {
        mesh_line::mesh_edges_alike(geometry, &sizes, &mut skin, &mesh_surface::alike(geometry))?;
        mesh_surface::mesh_faces_with_quads(geometry, &sizes, &mut skin)?;
    }
    if request.cells == Cells::Quads {
        skin = skin.halved(geometry)?;
    }
    clock.done("surfaces");
    let count = skin.triangles.len() + skin.quads.len() + skin.segments.iter().filter(|segment| edges[segment.edge.index()].is_some()).count();
    if count > request.limit {
        let detail = format!("the mesh has {} elements, and the limit is {}", count, request.limit);
        return Err(Fault::new(TOO_MANY, Subject::Request, detail));
    }
    let truth = skin.middles(geometry)?;
    let own = match request.order {
        Order::First => None,
        Order::Second => Some(high_order::thin_middles(&skin, &truth, request.give)?),
    };
    let (mesh, given) = elements(geometry, &skin, &truth, own.as_ref().map(|own| (&own.0, &own.1[..])), &faces, &edges, request)?;
    check_plane(&mesh)?;
    let curved = own.map(|(_, _, evenness)| Outcome { moves: 0, given, evenness });
    let given: Vec<(u32, f64)> = curved.iter().flat_map(|outcome| &outcome.given).map(|given| (given.node, given.distance)).collect();
    let furthest: Option<Furthest> = fit::check(geometry, &mesh, closeness(geometry, &mesh), &given)?;
    clock.done("elements");
    Ok(Made { mesh, estimate, thinnest: None, curved, furthest, filled: None, steps: clock.steps })
}

/// What each face and each edge gets, or None for edges without beams
fn tags<'a>(geometry: &dyn Geometry, request: &'a Request) -> Result<(Vec<Tags<'a>>, Vec<Option<Tags<'a>>>), Fault> {
    let topology = geometry.topology();
    let mut faces: Vec<Option<Tags>> = vec![None; topology.faces.len()];
    let mut edges: Vec<Option<Tags>> = vec![None; topology.edges.len()];
    let missing = |subject: Subject, name: &str, what: &str| Fault::new(NO_SECTION, subject, format!("{} has no {}", name, what));
    // Where elements with a section live. All have to live in the same place.
    let world = |section: &Section| match section {
        Section::Axisymmetric => "around an axis",
        Section::PlaneStress { .. } | Section::PlaneStrain { .. } => "in a plane",
        _ => "in space",
    };
    let mut worlds: Option<&str> = None;
    let mut live = |subject: Subject, name: &str, section: &Section| {
        let own = world(section);
        let first = *worlds.get_or_insert(own);
        let detail = || format!("elements {} and others {} can't be in one mesh, and {} has the latter", first, own, name);
        if first == own { Ok(()) } else { Err(Fault::new(WRONG_SECTION, subject, detail())) }
    };
    for body in topology.bodies.ids() {
        if topology.bodies[body].kind == BodyKind::Solid {
            let detail = String::from("only sheets and wires can be meshed with shells and beams, and this body is a solid");
            return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
        }
        for side in topology.bodies[body].shells.iter().flat_map(|&shell| &topology.shells[shell].faces) {
            let (subject, name) = (Subject::Face(side.face.number()), &topology.faces[side.face].name);
            let is_flat = |section: &Section| !matches!(section, Section::Solid | Section::Beam { .. } | Section::Truss { .. });
            let own = request.faces.iter().rev().find(|own| own.0 == side.face && is_flat(&own.1));
            let Some((_, section, material)) = own else { return Err(missing(subject, name, "thickness")) };
            live(subject.clone(), name, section)?;
            // 2D elements turn as seen from above, whatever the body says.
            let is_along = if matches!(section, Section::Shell { .. }) {
                side.is_outward
            } else {
                let ranges = geometry.face_range(side.face);
                geometry.on_face(side.face, ranges.map(|range| (range.low + range.high) / 2.0)).normal[2] > 0.0
            };
            let tags = Tags { body: body.number(), is_along, section, material: *material };
            if faces[side.face.index()].replace(tags).is_some() {
                return Err(Fault::new(NOT_SUPPORTED, subject, format!("{} belongs to two sheets", name)));
            }
        }
        for &edge in &topology.bodies[body].edges {
            let (subject, name) = (Subject::Edge(edge.number()), &topology.edges[edge].name);
            let is_beam = |section: &Section| matches!(section, Section::Beam { .. } | Section::Truss { .. });
            let own = request.edges.iter().rev().find(|own| own.0 == edge && is_beam(&own.1));
            let Some((_, section, material)) = own else { return Err(missing(subject, name, "section of a beam")) };
            live(subject.clone(), name, section)?;
            let tags = Tags { body: body.number(), is_along: true, section, material: *material };
            if edges[edge.index()].replace(tags).is_some() {
                return Err(Fault::new(NOT_SUPPORTED, subject, format!("{} belongs to two wires", name)));
            }
        }
    }
    let own = |face: Id<Face>| {
        let detail = || String::from("the face belongs to no body");
        faces[face.index()].ok_or_else(|| Fault::new(INTERNAL, Subject::Face(face.number()), detail()))
    };
    Ok((topology.faces.ids().map(own).collect::<Result<Vec<Tags>, Fault>>()?, edges))
}

/// Whether the faces for 2D elements lie where those can be. The checker would notice it too, but the drawing or the job is wrong then, not the mesh.
fn check_plane(mesh: &Mesh) -> Result<(), Fault> {
    let mut height = None;
    let mut off: Option<(f64, Fault)> = None;
    for block in mesh.blocks() {
        for element in 0..block.len() {
            let region = &mesh.regions[block.region(element) as usize];
            let section = &mesh.sections[region.section as usize];
            let Entity::Face(face) = region.entity else { continue };
            if matches!(section, Section::Shell { .. }) {
                continue;
            }
            for &node in block.nodes(element) {
                let at = mesh.position(node);
                let height = *height.get_or_insert(mesh.nodes()[node as usize].z());
                let by = (mesh.nodes()[node as usize].z() - height).unsigned_abs() as f64 * mesh.frame.step();
                let (by, reason, detail) = if by > 0.0 {
                    (by, OFF_PLANE, "2D elements lie in one plane with the same z, and this face goes")
                } else if *section == Section::Axisymmetric && at[0] < -mesh.frame.step() {
                    (-at[0], BEHIND_AXIS, "x is the radius of a face that turns around the axis of y, and this face goes")
                } else {
                    continue;
                };
                if off.as_ref().is_none_or(|worst| by > worst.0) {
                    let detail = format!("{} {:.3e} {}", detail, by, if reason == OFF_PLANE { "out of it" } else { "to the other side" });
                    off = Some((by, Fault::new(reason, Subject::Face(face), detail).at(at)));
                }
            }
        }
    }
    off.map_or(Ok(()), |(_, fault)| Err(fault))
}

/// The nodes of an element with the middles of its sides, if it has any
struct Nodes<'a> {
    middles: Option<&'a Middles>,
    known: BTreeMap<[u32; 2], u32>,
}

impl Nodes<'_> {
    /// Of a polygon, or of a line if `is_line`
    fn of(&mut self, mesh: &mut Mesh, corners: &[u32], is_line: bool) -> Result<Vec<u32>, Fault> {
        let mut nodes = corners.to_vec();
        let Some(middles) = self.middles else { return Ok(nodes) };
        for k in 0..if is_line { 1 } else { corners.len() } {
            let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
            let side = [a.min(b), a.max(b)];
            let node = match self.known.get(&side) {
                Some(&node) => node,
                None => {
                    let node = mesh.add_node(mesh.frame.snap(middles.get(a, b))?);
                    self.known.insert(side, node);
                    node
                }
            };
            nodes.push(node);
        }
        Ok(nodes)
    }
}

/// The mesh of a skin and the middle nodes that gave way. `own` has the middles that the elements use and how far some of them are off.
fn elements(
    geometry: &dyn Geometry, skin: &Skin, truth: &Middles, own: Option<(&Middles, &[([u32; 2], f64)])>, faces: &[Tags], edges: &[Option<Tags>],
    request: &Request,
) -> Result<(Mesh, Vec<Given>), Fault> {
    let topology = geometry.topology();
    let mut mesh = Mesh::new(skin.frame.clone());
    mesh.materials = request.materials.clone();
    mesh.groups = request.groups.clone();
    skin.nodes.iter().for_each(|&node| {
        mesh.add_node(node);
    });
    let mut region = |entity: Entity, tags: &Tags| {
        let section = mesh.add_section(tags.section.clone());
        mesh.add_region(Region { body: tags.body, entity, material: tags.material, section })
    };
    let of_faces: Vec<u32> = topology.faces.ids().map(|face| region(Entity::Face(face.number()), &faces[face.index()])).collect();
    let of_edges: Vec<Option<u32>> =
        topology.edges.ids().map(|edge| edges[edge.index()].as_ref().map(|tags| region(Entity::Edge(edge.number()), tags))).collect();

    let is_second = request.order == Order::Second;
    let mut nodes = Nodes { middles: own.map(|own| own.0), known: BTreeMap::new() };
    let mut add = |mesh: &mut Mesh, corners: &[u32], face: Id<Face>| {
        looks_along(geometry, skin, face, corners)?;
        let mut corners = corners.to_vec();
        if !faces[face.index()].is_along {
            corners.reverse();
        }
        let shape = match (corners.len(), is_second) {
            (3, false) => Shape::Tri3,
            (3, true) => Shape::Tri6,
            (_, false) => Shape::Quad4,
            (_, true) => Shape::Quad8,
        };
        let nodes = nodes.of(mesh, &corners, false)?;
        mesh.add_element(shape, &nodes, of_faces[face.index()]);
        Ok(())
    };
    for triangle in &skin.triangles {
        add(&mut mesh, &triangle.nodes, triangle.face)?;
    }
    for quad in &skin.quads {
        add(&mut mesh, &quad.nodes, quad.face)?;
    }
    for segment in &skin.segments {
        if let Some(region) = of_edges[segment.edge.index()] {
            let nodes = nodes.of(&mut mesh, &segment.nodes, true)?;
            mesh.add_element(if is_second { Shape::Line3 } else { Shape::Line2 }, &nodes, region);
        }
        mesh.segments.push(Segment { edge: segment.edge.number(), nodes: segment.nodes });
    }
    for (node, spot) in skin.spots.iter().enumerate() {
        if let Spot::Vertex(vertex) = spot {
            mesh.corners.push(Corner { vertex: vertex.number(), node: node as u32 });
        }
    }
    mesh.joints = joints(geometry, faces);
    mesh.measures = skin.measures(geometry, truth, nodes.middles);
    let beams: Vec<Id<Edge>> = topology.edges.ids().filter(|edge| edges[edge.index()].is_some()).collect();
    mesh.measures.extend(skin.lengths(geometry, truth, nodes.middles, &beams)?);
    let mut given = Vec::new();
    for &(side, _) in own.map_or(&[][..], |own| own.1) {
        let node = nodes.known[&side];
        let at = mesh.position(node);
        given.push(Given { node, distance: distance(at, truth.get(side[0], side[1])), at });
    }
    given.sort_by_key(|given| given.node);
    Ok((mesh, given))
}

/// The faces at each edge, by the loops of the geometry and not by the mesh
fn joints(geometry: &dyn Geometry, faces: &[Tags]) -> Vec<Joint> {
    let topology = geometry.topology();
    let mut joints: Vec<Joint> = topology.edges.ids().map(|edge| Joint { edge: edge.number(), sides: Vec::new() }).collect();
    for face in topology.faces.ids() {
        for step in topology.faces[face].loops.iter().flat_map(|ring| &ring.edges) {
            joints[step.edge.index()].sides.push((face.number(), step.is_forward == faces[face.index()].is_along));
        }
    }
    joints
}

/// Whether an element of the skin looks the same way as the face below it
fn looks_along(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, corners: &[u32]) -> Result<(), Fault> {
    let at: Vec<_> = corners.iter().map(|&node| skin.position(node)).collect();
    let normal = if at.len() == 3 { cross(sub(at[1], at[0]), sub(at[2], at[0])) } else { cross(sub(at[2], at[0]), sub(at[3], at[1])) };
    let middle = scale(at.iter().fold([0.0; 3], |sum, &at| add(sum, at)), 1.0 / at.len() as f64);
    // Not at a corner itself, since the tip of a cone has no normal
    let is_along = at.iter().all(|&corner| {
        let uv = geometry.project_to_face(face, between(corner, middle, 0.5)).uv;
        dot(geometry.on_face(face, uv).normal, normal) > 0.0
    });
    if is_along {
        return Ok(());
    }
    let detail = String::from("an element looks the other way than the surface below it");
    Err(Fault::new(INTERNAL, Subject::Face(face.number()), detail).at(middle))
}
