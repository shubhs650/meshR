//! Links between the ends of shells and beams and what they stand on, and points. `docs/algorithms/links.md` has the method.

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use mesh_core::{Corner, Entity, Group, Hold, Link, Mesh, PointMass, Reach, Section, Spring};

use crate::Near;
use crate::ties::middles;

/// What a shell stands on has elements so large that no node there can follow some of the shell's.
pub const LINK_TOO_COARSE: Reason = Reason("link-too-coarse");

/// An edge of a sheet or a vertex of a wire that stands on faces of other bodies
#[derive(Clone, Debug, PartialEq)]
pub struct Linked {
    pub end: Entity,
    pub faces: Vec<u32>,
    /// How far the end is from them at most
    pub away: f64,
    /// Whether the end covers them from one edge to another, so that there are nodes in any case
    pub is_flush: bool,
}

/// A node in no element
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub name: String,
    pub at: Vector,
    /// The faces that it holds, if any
    pub holds: Option<(Hold, Vec<u32>)>,
    pub mass: f64,
}

/// From one point to another, or to the ground
#[derive(Clone, Debug, PartialEq)]
pub struct Sprung {
    pub point: usize,
    pub other: Option<usize>,
    pub stiffness: [f64; 3],
}

/// What an end covers of the faces that it stands on
enum Print {
    /// The edge of a wall: the edge, its face, and between which places along the normal the wall is
    Band { edge: u32, face: u32, from: f64, to: f64 },
    /// The end of a beam: the middle of its section, both axes, the direction of the beam, the corners of the outline, and whether it is round
    Outline { middle: Vector, axes: [Vector; 3], bounds: [[f64; 2]; 2], is_round: bool },
    /// A bar without a shape
    Point(Vector),
}

/// Room at the border of what is covered, as a part of its width
const ROOM: f64 = 0.02;

/// Under a wall, nodes this part of an element beside it follow too. Without them the outermost ones are too close together, and the joint is too soft.
const BESIDE: f64 = 0.5;

/// The size of elements under a wall, in thicknesses, and under a beam, as a part of its smaller width
const FINE: [f64; 2] = [1.0, 1.0 / 3.0];

/// The nodes of a joint should spread over this part of what is covered, or it would be a hinge.
const SPREAD: f64 = 0.5;

/// What follows a shell's node may be this many times as far from it on the average as it is spread, seen along the shell's normal. A shell doesn't resist turning around its normal.
const LEVER: f64 = 1.5;

/// What is this near to a shell's node, as a part of the way to the next one, is at the same place.
const NOTHING: f64 = 1e-3;

/// The most places along an edge that ask for a size
const PLACES: f64 = 5000.0;

impl Print {
    fn of(geometry: &dyn Geometry, end: Entity, section_of: &dyn Fn(Entity) -> Option<Section>) -> Result<Print, Fault> {
        let all = geometry.topology();
        let lost = |subject: Subject| Fault::new(INTERNAL, subject, String::from("a link has an end that no shell and no beam has"));
        match end {
            Entity::Edge(edge) => {
                let has = |face: &Id<geom_api::Face>| all.faces[*face].loops.iter().flat_map(|ring| &ring.edges).any(|step| step.edge.number() == edge);
                let face = all.faces.ids().find(|face| has(face)).ok_or_else(|| lost(Subject::Edge(edge)))?.number();
                match section_of(Entity::Face(face)) {
                    Some(Section::Shell { thickness, offset }) => Ok(Print::Band { edge, face, from: (-0.5 - offset) * thickness, to: (0.5 - offset) * thickness }),
                    _ => Err(lost(Subject::Edge(edge))),
                }
            }
            Entity::Vertex(vertex) => {
                let has = |edge: &Id<geom_api::Edge>| all.edges[*edge].ends.iter().flatten().any(|end| end.number() == vertex);
                let wires = all.bodies.items().iter().flat_map(|body| &body.edges);
                let edge = wires.copied().find(|edge| has(edge)).ok_or_else(|| lost(Subject::Vertex(vertex)))?;
                let at = all.vertices[Id::new(vertex as usize)].point;
                let Some(Section::Beam { profile, direction, offset }) = section_of(Entity::Edge(edge.number())) else { return Ok(Print::Point(at)) };
                let along = unit(geometry.on_edge(edge, geometry.project_to_edge(edge, at).t).first).unwrap_or([0.0; 3]);
                let second = unit(cross(along, direction)).unwrap_or([0.0; 3]);
                let first = cross(second, along);
                let middle = add(at, add(scale(first, offset[0]), scale(second, offset[1])));
                Ok(Print::Outline { middle, axes: [first, second, along], bounds: profile.bounds(), is_round: profile.is_round() })
            }
            _ => Err(lost(Subject::Request)),
        }
    }

