//! Meshes the edges and faces of a model so that both ends of every sweep have the same cells

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use arena::Id;
use fault::{Fault, INTERNAL, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Body, CurvePoint, Edge, EdgeUse, Face, Geometry, SurfacePoint, Vertex};
use mesh_core::Frame;
use mesh_surface::{BEGINS, Begin, Outline, Side};
use size_field::Sizes;
use skin::{Quad, Segment, Skin, Spot, Triangle};

use crate::Options;
use crate::arc::Arc;
use crate::columns::{Columns, columns};
use crate::counts::{Counts, Even, Rule, Rules, Wishes, count};
use crate::graft::{self, Cap, Graft, Need, OUTLINE_WITHOUT_ROOM, TRIES};
use crate::spread::{Spread, sides_of};
use crate::sweep::{Band, Pair, Sweep};
use crate::turn::{CORNER, Strand, Turn, turned};

/// Opposite sides of a source are only paired if none is longer than the other by more than this factor.
const ALIKE: f64 = 2.0;

/// Cells with a wider angle than this are flat, in degrees.
const FLAT: f64 = 150.0;

/// Three or four nodes, which turn counterclockwise as seen with the face's normal towards the eye
pub type Cell = Vec<u32>;

/// What is known of the surface of a model
pub struct Faces {
    pub skin: Skin,
    /// The nodes of each edge in the order of its class
    pub strung: Vec<Vec<u32>>,
    /// The cells of each face
    pub cells: Vec<Vec<Cell>>,
    pub counts: Counts,
    /// For each sweep with walls, the nodes of these from the source up
    pub columns: Vec<Columns>,
    /// The whole nets of faces with outlines, where the cells within these are still those of rows and columns
    pub nets: BTreeMap<Id<Face>, Vec<Cell>>,
    /// What the elements behind such an outline need
    pub caps: Vec<Cap>,
    /// The faces whose cells are in rows from their boundary, with the bodies that get the same cells
    pub free: Vec<(Id<Face>, BTreeSet<Id<Body>>)>,
}

/// Twice the wanted sizes
struct Twice<'a>(&'a dyn Sizes);

impl Sizes for Twice<'_> {
    fn at(&self, point: Vector) -> f64 {
        2.0 * self.0.at(point)
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        2.0 * self.0.on_edge(edge, at)
    }

    fn on_face(&self, face: Id<Face>, at: &SurfacePoint) -> f64 {
        2.0 * self.0.on_face(face, at)
    }

    fn along_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        2.0 * self.0.along_edge(edge, at)
    }
}

/// Sizes within a face that grow from those of the segments around it. Where these are far shorter than wanted, cells of the wanted size wouldn't fit them.
struct Growing<'a> {
    sizes: &'a dyn Sizes,
    /// The middle of each segment, and its length
    around: Vec<(Vector, f64)>,
}

/// How much longer they get on the way inwards, as a part of the way
const GROWTH: f64 = 0.3;
/// Sizes grow from segments only if those along half of the way around the face are this many times shorter than wanted there. Where few are, sizes are small beside them already.
const FINE: f64 = 3.0;

impl<'a> Growing<'a> {
    fn new(geometry: &dyn Geometry, sizes: &'a dyn Sizes, skin: &Skin, face: Id<Face>, segments: &[Vec<[u32; 2]>]) -> Growing<'a> {
        let edges: BTreeSet<Id<Edge>> = geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| step.edge).collect();
        let around: Vec<(Vector, f64)> = edges.into_iter().flat_map(|edge| &segments[edge.index()]).map(|nodes| {
            let [a, b] = nodes.map(|node| skin.position(node));
            (scale(add(a, b), 0.5), distance(a, b))
        }).collect();
        let is_fine = |&&(at, long): &&(Vector, f64)| FINE * long < sizes.on_face(face, &geometry.on_face(face, geometry.project_to_face(face, at).uv));
        let long = |segments: &mut dyn Iterator<Item = &(Vector, f64)>| segments.map(|segment| segment.1).sum::<f64>();
        let fine = long(&mut around.iter().filter(is_fine));
        Growing { sizes, around: if fine > 0.0 && 2.0 * fine >= long(&mut around.iter()) { around } else { Vec::new() } }
    }

    fn most(&self, point: Vector) -> f64 {
        self.around.iter().map(|&(at, long)| long + GROWTH * distance(at, point)).fold(f64::INFINITY, f64::min)
    }
}

impl Sizes for Growing<'_> {
    fn at(&self, point: Vector) -> f64 {
        self.sizes.at(point).min(self.most(point))
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.sizes.on_edge(edge, at)
    }

    fn on_face(&self, face: Id<Face>, at: &SurfacePoint) -> f64 {
        self.sizes.on_face(face, at).min(self.most(at.point))
    }

    fn along_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.sizes.along_edge(edge, at)
    }
}

impl Pair {
    pub fn back(&self) -> Pair {
        Pair { edges: [self.edges[1], self.edges[0]], turn: self.turn.back() }
    }
}

/// Faces that get the same cells because some sweep leads from one to the other
struct Links {
    /// For each face, the faces across from it, by sweep and whether it is on the source's side
    near: Vec<Vec<(Id<Face>, usize, bool)>>,
    /// The groups that hang together, each by the numbers of its faces
    groups: Vec<Vec<Id<Face>>>,
}

