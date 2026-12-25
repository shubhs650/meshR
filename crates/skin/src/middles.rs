//! The true shape between the nodes, and what the flat triangles make of volumes and areas

use std::collections::HashMap;

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub, unit};
use geom_api::{BodyKind, Edge, Face, Geometry};
use mesh_core::{Entity, Measure};

use crate::Skin;

/// The middle of each side of the triangles, on the true curve or surface, or somewhat beside it
#[derive(Clone)]
pub struct Middles {
    places: HashMap<[u32; 2], Vector>,
    /// How far an edge is from the parabola through the ends and the middle of a side on it
    strays: HashMap<[u32; 2], f64>,
}

impl Middles {
    /// None for two nodes that no side of a triangle has
    pub fn find(&self, a: u32, b: u32) -> Option<Vector> {
        self.places.get(&[a.min(b), a.max(b)]).copied()
    }

    /// The side has to be one of a triangle.
    pub fn get(&self, a: u32, b: u32) -> Vector {
        self.places[&[a.min(b), a.max(b)]]
    }

    /// Moves the middle of a side.
    pub fn set(&mut self, a: u32, b: u32, place: Vector) {
        self.places.insert([a.min(b), a.max(b)], place);
    }

    /// For a side on an edge. Nothing is known of the others.
    pub(crate) fn stray(&self, a: u32, b: u32) -> f64 {
        self.strays.get(&[a.min(b), a.max(b)]).copied().unwrap_or(0.0)
    }
}

/// How far a curve is from the parabola through two of its points and the one halfway, seen in the middle of both halves
fn stray(geometry: &dyn Geometry, edge: Id<Edge>, [low, high]: [f64; 2], middle: f64, [a, b]: [Vector; 2]) -> f64 {
    let chord = sub(b, a);
    let bulge = sub(geometry.on_edge(edge, middle).point, between(a, b, 0.5));
    let off = |t: f64| {
        let point = geometry.on_edge(edge, t).point;
        let part = dot(sub(point, a), chord) / dot(chord, chord);
        distance(point, add(between(a, b, part), scale(bulge, 4.0 * part * (1.0 - part))))
    };
    let off = off((low + middle) / 2.0).max(off((middle + high) / 2.0));
    if off.is_finite() { off } else { 0.0 }
}

/// How far the volume or area that three middles add may be from the truth, as a part of it: this, then times the square of the
/// angle by which a side turns, and times its fourth power. `docs/algorithms/measures.md` has the figures behind these.
pub(crate) const DOUBT: [f64; 3] = [0.01, 0.1, 0.05];

/// What rounding may change, as a part of the whole
pub(crate) const ROUNDING: f64 = 1e-9;

/// What lies between triangles and the true surface
#[derive(Clone, Copy, Default)]
pub(crate) struct Missing {
    /// Positive in front of the face
    pub volume: f64,
    pub area: f64,
    /// By how much each may be wrong
    pub volume_doubt: f64,
    pub area_doubt: f64,
}

/// Six times the volume of a tetrahedron, for corners relative to the first
fn six(b: Vector, c: Vector, d: Vector) -> f64 {
    dot(cross(b, c), d)
}

/// The centre of the curved triangle through the middles
pub(crate) fn centre(corners: [Vector; 3], middles: [Vector; 3]) -> Vector {
    let sum = |all: [Vector; 3]| add(add(all[0], all[1]), all[2]);
    add(scale(sum(middles), 4.0 / 9.0), scale(sum(corners), -1.0 / 9.0))
}

/// How sure the extrapolation is, by the side that turns most. Each side has its ends and its middle.
pub(crate) fn doubt(sides: impl Iterator<Item = (Vector, Vector, Vector)>) -> f64 {
    let turn = sides.map(|(from, to, middle)| 8.0 * distance(middle, between(from, to, 0.5)) / distance(from, to)).fold(0.0, f64::max);
    DOUBT[0] + DOUBT[1] * turn.powi(2) + DOUBT[2] * turn.powi(4)
}

