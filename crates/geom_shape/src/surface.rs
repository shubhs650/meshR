//! All kinds of surfaces behind one type

use std::f64::consts::TAU;
use std::sync::Arc;

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{OnSurface, Range, SurfacePoint};

use crate::basic::angle_of;
use crate::crossing::speed;
use crate::curve::{Path, Seen, refined, turn_between};
use crate::spline::SplineSurface;
use crate::{Basic, Curve, Kind, Place};

#[derive(Clone, Debug)]
pub enum Surface {
    Basic(Basic),
    Fan(Fan),
    Turned(Box<Turned>),
    Swept(Box<Swept>),
    Free(Box<Free>),
    Raised(Box<Raised>),
}

/// A cone, unrolled. Its tip is the origin of the parameters, v runs from it along the line at the angle `middle`, and the cut
/// is on the other side.
#[derive(Clone, Copy, Debug)]
pub struct Fan {
    place: Place,
    /// The place's z of the tip
    tip: f64,
    /// Of the angle between axis and surface. The cosine is negative if the cone opens downwards.
    sin: f64,
    cos: f64,
    middle: f64,
}

/// A curve that turns around the place's z. u is the angle, and v runs along the curve.
#[derive(Clone, Debug)]
pub struct Turned {
    place: Place,
    profile: Path,
}

/// A curve that moves along a direction, without an end. u runs along the curve, v along the direction.
#[derive(Clone, Debug)]
pub struct Swept {
    direction: Vector,
    profile: Path,
}

/// Another surface, moved along its normal by a distance. It has the same parameters and the same normal.
#[derive(Clone, Debug)]
pub struct Raised {
    base: Surface,
    by: f64,
}

/// A B-spline surface
#[derive(Clone, Debug)]
pub struct Free {
    spline: SplineSurface,
    range: [Range; 2],
    /// The parameters of a grid
    lines: [Arc<Vec<f64>>; 2],
    /// The points there, those of the first u first
    samples: Arc<Vec<Sample>>,
    blocks: Arc<Vec<Block>>,
}

/// Samples that are beside each other, with the numbers of their lines
#[derive(Clone, Debug)]
struct Block {
    lines: [std::ops::Range<usize>; 2],
    /// One of them, and how far from it the part of the surface goes that they stand for
    centre: Vector,
    radius: f64,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    point: Vector,
    /// To the samples beside it, or about there
    sides: [Vector; 2],
    /// How far from it the part of the surface goes that it stands for
    radius: f64,
}

impl Fan {
    /// None if the surface isn't a cone.
    pub fn new(cone: &Basic, middle: f64) -> Option<Fan> {
        let Kind::Cone { radius, slope } = cone.kind else { return None };
        let size = (1.0 + slope * slope).sqrt();
        let (sin, cos) = (slope.abs() / size, slope.signum() / size);
        (slope != 0.0).then_some(Fan { place: cone.place, tip: -radius / slope, sin, cos, middle })
    }

    pub fn tip(&self) -> Vector {
        self.place.point([0.0, 0.0, self.tip])
    }

    fn at(&self, [x, y]: [f64; 2]) -> SurfacePoint {
        let sign = self.cos.signum();
        let from_tip = (x * x + y * y).sqrt();
        // Around the tip in the plane, and around the axis in space
        let turned = (sign * x).atan2(y);
        let angle = self.middle + turned / self.sin;
        let (s, c) = (angle.sin(), angle.cos());
        let along = self.place.direction([self.sin * c, self.sin * s, self.cos]);
        let around = self.place.direction([-s, c, 0.0]);
        let (st, ct) = (turned.sin(), turned.cos());
        let du = scale(add(scale(along, st), scale(around, ct)), sign);
        let dv = sub(scale(along, ct), scale(around, st));
        let is_tip = from_tip <= 1e-12 * (1.0 + self.tip.abs());
        let normal = if is_tip { [0.0; 3] } else { self.place.direction([self.cos.abs() * c, self.cos.abs() * s, -sign * self.sin]) };
        let bend = if is_tip { 0.0 } else { -self.cos.abs() / (from_tip * self.sin) };
        SurfacePoint {
            point: add(self.tip(), scale(along, from_tip)),
            du,
            dv,
            duu: scale(normal, bend * ct * ct),
            duv: scale(normal, -sign * bend * ct * st),
            dvv: scale(normal, bend * st * st),
            normal,
        }
    }

