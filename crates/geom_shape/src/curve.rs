//! Lines, conics, B-splines and chains of them

use std::f64::consts::TAU;

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{CurvePoint, OnCurve, Range};

use crate::Place;
use crate::basic::angle_of;
use crate::spline::SplineCurve;

#[derive(Clone, Debug)]
pub enum Curve {
    /// `start + t * direction`
    Line { start: Vector, direction: Vector },
    /// In the place's x and y, with one radius along each. t is the angle for a circle.
    Ellipse { place: Place, radii: [f64; 2] },
    /// `radii[0] * cosh t` along x and `radii[1] * sinh t` along y
    Hyperbola { place: Place, radii: [f64; 2] },
    /// `focal * t²` along x and `2 * focal * t` along y
    Parabola { place: Place, focal: f64 },
    Spline(SplineCurve),
    /// Piece k runs from k to k + 1.
    Chain(Vec<Piece>),
}

/// A part of a curve, from one parameter to the other, which may be the lesser one
#[derive(Clone, Debug)]
pub struct Piece {
    pub curve: Curve,
    pub ends: [f64; 2],
}

/// The most that a curve turns between two samples
const TURN: f64 = 15.0 * TAU / 360.0;

/// The most samples of one path or one parameter, where a corner would take any number
const SAMPLES: usize = 400;

impl Curve {
    /// Where the curve is defined. Lines, parabolas and hyperbolas never end.
    pub fn range(&self) -> [f64; 2] {
        match self {
            Curve::Line { .. } | Curve::Hyperbola { .. } | Curve::Parabola { .. } => [f64::NEG_INFINITY, f64::INFINITY],
            Curve::Ellipse { .. } => [0.0, TAU],
            Curve::Spline(spline) => spline.range(),
            Curve::Chain(pieces) => [0.0, pieces.len() as f64],
        }
    }

    /// Parameters within a range between which the curve is smooth, with the ends of the range
    pub fn breaks(&self, range: [f64; 2]) -> Vec<f64> {
        let inner = match self {
            Curve::Spline(spline) => spline.breaks(),
            Curve::Chain(pieces) => {
                let of_piece = |(k, piece): (usize, &Piece)| {
                    let [from, to] = piece.ends;
                    let within = piece.curve.breaks([from.min(to), from.max(to)]);
                    within.into_iter().map(|t| k as f64 + (t - from) / (to - from)).collect::<Vec<f64>>()
                };
                let mut all: Vec<f64> = pieces.iter().enumerate().flat_map(of_piece).collect();
                all.sort_by(f64::total_cmp);
                all.dedup_by(|a, b| *a - *b < 1e-12);
                all
            }
            _ => Vec::new(),
        };
        let [low, high] = range;
        let room = 1e-12 * (high - low);
        let inner = inner.into_iter().filter(|&t| t > low + room && t < high - room);
        [low].into_iter().chain(inner).chain([high]).collect()
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        let in_plane = |place: &Place, at: [f64; 2], first: [f64; 2], second: [f64; 2]| CurvePoint {
            point: place.point([at[0], at[1], 0.0]),
            first: place.direction([first[0], first[1], 0.0]),
            second: place.direction([second[0], second[1], 0.0]),
        };
        match self {
            Curve::Line { start, direction } => {
                CurvePoint { point: add(*start, scale(*direction, t)), first: *direction, second: [0.0; 3] }
            }
            Curve::Ellipse { place, radii: [a, b] } => {
                let (s, c) = (t.sin(), t.cos());
                in_plane(place, [a * c, b * s], [-a * s, b * c], [-a * c, -b * s])
            }
            Curve::Hyperbola { place, radii: [a, b] } => {
                let (s, c) = ((t.exp() - (-t).exp()) / 2.0, (t.exp() + (-t).exp()) / 2.0);
                in_plane(place, [a * c, b * s], [a * s, b * c], [a * c, b * s])
            }
            Curve::Parabola { place, focal } => {
                in_plane(place, [focal * t * t, 2.0 * focal * t], [2.0 * focal * t, 2.0 * focal], [2.0 * focal, 0.0])
            }
            Curve::Spline(spline) => {
                let [low, high] = spline.range();
                let inside = t.max(low).min(high);
                let [point, first, second] = spline.at(inside);
                if inside == t {
                    return CurvePoint { point, first, second };
                }
                CurvePoint { point: add(point, scale(first, t - inside)), first, second: [0.0; 3] }
            }
            Curve::Chain(pieces) => {
                let k = (t.max(0.0) as usize).min(pieces.len() - 1);
                let Piece { curve, ends: [from, to] } = &pieces[k];
                let speed = to - from;
                let at = curve.at(from + (t - k as f64) * speed);
                CurvePoint { point: at.point, first: scale(at.first, speed), second: scale(at.second, speed * speed) }
            }
        }
    }

