//! Which faces of a solid are the two sides of a wall, and where the wall's reference surface lies

use std::collections::BTreeMap;

use fault::{Fault, Subject};
use geom_api::OnCurve;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::{Draft, Trace};
use geom_shape::{Path, Surface};

use crate::{Limits, NO_COMMON_SURFACE, NOT_THIN, TAPERED};

/// How many places a face has along u and v
const GRID: usize = 12;

/// In how many parts places cut an edge
const PLACES: usize = 8;

/// The cosine of the most that a wall's sides may be turned against each other
const OPPOSITE: f64 = 0.9;

/// A wall's side sees the other one from at least this part of its places, or that sees it so.
const MOSTLY: f64 = 0.5;

/// The end of a wall may be wider than the wall is thick, by this.
const SLANTED: f64 = 1.6;

/// The cosine of the angle up to which walls go on into each other: 20 degrees
pub const GOES_ON: f64 = 0.94;

/// An edge of a face's loops, which keep the face on their left as seen from where the surface's normal points
struct Rim<'a> {
    path: &'a Path,
    is_forward: bool,
    /// Close enough to draw it with straight lines
    points: Vec<Vector>,
}

impl Rim<'_> {
    /// How near it can be to a point, and the least distance from which its straight steps say on which side of it a point is
    fn least(&self, point: Vector) -> [f64; 2] {
        // An arc of up to a quarter of a turn is less than a quarter of its chord away from it.
        self.points.windows(2).fold([f64::INFINITY, 0.0], |[least, off], pair| {
            let bend = 0.25 * distance(pair[0], pair[1]);
            [least.min(to_segment(point, [pair[0], pair[1]]) - bend), off.max(2.0 * bend)]
        })
    }
}

/// A face with what questions about it need
pub struct Side<'a> {
    pub surface: &'a Surface,
    pub trace: Trace,
    /// 1 if the surface's normal points out of the body, and -1 if not
    pub sign: f64,
    /// Two corners of a box around it
    around: [Vector; 2],
    edges: Vec<Rim<'a>>,
    pub places: Vec<Vector>,
    pub width: f64,
}

/// Two faces with material between them
#[derive(Clone, Debug)]
pub struct Wall {
    pub faces: [usize; 2],
    pub thickness: f64,
    /// The least and the largest distance between them
    pub range: [f64; 2],
    /// How far the reference surface is below the first of the two faces
    pub depth: f64,
    /// Walls with the same number go on into each other.
    pub run: usize,
    /// 1 if its first face is on the same side as that of the first wall of its run, and -1 if not
    way: f64,
}

impl Wall {
    /// How far the reference surface is below a face
    pub fn below(&self, face: usize) -> f64 {
        if face == self.faces[0] { self.depth } else { self.thickness - self.depth }
    }

    fn set(&mut self, face: usize, depth: f64) {
        self.depth = if face == self.faces[0] { depth } else { self.thickness - depth };
    }
}

/// A reference surface with all sides that are parallel to it
pub struct Leaf {
    pub surface: Surface,
    pub walls: Vec<usize>,
    /// The faces, and whether the surface's normal points at each
    pub sides: Vec<(usize, bool)>,
}

pub struct Walls<'a> {
    pub sides: BTreeMap<usize, Side<'a>>,
    pub walls: Vec<Wall>,
    pub leaves: Vec<Leaf>,
    /// For each face its leaf, or none if it is the end of a wall
    pub leaf_of: BTreeMap<usize, Option<usize>>,
    /// For each edge of the body the two faces at it
    pub beside: BTreeMap<usize, [usize; 2]>,
}

pub fn to_segment(point: Vector, [a, b]: [Vector; 2]) -> f64 {
    let way = sub(b, a);
    let size = dot(way, way);
    let t = if size > 0.0 { (dot(sub(point, a), way) / size).max(0.0).min(1.0) } else { 0.0 };
    distance(point, [0, 1, 2].map(|k| a[k] + t * way[k]))
}