    /// How wide it is where it is narrowest
    fn width(&self) -> f64 {
        match self {
            Print::Band { from, to, .. } => to - from,
            Print::Outline { bounds: [low, high], .. } => (high[0] - low[0]).min(high[1] - low[1]),
            Print::Point(_) => 0.0,
        }
    }

    /// The place on the end that is nearest to a point, or none if the point isn't covered. `room` is how far from the end it may be along the shell or beam, and
    /// `size` that of the elements around it.
    fn place(&self, geometry: &dyn Geometry, point: Vector, room: f64, size: f64) -> Option<Vector> {
        let border = ROOM * self.width();
        match self {
            Print::Band { edge, face, from, to } => {
                let on = geometry.project_to_edge(Id::new(*edge as usize), point).point;
                let id = Id::new(*face as usize);
                let normal = geometry.on_face(id, geometry.project_to_face(id, on).uv).normal;
                let way = sub(point, on);
                let across = dot(way, normal);
                let rest = length(sub(way, scale(normal, across)));
                let border = border + BESIDE * size;
                // On a slope, what is covered is further away towards its border.
                let is_covered = across >= from - border && across <= to + border && rest <= room + across.abs() + 0.1 * self.width();
                is_covered.then_some(on)
            }
            Print::Outline { middle, axes, bounds: [low, high], is_round } => {
                let way = sub(point, *middle);
                let [x, y, z] = [0, 1, 2].map(|k: usize| dot(way, axes[k]));
                let is_within = if *is_round { (x * x + y * y).sqrt() <= high[0] + border } else {
                    x >= low[0] - border && x <= high[0] + border && y >= low[1] - border && y <= high[1] + border
                };
                (is_within && z.abs() <= room + (high[0] - low[0]).max(high[1] - low[1])).then_some(*middle)
            }
            Print::Point(_) => None,
        }
    }

    /// Where a point is across it, whether it is covered or not
    fn across(&self, geometry: &dyn Geometry, point: Vector) -> [f64; 2] {
        match self {
            Print::Band { edge, face, .. } => {
                let on = geometry.project_to_edge(Id::new(*edge as usize), point).point;
                let id = Id::new(*face as usize);
                [dot(sub(point, on), geometry.on_face(id, geometry.project_to_face(id, on).uv).normal), 0.0]
            }
            Print::Outline { middle, axes, .. } => [0, 1].map(|k: usize| dot(sub(point, *middle), axes[k])),
            Print::Point(_) => [0.0; 2],
        }
    }

    /// The middle of what is covered near a node, and then places on the border
    fn places(&self, geometry: &dyn Geometry, near: Vector) -> Vec<Vector> {
        match self {
            Print::Band { edge, face, from, to } => {
                let on = geometry.project_to_edge(Id::new(*edge as usize), near).point;
                let id = Id::new(*face as usize);
                let normal = geometry.on_face(id, geometry.project_to_face(id, on).uv).normal;
                [0.5 * (from + to), *from, *to].map(|across| add(on, scale(normal, across))).to_vec()
            }
            Print::Outline { middle, axes, bounds: [low, high], .. } => {
                let corners = [[low[0], low[1]], [high[0], high[1]], [high[0], low[1]], [low[0], high[1]]];
                let place = |[x, y]: [f64; 2]| add(*middle, add(scale(axes[0], x), scale(axes[1], y)));
                [*middle].into_iter().chain(corners.map(place)).collect()
            }
            Print::Point(at) => vec![*at],
        }
    }

