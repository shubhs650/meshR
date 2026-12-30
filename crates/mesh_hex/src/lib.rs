//! Fills solids with hexahedra by sweeping. `docs/algorithms/sweep.md` describes the method and its limits.

mod arc;
mod columns;
mod counts;
mod faces;
mod graft;
mod layers;
mod opposite;
mod relax;
mod rough;
mod spread;
mod strain;
mod sweep;
mod turn;
mod view;
mod wall;
mod wrap;

pub use counts::{COUNTS_DISAGREE, VERTICES_DISAGREE};
pub use graft::{Graft, OUTLINE_WITHOUT_ROOM};
pub use layers::ENDS_DISAGREE;
pub use opposite::Line;
pub use sweep::{Band, Lack, NOT_SWEPT, Pair, Rim, Steps, Sweep, missing, sweep};
pub use turn::{Missing, Turn};
pub use wall::{Rise, Wall};

use std::collections::{BTreeMap, BTreeSet, HashMap};

use arena::Id;
use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::vector::{Vector, between, distance};
use geom_api::{Body, Edge, Face, Geometry};
use mesh_core::{Corner, Entity, Facet, Frame, Mesh, Region, Section, Segment, Shape};
use mesh_surface::{BEGINS, Begin, Outline};
use size_field::Sizes;
use skin::{Middles, Skin, Spot};

use layers::{Brick, Filled};
use relax::Worst;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The least number of layers between the source and the target of a body
    pub through: usize,
    /// Whether wedges may stay where a source isn't covered by quadrilaterals alone
    pub has_wedges: bool,
    pub is_second_order: bool,
}

/// About how many elements a mesh will have. `triangles` is how many each face would have.
pub fn estimate(geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], options: Options, triangles: &[f64]) -> Result<f64, Fault> {
    faces::estimate(geometry, sizes, sweeps, options.through, options.has_wedges, triangles)
}

/// The mesh of all bodies, with the material and the groups still to be set
pub struct Swept {
    pub mesh: Mesh,
    pub skin: Skin,
    /// The middle nodes that aren't on the true curve or surface, how far each one is from its place there, and where it is
    pub given: Vec<(u32, f64, Vector)>,
    /// What the function that chose them says of how even the elements on the surface are
    pub evenness: f64,
}

/// The middles to use for the faces of a skin in place of the true ones, by how much each that gave way is off, by its side, and how even that leaves the
/// elements there
pub type Bent = (Middles, Vec<([u32; 2], f64)>, f64);

/// Two bodies are swept past a face that they share, and each needs its corners at other vertices.
pub const CORNERS_DISAGREE: Reason = Reason("corners-disagree");

/// Finds a way to sweep each body into elements of about some size, or says which one has none, or which two don't fit together.
pub fn sweeps(geometry: &dyn Geometry, size: f64) -> Result<Vec<Sweep>, Fault> {
    let sweeps = geometry.topology().bodies.ids().map(|body| sweep(geometry, body, size, Steps::Any)).collect::<Result<Vec<Sweep>, Fault>>()?;
    fit_together(geometry, &sweeps)?;
    Ok(sweeps)
}

/// Whether a face between two bodies that are both swept past it has the same four sides for both, whichever of them each one starts from. Its cells are in
/// rows and columns between these.
pub fn fit_together(geometry: &dyn Geometry, sweeps: &[Sweep]) -> Result<(), Fault> {
    let mut known: BTreeMap<Id<Face>, (BTreeSet<Vec<Id<Edge>>>, Id<Body>)> = BTreeMap::new();
    for sweep in sweeps {
        for band in sweep.bands() {
            let Outline::Corners(sides) = &band.outline else { continue };
            let sides: BTreeSet<Vec<Id<Edge>>> = sides.iter().map(|side| {
                let mut edges: Vec<Id<Edge>> = side.iter().map(|step| step.0).collect();
                edges.sort_unstable();
                edges
            }).collect();
            let (first, other) = known.entry(band.face).or_insert_with(|| (sides.clone(), sweep.body));
            if *first != sides {
                let [one, two] = [*other, sweep.body].map(|body| &geometry.topology().bodies[body].name);
                let detail = format!("{} and {} are swept past this face in different ways, and each needs its corners at other vertices", one, two);
                return Err(Fault::new(CORNERS_DISAGREE, Subject::Face(band.face.number()), detail));
            }
        }
    }
    Ok(())
}

