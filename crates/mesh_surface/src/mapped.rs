//! Quadrilaterals on faces with four corners and on those between two rings. `docs/algorithms/quad-mesh.md` describes the method.

use arena::Id;
use fault::{Fault, INTERNAL, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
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

/// Pairs of edges that should have the same number of segments, so that the face between them can be mapped. Only faces of sheets count.
pub fn alike(geometry: &dyn Geometry) -> Vec<[Id<Edge>; 2]> {
    let topology = geometry.topology();
    let sheets = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Sheet);
    let faces: Vec<Id<Face>> = sheets
        .flat_map(|body| &topology.bodies[body].shells)
        .flat_map(|&shell| &topology.shells[shell].faces)
        .map(|side| side.face)
        .collect();
    let mut found = Vec::new();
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
                found.push([*one, *other]);
            }
        }
    }
    found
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
pub struct Net {
    /// Along a row
    width: usize,
    points: Vec<NetPoint>,
    /// Whether the last point of a row is next to the first one
    is_ring: bool,
}

/// Adds the cells of a face that maps to a rectangle or a ring, if all of them are good. If not, nothing changes.
pub fn map(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>],
) -> Option<Vec<[u32; 4]>> {
    net_on(geometry, sizes, skin, face, by_edge)?.add(skin, face).ok()
}

/// The points of such a face
pub(crate) fn net_on(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>]) -> Option<Net> {
    let is_good = |net: &Net| are_good(geometry, sizes, face, &net.points, &net.cells(), None);
    match outline(geometry, face)? {
        Outline::Corners(sides) => rectangle(geometry, skin, face, sides.map(|side| nodes_along(&side, by_edge))).filter(is_good),
        Outline::Rings(rings) => {
            let rings = rings.map(|side| nodes_along(&side, by_edge));
            // Where some places need smaller cells than others, all rows may have to be as close as there.
            [false, true].into_iter().filter_map(|is_least| ring(geometry, sizes, skin, face, rings.clone(), is_least)).find(is_good)
        }
    }
}

/// The cosine of how far the normal may turn along a side near the tip of a cone: 50 degrees, since eight sides go around it
const BENT: f64 = 0.642;

/// A point of a face with its parameters, and its node if it has one already
type NetPoint = (Vector, [f64; 2], Option<u32>);

/// Whether cells are neither too large for the wanted sizes nor too crooked
fn are_good(geometry: &dyn Geometry, sizes: &dyn Sizes, face: Id<Face>, points: &[NetPoint], cells: &[[usize; 4]], tip: Option<u32>) -> bool {
    // A cone has no normal at its tip.
    let normal = |point: &NetPoint| if tip.is_some() && point.2 == tip { None } else { Some(geometry.on_face(face, point.1).normal) };
    let normals: Vec<Option<Vector>> = points.iter().map(normal).collect();
    let own_sizes: Vec<f64> = points.iter().map(|point| sizes.on_face(face, &geometry.on_face(face, point.1))).collect();
    let size_at_loop = if tip.is_some() { own_sizes.iter().copied().fold(0.0, f64::max) } else { 0.0 };
    cells.iter().all(|cell| {
        let corners = cell.map(|k| points[k].0);
        let is_small = (0..4).all(|k| {
            let next = (k + 1) % 4;
            // Segments on edges are as they are.
            let is_given = points[cell[k]].2.is_some() && points[cell[next]].2.is_some();
            // Towards a tip a cone gets ever rounder, and small sizes are meant for the way around it. Along it, the loop's size will do.
            let straight = match [normals[cell[k]], normals[cell[next]]] {
                [Some(one), Some(other)] if tip.is_some() && dot(one, other) < BENT => 0.0,
                _ => size_at_loop,
            };
            is_given || distance(corners[k], corners[next]) <= LONGEST * own_sizes[cell[k]].max(own_sizes[cell[next]]).max(straight)
        });
        // The normals themselves may not turn too far either.
        let turns = (0..4).any(|k| matches!([normals[cell[k]], normals[cell[(k + 1) % 4]]], [Some(one), Some(other)] if dot(one, other) < 0.5));
        is_small && !turns && sines(&corners, &cell.map(|k| normals[k])) >= LEAST
    })
}

/// Adds the points that aren't nodes yet, and gives the nodes of all.
fn numbered(points: Vec<NetPoint>, skin: &mut Skin, face: Id<Face>) -> Result<Vec<u32>, Fault> {
    points.into_iter().map(|(at, uv, node)| match node {
        Some(node) => Ok(node),
        None => skin.add_node(at, Spot::Face(face, uv)),
    }).collect()
}