    /// Whether places on it are far enough apart to hold a moment
    fn is_spread(&self, places: &[[f64; 2]]) -> bool {
        let range = |k: usize| places.iter().map(|at| at[k]).fold(f64::NEG_INFINITY, f64::max) - places.iter().map(|at| at[k]).fold(f64::INFINITY, f64::min);
        match self {
            Print::Band { from, to, .. } => range(0) >= SPREAD * (to - from),
            Print::Outline { bounds: [low, high], .. } => (0..2).all(|k| range(k) >= SPREAD * (high[k] - low[k])),
            Print::Point(_) => false,
        }
    }
}

/// Where elements have to be small so that links find nodes, and how small
pub fn link_sizes(geometry: &dyn Geometry, wanted: &[Linked], section_of: &dyn Fn(Entity) -> Option<Section>) -> Result<Vec<(Vector, f64)>, Fault> {
    let mut places = Vec::new();
    for linked in wanted.iter().filter(|linked| !linked.is_flush) {
        match Print::of(geometry, linked.end, section_of)? {
            Print::Band { edge, from, to, .. } => {
                let (edge, width) = (Id::new(edge as usize), to - from);
                let range = geometry.edge_range(edge);
                let count = (geometry.length(edge).value / width).ceil().clamp(4.0, PLACES);
                places.extend((0..=count as usize).map(|k| (geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / count).point, FINE[0] * width)));
            }
            Print::Outline { middle, axes, bounds: [low, high], .. } => {
                let size = FINE[1] * (high[0] - low[0]).min(high[1] - low[1]);
                places.push((middle, size));
                for [x, y] in [[low[0], low[1]], [high[0], low[1]], [high[0], high[1]], [low[0], high[1]]] {
                    places.push((add(middle, add(scale(axes[0], x), scale(axes[1], y))), size));
                }
            }
            Print::Point(_) => {}
        }
    }
    Ok(places)
}

/// What there is of a mesh on some faces
#[derive(Default)]
struct Ground {
    nodes: BTreeSet<u32>,
    /// The nodes of each facet or shell element there
    facets: Vec<Vec<u32>>,
    corners: Vec<Vec<u32>>,
    /// Whether they are nodes of shells, which don't turn against what they follow
    has_shells: bool,
}

impl Ground {
    /// How far apart the nodes are around each one
    fn sizes(&self, mesh: &Mesh) -> BTreeMap<u32, f64> {
        let mut sums: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
        for (nodes, corners) in self.facets.iter().zip(&self.corners) {
            let around: f64 = (0..corners.len()).map(|k| distance(mesh.position(corners[k]), mesh.position(corners[(k + 1) % corners.len()]))).sum();
            for &node in nodes {
                let sum = sums.entry(node).or_default();
                (sum.0, sum.1) = (sum.0 + around / nodes.len() as f64, sum.1 + 1.0);
            }
        }
        sums.into_iter().map(|(node, (sum, count))| (node, sum / count)).collect()
    }
}

/// The middle nodes of shells, by the ends of their sides
fn middles_of_shells(mesh: &Mesh) -> BTreeMap<[u32; 2], u32> {
    let mut found = BTreeMap::new();
    for block in mesh.blocks().iter().filter(|block| block.shape().is_second_order() && block.shape().dimension() == 2) {
        let shape = block.shape();
        for nodes in (0..block.len()).map(|element| block.nodes(element)) {
            for (place, &[a, b]) in shape.edges().iter().enumerate() {
                found.insert([nodes[a].min(nodes[b]), nodes[a].max(nodes[b])], nodes[shape.corners() + place]);
            }
        }
    }
    found
}

