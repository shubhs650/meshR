//! The true shape between the nodes, and what the flat triangles make of volumes and areas

use std::collections::HashMap;

use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use geom_api::{BodyKind, Geometry};
use mesh_core::{Entity, Measure};

use crate::Skin;

/// The middle of each side of the triangles, on the true curve or surface
pub struct Middles(HashMap<[u32; 2], Vector>);

impl Middles {
    /// The side has to be one of a triangle.
    pub fn get(&self, a: u32, b: u32) -> Vector {
        self.0[&[a.min(b), a.max(b)]]
    }
}

/// How far the volume or area that three middles add may be from the truth, as a part of it: this, then times the square of the
/// angle by which a side turns, and times its fourth power. `docs/algorithms/measures.md` has the figures behind these.
const DOUBT: [f64; 3] = [0.01, 0.1, 0.05];

/// What rounding may change, as a part of the whole
const ROUNDING: f64 = 1e-9;

/// What lies between triangles and the true surface
#[derive(Clone, Copy, Default)]
struct Missing {
    /// Positive in front of the face
    volume: f64,
    area: f64,
    /// By how much each may be wrong
    volume_doubt: f64,
    area_doubt: f64,
}

/// Six times the volume of a tetrahedron, for corners relative to the first
fn six(b: Vector, c: Vector, d: Vector) -> f64 {
    dot(cross(b, c), d)
}

fn missing([a, b, c]: [Vector; 3], [ab, bc, ca]: [Vector; 3]) -> Missing {
    let whole = cross(sub(b, a), sub(c, a));
    // Beside a curved edge, a part of a flat triangle may lie turned over, and then it takes away.
    let doubled = |p: Vector, q: Vector, r: Vector| {
        let normal = cross(sub(q, p), sub(r, p));
        if dot(normal, whole) < 0.0 { -length(normal) } else { length(normal) }
    };
    // Between the triangle, the four that the middles make, and a flap at each side
    let [b0, c0, ab0, bc0, ca0] = [b, c, ab, bc, ca].map(|at| sub(at, a));
    let volume = (six(ab0, b0, bc0) + six(ca0, bc0, c0) + six(ab0, bc0, ca0) - six(b0, bc0, c0)) / 6.0;
    let area = (doubled(a, ab, ca) + doubled(ab, b, bc) + doubled(ca, bc, c) + doubled(ab, bc, ca) - length(whole)) / 2.0;
    let turn = [(a, b, ab), (b, c, bc), (c, a, ca)]
        .map(|(from, to, middle)| 8.0 * distance(middle, between(from, to, 0.5)) / distance(from, to))
        .into_iter()
        .fold(0.0, f64::max);
    let doubt = DOUBT[0] + DOUBT[1] * turn.powi(2) + DOUBT[2] * turn.powi(4);
    // Halving a side leaves a quarter of what was missing.
    let (volume, area) = (4.0 / 3.0 * volume, 4.0 / 3.0 * area);
    Missing { volume, area, volume_doubt: doubt * volume.abs(), area_doubt: doubt * area.abs() }
}

impl Skin {
    pub fn middles(&self, geometry: &dyn Geometry) -> Result<Middles, Fault> {
        let mut middles = HashMap::new();
        for &segment in &self.segments {
            let [a, b] = segment.nodes;
            let range = self.ends(geometry, segment)?;
            middles.insert([a.min(b), a.max(b)], halfway(geometry, segment.edge, range, [self.position(a), self.position(b)]));
        }
        for triangle in &self.triangles {
            let [a, b, c] = triangle.nodes;
            for [a, b] in [[a, b], [b, c], [c, a]] {
                let on_face = || geometry.project_to_face(triangle.face, self.middle(a, b)).point;
                middles.entry([a.min(b), a.max(b)]).or_insert_with(on_face);
            }
        }
        Ok(Middles(middles))
    }

    /// What the geometry says of volumes and areas, and how much those of the flat triangles should differ from it
    pub fn measures(&self, geometry: &dyn Geometry, middles: &Middles) -> Vec<Measure> {
        let topology = geometry.topology();
        let mut faces = vec![Missing::default(); topology.faces.len()];
        for triangle in &self.triangles {
            let [a, b, c] = triangle.nodes;
            let more = missing(triangle.nodes.map(|node| self.position(node)), [middles.get(a, b), middles.get(b, c), middles.get(c, a)]);
            let sum = &mut faces[triangle.face.index()];
            sum.volume += more.volume;
            sum.area += more.area;
            sum.volume_doubt += more.volume_doubt;
            sum.area_doubt += more.area_doubt;
        }
        let mut measures = Vec::new();
        for body in topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid) {
            let volume = geometry.volume(body);
            let (mut difference, mut allowance) = (0.0, ROUNDING * volume.value + volume.error);
            for face in topology.faces.ids() {
                let [behind, before] = topology.sides(face).map(|side| side == Some(body));
                // A body that has a face on both sides gains on one what it loses on the other.
                if behind != before {
                    difference += if behind { -faces[face.index()].volume } else { faces[face.index()].volume };
                    allowance += faces[face.index()].volume_doubt + self.snapped * geometry.area(face).value;
                }
            }
            measures.push(Measure { entity: Entity::Body(body.number()), value: volume.value, difference, allowance });
        }
        for face in topology.faces.ids() {
            let (area, missing) = (geometry.area(face), faces[face.index()]);
            // Rounding moves a boundary by the same distance, and makes flat faces a little rough.
            let around: f64 =
                topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter()).map(|step| geometry.length(step.edge).value).sum();
            let allowance = ROUNDING * area.value + area.error + missing.area_doubt + self.snapped * around;
            measures.push(Measure { entity: Entity::Face(face.number()), value: area.value, difference: -missing.area, allowance });
        }
        measures
    }
}

/// The point of the curve that is as far from one end as from the other
fn halfway(geometry: &dyn Geometry, edge: arena::Id<geom_api::Edge>, [mut low, mut high]: [f64; 2], [a, b]: [Vector; 2]) -> Vector {
    let at = |t: f64| geometry.on_edge(edge, t).point;
    // The curve starts nearer to `a` and ends nearer to `b`.
    for _ in 0..60 {
        let middle = (low + high) / 2.0;
        if middle <= low || middle >= high {
            break;
        }
        let point = at(middle);
        if distance(point, a) < distance(point, b) { low = middle } else { high = middle }
    }
    at((low + high) / 2.0)
}