    /// After a change that keeps the form of all lengths, which `to` applies to points and `size` to lengths
    pub fn moved(&self, to: &Place, size: f64) -> Curve {
        let place = |place: &Place| Place {
            origin: to.point(scale(place.origin, size)),
            x: to.direction(place.x),
            y: to.direction(place.y),
            z: to.direction(place.z),
        };
        match self {
            Curve::Line { start, direction } => {
                Curve::Line { start: to.point(scale(*start, size)), direction: to.direction(scale(*direction, size)) }
            }
            Curve::Ellipse { place: old, radii } => Curve::Ellipse { place: place(old), radii: radii.map(|r| r * size) },
            Curve::Hyperbola { place: old, radii } => Curve::Hyperbola { place: place(old), radii: radii.map(|r| r * size) },
            Curve::Parabola { place: old, focal } => Curve::Parabola { place: place(old), focal: focal * size },
            Curve::Spline(spline) => Curve::Spline(spline.map(|point| to.point(scale(point, size)))),
            Curve::Chain(pieces) => {
                let piece = |piece: &Piece| Piece { curve: piece.curve.moved(to, size), ends: piece.ends };
                Curve::Chain(pieces.iter().map(piece).collect())
            }
        }
    }
}

pub(crate) fn turn_between(a: Vector, b: Vector) -> f64 {
    length(cross(a, b)).atan2(dot(a, b))
}

/// Halves each step until the turn along it, and along both of its halves, is small. The first steps are cut in four, so that
/// nothing that bends there and back looks straight.
pub(crate) fn refined(breaks: Vec<f64>, turn: &dyn Fn(f64, f64) -> f64) -> Vec<f64> {
    let mut samples = vec![breaks[0]];
    let least = (breaks[breaks.len() - 1] - breaks[0]) / SAMPLES as f64;
    for pair in breaks.windows(2) {
        let step = (pair[1] - pair[0]) / 4.0;
        // The next step to look at is the last one of these.
        let mut ends: Vec<f64> = (1..=4).rev().map(|k| if k == 4 { pair[1] } else { pair[0] + k as f64 * step }).collect();
        while let Some(&end) = ends.last() {
            let start = samples[samples.len() - 1];
            let middle = (start + end) / 2.0;
            let is_straight = turn(start, end) <= TURN && turn(start, middle) <= TURN && turn(middle, end) <= TURN;
            if is_straight || end - start < 2.0 * least {
                samples.push(end);
                ends.pop();
            } else {
                ends.push(middle);
            }
        }
    }
    samples
}

/// What counts for the distance from a curve
#[derive(Clone, Copy, Debug)]
pub(crate) enum Seen {
    All,
    /// All but the part along this direction, which has length 1
    Along(Vector),
    /// The distance from this place's z, and the height, as x and z
    Around(Place),
}

impl Seen {
    pub fn point(&self, point: Vector) -> Vector {
        match self {
            Seen::All => point,
            Seen::Along(way) => sub(point, scale(*way, dot(point, *way))),
            Seen::Around(place) => {
                let [x, y, z] = place.local(point);
                [(x * x + y * y).sqrt(), 0.0, z]
            }
        }
    }

