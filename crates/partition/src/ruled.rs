//! Surfaces of straight lines from an edge to the one across a wall. `docs/algorithms/cut-from.md` has the method.

use geom_api::CurvePoint;
use geom_model::Draft;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_shape::{Free, Path, SplineSurface, Surface, along_bezier, bezier};

use crate::decompose::Corner;

/// The surface goes on past both edges, and past the ends of open ones, by this part of its width, so that it goes through what is there.
const BEYOND: f64 = 0.25;

/// How near to both edges it goes, as a part of the size of the solid. Cuts take what is three times as far for the same.
pub(crate) const EXACT: f64 = 1e-7;

/// How many pieces the surface has at least
const PIECES: usize = 8;

/// How often a piece of the surface is halved at most
const HALVINGS: usize = 8;

/// One edge may be at most so many times as long as the other one, anywhere along them.
const STRETCH: f64 = 20.0;

/// A straight line of the surface
#[derive(Clone, Copy, Debug)]
struct Rung {
    /// The parameters of both edges where it ends
    t: f64,
    s: f64,
    ends: [Vector; 2],
    /// How both ends move along their edges for each step on the first one
    ways: [Vector; 2],
}

#[derive(Clone, Copy, Debug)]
struct Post {
    rung: Rung,
    bends: [Vector; 2],
}

/// Two edges with a wall between them
struct Ladder<'a> {
    from: &'a Path,
    to: &'a Path,
    /// -1 if they run in opposite directions
    sign: f64,
    /// The ends of the first edge if both are open, and how far the rungs there are from leaning equally to both edges
    ends: Option<[(Vector, f64); 2]>,
}

/// The direction of a curve and how it changes along its length
fn bend(on: &CurvePoint) -> Option<(Vector, Vector)> {
    let way = unit(on.first)?;
    let speed = dot(on.first, on.first);
    Some((way, scale(sub(on.second, scale(way, dot(on.second, way))), 1.0 / speed)))
}