impl<'a> Side<'a> {
    pub fn new(draft: &'a Draft, face: usize, is_outward: bool) -> Side<'a> {
        let shape = &draft.faces[face];
        let surface = &shape.surface;
        let trace = draft.trace(&shape.loops, surface);
        let edges: Vec<Rim> = shape.loops.iter().flatten().map(|&(edge, is_forward)| {
            let path = &draft.edges[edge].path;
            Rim { path, is_forward, points: path.parameters().into_iter().map(|t| path.at(t).point).collect() }
        }).collect();
        let mut side = Side { surface, trace, sign: if is_outward { 1.0 } else { -1.0 }, around: [[0.0; 3]; 2], edges, places: Vec::new(), width: 0.0 };
        let circles = side.circles();
        side.width = if side.edges.is_empty() { f64::INFINITY } else { 2.0 * circles.iter().map(|circle| circle.0).fold(0.0, f64::max) };
        for count in [GRID, 4 * GRID] {
            if side.places.is_empty() {
                side.places = virtual_topo::places(surface, &side.trace, count).into_iter().filter(|&uv| side.has(uv)).map(|uv| surface.at(uv).point).collect();
            }
        }
        if side.places.is_empty() {
            side.places = circles.into_iter().map(|circle| circle.1).collect();
        }
        let mut around = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for point in side.places.iter().chain(side.edges.iter().flat_map(|rim| &rim.points)) {
            for k in 0..3 {
                around[0][k] = around[0][k].min(point[k]);
                around[1][k] = around[1][k].max(point[k]);
            }
        }
        side.around = around;
        side
    }

    /// The nearest place on an edge, the edge, and how far that is
    fn nearest(&self, point: Vector) -> Option<(&Rim, OnCurve)> {
        let mut all: Vec<(f64, &Rim)> = self.edges.iter().map(|rim| (rim.least(point)[0], rim)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut best: Option<(&Rim, OnCurve)> = None;
        for (least, rim) in all {
            if best.as_ref().is_some_and(|best| least >= best.1.distance) {
                break;
            }
            let on = rim.path.project(point);
            if best.as_ref().map_or(true, |best| on.distance < best.1.distance) {
                best = Some((rim, on));
            }
        }
        best
    }

    /// Whether the face has a place of its surface. Close to an edge, the straight steps of its trace don't tell.
    pub fn has(&self, uv: [f64; 2]) -> bool {
        let at = self.surface.at(uv);
        if let Some((rim, on)) = self.nearest(at.point) {
            let range = rim.path.range();
            // Next to a corner the straight steps are right.
            let is_within = range.period.is_some() || on.t > range.low && on.t < range.high;
            let way = sub(at.point, on.point);
            let along = scale(rim.path.at(on.t).first, if rim.is_forward { 1.0 } else { -1.0 });
            let left = cross(at.normal, along);
            let aside = dot(way, left) / (length(way) * length(left));
            if is_within && on.distance < rim.least(at.point)[1] && aside.abs() > 0.5 {
                return aside > 0.0;
            }
        }
        self.trace.contains(self.surface, uv)
    }

    /// The largest circles in it that touch its edges at some places: half their width, and their centre
    fn circles(&self) -> Vec<(f64, Vector)> {
        let corners = self.edges.iter().flat_map(|rim| &rim.points);
        let around = corners.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
            [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]
        });
        let whole = distance(around[0], around[1]);
        let mut circles = Vec::new();
        for rim in &self.edges {
            let range = rim.path.range();
            // Among them the middle
            for k in 1..PLACES {
                let at = rim.path.at(range.low + (range.high - range.low) * k as f64 / PLACES as f64);
                let normal = self.surface.at(self.surface.project(at.point).uv).normal;
                let Some(left) = unit(scale(cross(normal, at.first), if rim.is_forward { 1.0 } else { -1.0 })) else { continue };
                let circle = |radius: f64| {
                    let centre = self.surface.project(add(at.point, scale(left, radius))).point;
                    let free = self.nearest(centre).map_or(0.0, |near| near.1.distance);
                    (free >= (1.0 - 1e-6) * distance(centre, at.point)).then_some((free, centre))
                };
                let (mut low, mut high) = (0.0, whole);
                let mut best = None;
                for _ in 0..24 {
                    let radius = (low + high) / 2.0;
                    match circle(radius) {
                        Some(found) => {
                            low = radius;
                            best = Some(found);
                        }
                        None => high = radius,
                    }
                }
                circles.extend(best);
            }
        }
        circles
    }

