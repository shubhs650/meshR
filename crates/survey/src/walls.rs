//! How thick the material is behind each part of the surface

use arena::Id;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, BodyKind, Edge, Face, Geometry};
use size_field::{Sizes, Source};
use skin::Skin;

use crate::rays::Rays;
use crate::{CHORD, Rules, Thinnest, Wishes, chord};

/// A triangle of the rough skin, seen from one of its bodies, or of no solid
pub struct Sample {
    pub face: Id<Face>,
    /// On the true surface
    pub at: Vector,
    /// How far around it stands for others
    radius: f64,
    /// The longest side of its triangle of the rough skin
    rough: f64,
    /// Into the material
    way: Vector,
    pub area: f64,
    /// Its own triangle
    corners: [Vector; 3],
    /// How much the surface bends, positive if it narrows into the material
    bends: [f64; 2],
    behind: Option<Behind>,
    /// What is across a gap that is so narrow that the surface's triangles could reach through it
    ahead: Option<Behind>,
    /// Whether it is seen from a solid that is swept
    is_swept: bool,
    /// Whether that solid gets hexahedra in rows
    is_in_rows: bool,
}

/// The other side of the body, or of a gap
#[derive(Clone, Copy)]
struct Behind {
    /// How far away it is
    far: f64,
    /// Its larger curvature
    bend: f64,
    /// Whether it lies across like the other side of a wall, and not like the next face at a corner
    is_wall: bool,
    /// How far away an edge is at which both sides meet, if there is one. The wall is as thin as one likes near it, and elements needn't
    /// follow.
    wedge: Option<f64>,
}

/// The least size that a wedge asks for, as a part of the distance to its edge. Closer to that than the length of a triangle of the
/// rough skin, it is this part of that length.
const WEDGE: f64 = 0.5;

/// Where a gap asks for sizes below this part of the largest one, both sides count as touching.
const TOUCHING: f64 = 1.0 / 64.0;

/// The cosine of how far the other side of a wall may be turned: 45 degrees
const ACROSS: f64 = 0.707_106_781_186_547_5;

/// How many hits of the rough skin are looked at. More than two are rare.
const TRIES: usize = 8;

/// Asks what is behind points of the surface.
struct Search<'a> {
    geometry: &'a dyn Geometry,
    skin: &'a Skin,
    /// The solids at each face
    sides: Vec<[Option<Id<Body>>; 2]>,
    /// The edges of each face
    edges: Vec<Vec<Id<Edge>>>,
    rays: Rays,
}

impl Search<'_> {
    /// How far a point of one face is from the nearest edge that it has in common with another one
    fn wedge(&self, face: Id<Face>, other: Id<Face>, at: Vector) -> Option<f64> {
        let common = self.edges[face.index()].iter().filter(|edge| face != other && self.edges[other.index()].contains(edge));
        common.map(|&edge| self.geometry.project_to_edge(edge, at).distance).min_by(f64::total_cmp)
    }

    /// What is behind a point of a body's face
    fn behind(&self, body: Id<Body>, face: Id<Face>, at: Vector, way: Vector, longest: f64) -> Option<Behind> {
        let is_mine = |other: Id<Face>| self.sides[other.index()].contains(&Some(body));
        // The ray leaves the body there.
        let turned = |other: Id<Face>| self.sides[other.index()][0] == Some(body);
        self.across(face, at, way, longest, f64::INFINITY, &is_mine, &turned)
    }

    /// What is across the space in front of a point of a face, up to `most` away. The other side is that of any solid.
    fn ahead(&self, face: Id<Face>, at: Vector, way: Vector, longest: f64, most: f64) -> Option<Behind> {
        let has_front = |other: Id<Face>| self.sides[other.index()].iter().filter(|side| side.is_some()).count() == 1;
        // The ray enters a solid there.
        let turned = |other: Id<Face>| self.sides[other.index()][0].is_none();
        self.across(face, at, way, longest, most, &has_front, &turned).filter(|across| across.far <= most)
    }

    /// The first face along a ray among those wanted, whose normal, or its opposite where it isn't `is_along`, is on the ray's side
    #[allow(clippy::too_many_arguments)]
    fn across(
        &self, face: Id<Face>, at: Vector, way: Vector, longest: f64, most: f64, is_wanted: &dyn Fn(Id<Face>) -> bool, is_along: &dyn Fn(Id<Face>) -> bool,
    ) -> Option<Behind> {
        let mut hits: Vec<(f64, u32)> = Vec::new();
        // The rough skin is that far away from the true surface at the most.
        self.rays.hits(at, way, [0.5 * longest, most + 0.5 * longest], &mut hits);
        let found = hits
            .iter()
            .map(|&(far, triangle)| (far, self.skin.triangles[triangle as usize].face))
            .filter(|&(_, other)| is_wanted(other))
            .take(TRIES)
            .filter_map(|(far, other)| {
                let (far, uv) = meet(self.geometry, other, at, way, far)?;
                let there = self.geometry.on_face(other, uv);
                // From its own triangle, it comes back to the start.
                let outwards = if is_along(other) { there.normal } else { scale(there.normal, -1.0) };
                let bend = there.bends().map_or(0.0, |[a, b]| a.abs().max(b.abs()));
                let along = dot(outwards, way);
                (far > 1e-9 * longest && along > 0.0).then_some((Behind { far, bend, is_wall: along > ACROSS, wedge: None }, other))
            })
            .min_by(|a, b| a.0.far.total_cmp(&b.0.far));
        found.map(|(behind, other)| Behind { wedge: if behind.is_wall { self.wedge(face, other, at) } else { None }, ..behind })
    }
}

