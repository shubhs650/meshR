//! Follows the line on which two surfaces meet, from one place to another

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_shape::{Crossing, Curve, Path, SplineCurve, Surface};

/// A line may turn this much in a step, in radians: 6 degrees.
const TURN: f64 = 0.105;

/// The most steps along a line that has to be found
pub const STEPS: usize = 20_000;
/// The most steps along a line that may be missing
pub const FEW_STEPS: usize = 1_000;

/// The sine of the angle at which two surfaces have to meet at least
pub const FLAT: f64 = 1e-3;

/// Two surfaces, and how large and exact the solid is
pub struct Follow<'a> {
    pub surfaces: [&'a Surface; 2],
    /// Whether the first one ends where its parameters do. Others go on.
    pub ends: bool,
    pub near: f64,
    pub size: f64,
    pub steps: usize,
}

/// A place on both surfaces, and the direction in which they meet there
#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub at: Vector,
    pub way: Vector,
}

/// The parameters at the end of a surface that are nearest to some beyond it, or none if these are on it
pub fn beyond(surface: &Surface, uv: [f64; 2]) -> Option<[f64; 2]> {
    let range = surface.range();
    let inside = [0, 1].map(|k| if range[k].period.is_some() { uv[k] } else { uv[k].clamp(range[k].low, range[k].high) });
    (inside != uv).then_some(inside)
}

fn normal(surface: &Surface, at: Vector) -> (Vector, Vector) {
    let on = surface.project(at);
    (on.point, surface.at(on.uv).normal)
}

/// The direction in which two surfaces meet at a place on both, or none if they only touch
pub fn way(surfaces: [&Surface; 2], at: Vector) -> Option<Vector> {
    let [a, b] = surfaces.map(|surface| normal(surface, at).1);
    let way = cross(a, b);
    if length(way) > FLAT { unit(way) } else { None }
}

impl Follow<'_> {
    /// The place on both surfaces in the plane through a point across a direction
    pub fn touch(&self, from: Vector, across: Vector) -> Option<Touch> {
        let mut at = from;
        let mut last = f64::INFINITY;
        for _ in 0..30 {
            let [(p, m), (q, n)] = self.surfaces.map(|surface| normal(surface, at));
            let (mn, na, am) = (cross(m, n), cross(n, across), cross(across, m));
            let whole = dot(across, mn);
            if !(whole.abs() > 0.3 * FLAT) {
                return None;
            }
            let gaps = [dot(sub(p, at), m), dot(sub(q, at), n), dot(sub(from, at), across)];
            let step = scale(add(add(scale(na, gaps[0]), scale(am, gaps[1])), scale(mn, gaps[2])), 1.0 / whole);
            let long = length(step);
            if long >= last && long < 1e-3 * self.near {
                break;
            }
            at = add(at, step);
            last = long;
            if distance(at, from) > self.size {
                return None;
            }
        }
        let is_there = last < self.near && !(self.ends && beyond(self.surfaces[0], self.surfaces[0].project(at).uv).is_some());
        let way = way(self.surfaces, at)?;
        is_there.then_some(Touch { at, way: if dot(way, across) < 0.0 { scale(way, -1.0) } else { way } })
    }

    /// Goes from a place in a direction to the first of some places that lies on the way, which comes back with the way there
    pub fn to_goal(&self, from: Touch, goals: &[(usize, Vector)]) -> Result<(Vec<Vector>, usize), Vector> {
        let mut points = vec![from.at];
        let mut now = from;
        let mut step = 0.02 * self.size;
        let mut walked = 0.0;
        // Steps get no smaller than this, and what is that near is reached.
        let tiny = 20.0 * self.near;
        for _ in 0..self.steps {
            // The place where it starts counts again once it is ahead.
            let is_ahead = |goal: &&(usize, Vector)| dot(sub(goal.1, now.at), now.way) > 0.0 && (walked > 0.0 || distance(goal.1, now.at) > tiny);
            let nearest = goals.iter().filter(is_ahead).map(|goal| (distance(goal.1, now.at), goal)).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((away, &(goal, at))) = nearest {
                let aside = length(cross(sub(at, now.at), now.way));
                // A line that turns by up to `TURN` on the way there is at most that far aside.
                let is_reached = away <= 1.5 * tiny || away <= step && aside <= 1e-3 * away && self.is_straight_to(&now, at);
                if is_reached {
                    points.push(at);
                    return Ok((points, goal));
                }
                step = step.min((0.5 * away).max(tiny));
            }
            let next = self.touch(add(now.at, scale(now.way, step)), now.way);
            let next = next.filter(|next| {
                let turn = length(cross(next.way, now.way));
                dot(next.way, now.way) > 0.0 && turn < TURN && distance(next.at, add(now.at, scale(now.way, step))) < 0.3 * step
            });
            match next {
                Some(next) => {
                    walked += distance(next.at, now.at);
                    if walked > 100.0 * self.size {
                        return Err(now.at);
                    }
                    let turn = length(cross(next.way, now.way));
                    now = next;
                    points.push(now.at);
                    if turn < 0.4 * TURN {
                        step = (1.8 * step).min(0.1 * self.size);
                    }
                }
                None if step > 0.5 * tiny => step *= 0.4,
                None => return Err(now.at),
            }
        }
        Err(now.at)
    }

    /// Whether the middle of a straight step to a place is on the line
    fn is_straight_to(&self, now: &Touch, at: Vector) -> bool {
        let middle = scale(add(now.at, at), 0.5);
        self.touch(middle, now.way).is_some_and(|touch| distance(touch.at, middle) <= self.near && dot(touch.way, now.way) > 0.999)
    }

    /// A path through places on the line. Its first and last ones stay where they are.
    pub fn path(&self, points: &[Vector], closes: bool) -> Option<Path> {
        let mut long = vec![0.0];
        for pair in points.windows(2) {
            long.push(long[long.len() - 1] + distance(pair[0], pair[1]));
        }
        let whole = long[long.len() - 1];
        // The short steps at the ends say nothing.
        let mut kept = vec![points[0]];
        let mut last = 0.0;
        for k in 1..points.len() - 1 {
            if long[k] - last > 0.01 * whole && whole - long[k] > 0.01 * whole {
                kept.push(points[k]);
                last = long[k];
            }
        }
        if kept.len() == 1 {
            // Halfway
            let middle = scale(add(points[0], points[points.len() - 1]), 0.5);
            kept.push(self.touch(middle, unit(sub(points[points.len() - 1], points[0]))?)?.at);
        }
        kept.push(points[points.len() - 1]);
        let guide = Curve::Spline(SplineCurve::through(&kept)?);
        let range = guide.range();
        let crossing = Crossing::new(self.surfaces.map(|surface| surface.clone()), guide, range);
        let path = Path::new(Curve::Crossing(Box::new(crossing)), range, closes);
        let near = 1e-9 * self.size;
        Some(path.plain(near).or_else(|| path.spline(near)).unwrap_or(path))
    }
}
