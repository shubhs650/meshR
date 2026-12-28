//! Reads the sides of a sweep as one net of rows and columns, whatever steps its edges make. `docs/algorithms/walls.md` has the rules.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use arena::Id;
use geom_api::{Edge, Face, Topology, Vertex};
use mesh_surface::{Outline, Side};

use crate::sweep::{BENT, Band, is_corner};
use crate::view::View;

/// What a corner has to have for each of its quarters, in degrees
const LEAST: f64 = 20.0;
const MOST: f64 = 160.0;

/// The most quarters that a corner of a face takes. A face with such a corner isn't a net by itself, so it ends in a refusal further on.
const FULL: i64 = 3;

/// All sides around the source or a hole in it, up to the target
#[derive(Clone, Debug, Default)]
pub struct Wall {
    /// Faces with four sides, which may have different numbers of edges, or with two rings
    pub bands: Vec<Band>,
    /// The edges at the source
    pub low: Side,
    /// Edges that lead from the source to the target one after the other, and rings that do where there is no such edge
    pub way: Vec<Rise>,
}

/// One part of a way up
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rise {
    /// An edge, and whether it leads up along its direction
    Along(Id<Edge>, bool),
    /// From one ring of a face to the other
    Across(Id<Face>),
}

/// How many corners may take another number of quarters than the nearest one, besides those whose angles don't say clearly which that is
const ASTRAY: i64 = 8;

struct Corner {
    vertex: usize,
    ring: usize,
    /// In degrees, on the face
    angle: f64,
    quarters: i64,
}

/// A loop of a face with the face on its left, as seen from outside
struct Ring {
    face: Id<Face>,
    steps: Side,
    /// The corner before each edge. None if the edge closes without a vertex.
    corners: Vec<Option<usize>>,
}

/// How an edge runs along a face: along the source, up, back or down
type Heading = usize;

/// Items that belong together, each with the one that it is joined to
struct Groups(Vec<usize>);

impl Groups {
    fn first(&self, mut item: usize) -> usize {
        while self.0[item] != item {
            item = self.0[item];
        }
        item
    }

    fn join(&mut self, a: usize, b: usize) {
        let (one, other) = (self.first(a), self.first(b));
        self.0[one.max(other)] = one.min(other);
    }
}

/// How many quarters a body has in all and how many its faces need, so that most pairs of ends are ruled out without a look at the sides
pub struct Quarters {
    vertices: usize,
    /// What the loops of a face need as a side. None if it can't be one
    needs: BTreeMap<Id<Face>, Option<i64>>,
    unfit: usize,
    sum: i64,
}

impl Quarters {
    pub fn new(view: &View) -> Quarters {
        let topology = view.geometry.topology();
        let vertices: BTreeSet<Id<Vertex>> = view.faces().flat_map(|face| vertices_of(view, face)).collect();
        let needs: BTreeMap<Id<Face>, Option<i64>> = view.faces().map(|face| {
            let own = &topology.faces[face];
            let is_fit = own.points.is_empty() && (1..=2).contains(&own.loops.len());
            let count = (0..own.loops.len()).flat_map(|ring| view.ring(face, ring)).filter(|step| topology.edges[step.edge].ends.is_some()).count();
            // Each corner takes one at least.
            (face, Some(needed(count, own.loops.len())).filter(|&needs| is_fit && needs >= count as i64))
        }).collect();
        Quarters { vertices: vertices.len(), unfit: needs.values().filter(|own| own.is_none()).count(), sum: needs.values().flatten().sum(), needs }
    }

    /// Whether the vertices of the sides between two ends have as many quarters as their loops need
    fn fit(&self, view: &View, ends: [&[Id<Face>]; 2], rims: &BTreeMap<Id<Edge>, bool>) -> bool {
        let caps = || ends.into_iter().flatten().copied();
        let own: Vec<Option<i64>> = caps().map(|face| self.needs[&face]).collect();
        let at_ends: BTreeSet<Id<Vertex>> = caps().flat_map(|face| vertices_of(view, face)).collect();
        let at_rims: BTreeSet<Id<Vertex>> = rims.keys().filter_map(|&edge| view.geometry.topology().edges[edge].ends).flatten().collect();
        let has = 4 * (self.vertices - at_ends.len()) + 2 * at_rims.len();
        own.iter().filter(|own| own.is_none()).count() == self.unfit && self.sum - own.iter().flatten().sum::<i64>() == has as i64
    }
}