/// `off` is how far the centre is from the true surface.
fn missing([a, b, c]: [Vector; 3], [ab, bc, ca]: [Vector; 3], off: f64) -> Missing {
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
    let doubt = doubt([(a, b, ab), (b, c, bc), (c, a, ca)].into_iter());
    // Halving a side leaves a quarter of what was missing.
    let (volume, area) = (4.0 / 3.0 * volume, 4.0 / 3.0 * area);
    // Where the surface inside isn't what the sides promise, as beside the tip of a cone. The bubble that has height 1 in the centre
    // and is 0 at the sides holds 0.45 times the triangle's area.
    let bulge = length(sub(centre([a, b, c], [ab, bc, ca]), scale(add(add(a, b), c), 1.0 / 3.0)));
    let part = if bulge > 0.0 { off / bulge } else { 0.0 };
    Missing {
        volume,
        area,
        volume_doubt: doubt * volume.abs() + 0.5 * off * length(whole) / 2.0,
        area_doubt: (doubt + part * (2.0 + part)) * area.abs(),
    }
}

impl Skin {
    pub fn middles(&self, geometry: &dyn Geometry) -> Result<Middles, Fault> {
        let mut middles = HashMap::new();
        let mut strays = HashMap::new();
        for &segment in &self.segments {
            let [a, b] = segment.nodes;
            let range = self.ends(geometry, segment)?;
            let places = [self.position(a), self.position(b)];
            let t = halfway(geometry, segment.edge, range, places);
            middles.insert([a.min(b), a.max(b)], geometry.on_edge(segment.edge, t).point);
            strays.insert([a.min(b), a.max(b)], stray(geometry, segment.edge, range, t, places));
        }
        self.follow_strips(geometry, &mut middles);
        let mut add = |nodes: &[u32], face: Id<Face>| {
            for k in 0..nodes.len() {
                let (a, b) = (nodes[k], nodes[(k + 1) % nodes.len()]);
                let on_face = || geometry.project_to_face(face, self.middle(a, b)).point;
                middles.entry([a.min(b), a.max(b)]).or_insert_with(on_face);
            }
        };
        self.triangles.iter().for_each(|triangle| add(&triangle.nodes, triangle.face));
        self.quads.iter().for_each(|quad| add(&quad.nodes, quad.face));
        Ok(Middles { places: middles, strays })
    }