/// The outline of a face with one loop that goes straight on everywhere, like a disc, or like a cone with a tip in its middle
pub fn disc(geometry: &dyn Geometry, face: Id<Face>) -> Option<Side> {
    let own = &geometry.topology().faces[face];
    let [ring] = &own.loops[..] else { return None };
    let steps: Side = ring.edges.iter().map(|step| (step.edge, step.is_forward)).collect();
    let is_ring = steps.len() == 1 && geometry.topology().edges[steps[0].0].ends.is_none();
    let goes_on = |k: usize| is_corner(geometry, face, steps[(k + steps.len() - 1) % steps.len()], steps[k]) == Some(false);
    (own.points.len() <= 1 && (is_ring || (0..steps.len()).all(goes_on)) && bends_one_way(geometry, face, &steps)).then_some(steps)
}

/// Where a loop bends out of its face more than this part of what it bends into it, rings don't follow it any more, as with a star.
const DENT: f64 = 0.2;

/// Whether a loop turns to the same side everywhere, seen on the face. Around a face deeper than half a ball it is the outer side, and around half a ball it
/// goes straight on.
fn bends_one_way(geometry: &dyn Geometry, face: Id<Face>, side: &Side) -> bool {
    const PLACES: usize = 24;
    // How much of a bend is there because of rounding, at most
    const NOTHING: f64 = 1e-6;
    let bends = side.iter().flat_map(|&(edge, is_forward)| {
        let range = geometry.edge_range(edge);
        (0..PLACES).filter_map(move |k| {
            let at = geometry.on_edge(edge, range.low + (range.high - range.low) * (k as f64 + 0.5) / PLACES as f64);
            let normal = geometry.on_face(face, geometry.project_to_face(face, at.point).uv).normal;
            let speed = length(at.first);
            let bend = scale(cross(at.first, at.second), 1.0 / speed.powi(3));
            let into = dot(bend, normal) * if is_forward { 1.0 } else { -1.0 };
            into.is_finite().then_some((into, length(bend)))
        })
    });
    let (least, most, all) = bends.fold((0.0f64, 0.0f64, 0.0f64), |(least, most, all), (into, bend)| (least.min(into), most.max(into), all.max(bend)));
    let nothing = NOTHING * all;
    -least <= DENT * most + nothing || most <= -DENT * least + nothing
}

/// Half of the diagonal of the square in the middle of a disc, and how far its sides are bent outwards, as parts of the radius
const SQUARE: f64 = 0.62;
const BULGE: f64 = 0.12;
/// A disc is a dome if its normal turns by more than 45 degrees between its middle and its loop. There, sides are at most this many times as long as
/// wanted.
const DOME: f64 = 0.7;
const LONG: f64 = 1.2;

/// How many pieces a spoke has
const SPOKE: usize = 16;

/// Ways on a face like a disc from its middle to each place along its loop. The face may be as deep as a dished head, or deeper than half a ball.
fn spokes(geometry: &dyn Geometry, face: Id<Face>, around: &[Vector], tip: Option<Vector>) -> Vec<Vec<Vector>> {
    let count = around.len();
    let middle = scale(around.iter().fold([0.0; 3], |sum, &at| add(sum, at)), 1.0 / count as f64);
    // At the loop of a deep face, the ways into it have a direction in common. Its middle lies there.
    let inward = (0..count).fold([0.0; 3], |sum, k| {
        let along = sub(around[(k + 1) % count], around[(k + count - 1) % count]);
        let normal = geometry.on_face(face, geometry.project_to_face(face, around[k]).uv).normal;
        let inward = cross(normal, along);
        add(sum, scale(inward, 1.0 / (length(inward) * count as f64)))
    });
    let middle = tip.unwrap_or_else(|| geometry.project_to_face(face, add(middle, scale(inward, geometry.area(face).value.sqrt()))).point);
    around.iter().map(|&end| {
        // The surface is nearer to a straight way than its other side is, unless the face is almost a whole ball.
        let on = |piece: usize| geometry.project_to_face(face, add(middle, scale(sub(end, middle), piece as f64 / SPOKE as f64))).point;
        std::iter::once(middle).chain((1..SPOKE).map(on)).chain([end]).collect()
    }).collect()
}

/// The place at a part of a way's length
fn place_at(way: &[Vector], part: f64) -> Vector {
    let parts = parts(way);
    let piece = parts.partition_point(|&at| at < part).clamp(1, way.len() - 1);
    let [low, high] = [parts[piece - 1], parts[piece]];
    let t = if high > low { (part - low) / (high - low) } else { 0.0 };
    add(scale(way[piece - 1], 1.0 - t), scale(way[piece], t))
}