/// A triangle that is larger than its size by this gets more samples, which may see different walls.
const STEP: f64 = 1.5;

/// The most samples in one triangle are this squared, or more where a face has a size of its own.
const MOST: f64 = 4.0;
const MOST_OWN: f64 = 200.0;

/// Pieces whose sizes differ by more than this factor are cut again, up to so many times.
const UNEVEN: f64 = 2.0;
const DEEP: u32 = 3;

pub fn samples(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules, skin: &Skin) -> Vec<Sample> {
    let topology = geometry.topology();
    let solid = |body: &Id<Body>| topology.bodies[*body].kind == BodyKind::Solid;
    let sides = topology.all_sides().into_iter().map(|sides| sides.map(|body| body.filter(solid))).collect();
    let corners: Vec<[Vector; 3]> = skin.triangles.iter().map(|triangle| triangle.nodes.map(|node| skin.position(node))).collect();
    let edges_of = |face| topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter().map(|step| step.edge)).collect();
    let edges = topology.faces.ids().map(edges_of).collect();
    let search = Search { geometry, skin, sides, edges, rays: Rays::new(corners.clone()) };
    let parts = crew::map(skin.triangles.len().div_ceil(TASK), &|task| {
        let numbers = (TASK * task..skin.triangles.len()).take(TASK);
        numbers.flat_map(|number| samples_of(geometry, wishes, rules, &search, skin.triangles[number].face, corners[number])).collect::<Vec<Sample>>()
    });
    parts.into_iter().flatten().collect()
}

/// So many triangles or samples are one task for a thread.
const TASK: usize = 64;

