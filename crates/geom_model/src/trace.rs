//! The loops of a face in the parameters of its surface

use geom_api::vector::{Vector, add, distance, dot, length, scale};
use geom_api::{Range, SurfacePoint};
use geom_shape::{Path, Surface};

/// A stretch of a loop
#[derive(Clone, Debug)]
pub struct Stretch {
    /// The edge's place in the model. None for a step around a pole, where all values of u mean one point, and for one between the ends
    /// of two edges that don't quite meet
    pub edge: Option<usize>,
    /// Parameters of the edge in the loop's direction, and u and v there, which don't jump at the ends of a period
    pub samples: Vec<(f64, [f64; 2])>,
}

/// A face's loops in the plane of u and v
#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub loops: Vec<Vec<Stretch>>,
    /// How far the edges are from the surface at the most, and where
    pub off: f64,
    pub off_at: Vector,
    /// The straight steps that bound the face, which are all but those along cuts within it
    steps: Vec<[[f64; 2]; 2]>,
    /// The least and the greatest u and v of so many steps in turn
    boxes: Vec<[[f64; 2]; 2]>,
    /// Places on the steps, which `contains` looks at
    goals: [[f64; 2]; 3],
}

/// Steps that share a box
const TOGETHER: usize = 16;

/// How often a step is halved at the most
const REFINEMENTS: usize = 8;

/// The value nearest to `near` that means the same
pub(crate) fn unwrapped(value: f64, near: f64, range: Range) -> f64 {
    range.period.map_or(value, |period| value + ((near - value) / period).round() * period)
}

/// Whether all values of u mean one point there
fn is_pole(at: &SurfacePoint, width: f64) -> bool {
    length(at.du) * width < 1e-7 * (length(at.dv) * width + length(at.du) * width).max(f64::MIN_POSITIVE)
}

/// Follows loops of edges with their directions. `path_of` knows the path of each edge.
pub(crate) fn trace<'a>(surface: &Surface, path_of: &dyn Fn(usize) -> &'a Path, loops: &[Vec<(usize, bool)>]) -> Trace {
    let ranges = surface.range();
    let width = ranges[0].period.unwrap_or(1.0);
    let mut trace = Trace::default();
    for ring in loops {
        let mut stretches: Vec<Stretch> = Vec::new();
        // About as long as the loop
        let long = |path: &Path| {
            let points: Vec<Vector> = path.points();
            points.windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>()
        };
        let near = 1e-11 * ring.iter().map(|&(edge, _)| long(path_of(edge))).sum::<f64>();
        for &(edge, is_forward) in ring {
            let path = path_of(edge);
            let mut parameters = path.parameters();
            if !is_forward {
                parameters.reverse();
            }
            let last = parameters.len() - 1;
            let whole = parameters[last] - parameters[0];
            let mut samples: Vec<(f64, [f64; 2])> = Vec::with_capacity(parameters.len());
            for (k, &t) in parameters.iter().enumerate() {
                let point = path.point(t);
                let on = surface.project(point);
                if on.distance > trace.off {
                    (trace.off, trace.off_at) = (on.distance, point);
                }
                let mut uv = on.uv;
                if (k == 0 || k == last) && is_pole(&surface.at(uv), width) {
                    // The edge's way tells which u it comes from.
                    let inside = t + if k == 0 { 1e-6 } else { -1e-6 } * whole;
                    uv[0] = surface.project(path.point(inside)).uv[0];
                }
                let before = samples.last().or_else(|| stretches.last().and_then(|stretch| stretch.samples.last()));
                if let Some(&(_, near)) = before {
                    uv = [0, 1].map(|k| unwrapped(uv[k], near[k], ranges[k]));
                }
                samples.push((t, uv));
            }
            let before = stretches.last().and_then(|stretch| stretch.samples.last()).map(|sample| sample.1);
            if let Some(before) = before {
                let step = joint(surface, before, &mut samples, near);
                stretches.extend(step);
            }
            stretches.push(Stretch { edge: Some(edge), samples });
        }
        // From the last edge to the first one
        if let (Some(end), Some(start)) = (stretches.last().and_then(|stretch| stretch.samples.last()), stretches.first()) {
            let mut first = vec![start.samples[0]];
            first[0].1 = [0, 1].map(|k| unwrapped(first[0].1[k], end.1[k], ranges[k]));
            let step = joint(surface, end.1, &mut first, near);
            stretches.extend(step);
        }
        trace.loops.push(stretches);
    }
    trace.find_steps();
    trace
}