    fn project(&self, point: Vector) -> [f64; 2] {
        let [x, y, z] = self.place.local(point);
        let around = (x * x + y * y).sqrt();
        let from_tip = (around * self.sin + (z - self.tip) * self.cos).max(0.0);
        let angle = (y.atan2(x) - self.middle + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
        let turned = angle * self.sin;
        [self.cos.signum() * from_tip * turned.sin(), from_tip * turned.cos()]
    }
}

impl Turned {
    /// The curve may touch the axis at its ends only.
    pub fn new(place: Place, curve: Curve, range: [f64; 2], closes: bool) -> Turned {
        Turned { place, profile: Path::seen(curve, range, closes, Seen::Around(place)) }
    }

    fn at(&self, [u, v]: [f64; 2]) -> SurfacePoint {
        let place = &self.place;
        let on = self.profile.at(v);
        let (s, c) = (u.sin(), u.cos());
        let turned = |[x, y, z]: Vector| [x * c - y * s, x * s + y * c, z];
        let ahead = |[x, y, _]: Vector| [-y, x, 0.0];
        let axes = |way: Vector| turned([dot(way, place.x), dot(way, place.y), dot(way, place.z)]);
        let at = turned(place.local(on.point));
        let (first, second) = (axes(on.first), axes(on.second));
        let [du, duu, duv] = [ahead(at), ahead(ahead(at)), ahead(first)].map(|way| place.direction(way));
        let (dv, dvv) = (place.direction(first), place.direction(second));
        let normal = normal_at([du, dv], |far| {
            // At a pole, those of points beside it
            let range = self.profile.range();
            let middle = (range.low + range.high) / 2.0;
            let beside = self.profile.at(v + if v < middle { far } else { -far } * (range.high - range.low));
            [ahead(turned(place.local(beside.point))), axes(beside.first)].map(|way| place.direction(way))
        });
        SurfacePoint { point: place.point(at), du, dv, duu, duv, dvv, normal }
    }

    fn project(&self, point: Vector) -> [f64; 2] {
        let v = self.profile.nearest(Seen::Around(self.place).point(point));
        let ([x, y, _], [a, b, _]) = (self.place.local(point), self.place.local(self.profile.at(v).point));
        [angle_of(x * a + y * b, y * a - x * b), v]
    }
}

impl Swept {
    pub fn new(curve: Curve, direction: Vector, range: [f64; 2], closes: bool) -> Option<Swept> {
        let seen = Seen::Along(unit(direction)?);
        Some(Swept { direction, profile: Path::seen(curve, range, closes, seen) })
    }

    fn at(&self, [u, v]: [f64; 2]) -> SurfacePoint {
        let on = self.profile.at(u);
        let normal = unit(cross(on.first, self.direction)).unwrap_or([0.0; 3]);
        SurfacePoint {
            point: add(on.point, scale(self.direction, v)),
            du: on.first,
            dv: self.direction,
            duu: on.second,
            duv: [0.0; 3],
            dvv: [0.0; 3],
            normal,
        }
    }

    fn project(&self, point: Vector) -> [f64; 2] {
        let way = Seen::Along(scale(self.direction, 1.0 / length(self.direction)));
        let u = self.profile.nearest(way.point(point));
        [u, dot(sub(point, self.profile.at(u).point), self.direction) / dot(self.direction, self.direction)]
    }
}

impl Raised {
    pub fn base(&self) -> &Surface {
        &self.base
    }

    pub fn by(&self) -> f64 {
        self.by
    }

