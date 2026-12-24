//! Quadrilaterals on faces with four corners and on those between two rings. `docs/algorithms/quad-mesh.md` describes the method.

use arena::Id;
use fault::{Fault, INTERNAL, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub, unit};
use geom_api::{BodyKind, Edge, Face, Geometry, OnSurface};
use size_field::Sizes;
use skin::{Skin, Spot};

use crate::pairs::sines;
use crate::way::{Start, Way};

/// The sine of the angle by which a corner may differ from a right one, and a vertex between two corners from a straight way: 45 and 30
/// degrees
const CORNER: f64 = 0.707_106_781_186_547_5;
const STRAIGHT: f64 = 0.5;

/// The least sine of the angles of a cell
const LEAST: f64 = 0.5;

/// How long a side of a cell may be, in wanted sizes
const LONGEST: f64 = 1.6;

/// Edges are only alike if none is longer than the other by more than this factor.
const ALIKE: f64 = 2.0;

/// A side of a face, or a ring: its edges, and whether they are passed along their direction
pub type Side = Vec<(Id<Edge>, bool)>;

#[derive(Clone, Debug)]
pub enum Outline {
    /// Four sides, one after the other with the face on their left
    Corners([Side; 4]),
    Rings([Side; 2]),
}

/// Whether the ways of a face's boundary at a vertex are those at a corner or go straight on. None if it is neither.
fn is_corner(geometry: &dyn Geometry, face: Id<Face>, before: (Id<Edge>, bool), after: (Id<Edge>, bool)) -> Option<bool> {
    let end = |(edge, is_forward): (Id<Edge>, bool), is_start: bool| {
        let range = geometry.edge_range(edge);
        let on = geometry.on_edge(edge, if is_forward == is_start { range.low } else { range.high });
        Some((on.point, scale(unit(on.first)?, if is_forward { 1.0 } else { -1.0 })))
    };
    let ((at, one), (_, other)) = (end(before, false)?, end(after, true)?);
    let normal = geometry.on_face(face, geometry.project_to_face(face, at).uv).normal;
    let (along, turn) = (dot(one, other), dot(cross(one, other), normal));
    if along.abs() < CORNER && turn > 0.0 {
        Some(true)
    } else if along > 0.0 && turn.abs() < STRAIGHT {
        Some(false)
    } else {
        None
    }
}

/// Whether the boundary of a face goes straight on, or nearly, at each of some nodes of the skin on it. Curved elements have no angle there.
pub(crate) fn goes_on(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, nodes: &[Option<u32>]) -> Vec<bool> {
    let topology = geometry.topology();
    let mut bent = Vec::new();
    for ring in &topology.faces[face].loops {
        for (k, step) in ring.edges.iter().enumerate() {
            let last = ring.edges[(k + ring.edges.len() - 1) % ring.edges.len()];
            let Some(ends) = topology.edges[step.edge].ends else { continue };
            if is_corner(geometry, face, (last.edge, last.is_forward), (step.edge, step.is_forward)) != Some(false) {
                bent.push(ends[if step.is_forward { 0 } else { 1 }]);
            }
        }
    }
    nodes.iter().map(|node| match node.map(|node| skin.spots[node as usize]) {
        Some(Spot::Edge(..)) => true,
        Some(Spot::Vertex(vertex)) => !bent.contains(&vertex) && !topology.faces[face].points.contains(&vertex),
        _ => false,
    }).collect()
}

/// The outline of a face that maps to a rectangle or a ring by its angles
pub fn outline(geometry: &dyn Geometry, face: Id<Face>) -> Option<Outline> {
    let own = &geometry.topology().faces[face];
    if !own.points.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for ring in &own.loops {
        let steps: Side = ring.edges.iter().map(|step| (step.edge, step.is_forward)).collect();
        // A closed edge without a vertex goes straight on.
        let is_ring = steps.len() == 1 && geometry.topology().edges[steps[0].0].ends.is_none();
        let mut corners = Vec::new();
        for k in 0..if is_ring { 0 } else { steps.len() } {
            if is_corner(geometry, face, steps[(k + steps.len() - 1) % steps.len()], steps[k])? {
                corners.push(k);
            }
        }
        parts.push((steps, corners));
    }
    // An edge that the face has on both sides is inside of it.
    let mut edges: Vec<usize> = parts.iter().flat_map(|part| &part.0).map(|step| step.0.index()).collect();
    let count = edges.len();
    edges.sort_unstable();
    edges.dedup();
    if edges.len() < count {
        return None;
    }
    match &parts[..] {
        [(steps, corners)] if corners.len() == 4 => {
            let side = |k: usize| {
                let (from, to) = (corners[k], corners[(k + 1) % 4]);
                (0..(to + steps.len() - from) % steps.len()).map(|j| steps[(from + j) % steps.len()]).collect::<Side>()
            };
            Some(Outline::Corners([side(0), side(1), side(2), side(3)]))
        }
        [(one, a), (other, b)] if a.is_empty() && b.is_empty() => Some(Outline::Rings([one.clone(), other.clone()])),
        _ => None,
    }
}