    /// The normal out of the body at the point of the surface nearest to another one
    pub fn normal(&self, point: Vector) -> Vector {
        scale(self.surface.at(self.surface.project(point).uv).normal, self.sign)
    }

    fn is_beyond(&self, point: Vector, far: f64) -> bool {
        let gaps = [0, 1, 2].map(|k| (self.around[0][k] - point[k]).max(point[k] - self.around[1][k]).max(0.0));
        length(gaps) > far
    }

    /// How far the face is from a point whose nearest place on the surface it has
    pub fn holds(&self, point: Vector) -> Option<f64> {
        let on = self.surface.project(point);
        self.has(on.uv).then_some(on.distance)
    }
}

/// The nearest face across the material from a place on a face, and how far it is
fn across(sides: &BTreeMap<usize, Side>, face: usize, from: Vector) -> Option<(usize, f64)> {
    let out = sides[&face].normal(from);
    let mut best: Option<(usize, f64)> = None;
    for (&other, side) in sides.iter().filter(|(other, _)| **other != face) {
        let limit = best.map_or(f64::INFINITY, |best| best.1);
        if side.is_beyond(from, limit) {
            continue;
        }
        let on = side.surface.project(from);
        if !(on.distance < limit && on.distance > 0.0) {
            continue;
        }
        let way = scale(sub(on.point, from), 1.0 / on.distance);
        let normal = scale(side.surface.at(on.uv).normal, side.sign);
        if dot(way, out) < -OPPOSITE && dot(way, normal) > OPPOSITE && side.has(on.uv) {
            best = Some((other, on.distance));
        }
    }
    best
}

fn middle_of(draft: &Draft, edge: usize) -> Vector {
    let path = &draft.edges[edge].path;
    let range = path.range();
    path.at((range.low + range.high) / 2.0).point
}

/// How walls hang together
#[derive(Clone, Copy, Debug)]
enum Link {
    /// Both have this face.
    Common(usize),
    /// The second face is as high as this above the first one, both on the same side
    Beside { faces: [usize; 2], height: f64, is_step: bool },
}