    /// How the normal changes along u and v, by Weingarten's equations
    fn turns(at: &SurfacePoint) -> [Vector; 2] {
        let (e, f, g) = (dot(at.du, at.du), dot(at.du, at.dv), dot(at.dv, at.dv));
        let [l, m, n] = [at.duu, at.duv, at.dvv].map(|bend| dot(bend, at.normal));
        let size = e * g - f * f;
        if !(size > 1e-18 * e * g) {
            // At a pole, both ways lead along the surface, and one of them is 0.
            return [scale(at.du, 0.0), scale(at.dv, if g > 0.0 { -n / g } else { 0.0 })];
        }
        let of = |a: f64, b: f64| add(scale(at.du, (f * b - g * a) / size), scale(at.dv, (f * a - e * b) / size));
        [of(l, m), of(m, n)]
    }

    /// The first derivatives
    fn ways(&self, uv: [f64; 2]) -> (SurfacePoint, [Vector; 2]) {
        let at = self.base.at(uv);
        let [turn_u, turn_v] = Raised::turns(&at);
        let ways = [add(at.du, scale(turn_u, self.by)), add(at.dv, scale(turn_v, self.by))];
        (at, ways)
    }

    fn project(&self, point: Vector) -> [f64; 2] {
        let mut uv = self.base.project(point).uv;
        // The distance hardly changes around the nearest point, so a search for the least one ends early. The way there being square to the
        // surface tells more.
        let ranges = self.base.range();
        for _ in 0..2 {
            let at = self.base.at(uv);
            let gap = sub(point, at.point);
            let step = speed(&at, gap, gap);
            let next = [uv[0] + step[0], uv[1] + step[1]];
            let is_small = (0..2).all(|k| step[k].abs() <= 1e-6 * if ranges[k].high.is_finite() && ranges[k].low.is_finite() { ranges[k].high - ranges[k].low } else { 1.0 });
            if !(is_small && (0..2).all(|k| next[k] >= ranges[k].low && next[k] <= ranges[k].high)) {
                break;
            }
            uv = next;
        }
        uv
    }