fn links(geometry: &dyn Geometry, sweeps: &[Sweep]) -> Links {
    let topology = geometry.topology();
    let mut near = vec![Vec::new(); topology.faces.len()];
    for (number, sweep) in sweeps.iter().enumerate() {
        for &[from, to] in &sweep.caps {
            near[from.index()].push((to, number, true));
            near[to.index()].push((from, number, false));
        }
    }
    let mut is_seen = vec![false; near.len()];
    let mut groups = Vec::new();
    for start in topology.faces.ids() {
        if near[start.index()].is_empty() || is_seen[start.index()] {
            continue;
        }
        is_seen[start.index()] = true;
        let mut group = vec![start];
        let mut next = 0;
        while next < group.len() {
            for &(face, _, _) in &near[group[next].index()] {
                if !std::mem::replace(&mut is_seen[face.index()], true) {
                    group.push(face);
                }
            }
            next += 1;
        }
        groups.push(group);
    }
    Links { near, groups }
}

/// The edges that have to fit for a face to be mapped, or None if it can't be. `may_differ` lets opposite sides have different numbers of edges.
fn across(geometry: &dyn Geometry, face: Id<Face>, may_differ: bool) -> Option<(Vec<Pair>, Vec<Even>)> {
    let long = |side: &Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
    let are_alike = |one: &Side, other: &Side| {
        let (a, b) = (long(one), long(other));
        (one.len() == other.len() || may_differ) && a <= ALIKE * b && b <= ALIKE * a
    };
    match mesh_surface::outline(geometry, face)? {
        Outline::Corners([a, b, c, d]) => {
            if !are_alike(&a, &c) || !are_alike(&b, &d) {
                return None;
            }
            let (mut pairs, mut evens) = (Vec::new(), Vec::new());
            for [one, other] in [[a, c], [b, d]] {
                if one.len() == other.len() {
                    pairs.extend(one.iter().zip(other.iter().rev()).map(|(a, b)| Pair { edges: [a.0, b.0], turn: Turn::plain(a.1 != b.1) }));
                } else {
                    evens.push((face, [one, other]));
                }
            }
            Some((pairs, evens))
        }
        Outline::Rings([one, other]) => {
            let is_even = one.len() == other.len() && are_alike(&one, &other);
            let pairs = if is_even { turned(geometry, face, &one, &other, CORNER, &|edge| Rc::new(Strand::new(geometry, edge))).ok() } else { None };
            pairs.map(|pairs| (pairs, Vec::new()))
        }
    }
}

/// How a source is meshed that leads others
enum Method {
    /// Between four sides or two rings, whose edges have to fit: pairs of them, and sides with different numbers of edges
    Net(Vec<Pair>, Vec<Even>),
    /// A square with rings around it
    Disc,
    /// In rows, and cut in four if it has to be quadrilaterals alone
    Free,
}

fn first_method(geometry: &dyn Geometry, face: Id<Face>, may_differ: bool) -> Method {
    match across(geometry, face, may_differ) {
        Some((pairs, evens)) => Method::Net(pairs, evens),
        None if mesh_surface::disc(geometry, face).is_some() => Method::Disc,
        None => Method::Free,
    }
}

/// The angles that a face has at the vertices of its loops, in degrees
fn corners(geometry: &dyn Geometry, face: Id<Face>) -> BTreeMap<Id<Vertex>, f64> {
    let topology = geometry.topology();
    let mut corners = BTreeMap::new();
    for ring in &topology.faces[face].loops {
        for (k, step) in ring.edges.iter().enumerate() {
            let last = ring.edges[(k + ring.edges.len() - 1) % ring.edges.len()];
            let end = |step: EdgeUse, is_start: bool| {
                let range = geometry.edge_range(step.edge);
                let on = geometry.on_edge(step.edge, if step.is_forward == is_start { range.low } else { range.high });
                (on.point, scale(on.first, if step.is_forward { 1.0 } else { -1.0 }))
            };
            let Some(ends) = topology.edges[step.edge].ends else { continue };
            let ((_, before), (at, after)) = (end(last, false), end(*step, true));
            let normal = geometry.on_face(face, geometry.project_to_face(face, at).uv).normal;
            let turn = (dot(cross(before, after), normal) / length(normal)).atan2(dot(before, after));
            corners.insert(ends[if step.is_forward { 0 } else { 1 }], 180.0 - turn.to_degrees());
        }
    }
    corners
}

/// The widest angle that a cell gets at a corner if a face leads its group. As many cells meet at a corner as fit there on the leading face, and the others get the same ones, though
/// their boundary may turn there where the leader's goes straight on, or the other way around.
fn widest(geometry: &dyn Geometry, sweeps: &[Sweep], links: &Links, leader: Id<Face>) -> f64 {
    let mut most = 0.0f64;
    let mut seen = BTreeSet::from([leader]);
    let first: BTreeMap<Id<Vertex>, f64> = corners(geometry, leader).into_iter().map(|(vertex, angle)| (vertex, (angle / 90.0).round().max(1.0))).collect();
    let mut queue = vec![(leader, first)];
    while let Some((face, counts)) = queue.pop() {
        for (vertex, angle) in corners(geometry, face) {
            most = most.max(counts.get(&vertex).map_or(0.0, |count| angle / count));
        }
        for &(to, sweep, is_source) in &links.near[face.index()] {
            if !seen.insert(to) {
                continue;
            }
            let mut across = BTreeMap::new();
            for pair in &sweeps[sweep].pairs {
                let pair = if is_source { *pair } else { pair.back() };
                let [Some(own), Some(other)] = pair.edges.map(|edge| geometry.topology().edges[edge].ends) else { continue };
                for end in 0..2 {
                    if let Some(&count) = counts.get(&own[end]) {
                        across.insert(other[pair.turn.of(end as f64).round() as usize % 2], count);
                    }
                }
            }
            queue.push((to, across));
        }
    }
    most
}

