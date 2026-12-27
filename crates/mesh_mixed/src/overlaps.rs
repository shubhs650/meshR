//! Which solids of a mesh are in the same place. `docs/algorithms/overlap.md` has the method.
//!
//! Rounding may decide here. A pair that is named without need costs nothing but a line, and one that is missing is refused by the checker.

use std::collections::{BTreeMap, BTreeSet};

use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub};
use mesh_core::Mesh;

use crate::Sets;
use crate::near::on_triangle;
use crate::ties::middles;

/// Two solids that are in the same place, by the elements of both
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlap {
    pub bodies: [u32; 2],
    /// About how much both have, or 0 if their surfaces only touch or cross where no line of the grid came by
    pub volume: f64,
    /// A place in both, or where they touch
    pub at: Vector,
}

/// Lines in each direction through the box that two solids have in common
const LINES: usize = 96;

type Bounds = [Vector; 2];

/// Curved sides are divided into so many parts each way.
const FINE: usize = 4;

/// The place on a side of an element by its shape functions, with a middle node or the middle for each edge: for three corners at two of the parts that add
/// up to 1, and for four at a place in the unit square
fn on_facet(at: &[Vector], own: &[Vector], [u, v]: [f64; 2]) -> Vector {
    let sum = |weights: &[(f64, Vector)]| weights.iter().fold([0.0; 3], |sum, &(weight, at)| add(sum, scale(at, weight)));
    if at.len() == 3 {
        let part = [1.0 - u - v, u, v];
        let all: Vec<(f64, Vector)> = (0..3).flat_map(|k| [(part[k] * (2.0 * part[k] - 1.0), at[k]), (4.0 * part[k] * part[(k + 1) % 3], own[k])]).collect();
        return sum(&all);
    }
    let (x, y) = (2.0 * u - 1.0, 2.0 * v - 1.0);
    let signs = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let corners = signs.iter().zip(at).map(|(&[a, b], &at)| (0.25 * (1.0 + a * x) * (1.0 + b * y) * (a * x + b * y - 1.0), at));
    let sides = [0.5 * (1.0 - x * x) * (1.0 - y), 0.5 * (1.0 - y * y) * (1.0 + x), 0.5 * (1.0 - x * x) * (1.0 + y), 0.5 * (1.0 - y * y) * (1.0 - x)];
    let all: Vec<(f64, Vector)> = corners.chain(sides.into_iter().zip(own.iter().copied())).collect();
    sum(&all)
}

/// Flat pieces of a facet, and about how far those may be from the element's own side. A flat facet has as few as there are.
fn pieces_of(mesh: &Mesh, corners: &[u32], middles: &BTreeMap<[u32; 2], u32>) -> (Vec<[Vector; 3]>, f64) {
    let count = corners.len();
    let at: Vec<Vector> = corners.iter().map(|&node| mesh.position(node)).collect();
    let halves: Vec<Vector> = (0..count).map(|k| scale(add(at[k], at[(k + 1) % count]), 0.5)).collect();
    let own: Vec<Vector> = (0..count).map(|k| {
        let (a, b) = (corners[k], corners[(k + 1) % count]);
        middles.get(&[a.min(b), a.max(b)]).map_or(halves[k], |&node| mesh.position(node))
    }).collect();
    let bend = own.iter().zip(&halves).map(|(own, half)| distance(*own, *half)).fold(0.0, f64::max);
    let warp = if count == 4 { 0.5 * distance(scale(add(at[0], at[2]), 0.5), scale(add(at[1], at[3]), 0.5)) } else { 0.0 };
    let least = 2.0 * mesh.frame.step();
    let fine = if bend + warp > least { FINE } else { 1 };
    let place = |i: usize, j: usize| on_facet(&at, &own, [i as f64 / fine as f64, j as f64 / fine as f64]);
    let mut pieces = Vec::new();
    for i in 0..fine {
        for j in 0..if count == 3 { fine - i } else { fine } {
            pieces.push([place(i, j), place(i + 1, j), place(i, j + 1)]);
            if count == 4 || i + j + 1 < fine {
                pieces.push([place(i + 1, j), place(i + 1, j + 1), place(i, j + 1)]);
            }
        }
    }
    // A parabola leaves the straight way between two of its places by the square of their distance, and so does what is between lines that turn.
    // Three corners bend along all of their sides at once.
    (pieces, (2.0 * bend + warp) / (fine * fine) as f64)
}