/// `between` has the middle nodes of the sides of its facets.
fn ground(mesh: &Mesh, faces: &[u32], between: &BTreeMap<[u32; 2], u32>) -> Ground {
    let faces: BTreeSet<u32> = faces.iter().copied().collect();
    let mut ground = Ground::default();
    let mut has_shells = false;
    let mut put = |nodes: Vec<u32>, corners: &[u32]| {
        ground.nodes.extend(nodes.iter().copied());
        ground.facets.push(nodes);
        ground.corners.push(corners.to_vec());
    };
    for facet in mesh.facets.iter().filter(|facet| faces.contains(&facet.face)) {
        let corners = facet.corners();
        let mut nodes = corners.to_vec();
        for k in 0..corners.len() {
            let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
            nodes.extend(between.get(&[a.min(b), a.max(b)]));
        }
        put(nodes, corners);
    }
    for block in mesh.blocks().iter().filter(|block| block.shape().dimension() == 2) {
        for element in 0..block.len() {
            if matches!(mesh.regions[block.region(element) as usize].entity, Entity::Face(face) if faces.contains(&face)) {
                let nodes = block.nodes(element);
                put(nodes.to_vec(), &nodes[..block.shape().corners()]);
                has_shells = true;
            }
        }
    }
    Ground { has_shells, ..ground }
}

/// Lets the nodes near the ends of shells and beams follow those. Gives all that are held.
pub fn link(mesh: &mut Mesh, geometry: &dyn Geometry, wanted: &[Linked], section_of: &dyn Fn(Entity) -> Option<Section>) -> Result<BTreeSet<u32>, Fault> {
    let prints = wanted.iter().map(|linked| Print::of(geometry, linked.end, section_of)).collect::<Result<Vec<Print>, Fault>>()?;
    let between = middles(mesh, &wanted.iter().flat_map(|linked| linked.faces.iter().copied()).collect());
    let grounds: Vec<Ground> = wanted.iter().map(|linked| ground(mesh, &linked.faces, &between)).collect();
    let between = middles_of_shells(mesh);
    // The sides of elements along each edge, or the one node at a vertex
    let sides: Vec<Vec<Vec<u32>>> = wanted.iter().map(|linked| match linked.end {
        Entity::Edge(edge) => {
            let own = mesh.segments.iter().filter(|segment| segment.edge == edge).map(|segment| segment.nodes);
            own.map(|[a, b]| [a, b].into_iter().chain(between.get(&[a.min(b), a.max(b)]).copied()).collect()).collect()
        }
        Entity::Vertex(vertex) => mesh.corners.iter().filter(|corner| corner.vertex == vertex).map(|corner| vec![corner.node]).collect(),
        _ => Vec::new(),
    }).collect();
    let holders: BTreeSet<u32> = sides.iter().flatten().flatten().copied().collect();

    // Each node follows the nearest one of all ends that cover it.
    let mut best: BTreeMap<u32, (f64, u32)> = BTreeMap::new();
    for (k, print) in prints.iter().enumerate() {
        let own: Vec<(u32, Vector)> = sides[k].iter().flatten().copied().collect::<BTreeSet<u32>>().into_iter().map(|node| (node, mesh.position(node))).collect();
        let long = grounds[k].sizes(mesh);
        for &node in grounds[k].nodes.iter().filter(|node| !holders.contains(node)) {
            let Some(at) = print.place(geometry, mesh.position(node), wanted[k].away, long[&node]) else { continue };
            let Some(&(holder, place)) = own.iter().min_by(|a, b| distance(a.1, at).total_cmp(&distance(b.1, at))) else { continue };
            let found = (distance(place, mesh.position(node)), holder);
            let known = best.entry(node).or_insert(found);
            if (found.0, found.1) < (known.0, known.1) {
                *known = found;
            }
        }
    }
    let mut held: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    best.iter().for_each(|(&node, &(_, holder))| { held.entry(holder).or_default().insert(node); });

    for (k, print) in prints.iter().enumerate() {
        fill(mesh, geometry, print, &grounds[k], &sides[k], &holders, &mut held);
        gather(mesh, &sides[k], &mut held);
        if let (Print::Band { face, .. }, false) = (print, grounds[k].has_shells) {
            steady(mesh, geometry, Id::new(*face as usize), &sides[k], &mut held);
            // One that gave may have a single one left.
            gather(mesh, &sides[k], &mut held);
        }
        let subject = match wanted[k].end {
            Entity::Vertex(vertex) => Subject::Vertex(vertex),
            Entity::Edge(edge) => Subject::Edge(edge),
            _ => Subject::Request,
        };
        if let Some(node) = loose(mesh, geometry, print, &sides[k], &held).or_else(|| if grounds[k].has_shells { None } else { sliding(mesh, geometry, print, &sides[k], &held) }) {
            let detail = String::from("what this end stands on has too few nodes there to hold it, because the elements are too large: a smaller size for those faces helps");
            return Err(Fault::new(LINK_TOO_COARSE, subject, detail).at(mesh.position(node)));
        }
    }
    let all = held.values().flatten().copied().collect();
    for (holder, nodes) in held.into_iter().filter(|(_, nodes)| !nodes.is_empty()) {
        mesh.links.push(Link { hold: Hold::Rigid, node: holder, reach: Reach::Nodes(nodes.into_iter().collect()) });
    }
    Ok(all)
}