/// The sources that lead others, and how they are meshed. The largest face of each group leads, unless some body uses one as a band. A face with the tip of a
/// cone comes before those without, since the cells have to have a node there. If the leader isn't mapped and some cell would get flat at a corner, the largest face leads
/// after which that isn't so. What is within an outline gets its cells from there.
fn leaders(geometry: &dyn Geometry, sweeps: &[Sweep], links: &Links) -> BTreeMap<Id<Face>, Method> {
    let given: BTreeSet<Id<Face>> = sweeps.iter().flat_map(|sweep| sweep.bands().map(|band| band.face).chain(sweep.grafts.iter().flat_map(Graft::faces))).collect();
    links.groups.iter().filter(|group| !group.iter().any(|face| given.contains(face))).map(|group| {
        let area = |face: Id<Face>| geometry.area(face).value;
        let tips = |face: Id<Face>| geometry.topology().faces[face].points.len();
        let is_above = |face: Id<Face>, best: Id<Face>| if tips(face) == tips(best) { area(face) > area(best) * (1.0 + 1e-9) } else { tips(face) > tips(best) };
        let first = |faces: &[Id<Face>]| faces.iter().copied().reduce(|best, face| if is_above(face, best) { face } else { best });
        let mut leader = first(group).expect("a group has faces");
        // Cuts that end at the sides of a body leave vertices there that nothing is across from.
        let has_walls = group.iter().flat_map(|face| &links.near[face.index()]).any(|near| !sweeps[near.1].walls.is_empty());
        let mut method = first_method(geometry, leader, has_walls);
        let is_flat = |face: Id<Face>| widest(geometry, sweeps, links, face) > FLAT;
        if matches!(method, Method::Free) && is_flat(leader) {
            let others: Vec<Id<Face>> = group.iter().copied().filter(|&face| tips(face) == tips(leader) && !is_flat(face)).collect();
            if let Some(other) = first(&others) {
                leader = other;
                method = first_method(geometry, leader, has_walls);
            }
        }
        (leader, method)
    }).collect()
}

/// The sources and targets that get nets, so that their numbers of cells are known like those of layers
pub fn nets(geometry: &dyn Geometry, sweeps: &[Sweep]) -> Vec<Id<Face>> {
    let links = links(geometry, sweeps);
    let others: Vec<Id<Face>> = leaders(geometry, sweeps, &links).into_iter().filter(|(_, method)| !matches!(method, Method::Net(..))).map(|(face, _)| face).collect();
    links.groups.iter().filter(|group| !group.iter().any(|face| others.contains(face))).flatten().copied().collect()
}

/// `needs` has what each outline within a side needs.
fn counts_for(
    geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], methods: &BTreeMap<Id<Face>, Method>, through: usize, has_wedges: bool, needs: &[Need],
) -> Result<Counts, Fault> {
    let topology = geometry.topology();
    let mut rules = Rules { through, ..Rules::default() };
    for method in methods.values() {
        if let Method::Net(pairs, evens) = method {
            rules.across.extend(pairs);
            rules.evens.extend(evens.iter().cloned());
        }
    }
    for (&face, method) in methods {
        for ring in &topology.faces[face].loops {
            let edges = ring.edges.len();
            let (multiple, least) = match method {
                // The whole loop needs a multiple of 4, or of 8 around a tip, and at least 8.
                Method::Disc => {
                    let whole = if topology.faces[face].points.is_empty() { 4 } else { 8 };
                    ((1..=whole).find(|multiple| multiple * edges % whole == 0).unwrap_or(whole), 8usize.div_ceil(edges))
                }
                // With half of the segments, a loop still needs three.
                Method::Free if !has_wedges => (2, 2 * 3usize.div_ceil(edges)),
                _ => continue,
            };
            rules.multiples.extend(ring.edges.iter().map(|step| Rule { edge: step.edge, multiple, least }));
        }
    }
    for ((_, _, graft), need) in graft::all(sweeps).into_iter().zip(needs) {
        rules.across.extend(graft.rings.iter().flat_map(|ring| &ring.1));
        match graft::corners(geometry, graft.inside) {
            Some([a, b, c, d]) => rules.evens.extend([(graft.inside, [a, c]), (graft.inside, [b, d])]),
            None => {
                let edges = &topology.faces[graft.inside].loops[0].edges;
                let (multiple, least) = (graft::multiple(geometry, graft.inside), need.least.div_ceil(edges.len()));
                rules.multiples.extend(edges.iter().map(|step| Rule { edge: step.edge, multiple, least }));
            }
        }
    }
    let counts = count(geometry, &Wishes::Sizes(sizes), sweeps, &rules)?;
    if needs.is_empty() {
        return Ok(counts);
    }
    // How close they have to be depends on the segments of the outlines.
    rules.closer = graft::closer(geometry, sweeps, &counts, needs);
    let mut counts = count(geometry, &Wishes::Sizes(sizes), sweeps, &rules)?;
    graft::align(geometry, sweeps, &mut counts);
    Ok(counts)
}