    fn at(&self, uv: [f64; 2]) -> SurfacePoint {
        let (at, [du, dv]) = self.ways(uv);
        // The second derivatives of the first ones, which need third ones of the base
        let ranges = self.base.range();
        let bends = [0, 1].map(|k| {
            let Range { low, high, .. } = ranges[k];
            let step = 1e-5 * if (high - low).is_finite() { high - low } else { 1.0 };
            let there = |by: f64| {
                let mut to = uv;
                to[k] += by;
                self.ways(to).1
            };
            let (before, after) = (there(-step), there(step));
            [0, 1].map(|j| scale(sub(after[j], before[j]), 0.5 / step))
        });
        let duv = scale(add(bends[0][1], bends[1][0]), 0.5);
        SurfacePoint { point: add(at.point, scale(at.normal, self.by)), du, dv, duu: bends[0][0], duv, dvv: bends[1][1], normal: at.normal }
    }
}

/// `du × dv`. Where one of them is almost 0, it comes from two places at small parts of the range away, `nearby` one of which it asks for: as far
/// as the normal changes between those, it changes before.
fn normal_at([du, dv]: [Vector; 2], nearby: impl Fn(f64) -> [Vector; 2]) -> Vector {
    let normal = cross(du, dv);
    // Rounding leaves about this much of a zero.
    let is_good = |a: Vector, b: Vector| length(a) > 1e-9 * length(b);
    if is_good(normal, scale(du, length(du))) && is_good(normal, scale(dv, length(dv))) {
        return unit(normal).unwrap_or([0.0; 3]);
    }
    let [near, far] = [1e-6, 2e-6].map(nearby).map(|[du, dv]| unit(cross(du, dv)).unwrap_or([0.0; 3]));
    unit(sub(scale(near, 2.0), far)).unwrap_or(near)
}

/// How many of the samples that are nearer than those around them a search starts from
const STARTS: usize = 12;

fn squared(a: Vector, b: Vector) -> f64 {
    let gap = sub(a, b);
    dot(gap, gap)
}

impl Free {
    /// `closes` says in which parameters the surface comes back to where it started.
    pub fn new(spline: SplineSurface, closes: [bool; 2]) -> Free {
        let ends = spline.range();
        let range = [0, 1].map(|k| Range {
            low: ends[k][0],
            high: ends[k][1],
            period: if closes[k] { Some(ends[k][1] - ends[k][0]) } else { None },
        });
        let breaks = spline.breaks();
        let at = |k: usize, t: f64, other: f64| spline.at(if k == 0 { [t, other] } else { [other, t] });
        let inside = |k: usize| (0..=6).map(move |j| ends[k][0] + (ends[k][1] - ends[k][0]) * j as f64 / 6.0);
        let lines = [0, 1].map(|k| {
            // The most that the lines of this parameter, or the normals along them, turn between two values
            let turn = |a: f64, b: f64| {
                let ways = |t: f64, other: f64| {
                    let at = at(k, t, other);
                    [unit(at[1 + k]), unit(cross(at[1], at[2]))]
                };
                let turns = inside(1 - k).flat_map(|other| {
                    let (from, to) = (ways(a, other), ways(b, other));
                    [0, 1].map(|j| if let (Some(a), Some(b)) = (from[j], to[j]) { turn_between(a, b) } else { 0.0 })
                });
                turns.fold(0.0, f64::max)
            };
            let mut lines = refined(breaks[k].clone(), &turn);
            if closes[k] {
                lines.pop();
            }
            lines
        });
        // The mean step from a line to those beside it
        let step = |k: usize, i: usize| {
            let (from, to) = (i.max(1) - 1, (i + 1).min(lines[k].len() - 1));
            (lines[k][to] - lines[k][from]) / (to - from) as f64
        };
        let mut samples = Vec::with_capacity(lines[0].len() * lines[1].len());
        for (i, &u) in lines[0].iter().enumerate() {
            for (j, &v) in lines[1].iter().enumerate() {
                let [point, du, dv, ..] = spline.at([u, v]);
                samples.push(Sample { point, sides: [scale(du, step(0, i)), scale(dv, step(1, j))], radius: 0.0 });
            }
        }
        let blocks = blocks([lines[0].len(), lines[1].len()], &mut samples);
        Free { spline, range, lines: lines.map(Arc::new), samples: Arc::new(samples), blocks: Arc::new(blocks) }
    }

    fn wrapped(&self, uv: [f64; 2]) -> [f64; 2] {
        [0, 1].map(|k| {
            let Range { low, high, period } = self.range[k];
            match period {
                Some(period) if uv[k] < low || uv[k] > high => {
                    let t = uv[k] - ((uv[k] - low) / period).floor() * period;
                    if t >= low && t < high { t } else { low }
                }
                _ => uv[k],
            }
        })
    }

    fn within(&self, uv: [f64; 2]) -> [f64; 2] {
        let uv = self.wrapped(uv);
        [0, 1].map(|k| uv[k].max(self.range[k].low).min(self.range[k].high))
    }

    /// Beyond the ends of its ranges, the surface goes on along its tangents.
    fn at(&self, uv: [f64; 2]) -> SurfacePoint {
        let uv = self.wrapped(uv);
        let inside = self.within(uv);
        let [point, du, dv, duu, duv, dvv] = self.spline.at(inside);
        let point = add(point, add(scale(du, uv[0] - inside[0]), scale(dv, uv[1] - inside[1])));
        let normal = normal_at([du, dv], |far| {
            let beside = [0, 1].map(|k| {
                let Range { low, high, .. } = self.range[k];
                inside[k] + if inside[k] < (low + high) / 2.0 { far } else { -far } * (high - low)
            });
            let at = self.spline.at(beside);
            [at[1], at[2]]
        });
        SurfacePoint { point, du, dv, duu, duv, dvv, normal }
    }