impl<'a> Walls<'a> {
    /// `faces` are those of one solid, and whether the normal of each points out.
    pub fn find(draft: &'a Draft, faces: &[(usize, bool)], limits: &Limits) -> Result<Walls<'a>, Fault> {
        let sides: BTreeMap<usize, Side> = faces.iter().map(|&(face, is_outward)| (face, Side::new(draft, face, is_outward))).collect();
        let fault = |reason, face: usize, at: Vector, detail: String| {
            Err(Fault::new(reason, Subject::Face(face as u32), format!("{}: {}", draft.faces[face].name, detail)).at(at))
        };
        // What each place sees across the material
        let mut seen: BTreeMap<(usize, usize), Vec<f64>> = BTreeMap::new();
        for (&face, side) in &sides {
            for &place in &side.places {
                if let Some((other, far)) = across(&sides, face, place) {
                    seen.entry((face, other)).or_default().push(far);
                }
            }
        }
        let share = |face: usize, other: usize| seen.get(&(face, other)).map_or(0.0, |far| far.len() as f64 / sides[&face].places.len() as f64);
        let mut walls: Vec<Wall> = Vec::new();
        for &(one, other) in seen.keys() {
            if one > other && seen.contains_key(&(other, one)) {
                continue;
            }
            let ways = [(one, other), (other, one)];
            let far: Vec<f64> = ways.iter().filter(|&&(a, b)| share(a, b) >= MOSTLY).flat_map(|way| seen[way].iter().copied()).collect();
            if far.is_empty() {
                continue;
            }
            let thickness = far.iter().sum::<f64>() / far.len() as f64;
            let range = far.iter().fold([f64::INFINITY, 0.0f64], |[low, high], &far| [low.min(far), high.max(far)]);
            let wide = sides[&one].width.min(sides[&other].width);
            if thickness >= limits.ratio * wide {
                continue;
            }
            if range[1] - range[0] > limits.taper * thickness {
                let detail = format!(
                    "the wall between it and {} is {:.6} to {:.6} thick, which is a taper of {:.3}, and {} is allowed",
                    draft.faces[other].name, range[0], range[1], (range[1] - range[0]) / thickness, limits.taper
                );
                return fault(TAPERED, one, sides[&one].places[0], detail);
            }
            walls.push(Wall { faces: [one, other], thickness, range, depth: thickness / 2.0, run: walls.len(), way: 1.0 });
        }

        let mut beside: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &face in sides.keys() {
            for &(edge, _) in draft.faces[face].loops.iter().flatten() {
                beside.entry(edge).or_default().push(face);
            }
        }
        // An edge that one face has on both sides is a cut in it.
        let beside: BTreeMap<usize, [usize; 2]> = beside.into_iter().filter_map(|(edge, faces)| Some((edge, [*faces.first()?, *faces.get(1)?]))).collect();
        let walls_of = |face: usize| -> Vec<usize> { (0..walls.len()).filter(|&wall| walls[wall].faces.contains(&face)).collect() };
        for (&face, side) in &sides {
            let own = walls_of(face);
            if !own.is_empty() {
                let count = side.places.iter().filter(|&&place| {
                    across(&sides, face, place).is_some_and(|(other, _)| own.iter().any(|&wall| walls[wall].faces.contains(&other)))
                }).count();
                if (count as f64) < MOSTLY * side.places.len() as f64 {
                    let detail = format!("only {} of {} places on it have a wall behind them", count, side.places.len());
                    return fault(NOT_THIN, face, side.places[0], detail);
                }
                continue;
            }
            let neighbours = beside.values().filter(|pair| pair.contains(&face)).flatten();
            let thick = neighbours.flat_map(|&face| walls_of(face)).map(|wall| walls[wall].thickness).fold(0.0, f64::max);
            if side.width > SLANTED * thick {
                let at = side.places.first().copied().unwrap_or(side.around[0]);
                let detail = if thick > 0.0 {
                    format!("it is {:.6} wide and isn't the side of a wall. As the end of one it could be {:.6} wide", side.width, SLANTED * thick)
                } else {
                    format!("it is {:.6} wide, and no wall that is thinner than wide begins at it or beside it", side.width)
                };
                return fault(NOT_THIN, face, at, detail);
            }
        }
        let mut all = Walls { sides, walls, leaves: Vec::new(), leaf_of: BTreeMap::new(), beside };
        all.place(draft)?;
        all.find_leaves();
        Ok(all)
    }

    fn links(&self, draft: &Draft) -> Vec<([usize; 2], Link)> {
        let mut links = Vec::new();
        let count = self.walls.len();
        let mut walls_of: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (number, wall) in self.walls.iter().enumerate() {
            wall.faces.iter().for_each(|&face| walls_of.entry(face).or_default().push(number));
        }
        for one in 0..count {
            for other in one + 1..count {
                if let Some(&face) = self.walls[one].faces.iter().find(|face| self.walls[other].faces.contains(face)) {
                    links.push(([one, other], Link::Common(face)));
                }
            }
        }
        // `at` is a place on the second face. The first one goes on below or above it.
        let mut connect = |[a, b]: [usize; 2], at: Vector, is_step: bool, most: f64| {
            let normals = [a, b].map(|face| self.sides[&face].normal(at));
            if dot(normals[0], normals[1]) < GOES_ON {
                return;
            }
            let height = if is_step { dot(sub(at, self.sides[&a].surface.project(at).point), normals[0]) } else { 0.0 };
            if height.abs() > most {
                return;
            }
            for &one in walls_of.get(&a).into_iter().flatten() {
                for &other in walls_of.get(&b).into_iter().flatten().filter(|&&other| other != one) {
                    links.push(([one, other], Link::Beside { faces: [a, b], height, is_step }));
                }
            }
        };
        let is_side = |face: usize| walls_of.contains_key(&face);
        let mut at_end: BTreeMap<usize, Vec<(usize, Vector)>> = BTreeMap::new();
        for (&edge, &[a, b]) in &self.beside {
            let at = middle_of(draft, edge);
            match [is_side(a), is_side(b)] {
                [true, true] if a != b => connect([a, b], at, false, 0.0),
                [true, false] => at_end.entry(b).or_default().push((a, at)),
                [false, true] => at_end.entry(a).or_default().push((b, at)),
                _ => {}
            }
        }
        for (_, faces) in at_end {
            for (k, &(a, _)) in faces.iter().enumerate() {
                for &(b, at) in faces[k + 1..].iter().filter(|other| other.0 != a) {
                    let thick = [a, b].iter().flat_map(|face| &walls_of[face]).map(|&wall| self.walls[wall].thickness).fold(0.0, f64::max);
                    connect([a, b], at, true, 2.0 * thick);
                }
            }
        }
        links
    }

    /// Finds how deep in each wall its reference surface lies.
    fn place(&mut self, draft: &Draft) -> Result<(), Fault> {
        let links = self.links(draft);
        let rank = |link: &Link| match link {
            Link::Common(_) => 0,
            Link::Beside { is_step: false, .. } => 1,
            Link::Beside { is_step: true, .. } => 2,
        };
        // The depth that a link gives to its second wall below one of that one's faces, and the face of the first wall on the same side
        let passed = |walls: &[Wall], [from, to]: [usize; 2], link: &Link| -> (usize, f64, usize) {
            match *link {
                Link::Common(face) => (face, walls[from].below(face), face),
                Link::Beside { faces: [a, b], height, .. } => {
                    if walls[from].faces.contains(&a) && walls[to].faces.contains(&b) {
                        (b, walls[from].below(a) + height, a)
                    } else {
                        (a, walls[from].below(b) - height, b)
                    }
                }
            }
        };
        let area = |wall: &Wall| wall.faces.map(|face| draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value)).iter().sum::<f64>();
        let mut order: Vec<usize> = (0..self.walls.len()).collect();
        // Walls of one exact thickness first, since their middle is exact
        let is_even = |wall: &Wall| wall.range[1] - wall.range[0] <= 1e-6 * wall.thickness;
        order.sort_by(|&a, &b| {
            let (a_wall, b_wall) = (&self.walls[a], &self.walls[b]);
            is_even(b_wall).cmp(&is_even(a_wall)).then(area(b_wall).total_cmp(&area(a_wall))).then(a.cmp(&b))
        });
        let mut is_placed = vec![false; self.walls.len()];
        for start in order {
            if is_placed[start] {
                continue;
            }
            is_placed[start] = true;
            // The best link from what has its place to what hasn't
            loop {
                let next = links.iter().filter(|(walls, _)| is_placed[walls[0]] != is_placed[walls[1]]).min_by_key(|(_, link)| rank(link));
                let Some((pair, link)) = next else { break };
                let pair = if is_placed[pair[0]] { *pair } else { [pair[1], pair[0]] };
                let (face, depth, other) = passed(&self.walls, pair, link);
                let (run, way, is_first) = (self.walls[pair[0]].run, self.walls[pair[0]].way, self.walls[pair[0]].faces[0] == other);
                let wall = &mut self.walls[pair[1]];
                wall.set(face, depth);
                wall.run = run;
                wall.way = if (wall.faces[0] == face) == is_first { way } else { -way };
                is_placed[pair[1]] = true;
            }
        }
        for (pair, link) in &links {
            let (face, depth, _) = passed(&self.walls, *pair, link);
            let wall = &self.walls[pair[1]];
            let away = (wall.below(face) - depth).abs();
            let varies = wall.range[1] - wall.range[0] + self.walls[pair[0]].range[1] - self.walls[pair[0]].range[0];
            if away > 1e-3 * wall.thickness + varies {
                let detail = format!(
                    "{}: the surface through its wall would be {:.6} below it from one side and {:.6} from the other", draft.faces[face].name, wall.below(face), depth
                );
                return Err(Fault::new(NO_COMMON_SURFACE, Subject::Face(face as u32), detail).at(self.sides[&face].places[0]));
            }
        }
        // The surface of a run moves as little as it has to, so that it is within all walls.
        for run in 0..self.walls.len() {
            let own = self.walls.iter().filter(|wall| wall.run == run);
            let [low, high] = own.fold([f64::NEG_INFINITY, f64::INFINITY], |[low, high], wall| {
                let (up, down) = (wall.thickness - wall.depth, -wall.depth);
                if wall.way > 0.0 { [low.max(down), high.min(up)] } else { [low.max(-up), high.min(-down)] }
            });
            let by = if low > high { 0.0 } else { 0.0f64.max(low).min(high) };
            self.walls.iter_mut().filter(|wall| wall.run == run).for_each(|wall| wall.depth += wall.way * by);
        }
        for wall in &self.walls {
            if wall.depth < -1e-9 * wall.thickness || wall.depth > wall.thickness * (1.0 + 1e-9) {
                let face = wall.faces[0];
                let detail = format!(
                    "{}: the surface that goes on from the walls beside it is {:.6} below it, and the wall is {:.6} thick", draft.faces[face].name, wall.depth, wall.thickness
                );
                return Err(Fault::new(NO_COMMON_SURFACE, Subject::Face(face as u32), detail).at(self.sides[&face].places[0]));
            }
        }
        Ok(())
    }

