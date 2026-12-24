//! Where the edges and vertices of a thin solid go: lines and spots on its leaves

use std::collections::BTreeMap;

use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::vector::{Vector, cross, distance, dot, length, scale, sub};
use geom_model::Draft;
use geom_shape::{Crossing, Curve, Onto, Path, Surface, across, corner, meets};

use crate::NO_JOINT;
use crate::walls::{GOES_ON, Walls};

/// A point where lines meet
#[derive(Clone, Debug)]
pub struct Spot {
    pub at: Vector,
    /// The solid's vertices that went there
    pub from: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub path: Path,
    /// None if it is closed and nothing meets it
    pub ends: Option<[usize; 2]>,
    /// Those on which it lies
    pub leaves: Vec<usize>,
    /// The solid's edges that went there
    pub from: Vec<usize>,
}

#[derive(Default)]
pub struct Lines {
    pub spots: Vec<Spot>,
    pub lines: Vec<Line>,
}

/// What an edge of the solid becomes
enum Way {
    /// The nearest line on one leaf, which is on the other one as well
    Smooth([usize; 2]),
    /// Where a leaf crosses another one, or the end of a wall
    Cross([Place; 2]),
}

/// A surface on which lines are
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Leaf(usize),
    /// The face at the end of a wall
    End(usize),
}

/// Two normals turn less than this at a smooth edge: the cosine of about a degree.
const SMOOTH: f64 = 0.9998;

/// Three surfaces give a point if the volume between their normals is at least this. The second one counts if there is no other point: two
/// walls that meet at two degrees, and the end of both.
const CROSS_WELL: [f64; 2] = [0.05, 0.01];

fn middle(path: &Path) -> Vector {
    path.at((path.range().low + path.range().high) / 2.0).point
}

pub struct Finder<'a, 'b> {
    pub draft: &'a Draft,
    pub walls: &'b Walls<'a>,
    near: f64,
    /// The largest thickness
    thick: f64,
}

impl Finder<'_, '_> {
    fn surface(&self, place: Place) -> &Surface {
        match place {
            Place::Leaf(leaf) => &self.walls.leaves[leaf].surface,
            Place::End(face) => self.walls.sides[&face].surface,
        }
    }

    fn name(&self, face: usize) -> &str {
        &self.draft.faces[face].name
    }

    fn fault(&self, edge: usize, detail: String) -> Fault {
        let at = middle(&self.draft.edges[edge].path);
        Fault::new(NO_JOINT, Subject::Edge(edge as u32), format!("{}: {}", self.draft.edges[edge].name, detail)).at(at)
    }

    /// The leaves of which a face is an end, a step or a hole's inside: it is beside both sides of a wall, or beside two sides of walls that go
    /// on into each other.
    fn ends(&self, end: usize) -> Vec<usize> {
        let mut beside: Vec<(usize, usize, Vector)> = Vec::new();
        for (&edge, pair) in self.walls.beside.iter().filter(|(_, pair)| pair.contains(&end)) {
            for &face in pair {
                if let Some(Some(leaf)) = self.walls.leaf_of.get(&face) {
                    let at = middle(&self.draft.edges[edge].path);
                    beside.push((face, *leaf, self.walls.sides[&face].normal(at)));
                }
            }
        }
        let run = |leaf: usize| self.walls.walls[self.walls.leaves[leaf].walls[0]].run;
        let has_other = |&&(face, leaf, normal): &&(usize, usize, Vector)| beside.iter().any(|&(other, other_leaf, other_normal)| {
            face != other && (leaf == other_leaf || run(leaf) == run(other_leaf) && dot(normal, other_normal) > GOES_ON)
        });
        let mut leaves: Vec<usize> = beside.iter().filter(has_other).map(|side| side.1).collect();
        leaves.sort();
        leaves.dedup();
        leaves
    }

