//! Lines, conics, B-splines and chains of them

use std::f64::consts::TAU;
use std::sync::Arc;

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{CurvePoint, OnCurve, Range};

use crate::Place;
use crate::basic::angle_of;
use crate::crossing::{Crossing, Onto, Straight};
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
    /// Where two surfaces meet
    Crossing(Box<Crossing>),
    /// Straight in the parameters of a surface
    Straight(Box<Straight>),
    /// The points of a surface nearest to another curve
    Onto(Box<Onto>),
}

/// A part of a curve, from one parameter to the other, which may be the lesser one
#[derive(Clone, Debug)]
pub struct Piece {
    pub curve: Curve,
    pub ends: [f64; 2],
}

impl Piece {
    /// This piece and the next one as one, if both are parts of one line or circle and run on
    fn with(&self, next: &Piece) -> Option<Piece> {
        let [start, middle, after, end] = [(self, 0), (self, 1), (next, 0), (next, 1)].map(|(piece, end)| piece.curve.at(piece.ends[end]).point);
        let ways = [(self, 1), (next, 0)].map(|(piece, end)| {
            let first = piece.curve.at(piece.ends[end]).first;
            unit(if piece.ends[1] < piece.ends[0] { scale(first, -1.0) } else { first })
        });
        let size = distance(start, middle) + distance(after, end);
        let is_one = distance(middle, after) <= 1e-9 * size && matches!(ways, [Some(a), Some(b)] if distance(a, b) < 1e-7);
        match (&self.curve, &next.curve) {
            (Curve::Line { .. }, Curve::Line { .. }) if is_one => {
                Some(Piece { curve: Curve::Line { start, direction: sub(end, start) }, ends: [0.0, 1.0] })
            }
            (Curve::Ellipse { place, radii: [a, b] }, Curve::Ellipse { place: other, radii: [c, d] }) => {
                let is_same = a == b && c == d && (a - c).abs() <= 1e-9 * a && distance(place.origin, other.origin) <= 1e-9 * a;
                let turn = (self.ends[1] - self.ends[0]).abs() + (next.ends[1] - next.ends[0]).abs();
                if !(is_same && is_one && turn <= TAU + 1e-9) {
                    return None;
                }
                // The angle grows along it from here on.
                let is_forward = self.ends[0] < self.ends[1];
                let sign = if is_forward { 1.0 } else { -1.0 };
                let place = Place { y: scale(place.y, sign), z: scale(place.z, sign), ..*place };
                let from = sign * self.ends[0];
                // Back at the start after a whole turn, whatever rounding says
                let to = from + if (turn - TAU).abs() < 1e-9 { TAU } else { turn };
                Some(Piece { curve: Curve::Ellipse { place, radii: [*a, *b] }, ends: [from, to] })
            }
            _ => None,
        }
    }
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
            Curve::Crossing(crossing) => crossing.range,
            Curve::Straight(_) => [0.0, 1.0],
            Curve::Onto(onto) => onto.curve.range(),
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
            Curve::Crossing(crossing) => crossing.guide.breaks(range),
            Curve::Onto(onto) => onto.curve.breaks(range),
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
            Curve::Crossing(crossing) => crossing.at(t),
            Curve::Straight(straight) => straight.at(t),
            Curve::Onto(onto) => onto.at(t),
        }
    }

    /// The same point as that of `at`, which takes a third of the time where derivatives come from more points
    pub fn point(&self, t: f64) -> Vector {
        match self {
            Curve::Crossing(crossing) => crossing.point(t),
            Curve::Onto(onto) => onto.point(t),
            Curve::Chain(pieces) => {
                let k = (t.max(0.0) as usize).min(pieces.len() - 1);
                let Piece { curve, ends: [from, to] } = &pieces[k];
                curve.point(from + (t - k as f64) * (to - from))
            }
            _ => self.at(t).point,
        }
    }

    /// After a change that keeps the form of all lengths, which `to` applies to points and `size` to lengths. Curves that surfaces define
    /// come from our own changes, later than this.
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
            Curve::Crossing(_) | Curve::Straight(_) | Curve::Onto(_) => unreachable!("no file holds such a curve"),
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
    curve: Curve,
    range: Range,
    seen: Seen,
    /// As seen
    samples: Arc<Vec<(f64, Vector)>>,
    /// The samples at corners
    corners: Vec<usize>,
}

/// How often `spline` cuts a piece in half
const HALVINGS: usize = 7;