/// Whether what follows some nodes of the end is so far apart that they can't turn
fn is_firm(mesh: &Mesh, geometry: &dyn Geometry, print: &Print, side: &[u32], held: &BTreeMap<u32, BTreeSet<u32>>) -> bool {
    let places: Vec<[f64; 2]> = side.iter().filter_map(|node| held.get(node)).flatten().map(|&node| print.across(geometry, mesh.position(node))).collect();
    print.is_spread(&places)
}

/// A node that isn't held firmly by what follows it and its neighbours: nothing does on its own sides, or all that does on those and on the next ones is so close together
/// that the end can turn.
fn loose(mesh: &Mesh, geometry: &dyn Geometry, print: &Print, sides: &[Vec<u32>], held: &BTreeMap<u32, BTreeSet<u32>>) -> Option<u32> {
    let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    sides.iter().enumerate().for_each(|(number, side)| side.iter().for_each(|&node| at.entry(node).or_default().push(number)));
    let beside = |nodes: &[u32]| -> Vec<u32> {
        nodes.iter().flat_map(|node| &at[node]).flat_map(|&side| &sides[side]).copied().collect::<BTreeSet<u32>>().into_iter().collect()
    };
    let is_loose = |node: u32| !beside(&[node]).iter().any(|node| held.contains_key(node));
    sides.iter().find(|side| !is_firm(mesh, geometry, print, &beside(side), held)).map(|side| side[0]).or_else(|| at.keys().copied().find(|&node| is_loose(node)))
}

/// Whether what follows a shell's node keeps it from moving along the shell. The node can turn around the shell's normal, so if all that follows it is at one place beside it, seen
/// along the normal, it goes around that place.
fn is_steady(mesh: &Mesh, holder: u32, normal: Vector, near: f64, nodes: impl Iterator<Item = u32>) -> bool {
    let at = mesh.position(holder);
    let ways: Vec<Vector> = nodes.map(|node| sub(mesh.position(node), at)).map(|way| sub(way, scale(normal, dot(way, normal)))).collect();
    // What follows alone can turn around the node.
    if ways.len() < 2 {
        return false;
    }
    let mean = length(scale(ways.iter().fold([0.0; 3], |sum, &way| add(sum, way)), 1.0 / ways.len() as f64));
    let spread = ways.iter().enumerate().flat_map(|(k, &one)| ways[k + 1..].iter().map(move |&other| distance(one, other))).fold(0.0, f64::max);
    mean <= NOTHING * near || mean <= LEVER * spread
}

/// Whether a node is at the same place as the one that it follows. It has to go on following that one, since nothing else says that two nodes in one place belong together.
fn is_on(mesh: &Mesh, holder: u32, node: u32) -> bool {
    mesh.position(holder) == mesh.position(node)
}