/// Two triangles cover about as much as a quadrilateral.
const PER_TRIANGLE: f64 = 0.5;

/// How many quadrilaterals a net on a disc has, for the square of the segments along its loop
const ON_DISC: f64 = 0.14;

/// Where a face wants this many times fewer cells than a net on a disc has, it gets none.
const TOO_MANY: f64 = 5.0;
/// So does one with a segment along its loop that is this many times as long as another one. The net has the same differences inside.
const TOO_UNEVEN: f64 = 4.0;
/// Two ends that bulge to opposite sides are like each other in a mirror if both are deeper than this part of the root of their area.
const DEEP: f64 = 0.1;
/// A cell may be worth this part of the one across from it before its nodes are moved.
const KEPT: f64 = 0.8;

/// About how many elements there will be, by the numbers of triangles that faces would have
pub fn estimate(
    geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], through: usize, has_wedges: bool, triangles: &[f64],
) -> Result<f64, Fault> {
    let links = links(geometry, sweeps);
    let methods = leaders(geometry, sweeps, &links);
    let grafts = graft::all(sweeps);
    let counts = counts_for(geometry, sizes, sweeps, &methods, through, has_wedges, &vec![Need::FIRST; grafts.len()])?;
    // The cells within outlines, and the elements of the caps under them
    let mut within: BTreeMap<Id<Face>, usize> = BTreeMap::new();
    let mut caps: BTreeMap<(Id<Face>, usize), usize> = BTreeMap::new();
    for (_, _, graft) in &grafts {
        let (cells, under) = graft::numbers(geometry, sizes, sweeps, &counts, graft);
        within.extend(cells);
        caps.insert((graft.host, graft.ring), under);
    }
    let long = |side: &Side| side.iter().map(|step| counts.segments(step.0)).sum::<usize>() as f64;
    let on_face = |face: Id<Face>| {
        if let Some(&cells) = within.get(&face) {
            return cells as f64;
        }
        let free = PER_TRIANGLE * triangles[face.index()];
        // Quadrilaterals alone come from a net with half of the segments, whose triangles pair up to be cut in four. Without a node inside it has two
        // triangles less than segments, and four more for each hole.
        let loops = &geometry.topology().faces[face].loops;
        let around: usize = loops.iter().flat_map(|ring| &ring.edges).map(|step| counts.segments(step.edge)).sum();
        let filled = if has_wedges { free } else { free.max((around + 4 * loops.len()) as f64 - 8.0) };
        match mesh_surface::outline(geometry, face) {
            Some(Outline::Corners([a, b, c, d])) => long(&a).max(long(&c)) * long(&b).max(long(&d)),
            Some(Outline::Rings([one, other])) => {
                let around = |side: &Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
                let area = geometry.area(face).value;
                // How far the rings are from each other, in cells of the size that the face would have without them
                let wide = 2.0 * area / (around(&one) + around(&other));
                long(&one).max(long(&other)) * (wide / (area / free).sqrt()).max(1.0)
            }
            None if let Some(side) = mesh_surface::disc(geometry, face) => {
                on_disc(geometry, &counts, &side, free).unwrap_or(filled)
            }
            _ => filled,
        }
    };
    // All faces of a group get the cells of the one that leads it. Where a band sets their cells, none does.
    let mut leader_of: BTreeMap<Id<Face>, Id<Face>> = BTreeMap::new();
    for group in &links.groups {
        let leader = group.iter().copied().find(|face| methods.contains_key(face));
        leader_of.extend(leader.into_iter().flat_map(|leader| group.iter().map(move |&face| (face, leader))));
    }
    let on_cap = |[from, to]: [Id<Face>; 2]| leader_of.get(&from).map_or_else(|| on_face(from).max(on_face(to)), |&leader| on_face(leader));
    Ok(sweeps.iter().zip(&counts.layers).map(|(sweep, &layers)| {
        let on_caps = sweep.caps.iter().map(|&cap| on_cap(cap)).sum::<f64>();
        // A layer around it has as many elements as there are cells on its faces.
        let around = || sweep.rims.iter().filter_map(|rim| rim.steps.first()).flatten().map(|band| match &band.outline {
            Outline::Corners([low, ..]) | Outline::Rings([low, _]) => long(low),
        }).chain(sweep.walls.iter().map(|wall| long(&wall.low))).sum::<f64>();
        let caps: usize = sweep.grafts.iter().map(|graft| caps[&(graft.host, graft.ring)]).sum();
        caps as f64 + layers as f64 * on_caps + if sweep.is_wrapped { 2.0 * on_caps + layers as f64 * around() } else { 0.0 }
    }).sum())
}