/// Adds the cells of a face like a disc, if all of them are good: a square in the middle, and rings around it. The number of nodes along its loop has
/// to be a multiple of 4, or of 8 if there is a tip, so that a node is in the middle.
pub fn map_disc(
    geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, face: Id<Face>, by_edge: &[Vec<[u32; 2]>],
) -> Option<Vec<[u32; 4]>> {
    let mut ring = nodes_along(&disc(geometry, face)?, by_edge);
    ring.pop();
    let count = ring.len();
    let tip = geometry.topology().faces[face].points.first().and_then(|&vertex| skin.spots.iter().position(|spot| *spot == Spot::Vertex(vertex)));
    if count % if tip.is_some() { 8 } else { 4 } != 0 || count < 8 {
        return None;
    }
    let tip = tip.map(|node| node as u32);
    let across = count / 4;
    let around: Vec<Vector> = ring.iter().map(|&node| skin.position(node)).collect();
    let spokes = spokes(geometry, face, &around, tip.map(|tip| skin.position(tip)));
    // The place at a part of the way from the middle to the loop, and at so many nodes along the loop
    let place = |part: f64, along: f64| {
        let along = along.rem_euclid(count as f64);
        let k = (along.floor() as usize).min(count - 1);
        let [one, other] = [&spokes[k], &spokes[(k + 1) % count]].map(|spoke| place_at(spoke, part));
        geometry.project_to_face(face, add(scale(one, 1.0 - (along - k as f64)), scale(other, along - k as f64)))
    };
    // Of a node of the square, whose corners are across from the first node and each quarter of the loop after it
    let quarter = across as f64;
    let in_square = |i: usize, j: usize| {
        let [x, y] = [i, j].map(|k| 2.0 * k as f64 / quarter - 1.0);
        // The sides bend outwards, most in their middle.
        let half = SQUARE / std::f64::consts::SQRT_2;
        let (u, v) = (half * x * (1.0 + BULGE * (1.0 - y * y)), half * y * (1.0 + BULGE * (1.0 - x * x)));
        let part = u.hypot(v);
        // The corner at -1, -1 is the first one.
        let angle = (v.atan2(u) + 0.75 * std::f64::consts::PI) / std::f64::consts::TAU;
        (part, angle * count as f64)
    };
    // The places around the square, in the order of the loop
    let edge_of_square = |k: usize| {
        let (side, step) = (k / across, k % across);
        match side {
            0 => (step, 0),
            1 => (across, step),
            2 => (across - step, across),
            _ => (0, across - step),
        }
    };
    let radius = spokes.iter().map(|spoke| spoke.windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>()).sum::<f64>() / count as f64;
    let size = around.iter().map(|&at| {
        let on = geometry.project_to_face(face, at);
        sizes.on_face(face, &geometry.on_face(face, on.uv))
    }).sum::<f64>() / count as f64;
    let rows = ((0.9 * (1.0 - SQUARE * 0.75) * radius / size).round() as usize).max(1);
    // On a dome, longer sides turn too far. The longest ones end at the middle of the square's sides.
    let turn = |spoke: &Vec<Vector>| {
        let [low, high] = [spoke[0], spoke[spoke.len() - 1]].map(|at| geometry.on_face(face, geometry.project_to_face(face, at).uv).normal);
        dot(low, high)
    };
    let is_dome = spokes.iter().any(|spoke| turn(spoke) < DOME);
    let longest = (1.0 - SQUARE * std::f64::consts::FRAC_1_SQRT_2 * (1.0 + BULGE)) * radius;
    let rows = if is_dome { rows.max((longest / (LONG * size)).ceil() as usize) } else { rows };

    // Numbers: the loop, the rings inside of it, and then the square with its border
    let mut points: Vec<NetPoint> = Vec::new();
    points.extend(ring.iter().zip(&around).map(|(&node, &at)| (at, geometry.project_to_face(face, at).uv, Some(node))));
    for row in 1..rows {
        for k in 0..count {
            let (i, j) = edge_of_square(k);
            let (part, along) = in_square(i, j);
            // Angles in the square are a little off those of the loop.
            let along = along + count as f64 * ((k as f64 - along) / count as f64).round();
            let t = row as f64 / rows as f64;
            let on = place(1.0 + t * (part - 1.0), k as f64 + t * (along - k as f64));
            points.push((on.point, on.uv, None));
        }
    }
    let first = points.len();
    for j in 0..=across {
        for i in 0..=across {
            let (part, along) = in_square(i, j);
            let on = place(part, along);
            points.push((on.point, on.uv, tip.filter(|_| 2 * i == across && 2 * j == across)));
        }
    }
    let square = |i: usize, j: usize| first + j * (across + 1) + i;
    let on_ring = |row: usize, k: usize| {
        let k = k % count;
        if row == rows {
            let (i, j) = edge_of_square(k);
            square(i, j)
        } else {
            row * count + k
        }
    };
    let mut cells: Vec<[usize; 4]> = Vec::new();
    for row in 0..rows {
        cells.extend((0..count).map(|k| [on_ring(row, k), on_ring(row, k + 1), on_ring(row + 1, k + 1), on_ring(row + 1, k)]));
    }
    for j in 0..across {
        cells.extend((0..across).map(|i| [square(i, j), square(i + 1, j), square(i + 1, j + 1), square(i, j + 1)]));
    }
    if !are_good(geometry, sizes, face, &points, &cells, tip) {
        return None;
    }
    let numbers = numbered(points, skin, face).ok()?;
    Some(cells.into_iter().map(|cell| cell.map(|k| numbers[k])).collect())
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
    // Where the lines between opposite sides cross in the unit square
    let cross_at = |i: usize, j: usize| {
        let (a, b, c, d) = (along_low[i], along_high[i], along_left[j], along_right[j]);
        let v = (c + a * (d - c)) / (1.0 - (b - a) * (d - c));
        (a + v * (b - a), v)
    };
    let laid = |inner: &dyn Fn(usize, usize) -> (Vector, [f64; 2])| {
        let mut points = Vec::with_capacity(width * height);
        for j in 0..height {
            for i in 0..width {
                let node = if j == 0 { Some(low[i]) } else if j == height - 1 { Some(high[i]) } else if i == 0 { Some(left[j]) } else if i == width - 1 { Some(right[j]) } else { None };
                points.push(match node {
                    Some(node) => {
                        let at = skin.position(node);
                        (at, geometry.project_to_face(face, at).uv, Some(node))
                    }
                    None => {
                        let (at, uv) = inner(i, j);
                        (at, uv, None)
                    }
                });
            }
        }
        Net { width, points, is_ring: false }
    };
    let mix = |p: Vector, q: Vector, t: f64| add(scale(p, 1.0 - t), scale(q, t));
    let net = laid(&|i, j| {
        let (u, v) = cross_at(i, j);
        let between_ends = add(mix(places[0][i], places[2][i], v), mix(places[3][j], places[1][j], u));
        let corners = mix(mix(places[0][0], places[0][width - 1], u), mix(places[2][0], places[2][width - 1], u), v);
        let on = geometry.project_to_face(face, sub(between_ends, corners));
        (on.point, on.uv)
    });
    // Where opposite sides bulge different ways, as at the two ends of a bent tube, a point between them is far from the surface, and its projection may be anywhere. The
    // parameters know nothing of that.
    let Some(ways) = unrolled(geometry, face, &places).filter(|_| width > 2 && height > 2) else { return Some(net) };
    let ranges = geometry.face_range(face);
    let in_parameters = laid(&|i, j| {
        let (u, v) = cross_at(i, j);
        let uv = [0, 1].map(|x| {
            let [low, right, high, left] = ways.each_ref().map(|side| |k: usize| side[k][x]);
            let mix = |p: f64, q: f64, t: f64| p + t * (q - p);
            let at = mix(low(i), high(i), v) + mix(left(j), right(j), u) - mix(mix(low(0), low(width - 1), u), mix(high(0), high(width - 1), u), v);
            ranges[x].period.map_or(at, |period| ranges[x].low + (at - ranges[x].low).rem_euclid(period))
        });
        (geometry.on_face(face, uv).point, uv)
    });
    Some(if in_parameters.evenness() > CLEARLY * net.evenness() { in_parameters } else { net })
}