/// The nodes of an end in their order along it, each with those on its sides
fn along(sides: &[Vec<u32>]) -> (Vec<u32>, BTreeMap<u32, BTreeSet<u32>>) {
    let mut order = Vec::new();
    let mut beside: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for side in sides {
        // The middle node comes last in a side.
        for &node in side.iter().take(1).chain(side.iter().skip(2)).chain(side.iter().skip(1).take(1)) {
            let own = beside.entry(node).or_insert_with(|| {
                order.push(node);
                BTreeSet::new()
            });
            own.extend(side.iter().copied().filter(|&other| other != node));
        }
    }
    (order, beside)
}

/// Whether each node beside a holder, and the holder itself, still has something that follows it or the next one if nothing follows the holder
fn can_do_without(beside: &BTreeMap<u32, BTreeSet<u32>>, held: &BTreeMap<u32, BTreeSet<u32>>, holder: u32) -> bool {
    let has_some = |node: &u32| *node != holder && held.get(node).is_some_and(|nodes| !nodes.is_empty());
    beside[&holder].iter().chain([&holder]).all(|node| has_some(node) || beside[node].iter().any(has_some))
}

/// Lets nodes of a shell's edge that could move along the shell trade what follows them. Where a wall stands on hexahedra, what follows a node is a straight row through the wall, a bit
/// beside the node, and all nodes could go around their rows at once. So each one takes a node of the next row.
fn steady(mesh: &Mesh, geometry: &dyn Geometry, face: Id<geom_api::Face>, sides: &[Vec<u32>], held: &mut BTreeMap<u32, BTreeSet<u32>>) {
    let (order, beside) = along(sides);
    let away = |a: u32, b: u32| distance(mesh.position(a), mesh.position(b));
    let is_steady = |holder: u32, nodes: &BTreeSet<u32>, without: Option<u32>, with: Option<u32>| {
        let normal = geometry.on_face(face, geometry.project_to_face(face, mesh.position(holder)).uv).normal;
        let near = beside[&holder].iter().map(|&other| away(holder, other)).fold(f64::INFINITY, f64::min);
        is_steady(mesh, holder, normal, near, nodes.iter().copied().filter(|&node| Some(node) != without).chain(with))
    };
    let mut done: BTreeSet<u32> = BTreeSet::new();
    for &holder in &order {
        done.insert(holder);
        let Some(own) = held.get(&holder).filter(|own| !own.is_empty()).cloned() else { continue };
        if is_steady(holder, &own, None, None) {
            continue;
        }
        let near: BTreeSet<u32> = beside[&holder].iter().flat_map(|node| beside[node].iter().chain([node])).copied().filter(|&node| node != holder).collect();
        let mut offers: Vec<(f64, u32, u32)> = near.iter().filter_map(|from| Some((*from, held.get(from)?))).filter(|(_, nodes)| nodes.len() > 1)
            .flat_map(|(from, nodes)| nodes.iter().map(move |&node| (from, node))).filter(|&(from, node)| !is_on(mesh, from, node)).map(|(from, node)| (away(holder, node), node, from)).collect();
        offers.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        // One that isn't steady and comes later can still take from the next itself.
        let may_give = |from: u32, node: u32| is_steady(from, &held[&from], Some(node), None) || !done.contains(&from) && !is_steady(from, &held[&from], None, None);
        let found = offers.into_iter().find(|&(_, node, from)| is_steady(holder, &own, None, Some(node)) && may_give(from, node));
        if let Some((_, node, from)) = found {
            held.get_mut(&from).expect("it gives one of its own").remove(&node);
            held.entry(holder).or_default().insert(node);
            continue;
        }
        // At the end of an edge nothing may be left to take. That does no harm beside a node that holds.
        if own.iter().any(|&node| is_on(mesh, holder, node)) {
            continue;
        }
        if own.len() > 1 && beside[&holder].iter().any(|other| held.get(other).is_some_and(|nodes| is_steady(*other, nodes, None, None))) || !can_do_without(&beside, held, holder) {
            continue;
        }
        let mut others: Vec<u32> = near.into_iter().filter(|other| held.get(other).is_some_and(|nodes| !nodes.is_empty())).collect();
        others.sort_by(|&a, &b| away(a, holder).total_cmp(&away(b, holder)).then(a.cmp(&b)));
        let all = |other: u32| held[&other].union(&own).copied().collect::<BTreeSet<u32>>();
        if let Some(other) = others.into_iter().find(|&other| is_steady(other, &all(other), None, None)) {
            held.remove(&holder);
            held.entry(other).or_default().extend(own);
        }
    }
}