fn vertices_of(view: &View, face: Id<Face>) -> Vec<Id<Vertex>> {
    let topology = view.geometry.topology();
    (0..topology.faces[face].loops.len()).flat_map(|ring| view.ring(face, ring)).filter_map(|step| topology.edges[step.edge].ends).flatten().collect()
}

/// How many quarters the corners of a side need, so that its edges close after one turn, or after none around a face with two loops
fn needed(corners: usize, loops: usize) -> i64 {
    2 * corners as i64 - if loops == 1 { 4 } else { 0 }
}

/// The sides between two ends, or None if they aren't a net
pub fn walls(view: &View, quarters: &Quarters, source: &[Id<Face>], target: &[Id<Face>]) -> Option<Vec<Wall>> {
    let topology = view.geometry.topology();
    let rims = rims(view, source, target)?;
    if !quarters.fit(view, [source, target], &rims) {
        return None;
    }
    let is_cap = |face: Id<Face>| source.contains(&face) || target.contains(&face);
    let faces: Vec<Id<Face>> = view.faces().filter(|&face| !is_cap(face)).collect();

    // Vertices of the sides, and whether they are at an end
    let mut numbers: BTreeMap<Id<Vertex>, usize> = BTreeMap::new();
    let mut corners: Vec<Corner> = Vec::new();
    let mut rings: Vec<Ring> = Vec::new();
    // How many quarters each loop needs
    let mut needs: Vec<i64> = Vec::new();
    for &face in &faces {
        let own = &topology.faces[face];
        for ring in 0..own.loops.len() {
            let steps: Side = view.ring(face, ring).iter().map(|step| (step.edge, step.is_forward)).collect();
            let angles = view.corners(face, ring);
            let mut before = Vec::new();
            for (&(edge, is_forward), angle) in steps.iter().zip(angles.iter()) {
                before.push(match (topology.edges[edge].ends, angle) {
                    (None, _) => None,
                    (Some(ends), &Some(angle)) => {
                        let next = numbers.len();
                        let vertex = *numbers.entry(ends[if is_forward { 0 } else { 1 }]).or_insert(next);
                        corners.push(Corner { vertex, ring: rings.len(), angle, quarters: 1 });
                        Some(corners.len() - 1)
                    }
                    _ => return None,
                });
            }
            needs.push(needed(before.iter().flatten().count(), own.loops.len()));
            rings.push(Ring { face, steps, corners: before });
        }
    }
    let mut has: Vec<i64> = vec![4; numbers.len()];
    for vertex in rims.keys().filter_map(|&edge| topology.edges[edge].ends).flatten() {
        has[*numbers.get(&vertex)?] = 2;
    }
    if !share(&mut corners, &has, &needs) {
        return None;
    }
    let headings = headings(view, &rings, &corners, &rims)?;
    parted(view, &rings, &headings, &rims)
}

/// The edges between the ends and the sides, and whether each is at the source. None if the ends touch, or if elements don't fit there.
fn rims(view: &View, source: &[Id<Face>], target: &[Id<Face>]) -> Option<BTreeMap<Id<Edge>, bool>> {
    let topology = view.geometry.topology();
    let mut rims: BTreeMap<Id<Edge>, bool> = BTreeMap::new();
    let mut ends: BTreeMap<Id<Vertex>, usize> = BTreeMap::new();
    for (&face, is_source) in source.iter().map(|face| (face, true)).chain(target.iter().map(|face| (face, false))) {
        for step in (0..topology.faces[face].loops.len()).flat_map(|ring| view.ring(face, ring)) {
            let other = view.across(step.edge, face)?;
            if if is_source { target } else { source }.contains(&other) {
                return None;
            }
            if if is_source { source } else { target }.contains(&other) {
                continue;
            }
            let angles = view.beside(step.edge)?.angles;
            if !is_corner(angles) {
                return None;
            }
            rims.insert(step.edge, is_source);
            topology.edges[step.edge].ends.iter().flatten().for_each(|end| *ends.entry(*end).or_default() += 1);
        }
    }
    // Where two loops touch, the net would have to be in two places at once.
    (!rims.is_empty() && ends.values().all(|&count| count == 2)).then_some(rims)
}

