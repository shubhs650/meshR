//! How thick the material is behind each part of the surface

use arena::Id;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, BodyKind, Face, Geometry};
use size_field::{Sizes, Source};
use skin::Skin;

use crate::rays::Rays;
use crate::{Rules, Thinnest, Wishes, chord};

/// A triangle of the rough skin, seen from one of its bodies
pub struct Sample {
    face: Id<Face>,
    /// On the true surface
    at: Vector,
    /// How far around it stands for others
    radius: f64,
    /// Into the material
    way: Vector,
    area: f64,
    /// How much the surface bends, positive if it narrows into the material
    bends: [f64; 2],
    behind: Option<Behind>,
}

/// The other side of the body
#[derive(Clone, Copy)]
struct Behind {
    /// How far away it is
    far: f64,
    /// Its larger curvature
    bend: f64,
    /// Whether it lies across like the other side of a wall, and not like the next face at a corner
    is_wall: bool,
}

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
    rays: Rays,
    hits: Vec<(f64, u32)>,
}

impl Search<'_> {
    /// What is behind a point of a body's face
    fn behind(&mut self, body: Id<Body>, at: Vector, way: Vector, longest: f64) -> Option<Behind> {
        self.rays.hits(at, way, 0.5 * longest, &mut self.hits);
        self.hits
            .iter()
            .map(|&(far, triangle)| (far, self.skin.triangles[triangle as usize].face))
            .filter(|&(_, other)| self.sides[other.index()].contains(&Some(body)))
            .take(TRIES)
            .filter_map(|(far, other)| {
                let (far, uv) = meet(self.geometry, other, at, way, far)?;
                let there = self.geometry.on_face(other, uv);
                // The ray leaves the body there. From its own triangle, it comes back to the start.
                let is_front = self.sides[other.index()][0] == Some(body);
                let outwards = if is_front { there.normal } else { scale(there.normal, -1.0) };
                let bend = there.bends().map_or(0.0, |[a, b]| a.abs().max(b.abs()));
                let along = dot(outwards, way);
                if far > 1e-9 * longest && along > 0.0 { Some(Behind { far, bend, is_wall: along > ACROSS }) } else { None }
            })
            .min_by(|a, b| a.far.total_cmp(&b.far))
    }
}

/// A triangle that is larger than its size by this gets more samples, which may see different walls.
const STEP: f64 = 1.5;

/// The most samples in one triangle are this squared, or more where a face has a size of its own.
const MOST: f64 = 4.0;
const MOST_OWN: f64 = 200.0;

pub fn samples(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules, skin: &Skin) -> Vec<Sample> {
    let topology = geometry.topology();
    let solid = |body: &Id<Body>| topology.bodies[*body].kind == BodyKind::Solid;
    let sides = topology.faces.ids().map(|face| topology.sides(face).map(|body| body.filter(solid))).collect();
    let corners: Vec<[Vector; 3]> = skin.triangles.iter().map(|triangle| triangle.nodes.map(|node| skin.position(node))).collect();
    let mut search = Search { geometry, skin, sides, rays: Rays::new(corners.clone()), hits: Vec::new() };
    let mut samples = Vec::new();
    for (triangle, &[a, b, c]) in skin.triangles.iter().zip(&corners) {
        let face = triangle.face;
        let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
        let area = length(cross(sub(b, a), sub(c, a))) / 2.0;
        for side in 0..2 {
            let Some(body) = search.sides[face.index()][side] else { continue };
            let inwards = if side == 0 { -1.0 } else { 1.0 };
            let mut sample = |middle: Vector, part: f64| {
                let on = geometry.on_face(face, geometry.project_to_face(face, middle).uv);
                let way = scale(on.normal, inwards);
                let behind = search.behind(body, on.point, way, longest);
                let bends = on.bends().unwrap_or([0.0; 2]).map(|bend| inwards * bend);
                Sample { face, at: on.point, radius: longest / 3.0f64.sqrt() * part, way, area: area * part * part, bends, behind }
            };
            let first = sample(scale(add(add(a, b), c), 1.0 / 3.0), 1.0);
            // One sample is enough for a triangle that is no larger than the sizes that it finds.
            let (size, most) = rules.faces[face.index()].map_or((first.limit(wishes), MOST), |own| (own, MOST_OWN));
            let count = (longest / (STEP * size)).ceil().min(most) as usize;
            if count <= 1 {
                samples.push(first);
                continue;
            }
            // The triangle is cut into count^2 equal ones. Each is a corner of its row or lies upside down between two.
            let n = count as f64;
            for i in 0..count {
                for j in 0..count - i {
                    for (is_there, offset) in [(true, 1.0 / 3.0), (i + j + 1 < count, 2.0 / 3.0)] {
                        if is_there {
                            let (u, v) = ((i as f64 + offset) / n, (j as f64 + offset) / n);
                            let at = add(a, add(scale(sub(b, a), u), scale(sub(c, a), v)));
                            samples.push(sample(at, 1.0 / n));
                        }
                    }
                }
            }
        }
    }
    samples
}

impl Sample {
    /// The size that the wall allows
    fn limit(&self, wishes: &Wishes) -> f64 {
        let Some(Behind { far: thickness, bend, is_wall: true }) = self.behind else { return f64::INFINITY };
        let bend = bend.max(self.bends[0].abs()).max(self.bends[1].abs());
        let layer = if wishes.through > 0.0 { thickness / wishes.through } else { f64::INFINITY };
        layer.min(chord(thickness, bend)).max(wishes.smallest)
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
        if let Some(Behind { far: thickness, is_wall: true, .. }) = sample.behind {
            if thinnest.is_none_or(|least| thickness < least.thickness) {
                thinnest = Some(Thinnest { thickness, face: sample.face, at: sample.at });
            }
            if rules.faces[sample.face.index()].is_none() {
                size = size.min(sample.limit(wishes).max(rules.floors[sample.face.index()]));
            }
        }
        sources.push(Source { point: sample.at, radius: sample.radius, size });
    }
    thinnest
}

/// How many tetrahedra with edges of h there are in a volume of h^3, and in a wall of one layer over an area of h^2
const PER_CUBE: f64 = 9.5;
const PER_LAYER: f64 = 6.9;

/// About how many tetrahedra all solids take
pub fn estimate(geometry: &dyn Geometry, samples: &[Sample], sizes: &dyn Sizes) -> f64 {
    let (mut count, mut total) = (0.0, 0.0);
    for sample in samples {
        // Half of the way is this side's, and the other half belongs to the side across.
        let Some(Behind { far: thickness, .. }) = sample.behind else { continue };
        let end = thickness / 2.0;
        let mut depth = 0.0;
        while depth < end {
            let here = sizes.at(add(sample.at, scale(sample.way, depth)));
            let step = here.min(end - depth);
            let middle = depth + step / 2.0;
            let narrowed = (1.0 - middle * sample.bends[0]) * (1.0 - middle * sample.bends[1]);
            if !(narrowed > 0.0 && step > 0.0) {
                break;
            }
            let size = sizes.at(add(sample.at, scale(sample.way, middle)));
            let part = sample.area * step * narrowed;
            total += part;
            let is_layer = thickness < 1.5 * size;
            count += part * if is_layer { PER_LAYER / thickness } else { PER_CUBE / size } / (size * size);
            depth += step;
            // The rest is less than rounding.
            if end - depth < 1e-9 * end {
                break;
            }
        }
    }
    let topology = geometry.topology();
    let solids = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid);
    let volume: f64 = solids.map(|body| geometry.volume(body).value).sum();
    if total > 0.0 { count * volume / total } else { 0.0 }
}
