//! A part of a surface within loops, by the true curves of its edges. A trace has straight steps between places on them, and next to a large
//! circle those are further away from it than a thin wall is thick.

use geom_api::OnCurve;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_model::{Draft, Trace};
use geom_shape::{Path, Surface};

/// In how many parts places cut an edge
const PLACES: usize = 8;

/// An edge of a loop
pub struct Rim<'a> {
    /// Its number in the draft
    edge: usize,
    path: &'a Path,
    is_forward: bool,
    /// Close enough to draw it with straight lines
    points: Vec<Vector>,
    /// A box that holds it
    around: [Vector; 2],
}

/// How far a box is from a point
fn to_box(point: Vector, [low, high]: &[Vector; 2]) -> f64 {
    let away = [0, 1, 2].map(|k| (low[k] - point[k]).max(point[k] - high[k]).max(0.0));
    dot(away, away).sqrt()
}

impl Rim<'_> {
    /// How near it can be to a point, and the least distance from which its straight steps say on which side of it a point is
    fn least(&self, point: Vector) -> [f64; 2] {
        // Between two points it turns by up to a sixteenth of a turn, so it is less than a tenth of the way between them away from the straight step.
        self.points.windows(2).fold([f64::INFINITY, 0.0], |[least, off], pair| {
            let bend = 0.1 * distance(pair[0], pair[1]);
            [least.min(to_segment(point, [pair[0], pair[1]]) - bend), off.max(5.0 * bend)]
        })
    }
}

/// A box that holds an edge with such points, by the same rule
fn box_of(points: &[Vector]) -> [Vector; 2] {
    let mut around = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for pair in points.windows(2) {
        let bend = 0.1 * distance(pair[0], pair[1]);
        for k in 0..3 {
            around[0][k] = around[0][k].min(pair[0][k].min(pair[1][k]) - bend);
            around[1][k] = around[1][k].max(pair[0][k].max(pair[1][k]) + bend);
        }
    }
    around
}

/// The loops keep it on their left as seen from where the surface's normal points.
pub struct Region<'a> {
    surface: &'a Surface,
    trace: Trace,
    rims: Vec<Rim<'a>>,
}

fn to_segment(point: Vector, [a, b]: [Vector; 2]) -> f64 {
    let way = sub(b, a);
    let size = dot(way, way);
    let t = if size > 0.0 { (dot(sub(point, a), way) / size).max(0.0).min(1.0) } else { 0.0 };
    distance(point, [0, 1, 2].map(|k| a[k] + t * way[k]))
}

/// The loops in u and v, in steps that don't cross, and their edges
pub fn traced<'a>(draft: &'a Draft, surface: &Surface, loops: &[Vec<(usize, bool)>]) -> (Trace, Vec<Rim<'a>>) {
    let rims: Vec<Rim> = loops.iter().flatten().map(|&(edge, is_forward)| {
        let path = &draft.edges[edge].path;
        let points = path.points();
        Rim { edge, path, is_forward, around: box_of(&points), points }
    }).collect();
    // Straight steps along one edge may not cross those along another one.
    let is_far = |edge: usize, [from, to]: [f64; 2]| {
        let path = &draft.edges[edge].path;
        let at = path.point((from + to) / 2.0);
        let bend = to_segment(at, [from, to].map(|t| path.point(t)));
        let is_near = |[low, high]: &[Vector; 2]| (0..3).all(|k| low[k] - at[k] < 10.0 * bend && at[k] - high[k] < 10.0 * bend);
        let others = rims.iter().filter(|rim| rim.edge != edge && is_near(&rim.around));
        { others }.any(|rim| bend > 0.1 * rim.least(at)[0] && bend > 0.1 * rim.path.project(at).distance)
    };
    let trace = draft.fine_trace(loops, surface, &is_far);
    (trace, rims)
}

impl<'a> Region<'a> {
    pub fn new(draft: &'a Draft, surface: &'a Surface, loops: &[Vec<(usize, bool)>]) -> Region<'a> {
        let (trace, rims) = traced(draft, surface, loops);
        Region { surface, trace, rims }
    }

    /// Whether it has no edge at all
    pub fn is_whole(&self) -> bool {
        self.rims.is_empty()
    }

    /// Points on its edges, close enough to draw them with straight lines
    pub fn corners(&self) -> impl Iterator<Item = &Vector> {
        self.rims.iter().flat_map(|rim| &rim.points)
    }

    /// The least and the greatest values of u and v between which it is
    pub fn extent(&self) -> [[f64; 2]; 2] {
        crate::extent(self.surface, &self.trace)
    }

    /// Those of a grid of places that are in it
    pub fn places(&self, count: usize) -> Vec<Vector> {
        crate::places(self.surface, &self.trace, count).into_iter().filter(|&uv| self.has(uv)).map(|uv| self.surface.at(uv).point).collect()
    }

    /// The nearest place on an edge, the edge, and how far that is
    pub fn nearest(&self, point: Vector) -> Option<(&Rim, OnCurve)> {
        // Mostly the edge whose box is the nearest is so near that the boxes of all others are further away.
        let boxes: Vec<f64> = self.rims.iter().map(|rim| to_box(point, &rim.around)).collect();
        let first = (0..boxes.len()).min_by(|&i, &j| boxes[i].total_cmp(&boxes[j]))?;
        let mut best: Option<(f64, usize, OnCurve)> = None;
        for number in std::iter::once(first).chain((0..boxes.len()).filter(|&number| number != first)) {
            let most = best.as_ref().map_or(f64::INFINITY, |best| best.2.distance);
            if boxes[number] > most {
                continue;
            }
            let rim = &self.rims[number];
            let least = rim.least(point)[0];
            if least > most {
                continue;
            }
            let on = rim.path.project(point);
            // Of two that are as near, always the same one
            if best.as_ref().is_none_or(|best| (on.distance, least, number) < (best.2.distance, best.0, best.1)) {
                best = Some((least, number, on));
            }
        }
        best.map(|(_, number, on)| (&self.rims[number], on))
    }

    /// Whether it has a place of the surface. Close to an edge, the straight steps of its trace don't tell.
    pub fn has(&self, uv: [f64; 2]) -> bool {
        let at = self.surface.at(uv);
        if let Some((rim, on)) = self.nearest(at.point) {
            let range = rim.path.range();
            // Next to a corner the straight steps are right. An edge may end a little before or after it, so its parameter there doesn't tell, but
            // the way from a corner isn't square to the edge.
            let way = sub(at.point, on.point);
            let along = scale(rim.path.at(on.t).first, if rim.is_forward { 1.0 } else { -1.0 });
            let is_square = dot(way, along).abs() <= 0.1 * length(way) * length(along);
            let is_within = is_square && (range.period.is_some() || on.t > range.low && on.t < range.high);
            let left = cross(at.normal, along);
            let aside = dot(way, left) / (length(way) * length(left));
            if is_within && on.distance < rim.least(at.point)[1] && aside.abs() > 0.5 {
                return aside > 0.0;
            }
        }
        self.trace.contains(self.surface, uv)
    }

    /// The largest circles in it that touch its edges at some places: half their width, and their centre
    pub fn circles(&self) -> Vec<(f64, Vector)> {
        let around = self.corners().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
            [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))]
        });
        let whole = distance(around[0], around[1]);
        let mut circles = Vec::new();
        for rim in &self.rims {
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
}