/// The control points of degree 5 between two ends, each with its place, its direction and its bend. The parameter is about the length.
pub fn bezier([a, b]: [[Vector; 3]; 2], long: f64) -> [Vector; 6] {
    let beside = |[at, along, bend]: [Vector; 3], long: f64| {
        [add(at, scale(along, long / 5.0)), add(at, add(scale(along, 0.4 * long), scale(bend, long * long / 20.0)))]
    };
    let ([one, two], [four, three]) = (beside(a, long), beside(b, -long));
    [a[0], one, two, three, four, b[0]]
}

/// A point of such a piece, by the part of its parameters before it
pub fn along_bezier(mut points: [Vector; 6], part: f64) -> Vector {
    for count in (1..6).rev() {
        for k in 0..count {
            points[k] = add(scale(points[k], 1.0 - part), scale(points[k + 1], part));
        }
    }
    points[0]
}

impl Path {
    /// If it closes, the parameter may run past the ends of the range.
    pub fn new(curve: Curve, range: [f64; 2], closes: bool) -> Path {
        Path::seen(curve, range, closes, Seen::All)
    }

    /// The part from one parameter to a greater one. On a path that closes, it may go on past the end by up to a turn.
    pub fn part(&self, from: f64, to: f64) -> Path {
        let Range { low, high, period } = self.range;
        let (Some(period), Curve::Spline(_) | Curve::Chain(_)) = (period, &self.curve) else {
            return Path::new(self.curve.clone(), [from, to], false);
        };
        let turns = ((from - low) / period).floor();
        let (from, to) = (from - turns * period, to - turns * period);
        if to <= high {
            return Path::new(self.curve.clone(), [from, to], false);
        }
        let piece = |ends: [f64; 2]| Piece { curve: self.curve.clone(), ends };
        Path::new(Curve::Chain(vec![piece([from, high]), piece([low, to - period])]), [0.0, 2.0], false)
    }

    /// A closed path that starts and ends at another place
    pub fn starting_at(&self, t: f64) -> Path {
        let part = self.part(t, t + self.range.period.unwrap_or(0.0));
        Path::new(part.curve, [part.range.low, part.range.high], true)
    }

    /// One path along several, each of which may run backwards. Pieces of one line or circle become one piece again.
    pub fn joined(parts: &[(&Path, bool)], closes: bool) -> Path {
        let mut pieces: Vec<Piece> = Vec::new();
        for (path, is_forward) in parts {
            let mut own = path.pieces();
            if !is_forward {
                own.reverse();
                own.iter_mut().for_each(|piece| piece.ends = [piece.ends[1], piece.ends[0]]);
            }
            for piece in own {
                match pieces.last().and_then(|last| last.with(&piece)) {
                    Some(both) => *pieces.last_mut().expect("there is one") = both,
                    None => pieces.push(piece),
                }
            }
        }
        if let [Piece { curve, ends: [from, to] }] = &pieces[..] {
            if from < to {
                return Path::new(curve.clone(), [*from, *to], closes);
            }
        }
        let count = pieces.len() as f64;
        Path::new(Curve::Chain(pieces), [0.0, count], closes)
    }

    fn pieces(&self) -> Vec<Piece> {
        let Range { low, high, .. } = self.range;
        let Curve::Chain(pieces) = &self.curve else { return vec![Piece { curve: self.curve.clone(), ends: [low, high] }] };
        let within = |(k, piece): (usize, &Piece)| {
            let [from, to] = piece.ends;
            let [start, end] = [low - k as f64, high - k as f64].map(|t| t.max(0.0).min(1.0));
            let at = |t: f64| if t == 0.0 { from } else if t == 1.0 { to } else { from + t * (to - from) };
            (end > start).then(|| Piece { curve: piece.curve.clone(), ends: [at(start), at(end)] })
        };
        pieces.iter().enumerate().filter_map(within).collect()
    }