/// The net in space stays unless the one in the parameters is this many times as even.
const CLEARLY: f64 = 1.1;

/// The parameters along the sides of a net, going on over the end of a period, for a surface that has one. None if they don't come back to where they began
fn unrolled(geometry: &dyn Geometry, face: Id<Face>, places: &[Vec<Vector>; 4]) -> Option<[Vec<[f64; 2]>; 4]> {
    let ranges = geometry.face_range(face);
    if ranges.iter().all(|range| range.period.is_none()) {
        return None;
    }
    let along = |side: &[Vector], from: Option<[f64; 2]>| {
        let mut last = from;
        side.iter().map(|&point| {
            let mut uv = geometry.project_to_face(face, point).uv;
            if let Some(last) = last {
                for x in 0..2 {
                    uv[x] += ranges[x].period.map_or(0.0, |period| period * ((last[x] - uv[x]) / period).round());
                }
            }
            last = Some(uv);
            uv
        }).collect::<Vec<[f64; 2]>>()
    };
    let low = along(&places[0], None);
    let right = along(&places[1], low.last().copied());
    let left = along(&places[3], low.first().copied());
    let high = along(&places[2], left.last().copied());
    let [one, other] = [*high.last()?, *right.last()?];
    let closes = (0..2).all(|x| (one[x] - other[x]).abs() <= 1e-6 * (ranges[x].high - ranges[x].low));
    closes.then_some([low, right, high, left])
}