/// A node of a side of a shell's edge that can move along the shell, since neither its own nodes nor those of the next sides are held steadily
fn sliding(mesh: &Mesh, geometry: &dyn Geometry, print: &Print, sides: &[Vec<u32>], held: &BTreeMap<u32, BTreeSet<u32>>) -> Option<u32> {
    let Print::Band { face, .. } = print else { return None };
    let face = Id::new(*face as usize);
    let (order, beside) = along(sides);
    let is_firm = |holder: u32| {
        let normal = geometry.on_face(face, geometry.project_to_face(face, mesh.position(holder)).uv).normal;
        let near = beside[&holder].iter().map(|&other| distance(mesh.position(holder), mesh.position(other))).fold(f64::INFINITY, f64::min);
        held.get(&holder).is_some_and(|nodes| is_steady(mesh, holder, normal, near, nodes.iter().copied()))
    };
    let firm: BTreeSet<u32> = order.iter().copied().filter(|&holder| is_firm(holder)).collect();
    sides.iter().find(|side| !side.iter().any(|node| firm.contains(node) || beside[node].iter().any(|other| firm.contains(other)))).map(|side| side[0])
}

/// Where few nodes are covered, those of the facet under the end follow it too, if they follow nothing else. If that isn't enough, so do those under its border.
fn fill(mesh: &Mesh, geometry: &dyn Geometry, print: &Print, ground: &Ground, sides: &[Vec<u32>], holders: &BTreeSet<u32>, held: &mut BTreeMap<u32, BTreeSet<u32>>) {
    if sides.iter().all(|side| is_firm(mesh, geometry, print, side, held)) {
        return;
    }
    let triangles = ground.corners.iter().enumerate().flat_map(|(facet, corners)| (2..corners.len()).map(move |j| (facet, [corners[0], corners[j - 1], corners[j]])));
    let (facets, triangles): (Vec<usize>, Vec<[Vector; 3]>) = triangles.map(|(facet, nodes)| (facet, nodes.map(|node| mesh.position(node)))).unzip();
    let near = Near::new(triangles);
    let mut taken: BTreeSet<u32> = held.values().flatten().chain(holders).copied().collect();
    for side in sides {
        if is_firm(mesh, geometry, print, side, held) {
            continue;
        }
        let middle = scale(side.iter().fold([0.0; 3], |sum, &node| add(sum, mesh.position(node))), 1.0 / side.len() as f64);
        for place in print.places(geometry, middle) {
            let Some((_, _, triangle)) = near.nearest(place) else { continue };
            for &node in &ground.facets[facets[triangle as usize]] {
                let at = mesh.position(node);
                let holder = side.iter().copied().min_by(|&a, &b| distance(mesh.position(a), at).total_cmp(&distance(mesh.position(b), at)));
                if let Some(holder) = holder.filter(|_| taken.insert(node)) {
                    held.entry(holder).or_default().insert(node);
                }
            }
            if is_firm(mesh, geometry, print, side, held) {
                break;
            }
        }
    }
}