/// How many cells a net on a disc has, unless that is far more than the face wants, or they would be too uneven. `side` is what goes around it.
fn on_disc(geometry: &dyn Geometry, counts: &Counts, side: &Side, free: f64) -> Option<f64> {
    let (mut around, mut least, mut most) = (0, f64::INFINITY, 0.0f64);
    for &(edge, _) in side {
        let long = geometry.length(edge).value;
        for pair in counts.places(edge).windows(2) {
            let own = (pair[1] - pair[0]).abs() * long;
            (around, least, most) = (around + 1, least.min(own), most.max(own));
        }
    }
    let net = ON_DISC * (around as f64).powi(2);
    (net <= TOO_MANY * free && most <= TOO_UNEVEN * least).then_some(net)
}

/// Meshes all edges and faces. `has_wedges` lets triangles stay on faces that can't be mapped. `triangles` is how many each face would have.
pub fn mesh(
    geometry: &dyn Geometry, sizes: &dyn Sizes, frame: Frame, sweeps: &[Sweep], options: Options, triangles: &[f64], begins: &BTreeMap<Id<Face>, Begin>,
) -> Result<Faces, Fault> {
    let Options { through, has_wedges, .. } = options;
    let topology = geometry.topology();
    let links = links(geometry, sweeps);
    let mut methods = leaders(geometry, sweeps, &links);
    let mut needs = vec![Need::FIRST; graft::all(sweeps).len()];
    let mut tries = 0;
    loop {
        let counts = counts_for(geometry, sizes, sweeps, &methods, through, has_wedges, &needs)?;
        let (skin, strung) = string(geometry, frame.clone(), &counts)?;
        let mut faces = Faces { skin, strung, cells: vec![Vec::new(); topology.faces.len()], counts, columns: Vec::new(), nets: BTreeMap::new(), caps: Vec::new(), free: Vec::new() };
        if !needs.is_empty() {
            let (by_edge, before) = (faces.by_edge(topology.edges.len()), needs.clone());
            if !faces.add_grafts(geometry, sizes, sweeps, &by_edge, &mut needs)? {
                tries += 1;
                if tries > TRIES {
                    let lacking = (0..needs.len()).find(|&number| needs[number] != before[number]).unwrap_or(0);
                    let detail = String::from("the rows and columns of the side can't be fitted to this outline within it");
                    return Err(Fault::new(OUTLINE_WITHOUT_ROOM, Subject::Face(graft::all(sweeps)[lacking].2.inside.number()), detail));
                }
                continue;
            }
        }
        faces.add_bands(geometry, sweeps)?;
        faces.columns = sweeps.iter().map(|sweep| columns(&faces, sweep)).collect::<Result<_, Fault>>()?;
        let by_edge = faces.by_edge(topology.edges.len());
        let mut bad = None;
        for (&face, method) in &methods {
            let cells = match method {
                Method::Net(..) => mesh_surface::map(geometry, sizes, &mut faces.skin, face, &by_edge),
                Method::Disc => {
                    mesh_surface::disc(geometry, face)
                        .and_then(|side| on_disc(geometry, &faces.counts, &side, PER_TRIANGLE * triangles[face.index()]))
                        .and_then(|_| mesh_surface::map_disc(geometry, sizes, &mut faces.skin, face, &by_edge))
                }
                Method::Free => continue,
            };
            match cells {
                Some(cells) => faces.cells[face.index()] = cells.into_iter().map(|cell| cell.to_vec()).collect(),
                None => {
                    bad = Some(face);
                    break;
                }
            }
        }
        // Its cells aren't good, so it is meshed in the other way, which needs other counts.
        if let Some(face) = bad {
            methods.insert(face, Method::Free);
            continue;
        }
        for (&face, _) in methods.iter().filter(|(_, method)| matches!(method, Method::Free)) {
            faces.fill(geometry, sizes, face, &by_edge, has_wedges, begins.get(&face).copied().unwrap_or(BEGINS[0]))?;
            let group = links.groups.iter().find(|group| group.contains(&face)).expect("it leads one");
            faces.free.push((face, group.iter().flat_map(|face| &links.near[face.index()]).map(|near| sweeps[near.1].body).collect()));
        }
        faces.follow(geometry, sweeps, &links, &by_edge)?;
        for face in topology.faces.ids() {
            for cell in &faces.cells[face.index()] {
                match cell[..] {
                    [a, b, c] => faces.skin.triangles.push(Triangle { nodes: [a, b, c], face }),
                    [a, b, c, d] => faces.skin.quads.push(Quad { nodes: [a, b, c, d], face }),
                    _ => return Err(Fault::new(INTERNAL, Subject::Face(face.number()), format!("a cell has {} corners", cell.len()))),
                }
            }
        }
        return Ok(faces);
    }
}

/// The direction that the ways into a face from its edges have in common
fn inwards(geometry: &dyn Geometry, face: Id<Face>) -> Vector {
    const PLACES: usize = 24;
    let steps = geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges);
    steps.fold([0.0; 3], |sum, step| {
        let range = geometry.edge_range(step.edge);
        (0..PLACES).fold(sum, |sum, k| {
            let on = geometry.on_edge(step.edge, range.low + (range.high - range.low) * (k as f64 + 0.5) / PLACES as f64);
            let normal = geometry.on_face(face, geometry.project_to_face(face, on.point).uv).normal;
            add(sum, scale(cross(normal, on.first), if step.is_forward { range.high - range.low } else { range.low - range.high }))
        })
    })
}

