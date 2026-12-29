//! Bodies of several families in one mesh. `docs/algorithms/mixed.md` describes the way.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use arena::Id;
use fault::{BAD_REQUEST, Fault, NOT_SUPPORTED, Subject};
use geom_api::{Body, BodyKind, CurvePoint, Edge, Face, Geometry, SurfacePoint, View};
use geom_api::vector::Vector;
use high_order::{Given, Outcome};
use mesh_core::{Entity, Mesh, Section};
use mesh_hex::Sweep;
use mesh_tet::{TOO_MANY, Volume};
use size_field::Sizes;
use survey::{Survey, Thinnest, Wishes};

use crate::{Clock, Filling, Made, Request, SURELY, WRONG_SECTION, bricks, check_sections, closeness, frame, look, sheets, solids, too_many};

/// What a group of bodies is meshed with, in the order in which that is done
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// First, since they leave the least choice
    Hexes,
    /// Hexahedra in rows, and tetrahedra between them
    Mostly,
    Tets,
    /// Shells and beams
    Thin,
}

/// `combine` makes one element of about so many tetrahedra, counting those that are left.
const ON_THE_WAY: f64 = 3.5;

const FAMILIES: [Family; 4] = [Family::Hexes, Family::Mostly, Family::Tets, Family::Thin];

struct Group<'a> {
    family: Family,
    view: View<'a>,
    /// For hexahedra
    sweeps: Vec<Sweep>,
}

/// The sizes for all, and about how many elements there will be
pub(crate) struct Sized<'a> {
    groups: Vec<Group<'a>>,
    has_wedges: bool,
    sizes: Survey<'a>,
    /// Those of sheets and wires, if they are others
    coarse: Option<Survey<'a>>,
    pub estimate: f64,
    pub on_the_way: f64,
    pub thinnest: Option<Thinnest>,
}

/// The sizes of a whole model for a view of it
struct Local<'a> {
    sizes: &'a dyn Sizes,
    view: &'a View<'a>,
}

impl Sizes for Local<'_> {
    fn at(&self, point: Vector) -> f64 {
        self.sizes.at(point)
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.sizes.on_edge(self.view.edge(edge), at)
    }

    fn on_face(&self, face: Id<Face>, at: &SurfacePoint) -> f64 {
        self.sizes.on_face(self.view.face(face), at)
    }

    fn along_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.sizes.along_edge(self.view.edge(edge), at)
    }
}

/// How each body is meshed, and whether hexahedra may leave places to wedges
fn families(geometry: &dyn Geometry, request: &Request) -> Result<(Vec<Family>, bool), Fault> {
    let bodies = &geometry.topology().bodies;
    let mut wedges: Option<bool> = None;
    let mut families = Vec::new();
    for body in bodies.ids() {
        if bodies[body].kind != BodyKind::Solid {
            if request.fillings.iter().any(|own| own.0 == body) {
                return Err(Fault::new(BAD_REQUEST, Subject::Body(body.number()), String::from("it isn't a solid, so nothing can fill it")));
            }
            families.push(Family::Thin);
            continue;
        }
        let filling = request.filling_of(body);
        if filling == Filling::Tets || filling == Filling::Mostly {
            families.push(if filling == Filling::Tets { Family::Tets } else { Family::Mostly });
            continue;
        }
        let has_wedges = filling == Filling::HexesAndWedges;
        if wedges.is_some_and(|known| known != has_wedges) {
            let detail = String::from("some bodies may have wedges beside hexahedra and others not, and that can't be done in one model");
            return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
        }
        wedges = Some(has_wedges);
        families.push(Family::Hexes);
    }
    Ok((families, wedges.unwrap_or(false)))
}

/// The request with entities of a view in place of the whole model's
fn on_view(request: &Request, view: &View) -> Request {
    let faces = request.faces.iter().filter_map(|(face, section, material)| Some((view.own_face(*face)?, section.clone(), *material)));
    let edges = request.edges.iter().filter_map(|(edge, section, material)| Some((view.own_edge(*edge)?, section.clone(), *material)));
    Request { faces: faces.collect(), edges: edges.collect(), ..request.clone() }
}

