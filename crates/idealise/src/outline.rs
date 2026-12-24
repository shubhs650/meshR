//! The cross-section of a member, from the lines and arcs around it to a profile with a name

use section::Profile;

type Point = [f64; 2];

/// Lengths are equal and angles are right up to this part.
const EXACT: f64 = 1e-4;

/// The thickness of a strip's wall is below this part of its length.
const THIN: f64 = 0.5;

/// A side of an outline, with the material on its left
#[derive(Clone, Copy, Debug)]
pub struct Side {
    pub ends: [Point; 2],
    /// Around a centre: with its radius, and whether it bulges out of the material
    pub arc: Option<(Point, f64, bool)>,
}

/// What is known of a section
#[derive(Clone, Debug)]
pub struct Outline {
    /// Closed loops, the outer one counterclockwise and holes clockwise
    pub loops: Vec<Vec<Side>>,
    /// Whole circles: centre, radius, and whether the material is inside
    pub circles: Vec<(Point, f64, bool)>,
}

/// A profile with the way of its first axis, and where the middle of its area is
#[derive(Clone, Debug)]
pub struct Found {
    pub profile: Profile,
    pub axis: Point,
    pub middle: Point,
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn long(a: Point) -> f64 {
    dot(a, a).sqrt()
}

/// Turned to the left by 90 degrees
fn left(a: Point) -> Point {
    [-a[1], a[0]]
}

fn unit(a: Point) -> Point {
    let size = long(a);
    [a[0] / size, a[1] / size]
}

/// Where two lines cross, each through a point along a way
fn crossing(a: Point, along: Point, b: Point, other: Point) -> Option<Point> {
    let size = cross(along, other);
    if size.abs() < 1e-6 * long(along) * long(other) {
        return None;
    }
    let t = cross(sub(b, a), other) / size;
    Some([a[0] + t * along[0], a[1] + t * along[1]])
}

impl Outline {
    /// The area with all arcs as they are
    pub fn area(&self) -> f64 {
        let round = |&(_, radius, is_full): &(Point, f64, bool)| std::f64::consts::PI * radius * radius * if is_full { 1.0 } else { -1.0 };
        let side = |side: &Side| {
            let [a, b] = side.ends;
            let segment = side.arc.map_or(0.0, |(centre, radius, is_out)| {
                let turn = cross(sub(a, centre), sub(b, centre)).atan2(dot(sub(a, centre), sub(b, centre)));
                let turn = if is_out { turn.rem_euclid(std::f64::consts::TAU) } else { -(-turn).rem_euclid(std::f64::consts::TAU) };
                0.5 * radius * radius * (turn - turn.sin())
            });
            0.5 * cross(a, b) + segment
        };
        self.circles.iter().map(round).sum::<f64>() + self.loops.iter().flatten().map(side).sum::<f64>()
    }

    /// Two corners of a rectangle around it along an axis and the one on its left
    pub fn around(&self, axis: Point) -> [Point; 2] {
        let mut around = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        let mut add = |at: Point, by: f64| {
            for (k, along) in [axis, left(axis)].into_iter().enumerate() {
                around[0][k] = around[0][k].min(dot(at, along) - by);
                around[1][k] = around[1][k].max(dot(at, along) + by);
            }
        };
        self.circles.iter().for_each(|&(centre, radius, _)| add(centre, radius));
        self.loops.iter().flatten().for_each(|side| add(side.ends[0], 0.0));
        around
    }

    /// The profile, or why there is none
    pub fn profile(&self) -> Result<Found, String> {
        if self.loops.is_empty() {
            return self.round();
        }
        if !self.circles.is_empty() {
            return Err(String::from("round and straight parts together"));
        }
        let mut polygons = Vec::new();
        for ring in &self.loops {
            polygons.push(sharp(ring)?);
        }
        let area = |corners: &[Point]| (0..corners.len()).map(|k| cross(corners[k], corners[(k + 1) % corners.len()])).sum::<f64>();
        polygons.sort_by(|a, b| area(b).total_cmp(&area(a)));
        match &polygons[..] {
            [outer] if outer.len() == 4 => rectangle(outer),
            [outer, inner] if outer.len() == 4 && inner.len() == 4 => hollow(outer, inner),
            [outer] => i_shape(outer).or_else(|| strip(outer)).ok_or_else(|| format!("{} corners, and it is no I and no strip of walls", outer.len())),
            _ => Err(format!("{} holes", polygons.len() - 1)),
        }
    }