    fn project(&self, point: Vector) -> OnSurface {
        let (rows, row) = (self.lines[0].len(), self.lines[1].len());
        // The best sample around leads to a point that is about as near as any, and that leaves out most others.
        let to_blocks: Vec<f64> = self.blocks.iter().map(|block| squared(block.centre, point)).collect();
        let nearest = (0..self.blocks.len()).min_by(|&a, &b| to_blocks[a].total_cmp(&to_blocks[b])).unwrap_or(0);
        let mut first = (f64::INFINITY, 0);
        let mut limit = f64::INFINITY;
        for place in self.blocks[nearest].places(row) {
            let [reach, own] = self.samples[place].reach(point);
            limit = limit.min(own);
            if reach < first.0 {
                first = (reach, place);
            }
        }
        let first = first.1;
        let mut best = self.descend(point, [self.lines[0][first / row], self.lines[1][first % row]]);
        let limit = limit.sqrt().min(best.distance);
        // Whether something within `radius` of a place can be nearer than `limit`
        let may_reach = |to: f64, radius: f64, limit: f64| to <= (limit + radius) * (limit + radius);
        // How near the tangent plane comes within the sample's part of the surface. The sample that is nearest itself can be
        // on the wrong side of a bend if the lines of the parameters aren't at right angles.
        let mut away: Vec<[[f64; 2]; BLOCK * BLOCK]> = Vec::new();
        let mut near: Vec<Option<usize>> = Vec::with_capacity(self.blocks.len());
        for (block, to) in self.blocks.iter().zip(to_blocks) {
            let is_near = may_reach(to, block.radius, limit);
            near.push(is_near.then_some(away.len()));
            if is_near {
                let mut found = [[f64::INFINITY; 2]; BLOCK * BLOCK];
                for place in block.places(row) {
                    let sample = &self.samples[place];
                    if may_reach(squared(sample.point, point), sample.radius, limit) {
                        found[place / row % BLOCK * BLOCK + place % row % BLOCK] = sample.reach(point);
                    }
                }
                away.push(found);
            }
        }
        let across = row.div_ceil(BLOCK);
        let away_from = |i: usize, j: usize| match near[i / BLOCK * across + j / BLOCK] {
            Some(k) => away[k][i % BLOCK * BLOCK + j % BLOCK],
            None => [f64::INFINITY; 2],
        };
        let mut starts: Vec<(f64, usize)> = Vec::new();
        for (block, _) in self.blocks.iter().zip(&near).filter(|(_, near)| near.is_some()) {
            for place in block.places(row) {
                let (i, j) = (place / row, place % row);
                let [here, there] = away_from(i, j);
                if there == f64::INFINITY || place == first {
                    continue;
                }
                if starts.len() == STARTS && here >= starts[STARTS - 1].0 {
                    continue;
                }
                let mut is_nearest = [true; 2];
                for i in i.max(1) - 1..(i + 2).min(rows) {
                    for j in j.max(1) - 1..(j + 2).min(row) {
                        let other = away_from(i, j);
                        is_nearest = [is_nearest[0] && other[0] >= here, is_nearest[1] && other[1] >= there];
                    }
                }
                if is_nearest[0] || is_nearest[1] {
                    starts.truncate(STARTS - 1);
                    let rank = starts.partition_point(|start| (start.0, start.1) < (here, place));
                    starts.insert(rank, (here, place));
                }
            }
        }
        for (reach, start) in starts {
            // The point is on the surface, and not where the others are.
            if best.distance * best.distance < 1e-12 * reach {
                break;
            }
            let sample = &self.samples[start];
            if !may_reach(squared(sample.point, point), sample.radius, best.distance) {
                continue;
            }
            let found = self.descend(point, [self.lines[0][start / row], self.lines[1][start % row]]);
            if found.distance < best.distance {
                best = found;
            }
        }
        best
    }