/// Finds out how everything is meshed, and with what sizes.
pub(crate) fn sized<'a>(geometry: &'a dyn Geometry, request: &Request) -> Result<Sized<'a>, Fault> {
    let (families, has_wedges) = families(geometry, request)?;
    check_sections(geometry, request)?;
    let mut request = request.clone();
    request.wishes.places.extend(mesh_mixed::link_sizes(geometry, &request.links, &|entity| request.section_of(entity))?);
    let request = &request;
    let kinds: Vec<usize> = families.iter().map(|family| *family as usize).collect();
    let mut groups = Vec::new();
    for (kind, bodies) in mesh_mixed::groups(geometry, &kinds, &request.ties, &request.loose) {
        let mut group = Group { family: FAMILIES[kind], view: View::new(geometry, &bodies), sweeps: Vec::new() };
        if group.family == Family::Hexes {
            group.sweeps = mesh_hex::sweeps(&group.view, request.wishes.size).map_err(|fault| group.view.told(fault))?;
        }
        groups.push(group);
    }
    let has_solids = families.iter().any(|family| *family != Family::Thin);
    let is_flat = |section: &Section| !matches!(section, Section::Solid | Section::Shell { .. });
    if let Some(own) = request.faces.iter().find(|own| has_solids && is_flat(&own.1)) {
        let detail = String::from("solids are in space, and this face has a section for 2D elements");
        return Err(Fault::new(WRONG_SECTION, Subject::Face(own.0.number()), detail));
    }
    let of = |family: Family| -> Vec<Id<Body>> { geometry.topology().bodies.ids().filter(|body| families[body.index()] == family).collect() };
    let (swept, in_rows) = (of(Family::Hexes), of(Family::Mostly));
    let (mut faces, mut edges) = (Vec::new(), Vec::new());
    for group in groups.iter().filter(|group| group.family == Family::Hexes) {
        let own = mesh_hex::layered(&group.view, &group.sweeps);
        faces.extend(own.0.into_iter().map(|face| group.view.face(face)));
        edges.extend(own.1.into_iter().map(|edge| group.view.edge(edge)));
    }
    let look_with = |wishes: Wishes| look(geometry, &Request { wishes, ..request.clone() });
    let has_thin = families.contains(&Family::Thin);
    let is_all_thin = !has_solids;
    let coarse = if has_thin { sheets::coarse_wishes(request)? } else { None };
    let layered = |wishes: Wishes| Wishes { layered: (faces.clone(), edges.clone()), swept: swept.clone(), in_rows: in_rows.clone(), ..wishes };
    let (sizes, coarse) = match coarse {
        Some(wishes) if is_all_thin => (look_with(wishes)?, None),
        Some(wishes) => {
            let both = [layered(request.wishes.clone()), layered(wishes)];
            let mut found = crew::try_map(both.len(), &|number| look_with(both[number].clone()))?;
            let coarse = found.pop();
            (found.remove(0), coarse)
        }
        None => (look_with(layered(request.wishes.clone()))?, None),
    };
    let mut estimate = sizes.in_solids;
    for group in groups.iter().filter(|group| group.family == Family::Hexes) {
        let triangles: Vec<f64> = group.view.topology().faces.ids().map(|face| sizes.on_faces[group.view.face(face).index()]).collect();
        let own = mesh_hex::estimate(&group.view, &Local { sizes: &sizes, view: &group.view }, &group.sweeps, bricks::options(request, has_wedges), &triangles);
        estimate += own.map_err(|fault| group.view.told(fault))?;
    }
    if has_thin {
        estimate += sheets::estimate(coarse.as_ref().unwrap_or(&sizes), request.cells);
    }
    let thinnest = sizes.thinnest;
    if estimate > SURELY * request.limit as f64 {
        return Err(too_many(estimate, thinnest.filter(|_| families.iter().any(|family| [Family::Tets, Family::Mostly].contains(family))), request.limit));
    }
    let on_the_way = if families.contains(&Family::Mostly) { ON_THE_WAY * sizes.in_solids } else { 0.0 };
    if on_the_way > SURELY * request.limit as f64 {
        let detail = format!(
            "about {:.1e} elements would be needed, made of {:.1e} tetrahedra, and the limit of {} is for these too",
            estimate, on_the_way, request.limit
        );
        return Err(Fault::new(TOO_MANY, Subject::Request, detail));
    }
    for group in &groups {
        let sizes = coarse.as_ref().filter(|_| group.family == Family::Thin).unwrap_or(&sizes);
        mesh_line::check_lengths(&group.view, &Local { sizes, view: &group.view }).map_err(|fault| group.view.told(fault))?;
    }
    Ok(Sized { groups, has_wedges, sizes, coarse, estimate, on_the_way, thinnest })
}

