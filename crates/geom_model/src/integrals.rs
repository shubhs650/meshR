//! Areas, volumes and lengths, by Gauss's rule along the loops of faces. `docs/algorithms/step-import.md` has the reasons.

use std::f64::consts::TAU;

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use geom_api::{Extent, Range};
use geom_shape::{Basic, Kind, Path, Surface};

use crate::trace::{Stretch, Trace, unwrapped};

/// Places and weights of the rule with eight points, for a stretch from -1 to 1. Both are for one half.
const GAUSS: [(f64, f64); 4] = [
    (0.183_434_642_495_649_8, 0.362_683_783_378_361_7),
    (0.525_532_409_916_329, 0.313_706_645_877_886_9),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_4),
    (0.960_289_856_497_536_2, 0.101_228_536_290_377_1),
];

/// An area, and the share of a volume that a face has, seen from some centre
pub(crate) type Pair = [f64; 2];

fn gauss(from: f64, to: f64, f: &mut dyn FnMut(f64) -> Pair) -> Pair {
    let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
    let mut sum = [0.0; 2];
    for (place, weight) in GAUSS {
        for t in [middle - half * place, middle + half * place] {
            let value = f(t);
            sum = [0, 1].map(|k| sum[k] + weight * half * value[k]);
        }
    }
    sum
}

/// Halves a stretch until its halves agree with it, up to `enough`. Adds to the sum, and the difference that is left to the error.
fn halved(from: f64, to: f64, whole: Pair, enough: Pair, depth: u32, f: &mut dyn FnMut(f64) -> Pair, total: &mut [Pair; 2]) {
    let middle = (from + to) / 2.0;
    let halves = [gauss(from, middle, f), gauss(middle, to, f)];
    let differs = [0, 1].map(|k| (halves[0][k] + halves[1][k] - whole[k]).abs());
    if depth == 0 || (0..2).all(|k| differs[k] <= enough[k]) {
        for k in 0..2 {
            total[0][k] += halves[0][k] + halves[1][k];
            total[1][k] += differs[k];
        }
        return;
    }
    halved(from, middle, halves[0], enough, depth - 1, f, total);
    halved(middle, to, halves[1], enough, depth - 1, f, total);
}

const HALVINGS: u32 = 12;

/// How exact a view has to be. A point is inside if the whole boundary hides all directions, and outside if it hides none.
const VIEW: f64 = 1e-4;

/// The length of a path from its start to its end
pub fn length_of(path: &Path) -> Extent {
    let mut total = [[0.0; 2]; 2];
    let mut speed = |t: f64| [length(path.at(t).first), 0.0];
    let breaks = path.breaks();
    let whole: f64 = path.parameters().windows(2).map(|pair| length(sub(path.point(pair[1]), path.point(pair[0])))).sum();
    for pair in breaks.windows(2) {
        let first = gauss(pair[0], pair[1], &mut speed);
        halved(pair[0], pair[1], first, [1e-13 * whole, 1.0], HALVINGS, &mut speed, &mut total);
    }
    Extent { value: total[0][0], error: total[1][0] + 1e-14 * whole }
}

/// What to integrate over a face, for each unit of its area
#[derive(Clone, Copy)]
pub(crate) enum Density {
    /// The area, and the share of the volume, which is `S · n / 3` for S from this centre
    Volume(Vector),
    /// The part of all directions that the face hides from this point, with a sign
    View(Vector),
}

pub(crate) struct Enclosed {
    pub sums: [Extent; 2],
    /// How far the edges are from the surface at the most, and where
    pub off: (f64, Vector),
    /// How often the whole surface was added
    pub times: f64,
}

/// Why there is no such thing
pub(crate) enum Trouble {
    /// A loop doesn't come back, or loops run around the surface and don't cancel
    Open,
    /// Less than nothing
    Reversed,
}

/// The integrals along one parameter, from a fixed line on
struct Column<'a> {
    surface: &'a Surface,
    density: Density,
    /// The parameter to integrate along: 0 for u and 1 for v
    along: usize,
    base: f64,
    /// Where the surface isn't smooth, or bends much, within one period
    breaks: Vec<f64>,
    period: Option<f64>,
}

