//! Which faces of a solid are the two sides of a wall, and where the wall's reference surface lies

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use geom_model::Draft;
use geom_shape::Surface;
use virtual_topo::Region;

use crate::{Limits, NO_COMMON_SURFACE, NOT_THIN, TAPERED};

/// How many places a face has along u and v
const GRID: usize = 12;

/// The cosine of the most that a wall's sides may be turned against each other
const OPPOSITE: f64 = 0.9;

/// A wall's side sees the other one from at least this part of its places, or that sees it so.
const MOSTLY: f64 = 0.5;

/// The end of a wall may be wider than the wall is thick, by this.
const SLANTED: f64 = 1.6;
/// If it leans, it is wider for that reason, and may be up to this many times as wide as the wall is thick.
const LEANING: f64 = 3.0;
/// As a leaning end it may be this many times as wide as one that is square to the wall and leans just so.
const AS_LEANS: f64 = 1.1;

/// The cosine of the angle up to which walls go on into each other: 20 degrees
pub const GOES_ON: f64 = 0.94;

/// Heights and depths that differ by less than this part of a wall's thickness are the same.
const SAME: f64 = 1e-3;

/// A face with what questions about it need
pub struct Side<'a> {
    pub surface: &'a Surface,
    region: Region<'a>,
    /// 1 if the surface's normal points out of the body, and -1 if not
    pub sign: f64,
    /// Two corners of a box around it
    around: [Vector; 2],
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
    /// The face that the reference surface is parallel to. That matters if the distance between the faces varies
    base: usize,
    /// Walls with the same number go on into each other.
    pub run: usize,
    /// 1 if its first face is on the same side as that of the first wall of its run, and -1 if not
    way: f64,
}

impl Wall {
    /// How far the reference surface is below a face, on average
    pub fn below(&self, face: usize) -> f64 {
        if face == self.faces[0] { self.depth } else { self.thickness - self.depth }
    }

    fn set(&mut self, face: usize, depth: f64) {
        self.depth = if face == self.faces[0] { depth } else { self.thickness - depth };
        self.base = face;
    }

