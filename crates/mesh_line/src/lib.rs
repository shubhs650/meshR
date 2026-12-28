//! Cuts the edges of a model into segments of the wanted sizes.

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::length;
use geom_api::{Edge, Geometry};
use size_field::Sizes;
use skin::{Segment, Skin, Spot};

/// The wanted size isn't a positive number at some point of an edge, or needs too many segments.
pub const BAD_SIZE: Reason = Reason("bad-size");

/// An edge is much too short for the elements beside it.
pub const SHORT_EDGE: Reason = Reason("short-edge");

/// The most segments of one edge
const MOST: usize = 10_000_000;

/// An element on an edge that is shorter than this part of the wanted size is as thin as that, and the checker takes everything below a millionth
/// for flat.
const TOO_SHORT: f64 = 2e-6;

/// How many pieces of an edge the integral uses for one segment
const FINE: f64 = 6.0;

/// A piece is halved while it wants this many times as many segments at one place as at another, as where the parameter of a spline suddenly runs faster,
const EVEN: f64 = 2.0;

/// but not once it has less than this part of a segment.
const LITTLE: f64 = 1e-3;

/// A smaller size that holds for less than this part of the size beside it doesn't count. The curves of real files have hooks at their ends that turn by a right angle
/// within a millionth of a millimetre, and a segment that ignores one is off by less than half of its length.
const BRIEF: f64 = 0.01;