/// A class for each edge. All edges of a class should have as many segments as the one that needs the most, so that the faces between them
/// can be mapped. Only faces of sheets count.
pub fn alike(geometry: &dyn Geometry) -> Vec<usize> {
    let topology = geometry.topology();
    let mut class: Vec<usize> = (0..topology.edges.len()).collect();
    fn first(class: &mut [usize], mut edge: usize) -> usize {
        while class[edge] != edge {
            class[edge] = class[class[edge]];
            edge = class[edge];
        }
        edge
    }
    let sheets = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Sheet);
    let faces: Vec<Id<Face>> = sheets
        .flat_map(|body| &topology.bodies[body].shells)
        .flat_map(|&shell| &topology.shells[shell].faces)
        .map(|side| side.face)
        .collect();
    for face in faces {
        let pairs = match outline(geometry, face) {
            Some(Outline::Corners([a, b, c, d])) => vec![[a, c], [b, d]],
            Some(Outline::Rings(rings)) => vec![rings],
            None => continue,
        };
        for [one, other] in pairs {
            let ([(one, _)], [(other, _)]) = (&one[..], &other[..]) else { continue };
            let [a, b] = [one, other].map(|&edge| geometry.length(edge).value);
            if a <= ALIKE * b && b <= ALIKE * a {
                let (a, b) = (first(&mut class, one.index()), first(&mut class, other.index()));
                class[a.max(b)] = a.min(b);
            }
        }
    }
    (0..class.len()).map(|edge| first(&mut class, edge)).collect()
}

/// The nodes along a side, both ends included
fn nodes_along(side: &Side, by_edge: &[Vec<[u32; 2]>]) -> Vec<u32> {
    let mut nodes: Vec<u32> = Vec::new();
    for &(edge, is_forward) in side {
        let segments = &by_edge[edge.index()];
        let mut own: Vec<u32> = segments.iter().map(|segment| segment[0]).collect();
        own.push(segments[segments.len() - 1][1]);
        if !is_forward {
            own.reverse();
        }
        if !nodes.is_empty() {
            nodes.pop();
        }
        nodes.extend(own);
    }
    nodes
}

/// How far along a line of points each one is, from 0 to 1
fn parts(points: &[Vector]) -> Vec<f64> {
    let mut sums = vec![0.0];
    for pair in points.windows(2) {
        sums.push(sums[sums.len() - 1] + distance(pair[0], pair[1]));
    }
    let whole = sums[sums.len() - 1];
    sums.iter().map(|sum| sum / whole).collect()
}

/// Points of a net of cells, row by row. Those on the edges have nodes already.
struct Net {
    /// Along a row
    width: usize,
    points: Vec<(Vector, [f64; 2], Option<u32>)>,
    /// Whether the last point of a row is next to the first one
    is_ring: bool,
}

/// Adds the cells of a face that maps to a rectangle or a ring, if all of them are good. If not, nothing changes.
pub fn map(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>],
) -> Option<Vec<[u32; 4]>> {
    let net = match outline(geometry, face)? {
        Outline::Corners(sides) => rectangle(geometry, skin, face, sides.map(|side| nodes_along(&side, by_edge))),
        Outline::Rings(rings) => ring(geometry, sizes, skin, face, rings.map(|side| nodes_along(&side, by_edge))),
    }?;
    let normals: Vec<Vector> = net.points.iter().map(|point| geometry.on_face(face, point.1).normal).collect();
    let own_sizes: Vec<f64> = net.points.iter().map(|point| sizes.on_face(face, &geometry.on_face(face, point.1))).collect();
    for cell in net.cells() {
        let corners = cell.map(|k| net.points[k].0);
        let is_small = (0..4).all(|k| {
            let next = (k + 1) % 4;
            // Segments on edges are as they are.
            let is_given = net.points[cell[k]].2.is_some() && net.points[cell[next]].2.is_some();
            is_given || distance(corners[k], corners[next]) <= LONGEST * own_sizes[cell[k]].max(own_sizes[cell[next]])
        });
        // The normals themselves may not turn too far either.
        let turns = (0..4).any(|k| dot(normals[cell[k]], normals[cell[(k + 1) % 4]]) < 0.5);
        if !is_small || turns || sines(&corners, &cell.map(|k| Some(normals[k]))) < LEAST {
            return None;
        }
    }
    net.add(skin, face).ok()
}