/// Puts nodes on all vertices and edges.
fn string(geometry: &dyn Geometry, frame: Frame, counts: &Counts) -> Result<(Skin, Vec<Vec<u32>>), Fault> {
    let topology = geometry.topology();
    let mut skin = Skin::new(frame);
    let mut vertices = Vec::new();
    for vertex in topology.vertices.ids() {
        vertices.push(skin.add_node(topology.vertices[vertex].point, Spot::Vertex(vertex))?);
    }
    let mut strung = Vec::new();
    for edge in topology.edges.ids() {
        let (arc, places) = (Arc::new(geometry, edge), counts.places(edge));
        let count = places.len() - 1;
        let mut own = vec![u32::MAX; count + 1];
        match topology.edges[edge].ends {
            Some(ends) => {
                let is_back = places[0] > places[count];
                let order: Vec<usize> = if is_back { (0..=count).rev().collect() } else { (0..=count).collect() };
                for (place, &k) in order.iter().enumerate() {
                    own[k] = if place == 0 || place == count {
                        vertices[ends[if place == 0 { 0 } else { 1 }].index()]
                    } else {
                        let t = arc.at(places[k]);
                        skin.add_node(geometry.on_edge(edge, t).point, Spot::Edge(edge, t))?
                    };
                }
                skin.segments.extend(order.windows(2).map(|pair| Segment { nodes: [own[pair[0]], own[pair[1]]], edge }));
            }
            None => {
                let mut order: Vec<(f64, usize)> = (0..count).map(|k| (arc.at(places[k]), k)).collect();
                order.sort_by(|a, b| a.0.total_cmp(&b.0));
                for &(t, k) in &order {
                    own[k] = skin.add_node(geometry.on_edge(edge, t).point, Spot::Edge(edge, t))?;
                }
                own[count] = own[0];
                skin.segments.extend((0..count).map(|k| Segment { nodes: [own[order[k].1], own[order[(k + 1) % count].1]], edge }));
            }
        }
        strung.push(own);
    }
    Ok((skin, strung))
}

impl Faces {
    pub fn by_edge(&self, count: usize) -> Vec<Vec<[u32; 2]>> {
        let mut by_edge = vec![Vec::new(); count];
        for segment in &self.skin.segments {
            by_edge[segment.edge.index()].push(segment.nodes);
        }
        by_edge
    }

    pub fn node(&self, (edge, k): (Id<Edge>, usize)) -> u32 {
        self.strung[edge.index()][k]
    }

    /// The rows and columns of cells of a face, also where an outline within it has others
    pub fn net(&self, face: Id<Face>) -> &[Cell] {
        self.nets.get(&face).unwrap_or(&self.cells[face.index()])
    }

    /// The net of a side of a sweep, by the nodes on its edges
    pub fn net_of(&self, geometry: &dyn Geometry, (number, sweep): (usize, &Sweep), band: &Band) -> Result<mesh_surface::Net, Fault> {
        match &band.outline {
            Outline::Corners(sides) => {
                let nodes = sides.each_ref().map(|side| self.counts.along(geometry, side, false).into_iter().map(|at| self.node(at)).collect::<Vec<u32>>());
                mesh_surface::net_between_sides(geometry, &self.skin, band.face, nodes)
            }
            Outline::Rings([low, _]) => {
                let low = self.counts.along(geometry, low, true);
                let high: Vec<u32> = low.iter().map(|&(edge, k)| {
                    let pair = sweep.rungs.iter().find(|pair| pair.edges[0] == edge).expect("both rings are paired");
                    self.node((pair.edges[1], self.counts.across(pair, k)))
                }).collect();
                let low: Vec<u32> = low.into_iter().map(|at| self.node(at)).collect();
                let rows = self.counts.rows(number, band.face);
                Ok(mesh_surface::net_between_rings(geometry, &self.skin, band.face, [&low, &high], &rows))
            }
        }
    }

    fn add_bands(&mut self, geometry: &dyn Geometry, sweeps: &[Sweep]) -> Result<(), Fault> {
        for (number, sweep) in sweeps.iter().enumerate() {
            for band in sweep.bands() {
                if self.cells[band.face.index()].is_empty() {
                    let cells = self.net_of(geometry, (number, sweep), band)?.add(&mut self.skin, band.face)?;
                    self.cells[band.face.index()] = cells.into_iter().map(|cell| cell.to_vec()).collect();
                }
            }
        }
        Ok(())
    }

    fn on_vertex(&self, vertex: Id<Vertex>) -> u32 {
        self.skin.spots.iter().position(|spot| *spot == Spot::Vertex(vertex)).expect("all vertices have nodes") as u32
    }