/// The samples in one triangle of the rough skin
fn samples_of(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules, search: &Search, face: Id<Face>, [a, b, c]: [Vector; 3]) -> Vec<Sample> {
    let mut samples = Vec::new();
    let rough = distance(a, b).max(distance(b, c)).max(distance(c, a));
    let is_sheet = search.sides[face.index()] == [None, None];
    for side in 0..if is_sheet { 1 } else { 2 } {
        let body = search.sides[face.index()][side];
        if body.is_none() && !is_sheet {
            continue;
        }
        let inwards = if side == 0 { -1.0 } else { 1.0 };
        let [is_swept, is_in_rows] = [&wishes.swept, &wishes.in_rows].map(|those| body.is_some_and(|body| those.contains(&body)));
        let own = rules.faces[face.index()];
        let sample = |corners: [Vector; 3]| {
            let [a, b, c] = corners;
            let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
            let on = geometry.on_face(face, geometry.project_to_face(face, middle(corners)).uv);
            let way = scale(on.normal, inwards);
            let behind = body.and_then(|body| search.behind(body, face, on.point, way, longest));
            let bends = on.bends().unwrap_or([0.0; 2]).map(|bend| inwards * bend);
            let has_front = body.is_some() && search.sides[face.index()][1 - side].is_none();
            // Triangles of the wanted size reach no further from a surface that bends like this.
            let reach = rules.on_face(face, &on).powi(2) * bends[0].abs().max(bends[1].abs()) / CHORD;
            let ahead = if has_front && reach > 0.0 { search.ahead(face, on.point, scale(way, -1.0), longest, reach) } else { None };
            let area = length(cross(sub(b, a), sub(c, a))) / 2.0;
            Sample { face, at: on.point, radius: longest / 3.0f64.sqrt(), rough, way, area, corners, bends, behind, ahead, is_swept, is_in_rows }
        };
        // One sample is enough for a triangle that is no larger than the sizes that it finds.
        let mut open = vec![([a, b, c], sample([a, b, c]), 0)];
        while let Some((corners, first, depth)) = open.pop() {
            let (size, most) = own.map_or((first.limit(wishes), MOST), |own| (own, MOST_OWN));
            let longest = first.radius * 3.0f64.sqrt();
            let count = (longest / (STEP * size)).ceil().min(most) as usize;
            if count <= 1 {
                samples.push(first);
                continue;
            }
            let parts: Vec<([Vector; 3], Sample)> = pieces(corners, count).into_iter().map(|piece| (piece, sample(piece))).collect();
            // If all find the same wall, they tell enough of it. If not, those that find a thin one stand for less of it.
            let limits = parts.iter().map(|(_, part)| part.limit(wishes));
            let (least, largest) = limits.fold((f64::INFINITY, 0.0f64), |ends, one| (ends.0.min(one), ends.1.max(one)));
            if own.is_none() && depth < DEEP && largest > UNEVEN * least {
                open.extend(parts.into_iter().map(|(piece, part)| (piece, part, depth + 1)));
            } else {
                samples.extend(parts.into_iter().map(|(_, part)| part));
            }
        }
    }
    samples
}

/// A triangle cut into `count` squared equal ones. Each is a corner of its row or lies upside down between two.
fn pieces([a, b, c]: [Vector; 3], count: usize) -> Vec<[Vector; 3]> {
    let at = |i: usize, j: usize| {
        let (u, v) = (i as f64 / count as f64, j as f64 / count as f64);
        add(a, add(scale(sub(b, a), u), scale(sub(c, a), v)))
    };
    let mut pieces = Vec::with_capacity(count * count);
    for i in 0..count {
        for j in 0..count - i {
            pieces.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
            if i + j + 1 < count {
                pieces.push([at(i + 1, j + 1), at(i, j + 1), at(i + 1, j)]);
            }
        }
    }
    pieces
}

impl Sample {
    /// The size that the wall and the gap allow
    fn limit(&self, wishes: &Wishes) -> f64 {
        self.by_wall(wishes).min(self.by_gap(wishes))
    }

    fn by_gap(&self, wishes: &Wishes) -> f64 {
        let Some(Behind { far, bend, is_wall: true, wedge }) = self.ahead else { return f64::INFINITY };
        let limit = chord(far, bend.max(self.bends[0].abs()).max(self.bends[1].abs()));
        match wedge {
            Some(away) => limit.max(WEDGE * away.max(self.rough)),
            // Both sides touch, or nearly. Elements beside such a place would have to be smaller and smaller, and never fit.
            None if limit < TOUCHING * wishes.size => f64::INFINITY,
            None => limit,
        }
    }

    fn by_wall(&self, wishes: &Wishes) -> f64 {
        let Some(Behind { far: thickness, bend, is_wall: true, wedge }) = self.behind else { return f64::INFINITY };
        let bend = bend.max(self.bends[0].abs()).max(self.bends[1].abs());
        let layer = if wishes.through > 0.0 && !self.is_swept { thickness / wishes.through } else { f64::INFINITY };
        let limit = |layer: f64| layer.max(wishes.smallest).min(chord(thickness, bend));
        match wedge {
            Some(away) if away < self.rough => limit(layer).max(WEDGE * self.rough),
            Some(away) => limit(layer.max(WEDGE * away)),
            None => limit(layer),
        }
    }
}