    /// The reference surface of a wall, seen from one of its faces, with the face's normal
    fn surface_of(&self, wall: usize, face: usize) -> Surface {
        let side = &self.sides[&face];
        side.surface.raised(-side.sign * self.walls[wall].below(face))
    }

    fn find_leaves(&mut self) {
        let near = self.near();
        let mut leaves: Vec<Leaf> = Vec::new();
        for number in 0..self.walls.len() {
            // The side whose surface is simpler, or the larger one
            let is_plain = |face: usize| matches!(self.sides[&face].surface, Surface::Basic(_));
            let [a, b] = self.walls[number].faces;
            let base = if is_plain(b) && !is_plain(a) { b } else { a };
            let surface = self.surface_of(number, base);
            let is_same = |leaf: &Leaf| {
                let side = &self.sides[&base];
                let step = (side.places.len() / 8).max(1);
                side.places.iter().step_by(step).all(|&place| {
                    let on = surface.project(place);
                    let there = leaf.surface.project(on.point);
                    there.distance <= near && dot(leaf.surface.at(there.uv).normal, surface.at(on.uv).normal).abs() > 0.999
                })
            };
            let place = leaves.iter().position(is_same).unwrap_or_else(|| {
                leaves.push(Leaf { surface: surface.clone(), walls: Vec::new(), sides: Vec::new() });
                leaves.len() - 1
            });
            leaves[place].walls.push(number);
        }
        for (number, leaf) in leaves.iter_mut().enumerate() {
            for &wall in &leaf.walls {
                for face in self.walls[wall].faces {
                    if leaf.sides.iter().any(|side| side.0 == face) {
                        continue;
                    }
                    let at = self.sides[&face].places[0];
                    let normal = leaf.surface.at(leaf.surface.project(at).uv).normal;
                    leaf.sides.push((face, dot(self.sides[&face].normal(at), normal) > 0.0));
                    self.leaf_of.insert(face, Some(number));
                }
            }
        }
        for &face in self.sides.keys() {
            self.leaf_of.entry(face).or_insert(None);
        }
        self.leaves = leaves;
    }

    /// Up to this far apart, points and lines are the same.
    pub fn near(&self) -> f64 {
        0.01 * self.walls.iter().map(|wall| wall.thickness).fold(f64::INFINITY, f64::min)
    }
}