impl<'a> Ladder<'a> {
    fn new(from: &'a Path, to: &'a Path) -> Option<Ladder<'a>> {
        let (own, other) = (from.range(), to.range());
        match (own.period, other.period) {
            (Some(_), Some(_)) => {
                let on = from.at(own.low);
                let across = to.at(to.project(on.point).t);
                let sign = if dot(on.first, across.first) < 0.0 { -1.0 } else { 1.0 };
                Some(Ladder { from, to, sign, ends: None })
            }
            (None, None) => {
                let places = [from.point(own.low), from.point(own.high)];
                let others = [to.point(other.low), to.point(other.high)];
                let far = |k: usize| distance(places[0], others[k]) + distance(places[1], others[1 - k]);
                let sign = if far(1) < far(0) { -1.0 } else { 1.0 };
                let mut ladder = Ladder { from, to, sign, ends: None };
                let off = |t: f64, s: f64| {
                    let off = ladder.lean(&from.at(t), &to.at(s))?.0;
                    // Ends that aren't across from each other
                    (off.abs() <= distance(from.point(t), to.point(s))).then_some(off)
                };
                let last = if sign > 0.0 { [other.low, other.high] } else { [other.high, other.low] };
                ladder.ends = Some([(places[0], off(own.low, last[0])?), (places[1], off(own.high, last[1])?)]);
                Some(ladder)
            }
            _ => None,
        }
    }

    /// How far a line between two places is from leaning equally to both edges, and how that changes with a step on each of them
    fn lean(&self, a: &CurvePoint, b: &CurvePoint) -> Option<(f64, [f64; 2])> {
        let ((along, bend_a), (other, bend_b)) = (bend(a)?, bend(b)?);
        let (way, both) = (sub(b.point, a.point), add(along, scale(other, self.sign)));
        let mut lean = dot(way, both);
        let mut first = dot(way, bend_a) - dot(along, both);
        if let Some([(start, low), (end, high)]) = self.ends {
            // The part of the way from one end to the other
            let (before, after) = (sub(a.point, start), sub(a.point, end));
            let far = [length(before), length(after)];
            let near = 1e-9 * (far[0] + far[1]);
            let speeds = [if far[0] > near { dot(before, along) / far[0] } else { 1.0 }, if far[1] > near { dot(after, along) / far[1] } else { -1.0 }];
            let whole = far[0] + far[1];
            let part = far[0] / whole;
            lean -= low + (high - low) * part;
            first -= (high - low) * (speeds[0] - part * (speeds[0] + speeds[1])) / whole;
        }
        Some((lean, [first, self.sign * dot(way, bend_b) + dot(other, both)]))
    }

    /// The line that leaves the first edge at a parameter, and leans equally to both edges
    fn rung(&self, t: f64) -> Option<Rung> {
        let on = self.from.at(t);
        let range = self.to.range();
        let mut s = self.to.project(on.point).t;
        let mut last = f64::INFINITY;
        for _ in 0..50 {
            let across = self.to.at(s);
            let (lean, [first, second]) = self.lean(&on, &across)?;
            let (wide, speed) = (distance(on.point, across.point), length(across.first));
            if !(second.abs() > 1e-6) {
                return None;
            }
            let step = (-lean / second).clamp(-wide, wide);
            if step.abs() >= last && last <= 1e-9 * wide {
                let stretch = -first / second;
                let (along, other) = (unit(on.first)?, unit(across.first)?);
                // Seen along the first edge, the other end has to go the same way.
                let is_across = stretch * self.sign > 1.0 / STRETCH && stretch * self.sign < STRETCH;
                return is_across.then_some(Rung { t, s, ends: [on.point, across.point], ways: [along, scale(other, stretch)] });
            }
            last = step.abs();
            s += step / speed;
            if range.period.is_none() {
                s = s.clamp(range.low, range.high);
            }
        }
        None
    }

    /// A line with how the ways of its ends change there for each step on the first edge
    fn post(&self, t: f64) -> Option<Post> {
        let rung = self.rung(t)?;
        let range = self.from.range();
        // How fast the other end goes changes with the bends of both edges, which are uneven in files. It only has to be the same for the pieces on both sides, so it is taken
        // from farther away.
        let by = (range.high - range.low) / 64.0;
        let beside = [t - by, t + by].map(|t| if range.period.is_some() { t } else { t.clamp(range.low, range.high) });
        let [before, after] = beside.map(|t| self.rung(t));
        let (before, after) = (before?, after?);
        let more = (length(after.ways[1]) - length(before.ways[1])) / (distance(before.ends[0], rung.ends[0]) + distance(rung.ends[0], after.ends[0]));
        let stretch = length(rung.ways[1]);
        let (own, other) = (bend(&self.from.at(t))?.1, bend(&self.to.at(rung.s))?.1);
        Some(Post { rung, bends: [own, add(scale(other, stretch * stretch), scale(rung.ways[1], more / stretch))] })
    }

    /// The control points of both edges from one line to another. None if some place between them is off its edge by more than `near`
    fn piece(&self, a: &Post, middle: &Post, b: &Post, near: f64) -> Option<([[Vector; 6]; 2], f64)> {
        let [start, half, end] = [a, middle, b].map(|post| post.rung.ends[0]);
        let long = (4.0 * (distance(start, half) + distance(half, end)) - distance(start, end)) / 3.0;
        let points = [0, 1].map(|k| bezier([a, b].map(|post| [post.rung.ends[k], post.rung.ways[k], post.bends[k]]), long));
        let is_near = [self.from, self.to].iter().zip(&points).all(|(path, points)| {
            [0.25, 0.5, 0.75].iter().all(|&at| path.project(along_bezier(*points, at)).distance <= near)
        });
        is_near.then_some((points, long))
    }
}

/// The least angle between the lines and the faces beside their ends, in degrees. Whoever takes the cut has to see whether its pieces are any good.
const SHARP: f64 = 10.0;

/// The lines are at most this part of the first edge's length.
const WIDE: f64 = 0.25;