    /// Meshes a face that can't be mapped.
    fn fill(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, face: Id<Face>, by_edge: &[Vec<[u32; 2]>], has_wedges: bool, begin: Begin) -> Result<(), Fault> {
        let (quads, triangles) = (self.skin.quads.len(), self.skin.triangles.len());
        if has_wedges {
            let sizes = Growing::new(geometry, sizes, &self.skin, face, by_edge);
            mesh_surface::mesh_with_quads(geometry, &sizes, &mut self.skin, face, by_edge, begin)?;
        } else {
            // Every second node
            let mut coarse = Skin::new(self.skin.frame.clone());
            coarse.snapped = self.skin.snapped;
            let mut numbers: Vec<u32> = Vec::new();
            let mut known: BTreeMap<u32, u32> = BTreeMap::new();
            let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
            let mut segments: Vec<Vec<[u32; 2]>> = vec![Vec::new(); by_edge.len()];
            let steps = geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges);
            for edge in steps.map(|step| step.edge).collect::<BTreeSet<Id<Edge>>>() {
                for pair in by_edge[edge.index()].chunks(2) {
                    let &[[a, middle], [_, b]] = pair else {
                        return Err(Fault::new(INTERNAL, Subject::Edge(edge.number()), String::from("an even number of segments was asked for")));
                    };
                    let nodes = [a, b].map(|node| *known.entry(node).or_insert_with(|| {
                        numbers.push(node);
                        coarse.nodes.push(self.skin.nodes[node as usize]);
                        coarse.spots.push(self.skin.spots[node as usize]);
                        numbers.len() as u32 - 1
                    }));
                    middles.insert([nodes[0].min(nodes[1]), nodes[0].max(nodes[1])], middle);
                    segments[edge.index()].push(nodes);
                    coarse.segments.push(Segment { nodes, edge });
                }
            }
            // The tip of a cone within the face is a vertex on no edge.
            for &vertex in &geometry.topology().faces[face].points {
                let node = self.on_vertex(vertex);
                coarse.nodes.push(self.skin.nodes[node as usize]);
                coarse.spots.push(self.skin.spots[node as usize]);
                numbers.push(node);
            }
            let sizes = Twice(sizes);
            let sizes = Growing::new(geometry, &sizes, &coarse, face, &segments);
            mesh_surface::mesh_with_quads(geometry, &sizes, &mut coarse, face, &segments, begin)?;
            for node in numbers.len()..coarse.nodes.len() {
                self.skin.nodes.push(coarse.nodes[node]);
                self.skin.spots.push(coarse.spots[node]);
                numbers.push(self.skin.nodes.len() as u32 - 1);
            }
            self.skin.snapped = self.skin.snapped.max(coarse.snapped);
            coarse.halve_into(geometry, &mut self.skin, &numbers, middles)?;
        }
        let cells = &mut self.cells[face.index()];
        cells.extend(self.skin.quads.drain(quads..).map(|quad| quad.nodes.to_vec()));
        cells.extend(self.skin.triangles.drain(triangles..).map(|triangle| triangle.nodes.to_vec()));
        mesh_surface::even(geometry, &mut self.skin, face, cells, by_edge, None)
    }

    /// Gives the cells of faces that have some to those across from them, until all have cells.
    fn follow(&mut self, geometry: &dyn Geometry, sweeps: &[Sweep], links: &Links, by_edge: &[Vec<[u32; 2]>]) -> Result<(), Fault> {
        for group in &links.groups {
            let mut queue: Vec<Id<Face>> = group.iter().copied().filter(|face| !self.cells[face.index()].is_empty()).collect();
            let mut next = 0;
            while next < queue.len() {
                let face = queue[next];
                next += 1;
                for &(to, sweep, is_source) in &links.near[face.index()] {
                    if self.cells[to.index()].is_empty() {
                        self.carry(geometry, (sweep, &sweeps[sweep]), is_source, [face, to], by_edge)?;
                        // Where its edges are closer together than those of the first one, cells got narrow. The others stay across from theirs.
                        let worths = mesh_surface::worths(geometry, &self.skin, face, &self.cells[face.index()], by_edge);
                        let goals: Vec<f64> = worths.iter().map(|worth| KEPT * worth).collect();
                        mesh_surface::even(geometry, &mut self.skin, to, &self.cells[to.index()], by_edge, Some(&goals))?;
                        if mesh_surface::untangle(geometry, &mut self.skin, to, &self.cells[to.index()], by_edge)? {
                            mesh_surface::even(geometry, &mut self.skin, to, &self.cells[to.index()], by_edge, Some(&goals))?;
                        }
                        queue.push(to);
                    }
                }
            }
        }
        Ok(())
    }

    /// The nodes across from those on the edges of a face at one end of a sweep
    pub fn opposite(&self, geometry: &dyn Geometry, (number, sweep): (usize, &Sweep), is_source: bool, face: Id<Face>) -> BTreeMap<u32, u32> {
        let mut opposite = BTreeMap::new();
        for step in geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges) {
            let own = sweep.pairs.iter().find(|pair| pair.edges[if is_source { 0 } else { 1 }] == step.edge);
            let Some(pair) = own.map(|pair| if is_source { *pair } else { pair.back() }) else {
                // It is at a wall whose steps aren't the same all around.
                continue;
            };
            for (k, &node) in self.strung[step.edge.index()].iter().enumerate() {
                opposite.insert(node, self.strung[pair.edges[1].index()][self.counts.across(&pair, k)]);
            }
        }
        for column in self.columns[number].values() {
            let ends = [column[0], column[column.len() - 1]];
            opposite.insert(ends[if is_source { 0 } else { 1 }], ends[if is_source { 1 } else { 0 }]);
        }
        opposite
    }

    /// Puts the cells of one face on the one across from it.
    fn carry(
        &mut self, geometry: &dyn Geometry, (number, sweep): (usize, &Sweep), is_source: bool, [from, to]: [Id<Face>; 2], by_edge: &[Vec<[u32; 2]>],
    ) -> Result<(), Fault> {
        let mut opposite = self.opposite(geometry, (number, sweep), is_source, from);
        // The tips of two cones are across from each other.
        if let [[one], [other]] = [from, to].map(|face| &geometry.topology().faces[face].points[..]) {
            opposite.insert(self.on_vertex(*one), self.on_vertex(*other));
        }
        let cells = self.cells[from.index()].clone();
        let mut numbers: BTreeMap<u32, usize> = BTreeMap::new();
        let mut nodes: Vec<u32> = Vec::new();
        for &node in cells.iter().flatten() {
            numbers.entry(node).or_insert_with(|| {
                nodes.push(node);
                nodes.len() - 1
            });
        }
        let places: Vec<Vector> = nodes.iter().map(|&node| self.skin.position(node)).collect();
        let targets: Vec<Option<Vector>> = nodes.iter().map(|node| opposite.get(node).map(|&node| self.skin.position(node))).collect();
        let sides = sides_of(&places, cells.iter().map(|cell| cell.iter().map(|node| numbers[node]).collect()));
        let is_known: Vec<bool> = targets.iter().map(|target| target.is_some()).collect();
        let spread = Spread::new(places.clone(), &is_known, &sides);
        let near = |place: Vector| geometry.project_to_face(to, place).point;
        let known: Vec<(usize, Vector)> = targets.iter().enumerate().filter_map(|(k, target)| Some((k, (*target)?))).collect();
        // How far the boundary would be off, and how far away it is
        let off = |first: &dyn Fn(Vector) -> Vector| {
            let sum: f64 = known.iter().map(|&(k, target)| distance(near(first(places[k])), target).powi(2)).sum();
            (sum / known.len().max(1) as f64).sqrt()
        };
        let height = known.iter().map(|&(k, target)| distance(places[k], target)).sum::<f64>() / known.len().max(1) as f64;
        let ends: Vec<[f64; 3]> = targets.iter().map(|target| target.unwrap_or([0.0; 3])).collect();
        // A loop in a plane doesn't tell on which side of it the other face is.
        let part = spread.plane().and_then(|(middle, normal)| {
            let own = places.iter().map(|&place| dot(normal, sub(place, middle))).fold(0.0f64, |most, off| if off.abs() > most.abs() { off } else { most });
            let straight = spread.moved(&ends, 1.0);
            let start = straight(middle);
            let way = unit(sub(straight(add(middle, normal)), start))?;
            let far = geometry.area(to).value.sqrt();
            let to_side = if dot(way, inwards(geometry, to)) > 0.0 { far } else { -far };
            let other = dot(way, sub(near(add(start, scale(way, to_side))), start));
            (other * own < 0.0 && other.abs().min(own.abs()) > DEEP * far).then_some(other / own)
        });
        let affine = spread.moved(&ends, part.unwrap_or(1.0));
        let placed = |is_plain: bool| -> Vec<Vector> {
            let first: Vec<Vector> = places.iter().map(|&place| near(if is_plain { place } else { affine(place) })).collect();
            let mut rest: Vec<[f64; 3]> = targets.iter().zip(&first).map(|(target, &first)| target.map_or([0.0; 3], |target| sub(target, first))).collect();
            spread.over(&mut rest, 1e-9 * height);
            first.iter().zip(rest).map(|(&first, rest)| add(first, rest)).collect()
        };
        let is_plain = known.is_empty() || part.is_none() && off(&|place| place) <= off(&affine) + 0.05 * height;
        let mut own: Vec<u32> = Vec::with_capacity(nodes.len());
        for (k, place) in placed(is_plain).into_iter().enumerate() {
            own.push(match opposite.get(&nodes[k]) {
                Some(&own) => own,
                None => self.skin.add_on_face(geometry, to, place)?,
            });
        }
        // Outside is on the other side of the body, so cells turn the other way if both normals point out of it, or into it.
        let outward = |face: Id<Face>| geometry.topology().sides(face)[0] == Some(sweep.body);
        let is_turned = outward(from) == outward(to);
        self.cells[to.index()] = cells.iter().map(|cell| {
            let mut own: Cell = cell.iter().map(|node| own[numbers[node]]).collect();
            if is_turned {
                own.reverse();
            }
            own
        }).collect();
        // Where one hole moves against the others, no affine map fits, and the way to the other start may be the one without folds.
        let worst = |faces: &Faces| mesh_surface::worths(geometry, &faces.skin, to, &faces.cells[to.index()], by_edge).into_iter().fold(1.0, f64::min);
        let first = worst(self);
        if first <= 0.0 && !known.is_empty() {
            let mut before = Vec::new();
            for (k, place) in placed(!is_plain).into_iter().enumerate().filter(|&(k, _)| targets[k].is_none()) {
                let (node, on) = (own[k] as usize, geometry.project_to_face(to, place));
                before.push((node, self.skin.nodes[node], self.skin.spots[node]));
                self.skin.nodes[node] = self.skin.frame.snap(on.point)?;
                self.skin.spots[node] = Spot::Face(to, on.uv);
            }
            if worst(self) <= first {
                for (node, point, spot) in before {
                    self.skin.nodes[node] = point;
                    self.skin.spots[node] = spot;
                }
            }
        }
        Ok(())
    }
}
