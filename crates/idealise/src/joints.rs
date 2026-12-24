//! Leads the lines of members to where they meet. `docs/algorithms/centreline.md` has the method.

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};

use crate::members::Member;
use crate::{Limits, NO_JOINT};

/// The sine of the angle below which two members count as parallel
const PARALLEL: f64 = 0.05;

/// The line of a member as a part of the frame
#[derive(Clone, Debug)]
pub struct Placed {
    /// How far the line moved sideways from the middle of the section
    pub shift: Vector,
    /// Where it starts, ends, and meets others, along the member and in this order. Each is a number of `Frame::points`.
    pub points: Vec<usize>,
}

pub struct Frame {
    pub points: Vec<Vector>,
    /// In the order of the members
    pub lines: Vec<Placed>,
}

/// The box around a member: its middle, and half its size along each of its axes
fn box_of(member: &Member) -> (Vector, [Vector; 3], [f64; 3]) {
    let [a, b] = member.axes();
    let [low, high] = member.around;
    let half = [0, 1].map(|k| (high[k] - low[k]) / 2.0);
    let along = (member.extent[0] + member.extent[1]) / 2.0;
    let middle = add(member.at(along), add(scale(a, (low[0] + high[0]) / 2.0), scale(b, (low[1] + high[1]) / 2.0)));
    (middle, [a, b, member.along], [half[0], half[1], (member.extent[1] - member.extent[0]) / 2.0])
}

/// How far the boxes of two members are apart along the direction that separates them best. Less than zero if they overlap
fn gap(one: &Member, other: &Member) -> f64 {
    let ((p, a, half), (q, b, wide)) = (box_of(one), box_of(other));
    let mut ways: Vec<Vector> = a.iter().chain(&b).copied().collect();
    for x in a {
        ways.extend(b.iter().filter_map(|&y| Some(cross(x, y)).filter(|&way| length(way) > 1e-3).and_then(unit)));
    }
    let reach = |axes: &[Vector; 3], half: &[f64; 3], way: Vector| (0..3).map(|k| half[k] * dot(axes[k], way).abs()).sum::<f64>();
    ways.into_iter().map(|way| dot(sub(q, p), way).abs() - reach(&a, &half, way) - reach(&b, &wide, way)).fold(f64::NEG_INFINITY, f64::max)
}

/// How far a way leads from the line of a member until it leaves the member's outline
fn exit(member: &Member, shift: Vector, way: Vector) -> f64 {
    let mut far = f64::INFINITY;
    for (k, axis) in member.axes().into_iter().enumerate() {
        let (speed, at) = (dot(way, axis), dot(shift, axis));
        if speed.abs() > 1e-9 {
            far = far.min((member.around[if speed > 0.0 { 1 } else { 0 }][k] - at) / speed);
        }
    }
    far
}

fn no(one: &Member, other: &Member, detail: String) -> Fault {
    Fault::new(NO_JOINT, Subject::Body(one.body as u32), format!("{} and {} {}", one.name, other.name, detail)).at(one.at((one.range[0] + one.range[1]) / 2.0))
}

/// The smallest shift that fulfils `way · shift = value` for all of up to two independent ways, and the largest miss of any of them
fn smallest(wanted: &[(Vector, f64)]) -> (Vector, f64) {
    // By Gram and Schmidt
    let mut basis: Vec<(Vector, f64)> = Vec::new();
    for &(way, value) in wanted {
        let (mut rest, mut left) = (way, value);
        for &(own, known) in &basis {
            let part = dot(rest, own);
            (rest, left) = (sub(rest, scale(own, part)), left - part * known);
        }
        let size = length(rest);
        if size > 1e-3 {
            basis.push((scale(rest, 1.0 / size), left / size));
        }
    }
    let shift = basis.iter().fold([0.0; 3], |sum, &(way, value)| add(sum, scale(way, value)));
    let miss = wanted.iter().map(|&(way, value)| (dot(way, shift) - value).abs()).fold(0.0, f64::max);
    (shift, miss)
}

/// Where two lines are nearest to each other, as distances along each
fn nearest((a, d): (Vector, Vector), (b, e): (Vector, Vector)) -> [f64; 2] {
    let normal = cross(d, e);
    let size = dot(normal, normal);
    let way = sub(b, a);
    [dot(cross(way, e), normal) / size, dot(cross(way, d), normal) / size]
}