    fn curve_point(&self, at: CurvePoint) -> CurvePoint {
        match self {
            Seen::All => at,
            Seen::Along(_) => CurvePoint { point: self.point(at.point), first: self.point(at.first), second: self.point(at.second) },
            Seen::Around(place) => {
                let [x, y, z] = place.local(at.point);
                let axes = |way: Vector| [dot(way, place.x), dot(way, place.y), dot(way, place.z)];
                let (first, second) = (axes(at.first), axes(at.second));
                let r = (x * x + y * y).sqrt();
                let speed = first[0] * first[0] + first[1] * first[1];
                // On the axis, the distance grows as fast as the point moves sideways.
                let slope = if r > 0.0 { (x * first[0] + y * first[1]) / r } else { speed.sqrt() };
                let bend = if r > 0.0 { (speed + x * second[0] + y * second[1] - slope * slope) / r } else { 0.0 };
                CurvePoint { point: [r, 0.0, z], first: [slope, 0.0, first[2]], second: [bend, 0.0, second[2]] }
            }
        }
    }
}

/// A stretch of a curve, with the samples from which the search for a nearest point starts
#[derive(Clone, Debug)]
pub struct Path {
    pub curve: Curve,
    range: Range,
    seen: Seen,
    /// As seen
    samples: Vec<(f64, Vector)>,
    /// The samples at corners
    corners: Vec<usize>,
}

impl Path {
    /// If it closes, the parameter may run past the ends of the range.
    pub fn new(curve: Curve, range: [f64; 2], closes: bool) -> Path {
        Path::seen(curve, range, closes, Seen::All)
    }

    pub(crate) fn seen(curve: Curve, range: [f64; 2], closes: bool, seen: Seen) -> Path {
        let [low, high] = range;
        let period = if closes { Some(high - low) } else { None };
        let mut path = Path { curve, range: Range { low, high, period }, seen, samples: Vec::new(), corners: Vec::new() };
        if path.has_formula() {
            return path;
        }
        let way = |t: f64| unit(path.seen_at(t).first);
        let turn = |a: Option<Vector>, b: Option<Vector>| if let (Some(a), Some(b)) = (a, b) { turn_between(a, b) } else { 0.0 };
        let breaks = path.curve.breaks(range);
        let mut samples = refined(breaks.clone(), &|a, b| turn(way(a), way(b)));
        if closes {
            samples.pop();
        }
        let is_corner = |t: f64| {
            let step = 1e-7 * (high - low);
            turn(way(if t == low { high - step } else { t - step }), way(t + step)) > 1e-3
        };
        let is_break = |t: f64| breaks[if closes { 0 } else { 1 }..breaks.len() - 1].contains(&t);
        path.corners = (0..samples.len()).filter(|&k| is_break(samples[k]) && is_corner(samples[k])).collect();
        path.samples = samples.iter().map(|&t| (t, path.seen_at(t).point)).collect();
        path
    }

    fn has_formula(&self) -> bool {
        matches!((&self.curve, self.seen), (Curve::Line { .. }, Seen::All)) || self.is_circle()
    }

    fn is_circle(&self) -> bool {
        matches!((&self.curve, self.seen), (Curve::Ellipse { radii: [a, b], .. }, Seen::All) if a == b)
    }

    fn seen_at(&self, t: f64) -> CurvePoint {
        self.seen.curve_point(self.at(t))
    }

    pub fn range(&self) -> Range {
        self.range
    }

    /// From one end to the other, close enough to draw it with straight lines
    pub fn parameters(&self) -> Vec<f64> {
        let Range { low, high, period } = self.range;
        let mut parameters: Vec<f64> = self.samples.iter().map(|sample| sample.0).collect();
        if parameters.is_empty() {
            // A line needs few, and an arc one for every sixteenth of a turn.
            let count = if let Curve::Line { .. } = self.curve { 4 } else { ((high - low) / (TAU / 16.0)).ceil().max(4.0) as usize };
            return (0..=count).map(|k| if k == count { high } else { low + (high - low) * k as f64 / count as f64 }).collect();
        }
        if period.is_some() {
            parameters.push(high);
        }
        parameters
    }