    fn round(&self) -> Result<Found, String> {
        let mut circles = self.circles.clone();
        circles.sort_by(|a, b| b.1.total_cmp(&a.1));
        let found = |profile, middle| Ok(Found { profile, axis: [1.0, 0.0], middle });
        match circles[..] {
            [(middle, radius, true)] => found(Profile::Circle { radius }, middle),
            [(middle, radius, true), (other, inner, false)] if long(sub(middle, other)) <= EXACT * radius => {
                found(Profile::Pipe { radius, wall: radius - inner }, middle)
            }
            _ => Err(format!("{} circles that aren't those of a bar or a pipe", circles.len())),
        }
    }
}

/// The corners of a loop without its arcs, whose sides go on until they cross
fn sharp(ring: &[Side]) -> Result<Vec<Point>, String> {
    // A side that goes on in the same direction is the same one.
    let mut straight: Vec<[Point; 2]> = Vec::new();
    for side in ring.iter().filter(|side| side.arc.is_none()) {
        let [a, b] = side.ends;
        match straight.last_mut() {
            Some(last) if is_same_line(*last, side.ends) => last[1] = b,
            _ => straight.push([a, b]),
        }
    }
    if straight.len() > 1 && is_same_line(straight[straight.len() - 1], straight[0]) {
        let last = straight.pop().expect("there are two");
        straight[0][0] = last[0];
    }
    if straight.len() < 3 {
        return Err(String::from("more arcs than straight sides"));
    }
    let count = straight.len();
    let mut corners = Vec::new();
    for k in 0..count {
        let ([a, b], [c, d]) = (straight[(k + count - 1) % count], straight[k]);
        let Some(corner) = crossing(a, sub(b, a), c, sub(d, c)) else {
            return Err(String::from("an arc between two parallel sides"));
        };
        corners.push(corner);
    }
    Ok(corners)
}

fn is_same_line([a, b]: [Point; 2], [c, d]: [Point; 2]) -> bool {
    let along = unit(sub(b, a));
    let size = long(sub(b, a)) + long(sub(d, c));
    dot(along, sub(d, c)) > 0.0 && cross(along, sub(c, a)).abs() < EXACT * size && cross(along, sub(d, a)).abs() < EXACT * size
}

/// Sides of a polygon as vectors
fn sides(corners: &[Point]) -> Vec<Point> {
    (0..corners.len()).map(|k| sub(corners[(k + 1) % corners.len()], corners[k])).collect()
}

fn is_near(a: f64, b: f64, size: f64) -> bool {
    (a - b).abs() <= EXACT * size
}

/// The width along the shorter side and the height along the longer one, with the way of the former and the middle
fn frame(corners: &[Point]) -> Result<([f64; 2], Point, Point), String> {
    let sides = sides(corners);
    let size = long(sides[0]) + long(sides[1]);
    if dot(sides[0], sides[1]).abs() > EXACT * long(sides[0]) * long(sides[1]) || long([sides[0][0] + sides[2][0], sides[0][1] + sides[2][1]]) > EXACT * size {
        return Err(String::from("four corners that are no rectangle"));
    }
    let middle = [0, 1].map(|k| corners.iter().map(|corner| corner[k]).sum::<f64>() / 4.0);
    let is_first = long(sides[0]) <= long(sides[1]);
    let (width, height) = if is_first { (sides[0], sides[1]) } else { (sides[1], sides[0]) };
    Ok(([long(width), long(height)], unit(width), middle))
}

fn rectangle(corners: &[Point]) -> Result<Found, String> {
    let ([width, height], axis, middle) = frame(corners)?;
    Ok(Found { profile: Profile::Rectangle { width, height }, axis, middle })
}

fn hollow(outer: &[Point], inner: &[Point]) -> Result<Found, String> {
    let ([width, height], axis, middle) = frame(outer)?;
    let (_, _, hole) = frame(inner)?;
    // Its sides may be named the other way around if it is nearly square.
    let along = |corners: &[Point], way: Point| {
        let all = corners.iter().map(|corner| dot(*corner, way));
        all.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], x| [low.min(x), high.max(x)])
    };
    let [across, up] = [axis, left(axis)].map(|way| along(inner, way)).map(|[low, high]| high - low);
    let size = width + height;
    let wall = (width - across) / 2.0;
    if long(sub(middle, hole)) > EXACT * size || !is_near(wall, (height - up) / 2.0, size) || !(wall > 0.0) {
        return Err(String::from("a hole whose distance from the outside differs"));
    }
    Ok(Found { profile: Profile::Box { width, height, wall }, axis, middle })
}