/// Gives each corner one to three quarters, so that those at a vertex are as many as it has and those in a loop as many as it needs, as close to the angles as
/// possible. All vertices together have as many as all loops need. That is a flow of least cost from the vertices to the loops: each corner starts with what is nearest
/// to its angle, and then one quarter after the other goes the cheapest way from where there are too many to where one is missing. False if it can't be done.
fn share(corners: &mut [Corner], has: &[i64], needs: &[i64]) -> bool {
    let range = |corner: &Corner| [(corner.angle / MOST).ceil().max(1.0) as i64, (corner.angle / LEAST).floor().min(FULL as f64) as i64];
    // Vertices come first, and then loops.
    let vertices = has.len();
    let mut least = vec![0i64; vertices + needs.len()];
    let mut most = least.clone();
    // What a vertex has left, and what a loop has more than it needs
    let mut over: Vec<i64> = has.iter().copied().chain(needs.iter().map(|needs| -needs)).collect();
    for corner in corners.iter_mut() {
        let [low, high] = range(corner);
        if low > high {
            return false;
        }
        corner.quarters = ((corner.angle / 90.0).round() as i64).clamp(low, high);
        over[corner.vertex] -= corner.quarters;
        over[vertices + corner.ring] += corner.quarters;
        for end in [corner.vertex, vertices + corner.ring] {
            least[end] += low;
            most[end] += high;
        }
    }
    // Most ends that don't fit fail here.
    if has.iter().chain(needs).enumerate().any(|(end, wanted)| !(least[end]..=most[end]).contains(wanted)) {
        return false;
    }
    // A large solid whose angles say that its sides aren't a net would take long to fail, and its elements would be bad if it didn't.
    let unclear = corners.iter().filter(|corner| (corner.angle / 90.0 - corner.quarters as f64).abs() > 1.0 / 3.0).count() as i64;
    if over.iter().filter(|&&over| over > 0).sum::<i64>() > ASTRAY + unclear {
        return false;
    }
    let off = |corner: &Corner, quarters: i64| (corner.angle / 90.0 - quarters as f64).powi(2);
    while over.iter().any(|&over| over > 0) {
        let mut far: Vec<f64> = over.iter().map(|&over| if over > 0 { 0.0 } else { f64::INFINITY }).collect();
        let mut from: Vec<Option<usize>> = vec![None; far.len()];
        loop {
            let mut is_same = true;
            for (k, corner) in corners.iter().enumerate() {
                let own = off(corner, corner.quarters);
                let [low, high] = range(corner);
                for (more, start, end) in [(1, corner.vertex, vertices + corner.ring), (-1, vertices + corner.ring, corner.vertex)] {
                    if !(low..=high).contains(&(corner.quarters + more)) {
                        continue;
                    }
                    let next = far[start] + off(corner, corner.quarters + more) - own;
                    // Rounding mustn't send it around in circles.
                    if next < far[end] - 1e-9 {
                        (far[end], from[end], is_same) = (next, Some(k), false);
                    }
                }
            }
            if is_same {
                break;
            }
        }
        let open = (0..over.len()).filter(|&end| over[end] < 0 && far[end] < f64::INFINITY);
        let Some(end) = open.min_by(|&a, &b| far[a].total_cmp(&far[b])) else { return false };
        over[end] += 1;
        let mut at = end;
        while let Some(k) = from[at] {
            let is_loop = at >= vertices;
            corners[k].quarters += if is_loop { 1 } else { -1 };
            at = if is_loop { corners[k].vertex } else { vertices + corners[k].ring };
        }
        over[at] -= 1;
    }
    true
}

