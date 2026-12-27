//! Where two edges on one surface meet

use geom_api::vector::{Vector, cross, distance, dot, sub};
use geom_shape::{Path, Surface};

/// Pieces of an edge get no shorter than this part of it.
const FINE: f64 = 1.0 / 8192.0;

/// A piece that is shorter than this part of the edge and has its ends on both sides of the other one crosses it once.
const PLAIN: f64 = 1.0 / 128.0;

/// Edges that touch are within the tolerance of each other for up to this part of the shorter one.
const BESIDE: f64 = 0.1;

/// Edges that leave a common end at a tangent, as a straight one and an arc do, may be within the tolerance of each other for this part of the shorter one, if they are
/// `OPEN` tolerances apart somewhere.
const CUSP: f64 = 0.5;
const OPEN: f64 = 100.0;

/// Where edges are within the tolerance of each other for longer than that and part then, they are cut within this many tolerances of each other.
const PARTS_AT: f64 = 0.9;

/// Edges run beside each other only for more than this many times the distance between them. Otherwise they meet at an angle, and are short.
const FLAT: f64 = 10.0;

/// Edges that run beside each other within this many tolerances leave a strip that nobody wants to mesh.
const STRIP: f64 = 10.0;

/// A place on an edge, seen from the other one
#[derive(Clone, Copy)]
struct Place {
    t: f64,
    at: Vector,
    /// How far it is from the other edge, and to its left if positive
    away: f64,
    /// Whether the nearest place there is one of its ends
    is_beyond: bool,
}

struct Pair<'a> {
    path: &'a Path,
    other: &'a Path,
    surface: &'a Surface,
}

impl Pair<'_> {
    fn place(&self, t: f64) -> Place {
        let at = self.path.point(t);
        let on = self.other.project(at);
        let range = self.other.range();
        let left = cross(self.surface.at(self.surface.project(on.point).uv).normal, self.other.at(on.t).first);
        let away = if dot(sub(at, on.point), left) < 0.0 { -on.distance } else { on.distance };
        Place { t, at, away, is_beyond: range.period.is_none() && !(on.t > range.low && on.t < range.high) }
    }

    /// The place between two others that is nearest to the other edge
    fn nearest(&self, mut low: f64, mut high: f64) -> Place {
        const GOLDEN: f64 = 0.618_033_988_749_894_8;
        for _ in 0..60 {
            let [a, b] = [high - GOLDEN * (high - low), low + GOLDEN * (high - low)];
            if self.place(a).away.abs() <= self.place(b).away.abs() { high = b } else { low = a }
        }
        self.place((low + high) / 2.0)
    }

    /// Where the edge leaves the other one on the way between two parameters, if it is no further than the tolerance away from it until then
    fn parting(&self, from: f64, to: f64, near: f64) -> Option<Place> {
        const PLACES: usize = 64;
        let at = |k: usize| from + (to - from) * k as f64 / PLACES as f64;
        let is_on = |t: f64| self.place(t).away.abs() <= PARTS_AT * near;
        let first = (1..=PLACES).find(|&k| !is_on(at(k)))?;
        let (mut on, mut off) = (at(first - 1), at(first));
        for _ in 0..40 {
            let half = (on + off) / 2.0;
            if is_on(half) { on = half } else { off = half }
        }
        // It doesn't come back.
        let is_gone = (first..=PLACES).all(|k| !is_on(at(k)));
        is_gone.then(|| self.place(on))
    }
}