    /// Puts the middles of sides inside of faces where the ends of their strip of quadrilaterals ask for them. A side with a curved edge a layer
    /// away has to bend like that edge, or the layer folds where it is thinner than the edge's arch is high.
    fn follow_strips(&self, geometry: &dyn Geometry, middles: &mut HashMap<[u32; 2], Vector>) {
        let key = |[a, b]: [u32; 2]| [a.min(b), a.max(b)];
        let mut beside: HashMap<[u32; 2], [Option<(usize, usize)>; 2]> = HashMap::new();
        for (number, quad) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let side = [quad.nodes[k], quad.nodes[(k + 1) % 4]];
                let places = beside.entry(key(side)).or_insert([None; 2]);
                places[places[0].is_some() as usize] = Some((number, k));
            }
        }
        let is_end = |side: [u32; 2], middles: &HashMap<[u32; 2], Vector>| middles.contains_key(&key(side));
        for (number, quad) in self.quads.iter().enumerate() {
            for k in 0..4 {
                let first = [quad.nodes[k], quad.nodes[(k + 1) % 4]];
                let next = [quad.nodes[(k + 3) % 4], quad.nodes[(k + 2) % 4]];
                if !is_end(first, middles) || is_end(next, middles) {
                    continue;
                }
                // All sides across the strip, each in the direction of the first one
                let mut sides = vec![first, next];
                let (mut at, mut from) = (number, (k + 2) % 4);
                loop {
                    let last = sides[sides.len() - 1];
                    let beyond = beside[&key(last)].into_iter().flatten().find(|&place| place != (at, from));
                    let Some((quad, k)) = beyond.filter(|_| !is_end(last, middles)) else { break };
                    let nodes = self.quads[quad].nodes;
                    let ends = [nodes[(k + 3) % 4], nodes[(k + 2) % 4]];
                    sides.push(if nodes[k] == last[0] { ends } else { [ends[1], ends[0]] });
                    (at, from) = (quad, (k + 2) % 4);
                }
                self.bend(geometry, quad.face, &sides, middles);
            }
        }
    }

    /// Sets the middles between the first and the last side of a strip. How far these are off the place over their straight middle, as parts of their
    /// lengths, goes over from the one to the other.
    fn bend(&self, geometry: &dyn Geometry, face: Id<Face>, sides: &[[u32; 2]], middles: &mut HashMap<[u32; 2], Vector>) {
        let count = sides.len();
        let places: Vec<[Vector; 2]> = sides.iter().map(|side| side.map(|node| self.position(node))).collect();
        let straight: Vec<Vector> = places.iter().map(|&[a, b]| between(a, b, 0.5)).collect();
        let mut ways = vec![0.0];
        for pair in straight.windows(2) {
            ways.push(ways[ways.len() - 1] + distance(pair[0], pair[1]));
        }
        // Along the side and across it on the face, both as long as the side
        let axes = |k: usize| {
            let along = sub(places[k][1], places[k][0]);
            let (low, high) = (k.saturating_sub(1), (k + 1).min(count - 1));
            let normal = unit(cross(along, sub(straight[high], straight[low])))?;
            Some([along, cross(normal, along)])
        };
        let off = |k: usize| {
            let [a, b] = sides[k];
            let (Some(axes), Some(&truth)) = (axes(k), middles.get(&[a.min(b), a.max(b)])) else { return [0.0; 2] };
            let off = sub(truth, geometry.project_to_face(face, straight[k]).point);
            axes.map(|axis| dot(off, axis) / dot(axis, axis))
        };
        let [first, last] = [off(0), off(count - 1)];
        for k in 1..count - 1 {
            let part = ways[k] / ways[count - 1];
            let Some([along, across]) = axes(k) else { continue };
            let [a, b] = [0, 1].map(|k| first[k] + (last[k] - first[k]) * part);
            let place = add(straight[k], add(scale(along, a), scale(across, b)));
            let [a, b] = sides[k];
            middles.insert([a.min(b), a.max(b)], geometry.project_to_face(face, place).point);
        }
    }

    /// What the geometry says of volumes and areas, and how much those of the mesh should differ from it. `middles` are the true ones,
    /// and `nodes` those of curved triangles, or None for flat ones. Curved triangles through the true middles should not differ, and are
    /// as sure as the extrapolation, which does the same.
    pub fn measures(&self, geometry: &dyn Geometry, middles: &Middles, nodes: Option<&Middles>) -> Vec<Measure> {
        let topology = geometry.topology();
        let mut faces = vec![Missing::default(); topology.faces.len()];
        for triangle in &self.triangles {
            let [a, b, c] = triangle.nodes;
            let corners = triangle.nodes.map(|node| self.position(node));
            let sides = [middles.get(a, b), middles.get(b, c), middles.get(c, a)];
            let off = geometry.project_to_face(triangle.face, centre(corners, sides)).distance;
            let mut more = missing(corners, sides, off);
            // An edge that isn't as its sides promise. The face ends there, and a curved one goes on with it.
            for (from, to) in [(a, b), (b, c), (c, a)] {
                let stray = middles.stray(from, to);
                more.area_doubt += stray * distance(self.position(from), self.position(to));
                more.volume_doubt += 0.5 * stray * length(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]))) / 2.0;
            }
            let own = nodes.map_or([None; 3], |nodes| [nodes.find(a, b), nodes.find(b, c), nodes.find(c, a)]);
            let has = match own {
                [Some(ab), Some(bc), Some(ca)] if [ab, bc, ca] == sides => [more.volume, more.area],
                [Some(ab), Some(bc), Some(ca)] => {
                    let has = missing(corners, [ab, bc, ca], 0.0);
                    [has.volume, has.area]
                }
                _ => [0.0; 2],
            };
            let sum = &mut faces[triangle.face.index()];
            sum.volume += more.volume - has[0];
            sum.area += more.area - has[1];
            sum.volume_doubt += more.volume_doubt;
            sum.area_doubt += more.area_doubt;
        }
        for quad in &self.quads {
            let more = self.missing_of_quad(geometry, quad, middles, nodes);
            let sum = &mut faces[quad.face.index()];
            sum.volume += more.volume;
            sum.area += more.area;
            sum.volume_doubt += more.volume_doubt;
            sum.area_doubt += more.area_doubt;
        }
        let sides = topology.all_sides();
        let mut measures = Vec::new();
        for body in topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid) {
            let volume = geometry.volume(body);
            let (mut difference, mut allowance) = (0.0, ROUNDING * volume.value + volume.error);
            for face in topology.faces.ids() {
                let [behind, before] = sides[face.index()].map(|side| side == Some(body));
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

/// Where the curve is as far from one end as from the other
pub(crate) fn halfway(geometry: &dyn Geometry, edge: Id<Edge>, [mut low, mut high]: [f64; 2], [a, b]: [Vector; 2]) -> f64 {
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
    (low + high) / 2.0
}