/// The surface of a solid in flat pieces that turn counterclockwise seen from outside, each with how far the true side of the element may be from it
struct Skin {
    pieces: Vec<([Vector; 3], f64)>,
    bounds: Bounds,
}

fn around(points: impl Iterator<Item = Vector>) -> Bounds {
    points.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))])
}

fn are_apart(one: &Bounds, other: &Bounds, room: f64) -> bool {
    (0..3).any(|k| one[1][k] + room < other[0][k] || other[1][k] + room < one[0][k])
}

/// The common box of two others, or none if it is thinner than `least`
fn common(one: &Bounds, other: &Bounds, least: f64) -> Option<Bounds> {
    let both = [[0, 1, 2].map(|k| one[0][k].max(other[0][k])), [0, 1, 2].map(|k| one[1][k].min(other[1][k]))];
    (0..3).all(|k| both[1][k] - both[0][k] > least).then_some(both)
}

/// Which way a point is from a side, the same for both pieces at the side but for the sign: never 0
fn is_left([p, q]: [[f64; 2]; 2], at: [f64; 2]) -> bool {
    let is_turned = p > q;
    let [p, q] = if is_turned { [q, p] } else { [p, q] };
    ((q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0]) > 0.0) != is_turned
}

/// Where lines along an axis pass a solid's surface, and whether they go in there
fn hits(skin: &Skin, axis: usize, bounds: &Bounds) -> Vec<Vec<(f64, bool)>> {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let wide = [u, v].map(|k| (bounds[1][k] - bounds[0][k]) / LINES as f64);
    let start = [u, v].map(|k| bounds[0][k]);
    let mut lines: Vec<Vec<(f64, bool)>> = vec![Vec::new(); LINES * LINES];
    for (piece, _) in &skin.pieces {
        let flat = piece.map(|at| [at[u], at[v]]);
        let range = |k: usize| {
            let [low, high] = [f64::min, f64::max].map(|pick: fn(f64, f64) -> f64| pick(pick(flat[0][k], flat[1][k]), flat[2][k]));
            let place = |x: f64| ((x - start[k]) / wide[k] - 0.5).max(0.0) as usize;
            if wide[k] > 0.0 { place(low)..(place(high) + 2).min(LINES) } else { 0..0 }
        };
        let [a, b, c] = *piece;
        let normal = cross(sub(b, a), sub(c, a));
        if normal[axis] == 0.0 {
            continue;
        }
        for i in range(0) {
            for j in range(1) {
                let at = [start[0] + (i as f64 + 0.5) * wide[0], start[1] + (j as f64 + 0.5) * wide[1]];
                let ways = [[flat[0], flat[1]], [flat[1], flat[2]], [flat[2], flat[0]]].map(|side| is_left(side, at));
                if ways[0] == ways[1] && ways[1] == ways[2] {
                    let by = (normal[u] * (at[0] - a[u]) + normal[v] * (at[1] - a[v])) / normal[axis];
                    lines[i * LINES + j].push((a[axis] - by, normal[axis] < 0.0));
                }
            }
        }
    }
    lines
}

/// The stretches of a line within a solid. None if it doesn't come out as often as it goes in.
fn within(mut hits: Vec<(f64, bool)>) -> Option<Vec<[f64; 2]>> {
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let (mut found, mut deep, mut start) = (Vec::new(), 0, 0.0);
    for (at, is_in) in hits {
        if is_in {
            start = if deep == 0 { at } else { start };
            deep += 1;
        } else {
            deep -= 1;
            if deep == 0 {
                found.push([start, at]);
            }
        }
        if deep < 0 {
            return None;
        }
    }
    (deep == 0).then_some(found)
}