/// Where a line meets the true surface near a guess, by Newton's method with the tangent plane
fn meet(geometry: &dyn Geometry, face: Id<Face>, start: Vector, way: Vector, guess: f64) -> Option<(f64, [f64; 2])> {
    let mut far = guess;
    for _ in 0..20 {
        let at = add(start, scale(way, far));
        let on = geometry.project_to_face(face, at);
        let normal = geometry.on_face(face, on.uv).normal;
        let along = dot(way, normal);
        if along.abs() < 0.05 {
            return None;
        }
        let step = dot(sub(on.point, at), normal) / along;
        far += step;
        if step.abs() <= 1e-9 * guess.abs().max(far.abs()) {
            return Some((far, on.uv));
        }
    }
    None
}

/// Sources from curvature, own sizes and thickness, and the thinnest place
pub fn add_sources(
    geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules, samples: &[Sample], sources: &mut Vec<Source>,
) -> Option<Thinnest> {
    let mut thinnest: Option<Thinnest> = None;
    for sample in samples {
        let on = geometry.on_face(sample.face, geometry.project_to_face(sample.face, sample.at).uv);
        let mut size = rules.on_face(sample.face, &on);
        if let Some(Behind { far: thickness, is_wall: true, wedge, .. }) = sample.behind {
            if wedge.is_none() && thinnest.is_none_or(|least| thickness < least.thickness) {
                thinnest = Some(Thinnest { thickness, face: sample.face, at: sample.at });
            }
        }
        if rules.faces[sample.face.index()].is_none() {
            size = size.min(sample.limit(wishes).max(rules.floors[sample.face.index()]));
        }
        sources.push(Source { point: sample.at, radius: sample.radius, size });
    }
    thinnest
}

/// How many tetrahedra with edges of h there are in a volume of h^3, and in a wall of one layer over an area of h^2
const PER_CUBE: f64 = 9.5;
const PER_LAYER: f64 = 6.9;

/// The same with hexahedra in rows and other elements between them, where two sides of a wall are across from each other: between flat sides, and between others, where fewer rows fit
const IN_ROWS: [[f64; 2]; 2] = [[4.5, 1.7], [6.0, 2.5]];
/// And where rows don't go, beside others where they do
const BESIDE_ROWS: [f64; 2] = [12.0, 9.0];
/// Rows go through a wall of up to so many sizes, and between flat sides through any.
const ROWS: f64 = 12.0;

/// A wall of up to so many sizes has one layer.
const LAYER: f64 = 1.2;

/// Triangles are counted in parts where the sizes on them differ by more than `UNEVEN`. Parts are cut again up to so many times.
const FINER: u32 = 5;

/// The parts of a triangle in which sizes are even, and the size of each. Sizes are asked for at places moved by `shift`.
fn even_parts(corners: [Vector; 3], shift: Vector, sizes: &dyn Sizes) -> Vec<([Vector; 3], f64)> {
    let size = |place| sizes.at(add(place, shift));
    let mut even = Vec::new();
    let mut open = vec![(corners, 0)];
    while let Some((corners, depth)) = open.pop() {
        let at = middle(corners);
        let here = size(at);
        // Sizes hardly differ on a triangle that is as small as they are.
        if depth < FINER && corners.iter().any(|&corner| distance(corner, at) > here) {
            let parts = pieces(corners, 2);
            let around = parts.iter().map(|&part| middle(part)).chain(corners).map(size);
            let (least, largest) = around.fold((here, here), |ends, one| (ends.0.min(one), ends.1.max(one)));
            if largest > UNEVEN * least {
                open.extend(parts.into_iter().map(|part| (part, depth + 1)));
                continue;
            }
        }
        even.push((corners, here));
    }
    even
}

/// After so many tasks, the count is looked at. It ends where it is this much above the limit, since nobody needs to know by how much.
const TURN: usize = 64;
const ENOUGH: f64 = 2.0;