/// The net between two rings, with rows as the sizes ask for on average, or `is_least` everywhere
fn ring(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &Skin, face: Id<Face>, [mut one, mut other]: [Vec<u32>; 2], is_least: bool) -> Option<Net> {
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
    let mut sums = vec![0.0f64; PIECES + 1];
    let ways = if is_least { count } else { 4.min(count) };
    for way in 0..ways {
        let k = way * count / ways;
        let mut last = place(k, 0.0);
        for piece in 1..=PIECES {
            let next = place(k, piece as f64 / PIECES as f64);
            let size = [last.1, next.1].map(|uv| sizes.on_face(face, &geometry.on_face(face, uv)));
            let step = 2.0 * distance(last.0, next.0) / (size[0] + size[1]);
            sums[piece] = if is_least { sums[piece].max(step) } else { sums[piece] + step / ways as f64 };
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
    /// How many points a row has
    pub fn width(&self) -> usize {
        self.width
    }

    /// How many rows there are
    pub fn height(&self) -> usize {
        self.points.len() / self.width
    }

    /// Whether the last point of a row is next to the first one
    pub fn is_ring(&self) -> bool {
        self.is_ring
    }

    pub fn point(&self, number: usize) -> Vector {
        self.points[number].0
    }

    /// The parameters of a point
    pub fn uv(&self, number: usize) -> [f64; 2] {
        self.points[number].1
    }

    /// The node that a point has already
    pub fn node(&self, number: usize) -> Option<u32> {
        self.points[number].2
    }

    /// The shortest step over the longest one in the row or column where that is the least
    fn evenness(&self) -> f64 {
        let ratio = |steps: &mut dyn Iterator<Item = [usize; 2]>| {
            let [least, most] = steps.map(|[a, b]| distance(self.points[a].0, self.points[b].0)).fold([f64::INFINITY, 0.0], |[least, most], step| [step.min(least), step.max(most)]);
            if most > 0.0 { least / most } else { 0.0 }
        };
        let rows = (0..self.height()).map(|j| ratio(&mut (1..self.width).map(|i| [j * self.width + i - 1, j * self.width + i])));
        let columns = (0..self.width).map(|i| ratio(&mut (1..self.height()).map(|j| [(j - 1) * self.width + i, j * self.width + i])));
        rows.chain(columns).fold(f64::INFINITY, f64::min)
    }

    /// All cells row by row, by the numbers of their points
    pub fn cells(&self) -> Vec<[usize; 4]> {
        let across = if self.is_ring { self.width } else { self.width - 1 };
        let cell = |j: usize, i: usize| {
            let next = (i + 1) % self.width;
            [j * self.width + i, j * self.width + next, (j + 1) * self.width + next, (j + 1) * self.width + i]
        };
        (0..self.height() - 1).flat_map(|j| (0..across).map(move |i| cell(j, i))).collect()
    }

    /// Adds the points that aren't nodes yet, and gives the cells by nodes.
    pub fn add(self, skin: &mut Skin, face: Id<Face>) -> Result<Vec<[u32; 4]>, Fault> {
        let cells = self.cells();
        let numbers = numbered(self.points, skin, face)?;
        Ok(cells.into_iter().map(|cell| cell.map(|k| numbers[k])).collect())
    }
}

/// The net between four sides of nodes, which follow each other with the face on their left. Opposite ones have to be of the same length.
/// The first row of cells is at the first side. Nobody looks whether the cells are good.
pub fn net_between_sides(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, sides: [Vec<u32>; 4]) -> Result<Net, Fault> {
    let detail = || String::from("opposite sides of a net have different numbers of nodes");
    rectangle(geometry, skin, face, sides).ok_or_else(|| Fault::new(INTERNAL, Subject::Face(face.number()), detail()))
}

/// The same between two rings. The first one has the face on its left, and each of its nodes is across from the same one of the other.
/// Rows are at `parts` of the way, from 0 to 1.
pub fn net_between_rings(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, rings: [&[u32]; 2], parts: &[f64]) -> Net {
    between_rings(geometry, skin, face, rings, parts)
}