/// Two flanges across a web, with twelve corners
fn i_shape(corners: &[Point]) -> Option<Found> {
    if corners.len() != 12 {
        return None;
    }
    let size = sides(corners).into_iter().map(long).fold(0.0, f64::max);
    for up in sides(corners).into_iter().take(2).map(unit) {
        // Axis 2 leads up, and axis 1 to its right.
        let axis = [up[1], -up[0]];
        let at: Vec<Point> = corners.iter().map(|corner| [dot(*corner, axis), dot(*corner, up)]).collect();
        let mut heights: Vec<f64> = Vec::new();
        for [_, y] in &at {
            if !heights.iter().any(|height| is_near(*height, *y, size)) {
                heights.push(*y);
            }
        }
        heights.sort_by(f64::total_cmp);
        let [y0, y1, y2, y3] = heights[..] else { continue };
        let middle = at.iter().map(|corner| corner[0]).sum::<f64>() / 12.0;
        // How far the corners at one height are from the web's middle, which has to be the same on both sides
        let widths = |height: f64| -> Option<Vec<f64>> {
            let mut all: Vec<f64> = at.iter().filter(|corner| is_near(corner[1], height, size)).map(|corner| corner[0] - middle).collect();
            all.sort_by(f64::total_cmp);
            let half = all.len() / 2;
            (0..half).all(|k| is_near(all[k], -all[all.len() - 1 - k], size)).then(|| all[half..].to_vec())
        };
        let [Some(lowest), Some(low), Some(high), Some(highest)] = [y0, y1, y2, y3].map(widths) else { continue };
        let ([b1], [web, c1], [other, c2], [b2]) = (&lowest[..], &low[..], &high[..], &highest[..]) else { continue };
        if !is_near(*web, *other, size) || !is_near(*b1, *c1, size) || !is_near(*b2, *c2, size) {
            continue;
        }
        let profile = Profile::I { height: y3 - y0, widths: [2.0 * b1, 2.0 * b2], flanges: [y1 - y0, y3 - y2], web: 2.0 * web };
        let above = y0 + profile.middle()[1];
        let middle = [0, 1].map(|k| middle * axis[k] + above * up[k]);
        return Some(Found { profile, axis, middle });
    }
    None
}

/// A strip of walls with two ends, such as an angle, a channel or a Z
fn strip(corners: &[Point]) -> Option<Found> {
    let count = corners.len();
    if count < 6 || count % 2 != 0 {
        return None;
    }
    let sides = sides(corners);
    let walls = count / 2 - 1;
    // An end is a side whose neighbours lead there and back, and the other end is opposite to it.
    for start in 0..count / 2 {
        let side = |k: usize| (corners[(start + k) % count], sides[(start + k) % count]);
        // The line half way between the walls' sides, by the side on the way out and the one on the way back
        let mut middles: Vec<(Point, Point, f64)> = Vec::new();
        for wall in 1..=walls {
            let ((a, out), (b, back)) = (side(wall), side(count - wall));
            let along = unit(out);
            let is_parallel = cross(along, unit(back)).abs() < EXACT && dot(out, back) < 0.0;
            let thickness = dot(sub(b, a), left(along));
            if !is_parallel || !(thickness > 0.0) || !(thickness < THIN * long(out).max(long(back))) {
                break;
            }
            middles.push(([a[0] + 0.5 * thickness * left(along)[0], a[1] + 0.5 * thickness * left(along)[1]], along, thickness));
        }
        let (first, last) = (side(0), side(walls + 1));
        let is_square = |end: Point, along: Point| dot(unit(end), along).abs() < EXACT;
        if middles.len() < walls || !is_square(first.1, middles[0].1) || !is_square(last.1, middles[walls - 1].1) {
            continue;
        }
        let half = |(at, way): (Point, Point)| [at[0] + 0.5 * way[0], at[1] + 0.5 * way[1]];
        let mut points = vec![half(first)];
        for pair in middles.windows(2) {
            points.push(crossing(pair[0].0, pair[0].1, pair[1].0, pair[1].1)?);
        }
        points.push(half(last));
        let axis = middles[0].1;
        let walls: Vec<f64> = middles.iter().map(|middle| middle.2).collect();
        // In the section's own axes, around the middle of the area
        let points: Vec<Point> = points.into_iter().map(|point| [dot(point, axis), dot(point, left(axis))]).collect();
        let [x, y] = Profile::Path { points: points.clone(), walls: walls.clone() }.middle();
        let middle = [x * axis[0] - y * axis[1], x * axis[1] + y * axis[0]];
        let points = points.into_iter().map(|point| sub(point, [x, y])).collect();
        return Some(Found { profile: Profile::Path { points, walls }, axis, middle });
    }
    None
}