/// What was meshed at one go each time, from which the mesh can be made again
pub struct Pieces(Vec<Piece>);

struct Piece {
    bodies: Vec<Id<Body>>,
    /// None if it is all of the whole mesh
    mesh: Option<Mesh>,
    /// For tetrahedra, from which their mesh can be made again
    volume: Option<Volume>,
    /// With the piece's own nodes
    curved: Option<Outcome>,
    /// The nodes of the whole mesh that were there before the piece
    same: BTreeMap<u32, u32>,
    /// The whole mesh's number of each of its nodes, or none if they are the same
    numbers: Vec<u32>,
}

/// Adds a piece to the whole mesh.
fn put(whole: &mut Mesh, view: &View, piece: &mut Piece) {
    if let Some(mesh) = &piece.mesh {
        piece.numbers = whole.append_onto(mesh, &|entity| named(view, entity), &piece.same);
    }
}

/// Meshes all bodies.
pub(crate) fn mesh(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let mut clock = Clock::new();
    crew::begin("the sizes of the elements");
    let sized = sized(geometry, request)?;
    clock.done("sizes");
    let frame = frame(geometry, request)?;
    let mut whole = Mesh::new(frame.clone());
    let mut pieces: Vec<Piece> = Vec::new();
    while pieces.len() < sized.groups.len() {
        let next = apart(&sized.groups[pieces.len()..]);
        let made = crew::map(next.len(), &|number| {
            let Group { family, view, sweeps } = &next[number];
            let mut clock = Clock::new();
            let piece = one_piece(&sized, *family, view, sweeps, &whole, request, &mut clock).map_err(|fault| view.told(fault));
            (piece, clock.steps)
        });
        for ((piece, steps), group) in made.into_iter().zip(next) {
            let mut piece = piece?;
            clock.steps.extend(steps);
            if sized.groups.len() == 1 {
                whole = piece.mesh.take().unwrap_or(whole);
            } else {
                put(&mut whole, &group.view, &mut piece);
            }
            pieces.push(piece);
            if whole.element_count() > request.limit {
                let detail = format!("the mesh has {} elements or more, and the limit is {}", whole.element_count(), request.limit);
                return Err(Fault::new(TOO_MANY, Subject::Request, detail));
            }
        }
    }
    clock.last = Instant::now();
    let mut made = Made { mesh: whole, estimate: sized.estimate, thinnest: sized.thinnest, curved: None, furthest: None, overlaps: Vec::new(), steps: Vec::new(), pieces: Pieces(pieces) };
    made.finish(geometry, request)?;
    clock.done("elements");
    made.steps = clock.steps;
    Ok(made)
}

/// The first groups up to one that has a face, an edge or a vertex in common with one before it, and has to wait for the mesh there
fn apart<'a, 'b>(groups: &'b [Group<'a>]) -> &'b [Group<'a>] {
    let mut taken: BTreeSet<Entity> = BTreeSet::new();
    let count = groups.iter().take_while(|group| {
        let (view, all) = (&group.view, group.view.topology());
        let faces = all.faces.ids().map(|face| Entity::Face(view.face(face).number()));
        let edges = all.edges.ids().map(|edge| Entity::Edge(view.edge(edge).number()));
        let own: Vec<Entity> = faces.chain(edges).chain(all.vertices.ids().map(|vertex| Entity::Vertex(view.vertex(vertex).number()))).collect();
        let is_apart = !own.iter().any(|entity| taken.contains(entity));
        taken.extend(own);
        is_apart
    }).count();
    &groups[..count]
}