/// The places at which two edges cross or touch, away from ends that lie on the other one. Both are on a surface. If they run beside each
/// other with next to nothing between them, that is refused with a place and how far apart they are around it, and with a place alone if an edge jumps there.
pub fn meetings(edges: [&Path; 2], surface: &Surface, near: f64) -> Result<Vec<Vector>, (Vector, Option<f64>)> {
    let long = edges.map(|path| path.points().windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>());
    // The shorter one is followed, or it might slip through between two places of the longer one.
    let (path, other, whole) = if long[0] <= long[1] { (edges[0], edges[1], long[0]) } else { (edges[1], edges[0], long[1]) };
    let pair = Pair { path, other, surface };
    let range = path.range();
    let wide = range.high - range.low;
    let mut ends = [range.low, range.high];
    let mut partings: Vec<Vector> = Vec::new();
    if range.period.is_none() {
        let mut most = None;
        for (side, end) in ends.iter_mut().enumerate() {
            let sign = if side == 0 { 1.0 } else { -1.0 };
            if pair.place(*end).away.abs() > 2.0 * near {
                continue;
            }
            let mut by = FINE * wide;
            while pair.place(*end + sign * by).away.abs() <= 4.0 * near {
                by *= 2.0;
                if by >= wide {
                    // All of it is there.
                    return Ok(partings);
                }
                if by > BESIDE * wide && by * whole / wide > FLAT * 4.0 * near {
                    let is_open = || path.parameters().into_iter().any(|t| pair.place(t).away.abs() > OPEN * near);
                    if by > *most.get_or_insert_with(|| if is_open() { CUSP } else { BESIDE }) * wide {
                        // They are one for a while, and part then.
                        let to = if side == 0 { range.high } else { range.low };
                        let Some(parting) = pair.parting(*end, to, near).filter(|_| is_open()) else {
                            return Err((pair.path.point(*end), Some(pair.place(*end + sign * by).away.abs())));
                        };
                        partings.push(parting.at);
                        by = (parting.t - *end).abs();
                        while by < wide && pair.place(*end + sign * by).away.abs() <= 4.0 * near {
                            by += 0.01 * wide;
                        }
                        break;
                    }
                }
            }
            *end += sign * by;
        }
        if ends[0] >= ends[1] {
            return Ok(partings);
        }
    }
    let is_clear = |place: &Place| place.away.abs() > 2.0 * near;
    let mut stops = vec![pair.place(ends[0])];
    stops.extend(path.parameters().into_iter().filter(|&t| t > ends[0] && t < ends[1]).map(|t| pair.place(t)).filter(is_clear));
    stops.push(pair.place(ends[1]));
    let mut todo: Vec<[Place; 2]> = stops.windows(2).rev().map(|pair| [pair[0], pair[1]]).collect();
    let mut found: Vec<Vector> = partings;
    let mut touches: Vec<[f64; 2]> = Vec::new();
    while let Some([a, b]) = todo.pop() {
        // A piece turns little, so the way along it is about the straight one.
        let long = 1.05 * distance(a.at, b.at);
        if a.away.abs() + b.away.abs() >= long && long > 0.0 {
            continue;
        }
        let is_through = (a.away < 0.0) != (b.away < 0.0) && !a.is_beyond && !b.is_beyond;
        if is_through && long <= PLAIN * whole && is_clear(&a) && is_clear(&b) {
            let (mut low, mut high) = (a, b);
            for _ in 0..200 {
                let t = (low.t + high.t) / 2.0;
                if t <= low.t || t >= high.t {
                    break;
                }
                let at = pair.place(t);
                if (at.away < 0.0) == (low.away < 0.0) { low = at } else { high = at }
            }
            found.push(pair.place((low.t + high.t) / 2.0).at);
            continue;
        }
        if long <= FINE * whole {
            if a.away.abs().min(b.away.abs()) <= STRIP * near {
                touches.push([a.t, b.t]);
            }
            continue;
        }
        let half = [0.5, 0.47, 0.54, 0.43].map(|part| pair.place(a.t + part * (b.t - a.t))).into_iter().find(is_clear);
        let half = half.unwrap_or_else(|| pair.place((a.t + b.t) / 2.0));
        // No place is between them, and they are still apart.
        if !(half.t > a.t && half.t < b.t) {
            return Err((a.at, None));
        }
        todo.push([half, b]);
        todo.push([a, half]);
    }
    // Pieces beside each other are at one touch.
    touches.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut stretches: Vec<[f64; 2]> = Vec::new();
    for [low, high] in touches {
        match stretches.last_mut() {
            Some(last) if low <= last[1] => last[1] = last[1].max(high),
            _ => stretches.push([low, high]),
        }
    }
    let apart = 4.0 * FINE * whole;
    for [low, high] in stretches {
        let nearest = pair.nearest(low, high);
        if high - low > BESIDE * wide && (high - low) * whole / wide > FLAT * STRIP * near {
            // The same between two places at which they part
            let partings = [low, high].map(|to| pair.parting(nearest.t, to, near));
            let ([Some(one), Some(other)], true) = (partings, nearest.away.abs() <= PARTS_AT * near) else {
                return Err((nearest.at, Some([low, high].map(|t| pair.place(t).away.abs()).into_iter().fold(nearest.away.abs(), f64::max))));
            };
            found.extend([one.at, other.at]);
            continue;
        }
        // The start of a closed edge is met from both sides.
        if nearest.away.abs() <= near && !found.iter().any(|&other| distance(other, nearest.at) <= apart) {
            found.push(nearest.at);
        }
    }
    Ok(found)
}