/// A node can turn around a single one that follows it. So such a one follows a neighbour instead that has others, or gets another one from the nearest that has enough. If
/// none has, all of them follow a node between two holders, or the one of the two that has a node at its own place, since that stays there.
fn gather(mesh: &Mesh, sides: &[Vec<u32>], held: &mut BTreeMap<u32, BTreeSet<u32>>) {
    let holders: BTreeSet<u32> = sides.iter().filter(|side| side.len() > 1).flatten().copied().collect();
    let count = |held: &BTreeMap<u32, BTreeSet<u32>>, node: u32| held.get(&node).map_or(0, |own| own.len());
    let away = |a: u32, b: u32| distance(mesh.position(a), mesh.position(b));
    let around = along(sides).1;
    let beside = |node: u32| sides.iter().filter(|side| side.contains(&node)).flatten().copied().filter(|&other| other != node).collect::<Vec<u32>>();
    for &holder in &holders {
        if count(held, holder) != 1 {
            continue;
        }
        let nearest = |all: Vec<u32>| all.into_iter().min_by(|&a, &b| away(a, holder).total_cmp(&away(b, holder)).then(a.cmp(&b)));
        let near = beside(holder);
        let next = nearest(near.iter().copied().filter(|&node| count(held, node) > 0).collect());
        let is_free = |holder: u32| !held.get(&holder).is_some_and(|own| own.iter().any(|&node| is_on(mesh, holder, node)));
        if let Some(next) = next.filter(|_| is_free(holder) && can_do_without(&around, held, holder)) {
            let own = held.remove(&holder).unwrap_or_default();
            held.entry(next).or_default().extend(own);
            continue;
        }
        let further: Vec<u32> = near.iter().flat_map(|&node| beside(node)).filter(|&node| node != holder && count(held, node) > 0).collect();
        let rich = further.iter().copied().filter(|&node| count(held, node) > 2);
        let offers = rich.flat_map(|from| held[&from].iter().map(move |&node| (from, node))).filter(|&(from, node)| !is_on(mesh, from, node));
        if let Some((from, node)) = offers.min_by(|a, b| away(a.1, holder).total_cmp(&away(b.1, holder)).then(a.cmp(b))) {
            held.entry(from).or_default().remove(&node);
            held.entry(holder).or_default().insert(node);
        } else if let Some(other) = nearest(further) {
            let Some(between) = near.iter().copied().find(|&node| beside(node).contains(&other)) else { continue };
            let all = match [holder, other].map(is_free) {
                [true, true] => between,
                [false, true] => holder,
                [true, false] => other,
                [false, false] => continue,
            };
            for from in [holder, other].into_iter().filter(|&from| from != all) {
                let own = held.remove(&from).unwrap_or_default();
                held.entry(all).or_default().extend(own);
            }
        }
    }
}

/// Adds nodes that are in no element, with what they hold, their masses and springs. Each is in a group of its own name, as a vertex that the model doesn't
/// have. Gives all nodes that are held.
pub fn points(mesh: &mut Mesh, geometry: &dyn Geometry, points: &[Point], springs: &[Sprung]) -> Result<BTreeSet<u32>, Fault> {
    let first = geometry.topology().vertices.len() as u32;
    let between = middles(mesh, &points.iter().filter_map(|point| point.holds.as_ref()).flat_map(|(_, faces)| faces.iter().copied()).collect());
    let mut held = BTreeSet::new();
    let mut nodes = Vec::new();
    for (number, point) in points.iter().enumerate() {
        if let Some((_, faces)) = &point.holds {
            held.extend(ground(mesh, faces, &between).nodes);
        }
        let place = mesh.frame.snap(point.at)?;
        let node = mesh.add_node(place);
        nodes.push(node);
        mesh.corners.push(Corner { vertex: first + number as u32, node });
        mesh.groups.push(Group { name: point.name.clone(), members: vec![Entity::Vertex(first + number as u32)] });
        if let Some((hold, faces)) = &point.holds {
            mesh.links.push(Link { hold: *hold, node, reach: Reach::Faces(faces.clone()) });
        }
        if point.mass > 0.0 {
            mesh.masses.push(PointMass { node, mass: point.mass });
        }
    }
    for spring in springs {
        mesh.springs.push(Spring { node: nodes[spring.point], other: spring.other.map(|other| nodes[other]), stiffness: spring.stiffness });
    }
    Ok(held)
}