    fn way(&self, edge: usize, [a, b]: [usize; 2]) -> Result<Option<Way>, Fault> {
        let leaf = |face: usize| self.walls.leaf_of.get(&face).copied().flatten();
        let at = middle(&self.draft.edges[edge].path);
        match [leaf(a), leaf(b)] {
            [Some(one), Some(other)] => {
                let normals = [a, b].map(|face| self.walls.sides[&face].normal(at));
                let turn = dot(normals[0], normals[1]);
                if turn > SMOOTH {
                    return Ok(Some(Way::Smooth([one, other])));
                }
                if one == other {
                    return Err(self.fault(edge, format!("{} and {} are the two sides of one wall and meet here, where it has no thickness", self.name(a), self.name(b))));
                }
                Ok(Some(Way::Cross([Place::Leaf(one), Place::Leaf(other)])))
            }
            [Some(leaf), None] | [None, Some(leaf)] => {
                let (side, end) = if self.walls.leaf_of[&a].is_none() { (b, a) } else { (a, b) };
                let ends = self.ends(end);
                let normals = [side, end].map(|face| self.walls.sides[&face].normal(at));
                if dot(normals[0], normals[1]) > SMOOTH {
                    let detail = format!(
                        "{}: it goes on smoothly from {} and is narrower than the wall there is thick. `remove-fillets` makes sharp corners of fillets and small bends, and \
                         `merge-faces` joins faces on one surface", self.name(end), self.name(side)
                    );
                    return Err(Fault::new(NOT_SUPPORTED, Subject::Face(end as u32), detail).at(at));
                }
                if ends.contains(&leaf) {
                    Ok(Some(Way::Cross([Place::Leaf(leaf), Place::End(end)])))
                } else if ends.is_empty() {
                    let detail = format!("{}: it is only a part of the end of a wall. Ends have to be one face so far. `merge-faces` makes one of faces on one surface", self.name(end));
                    Err(Fault::new(NOT_SUPPORTED, Subject::Face(end as u32), detail).at(at))
                } else {
                    // The end of a wall that stands on this one
                    Ok(None)
                }
            }
            [None, None] => Ok(None),
        }
    }

    /// The nearest line on a leaf
    fn onto(&self, edge: usize, leaf: usize) -> Curve {
        let curve = self.draft.edges[edge].path.curve().clone();
        Curve::Onto(Box::new(Onto { curve, surface: self.walls.leaves[leaf].surface.clone() }))
    }