    fn descend(&self, point: Vector, start: [f64; 2]) -> OnSurface {
        let far = [0, 1].map(|k| self.range[k].high - self.range[k].low);
        let mut uv = start;
        let mut at = self.spline.at(uv);
        let mut gap = sub(at[0], point);
        for _ in 0..50 {
            let [_, du, dv, duu, duv, dvv] = at;
            let slope = [dot(gap, du), dot(gap, dv)];
            // A parameter at the end of its range that wants out stays.
            let stays = [0, 1].map(|k| {
                self.range[k].period.is_none() && (uv[k] <= self.range[k].low && slope[k] >= 0.0 || uv[k] >= self.range[k].high && slope[k] <= 0.0)
            });
            let (e, f, g) = (dot(du, du), dot(du, dv), dot(dv, dv));
            let bowl = [e + dot(gap, duu), f + dot(gap, duv), g + dot(gap, dvv)];
            let is_bowl = |[a, b, c]: [f64; 3]| a > 0.0 && c > 0.0 && a * c - b * b > 1e-9 * a * c;
            let step = |[a, b, c]: [f64; 3]| match stays {
                [true, true] => [0.0, 0.0],
                [true, false] => [0.0, -slope[1] / c],
                [false, true] => [-slope[0] / a, 0.0],
                _ => {
                    let size = a * c - b * b;
                    [(b * slope[1] - c * slope[0]) / size, (b * slope[0] - a * slope[1]) / size]
                }
            };
            // At a pole one of them is 0, and the least weight keeps the step finite.
            let least = 1e-12 * (e / (far[1] * far[1]) + g / (far[0] * far[0])) * far[0] * far[1];
            let flat = [e + least * far[1] / far[0], f, g + least * far[0] / far[1]];
            let is_newton = is_bowl(bowl);
            let step = if is_newton { step(bowl) } else { step(flat) };
            if !(step[0].is_finite() && step[1].is_finite()) {
                break;
            }
            // The distance can't show a gain below its own rounding. A shorter step gains less, so there is no use in trying one.
            let (gain, away) = (-(slope[0] * step[0] + slope[1] * step[1]), length(gap));
            let tries = if gain <= 1e-15 * away * (away + length(at[0])) { 1 } else { 30 };
            let mut part = 1.0;
            let mut next = None;
            for _ in 0..tries {
                let to = self.wrapped([0, 1].map(|k| {
                    let t = uv[k] + part * step[k];
                    if self.range[k].period.is_some() { t } else { t.max(self.range[k].low).min(self.range[k].high) }
                }));
                let there = self.spline.at(to);
                let left = sub(there[0], point);
                if dot(left, left) < dot(gap, gap) {
                    next = Some((to, there, left));
                    break;
                }
                part /= 2.0;
            }
            let Some((to, there, left)) = next else { break };
            let moved = [0, 1].map(|k| part * step[k].abs() / far[k]);
            (uv, at, gap) = (to, there, left);
            // Each of Newton's steps leaves about the square of what it corrected.
            if moved[0].max(moved[1]) < if is_newton && part == 1.0 { 1e-9 } else { 1e-15 } {
                break;
            }
        }
        OnSurface { uv, point: at[0], distance: length(gap) }
    }
}

/// How many lines of each parameter a block has
const BLOCK: usize = 4;

fn blocks([rows, row]: [usize; 2], samples: &mut [Sample]) -> Vec<Block> {
    let mut blocks = Vec::new();
    for first in (0..rows).step_by(BLOCK) {
        for second in (0..row).step_by(BLOCK) {
            let lines = [first..(first + BLOCK).min(rows), second..(second + BLOCK).min(row)];
            let centre = samples[(lines[0].start + lines[0].end) / 2 * row + (lines[1].start + lines[1].end) / 2].point;
            let mut block = Block { lines, centre, radius: 0.0 };
            let mut radius: f64 = 0.0;
            for place in block.places(row) {
                let (i, j) = (place / row, place % row);
                let sample = samples[place];
                // A sample stands for no more than what is between those around it.
                let mut part = 0.6 * (length(sample.sides[0]) + length(sample.sides[1]));
                for i in i.max(1) - 1..(i + 2).min(rows) {
                    for other in &samples[i * row + j.max(1) - 1..i * row + (j + 2).min(row)] {
                        part = part.max(distance(sample.point, other.point));
                    }
                }
                samples[place].radius = part;
                radius = radius.max(distance(sample.point, centre) + part);
            }
            block.radius = radius;
            blocks.push(block);
        }
    }
    blocks
}

impl Block {
    /// The numbers of its samples, if there are `row` along v
    fn places(&self, row: usize) -> impl Iterator<Item = usize> {
        let [first, second] = self.lines.clone();
        first.flat_map(move |i| second.clone().map(move |j| i * row + j))
    }
}

impl Sample {
    /// The squared distance from a point to the parallelogram that its two sides span to both sides of it, or almost, and that
    /// to the sample itself
    fn reach(&self, point: Vector) -> [f64; 2] {
        let gap = sub(self.point, point);
        let [a, b] = self.sides;
        let (e, f, g) = (dot(a, a), dot(a, b), dot(b, b));
        let (p, q) = (dot(gap, a), dot(gap, b));
        let size = e * g - f * f;
        let clamp = |x: f64| if x.is_finite() { x.max(-0.6).min(0.6) } else { 0.0 };
        let mut s = clamp((f * q - g * p) / size);
        let t = clamp(-(q + s * f) / g);
        s = clamp(-(p + t * f) / e);
        let left = add(gap, add(scale(a, s), scale(b, t)));
        [dot(left, left), dot(gap, gap)]
    }
}

impl Surface {
    /// A place on the axis that the surface turns around, whose z is the way of that axis
    pub fn axis(&self) -> Option<&Place> {
        match self {
            Surface::Basic(Basic { kind: Kind::Plane, .. }) => None,
            Surface::Basic(basic) => Some(&basic.place),
            Surface::Turned(turned) => Some(&turned.place),
            _ => None,
        }
    }