/// Refuses a model with an edge beside which no element could be anything but flat.
pub fn check_lengths(geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<(), Fault> {
    for edge in geometry.topology().edges.ids() {
        let range = geometry.edge_range(edge);
        let middle = geometry.on_edge(edge, (range.low + range.high) / 2.0);
        let (long, size) = (geometry.length(edge).value, sizes.on_edge(edge, &middle));
        if long < TOO_SHORT * size {
            let detail = format!(
                "it is {:.2e} long, and the elements there would be {:.2e} large, so they would be flat: `remove-short-edges` makes a vertex of such an edge",
                long, size
            );
            return Err(Fault::new(SHORT_EDGE, Subject::Edge(edge.number()), detail).at(middle.point));
        }
    }
    Ok(())
}

/// Adds a node for each vertex and nodes along each edge, evenly in terms of the wanted size. An edge has at least one
/// segment, a closed one three, and all but one of those between the same two vertices two, so that no two segments have the same ends. Vertices and edges that the
/// skin has already stay as they are.
pub fn mesh_edges(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin) -> Result<(), Fault> {
    mesh_edges_alike(geometry, sizes, skin, &[])
}

/// The same, with as many segments as rows of elements go beside them
pub fn mesh_edges_in_rows(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin) -> Result<(), Fault> {
    let mut courses = courses(geometry, sizes)?;
    for course in &mut courses {
        course.count = rows(course.table[course.table.len() - 1].1).max(if course.is_closed { 3 } else { 1 });
    }
    cut_edges(geometry, skin, &courses, &courses.iter().map(|course| course.count).collect::<Vec<usize>>())
}

/// How many elements go through a wall, or along an edge, that is so many times the size long. They are too long by the same factor at most as too short, which also means that no
/// round number is between two answers: with the nearest whole number, a wall of 2.5 sizes gets 2 rows in one place and 3 in another.
pub fn rows(long: f64) -> usize {
    let mut rows = 1;
    while ((rows * (rows + 1)) as f64) < long * long {
        rows += 1;
    }
    rows
}

fn courses(geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<Vec<Course>, Fault> {
    geometry.topology().edges.ids().map(|edge| Course::of(geometry, sizes, edge)).collect()
}

/// As many segments as each edge of a group will have, for edges with these numbers of segments of their own and pairs that should have the same. All edges of a
/// group get as many as the one that needs the most. The pairs whose numbers are the closest come first, and those that would give an edge more than twice
/// what it needs stay apart: cells that are so much longer than wide are worse than a few triangles between them.
fn together(wanted: &[usize], pairs: &[[Id<Edge>; 2]]) -> Vec<usize> {
    let mut group: Vec<usize> = (0..wanted.len()).collect();
    let mut range: Vec<[usize; 2]> = wanted.iter().map(|&count| [count, count]).collect();
    let mut pairs: Vec<[usize; 2]> = pairs.iter().map(|pair| pair.map(|edge| edge.index())).collect();
    let closeness = |[a, b]: [usize; 2]| wanted[a].max(wanted[b]) as f64 / wanted[a].min(wanted[b]) as f64;
    pairs.sort_by(|one, other| closeness(*one).total_cmp(&closeness(*other)));
    for [one, other] in pairs {
        let (one, other) = (group[one], group[other]);
        let [least, most] = [range[one][0].min(range[other][0]), range[one][1].max(range[other][1])];
        if one != other && most <= (2 * least).max(least + 2) {
            range[one] = [least, most];
            group.iter_mut().filter(|own| **own == other).for_each(|own| *own = one);
        }
    }
    group.into_iter().map(|own| range[own][1]).collect()
}

/// The same, with as many segments on both edges of a pair, if they need about as many
pub fn mesh_edges_alike(geometry: &dyn Geometry, sizes: &dyn Sizes, skin: &mut Skin, pairs: &[[Id<Edge>; 2]]) -> Result<(), Fault> {
    let courses = courses(geometry, sizes)?;
    let counts = together(&courses.iter().map(|course| course.count).collect::<Vec<usize>>(), pairs);
    cut_edges(geometry, skin, &courses, &counts)
}

/// Edges between the same two vertices that would get one segment each, in groups of two at least. Those that the skin has already come first, and then the shortest
fn twins(geometry: &dyn Geometry, counts: &[usize], is_done: &[bool]) -> Vec<Vec<usize>> {
    let mut found = std::collections::BTreeMap::new();
    let edges = &geometry.topology().edges;
    for id in edges.ids() {
        if let (Some([a, b]), 1) = (edges[id].ends, counts[id.index()]) {
            found.entry([a.index().min(b.index()), a.index().max(b.index())]).or_insert_with(Vec::new).push(id);
        }
    }
    let mut groups: Vec<Vec<Id<Edge>>> = found.into_values().filter(|group| group.len() > 1).collect();
    for group in &mut groups {
        group.sort_by(|&one, &other| {
            let long = |edge: Id<Edge>| geometry.length(edge).value;
            is_done[other.index()].cmp(&is_done[one.index()]).then(long(one).total_cmp(&long(other)))
        });
    }
    groups.into_iter().map(|group| group.into_iter().map(|edge| edge.index()).collect()).collect()
}

fn cut_edges(geometry: &dyn Geometry, skin: &mut Skin, courses: &[Course], counts: &[usize]) -> Result<(), Fault> {
    let topology = geometry.topology();
    let mut known = vec![None; topology.vertices.len()];
    for (node, spot) in skin.spots.iter().enumerate() {
        if let Spot::Vertex(vertex) = spot {
            known[vertex.index()] = Some(node as u32);
        }
    }
    let mut is_done = vec![false; topology.edges.len()];
    let mut counts = counts.to_vec();
    for segment in &skin.segments {
        let edge = segment.edge.index();
        counts[edge] = if is_done[edge] { counts[edge] + 1 } else { 1 };
        is_done[edge] = true;
    }
    // Two edges with one segment each would be the same line, with nothing between them.
    for group in twins(geometry, &counts, &is_done) {
        group[1..].iter().for_each(|&edge| counts[edge] = 2);
    }
    let mut vertices = Vec::new();
    for id in topology.vertices.ids() {
        vertices.push(match known[id.index()] {
            Some(node) => node,
            None => skin.add_node(topology.vertices[id].point, Spot::Vertex(id))?,
        });
    }
    for id in topology.edges.ids().filter(|id| !is_done[id.index()]) {
        let parameters = courses[id.index()].cut(counts[id.index()]);
        let ends = topology.edges[id].ends.map(|ends| ends.map(|vertex| vertices[vertex.index()]));
        let mut nodes = Vec::new();
        for (place, &t) in parameters.iter().enumerate() {
            nodes.push(match ends {
                Some([start, _]) if place == 0 => start,
                Some([_, end]) if place == parameters.len() - 1 => end,
                // Without a vertex, the edge ends where it starts.
                None if place == parameters.len() - 1 => nodes[0],
                _ => skin.add_node(geometry.on_edge(id, t).point, Spot::Edge(id, t))?,
            });
        }
        for pair in nodes.windows(2) {
            skin.segments.push(Segment { nodes: [pair[0], pair[1]], edge: id });
        }
    }
    Ok(())
}

/// The parameters of an edge's nodes, both ends included.
pub fn cut(geometry: &dyn Geometry, sizes: &dyn Sizes, edge: Id<Edge>) -> Result<Vec<f64>, Fault> {
    let course = Course::of(geometry, sizes, edge)?;
    Ok(course.cut(course.count))
}

/// The nearest whole number of segments, but never so few that they are more than a third longer than wanted: a single one could be half as long
/// again.
pub fn whole(sum: f64) -> usize {
    (sum.round() as usize).max((0.75 * sum).ceil() as usize)
}

/// An edge as the sizes see it
pub struct Course {
    /// How many segments lead from the start to each of these parameters
    pub table: Vec<(f64, f64)>,
    /// How many whole ones fit best
    pub count: usize,
    pub is_closed: bool,
}

impl Course {
    pub fn of(geometry: &dyn Geometry, sizes: &dyn Sizes, edge: Id<Edge>) -> Result<Course, Fault> {
        let range = geometry.edge_range(edge);
        let is_closed = geometry.topology().edges[edge].ends.is_none_or(|[start, end]| start == end);
        // The speed of the parameter, and the size
        let look = |t: f64| {
            let at = geometry.on_edge(edge, t);
            let size = sizes.on_edge(edge, &at);
            if size > 0.0 && size.is_finite() {
                return Ok([length(at.first), size]);
            }
            let detail = format!("the wanted size is {}", size);
            Err(Fault::new(BAD_SIZE, Subject::Edge(edge.number()), detail).at(at.point))
        };
        let rate = |[speed, size]: [f64; 2]| speed / size;
        // The ends of pieces, and the ways in both halves of each with the sizes there
        let (mut ends, mut ways) = (vec![range.low], Vec::new());
        let (mut t, mut first) = (range.low, rate(look(range.low)?));
        let longest = (range.high - range.low) / 24.0;
        while t < range.high {
            // A piece is as long as its start says, unless that isn't true for the rest of it.
            let step = (1.0 / (FINE * first)).min(longest);
            // The last piece isn't a sliver of rounding.
            let mut next = if t + 1.01 * step >= range.high { range.high } else { t + step };
            loop {
                // Gauss with two points, which is exact up to cubic rates
                let (middle, half) = ((t + next) / 2.0, (next - t) / 2.0);
                let away = half * 0.577_350_269_189_625_8;
                let (one, other, last) = (look(middle - away)?, look(middle + away)?, rate(look(next)?));
                let [least, most] = [rate(one), rate(other), last].iter().fold([first; 2], |[least, most], &own| [least.min(own), most.max(own)]);
                if most > EVEN * least && most * (next - t) > LITTLE && t < middle && middle < next {
                    next = middle;
                    continue;
                }
                ways.extend([one, other].map(|[speed, size]| [half * speed, size]));
                first = last;
                break;
            }
            t = next;
            ends.push(t);
            if ends.len() as f64 > FINE * MOST as f64 {
                let detail = format!("more than {} segments would be needed", MOST);
                return Err(Fault::new(BAD_SIZE, Subject::Edge(edge.number()), detail));
            }
        }
        ignore_brief(&mut ways);
        let mut table = vec![(range.low, 0.0)];
        let mut sum = 0.0;
        for (&end, own) in ends[1..].iter().zip(ways.chunks(2)) {
            sum += own[0][0] / own[0][1] + own[1][0] / own[1][1];
            table.push((end, sum));
        }
        let count = whole(sum).max(if is_closed { 3 } else { 1 });
        Ok(Course { table, count, is_closed })
    }

    fn cut(&self, count: usize) -> Vec<f64> {
        let table = &self.table;
        let sum = table[table.len() - 1].1;
        let mut parameters = Vec::with_capacity(count + 1);
        let mut place = 0;
        for k in 0..=count {
            if k == 0 || k == count {
                parameters.push(if k == 0 { table[0].0 } else { table[table.len() - 1].0 });
                continue;
            }
            let wanted = sum * k as f64 / count as f64;
            while table[place + 1].1 < wanted {
                place += 1;
            }
            let ((t0, s0), (t1, s1)) = (table[place], table[place + 1]);
            parameters.push(t0 + (t1 - t0) * ((wanted - s0) / (s1 - s0)).min(1.0));
        }
        parameters
    }
}

/// Raises sizes that hold for a short way only to those beside it: from a place with some size, sizes fall by no more than the way divided by `BRIEF`, towards both sides. Where they
/// do so from one side only, or slower, as in a size field, they stay. An edge goes on behind its ends as if it were mirrored there. Each entry is a way and the size on it.
fn ignore_brief(ways: &mut [[f64; 2]]) {
    // What the size is at least in the middle of a way and at its far side, coming from a size on its near side
    let along = |[way, size]: [f64; 2], near: f64| [0.5, 1.0].map(|part| size.max(near - part * way / BRIEF));
    let behind = ways.iter().rev().fold(0.0, |near, &way| along(way, near)[1]);
    let mut near = behind;
    let mut from_left = Vec::with_capacity(ways.len());
    for &way in ways.iter() {
        let [middle, far] = along(way, near);
        from_left.push(middle);
        near = far;
    }
    for (way, left) in ways.iter_mut().zip(&from_left).rev() {
        let [middle, far] = along(*way, near);
        way[1] = left.min(middle);
        near = far;
    }
}