    /// The point to which a vertex goes
    fn spot(&self, vertex: usize, ways: &BTreeMap<usize, Option<Way>>) -> Result<Option<Vector>, Fault> {
        let at = self.draft.vertices[vertex].point;
        let edges: Vec<usize> = ways.keys().copied().filter(|&edge| self.draft.edges[edge].ends.contains(&vertex)).collect();
        let mut places: Vec<Place> = Vec::new();
        let mut smooth: Vec<(usize, [usize; 2])> = Vec::new();
        for edge in &edges {
            for face in self.walls.beside[edge] {
                places.push(self.walls.leaf_of[&face].map_or(Place::End(face), Place::Leaf));
            }
            if let Some(Way::Smooth(leaves)) = &ways[edge] {
                smooth.push((*edge, *leaves));
            }
        }
        places.sort();
        places.dedup();
        if !places.iter().any(|place| matches!(place, Place::Leaf(_))) {
            return Ok(None);
        }
        let reach = 20.0 * self.thick;
        let away = |point: Vector| places.iter().map(|&place| self.surface(place).project(point).distance).fold(0.0, f64::max);
        let mut found: Vec<Vector> = Vec::new();
        for &(edge, leaves) in &smooth {
            let curve = self.onto(edge, leaves[0]);
            let range = self.draft.edges[edge].path.range();
            let near = if self.draft.edges[edge].ends[0] == vertex { range.low } else { range.high };
            let others: Vec<Place> = places.iter().copied().filter(|place| !leaves.iter().any(|&leaf| *place == Place::Leaf(leaf))).collect();
            if others.is_empty() {
                found.push(curve.at(near).point);
            }
            for place in others {
                found.extend(meets(&curve, self.surface(place), near, reach).map(|on| on.1));
            }
        }
        // Three that cross well, or at least a little
        let normals: Vec<Vector> = places.iter().map(|&place| self.surface(place)).map(|surface| surface.at(surface.project(at).uv).normal).collect();
        for least in CROSS_WELL {
            if !found.is_empty() {
                break;
            }
            for i in 0..places.len() {
                for j in i + 1..places.len() {
                    for k in j + 1..places.len() {
                        if dot(normals[i], cross(normals[j], normals[k])).abs() >= least {
                            found.extend(corner([i, j, k].map(|k| self.surface(places[k])), at, reach));
                        }
                    }
                }
            }
        }
        if found.is_empty() {
            // It is on a line between two, or within one.
            let mut point = at;
            for _ in 0..200 {
                let before = point;
                for &place in &places {
                    point = self.surface(place).project(point).point;
                }
                if distance(before, point) <= 1e-14 * (length(point) + self.thick) {
                    break;
                }
            }
            found.push(point);
        }
        let best = found.into_iter().map(|point| (away(point), point)).min_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((off, point)) if off <= self.near => Ok(Some(point)),
            _ => {
                let names: Vec<String> = places.iter().map(|place| match place {
                    Place::Leaf(leaf) => format!("the wall of {}", self.name(self.walls.leaves[*leaf].sides[0].0)),
                    Place::End(face) => String::from(self.name(*face)),
                }).collect();
                let detail = format!(
                    "{}: these don't meet in one point after walls became surfaces, but miss it by {:.6}: {}",
                    self.draft.vertices[vertex].name, best.map_or(f64::INFINITY, |best| best.0), names.join(", ")
                );
                Err(Fault::new(NO_JOINT, Subject::Vertex(vertex as u32), detail).at(at))
            }
        }
    }

    /// The path of a line along an edge, with the points at its ends if it isn't closed. None if nothing is left of it
    fn path(&self, edge: usize, way: &Way, ends: Option<[Vector; 2]>) -> Result<Option<Path>, Fault> {
        let guide = &self.draft.edges[edge].path;
        let range = guide.range();
        let mut stretch = [range.low, range.high];
        let curve = match way {
            Way::Smooth([leaf, _]) => self.onto(edge, *leaf),
            Way::Cross(_) => guide.curve().clone(),
        };
        if let Some(ends) = ends {
            for side in 0..2 {
                let t = across(&curve, stretch[side], ends[side]);
                stretch[side] = t.ok_or_else(|| self.fault(edge, String::from("its line has no end beside the new corner")))?;
            }
            if !(stretch[1] > stretch[0]) {
                return Ok(None);
            }
        }
        let path = match way {
            Way::Smooth(leaves) => {
                let path = Path::new(curve, stretch, ends.is_none());
                let off = (0..=16).map(|k| path.at(stretch[0] + (stretch[1] - stretch[0]) * k as f64 / 16.0).point)
                    .map(|point| self.walls.leaves[leaves[1]].surface.project(point).distance).fold(0.0, f64::max);
                if off > self.near {
                    return Err(self.fault(edge, format!("the surfaces between the walls on both sides of it are {:.6} apart there", off)));
                }
                path
            }
            Way::Cross(places) => {
                let surfaces = places.map(|place| self.surface(place).clone());
                let crossing = Crossing { surfaces, guide: curve, range: stretch };
                if !crossing.holds(1e-3 * self.near) {
                    return Err(self.fault(edge, String::from("the surfaces between the walls on both sides of it don't cross all along it")));
                }
                Path::new(Curve::Crossing(Box::new(crossing)), stretch, ends.is_none())
            }
        };
        let near = 1e-6 * self.near;
        Ok(Some(path.plain(near).or_else(|| path.spline(near)).unwrap_or(path)))
    }
}