/// The net between four sides, which follow each other
fn rectangle(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, [low, right, mut high, mut left]: [Vec<u32>; 4]) -> Option<Net> {
    if low.len() != high.len() || right.len() != left.len() {
        return None;
    }
    high.reverse();
    left.reverse();
    let places = [&low, &right, &high, &left].map(|side| side.iter().map(|&node| skin.position(node)).collect::<Vec<Vector>>());
    let [along_low, along_right, along_high, along_left] = places.each_ref().map(|side| parts(side));
    let (width, height) = (low.len(), right.len());
    let mut points = Vec::with_capacity(width * height);
    for j in 0..height {
        for i in 0..width {
            let node = if j == 0 { Some(low[i]) } else if j == height - 1 { Some(high[i]) } else if i == 0 { Some(left[j]) } else if i == width - 1 { Some(right[j]) } else { None };
            if let Some(node) = node {
                let at = skin.position(node);
                points.push((at, geometry.project_to_face(face, at).uv, Some(node)));
                continue;
            }
            // Where the lines between opposite sides cross in the unit square
            let (a, b, c, d) = (along_low[i], along_high[i], along_left[j], along_right[j]);
            let v = (c + a * (d - c)) / (1.0 - (b - a) * (d - c));
            let u = a + v * (b - a);
            let mix = |p: Vector, q: Vector, t: f64| add(scale(p, 1.0 - t), scale(q, t));
            let between_ends = add(mix(places[0][i], places[2][i], v), mix(places[3][j], places[1][j], u));
            let corners = mix(mix(places[0][0], places[0][width - 1], u), mix(places[2][0], places[2][width - 1], u), v);
            let on = geometry.project_to_face(face, sub(between_ends, corners));
            points.push((on.point, on.uv, None));
        }
    }
    Some(Net { width, points, is_ring: false })
}

/// The net between two rings
fn ring(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, [mut one, mut other]: [Vec<u32>; 2]) -> Option<Net> {
    one.pop();
    other.pop();
    if one.len() != other.len() {
        return None;
    }
    // Both have the face on their left, so they run in opposite directions.
    other.reverse();
    let count = one.len();
    let at = |nodes: &[u32]| nodes.iter().map(|&node| skin.position(node)).collect::<Vec<Vector>>();
    let (from, to) = (at(&one), at(&other));
    let far = |turn: usize| (0..count).map(|k| distance(from[k], to[(k + turn) % count]).powi(2)).sum::<f64>();
    let turn = (0..count).map(|turn| (far(turn), turn)).min_by(|a, b| (a.0 * (1.0 + 1e-9)).total_cmp(&b.0))?.1;
    let way = Way::new(geometry, face);
    let from = starts(&way, &from);
    let to: Vec<OnSurface> = to.iter().map(|&point| way.on(point)).collect();
    let place = |k: usize, t: f64| way.at(&from[k], &to[(k + turn) % count], t);
    // How many cells fit on a few of these ways, up to each of some places
    const PIECES: usize = 24;
    let mut sums = vec![0.0; PIECES + 1];
    let ways = 4.min(count);
    for way in 0..ways {
        let k = way * count / ways;
        let mut last = place(k, 0.0);
        for piece in 1..=PIECES {
            let next = place(k, piece as f64 / PIECES as f64);
            let size = [last.1, next.1].map(|uv| sizes.on_face(face, &geometry.on_face(face, uv)));
            sums[piece] += 2.0 * distance(last.0, next.0) / (size[0] + size[1]) / ways as f64;
            last = next;
        }
    }
    for piece in 1..=PIECES {
        sums[piece] += sums[piece - 1];
    }
    let whole = sums[PIECES];
    if !(whole > 0.0 && whole < 1e6) {
        return None;
    }
    let rows = (whole.round() as usize).max((0.75 * whole).ceil() as usize).max(1);
    let parts: Vec<f64> = (0..=rows).map(|j| {
        let wanted = whole * j as f64 / rows as f64;
        let piece = (1..PIECES).find(|&piece| sums[piece] >= wanted).unwrap_or(PIECES);
        (piece as f64 - (sums[piece] - wanted) / (sums[piece] - sums[piece - 1])) / PIECES as f64
    }).collect();
    let other: Vec<u32> = (0..count).map(|k| other[(k + turn) % count]).collect();
    Some(between_rings(geometry, skin, face, [&one, &other], &parts))
}