/// Joins members into a frame.
pub fn join(members: &[Member], limits: &Limits) -> Result<Frame, Fault> {
    let width = |member: &Member| (member.around[1][0] - member.around[0][0]).min(member.around[1][1] - member.around[0][1]);
    let mut order: Vec<usize> = (0..members.len()).collect();
    order.sort_by(|&a, &b| members[b].area.total_cmp(&members[a].area).then(a.cmp(&b)));
    let mut shifts: Vec<Option<Vector>> = vec![None; members.len()];
    let mut joints: Vec<[usize; 2]> = Vec::new();
    for &own in &order {
        let one = &members[own];
        // What the line has to do to meet those that have their place
        let mut wanted: Vec<(Vector, f64)> = Vec::new();
        let mut last = None;
        for other in 0..members.len() {
            let (Some(there), two) = (shifts[other], &members[other]) else { continue };
            if gap(one, two) > limits.gap * width(one).min(width(two)) {
                continue;
            }
            let way = sub(add(two.start, there), one.start);
            let turn = cross(one.along, two.along);
            match unit(turn).filter(|_| length(turn) > PARALLEL) {
                Some(normal) => wanted.push((normal, dot(way, normal))),
                None => {
                    // One goes on where the other one ends, or they lie beside each other.
                    let ends = two.extent.map(|t| dot(sub(two.at(t), one.start), one.along));
                    let shared = ends[0].max(ends[1]).min(one.extent[1]) - ends[0].min(ends[1]).max(one.extent[0]);
                    if shared > width(one).max(width(two)) {
                        return Err(no(one, two, String::from("lie side by side, and beams can't be joined along their length")));
                    }
                    one.axes().into_iter().for_each(|axis| wanted.push((axis, dot(way, axis))));
                }
            }
            joints.push([own, other]);
            last = Some(other);
        }
        let (shift, miss) = smallest(&wanted);
        if let Some(other) = last.filter(|_| miss > 1e-6 * width(one)) {
            let detail = format!("touch, but no line along {} meets those of all members that it touches. One of them is missed by {:.6}", one.name, miss);
            return Err(no(one, &members[other], detail));
        }
        shifts[own] = Some(shift);
    }

    // Where the lines meet, by member
    let shifts: Vec<Vector> = shifts.into_iter().map(|shift| shift.expect("each has its turn")).collect();
    let line = |member: usize| (add(members[member].start, shifts[member]), members[member].along);
    let mut met: Vec<Vec<(f64, usize)>> = vec![Vec::new(); members.len()];
    for [a, b] in joints {
        let (one, two) = (line(a), line(b));
        let [s, t] = if length(cross(one.1, two.1)) > PARALLEL {
            nearest(one, two)
        } else {
            // Half way between the ends that are next to each other
            let ends = members[b].range.map(|t| dot(sub(add(two.0, scale(two.1, t)), one.0), one.1));
            let all: Vec<[f64; 2]> = members[a].range.iter().flat_map(|&s| ends.map(|t| [s, t])).collect();
            let best = all.into_iter().min_by(|a, b| (a[0] - a[1]).abs().total_cmp(&(b[0] - b[1]).abs())).expect("there are four");
            let s = (best[0] + best[1]) / 2.0;
            [s, dot(sub(add(one.0, scale(one.1, s)), two.0), two.1)]
        };
        met[a].push((s, b));
        met[b].push((t, a));
    }
    let mut frame = Frame { points: Vec::new(), lines: Vec::new() };
    for (own, member) in members.iter().enumerate() {
        let (start, along) = line(own);
        let mut range = member.range;
        for (end, sign) in [(0, -1.0), (1, 1.0)] {
            // It goes to the outermost joint if that is beyond the end, or if the end is within the outline of a member that it meets.
            let Some(outermost) = met[own].iter().map(|joint| joint.0).max_by(|a, b| (sign * a).total_cmp(&(sign * b))) else { continue };
            let is_within = |&(t, other): &(f64, usize)| {
                let is_parallel = length(cross(along, members[other].along)) <= PARALLEL;
                let reach =
                    if is_parallel { width(member).max(width(&members[other])) } else { exit(&members[other], shifts[other], scale(along, sign)) + limits.gap * width(member) };
                sign * (range[end] - t) <= reach
            };
            if met[own].iter().any(is_within) {
                range[end] = outermost;
            }
        }
        // No joint is beyond the ends now.
        let mut places: Vec<f64> = met[own].iter().map(|joint| joint.0).collect();
        places.extend(range);
        places.sort_by(f64::total_cmp);
        let near = 1e-6 * width(member);
        let mut points: Vec<usize> = Vec::new();
        for t in places {
            let at = add(start, scale(along, t));
            let place = frame.points.iter().position(|&point| distance(point, at) <= near).unwrap_or_else(|| {
                frame.points.push(at);
                frame.points.len() - 1
            });
            if points.last() != Some(&place) {
                points.push(place);
            }
        }
        if points.len() < 2 {
            let detail = String::from("meet, and nothing is left of the first one between its joints");
            return Err(no(member, &members[met[own].first().map_or(own, |joint| joint.1)], detail));
        }
        frame.lines.push(Placed { shift: shifts[own], points });
    }
    Ok(frame)
}