/// How each edge of each loop runs, from the source on. None if the target isn't above it, or a layer turns too far.
fn headings(view: &View, rings: &[Ring], corners: &[Corner], rims: &BTreeMap<Id<Edge>, bool>) -> Option<Vec<Vec<Heading>>> {
    let mut places: BTreeMap<Id<Edge>, Vec<(usize, usize)>> = BTreeMap::new();
    for (number, ring) in rings.iter().enumerate() {
        ring.steps.iter().enumerate().for_each(|(k, step)| places.entry(step.0).or_default().push((number, k)));
    }
    let mut headings: Vec<Vec<Heading>> = vec![Vec::new(); rings.len()];
    let sources = rims.iter().filter(|rim| *rim.1).map(|rim| (places[rim.0][0], 0));
    let mut queue: VecDeque<((usize, usize), Heading)> = sources.collect();
    while let Some(((number, from), heading)) = queue.pop_front() {
        if !headings[number].is_empty() {
            if headings[number][from] != heading {
                return None;
            }
            continue;
        }
        let ring = &rings[number];
        let count = ring.steps.len();
        let mut own = vec![0; count];
        let mut now = heading;
        for k in (0..count).map(|j| (from + j) % count) {
            if k != from {
                now = (now + 6 - corners[ring.corners[k]?].quarters as usize) % 4;
            }
            own[k] = now;
            let edge = ring.steps[k].0;
            match rims.get(&edge) {
                Some(&is_source) if now == if is_source { 0 } else { 2 } => {}
                Some(_) => return None,
                None => {
                    if now % 2 == 0 && view.beside(edge)?.angles.turn() > BENT {
                        return None;
                    }
                    let other = *places[&edge].iter().find(|place| **place != (number, k))?;
                    queue.push_back((other, (now + 2) % 4));
                }
            }
        }
        headings[number] = own;
        // Nothing but the face itself leads from one of its rings to the other.
        if let Some(other) = (0..rings.len()).find(|&other| other != number && rings[other].face == ring.face && headings[other].is_empty()) {
            queue.push_back(((other, 0), (heading + 2) % 4));
        }
    }
    headings.iter().all(|own| !own.is_empty()).then_some(headings)
}

/// The sides as separate walls, each from one loop of the source to one of the target
fn parted(view: &View, rings: &[Ring], headings: &[Vec<Heading>], rims: &BTreeMap<Id<Edge>, bool>) -> Option<Vec<Wall>> {
    let topology = view.geometry.topology();
    let faces: Vec<Id<Face>> = rings.iter().map(|ring| ring.face).collect::<BTreeSet<_>>().into_iter().collect();
    let number = |face: Id<Face>| faces.binary_search(&face).expect("it is a face of the sides");
    let mut parts = Groups((0..faces.len()).collect());
    // Edges along one row, by the numbers of their first ends or their own
    let vertices = topology.vertices.len();
    let mut rows = Groups((0..vertices + topology.edges.len()).collect());
    for (ring, own) in rings.iter().zip(headings) {
        for (step, heading) in ring.steps.iter().zip(own) {
            if let (false, Some(other)) = (rims.contains_key(&step.0), view.across(step.0, ring.face)) {
                parts.join(number(ring.face), number(other));
            }
            if heading % 2 == 0 {
                topology.edges[step.0].ends.iter().flatten().for_each(|end| rows.join(end.index(), vertices + step.0.index()));
            }
        }
    }
    let row = |edge: Id<Edge>| rows.first(vertices + edge.index());
    let mut walls: BTreeMap<usize, Wall> = BTreeMap::new();
    for &face in &faces {
        let own: Vec<usize> = (0..rings.len()).filter(|&ring| rings[ring].face == face).collect();
        let outline = match own[..] {
            [one] => Outline::Corners(corners_of(view, &rings[one], &headings[one])?),
            [one, other] => {
                let is_all = |ring: usize, wanted: Heading| headings[ring].iter().all(|&own| own == wanted);
                let (low, high) = if is_all(one, 0) && is_all(other, 2) { (one, other) } else if is_all(other, 0) && is_all(one, 2) { (other, one) } else { return None };
                Outline::Rings([low, high].map(|ring| turned_over(view, face, rings[ring].steps.clone())))
            }
            _ => return None,
        };
        walls.entry(parts.first(number(face))).or_default().bands.push(Band { face, outline });
    }
    // The rows at both ends of each wall
    let mut ends: BTreeMap<usize, [BTreeSet<usize>; 2]> = BTreeMap::new();
    for ring in rings {
        let part = parts.first(number(ring.face));
        for step in &ring.steps {
            let Some(&is_source) = rims.get(&step.0) else { continue };
            ends.entry(part).or_default()[if is_source { 0 } else { 1 }].insert(row(step.0));
            if is_source {
                walls.entry(part).or_default().low.push(*step);
            }
        }
    }
    for (part, wall) in &mut walls {
        // Each end has one loop of this wall.
        let [starts, stops] = ends.get(part)?;
        let (Some(&start), Some(&stop), 1, 1) = (starts.first(), stops.first(), starts.len(), stops.len()) else { return None };
        if start == stop {
            return None;
        }
        wall.way = way(topology, wall, &rows, start, stop)?;
    }
    Some(walls.into_values().collect())
}