/// The starts of ways at the nodes of a ring that has the face on its left
fn starts(way: &Way, ring: &[Vector]) -> Vec<Start> {
    let count = ring.len();
    (0..count).map(|k| way.start(ring[k], sub(ring[(k + 1) % count], ring[(k + count - 1) % count]))).collect()
}

/// The net between two rings of which each pair of nodes is across from each other, with rows at some parts of the way
fn between_rings(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, [one, other]: [&[u32]; 2], parts: &[f64]) -> Net {
    let way = Way::new(geometry, face);
    let [from, to] = [one, other].map(|nodes| nodes.iter().map(|&node| skin.position(node)).collect::<Vec<Vector>>());
    let from = starts(&way, &from);
    let to: Vec<OnSurface> = to.iter().map(|&point| way.on(point)).collect();
    let count = one.len();
    let mut points = Vec::with_capacity(parts.len() * count);
    for (j, &part) in parts.iter().enumerate() {
        for k in 0..count {
            points.push(if j == 0 {
                (skin.position(one[k]), from[k].on.uv, Some(one[k]))
            } else if j == parts.len() - 1 {
                (skin.position(other[k]), to[k].uv, Some(other[k]))
            } else {
                let (at, uv) = way.at(&from[k], &to[k], part);
                (at, uv, None)
            });
        }
    }
    Net { width: count, points, is_ring: true }
}

impl Net {
    fn height(&self) -> usize {
        self.points.len() / self.width
    }

    /// All cells row by row, by the numbers of their points
    fn cells(&self) -> Vec<[usize; 4]> {
        let across = if self.is_ring { self.width } else { self.width - 1 };
        let cell = |j: usize, i: usize| {
            let next = (i + 1) % self.width;
            [j * self.width + i, j * self.width + next, (j + 1) * self.width + next, (j + 1) * self.width + i]
        };
        (0..self.height() - 1).flat_map(|j| (0..across).map(move |i| cell(j, i))).collect()
    }

    /// Adds the points that aren't nodes yet, and gives the cells by nodes.
    fn add(self, skin: &mut Skin, face: Id<Face>) -> Result<Vec<[u32; 4]>, Fault> {
        let mut numbers = Vec::with_capacity(self.points.len());
        for &(at, uv, node) in &self.points {
            numbers.push(match node {
                Some(node) => node,
                None => skin.add_node(at, Spot::Face(face, uv))?,
            });
        }
        Ok(self.cells().into_iter().map(|cell| cell.map(|k| numbers[k])).collect())
    }
}

/// Adds a net between four sides of nodes, which follow each other with the face on their left. Opposite ones have to be of the same length.
/// The first row of cells is at the first side. Nobody looks whether the cells are good.
pub fn add_between_sides(geometry: &dyn Geometry, skin: &mut Skin, face: Id<Face>, sides: [Vec<u32>; 4]) -> Result<Vec<[u32; 4]>, Fault> {
    let detail = || String::from("opposite sides of a net have different numbers of nodes");
    let net = rectangle(geometry, skin, face, sides).ok_or_else(|| Fault::new(INTERNAL, Subject::Face(face.number()), detail()))?;
    net.add(skin, face)
}

/// The same between two rings. The first one has the face on its left, and each of its nodes is across from the same one of the other.
/// Rows are at `parts` of the way, from 0 to 1.
pub fn add_between_rings(
    geometry: &dyn Geometry, skin: &mut Skin, face: Id<Face>, rings: [&[u32]; 2], parts: &[f64],
) -> Result<Vec<[u32; 4]>, Fault> {
    between_rings(geometry, skin, face, rings, parts).add(skin, face)
}