/// The faces and edges whose numbers of cells don't depend on how narrow they are, for the sizes: those between the ends of sweeps, and ends that get
/// a net.
pub fn layered(geometry: &dyn Geometry, sweeps: &[Sweep]) -> (Vec<Id<Face>>, Vec<Id<Edge>>) {
    let bands = || sweeps.iter().flat_map(Sweep::bands);
    let mut faces: Vec<Id<Face>> = bands().map(|band| band.face).collect();
    let mut edges: Vec<Id<Edge>> = bands().filter_map(|band| match &band.outline {
        Outline::Corners([_, right, _, left]) => Some(right.iter().chain(left).map(|step| step.0).collect::<Vec<Id<Edge>>>()),
        Outline::Rings(_) => None,
    }).flatten().collect();
    let ends: BTreeSet<Id<Edge>> = sweeps.iter().flat_map(|sweep| &sweep.pairs).flat_map(|pair| pair.edges).collect();
    edges.retain(|edge| !ends.contains(edge));
    let nets = faces::nets(geometry, sweeps);
    edges.extend(nets.iter().flat_map(|&face| &geometry.topology().faces[face].loops).flat_map(|ring| &ring.edges).map(|step| step.edge));
    faces.extend(nets);
    faces.sort_unstable();
    faces.dedup();
    edges.sort_unstable();
    edges.dedup();
    (faces, edges)
}

/// Where the middle node of a side at an end of a sweep gave way, those of the sides above and below it on the faces around the sweep do the same, or
/// the layers between the ends would fold in its place.
fn alike(skin: &Skin, sweeps: &[Sweep], truth: &Middles, bent: Bent) -> Bent {
    let (mut middles, mut given, evenness) = bent;
    let around: BTreeSet<Id<Face>> = sweeps.iter().flat_map(Sweep::bands).map(|band| band.face).collect();
    let side = |a: u32, b: u32| [a.min(b), a.max(b)];
    let mut across: BTreeMap<[u32; 2], Vec<[u32; 2]>> = BTreeMap::new();
    for quad in skin.quads.iter().filter(|quad| around.contains(&quad.face)) {
        let [a, b, c, d] = quad.nodes;
        for [one, other] in [[side(a, b), side(c, d)], [side(b, c), side(d, a)]] {
            across.entry(one).or_default().push(other);
            across.entry(other).or_default().push(one);
        }
    }
    let mut at_ends: BTreeSet<[u32; 2]> = BTreeSet::new();
    let quads = skin.quads.iter().map(|quad| (quad.face, &quad.nodes[..]));
    for (face, nodes) in quads.chain(skin.triangles.iter().map(|triangle| (triangle.face, &triangle.nodes[..]))) {
        if !around.contains(&face) {
            at_ends.extend((0..nodes.len()).map(|k| side(nodes[k], nodes[(k + 1) % nodes.len()])));
        }
    }
    let straight = |[a, b]: [u32; 2]| between(skin.position(a), skin.position(b), 0.5);
    let bend = |side: [u32; 2]| distance(truth.get(side[0], side[1]), straight(side));
    // The part of its bend that each side keeps
    let mut kept: BTreeMap<[u32; 2], f64> = BTreeMap::new();
    let own = given.iter().map(|&([a, b], far)| (side(a, b), far)).filter(|(side, _)| at_ends.contains(side));
    let mut waiting: Vec<([u32; 2], f64)> = own.map(|(side, far)| (side, 1.0 - far / bend(side).max(f64::MIN_POSITIVE))).collect();
    while let Some((side, part)) = waiting.pop() {
        if kept.get(&side).is_some_and(|&kept| kept <= part) {
            continue;
        }
        kept.insert(side, part);
        waiting.extend(across.get(&side).into_iter().flatten().map(|&other| (other, part)));
    }
    let mut far: BTreeMap<[u32; 2], f64> = given.drain(..).map(|([a, b], far)| (side(a, b), far)).collect();
    for (side, part) in kept {
        let own = (1.0 - part) * bend(side);
        if own > far.get(&side).copied().unwrap_or(0.0) {
            middles.set(side[0], side[1], between(straight(side), truth.get(side[0], side[1]), part));
            far.insert(side, own);
        }
    }
    (middles, far.into_iter().collect(), evenness)
}

/// A corner this good isn't worth another try.
const GOOD: f64 = 0.7;
/// By how much a worst corner has to get better for another start of the rows
const BETTER: f64 = 0.01;
/// Corners that differ by less are the same.
const SAME: f64 = 2e-3;
/// How many times as many elements another start may give, since their size was asked for
const MORE: f64 = 1.1;
/// Larger meshes are made once.
const LARGE: usize = 50_000;

/// All elements, before they have numbers
struct Stage {
    skin: Skin,
    filled: Filled,
    /// The middles on the true surface, and those that are used
    truth: Middles,
    bent: Option<Bent>,
    /// The faces with cells in rows from their boundary, and the bodies that get the same cells
    free: Vec<(Id<Face>, BTreeSet<Id<Body>>)>,
}