impl Column<'_> {
    fn density(&self, uv: [f64; 2]) -> Pair {
        let at = self.surface.at(uv);
        let normal = cross(at.du, at.dv);
        match self.density {
            Density::Volume(centre) => [length(normal), dot(sub(at.point, centre), normal) / 3.0],
            Density::View(from) => {
                let way = sub(at.point, from);
                let size = length(way);
                [dot(way, normal) / (size * size * size * 2.0 * TAU), 0.0]
            }
        }
    }

    /// From the base to `to`, at `other` of the other parameter
    fn up_to(&self, other: f64, to: f64) -> Pair {
        let mut f = |t: f64| self.density(if self.along == 0 { [t, other] } else { [other, t] });
        let (low, high) = (self.base.min(to), self.base.max(to));
        let mut sum = [0.0; 2];
        let mut from = low;
        let mut add = |from: f64, to: f64| {
            let part = gauss(from, to, &mut f);
            // A view has a peak where the surface is near, which may be anywhere.
            let part = if let Density::View(_) = self.density {
                let mut total = [[0.0; 2]; 2];
                halved(from, to, part, [VIEW / 1e4, 1.0], 10, &mut f, &mut total);
                total[0]
            } else {
                part
            };
            sum = [sum[0] + part[0], sum[1] + part[1]];
        };
        // Each copy of each break between the two
        let copies = match self.period {
            Some(period) => ((low - self.breaks[0]) / period).floor() as i64..=((high - self.breaks[0]) / period).ceil() as i64,
            None => 0..=0,
        };
        for turn in copies {
            for &at in &self.breaks {
                let at = at + turn as f64 * self.period.unwrap_or(0.0);
                if at > from && at < high {
                    add(from, at);
                    from = at;
                }
            }
        }
        add(from, high);
        if to < self.base { [-sum[0], -sum[1]] } else { sum }
    }
}

/// Where to cut the integral along a parameter
fn breaks_of(surface: &Surface, along: usize, low: f64, high: f64) -> Vec<f64> {
    let own = surface.breaks()[along].clone();
    let own = if own.is_empty() { vec![low, high] } else { own };
    let is_angle = match surface {
        Surface::Basic(Basic { kind, .. }) => along == 0 || matches!(kind, Kind::Sphere { .. } | Kind::Torus { .. }),
        Surface::Turned(_) => along == 0,
        _ => false,
    };
    let mut breaks = Vec::new();
    for pair in own.windows(2) {
        let count = if is_angle { ((pair[1] - pair[0]) / (TAU / 8.0)).ceil().max(1.0) as usize } else { 2 };
        breaks.extend((0..count).map(|k| pair[0] + (pair[1] - pair[0]) * k as f64 / count as f64));
    }
    breaks.push(own[own.len() - 1]);
    breaks
}

/// How often a stretch between two breaks is halved at most
const FINER: u32 = 6;

impl Column<'_> {
    /// Adds breaks until the rule is as good along each stretch as it can be, and says how far off it may still be. `other` is the
    /// face's range of the other parameter, and `size` about how large the face is.
    fn refine(&mut self, [low, high]: [f64; 2], other: Range, size: f64, precision: f64) -> Pair {
        const PLACES: [f64; 6] = [0.03, 0.21, 0.4, 0.59, 0.78, 0.97];
        let whole = other.high - other.low;
        let differs = |from: f64, to: f64| {
            let mut worst = [0.0; 2];
            for place in PLACES {
                let other = other.low + place * whole;
                let mut f = |t: f64| self.density(if self.along == 0 { [t, other] } else { [other, t] });
                let middle = (from + to) / 2.0;
                let (all, first, last) = (gauss(from, to, &mut f), gauss(from, middle, &mut f), gauss(middle, to, &mut f));
                worst = [0, 1].map(|k| f64::max(worst[k], whole * (first[k] + last[k] - all[k]).abs()));
            }
            worst
        };
        let enough = [precision * size * size, precision * size * size * size];
        let (mut breaks, mut off) = (vec![self.breaks[0]], [0.0; 2]);
        for pair in self.breaks.windows(2) {
            // From the end to the start, so that the first one is the next to be looked at
            let mut open = vec![(pair[0], pair[1], 0)];
            while let Some((from, to, depth)) = open.pop() {
                let differs = if to <= low || from >= high { [0.0; 2] } else { differs(from, to) };
                if depth == FINER || (0..2).all(|k| differs[k] <= enough[k]) {
                    breaks.push(to);
                    off = [0, 1].map(|k| off[k] + differs[k]);
                } else {
                    let middle = (from + to) / 2.0;
                    open.extend([(middle, to, depth + 1), (from, middle, depth + 1)]);
                }
            }
        }
        self.breaks = breaks;
        off
    }
}