/// About how much two solids have in common, by lines along one axis, with the longest stretch in both and its middle
fn along(skins: [&Skin; 2], axis: usize, bounds: &Bounds) -> (f64, f64, Vector) {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let wide = [u, v].map(|k| (bounds[1][k] - bounds[0][k]) / LINES as f64);
    let [one, other] = skins.map(|skin| hits(skin, axis, bounds));
    let (mut sum, mut longest, mut place) = (0.0, 0.0, [0.0; 3]);
    for (number, (one, other)) in one.into_iter().zip(other).enumerate() {
        if one.is_empty() || other.is_empty() {
            continue;
        }
        let (Some(one), Some(other)) = (within(one), within(other)) else { continue };
        for a in &one {
            for b in &other {
                let (low, high) = (a[0].max(b[0]), a[1].min(b[1]));
                if high > low {
                    sum += high - low;
                    if high - low > longest {
                        longest = high - low;
                        place[axis] = 0.5 * (low + high);
                        place[u] = bounds[0][u] + ((number / LINES) as f64 + 0.5) * wide[0];
                        place[v] = bounds[0][v] + ((number % LINES) as f64 + 0.5) * wide[1];
                    }
                }
            }
        }
    }
    (sum * wide[0] * wide[1], longest, place)
}

/// Whether two flat pieces are within some distance of each other, with a place
fn are_near(one: &[Vector; 3], other: &[Vector; 3], room: f64) -> Option<Vector> {
    let near = |points: &[Vector; 3], piece: &[Vector; 3]| points.iter().copied().find(|&at| distance(on_triangle(at, *piece), at) <= room);
    if let Some(at) = near(one, other).or_else(|| near(other, one)) {
        return Some(at);
    }
    let sides = |[a, b, c]: [Vector; 3]| [[a, b], [b, c], [c, a]];
    // Two sides that pass each other closely
    for [p, q] in sides(*one) {
        for [r, s] in sides(*other) {
            let (d, e, w) = (sub(q, p), sub(s, r), sub(p, r));
            let (a, b, c, f, g) = (dot(d, d), dot(d, e), dot(e, e), dot(d, w), dot(e, w));
            let whole = a * c - b * b;
            let s1 = if whole > 0.0 { ((b * g - c * f) / whole).clamp(0.0, 1.0) } else { 0.0 };
            let t = if c > 0.0 { ((b * s1 + g) / c).clamp(0.0, 1.0) } else { 0.0 };
            let s1 = if a > 0.0 { ((b * t - f) / a).clamp(0.0, 1.0) } else { 0.0 };
            let (on_one, on_other) = (add(p, scale(d, s1)), add(r, scale(e, t)));
            if distance(on_one, on_other) <= room {
                return Some(on_one);
            }
        }
    }
    // A side that goes through the other piece
    let through = |[p, q]: [Vector; 2], piece: &[Vector; 3]| {
        let normal = cross(sub(piece[1], piece[0]), sub(piece[2], piece[0]));
        let (from, to) = (dot(sub(p, piece[0]), normal), dot(sub(q, piece[0]), normal));
        let at = add(p, scale(sub(q, p), from / (from - to)));
        ((from < 0.0) != (to < 0.0) && distance(on_triangle(at, *piece), at) <= room.max(1e-9 * distance(p, q))).then_some(at)
    };
    sides(*one).into_iter().find_map(|side| through(side, other)).or_else(|| sides(*other).into_iter().find_map(|side| through(side, one)))
}

