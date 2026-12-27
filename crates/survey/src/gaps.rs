//! Sources along edges: how short they are, and how close others of the same face are

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, cross, distance, dot, sub, unit};
use geom_api::{CurvePoint, Edge, Face, Geometry};
use mesh_line::cut;
use size_field::{Sizes, Source};

use crate::{Rules, Wishes, bend_of_curve, chord};

/// The cosine of how far from straight ahead another edge may be: 45 degrees
const AHEAD: f64 = 0.707_106_781_186_547_5;

/// How often a segment is halved at most to follow a gap. That allows for one that is 10,000 times narrower than the segment is long.
const DEEP: u32 = 14;

struct Rough<'a>(&'a Rules<'a>);

impl Sizes for Rough<'_> {
    fn at(&self, _: Vector) -> f64 {
        self.0.size
    }
    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.0.on_edge(edge, at)
    }
}

/// The rough course of an edge
struct Course {
    /// The ends of its segments
    cuts: Vec<f64>,
    /// Their middles
    middles: Vec<CurvePoint>,
    low: Vector,
    high: Vector,
}

/// A place where elements have to be small
pub struct Narrow {
    pub edge: Id<Edge>,
    pub source: Source,
    /// The size that keeps chords apart, which is enough for a rough skin
    pub rough: f64,
    /// How much of the edge this stands for, if that is all of what it says
    pub long: f64,
    /// How far the edge across is, if that is the reason
    pub width: f64,
    /// Whether only the rough skin has to know
    pub is_layered: bool,
}

/// The rules here are those of the rough skin.
pub fn find(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules) -> Result<Vec<Narrow>, Fault> {
    let topology = geometry.topology();
    let edges: Vec<Id<Edge>> = topology.edges.ids().collect();
    let along = crew::try_map(edges.len(), &|number| {
        let edge = edges[number];
        let mut sources = Vec::new();
        let cuts = cut(geometry, &Rough(rules), edge)?;
        let middles: Vec<CurvePoint> = cuts.windows(2).map(|pair| geometry.on_edge(edge, (pair[0] + pair[1]) / 2.0)).collect();
        let nodes: Vec<Vector> = cuts.iter().map(|&t| geometry.on_edge(edge, t).point).collect();
        let length = geometry.length(edge).value;
        if length < rules.size {
            let ends = [nodes[0], nodes[nodes.len() - 1], geometry.on_edge(edge, (cuts[0] + cuts[cuts.len() - 1]) / 2.0).point];
            // A closed edge has at least three segments.
            let size = if topology.edges[edge].ends.is_none() { length / 3.0 } else { length };
            let size = size.max(rules.smallest);
            let is_layered = wishes.layered.1.contains(&edge);
            sources.extend(ends.map(|point| Narrow { edge, source: Source { point, radius: 0.0, size }, rough: size, long: 0.0, width: f64::INFINITY, is_layered }));
        }
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for at in nodes.iter().copied().chain(middles.iter().map(|at| at.point)) {
            for k in 0..3 {
                low[k] = low[k].min(at[k]);
                high[k] = high[k].max(at[k]);
            }
        }
        Ok((sources, Course { cuts, middles, low, high }))
    })?;
    let (sources, courses): (Vec<Vec<Narrow>>, Vec<Course>) = along.into_iter().unzip();
    let mut sources: Vec<Narrow> = sources.into_iter().flatten().collect();
    let faces: Vec<Id<Face>> = topology.faces.ids().collect();
    sources.extend(crew::map(faces.len(), &|number| between_edges(geometry, wishes, rules, faces[number], &courses)).into_iter().flatten());
    Ok(sources)
}

/// Sources in the gaps between the edges of a face
fn between_edges(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules, face: Id<Face>, courses: &[Course]) -> Vec<Narrow> {
    let topology = geometry.topology();
    let mut sources = Vec::new();
    let is_layered = wishes.layered.0.contains(&face);
    let uses: Vec<_> = topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter()).collect();
    // The direction into the face, at a point of one of its edges
    let inwards = |at: &CurvePoint, is_forward: bool| {
        let normal = geometry.on_face(face, geometry.project_to_face(face, at.point).uv).normal;
        let way = unit(cross(normal, at.first))?;
        Some(if is_forward { way } else { way.map(|x| -x) })
    };
    for one in &uses {
        let ends = topology.edges[one.edge].ends;
        let gap = |at: &CurvePoint| {
            let way = inwards(at, one.is_forward)?;
            let mut least = f64::INFINITY;
            // How near each other edge can be at least. The nearest ones come first, since most of the rest needn't be looked at then.
            let mut order: Vec<(f64, usize)> = uses.iter().enumerate().filter_map(|(number, other)| {
                let course = &courses[other.edge.index()];
                let is_next = ends.is_some_and(|ends| {
                    topology.edges[other.edge].ends.is_some_and(|others| ends.iter().any(|end| others.contains(end)))
                });
                let away = |k: usize| (course.low[k] - at.point[k]).max(at.point[k] - course.high[k]).max(0.0);
                // The box holds the rough course, and the true one leaves that by less than a tenth.
                let nearest = away(0).max(away(1)).max(away(2)) - 0.1 * distance(course.low, course.high);
                // No gap that is wider than the largest size matters.
                (!(is_next && one.edge != other.edge) && nearest <= rules.size * wishes.across.max(1.0)).then_some((nearest, number))
            }).collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (nearest, number) in order {
                if nearest > least {
                    break;
                }
                let other = uses[number];
                let mut look = |to: &CurvePoint| {
                    let far = distance(at.point, to.point);
                    if far < least && is_ahead(at.point, way, to.point) && inwards(to, other.is_forward).is_some_and(|back| is_ahead(to.point, back, at.point)) {
                        least = far;
                    }
                };
                if one.edge == other.edge {
                    courses[other.edge.index()].middles.iter().for_each(look);
                } else {
                    look(&geometry.on_edge(other.edge, geometry.project_to_edge(other.edge, at.point).t));
                }
            }
            if least.is_finite() { Some(least) } else { None }
        };
        // Along a gap that is narrower than a segment is long, other parts may see something else.
        let mut open: Vec<(f64, f64, u32)> = courses[one.edge.index()].cuts.windows(2).map(|pair| (pair[0], pair[1], 0)).collect();
        while let Some((low, high, depth)) = open.pop() {
            let middle = (low + high) / 2.0;
            let at = geometry.on_edge(one.edge, middle);
            let Some(width) = gap(&at) else { continue };
            let limit = if wishes.across > 0.0 && !is_layered { width / wishes.across } else { f64::INFINITY };
            let rough = chord(width, bend_of_curve(&at));
            let size = limit.max(rules.smallest).min(rough);
            let long = distance(geometry.on_edge(one.edge, low).point, geometry.on_edge(one.edge, high).point);
            let is_halved = long > 1.5 * size && depth < DEEP;
            // The halves cover their own parts of the gap. It may be narrowest right here between them, so this place keeps its size.
            let radius = if is_halved { size.min(long) / 2.0 } else { long / 2.0 };
            sources.push(Narrow { edge: one.edge, source: Source { point: at.point, radius, size }, rough, long: if is_halved { 0.0 } else { long }, width, is_layered });
            if is_halved {
                open.push((low, middle, depth + 1));
                open.push((middle, high, depth + 1));
            }
        }
    }
    sources
}

/// Whether a point is about straight ahead of another one
fn is_ahead(from: Vector, way: Vector, to: Vector) -> bool {
    let step = sub(to, from);
    let far = dot(step, step).sqrt();
    far > 0.0 && dot(step, way) > AHEAD * far
}