/// The step that leads around a pole from the end of one edge to the start of the next one, if they meet at one. The face is on its
/// left, so it goes up in u at the lower end of v, and down at the upper one. Elsewhere, the step that joins them if they aren't
/// `near`.
fn joint(surface: &Surface, end: [f64; 2], next: &mut [(f64, [f64; 2])], near: f64) -> Option<Stretch> {
    let ranges = surface.range();
    let start = next[0].1;
    let width = ranges[0].period.unwrap_or(1.0);
    let at = surface.at(start);
    if (start[0] - end[0]).abs() < 1e-6 * width || !is_pole(&at, width) {
        // An open loop would make the area depend on where the surface has its origin.
        let gap = length(add(scale(at.du, start[0] - end[0]), scale(at.dv, start[1] - end[1])));
        return (gap > near).then(|| Stretch { edge: None, samples: vec![(0.0, end), (1.0, start)] });
    }
    if let Some(period) = ranges[0].period {
        let is_low = (start[1] - ranges[1].low).abs() < (start[1] - ranges[1].high).abs();
        let by = if is_low && start[0] < end[0] { period } else if !is_low && start[0] > end[0] { -period } else { 0.0 };
        for sample in next.iter_mut() {
            sample.1[0] += by;
        }
    }
    Some(Stretch { edge: None, samples: vec![(0.0, end), (1.0, next[0].1)] })
}

impl Trace {
    pub fn new(loops: Vec<Vec<Stretch>>) -> Trace {
        let mut trace = Trace { loops, ..Trace::default() };
        trace.find_steps();
        trace
    }