/// Where the surfaces of two solids touch or cross, if they do
fn touch(skins: [&Skin; 2], bounds: &Bounds, room: f64) -> Option<Vector> {
    let mut all: Vec<(Bounds, usize, usize)> = Vec::new();
    for (own, skin) in skins.iter().enumerate() {
        for (number, (piece, bend)) in skin.pieces.iter().enumerate() {
            let around = around(piece.iter().copied());
            let own_bounds = [around[0].map(|x| x - bend - room), around[1].map(|x| x + bend + room)];
            if !are_apart(&own_bounds, bounds, 0.0) {
                all.push((own_bounds, own, number));
            }
        }
    }
    all.sort_by(|a, b| a.0[0][0].total_cmp(&b.0[0][0]).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (place, one) in all.iter().enumerate() {
        for other in all[place + 1..].iter().take_while(|other| other.0[0][0] <= one.0[1][0]).filter(|other| other.1 != one.1 && !are_apart(&one.0, &other.0, 0.0)) {
            let [a, b] = [one, other].map(|own| &skins[own.1].pieces[own.2]);
            if let Some(at) = are_near(&a.0, &b.0, a.1 + b.1 + room) {
                return Some(at);
            }
        }
    }
    None
}

/// Pairs of some solids that are in the same place, or whose surfaces touch. Those that hang together by nodes were meshed together and aren't asked.
pub fn overlaps(mesh: &Mesh, loose: &[u32]) -> Vec<Overlap> {
    if loose.len() < 2 {
        return Vec::new();
    }
    let mut parts = Sets::new(mesh.nodes().len());
    let mut first: BTreeMap<u32, u32> = BTreeMap::new();
    for block in mesh.blocks().iter().filter(|block| block.shape().dimension() == 3) {
        for element in 0..block.len() {
            let nodes = block.nodes(element);
            nodes[1..].iter().for_each(|&node| parts.join(nodes[0] as usize, node as usize));
            first.entry(mesh.regions[block.region(element) as usize].body).or_insert(nodes[0]);
        }
    }
    let own: Vec<(u32, usize)> = loose.iter().filter_map(|body| Some((*body, parts.first(*first.get(body)? as usize)))).collect::<BTreeSet<(u32, usize)>>().into_iter().collect();
    let faces: BTreeSet<u32> = mesh.facets.iter().map(|facet| facet.face).collect();
    let middles = middles(mesh, &faces);
    let of: BTreeMap<u32, usize> = own.iter().enumerate().map(|(place, own)| (own.0, place)).collect();
    let mut skins: Vec<Skin> = own.iter().map(|_| Skin { pieces: Vec::new(), bounds: around(std::iter::empty()) }).collect();
    for facet in mesh.facets.iter().filter(|facet| facet.front != facet.back) {
        for (body, is_outward) in [(facet.back, true), (facet.front, false)] {
            let Some(&place) = body.and_then(|body| of.get(&body)) else { continue };
            let (pieces, bend) = pieces_of(mesh, facet.corners(), &middles);
            skins[place].pieces.extend(pieces.into_iter().map(|[a, b, c]| (if is_outward { [a, b, c] } else { [a, c, b] }, bend)));
        }
    }
    for skin in &mut skins {
        skin.bounds = around(skin.pieces.iter().flat_map(|piece| piece.0));
    }
    let room = 4.0 * mesh.frame.step();
    let pairs: Vec<[usize; 2]> = (0..own.len()).flat_map(|a| (a + 1..own.len()).map(move |b| [a, b])).filter(|&[a, b]| own[a].1 != own[b].1).collect();
    let found = crew::map(pairs.len(), &|number| {
        let both = pairs[number].map(|place| &skins[place]);
        let bend = both.map(|skin| skin.pieces.iter().map(|piece| piece.1).fold(0.0, f64::max));
        if are_apart(&both[0].bounds, &both[1].bounds, bend[0] + bend[1] + room) {
            return None;
        }
        let bodies = pairs[number].map(|place| own[place].0);
        if let Some(bounds) = common(&both[0].bounds, &both[1].bounds, room) {
            let mut ways = [0, 1, 2].map(|axis| along(both, axis, &bounds));
            ways.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (_, longest, at) = ways.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            if longest > room {
                // Something thin may have been missed in two directions.
                return Some(Overlap { bodies, volume: if ways[1].0 > 0.0 { ways[1].0 } else { ways[2].0 }, at });
            }
        }
        let near = [0, 1].map(|end| [0, 1, 2].map(|k| if end == 0 { both[0].bounds[0][k].max(both[1].bounds[0][k]) - bend[0] - bend[1] } else { both[0].bounds[1][k].min(both[1].bounds[1][k]) + bend[0] + bend[1] }));
        touch(both, &near, room).map(|at| Overlap { bodies, volume: 0.0, at })
    });
    found.into_iter().flatten().collect()
}