impl Lines {
    pub fn find(draft: &Draft, walls: &Walls) -> Result<Lines, Fault> {
        let thick = walls.walls.iter().map(|wall| wall.thickness).fold(0.0, f64::max);
        let finder = Finder { draft, walls, near: walls.near(), thick };
        let mut ways: BTreeMap<usize, Option<Way>> = BTreeMap::new();
        for (&edge, &faces) in &walls.beside {
            ways.insert(edge, finder.way(edge, faces)?);
        }
        let mut all = Lines::default();
        // Rings have a vertex in a draft that nothing else uses.
        let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
        for &edge in ways.keys() {
            draft.edges[edge].ends.iter().for_each(|&end| *uses.entry(end).or_default() += 1);
        }
        let is_ring = |edge: usize| {
            let [start, end] = draft.edges[edge].ends;
            start == end && uses[&start] == 2
        };
        let mut spot_of: BTreeMap<usize, usize> = BTreeMap::new();
        for &vertex in uses.keys() {
            if ways.keys().any(|&edge| is_ring(edge) && draft.edges[edge].ends[0] == vertex) {
                continue;
            }
            if let Some(at) = finder.spot(vertex, &ways)? {
                spot_of.insert(vertex, all.spot(at, finder.near, Some(vertex)));
            }
        }
        // Smooth lines first, since they are the exact ones where two surfaces only touch each other
        let mut late: Vec<(usize, [usize; 2], Fault)> = Vec::new();
        for is_smooth in [true, false] {
            for (&edge, way) in &ways {
                let Some(way) = way.as_ref().filter(|way| matches!(way, Way::Smooth(_)) == is_smooth) else { continue };
                let ends = if is_ring(edge) { None } else { Some(draft.edges[edge].ends.map(|end| spot_of[&end])) };
                if ends.is_some_and(|[a, b]| a == b) && draft.edges[edge].ends[0] != draft.edges[edge].ends[1] {
                    continue;
                }
                let mut leaves: Vec<usize> = match way {
                    Way::Smooth(leaves) => leaves.to_vec(),
                    Way::Cross(places) => places.iter().filter_map(|place| if let Place::Leaf(leaf) = place { Some(*leaf) } else { None }).collect(),
                };
                leaves.sort();
                leaves.dedup();
                match finder.path(edge, way, ends.map(|ends| ends.map(|end| all.spots[end].at))) {
                    Ok(Some(path)) => all.lines.push(Line { path, ends, leaves, from: vec![edge] }),
                    Ok(None) => return Err(finder.fault(edge, String::from("nothing is left of it between its new ends"))),
                    Err(fault) => match leaves[..] {
                        [one, other] => late.push((edge, [one, other], fault)),
                        _ => return Err(fault),
                    },
                }
            }
        }
        // Leaves that touch without crossing share a line that is there already.
        for (edge, leaves, fault) in late {
            let at = middle(&draft.edges[edge].path);
            let lies = |line: &Line, leaf: usize| {
                let range = line.path.range();
                let surface = &walls.leaves[leaf].surface;
                (0..=8).all(|k| surface.project(line.path.at(range.low + (range.high - range.low) * k as f64 / 8.0).point).distance <= finder.near)
            };
            let found = all.lines.iter_mut().filter(|line| leaves.iter().all(|&leaf| lies(line, leaf)))
                .map(|line| (line.path.project(at).distance, line)).min_by(|a, b| a.0.total_cmp(&b.0));
            match found {
                Some((far, line)) if far <= 20.0 * thick => {
                    line.leaves.extend(leaves);
                    line.leaves.sort();
                    line.leaves.dedup();
                    line.from.push(edge);
                }
                _ => return Err(fault),
            }
        }
        all.settle(finder.near)?;
        Ok(all)
    }

    fn spot(&mut self, at: Vector, near: f64, from: Option<usize>) -> usize {
        let place = self.spots.iter().position(|spot| distance(spot.at, at) <= near).unwrap_or_else(|| {
            self.spots.push(Spot { at, from: Vec::new() });
            self.spots.len() - 1
        });
        self.spots[place].from.extend(from);
        place
    }

    /// Cuts lines at spots and where they cross, and makes one of those that are the same.
    fn settle(&mut self, near: f64) -> Result<(), Fault> {
        for _ in 0..20 {
            self.cut(near);
            self.join(near);
            if !self.cross(near) {
                return Ok(());
            }
        }
        Err(Fault::new(NO_JOINT, Subject::Request, String::from("lines on the walls cross without an end")))
    }