    pub fn at(&self, uv: [f64; 2]) -> SurfacePoint {
        match self {
            Surface::Basic(basic) => basic.at(uv),
            Surface::Fan(fan) => fan.at(uv),
            Surface::Turned(turned) => turned.at(uv),
            Surface::Swept(swept) => swept.at(uv),
            Surface::Free(free) => free.at(uv),
            Surface::Raised(raised) => raised.at(uv),
        }
    }

    pub fn project(&self, point: Vector) -> OnSurface {
        let uv = match self {
            Surface::Basic(basic) => return basic.project(point),
            Surface::Free(free) => return free.project(point),
            Surface::Fan(fan) => fan.project(point),
            Surface::Turned(turned) => turned.project(point),
            Surface::Swept(swept) => swept.project(point),
            Surface::Raised(raised) => raised.project(point),
        };
        let at = self.at(uv).point;
        OnSurface { uv, point: at, distance: distance(at, point) }
    }

    /// How far a point is from the surface, on its normal's side if positive, and the normal at the nearest place
    pub fn away(&self, point: Vector) -> (f64, Vector) {
        if let Surface::Basic(basic) = self {
            return basic.away(point);
        }
        let on = self.project(point);
        let normal = self.at(on.uv).normal;
        (if dot(sub(point, on.point), normal) < 0.0 { -on.distance } else { on.distance }, normal)
    }

    /// The nearest point to one that is about `close` away from the surface, near parameters that are known. This is much faster for a
    /// B-spline surface.
    pub fn project_near(&self, point: Vector, uv: [f64; 2], close: f64) -> OnSurface {
        if let Surface::Free(free) = self {
            let on = free.descend(point, free.within(uv));
            if on.distance <= close {
                return on;
            }
        }
        self.project(point)
    }