    fn is_even(&self) -> bool {
        self.range[1] - self.range[0] <= 1e-6 * self.thickness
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

impl<'a> Side<'a> {
    pub fn new(draft: &'a Draft, face: usize, is_outward: bool) -> Side<'a> {
        let shape = &draft.faces[face];
        let region = Region::new(draft, &shape.surface, &shape.loops);
        let circles = region.circles();
        let width = if region.is_whole() { f64::INFINITY } else { 2.0 * circles.iter().map(|circle| circle.0).fold(0.0, f64::max) };
        let mut places = region.places(GRID);
        if places.is_empty() {
            places = circles.into_iter().map(|circle| circle.1).collect();
        }
        let mut side = Side { surface: &shape.surface, sign: if is_outward { 1.0 } else { -1.0 }, around: [[0.0; 3]; 2], region, places, width };
        let mut around = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for point in side.places.iter().chain(side.region.corners()) {
            for k in 0..3 {
                around[0][k] = around[0][k].min(point[k]);
                around[1][k] = around[1][k].max(point[k]);
            }
        }
        side.around = around;
        side
    }

    /// The normal out of the body at the point of the surface nearest to another one
    pub fn normal(&self, point: Vector) -> Vector {
        scale(self.surface.at(self.surface.project(point).uv).normal, self.sign)
    }

    /// How far a point is from the box around the face
    fn gap(&self, point: Vector) -> f64 {
        length([0, 1, 2].map(|k| (self.around[0][k] - point[k]).max(point[k] - self.around[1][k]).max(0.0)))
    }

    /// Whether something of the box around the face may lie behind a place whose normal is this, in about the opposite direction
    fn is_behind(&self, place: Vector, out: Vector) -> bool {
        let [low, high] = self.around;
        // A face that bends may stand out of the box a little, which knows only some of its places.
        let radius = 0.6 * length(sub(high, low));
        let to = sub(scale(add(low, high), 0.5), place);
        let deep = -dot(to, out);
        let aside = length(add(to, scale(out, deep)));
        // From the centre to the cone around that direction
        aside * OPPOSITE - deep * (1.0 - OPPOSITE * OPPOSITE).sqrt() <= radius
    }

    /// How far the face is from a point whose nearest place on the surface it has
    pub fn holds(&self, point: Vector) -> Option<f64> {
        let on = self.surface.project(point);
        self.region.has(on.uv).then_some(on.distance)
    }
}

/// The nearest face across the material from a place on a face, and how far it is
fn across(sides: &BTreeMap<usize, Side>, face: usize, from: Vector) -> Option<(usize, f64)> {
    let out = sides[&face].normal(from);
    // Those whose boxes are nearest come first, and most of the others are farther than the face that is found then.
    let behind = |side: &&Side| side.is_behind(from, out);
    let mut order: Vec<(f64, usize)> =
        sides.iter().filter(|(other, _)| **other != face).filter(|(_, side)| behind(side)).map(|(&other, side)| (side.gap(from), other)).collect();
    order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut best: Option<(usize, f64)> = None;
    for (gap, other) in order {
        let limit = best.map_or(f64::INFINITY, |best| best.1);
        if gap > limit {
            break;
        }
        let side = &sides[&other];
        let on = side.surface.project(from);
        if !(on.distance < limit && on.distance > 0.0) {
            continue;
        }
        let way = scale(sub(on.point, from), 1.0 / on.distance);
        let normal = scale(side.surface.at(on.uv).normal, side.sign);
        if dot(way, out) < -OPPOSITE && dot(way, normal) > OPPOSITE && side.region.has(on.uv) {
            best = Some((other, on.distance));
        }
    }
    best
}

fn middle_of(draft: &Draft, edge: usize) -> Vector {
    let path = &draft.edges[edge].path;
    let range = path.range();
    path.point((range.low + range.high) / 2.0)
}

/// Where two sides that go on into each other meet, from the best place to know it to the worst
#[derive(Clone, Copy, Debug)]
enum Meeting {
    /// At an edge
    Edge,
    /// On opposite edges of the end of a wall, such as a step
    Step,
    /// Somewhere along the end of a wall. What is between them there may be anything
    Along,
}

/// How walls hang together
#[derive(Clone, Copy, Debug)]
enum Link {
    /// Both have this face.
    Common(usize),
    /// The second face is as high as this above the first one, both on the same side, and `doubt` is how much that depends on where it is
    /// measured. `at` is a place on the second one where they meet
    Beside { faces: [usize; 2], height: f64, doubt: f64, meeting: Meeting, at: Vector },
}

/// How much further apart than an end is wide two edges of it may be to be opposite ones
const OPPOSITE_EDGES: f64 = 1.25;

/// How high a face is above another one that is beside it, between a place on each, and how much that depends on where it is measured. The
/// face that bends less between the two places counts more. Two flat faces that meet at an angle within an end are equally high.
fn height_of([a, b]: [&Side; 2], [on_a, on_b]: [Vector; 2]) -> (f64, f64) {
    // Of a point above a side, and how much that side turns up to there
    let above = |side: &Side, from: Vector, to: Vector| {
        let normal = side.normal(to);
        (dot(sub(to, side.surface.project(to).point), normal), length(sub(normal, side.normal(from))))
    };
    let ((up, turn_a), (down, turn_b)) = (above(a, on_a, on_b), above(b, on_b, on_a));
    let part = if turn_a + turn_b > 1e-9 { turn_b / (turn_a + turn_b) } else { 0.5 };
    let height = part * up - (1.0 - part) * down;
    (height, (up - height).abs().max((down + height).abs()))
}

/// Where two walls lie flat on each other and both go on beyond that, as a skirt that laps over a shell, what is there is a third wall. It is small beside both of its
/// faces, so few of their places see it. But the two walls have faces on one surface there, with the material on opposite sides, and the third one begins at an edge of such
/// a face.
fn laps(draft: &Draft, sides: &BTreeMap<usize, Side>, walls: &[Wall]) -> Vec<Wall> {
    let mut found: Vec<Wall> = Vec::new();
    for (k, one) in walls.iter().enumerate() {
        for other in &walls[k + 1..] {
            for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                // `x` and `y` are on one surface, and `p` and `q` are the sides of what is on both sides of it.
                let ([x, p], [y, q]) = ([one.faces[a], one.faces[1 - a]], [other.faces[b], other.faces[1 - b]]);
                let small = SAME * one.thickness.min(other.thickness);
                let is_flat_on = |place: &Vector| sides[&y].surface.project(*place).distance <= small && dot(sides[&x].normal(*place), sides[&y].normal(*place)) < -GOES_ON;
                if p == q || !sides[&x].places.iter().take(3).all(is_flat_on) || walls.iter().chain(&found).any(|wall| wall.faces == [p, q] || wall.faces == [q, p]) {
                    continue;
                }
                let mut far: Vec<f64> = Vec::new();
                for &(edge, _) in [x, y].iter().flat_map(|face| draft.faces[*face].loops.iter().flatten()) {
                    let at = middle_of(draft, edge);
                    let near = draft.edges[edge].path.project(at);
                    let along = draft.edges[edge].path.at(near.t).first;
                    let aside = cross(sides[&x].normal(at), along);
                    for by in [-0.5, 0.5].map(|by| by * one.thickness.min(other.thickness) / length(aside)) {
                        let place = add(at, scale(aside, by));
                        // Seen from one side and from the other one
                        let ways = [[p, q], [q, p]].map(|[from, to]| {
                            let on = sides[&from].surface.project(place);
                            across(sides, from, on.point).filter(|seen| sides[&from].region.has(on.uv) && seen.0 == to).map(|seen| seen.1)
                        });
                        if let [Some(there), Some(back)] = ways {
                            far.extend([there, back]);
                        }
                    }
                }
                if !far.is_empty() {
                    let range = far.iter().fold([f64::INFINITY, 0.0f64], |[low, high], &far| [low.min(far), high.max(far)]);
                    let thickness = far.iter().sum::<f64>() / far.len() as f64;
                    found.push(Wall { faces: [p, q], thickness, range, depth: thickness / 2.0, base: p, run: walls.len() + found.len(), way: 1.0 });
                }
            }
        }
    }
    found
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
            walls.push(Wall { faces: [one, other], thickness, range, depth: thickness / 2.0, base: one, run: walls.len(), way: 1.0 });
        }

        let laps = laps(draft, &sides, &walls);
        walls.extend(laps);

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
            let neighbours: BTreeSet<usize> = beside.values().filter(|pair| pair.contains(&face)).flatten().copied().collect();
            let thick = neighbours.iter().flat_map(|&face| walls_of(face)).map(|wall| walls[wall].thickness).fold(0.0, f64::max);
            // The end of a leg on a ball leans, for one
            let leaning = walls.iter().filter(|wall| wall.faces.iter().all(|other| neighbours.contains(other))).map(|wall| {
                let straight = side.places.iter().map(|&place| length(cross(side.normal(place), sides[&wall.faces[0]].normal(place)))).fold(1.0, f64::min);
                wall.thickness * (AS_LEANS / straight).min(LEANING)
            }).fold(0.0, f64::max);
            let most = leaning.max(SLANTED * thick);
            if side.width > most {
                let at = side.places.first().copied().unwrap_or(side.around[0]);
                let detail = if thick > 0.0 {
                    format!("it is {:.6} wide and isn't the side of a wall. As the end of one it could be {:.6} wide", side.width, most)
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
        // The walls of two faces, two by two
        let pairs = |[a, b]: [usize; 2]| -> Vec<[usize; 2]> {
            walls_of[&a].iter().flat_map(|&one| walls_of[&b].iter().filter(move |&&other| other != one).map(move |&other| [one, other])).collect()
        };
        let goes_on = |[a, b]: [usize; 2], at: Vector| dot(self.sides[&a].normal(at), self.sides[&b].normal(at)) >= GOES_ON;
        let is_side = |face: usize| walls_of.contains_key(&face);
        // The sides around each end, with their edges there
        let mut at_end: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for (&edge, &[a, b]) in &self.beside {
            match [is_side(a), is_side(b)] {
                [true, true] if a != b => {
                    let at = middle_of(draft, edge);
                    if goes_on([a, b], at) {
                        let link = Link::Beside { faces: [a, b], height: 0.0, doubt: 0.0, meeting: Meeting::Edge, at };
                        links.extend(pairs([a, b]).into_iter().map(|pair| (pair, link)));
                    }
                }
                [true, false] => at_end.entry(b).or_default().push((a, edge)),
                [false, true] => at_end.entry(a).or_default().push((b, edge)),
                _ => {}
            }
        }
        let mut along: Vec<[(usize, usize); 2]> = Vec::new();
        for (end, sides) in at_end {
            let most = OPPOSITE_EDGES * self.sides[&end].width;
            for (k, &(a, edge_a)) in sides.iter().enumerate() {
                for &(b, edge_b) in sides[k + 1..].iter().filter(|other| other.0 != a) {
                    // The middle of one edge, and the place on the other one that is nearest to it
                    let [from_a, from_b] = [[edge_a, edge_b], [edge_b, edge_a]].map(|[from, to]| {
                        let at = middle_of(draft, from);
                        (at, draft.edges[to].path.project(at))
                    });
                    let places = if from_b.1.distance <= from_a.1.distance { [from_b.1.point, from_b.0] } else { [from_a.0, from_a.1.point] };
                    if !goes_on([a, b], places[1]) {
                        continue;
                    }
                    if from_a.1.distance.min(from_b.1.distance) <= most {
                        let (height, doubt) = height_of([&self.sides[&a], &self.sides[&b]], places);
                        let link = Link::Beside { faces: [a, b], height, doubt, meeting: Meeting::Step, at: places[1] };
                        links.extend(pairs([a, b]).into_iter().map(|pair| (pair, link)));
                    } else {
                        along.push([(a, edge_a), (b, edge_b)]);
                    }
                }
            }
        }
        // Which walls hang together already
        let mut part: Vec<usize> = (0..count).collect();
        for ([one, other], _) in &links {
            let (from, to) = (part[*one], part[*other]);
            part.iter_mut().filter(|part| **part == from).for_each(|part| *part = to);
        }
        // Two sides along the same end that have nothing else in common may still be meant as one, such as those of a plate that goes through
        // another one. Then they are parallel, and their walls partly as high as each other.
        for [(a, _), (b, edge)] in along {
            let path = &draft.edges[edge].path;
            let range = path.range();
            let places = [0.0, 0.5, 1.0].map(|t| path.at(range.low + (range.high - range.low) * t).point);
            let heights = places.map(|at| dot(sub(at, self.sides[&a].surface.project(at).point), self.sides[&a].normal(at)));
            let height = heights[1];
            let doubt = (heights[0] - height).abs().max((heights[2] - height).abs());
            let link = Link::Beside { faces: [a, b], height, doubt, meeting: Meeting::Along, at: places[1] };
            links.extend(pairs([a, b]).into_iter().filter(|&[one, other]| {
                let thick = [one, other].map(|wall| self.walls[wall].thickness);
                part[one] != part[other] && doubt <= SAME * thick[0].min(thick[1]) && height > -thick[0] && height < thick[1]
            }).map(|pair| (pair, link)));
        }
        links
    }

    /// Finds how deep in each wall its reference surface lies.
    fn place(&mut self, draft: &Draft) -> Result<(), Fault> {
        let links = self.links(draft);
        let rank = |link: &Link| match link {
            Link::Common(_) => 0,
            Link::Beside { meeting, .. } => 1 + *meeting as usize,
        };
        // The depth that a link gives to its second wall below one of that one's faces, and the face of the first wall on the same side
        let sides = &self.sides;
        let passed = |walls: &[Wall], [from, to]: [usize; 2], link: &Link| -> (usize, f64, usize) {
            // Where the walls meet, a wall that varies may be thinner or thicker than on average.
            let below = |face: usize, at: Vector| {
                let wall = &walls[from];
                if face == wall.base || wall.is_even() { wall.below(face) } else { sides[&wall.base].surface.project(at).distance - wall.below(wall.base) }
            };
            match *link {
                Link::Common(face) => (face, walls[from].below(face), face),
                Link::Beside { faces: [a, b], height, at, .. } => {
                    if walls[from].faces.contains(&a) && walls[to].faces.contains(&b) {
                        (b, below(a, sides[&a].surface.project(at).point) + height, a)
                    } else {
                        (a, below(b, at) - height, b)
                    }
                }
            }
        };
        let area = |wall: &Wall| wall.faces.map(|face| draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value)).iter().sum::<f64>();
        let mut order: Vec<usize> = (0..self.walls.len()).collect();
        // Walls of one exact thickness first, since their middle is exact
        order.sort_by(|&a, &b| {
            let (a_wall, b_wall) = (&self.walls[a], &self.walls[b]);
            b_wall.is_even().cmp(&a_wall.is_even()).then(area(b_wall).total_cmp(&area(a_wall))).then(a.cmp(&b))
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
            let doubt = if let Link::Beside { doubt, .. } = link { *doubt } else { 0.0 };
            if away > SAME * wall.thickness + varies + doubt {
                let detail = format!(
                    "{}: the surface through its wall would be {:.6} below it from one side and {:.6} from the other", draft.faces[face].name, wall.below(face), depth
                );
                return Err(Fault::new(NO_COMMON_SURFACE, Subject::Face(face as u32), detail).at(self.sides[&face].places[0]));
            }
        }
        // The surface of a run moves as little as it has to, so that it is within all walls. Where two plates lap over each other, there is one such place, and rounding
        // must not take it away. Neither must a wall that is thinner on average than where it meets the others.
        let room = |wall: &Wall| wall.range[1] - wall.range[0] + 1e-9 * wall.thickness;
        for run in 0..self.walls.len() {
            let own = || self.walls.iter().filter(|wall| wall.run == run);
            let within = |has_room: bool| own().fold([f64::NEG_INFINITY, f64::INFINITY], |[low, high], wall| {
                let more = if has_room { room(wall) } else { 0.0 };
                let (up, down) = (wall.thickness - wall.depth + more, -wall.depth - more);
                if wall.way > 0.0 { [low.max(down), high.min(up)] } else { [low.max(-up), high.min(-down)] }
            });
            let [low, high] = Some(within(false)).filter(|[low, high]| low <= high).unwrap_or_else(|| within(true));
            let by = if low > high { 0.0 } else { 0.0f64.max(low).min(high) };
            self.walls.iter_mut().filter(|wall| wall.run == run).for_each(|wall| wall.depth += wall.way * by);
        }
        for wall in &self.walls {
            if wall.depth < -2.0 * room(wall) || wall.depth > wall.thickness + 2.0 * room(wall) {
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
            // The side whose surface is simpler, if it makes no difference
            let is_plain = |face: usize| matches!(self.sides[&face].surface, Surface::Basic(_));
            let wall = &self.walls[number];
            let base = if wall.is_even() { wall.faces.into_iter().find(|&face| is_plain(face)).unwrap_or(wall.faces[0]) } else { wall.base };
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