    fn cut(&mut self, near: f64) {
        let mut cut = Vec::new();
        for line in std::mem::take(&mut self.lines) {
            let range = line.path.range();
            let mut places: Vec<(f64, usize)> = Vec::new();
            for (number, spot) in self.spots.iter().enumerate() {
                if line.ends.is_some_and(|ends| ends.contains(&number)) {
                    continue;
                }
                let on = line.path.project(spot.at);
                if on.distance <= near {
                    places.push((on.t, number));
                }
            }
            places.sort_by(|a, b| a.0.total_cmp(&b.0));
            if places.is_empty() {
                cut.push(line);
                continue;
            }
            let (path, mut ends) = match line.ends {
                Some([start, end]) => (line.path.clone(), vec![(range.low, start), (range.high, end)]),
                None => {
                    // It starts at the first of them from here on.
                    let (first, spot) = places.remove(0);
                    let path = line.path.starting_at(first);
                    places = places.iter().map(|&(_, spot)| (path.project(self.spots[spot].at).t, spot)).collect();
                    let range = path.range();
                    (path, vec![(range.low, spot), (range.high, spot)])
                }
            };
            ends.splice(1..1, places);
            ends[1..].sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in ends.windows(2) {
                let ends = [pair[0].1, pair[1].1];
                if !(pair[1].0 > pair[0].0) || ends[0] == ends[1] && path.range().period.is_none() {
                    continue;
                }
                let part = if ends[0] == ends[1] { path.clone() } else { Path::new(path.curve().clone(), [pair[0].0, pair[1].0], false) };
                cut.push(Line { path: part, ends: Some(ends), leaves: line.leaves.clone(), from: line.from.clone() });
            }
        }
        self.lines = cut;
    }

    fn join(&mut self, near: f64) {
        let mut kept: Vec<Line> = Vec::new();
        for line in std::mem::take(&mut self.lines) {
            let range = line.path.range();
            let is_on = |other: &Line| [0.2, 0.5, 0.8].iter().all(|part| {
                other.path.project(line.path.at(range.low + part * (range.high - range.low)).point).distance <= near
            });
            let is_same = |other: &Line| match (line.ends, other.ends) {
                (Some([a, b]), Some(ends)) => (ends == [a, b] || ends == [b, a]) && is_on(other),
                (None, None) => is_on(other),
                _ => false,
            };
            match kept.iter_mut().find(|other| is_same(other)) {
                Some(other) => {
                    other.leaves.extend(&line.leaves);
                    other.leaves.sort();
                    other.leaves.dedup();
                    other.from.extend(&line.from);
                    other.from.sort();
                    other.from.dedup();
                }
                None => kept.push(line),
            }
        }
        self.lines = kept;
    }

    /// Finds where lines on one leaf cross, and says whether there is such a place that isn't a spot yet.
    fn cross(&mut self, near: f64) -> bool {
        let points: Vec<Vec<Vector>> = self.lines.iter().map(|line| line.path.parameters().into_iter().map(|t| line.path.at(t).point).collect()).collect();
        let mut found = Vec::new();
        for i in 0..self.lines.len() {
            for j in i + 1..self.lines.len() {
                let (one, other) = (&self.lines[i], &self.lines[j]);
                if !one.leaves.iter().any(|leaf| other.leaves.contains(leaf)) {
                    continue;
                }
                for a in points[i].windows(2) {
                    for b in points[j].windows(2) {
                        let size = distance(a[0], a[1]) + distance(b[0], b[1]);
                        let mut at = scale([0, 1, 2].map(|k| a[0][k] + a[1][k]), 0.5);
                        if distance(at, scale([0, 1, 2].map(|k| b[0][k] + b[1][k]), 0.5)) > size {
                            continue;
                        }
                        let mut off = f64::INFINITY;
                        for _ in 0..200 {
                            let there = other.path.project(at);
                            let back = one.path.project(there.point);
                            let is_done = back.distance >= off * (1.0 - 1e-6);
                            (off, at) = (back.distance, back.point);
                            if is_done || off < 1e-3 * near {
                                break;
                            }
                        }
                        if off <= 0.1 * near {
                            found.push(at);
                        }
                    }
                }
            }
        }
        // Most of them are spots already.
        let before = self.spots.len();
        for at in found {
            self.spot(at, near, None);
        }
        self.spots.len() > before
    }
}