impl Stage {
    fn worst(&self, bodies: &BTreeSet<Id<Body>>) -> Worst {
        Worst::of(&self.skin, &self.filled, self.bent.as_ref().map(|bent| &bent.0), &|brick| bodies.contains(&brick.body))
    }
}

/// Everything that `mesh` needs
struct Work<'a> {
    geometry: &'a dyn Geometry,
    sizes: &'a dyn Sizes,
    frame: Frame,
    sweeps: &'a [Sweep],
    options: Options,
    triangles: &'a [f64],
    bend: &'a (dyn Fn(&Skin, &Middles) -> Result<Bent, Fault> + Sync),
}

impl Work<'_> {
    /// Fills all bodies, with rows that begin where `begins` says for some faces.
    fn stage(&self, begins: &BTreeMap<Id<Face>, Begin>) -> Result<Stage, Fault> {
        let Work { geometry, sizes, sweeps, options, triangles, bend, .. } = *self;
        let mut faces = faces::mesh(geometry, sizes, self.frame.clone(), sweeps, options, triangles, begins)?;
        let mut truth = faces.skin.middles(geometry)?;
        let mut bent = if options.is_second_order { Some(alike(&faces.skin, sweeps, &truth, bend(&faces.skin, &truth)?)) } else { None };
        let own = bent.as_ref().map(|bent| &bent.0);
        let mut filled = layers::fill(geometry, &mut faces, sweeps, own)?;
        let mut skin = faces.skin;
        for sweep in sweeps.iter().filter(|sweep| !sweep.grafts.is_empty()) {
            graft::cap(&mut skin, &mut filled, sweep, &faces.caps, own)?;
        }
        for sweep in sweeps.iter().filter(|sweep| sweep.is_wrapped) {
            wrap::wrap(&mut skin, &mut filled, sweep.body, own)?;
        }
        relax::relax(geometry, &mut skin, &mut filled, bent.as_ref(), false)?;
        let still = options.is_second_order.then(|| (skin.clone(), filled.clone()));
        let moved = relax::relax(geometry, &mut skin, &mut filled, bent.as_ref(), true)?;
        if !moved.is_empty() {
            // Nodes on the surface have new places, so the middles there are others too, and only with these it shows whether elements of second order are better.
            let after = skin.middles(geometry)?;
            if let Some(before) = still {
                let given = bend(&skin, &after).map(|given| alike(&skin, sweeps, &after, given)).ok();
                let is_near = |brick: &Brick| brick.low.iter().chain(&brick.high).any(|node| moved.contains(node));
                let is_kept = given.as_ref().is_some_and(|given| {
                    Worst::of(&skin, &filled, Some(&given.0), &is_near).is_as_good(&Worst::of(&before.0, &before.1, own, &is_near))
                });
                if is_kept {
                    (truth, bent) = (after, given);
                } else {
                    (skin, filled) = before;
                }
            } else {
                truth = after;
            }
        }
        Ok(Stage { skin, filled, truth, bent, free: faces.free })
    }

    /// The same with rows that begin elsewhere on faces where that makes the worst corner of the elements behind them better
    fn best(&self) -> Result<Stage, Fault> {
        let first = self.stage(&BTreeMap::new())?;
        if first.filled.bricks.len() > LARGE {
            return Ok(first);
        }
        let open: Vec<(Id<Face>, &BTreeSet<Id<Body>>, Worst)> = first.free.iter().map(|(face, bodies)| (*face, bodies, first.worst(bodies))).filter(|open| open.2.corner() < GOOD).collect();
        if open.is_empty() {
            return Ok(first);
        }
        let is_small = |stage: &Stage| stage.filled.bricks.len() as f64 <= MORE * first.filled.bricks.len() as f64;
        let stage = |k: usize| self.stage(&open.iter().map(|&(face, _, _)| (face, BEGINS[k])).collect()).ok();
        let second = stage(1);
        // Where the worst corner stays the same with the rows elsewhere, the shape of the body makes it, and the other starts don't help either.
        let depends = |stage: &Stage| open.iter().any(|(_, bodies, own)| (stage.worst(bodies).corner() - own.corner()).abs() > SAME);
        let is_in_vain = second.as_ref().is_some_and(|second| !depends(second));
        if is_in_vain {
            return Ok(first);
        }
        let others: Vec<Option<Stage>> = std::iter::once(second).chain(crew::map(BEGINS.len() - 2, &|k| stage(k + 2))).map(|stage| stage.filter(is_small)).collect();
        // Faces of other bodies hardly matter, so each one gets its own.
        let numbers: Vec<Option<usize>> = open.iter().map(|(_, bodies, own)| {
            let mut best = (None, own.clone());
            for (k, other) in others.iter().enumerate() {
                let worst = other.as_ref().map(|other| other.worst(bodies));
                if let Some(worst) = worst.filter(|worst| worst.is_better(&best.1, BETTER)) {
                    best = (Some(k), worst);
                }
            }
            best.0
        }).collect();
        let is_alike = numbers.iter().all(|&number| number == numbers[0]);
        let mixed = match numbers[0] {
            None if is_alike => return Ok(first),
            Some(k) if is_alike => others.into_iter().nth(k).flatten(),
            _ => self.stage(&open.iter().zip(&numbers).filter_map(|(open, number)| Some((open.0, BEGINS[(*number)? + 1]))).collect()).ok(),
        };
        // Bodies side by side have nodes in common, so all of them count in the end.
        let all: BTreeSet<Id<Body>> = open.iter().flat_map(|open| open.1).copied().collect();
        let is_kept = mixed.as_ref().is_some_and(|mixed| is_small(mixed) && mixed.worst(&all).is_as_good(&first.worst(&all)));
        Ok(mixed.filter(|_| is_kept).unwrap_or(first))
    }
}