/// The edge across the wall from one with an inner corner, if there is one: straight lines to it run through the material all along, and clearly between the faces at both ends. `edges` are those to
/// choose from.
pub(crate) fn across(draft: &Draft, sides: &[(usize, bool)], from: usize, edges: &[usize]) -> Option<usize> {
    const PLACES: [f64; 6] = [0.05, 0.23, 0.41, 0.59, 0.77, 0.95];
    let path = &draft.edges[from].path;
    let range = path.range();
    let points = path.points();
    let long: f64 = points.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    let at = path.point(range.low + 0.41 * (range.high - range.low));
    let mut near: Vec<(f64, usize)> = Vec::new();
    for &edge in edges.iter().filter(|&&edge| edge != from) {
        let other = &draft.edges[edge].path;
        // The nearest end of a long edge isn't near enough if none of its points is.
        let least = other.points().into_iter().map(|point| distance(point, at)).fold(f64::INFINITY, f64::min);
        if other.range().period.is_some() == range.period.is_some() && least <= 2.0 * WIDE * long {
            let away = other.project(at).distance;
            if away <= WIDE * long {
                near.push((away, edge));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let is_across = |edge: usize| {
        let Some(ladder) = Ladder::new(path, &draft.edges[edge].path) else { return false };
        PLACES.iter().all(|part| {
            let Some(rung) = ladder.rung(range.low + part * (range.high - range.low)) else { return false };
            let way = sub(rung.ends[1], rung.ends[0]);
            let is_inside = |edge: usize, t: f64, way: Vector| {
                let Some(corner) = Corner::at(draft, sides, edge, t) else { return false };
                let angle = corner.angle(way);
                angle > SHARP && angle < corner.wide - SHARP
            };
            length(way) <= WIDE * long && is_inside(from, rung.t, way) && is_inside(edge, rung.s, scale(way, -1.0))
        })
    };
    near.into_iter().map(|(_, edge)| edge).find(|&edge| is_across(edge))
}

/// The surface of straight lines from each place of one edge to the place across from it on another, where the line leans equally to both. It goes through both edges up to a
/// distance, and a little past them. None if they aren't across from each other all along, or if the lines cross
pub fn ruled(from: &Path, to: &Path, near: f64) -> Option<Surface> {
    let ladder = Ladder::new(from, to)?;
    let mut todo: Vec<(Post, Post, usize)> = Vec::new();
    let range = from.range();
    // A file's curves have knots every few degrees, and most of them mean nothing. Where one does, the pieces get smaller.
    let place = |k: usize| if k == PIECES { range.high } else { range.low + (range.high - range.low) * k as f64 / PIECES as f64 };
    let posts: Vec<Post> = (0..=PIECES).map(|k| ladder.post(place(k))).collect::<Option<_>>()?;
    todo.extend(posts.windows(2).rev().map(|pair| (pair[0], pair[1], 0)));
    // The control points along each of both edges, and the knots
    let mut lines: [Vec<Vector>; 2] = [Vec::new(), Vec::new()];
    let mut knots: Vec<f64> = vec![0.0];
    let mut wide: f64 = 0.0;
    let mut ends: Option<[Rung; 2]> = None;
    while let Some((a, b, halvings)) = todo.pop() {
        let middle = ladder.post((a.rung.t + b.rung.t) / 2.0)?;
        if let Some((points, long)) = ladder.piece(&a, &middle, &b, near) {
            for (line, own) in lines.iter_mut().zip(points) {
                line.extend(&own[if line.is_empty() { 0 } else { 1 }..]);
            }
            knots.push(knots[knots.len() - 1] + long);
            wide = wide.max(distance(a.rung.ends[0], a.rung.ends[1]));
            ends = Some([ends.map_or(a.rung, |ends| ends[0]), b.rung]);
        } else if halvings < HALVINGS {
            todo.push((middle, b, halvings + 1));
            todo.push((a, middle, halvings + 1));
        } else {
            return None;
        }
    }
    let closes = range.period.is_some();
    if let (false, Some([first, last])) = (closes, ends) {
        let by = BEYOND * wide;
        for (k, line) in lines.iter_mut().enumerate() {
            let past = |rung: &Rung, by: f64| add(rung.ends[k], scale(rung.ways[k], by));
            line.splice(0..0, [5.0, 4.0, 3.0, 2.0, 1.0].map(|part| past(&first, -by * part / 5.0)));
            line.extend([1.0, 2.0, 3.0, 4.0, 5.0].map(|part| past(&last, by * part / 5.0)));
        }
        knots.insert(0, -by);
        knots.push(knots[knots.len() - 1] + by);
    }
    let [one, other] = lines;
    let points: Vec<Vec<Vector>> = one.iter().zip(&other).map(|(&a, &b)| {
        let past = scale(sub(b, a), BEYOND);
        vec![sub(a, past), add(b, past)]
    }).collect();
    // Each piece has control points of its own, so its knots count as often as its degree.
    let last = knots.len() - 1;
    let along = knots.iter().enumerate().flat_map(|(k, &knot)| std::iter::repeat_n(knot, if k == 0 || k == last { 6 } else { 5 })).collect();
    let across = vec![-BEYOND, -BEYOND, 1.0 + BEYOND, 1.0 + BEYOND];
    let spline = SplineSurface::new([5, 1], [along, across], &points, None)?;
    // Lines that cross turn the surface over.
    let turns = |u: f64| {
        let [a, b] = [-BEYOND, 1.0 + BEYOND].map(|v| {
            let at = spline.at([u, v]);
            unit(cross(at[1], at[2]))
        });
        matches!((a, b), (Some(a), Some(b)) if dot(a, b) > 0.0)
    };
    let is_plain = knots.windows(2).all(|pair| [0.0, 0.5, 1.0].iter().all(|part| turns(pair[0] + part * (pair[1] - pair[0]))));
    is_plain.then(|| Surface::Free(Box::new(Free::new(spline, [closes, false]))))
}