    /// Parameters between which it is smooth, with the ends
    pub fn breaks(&self) -> Vec<f64> {
        self.curve.breaks([self.range.low, self.range.high])
    }

    /// A parameter in the range that means the same point
    fn wrapped(&self, t: f64) -> f64 {
        let Some(period) = self.range.period else { return t };
        let turns = ((t - self.range.low) / period).floor();
        // Rounding may take it past an end.
        let t = t - turns * period;
        if t >= self.range.low && t < self.range.high { t } else { self.range.low }
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        // An ellipse repeats itself, and a spline or a chain doesn't.
        match self.curve {
            Curve::Spline(_) | Curve::Chain(_) if t < self.range.low || t > self.range.high => self.curve.at(self.wrapped(t)),
            _ => self.curve.at(t),
        }
    }

    pub fn project(&self, point: Vector) -> OnCurve {
        let t = self.nearest(self.seen.point(point));
        let at = self.at(t).point;
        OnCurve { t, point: at, distance: distance(at, point) }
    }

    /// `point` as it is seen
    pub(crate) fn nearest(&self, point: Vector) -> f64 {
        let Range { low, high, period } = self.range;
        let away = |t: f64| distance(self.seen_at(t).point, point);
        let nearer = |a: f64, b: f64| if away(b) < away(a) { b } else { a };
        match &self.curve {
            Curve::Line { start, direction } if self.has_formula() => {
                (dot(sub(point, *start), *direction) / dot(*direction, *direction)).max(low).min(high)
            }
            Curve::Ellipse { place, .. } if self.is_circle() => {
                let [x, y, _] = place.local(point);
                // The turn in which the range starts, or the one after it
                let t = low + (angle_of(x, y) - low).rem_euclid(TAU);
                if t <= high { t } else { nearer(low, high) }
            }
            _ => {
                let count = self.samples.len();
                let gaps: Vec<f64> = self.samples.iter().map(|sample| distance(sample.1, point)).collect();
                let (mut best, mut least) = (low, f64::INFINITY);
                for k in 0..count {
                    let before = if k > 0 { Some(k - 1) } else { period.map(|_| count - 1) };
                    let after = if k + 1 < count { Some(k + 1) } else { period.map(|_| 0) };
                    let is_least = !([before, after].iter().flatten().any(|&other| gaps[other] < gaps[k]));
                    if !is_least && !self.corners.contains(&k) {
                        continue;
                    }
                    let t = self.samples[k].0;
                    if gaps[k] < least {
                        (best, least) = (t, gaps[k]);
                    }
                    // At a corner, the distance may fall on both sides.
                    for (other, sign) in [(before, -1.0), (after, 1.0)] {
                        let Some(other) = other else { continue };
                        let gap = (self.samples[other].0 - t).abs();
                        let gap = period.map_or(gap, |period| gap.min(period - gap));
                        let found = self.wrapped(self.descend(point, [t, t + sign * gap]));
                        let left = away(found);
                        if left < least {
                            (best, least) = (found, left);
                        }
                    }
                }
                best
            }
        }
    }

    /// Newton's steps for the zero of the distance's slope between two parameters, and halves where they lead out
    fn descend(&self, point: Vector, ends: [f64; 2]) -> f64 {
        let (mut low, mut high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        let mut t = (low + high) / 2.0;
        let tiny = 1e-16 * (self.range.high - self.range.low);
        for _ in 0..60 {
            let at = self.seen_at(t);
            let gap = sub(at.point, point);
            let (slope, bend) = (dot(gap, at.first), dot(at.first, at.first) + dot(gap, at.second));
            if slope > 0.0 { high = high.min(t) } else { low = low.max(t) }
            let newton = t - slope / bend;
            let next = if bend > 0.0 && newton >= low && newton <= high { newton } else { (low + high) / 2.0 };
            let moved = (next - t).abs();
            t = next;
            if moved <= tiny {
                break;
            }
        }
        t
    }
}