    pub(crate) fn seen(curve: Curve, range: [f64; 2], closes: bool, seen: Seen) -> Path {
        let [low, high] = range;
        let period = if closes { Some(high - low) } else { None };
        let mut path = Path { curve, range: Range { low, high, period }, seen, samples: Arc::new(Vec::new()), corners: Vec::new() };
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
        path.samples = Arc::new(samples.iter().map(|&t| (t, path.seen.point(path.point(t)))).collect());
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

    pub fn curve(&self) -> &Curve {
        &self.curve
    }

    pub fn range(&self) -> Range {
        self.range
    }

    /// The same points as a line or a circle, if it is one up to a distance. The parameter is another one, and the way stays.
    pub fn plain(&self, near: f64) -> Option<Path> {
        if matches!(self.curve, Curve::Line { .. }) || self.is_circle() {
            return Some(self.clone());
        }
        let Range { low, high, period } = self.range;
        let place = |k: usize| self.point(low + (high - low) * k as f64 / 24.0);
        let points: Vec<Vector> = (0..=24).map(place).collect();
        let (start, end) = (points[0], points[24]);
        let fits = |path: &Path| points.iter().all(|&point| path.project(point).distance <= near);
        if period.is_none() {
            let line = Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false);
            if fits(&line) {
                return (distance(start, end) > near).then_some(line);
            }
        }
        // The circle through three of them: from the first, the centre is at the same distance as from the two others.
        let (a, b) = (sub(points[8], start), sub(points[16], start));
        let z = cross(a, b);
        let size = 2.0 * dot(z, z);
        if !(size > 0.0) {
            return None;
        }
        let to_centre = scale(add(scale(cross(b, z), dot(a, a)), scale(cross(z, a), dot(b, b))), 1.0 / size);
        let centre = add(start, to_centre);
        let place = Place::along(centre, z, sub(start, centre))?;
        let turned = |point: Vector| {
            let [x, y, _] = place.local(point);
            y.atan2(x).rem_euclid(TAU)
        };
        let turn = if period.is_some() { TAU } else { turned(end) };
        // It has to go on from each point to the next.
        let turns: Vec<f64> = points[1..24].iter().map(|&point| turned(point)).collect();
        if !turns.windows(2).all(|pair| pair[0] < pair[1]) || turns[22] > turn {
            return None;
        }
        let circle = Path::new(Curve::Ellipse { place, radii: [length(to_centre); 2] }, [0.0, turn], period.is_some());
        fits(&circle).then_some(circle)
    }

    /// The same points as a spline, up to a distance. A crossing of two surfaces takes a search for each point, and this takes none. The new
    /// parameter is the length from the start, so it doesn't matter how evenly the old one runs. Each piece is of degree 5 and has the place,
    /// the direction and the bend of the path at its ends. None if it takes too many pieces, as at a corner
    pub fn spline(&self, near: f64) -> Option<Path> {
        let Range { low, high, period } = self.range;
        let end_at = |t: f64| {
            let on = self.at(t);
            // How fast the parameter runs may jump at a break, and the direction doesn't.
            let [before, after] = [-1e-5, 1e-5].map(|by| self.at(t + by * (high - low)));
            let bend = scale(sub(unit(after.first)?, unit(before.first)?), 1.0 / distance(before.point, after.point));
            Some((t, [on.point, unit(on.first)?, bend]))
        };
        let least = (high - low) / 8.0;
        let mut todo = Vec::new();
        for pair in self.breaks().windows(2).rev() {
            let count = ((pair[1] - pair[0]) / least).ceil().max(1.0) as usize;
            let place = |k: usize| if k == count { pair[1] } else { pair[0] + (pair[1] - pair[0]) * k as f64 / count as f64 };
            for k in (0..count).rev() {
                todo.push((end_at(place(k))?, end_at(place(k + 1))?, 0));
            }
        }
        let first = todo.last()?.0.1[0];
        let (mut points, mut knots) = (vec![first], vec![0.0; 6]);
        while let Some((from, to, halvings)) = todo.pop() {
            let middle = end_at((from.0 + to.0) / 2.0)?;
            let halves = [self.length(from.0, middle.0), self.length(middle.0, to.0)];
            let piece = bezier([from.1, to.1], halves[0] + halves[1]);
            if distance(along_bezier(piece, halves[0] / (halves[0] + halves[1])), middle.1[0]) <= near {
                points.extend(&piece[1..]);
                let last = knots[knots.len() - 1];
                knots.extend([last + halves[0] + halves[1]; 5]);
            } else if halvings < HALVINGS {
                todo.push((middle, to, halvings + 1));
                todo.push((from, middle, halvings + 1));
            } else {
                return None;
            }
        }
        let whole = knots[knots.len() - 1];
        knots.push(whole);
        Some(Path::new(Curve::Spline(SplineCurve::new(5, knots, &points, None)?), [0.0, whole], period.is_some()))
    }