    /// How u and v of the nearest point change along a curve that moves by `first` and is `away` from that point, which is at `uv`. Where the
    /// surface ends, the nearest point stays at its end.
    pub fn moves(&self, uv: [f64; 2], at: &SurfacePoint, first: Vector, away: Vector) -> [f64; 2] {
        let ranges = self.range();
        let is_free = |k: usize| ranges[k].period.is_some() || (uv[k] > ranges[k].low && uv[k] < ranges[k].high);
        match [is_free(0), is_free(1)] {
            [true, true] => speed(at, first, away),
            [true, false] => [dot(first, at.du) / (dot(at.du, at.du) - dot(away, at.duu)), 0.0],
            [false, true] => [0.0, dot(first, at.dv) / (dot(at.dv, at.dv) - dot(away, at.dvv))],
            [false, false] => [0.0; 2],
        }
    }

    /// This surface moved along its normal by a distance, as one of the same kind where there is one. A surface that bends more than that
    /// folds, and nobody checks that here.
    pub fn raised(&self, by: f64) -> Surface {
        let basic = |basic: &Basic, kind: Kind| Surface::Basic(Basic { place: basic.place, kind });
        match self {
            Surface::Basic(of) => match of.kind {
                Kind::Plane => Surface::Basic(Basic { place: of.place.moved([0.0, 0.0, by]), kind: Kind::Plane }),
                Kind::Cylinder { radius } => basic(of, Kind::Cylinder { radius: radius + by }),
                Kind::Cone { radius, slope } => basic(of, Kind::Cone { radius: radius + by * (1.0 + slope * slope).sqrt(), slope }),
                Kind::Sphere { radius } => basic(of, Kind::Sphere { radius: radius + by }),
                Kind::Torus { major, minor } => basic(of, Kind::Torus { major, minor: minor + by }),
            },
            Surface::Fan(fan) => Surface::Fan(Fan { tip: fan.tip - fan.cos.signum() * by / fan.sin, ..*fan }),
            Surface::Raised(raised) if raised.by + by == 0.0 => raised.base.clone(),
            Surface::Raised(raised) => Surface::Raised(Box::new(Raised { base: raised.base.clone(), by: raised.by + by })),
            _ => Surface::Raised(Box::new(Raised { base: self.clone(), by })),
        }
    }

    /// Where the parameters run. Planes, cylinders, cones and swept surfaces never end, and a cone ends at its tip.
    pub fn range(&self) -> [Range; 2] {
        let turn = Range { low: 0.0, high: TAU, period: Some(TAU) };
        let free = Range { low: f64::NEG_INFINITY, high: f64::INFINITY, period: None };
        match self {
            Surface::Free(surface) => surface.range,
            Surface::Fan(_) => [free, free],
            Surface::Turned(turned) => [turn, turned.profile.range()],
            Surface::Swept(swept) => [swept.profile.range(), free],
            Surface::Raised(raised) => raised.base.range(),
            Surface::Basic(basic) => match basic.kind {
                Kind::Plane => [free, free],
                Kind::Cylinder { .. } => [turn, free],
                Kind::Cone { radius, slope } if slope > 0.0 => [turn, Range { low: -radius / slope, ..free }],
                Kind::Cone { radius, slope } if slope < 0.0 => [turn, Range { high: -radius / slope, ..free }],
                Kind::Cone { .. } => [turn, free],
                Kind::Sphere { .. } => [turn, Range { low: -TAU / 4.0, high: TAU / 4.0, period: None }],
                Kind::Torus { .. } => [turn, turn],
            },
        }
    }

    /// Values of each parameter between which the surface is smooth. None if it is smooth everywhere.
    pub fn breaks(&self) -> [Vec<f64>; 2] {
        match self {
            Surface::Free(free) => free.spline.breaks(),
            Surface::Turned(turned) => [Vec::new(), turned.profile.breaks()],
            Surface::Swept(swept) => [swept.profile.breaks(), Vec::new()],
            Surface::Raised(raised) => raised.base.breaks(),
            _ => [Vec::new(), Vec::new()],
        }
    }
}