/// Fills all bodies with hexahedra along the given ways. The nodes of faces that two bodies share are the same. `triangles` is how many each face
/// would have. `bend` chooses the middle nodes on the surface from the true ones, for elements of second order.
pub fn mesh(
    geometry: &dyn Geometry, sizes: &dyn Sizes, frame: Frame, sweeps: &[Sweep], options: Options, triangles: &[f64],
    bend: &(dyn Fn(&Skin, &Middles) -> Result<Bent, Fault> + Sync),
) -> Result<Swept, Fault> {
    let Stage { skin, filled, truth, bent, .. } = Work { geometry, sizes, frame, sweeps, options, triangles, bend }.best()?;
    let own = bent.as_ref().map(|bent| &bent.0);

    let topology = geometry.topology();
    let mut mesh = Mesh::new(skin.frame.clone());
    let section = mesh.add_section(Section::Solid);
    let regions: Vec<u32> = topology.bodies.ids().map(|body| {
        mesh.add_region(Region { body: body.number(), entity: Entity::Body(body.number()), material: 0, section })
    }).collect();
    skin.nodes.iter().for_each(|&node| {
        mesh.add_node(node);
    });
    // The middle nodes that are known, by the ends of their sides
    let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
    for Brick { low, high, body } in &filled.bricks {
        let mut nodes: Vec<u32> = low.iter().chain(high).copied().collect();
        let shape = match (low.len(), options.is_second_order) {
            (4, false) => Shape::Hex8,
            (4, true) => Shape::Hex20,
            (_, false) => Shape::Wedge6,
            (_, true) => Shape::Wedge15,
        };
        if let Some(own) = own {
            for &[a, b] in shape.edges() {
                let side = [nodes[a].min(nodes[b]), nodes[a].max(nodes[b])];
                let node = match middles.get(&side) {
                    Some(&node) => node,
                    None => {
                        let place = own.find(side[0], side[1]).or_else(|| filled.inside.get(&side).copied());
                        let detail = || format!("the side between nodes {} and {} has no middle", side[0], side[1]);
                        let place = place.ok_or_else(|| Fault::new(INTERNAL, Subject::Body(body.number()), detail()))?;
                        let node = mesh.add_node(mesh.frame.snap(place)?);
                        middles.insert(side, node);
                        node
                    }
                };
                nodes.push(node);
            }
        }
        mesh.add_element(shape, &nodes, regions[body.index()]);
    }
    let sides = topology.all_sides();
    for triangle in &skin.triangles {
        let [behind, before] = sides[triangle.face.index()].map(|body| body.map(|body| body.number()));
        mesh.facets.push(Facet::triangle(triangle.nodes, triangle.face.number(), before, behind));
    }
    for quad in &skin.quads {
        let [behind, before] = sides[quad.face.index()].map(|body| body.map(|body| body.number()));
        mesh.facets.push(Facet::quadrilateral(quad.nodes, quad.face.number(), before, behind));
    }
    mesh.segments.extend(skin.segments.iter().map(|segment| Segment { edge: segment.edge.number(), nodes: segment.nodes }));
    for (node, spot) in skin.spots.iter().enumerate() {
        if let Spot::Vertex(vertex) = spot {
            mesh.corners.push(Corner { vertex: vertex.number(), node: node as u32 });
        }
    }
    mesh.measures = skin.measures(geometry, &truth, own);
    let mut given = Vec::new();
    for &([a, b], far) in bent.iter().flat_map(|bent| &bent.1) {
        if let Some(&node) = middles.get(&[a.min(b), a.max(b)]) {
            given.push((node, far, mesh.position(node)));
        }
    }
    given.sort_by_key(|given| given.0);
    Ok(Swept { mesh, skin, given, evenness: bent.map_or(f64::INFINITY, |bent| bent.2) })
}