    /// The length of a part without breaks and that isn't long, by Gauss's rule with five points
    fn length(&self, from: f64, to: f64) -> f64 {
        let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
        let speed = |at: f64| length(self.at(middle + at * half).first);
        let pairs = [(0.538_469_310_105_683_1, 0.478_628_670_499_366_5), (0.906_179_845_938_664, 0.236_926_885_056_189_1)];
        half * (0.568_888_888_888_888_9 * speed(0.0) + pairs.iter().map(|&(at, weight)| weight * (speed(at) + speed(-at))).sum::<f64>())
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

    /// The parameter for the curve. An ellipse repeats itself, and a spline or a chain doesn't.
    fn repeated(&self, t: f64) -> f64 {
        match self.curve {
            Curve::Spline(_) | Curve::Chain(_) if t < self.range.low || t > self.range.high => self.wrapped(t),
            _ => t,
        }
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        self.curve.at(self.repeated(t))
    }

    /// The point alone, which is quicker than `at`
    pub fn point(&self, t: f64) -> Vector {
        // Most are asked for again and again, and some take long.
        if let (Seen::All, Curve::Crossing(_) | Curve::Onto(_)) = (self.seen, &self.curve) {
            if let Ok(known) = self.samples.binary_search_by(|sample| sample.0.total_cmp(&t)) {
                return self.samples[known].1;
            }
        }
        self.curve.point(self.repeated(t))
    }

    /// The points at `parameters`
    pub fn points(&self) -> Vec<Vector> {
        let mut points: Vec<Vector> = match self.seen {
            Seen::All => self.samples.iter().map(|sample| sample.1).collect(),
            _ => Vec::new(),
        };
        // The end is not among the samples if it is the start.
        points.extend(self.parameters().into_iter().skip(points.len()).map(|t| self.point(t)));
        points
    }

    pub fn project(&self, point: Vector) -> OnCurve {
        let t = self.nearest(self.seen.point(point));
        let at = self.point(t);
        OnCurve { t, point: at, distance: distance(at, point) }
    }

    /// `point` as it is seen
    pub(crate) fn nearest(&self, point: Vector) -> f64 {
        let Range { low, high, period } = self.range;
        let away = |t: f64| distance(self.seen.point(self.point(t)), point);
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
                let nearest = gaps.iter().fold(f64::INFINITY, |least, &gap| least.min(gap));
                let (mut best, mut least) = (low, f64::INFINITY);
                for k in 0..count {
                    let before = if k > 0 { Some(k - 1) } else { period.map(|_| count - 1) };
                    let after = if k + 1 < count { Some(k + 1) } else { period.map(|_| 0) };
                    let is_least = !([before, after].iter().flatten().any(|&other| gaps[other] < gaps[k]));
                    if !is_least && !self.corners.contains(&k) {
                        continue;
                    }
                    // The steps beside it turn little, so nothing on them is much further from it than their ends.
                    let reach = [before, after].iter().flatten().map(|&other| distance(self.samples[other].1, self.samples[k].1)).fold(0.0, f64::max);
                    if gaps[k] - 1.1 * reach > nearest {
                        continue;
                    }
                    let t = self.samples[k].0;
                    if gaps[k] < least {
                        (best, least) = (t, gaps[k]);
                    }
                    // At a corner, the distance may fall on both sides, and else on one. An end may be on the axis, where the radius has no slope.
                    let is_smooth = before.is_some() && after.is_some() && !self.corners.contains(&k);
                    let start = is_smooth.then(|| self.seen_at(t));
                    for (other, sign) in [(before, -1.0), (after, 1.0)] {
                        let Some(other) = other else { continue };
                        let gap = (self.samples[other].0 - t).abs();
                        let gap = period.map_or(gap, |period| gap.min(period - gap));
                        let found = self.wrapped(self.descend(point, [t, t + sign * gap], start.as_ref()));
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

    /// Newton's steps for the zero of the distance's slope between two parameters, and halves where they lead out. `start` is the curve at
    /// the first of them, if it has a slope there.
    fn descend(&self, point: Vector, ends: [f64; 2], start: Option<&CurvePoint>) -> f64 {
        let (mut low, mut high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
        let mut t = (low + high) / 2.0;
        let ahead = ends[1] - ends[0];
        let rises = |at: &CurvePoint| dot(sub(at.point, point), at.first) * ahead >= 0.0;
        let whole = self.range.high - self.range.low;
        let mut last = f64::INFINITY;
        for _ in 0..60 {
            let at = self.seen_at(t);
            // Where the distance rises at the start and in the middle, the start is the nearest, unless the curve bends sharply between them.
            if last == f64::INFINITY && start.is_some_and(|start| {
                rises(start) && rises(&at) && dot(start.first, at.first) > 0.9 * length(start.first) * length(at.first)
            }) {
                return ends[0];
            }
            let gap = sub(at.point, point);
            let (slope, bend) = (dot(gap, at.first), dot(at.first, at.first) + dot(gap, at.second));
            if slope > 0.0 { high = high.min(t) } else { low = low.max(t) }
            let newton = t - slope / bend;
            let next = if bend > 0.0 && newton >= low && newton <= high { newton } else { (low + high) / 2.0 };
            let moved = (next - t).abs();
            t = next;
            // It gets no better than rounding.
            if moved <= 1e-16 * whole || moved >= last && moved < 1e-11 * whole {
                break;
            }
            last = moved;
        }
        t
    }
}