/// The share of the volume of a strip between a surface and an edge beside it, for each unit of the edge's parameter: `S · n / 3`, where both
/// ends of the strip move. With it the faces beside an edge meet there, and the volume doesn't depend on the centre.
fn strip(on: Vector, on_moves: Vector, edge: Vector, edge_moves: Vector, centre: Vector) -> f64 {
    let away = sub(edge, on);
    // Simpson's rule is exact for this, a polynomial of second degree across the strip.
    [(0.0, 1.0), (0.5, 4.0), (1.0, 1.0)].iter().map(|&(part, weight)| {
        let at = add(on, scale(away, part));
        let moves = add(on_moves, scale(sub(edge_moves, on_moves), part));
        weight * dot(sub(at, centre), cross(away, moves)) / 18.0
    }).sum()
}

/// Integrates over what the loops of a face enclose. `size` is about how large the face is, `precision` is how exact its area has to be as a part of
/// the square of that, and `times` is what a former call found.
pub(crate) fn enclosed<'a>(
    surface: &Surface, face_range: [Range; 2], trace: &Trace, path_of: &dyn Fn(usize) -> &'a Path, density: Density, size: f64,
    precision: f64, times: Option<f64>,
) -> Result<Enclosed, Trouble> {
    let ranges = surface.range();
    let turns = trace.turns(ranges).ok_or(Trouble::Open)?;
    // Where loops run around the tube of a torus, the lines of v don't separate them. Otherwise either will do on a surface that closes in no way, and
    // a line that crosses fewer pieces of it is faster to follow.
    let is_open = ranges.iter().all(|range| range.period.is_none()) && matches!(surface, Surface::Free(_));
    // Where a side at an end of u is a single point, v runs along it at once, and no rule follows that.
    let is_long = |u: f64| {
        let points: Vec<Vector> = (0..=8).map(|k| surface.at([u, ranges[1].low + (ranges[1].high - ranges[1].low) * k as f64 / 8.0]).point).collect();
        points.windows(2).map(|pair| length(sub(pair[1], pair[0]))).sum::<f64>() > 0.01 * size
    };
    let has_fewer = is_open && surface.breaks()[0].len() < surface.breaks()[1].len() && is_long(ranges[0].low) && is_long(ranges[0].high);
    let along = if ranges[1].period.is_some() && turns.iter().any(|turns| turns[1] != 0) || has_fewer { 0 } else { 1 };
    if turns.iter().any(|turns| turns[along] != 0) {
        return Err(Trouble::Open);
    }
    let around: i64 = turns.iter().map(|turns| turns[1 - along]).sum();

    // The fixed line is a pole if there is one, since loops may run around that and not cancel.
    let Range { low, high, .. } = face_range[along];
    let other = face_range[1 - along];
    let shrinks = |t: f64| {
        let width = |t: f64| length(surface.at([other.low + 0.3 * (other.high - other.low), t]).du);
        along == 1 && other.period.is_some() && width(t) < 1e-9 * (width((low + high) / 2.0) + width(low + 0.3 * (high - low)))
    };
    let poles = [shrinks(low), shrinks(high)];
    let base = if poles == [false, true] { high } else { low };
    let is_closed = ranges[1 - along].period.is_some() && (ranges[along].period.is_some() || poles == [true, true]);
    if around != 0 && !poles[0] && !poles[1] {
        return Err(Trouble::Open);
    }
    let mut column = Column { surface, density, along, base, breaks: breaks_of(surface, along, low, high), period: ranges[along].period };

    let mut total = [[0.0; 2]; 2];
    if let (Density::Volume(_), Surface::Turned(_) | Surface::Swept(_) | Surface::Free(_) | Surface::Raised(_)) = (density, surface) {
        total[1] = column.refine([low, high], other, size, precision);
    }
    // All lines of a cone meet at its tip, and the normal changes there at once. But along each line, `S · n` is the same as at the tip.
    // So the triangle between the tip and a piece of a loop has a share that is its area times that.
    let from_tip = match (density, surface) {
        (Density::Volume(centre), Surface::Fan(fan)) => Some(sub(fan.tip(), centre)),
        _ => None,
    };
    // Edges that are off the surface leave an uncertainty that no rule can take away, so a small part of that is enough.
    let enough = match density {
        Density::Volume(_) => {
            let area = precision * size * size + 1e-4 * trace.off * size;
            [area, area * size]
        }
        Density::View(_) => [VIEW / 100.0, 1.0],
    };
    let close = 4.0 * trace.off + 1e-6 * size;
    let mut off = (trace.off, trace.off_at);
    // Minus the integral of F du along the loops, or the integral of F dv if F goes along u
    let sign = if along == 1 { -1.0 } else { 1.0 };
    for stretch in trace.loops.iter().flatten() {
        let samples = &stretch.samples;
        // An edge along the lines of integration sweeps nothing. Its rate is only rounding, and less than the rounding of the sum.
        let still = 1e-15 * (other.high - other.low) / (samples[samples.len() - 1].0 - samples[0].0).abs();
        let near = |t: f64| near(stretch, t);
        let path = stretch.edge.map(path_of);
        let mut f = |t: f64| {
            let mut beside_it = 0.0;
            let rate_and_place = match &path {
                Some(path) => {
                    let on = path.at(t);
                    let beside = near(t);
                    let near = surface.project_near(on.point, beside, close);
                    if near.distance > off.0 {
                        off = (near.distance, on.point);
                    }
                    let at = near.uv;
                    let uv = [0, 1].map(|k| unwrapped(at[k], beside[k], ranges[k]));
                    let place = surface.at(at);
                    let rates = surface.moves(at, &place, on.first, sub(on.point, place.point));
                    if let Density::Volume(centre) = density {
                        let moves = add(scale(place.du, rates[0]), scale(place.dv, rates[1]));
                        let share = strip(place.point, moves, on.point, on.first, centre);
                        beside_it = if share.is_finite() { share } else { 0.0 };
                    }
                    (rates, uv)
                }
                None => ([0, 1].map(|k| samples[1].1[k] - samples[0].1[k]), near(t)),
            };
            let (rates, uv) = rate_and_place;
            if let Some(tip) = from_tip {
                let area = (uv[0] * rates[1] - uv[1] * rates[0]) / 2.0;
                let share = dot(tip, surface.at(uv).normal) / 3.0;
                return if area.is_finite() { [area, area * share + beside_it] } else { [0.0; 2] };
            }
            let rate = rates[1 - along];
            if rate.abs() < still {
                return [0.0, beside_it];
            }
            let part = column.up_to(uv[1 - along], uv[along]);
            let rate = if rate.is_finite() { rate } else { 0.0 };
            [sign * rate * part[0], sign * rate * part[1] + beside_it]
        };
        let mut cuts = match &path {
            Some(path) => path.breaks(),
            // A step around a pole may be long.
            None => {
                let count = if (samples[1].1[0] - samples[0].1[0]).abs() > 1e-3 * (other.high - other.low) { 8 } else { 1 };
                (0..=count).map(|k| k as f64 / count as f64).collect()
            }
        };
        if samples[0].0 > samples[samples.len() - 1].0 {
            cuts.reverse();
        }
        for pair in cuts.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.0;
            for [from, to] in [[pair[0], middle], [middle, pair[1]]] {
                let whole = gauss(from, to, &mut f);
                halved(from, to, whole, enough, HALVINGS, &mut f, &mut total);
            }
        }
    }

    let [mut sum, error] = total;
    let mut added = 0.0;
    if is_closed && times != Some(0.0) {
        // All of the surface
        let mut all = [0.0; 2];
        for pair in breaks_of(surface, 1 - along, other.low, other.high).windows(2) {
            let part = gauss(pair[0], pair[1], &mut |t| column.up_to(t, high));
            all = [all[0] + part[0], all[1] + part[1]];
        }
        let cuts = trace.cuts();
        let is_whole = trace.loops.iter().flatten().filter_map(|stretch| stretch.edge).all(|edge| cuts.contains(&edge));
        added = times.unwrap_or(if is_whole { 1.0 } else { -(sum[0] / all[0]).floor() });
        sum = [0, 1].map(|k| sum[k] + added * all[k]);
    }
    if matches!(density, Density::Volume(_)) && !(sum[0] > 0.0) {
        return Err(if trace.loops.is_empty() { Trouble::Open } else { Trouble::Reversed });
    }
    let rounding = [sum[0].abs(), sum[1].abs() + sum[0].abs() * size];
    Ok(Enclosed { off, sums: [0, 1].map(|k| Extent { value: sum[k], error: error[k] + 1e-13 * rounding[k] }), times: added })
}

/// The point between two samples at a parameter
fn near(stretch: &Stretch, t: f64) -> [f64; 2] {
    let samples = &stretch.samples;
    let is_forward = samples[samples.len() - 1].0 > samples[0].0;
    let after = samples.partition_point(|sample| if is_forward { sample.0 <= t } else { sample.0 >= t }).max(1).min(samples.len() - 1);
    let ((from, a), (to, b)) = (samples[after - 1], samples[after]);
    let part = (t - from) / (to - from);
    [a[0] + part * (b[0] - a[0]), a[1] + part * (b[1] - a[1])]
}