/// A loop as its face has it, of one that is given as seen from outside the body
fn turned_over(view: &View, face: Id<Face>, mut steps: Side) -> Side {
    if !view.is_outward(face) {
        steps.reverse();
        steps.iter_mut().for_each(|step| step.1 = !step.1);
    }
    steps
}

/// The four sides of a face, the lower one first
fn corners_of(view: &View, ring: &Ring, headings: &[Heading]) -> Option<[Side; 4]> {
    let count = headings.len();
    let start = (0..count).find(|&k| headings[k] == 0 && headings[(k + count - 1) % count] != 0)?;
    let mut sides: [Side; 4] = Default::default();
    let mut last = 0;
    for k in (0..count).map(|j| (start + j) % count) {
        // Each side comes once, and in turn.
        if headings[k] < last {
            return None;
        }
        last = headings[k];
        sides[last].push(ring.steps[k]);
    }
    if sides.iter().any(Vec::is_empty) {
        return None;
    }
    let [low, right, high, left] = sides.map(|side| turned_over(view, ring.face, side));
    Some(if view.is_outward(ring.face) { [low, right, high, left] } else { [low, left, high, right] })
}

/// Edges, or rings where there are none, that lead from one row up to another
fn way(topology: &Topology, wall: &Wall, rows: &Groups, start: usize, end: usize) -> Option<Vec<Rise>> {
    let vertices = topology.vertices.len();
    let mut rises: BTreeMap<usize, Vec<(Rise, usize)>> = BTreeMap::new();
    for band in &wall.bands {
        let row = |side: &Side| rows.first(vertices + side[0].0.index());
        match &band.outline {
            Outline::Rings([low, high]) => rises.entry(row(low)).or_default().push((Rise::Across(band.face), row(high))),
            // One side that leads up will do. Each of its edges ends on the next row.
            Outline::Corners([low, up, ..]) => {
                let mut below = row(low);
                for &(edge, is_forward) in up {
                    let next = rows.first(topology.edges[edge].ends?[if is_forward { 1 } else { 0 }].index());
                    rises.entry(below).or_default().push((Rise::Along(edge, is_forward), next));
                    below = next;
                }
            }
        }
    }
    let mut from: BTreeMap<usize, (usize, Rise)> = BTreeMap::new();
    let mut queue = VecDeque::from([start]);
    while let Some(row) = queue.pop_front() {
        if row == end {
            let mut way = Vec::new();
            let mut at = end;
            while at != start {
                let (below, rise) = from[&at];
                way.push(rise);
                at = below;
            }
            way.reverse();
            return Some(way);
        }
        for &(rise, next) in rises.get(&row).into_iter().flatten() {
            if next != start && !from.contains_key(&next) {
                from.insert(next, (row, rise));
                queue.push_back(next);
            }
        }
    }
    None
}