/// About how many elements all solids take that aren't swept, or more than the limit
pub fn estimate(geometry: &dyn Geometry, wishes: &Wishes, samples: &[Sample], sizes: &dyn Sizes) -> f64 {
    let samples: Vec<(&Sample, f64)> = samples.iter().filter(|sample| !sample.is_swept).filter_map(|sample| Some((sample, sample.behind?.far))).collect();
    let behind = |&(sample, far): &(&Sample, f64)| {
        // The triangle lies a little inside or outside of the true surface.
        let onto = sub(sample.at, middle(sample.corners));
        even_parts(sample.corners, onto, sizes).into_iter().map(|(corners, _)| {
            column(sample, corners.map(|corner| add(corner, onto)), far, sizes, ENOUGH * wishes.limit)
        }).collect::<Vec<[f64; 2]>>()
    };
    let topology = geometry.topology();
    let solids = topology.bodies.ids().filter(|body| topology.bodies[*body].kind == BodyKind::Solid && !wishes.swept.contains(body));
    let volume: f64 = solids.map(|body| geometry.volume(body).value).sum();
    // No size is larger than the general one. Where even that one asks for too many, the columns would have more steps than anyone waits for.
    let cubes = volume / wishes.size.powi(3);
    if PER_LAYER / LAYER * cubes > ENOUGH * wishes.limit {
        return PER_CUBE * cubes;
    }
    let tasks: Vec<&[(&Sample, f64)]> = samples.chunks(TASK).collect();
    let (mut count, mut total) = (0.0, 0.0);
    for turn in tasks.chunks(TURN) {
        let columns = crew::map(turn.len(), &|task| turn[task].iter().flat_map(behind).collect::<Vec<[f64; 2]>>());
        // Added in one order, since rounding depends on it
        for [more, volume] in columns.into_iter().flatten() {
            count += more;
            total += volume;
        }
        if count > ENOUGH * wishes.limit {
            return count;
        }
    }
    if total > 0.0 { count * volume / total } else { 0.0 }
}

fn middle([a, b, c]: [Vector; 3]) -> Vector {
    scale(add(add(a, b), c), 1.0 / 3.0)
}

impl Sample {
    /// How far an element of this size reaches into the material before it comes to the other side, as a part of its size
    pub fn room(&self, size: f64) -> f64 {
        self.behind.map_or(1.0, |behind| (behind.far / size).min(1.0))
    }
}

/// How many elements there are behind a part of the surface, half of the way to the other side, and their volume. The other half belongs to
/// the side across. It stops where there are more than `enough`.
fn column(sample: &Sample, corners: [Vector; 3], thickness: f64, sizes: &dyn Sizes, enough: f64) -> [f64; 2] {
    let area = |[a, b, c]: [Vector; 3]| length(cross(sub(b, a), sub(c, a))) / 2.0;
    let at = middle(corners);
    let (mut count, mut total) = (0.0, 0.0);
    let end = thickness / 2.0;
    let mut depth = 0.0;
    while depth < end {
        let here = sizes.at(add(at, scale(sample.way, depth)));
        let step = here.min(end - depth);
        let inside = depth + step / 2.0;
        let narrowed = (1.0 - inside * sample.bends[0]) * (1.0 - inside * sample.bends[1]);
        if !(narrowed > 0.0 && step > 0.0) {
            break;
        }
        // The way may lead through a narrow place that has nothing to do with the sizes beside it.
        let shift = scale(sample.way, inside);
        for (part, size) in even_parts(corners, shift, sizes) {
            let is_layer = thickness < LAYER * size;
            let is_flat = sample.bends == [0.0; 2];
            let has_rows = sample.is_in_rows && sample.behind.is_some_and(|behind| behind.is_wall) && (thickness < ROWS * size || is_flat);
            let [per_cube, per_layer] = match (sample.is_in_rows, has_rows) {
                (true, true) => IN_ROWS[usize::from(!is_flat)],
                (true, false) => BESIDE_ROWS,
                _ => [PER_CUBE, PER_LAYER],
            };
            count += area(part) * step * narrowed * if is_layer { per_layer / thickness } else { per_cube / size } / (size * size);
        }
        total += area(corners) * step * narrowed;
        depth += step;
        // The rest is less than rounding.
        if end - depth < 1e-9 * end || count > enough {
            break;
        }
    }
    [count, total]
}