/// Meshes the bodies of one group, beside what there is of the whole mesh.
fn one_piece(sized: &Sized, family: Family, view: &View, sweeps: &[Sweep], whole: &Mesh, request: &Request, clock: &mut Clock) -> Result<Piece, Fault> {
    let sizes = match &sized.coarse {
        Some(coarse) if family == Family::Thin => coarse,
        _ => &sized.sizes,
    };
    let sizes = Local { sizes, view };
    let bodies = view.topology().bodies.ids().map(|body| view.body(body)).collect();
    let mut piece = Piece { bodies, mesh: None, volume: None, curved: None, same: BTreeMap::new(), numbers: Vec::new() };
    let mut mesh = match family {
        Family::Hexes => {
            let triangles: Vec<f64> = view.topology().faces.ids().map(|face| sized.sizes.on_faces[view.face(face).index()]).collect();
            crew::begin("hexahedra and wedges");
            let (mesh, curved) = bricks::fill(view, &sizes, whole.frame.clone(), request, sized.has_wedges, sweeps, &triangles)?;
            piece.curved = curved;
            clock.done("sweeps");
            mesh
        }
        Family::Mostly | Family::Tets => {
            let (volume, mut taken) = solids::fill(view, &sizes, whole.frame.clone(), request, family == Family::Mostly, whole, clock)?;
            piece.same = std::mem::take(&mut taken.nodes);
            crew::begin("the nodes of the tetrahedra");
            let (mesh, curved) = solids::elements(view, &volume, request, &[])?;
            let mesh = if volume.skin.pairs.is_empty() { mesh } else { mesh_mixed::pyramids(&mesh, &volume.skin.pairs)? };
            (piece.volume, piece.curved) = (Some(volume), curved);
            mesh
        }
        Family::Thin => {
            let (mesh, curved) = sheets::cover(view, &sizes, whole.frame.clone(), &on_view(request, view), clock)?;
            piece.curved = curved;
            mesh
        }
    };
    mesh.materials = request.materials.clone();
    piece.mesh = Some(mesh);
    Ok(piece)
}

impl Made {
    /// Gives the whole mesh what belongs to no piece alone, and finds its nodes to be on the geometry.
    fn finish(&mut self, geometry: &dyn Geometry, request: &Request) -> Result<(), Fault> {
        self.curved = None;
        for piece in &self.pieces.0 {
            let Some(own) = &piece.curved else { continue };
            let all = self.curved.get_or_insert_with(|| Outcome { evenness: f64::INFINITY, ..Outcome::default() });
            all.moves += own.moves;
            all.evenness = all.evenness.min(own.evenness);
            all.given.extend(own.given.iter().map(|given| Given { node: piece.numbers.get(given.node as usize).copied().unwrap_or(given.node), ..*given }));
        }
        let given: Vec<(u32, f64)> = self.curved.iter().flat_map(|outcome| &outcome.given).map(|given| (given.node, given.distance)).collect();
        self.furthest = fit::check(geometry, &self.mesh, closeness(geometry, &self.mesh), &given)?;
        request.give_to(geometry, &mut self.mesh)?;
        let loose: Vec<u32> = request.loose.iter().map(|body| body.number()).collect();
        self.overlaps = mesh_mixed::overlaps(&self.mesh, &loose);
        self.mesh.overlaps = self.overlaps.iter().map(|own| own.bodies).collect();
        Ok(())
    }

    /// Makes the elements again, with the middle nodes of some sides closer to the straight ones. `asked` has each side as often as it
    /// is to give way. Only tetrahedra need that.
    pub fn straighten(&mut self, geometry: &dyn Geometry, request: &Request, asked: &[[u32; 2]]) -> Result<(), Fault> {
        let is_one = self.pieces.0.len() == 1;
        let mut whole = Mesh::new(self.mesh.frame.clone());
        for piece in &mut self.pieces.0 {
            let view = View::new(geometry, &piece.bodies);
            if let Some(volume) = &piece.volume {
                let own: BTreeMap<u32, u32> = piece.numbers.iter().enumerate().map(|(own, &node)| (node, own as u32)).collect();
                let sides: Vec<[u32; 2]> = if is_one {
                    asked.to_vec()
                } else {
                    asked.iter().filter_map(|[a, b]| Some([*own.get(a)?, *own.get(b)?])).collect()
                };
                let (mut mesh, curved) = solids::elements(&view, volume, request, &sides).map_err(|fault| view.told(fault))?;
                mesh.materials = request.materials.clone();
                piece.curved = curved;
                if is_one {
                    self.mesh = mesh;
                    return self.finish(geometry, request);
                }
                piece.mesh = Some(mesh);
            }
            put(&mut whole, &view, piece);
        }
        if !is_one {
            self.mesh = whole;
            self.finish(geometry, request)?;
        }
        Ok(())
    }
}

/// An entity of a view as one of the whole model
fn named(view: &View, entity: Entity) -> Entity {
    match entity {
        Entity::Body(own) => Entity::Body(view.body(Id::new(own as usize)).number()),
        Entity::Face(own) => Entity::Face(view.face(Id::new(own as usize)).number()),
        Entity::Back(own) => Entity::Back(view.face(Id::new(own as usize)).number()),
        Entity::Edge(own) => Entity::Edge(view.edge(Id::new(own as usize)).number()),
        Entity::Vertex(own) => Entity::Vertex(view.vertex(Id::new(own as usize)).number()),
    }
}