    /// Adds places on edges between two of them for as long as `is_far` says that a straight step from one to the other is too far from the
    /// edge. It gets the edge and two parameters.
    pub(crate) fn refine<'a>(&mut self, surface: &Surface, path_of: &dyn Fn(usize) -> &'a Path, is_far: &dyn Fn(usize, [f64; 2]) -> bool) {
        let ranges = surface.range();
        for stretch in self.loops.iter_mut().flatten() {
            let Some(edge) = stretch.edge else { continue };
            let mut samples = vec![stretch.samples[0]];
            // The last one is the next step, and has been halved so often.
            let mut open: Vec<((f64, [f64; 2]), usize)> = stretch.samples[1..].iter().rev().map(|&sample| (sample, 0)).collect();
            while let Some(&(b, depth)) = open.last() {
                let a = samples[samples.len() - 1];
                if depth < REFINEMENTS && is_far(edge, [a.0, b.0]) {
                    let t = (a.0 + b.0) / 2.0;
                    let uv = surface.project(path_of(edge).point(t)).uv;
                    open.pop();
                    open.push((b, depth + 1));
                    open.push(((t, [0, 1].map(|k| unwrapped(uv[k], (a.1[k] + b.1[k]) / 2.0, ranges[k]))), depth + 1));
                } else {
                    samples.push(b);
                    open.pop();
                }
            }
            stretch.samples = samples;
        }
        self.find_steps();
    }

    fn find_steps(&mut self) {
        let cuts = self.cuts();
        let bounding = self.loops.iter().flatten().filter(|stretch| !stretch.edge.is_some_and(|edge| cuts.contains(&edge)));
        self.steps = bounding.flat_map(|stretch| stretch.samples.windows(2).map(|pair| [pair[0].1, pair[1].1])).filter(|[a, b]| a != b).collect();
        let around = |steps: &[[[f64; 2]; 2]]| steps.iter().flatten().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[low, high], at| {
            [[0, 1].map(|k| low[k].min(at[k])), [0, 1].map(|k| high[k].max(at[k]))]
        });
        self.boxes = self.steps.chunks(TOGETHER).map(around).collect();
        if self.steps.is_empty() {
            return;
        }
        // Loops may go back a little at the ends of edges, and there the face seems to be on the other side. So the places are chosen by the
        // length of the way to them.
        let long = |[a, b]: &[[f64; 2]; 2]| (b[0] - a[0]).abs() + (b[1] - a[1]).abs();
        let whole: f64 = self.steps.iter().map(long).sum();
        self.goals = [(0.137, 0.5), (0.459, 0.6), (0.781, 0.7)].map(|(part_of_whole, part)| {
            let mut left = part_of_whole * whole;
            let place = self.steps.iter().position(|step| {
                left -= long(step);
                left <= 0.0
            });
            let [a, b] = self.steps[place.unwrap_or(0)];
            [0, 1].map(|k| a[k] + part * (b[k] - a[k]))
        });
    }

    /// How often each loop runs around the surface in u and in v, in whole turns. None if one doesn't come back to its start.
    pub fn turns(&self, ranges: [Range; 2]) -> Option<Vec<[i64; 2]>> {
        let of_loop = |ring: &Vec<Stretch>| {
            let (start, end) = (ring.first()?.samples.first()?.1, ring.last()?.samples.last()?.1);
            let mut turns = [0; 2];
            for k in 0..2 {
                if let Some(period) = ranges[k].period {
                    let by = (end[k] - start[k]) / period;
                    if (by - by.round()).abs() > 0.1 {
                        return None;
                    }
                    turns[k] = by.round() as i64;
                }
            }
            Some(turns)
        };
        self.loops.iter().map(of_loop).collect()
    }

    /// The edges that the loops use on both sides. They are cuts within the face, and bound nothing.
    pub fn cuts(&self) -> Vec<usize> {
        let mut edges: Vec<usize> = self.loops.iter().flatten().filter_map(|stretch| stretch.edge).collect();
        edges.sort();
        edges.windows(2).filter(|pair| pair[0] == pair[1]).map(|pair| pair[0]).collect()
    }

    /// The least and the greatest values of u and v between which the face is, by samples of its loops
    pub fn extent(&self, ranges: [Range; 2]) -> [[f64; 2]; 2] {
        let of_loops = |loops: &mut dyn Iterator<Item = &Vec<Stretch>>, k: usize| {
            let samples = loops.flatten().flat_map(|stretch| &stretch.samples).map(|sample| sample.1[k]);
            samples.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], value| [low.min(value), high.max(value)])
        };
        let mut extent = [0, 1].map(|k| of_loops(&mut self.loops.iter(), k));
        // A band around a torus is above one loop and below another one, and values mean the same again after a period. The face is on the
        // left, so it is above a loop that runs along u, and below one that runs along v, with u to the right.
        let turns = self.turns(ranges).unwrap_or_default();
        for k in 0..2 {
            let Some(period) = ranges[k].period else { continue };
            let around = |sign: i64| {
                let loops = self.loops.iter().zip(&turns).filter(move |(_, turns)| turns[1 - k].signum() == sign).map(|(ring, _)| ring);
                of_loops(&mut { loops }, k)
            };
            let above = if k == 1 { 1 } else { -1 };
            let ([low, _], [_, high]) = (around(above), around(-above));
            if low.is_finite() && high.is_finite() {
                let wide = (high - low).rem_euclid(period);
                // Both sides of a cut all around
                let is_whole = wide < 1e-9 * period || wide > (1.0 - 1e-9) * period;
                extent[k] = [low, low + if is_whole { period } else { wide }];
            }
        }
        extent
    }

    /// Whether the face has a point of the surface, with straight lines between samples of the loops. The nearest loop on the way to
    /// some place on a loop has the face on its left.
    pub fn contains(&self, surface: &Surface, uv: [f64; 2]) -> bool {
        let ranges = surface.range();
        if self.steps.is_empty() {
            return true;
        }
        let mut votes = 0;
        for goal in self.goals {
            let goal = [0, 1].map(|k| unwrapped(goal[k], uv[k], ranges[k]));
            let way = [goal[0] - uv[0], goal[1] - uv[1]];
            // The goal is on a step, so only what is beside the way there matters. Rounding may hide that step, and then all others count.
            let (nearest, is_inside) = self.first_met(ranges, uv, way, Some(NEARBY));
            let is_inside = if nearest <= 1.0 + NEARBY / 2.0 { is_inside } else { self.first_met(ranges, uv, way, None).1 };
            votes += if is_inside { 1 } else { -1 };
        }
        votes > 0
    }

    /// Where a way from `uv` first meets one of the steps, as a part of its length, and whether it comes from the left of that. With `within`, only
    /// steps are looked at that come into the box around the way, made wider by this part.
    fn first_met(&self, ranges: [Range; 2], uv: [f64; 2], way: [f64; 2], within: Option<f64>) -> (f64, bool) {
        let mut nearest = f64::INFINITY;
        let mut is_left = false;
        let slack = within.map(|within| within * (way[0].abs() + way[1].abs()));
        let shifts = |k: usize| if ranges[k].period.is_some() { -3..=3 } else { 0..=0 };
        let is_beside = |k: usize, low: f64, high: f64, by: f64| slack.is_none_or(|slack| {
            high + by - uv[k] >= way[k].min(0.0) - slack && low + by - uv[k] <= way[k].max(0.0) + slack
        });
        for (steps, [low, high]) in self.steps.chunks(TOGETHER).zip(&self.boxes) {
            for i in shifts(0) {
                let across_u = i as f64 * ranges[0].period.unwrap_or(0.0);
                if !is_beside(0, low[0], high[0], across_u) {
                    continue;
                }
                for j in shifts(1) {
                    let by = [across_u, j as f64 * ranges[1].period.unwrap_or(0.0)];
                    if !is_beside(1, low[1], high[1], by[1]) {
                        continue;
                    }
                    for &[a, b] in steps {
                        if (0..2).any(|k| !is_beside(k, a[k].min(b[k]), a[k].max(b[k]), by[k])) {
                            continue;
                        }
                        let from = [a[0] + by[0] - uv[0], a[1] + by[1] - uv[1]];
                        let step = [b[0] - a[0], b[1] - a[1]];
                        let size = way[0] * step[1] - way[1] * step[0];
                        let along = (from[0] * step[1] - from[1] * step[0]) / size;
                        let across = (from[0] * way[1] - from[1] * way[0]) / size;
                        if along >= 0.0 && along < nearest && (-1e-12..=1.0 + 1e-12).contains(&across) {
                            nearest = along;
                            is_left = size > 0.0;
                        }
                    }
                }
            }
        }
        (nearest, is_left)
    }
}

/// How much wider than the way the box around it is, as a part of its length
const NEARBY: f64 = 0.01;
