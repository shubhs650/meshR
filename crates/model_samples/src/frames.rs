//! Straight members, cut at any angle, and frames of them

use std::f64::consts::TAU;

use geom_api::BodyKind;
use geom_api::vector::{Vector, add, cross, dot, scale, sub, unit};
use geom_model::Model;
use geom_shape::{Curve, Path, Surface};
use section::Profile;

use crate::vessels::exit;
use crate::{Maker, Step, X, Y, Z, ball, cylinder, place, plane, reversed};

type Point = [f64; 2];

/// A section with the material on the left of its loops. Each corner has the radius that it is rounded with.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub loops: Vec<Vec<(Point, f64)>>,
    /// Centre, radius, and whether the material is inside
    pub circles: Vec<(Point, f64, bool)>,
}

/// Where a member is: its section's origin and first axis, and which way it leads. An end is a plane through a point with a normal.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub start: Vector,
    pub along: Vector,
    pub axis: Vector,
    pub ends: [(Vector, Vector); 2],
}

/// What should come of a member
#[derive(Clone, Debug)]
pub struct Expected {
    pub profile: Profile,
    pub axis: Vector,
    /// Where its line starts, meets others and ends
    pub points: Vec<Vector>,
    /// From the line to the middle of the section
    pub offset: Vector,
}

pub struct FrameSample {
    pub name: &'static str,
    pub model: Model,
    /// By body
    pub members: Vec<Expected>,
}

impl Bar {
    /// Cut at right angles
    pub fn between(start: Vector, end: Vector, axis: Vector) -> Bar {
        let along = unit(sub(end, start)).expect("it has a length");
        let axis = unit(sub(axis, scale(along, dot(axis, along)))).expect("it isn't along the member");
        Bar { start, along, axis, ends: [(start, along), (end, along)] }
    }

    /// With another end, through a point across a normal
    pub fn cut(mut self, end: usize, at: Vector, normal: Vector) -> Bar {
        self.ends[end] = (at, unit(normal).expect("it has a direction"));
        self
    }

    fn at(&self, [x, y]: Point, end: usize) -> Vector {
        let base = add(self.start, add(scale(self.axis, x), scale(cross(self.along, self.axis), y)));
        let (origin, normal) = self.ends[end];
        add(base, scale(self.along, dot(sub(origin, base), normal) / dot(self.along, normal)))
    }
}

/// Between two corners of a rounded loop: the place where the rounding at each starts and ends, and its centre
fn rounded(ring: &[(Point, f64)]) -> Vec<[Point; 3]> {
    let count = ring.len();
    (0..count).map(|k| {
        let [before, (at, radius), after] = [(k + count - 1) % count, k, (k + 1) % count].map(|k| ring[k]);
        let way = |to: Point| {
            let way = [to[0] - at[0], to[1] - at[1]];
            let long = (way[0] * way[0] + way[1] * way[1]).sqrt();
            [way[0] / long, way[1] / long]
        };
        let (a, b) = (way(before.0), way(after.0));
        // Half of the angle between them
        let half = ((a[0] * b[1] - a[1] * b[0]).abs().atan2(a[0] * b[0] + a[1] * b[1])) / 2.0;
        let (far, deep) = (radius / half.tan(), radius / half.sin());
        let middle = [a[0] + b[0], a[1] + b[1]];
        let long = (middle[0] * middle[0] + middle[1] * middle[1]).sqrt();
        let along = |way: Point, by: f64| [at[0] + by * way[0], at[1] + by * way[1]];
        [along(a, far), along(b, far), along([middle[0] / long, middle[1] / long], deep)]
    }).collect()
}

impl Maker {
    /// A part of the curve in which a plane cuts a round side of a bar, by the right hand around the bar
    fn slanted(&mut self, bar: &Bar, end: usize, centre: Point, radius: f64, ends: Option<[Point; 2]>) -> Step {
        let normal = bar.ends[end].1;
        let normal = if dot(normal, bar.along) < 0.0 { scale(normal, -1.0) } else { normal };
        let slope = dot(normal, bar.along);
        let long = unit(sub(bar.along, scale(normal, slope))).filter(|_| slope < 1.0 - 1e-12).unwrap_or(bar.axis);
        let own = place(bar.at(centre, end), normal, long);
        let radii = [radius / slope, radius];
        let curve = Curve::Ellipse { place: own, radii };
        let Some(ends) = ends else {
            let start = self.vertex(own.point([radii[0], 0.0, 0.0]));
            return self.edge([start; 2], Path::new(curve, [0.0, TAU], true));
        };
        let points = ends.map(|at| bar.at(at, end));
        let [from, to] = points.map(|point| {
            let [x, y, _] = own.local(point);
            (y / radii[1]).atan2(x / radii[0])
        });
        let ends = points.map(|point| self.vertex(point));
        self.edge(ends, Path::new(curve, [from, from + (to - from).rem_euclid(TAU)], false))
    }

    /// One solid of a section along a line
    pub fn bar(&mut self, name: &str, shape: &Shape, bar: &Bar) {
        let mut inwards = Vec::new();
        // The loops at both ends as seen against the bar
        let mut rings: [Vec<Vec<Step>>; 2] = [Vec::new(), Vec::new()];
        for ring in &shape.loops {
            let count = ring.len();
            let corners = rounded(ring);
            let mut both: [Vec<Step>; 2] = [Vec::new(), Vec::new()];
            for k in 0..count {
                let ([a, b, centre], next) = (corners[k], corners[(k + 1) % count]);
                let radius = ring[k].1;
                let post = |maker: &mut Maker, at: Point| maker.line(bar.at(at, 0), bar.at(at, 1));
                if radius > 0.0 {
                    let is_out = (a[0] - centre[0]) * (b[1] - centre[1]) - (a[1] - centre[1]) * (b[0] - centre[0]) > 0.0;
                    let arcs = [0, 1].map(|end| {
                        if is_out {
                            self.slanted(bar, end, centre, radius, Some([a, b]))
                        } else {
                            let (edge, is_forward) = self.slanted(bar, end, centre, radius, Some([b, a]));
                            (edge, !is_forward)
                        }
                    });
                    let posts = [post(self, a), post(self, b)];
                    let mut around = vec![arcs[0], posts[1], (arcs[1].0, !arcs[1].1), (posts[0].0, !posts[0].1)];
                    if !is_out {
                        around = reversed(&around);
                        inwards.push(self.draft.faces.len());
                    }
                    let middle = bar.at(centre, 0);
                    self.face(&format!("{} corner {}", name, k), cylinder(middle, bar.along, radius), vec![around]);
                    (0..2).for_each(|end| both[end].push(arcs[end]));
                }
                let lines = [0, 1].map(|end| self.line(bar.at(b, end), bar.at(next[0], end)));
                let posts = [post(self, b), post(self, next[0])];
                let around = vec![lines[0], posts[1], (lines[1].0, !lines[1].1), (posts[0].0, !posts[0].1)];
                let way = sub(bar.at(next[0], 0), bar.at(b, 0));
                self.face(&format!("{} side {}", name, k), plane(bar.at(b, 0), unit(cross(way, bar.along)).expect("it has a length")), vec![around]);
                (0..2).for_each(|end| both[end].push(lines[end]));
            }
            let [low, high] = both;
            rings[0].push(low);
            rings[1].push(high);
        }
        for &(centre, radius, is_full) in &shape.circles {
            let both = [0, 1].map(|end| self.slanted(bar, end, centre, radius, None));
            if !is_full {
                inwards.push(self.draft.faces.len());
            }
            self.face(&format!("{} around {}", name, radius), cylinder(bar.at(centre, 0), bar.along, radius), vec![vec![both[0]], reversed(&[both[1]])]);
            (0..2).for_each(|end| rings[end].push(if is_full { vec![both[end]] } else { reversed(&[both[end]]) }));
        }
        for (end, sign) in [(0, -1.0), (1, 1.0)] {
            let (at, normal) = bar.ends[end];
            let normal = scale(normal, if dot(normal, bar.along) * sign < 0.0 { -1.0 } else { 1.0 });
            let loops = rings[end].iter().map(|ring| if end == 0 { reversed(ring) } else { ring.clone() }).collect();
            self.face(&format!("{} end {}", name, end), plane(at, normal), loops);
        }
        self.body(name, BodyKind::Solid, &inwards);
    }
}

fn block([a, b]: Point, [c, d]: Point, radius: f64) -> Vec<(Point, f64)> {
    vec![([a, b], radius), ([c, b], radius), ([c, d], radius), ([a, d], radius)]
}

/// With sharp corners, counterclockwise
fn of_corners(corners: &[Point]) -> Shape {
    Shape { loops: vec![corners.iter().map(|&corner| (corner, 0.0)).collect()], circles: Vec::new() }
}

/// With its middle at the origin, as all that follow
pub fn rectangle(width: f64, height: f64) -> Shape {
    Shape { loops: vec![block([-width / 2.0, -height / 2.0], [width / 2.0, height / 2.0], 0.0)], circles: Vec::new() }
}

pub fn round(radius: f64) -> Shape {
    Shape { loops: Vec::new(), circles: vec![([0.0; 2], radius, true)] }
}

pub fn pipe(radius: f64, wall: f64) -> Shape {
    Shape { loops: Vec::new(), circles: vec![([0.0; 2], radius, true), ([0.0; 2], radius - wall, false)] }
}

/// With round corners, whose radius outside is given
pub fn hollow(width: f64, height: f64, wall: f64, radius: f64) -> Shape {
    let (w, h) = (width / 2.0, height / 2.0);
    let mut inner = block([wall - w, wall - h], [w - wall, h - wall], (radius - wall).max(0.0));
    inner.reverse();
    Shape { loops: vec![block([-w, -h], [w, h], radius), inner], circles: Vec::new() }
}

/// With fillets between the web and the flanges, and its middle at the origin
pub fn i_beam(height: f64, [b1, b2]: [f64; 2], [t1, t2]: [f64; 2], web: f64, fillet: f64) -> Shape {
    let low = -Profile::I { height, widths: [b1, b2], flanges: [t1, t2], web }.middle()[1];
    let (y0, y1, y2, y3) = (low, low + t1, low + height - t2, low + height);
    let half = [
        ([b1 / 2.0, y0], 0.0), ([b1 / 2.0, y1], 0.0), ([web / 2.0, y1], fillet), ([web / 2.0, y2], fillet), ([b2 / 2.0, y2], 0.0), ([b2 / 2.0, y3], 0.0),
    ];
    let mut ring = half.to_vec();
    ring.extend(half.iter().rev().map(|&([x, y], radius)| ([-x, y], radius)));
    Shape { loops: vec![ring], circles: Vec::new() }
}

/// Walls along a chain of points at right angles, with sharp corners outside and round ones inside, and the profile that it is
pub fn strip(points: &[Point], wall: f64, fillet: f64) -> (Shape, Profile) {
    let walls = vec![wall; points.len() - 1];
    let middle = Profile::Path { points: points.to_vec(), walls: walls.clone() }.middle();
    let points: Vec<Point> = points.iter().map(|point| [point[0] - middle[0], point[1] - middle[1]]).collect();
    let ways: Vec<Point> = points.windows(2).map(|pair| {
        let way = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
        let long = way[0].abs() + way[1].abs();
        [way[0] / long, way[1] / long]
    }).collect();
    let mut ring = Vec::new();
    let last = points.len() - 1;
    // Out on the right side, and back on the left one
    for (side, order) in [(1.0, (0..=last).collect::<Vec<usize>>()), (-1.0, (0..=last).rev().collect())] {
        for k in order {
            let (before, after) = (ways[k.max(1) - 1], ways[k.min(last - 1)]);
            let by = 0.5 * wall * side;
            // To the right of both walls
            let mut corner = points[k];
            corner[0] += by * if k == 0 || k == last || before == after { after[1] } else { before[1] + after[1] };
            corner[1] -= by * if k == 0 || k == last || before == after { after[0] } else { before[0] + after[0] };
            // Which is inside of the corner if the path turns to the right there
            let turn = (before[0] * after[1] - before[1] * after[0]) * side;
            ring.push((corner, if k > 0 && k < last && turn < 0.0 { fillet } else { 0.0 }));
        }
    }
    (Shape { loops: vec![ring], circles: Vec::new() }, Profile::Path { points, walls })
}

struct FrameMaker {
    maker: Maker,
    members: Vec<Expected>,
}

impl FrameMaker {
    fn new() -> FrameMaker {
        FrameMaker { maker: Maker::default(), members: Vec::new() }
    }

    fn put(&mut self, shape: &Shape, profile: Profile, bar: &Bar, points: &[Vector], offset: Vector) {
        self.maker.bar(&format!("member {}", self.members.len()), shape, bar);
        self.members.push(Expected { profile, axis: bar.axis, points: points.to_vec(), offset });
    }

    /// A round bar or pipe that stands on a curved surface, and leads from there to a plane through `far`. The surface's normal looks at it. `cut` is where its line meets the surface.
    fn stub(&mut self, surface: &Surface, far: Vector, cut: Vector, radii: &[f64]) {
        let maker = &mut self.maker;
        let name = format!("member {}", self.members.len());
        let way = unit(sub(far, cut)).expect("it has a length");
        let from = sub(cut, scale(way, 0.5));
        let rings: Vec<[Step; 2]> = radii.iter().map(|&radius| [maker.junction(surface, from, way, radius), maker.circle(far, way, radius)]).collect();
        let mut inwards: Vec<usize> = Vec::new();
        for (k, (&radius, &ends)) in radii.iter().zip(&rings).enumerate() {
            let side = maker.tube(&format!("{} around {}", name, radius), from, way, radius, ends, Vec::new());
            if k > 0 {
                inwards.push(side);
            }
        }
        let loops = |end: usize| rings.iter().enumerate().map(|(k, ends)| if k == 0 { vec![ends[end]] } else { reversed(&[ends[end]]) }).collect();
        inwards.push(maker.face(&format!("{} foot", name), surface.clone(), loops(0)));
        maker.face(&format!("{} end", name), plane(far, way), loops(1));
        maker.body(&name, BodyKind::Solid, &inwards);
        let profile = if let [radius, inner] = radii { Profile::Pipe { radius: *radius, wall: radius - inner } } else { Profile::Circle { radius: radii[0] } };
        self.members.push(Expected { profile, axis: if way[1].abs() < 0.9 { Y } else { X }, points: vec![cut, far], offset: [0.0; 3] });
    }

    fn finish(self, name: &'static str) -> FrameSample {
        let model = self.maker.draft.finish().unwrap_or_else(|fault| panic!("{}: {}", name, fault)).model;
        FrameSample { name, model, members: self.members }
    }
}

/// Frames whose lines are known
pub fn frames() -> Vec<FrameSample> {
    let none = [0.0; 3];
    let mut all = Vec::new();

    // Every section, on its own and in some direction, cut at an angle at one end
    let box_of = |width: f64, height: f64, wall: f64| Profile::Box { width, height, wall };
    let i_of = |height: f64, widths: [f64; 2], flanges: [f64; 2], web: f64| Profile::I { height, widths, flanges, web };
    let mut frame = FrameMaker::new();
    let sections = [
        (round(0.03), Profile::Circle { radius: 0.03 }),
        (pipe(0.05, 0.004), Profile::Pipe { radius: 0.05, wall: 0.004 }),
        (rectangle(0.02, 0.1), Profile::Rectangle { width: 0.02, height: 0.1 }),
        (hollow(0.08, 0.12, 0.006, 0.0), box_of(0.08, 0.12, 0.006)),
        (hollow(0.1, 0.1, 0.005, 0.0075), box_of(0.1, 0.1, 0.005)),
        (i_beam(0.2, [0.1; 2], [0.0085; 2], 0.0056, 0.0), i_of(0.2, [0.1; 2], [0.0085; 2], 0.0056)),
        // Smaller fillets than those of real sections, which are more than a tenth of the area of an unequal one this small
        (i_beam(0.2, [0.1; 2], [0.0085; 2], 0.0056, 0.012), i_of(0.2, [0.1; 2], [0.0085; 2], 0.0056)),
        (i_beam(0.3, [0.15, 0.1], [0.012, 0.02], 0.008, 0.01), i_of(0.3, [0.15, 0.1], [0.012, 0.02], 0.008)),
        strip(&[[0.1, 0.0], [0.0, 0.0], [0.0, 0.075]], 0.008, 0.01),
        strip(&[[0.075, 0.0], [0.0, 0.0], [0.0, 0.2], [0.075, 0.2]], 0.01, 0.01),
        strip(&[[-0.06, 0.0], [0.0, 0.0], [0.0, 0.15], [0.06, 0.15]], 0.006, 0.0),
        strip(&[[0.05, 0.02], [0.05, 0.0], [0.0, 0.0], [0.0, 0.15], [0.05, 0.15], [0.05, 0.13]], 0.002, 0.0),
        // Two of its sides are two faces each, and its outline starts between those of one.
        (
            of_corners(&[[0.0, -0.05], [0.02, -0.05], [0.02, 0.01], [0.02, 0.05], [-0.02, 0.05], [-0.02, -0.05]]),
            Profile::Rectangle { width: 0.04, height: 0.1 },
        ),
    ];
    for (k, (shape, profile)) in sections.into_iter().enumerate() {
        let turn = 0.7 * k as f64;
        let start = [k as f64, 0.3, -0.2];
        let end = add(start, [0.5 * turn.cos(), 0.5 * turn.sin(), 1.5]);
        // The first cut is steep, so that the edges at that end lead more along the member than across it.
        let bar = Bar::between(start, end, [turn.sin(), 0.4, 0.1 * turn]).cut(1, end, [0.3, 0.0, 1.0]);
        let bar = if k % 3 == 2 { bar.cut(0, start, add(scale(bar.along, 0.6), bar.axis)) } else { bar };
        frame.put(&shape, profile, &bar, &[start, end], none);
    }
    all.push(frame.finish("sections"));

    // Two columns and a beam between their flanges, which is flush with their tops, and a smaller one at a web
    let mut frame = FrameMaker::new();
    let (mut column, own) = (i_beam(0.2, [0.2; 2], [0.015; 2], 0.009, 0.018), i_of(0.2, [0.2; 2], [0.015; 2], 0.009));
    // Its outline starts with a side across the web.
    column.loops[0].rotate_left(1);
    let (beam, beams) = (i_beam(0.3, [0.15; 2], [0.0107; 2], 0.0071, 0.015), i_of(0.3, [0.15; 2], [0.0107; 2], 0.0071));
    // The columns' webs lie in the plane of the frame.
    for x in [0.0, 4.0] {
        frame.put(&column, own.clone(), &Bar::between([x, 0.0, 0.0], [x, 0.0, 3.0], Y), &[[x, 0.0, 0.0], [x, 0.0, 2.85]], none);
    }
    frame.put(&beam, beams.clone(), &Bar::between([0.1, 0.0, 2.85], [3.9, 0.0, 2.85], Y), &[[0.0, 0.0, 2.85], [4.0, 0.0, 2.85]], none);
    let (small, own) = (i_beam(0.16, [0.082; 2], [0.0074; 2], 0.005, 0.009), i_of(0.16, [0.082; 2], [0.0074; 2], 0.005));
    frame.put(&small, own, &Bar::between([0.0, 0.0045, 2.85], [0.0, 2.0, 2.85], X), &[[0.0, 0.0, 2.85], [0.0, 2.0, 2.85]], none);
    all.push(frame.finish("portal"));

    // A purlin across two rafters, which goes on beyond one of them, and another rafter that ends just beyond its line
    let mut frame = FrameMaker::new();
    for y in [0.0, 2.0] {
        frame.put(&beam, beams.clone(), &Bar::between([-1.0, y, 0.0], [1.0, y, 0.0], Y), &[[-1.0, y, 0.0], [0.05, y, 0.0], [1.0, y, 0.0]], none);
    }
    frame.put(&beam, beams.clone(), &Bar::between([-1.0, 4.0, 0.0], [0.08, 4.0, 0.0], Y), &[[-1.0, 4.0, 0.0], [0.05, 4.0, 0.0]], none);
    let (shape, profile) = strip(&[[0.05, 0.0], [0.0, 0.0], [0.0, 0.12], [0.05, 0.12]], 0.007, 0.0);
    // It stands on the rafters, 0.1235 / 2 above them: its height is 0.127.
    let high = 0.15 + 0.0635;
    let line = |y: f64| [0.05, y, 0.0];
    frame.put(&shape, profile, &Bar::between([0.05, -0.5, high], [0.05, 4.02, high], X), &[line(-0.5), line(0.0), line(2.0), line(4.0)], [0.0, 0.0, high]);
    all.push(frame.finish("purlin"));

    // A box goes on as a smaller one, with their lower sides flush and a small gap between them.
    let mut frame = FrameMaker::new();
    frame.put(&hollow(0.1, 0.2, 0.01, 0.0), box_of(0.1, 0.2, 0.01), &Bar::between(none, [1.9995, 0.0, 0.0], Y), &[none, [2.0, 0.0, 0.0]], none);
    let low = -0.025;
    frame.put(
        &hollow(0.1, 0.15, 0.008, 0.0), box_of(0.1, 0.15, 0.008), &Bar::between([3.5, 0.0, low], [2.0005, 0.0, low], Y), &[[3.5, 0.0, 0.0], [2.0, 0.0, 0.0]],
        [0.0, 0.0, low],
    );
    all.push(frame.finish("splice"));

    // Four pipes cut at half the angle between them, one of which is higher than the others
    let mut frame = FrameMaker::new();
    let corners = [none, [2.0, 0.0, 0.0], [2.0, 1.5, 0.0], [0.0, 1.5, 0.0]];
    for k in 0..4 {
        let (a, b, before, after) = (corners[k], corners[(k + 1) % 4], corners[(k + 3) % 4], corners[(k + 2) % 4]);
        let way = |from: Vector, to: Vector| unit(sub(to, from)).expect("they differ");
        let bar = Bar::between(a, b, Z).cut(0, a, add(way(before, a), way(a, b))).cut(1, b, add(way(a, b), way(b, after)));
        frame.put(&pipe(0.05, 0.005), Profile::Pipe { radius: 0.05, wall: 0.005 }, &bar, &[a, b], none);
    }
    all.push(frame.finish("ring of pipes"));

    // Two flat bars that cross, one before and one behind the plane of the columns that they lead to
    let mut frame = FrameMaker::new();
    let (post, posts) = (hollow(0.12, 0.12, 0.008, 0.0), box_of(0.12, 0.12, 0.008));
    let slope = 2.0 / 3.0;
    for x in [0.0, 3.0] {
        let points = [[x, 0.0, -0.5], [x, 0.0, 0.0], [x, 0.0, 2.0], [x, 0.0, 2.5]];
        frame.put(&post, posts.clone(), &Bar::between(points[0], points[3], X), &points, none);
    }
    for side in [-1.0, 1.0] {
        let y = 0.005 * side;
        let at = |x: f64| [x, y, 1.0 + side * slope * (x - 1.5)];
        let bar = Bar::between(at(0.06), at(2.94), Y).cut(0, at(0.06), X).cut(1, at(2.94), X);
        let on_line = |x: f64| [x, 0.0, at(x)[2]];
        let mut flat = rectangle(0.01, 0.08);
        // Its outline starts with a long side.
        flat.loops[0].rotate_left(1);
        frame.put(&flat, Profile::Rectangle { width: 0.01, height: 0.08 }, &bar, &[on_line(0.0), on_line(1.5), on_line(3.0)], [0.0, y, 0.0]);
    }
    all.push(frame.finish("cross brace"));

    // Two square bars, each on one of its edges, that pass each other closely and don't touch
    let mut frame = FrameMaker::new();
    let square = Profile::Rectangle { width: 0.1, height: 0.1 };
    let half = 0.05 * 2f64.sqrt();
    for (a, b, side) in [([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], Y), ([0.0, -1.0, 2.0 * half + 0.01], [0.0, 1.0, 2.0 * half + 0.01], X)] {
        frame.put(&rectangle(0.1, 0.1), square.clone(), &Bar::between(a, b, add(side, Z)), &[a, b], none);
    }
    all.push(frame.finish("bars that pass"));

    // A rail beside a post, whose line moves to that of the post, and a bar that ends on the rail, beyond the post's line
    let mut frame = FrameMaker::new();
    frame.put(&rectangle(0.2, 0.2), Profile::Rectangle { width: 0.2, height: 0.2 }, &Bar::between(none, [0.0, 0.0, 2.0], X), &[none, [0.0, 0.0, 1.0], [0.0, 0.0, 2.0]], none);
    let rail = [[0.0, -1.0, 1.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.5, 1.0]];
    frame.put(&rectangle(0.1, 0.12), Profile::Rectangle { width: 0.1, height: 0.12 }, &Bar::between([-0.15, -1.0, 1.0], [-0.15, 1.5, 1.0], X), &rail, [-0.15, 0.0, 0.0]);
    frame.put(&round(0.02), Profile::Circle { radius: 0.02 }, &Bar::between([2.0, 1.0, 1.0], [-0.1, 1.0, 1.0], Y), &[[2.0, 1.0, 1.0], [0.0, 1.0, 1.0]], none);
    all.push(frame.finish("rail"));

    // A post beside two beams that cross at an angle, one above the other. Its line has to meet both.
    let mut frame = FrameMaker::new();
    let slant = 0.5f64.sqrt();
    for (z, way) in [(0.0, X), (2.0, [slant, slant, 0.0])] {
        let at = |t: f64| add([0.0, 0.0, z], scale(way, t));
        frame.put(&rectangle(0.2, 0.3), Profile::Rectangle { width: 0.2, height: 0.3 }, &Bar::between(at(-1.0), at(1.0), cross(Z, way)), &[at(-1.0), at(0.0), at(1.0)], none);
    }
    // Right beside the first beam, and touching the second one with an edge
    let (x, y) = (0.13 - (0.1 + 0.03 * 2f64.sqrt()) * 2f64.sqrt(), 0.13);
    let line = [[0.0, 0.0, -0.5], [0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 0.0, 2.5]];
    frame.put(&rectangle(0.06, 0.06), Profile::Rectangle { width: 0.06, height: 0.06 }, &Bar::between([x, y, -0.5], [x, y, 2.5], X), &line, [x, y, 0.0]);
    all.push(frame.finish("post beside two beams"));

    // Pipes and a bar on curved faces: across a shell, leaning against one, and beside the middle of a head. Their lines go on to the surface that these faces are part of, which
    // is up to 0.0023 beyond the outermost place of a face.
    let mut frame = FrameMaker::new();
    let shell = cylinder(none, Z, 1.0);
    frame.stub(&shell, [2.0, 0.0, -1.0], [1.0, 0.0, -1.0], &[0.05, 0.046]);
    frame.stub(&shell, [2.0, 0.0, 1.5], [1.0, 0.0, 0.75], &[0.06, 0.05]);
    frame.stub(&ball([0.0, 0.0, 5.0], Z, 1.0), [0.6, 0.0, 8.0], [0.6, 0.0, 5.8], &[0.05]);
    all.push(frame.finish("on curved faces"));

    // Its web goes on where its flanges have ended.
    let mut maker = Maker::default();
    let (deep, wide, thick, web) = (0.2, 0.1, 0.008, 0.006);
    maker.boxes("coped", &[
        [[0.0, -web / 2.0, -deep / 2.0], [2.0, web / 2.0, deep / 2.0]], [[0.04, -wide / 2.0, -deep / 2.0], [1.95, wide / 2.0, thick - deep / 2.0]],
        [[0.04, -wide / 2.0, deep / 2.0 - thick], [1.95, wide / 2.0, deep / 2.0]],
    ]);
    let frame = FrameMaker { maker, members: vec![Expected { profile: i_of(deep, [wide; 2], [thick; 2], web), axis: Y, points: vec![none, [2.0, 0.0, 0.0]], offset: none }] };
    all.push(frame.finish("coped beam"));
    all
}

/// Solids that are no frame, with the name of the reason
pub fn other_solids() -> Vec<(&'static str, Model, &'static str)> {
    let mut all = Vec::new();
    let mut put = |name: &'static str, reason: &'static str, build: &dyn Fn(&mut Maker)| {
        let mut maker = Maker::default();
        build(&mut maker);
        all.push((name, maker.draft.finish().unwrap_or_else(|fault| panic!("{}: {}", name, fault)).model, reason));
    };
    let bar = |maker: &mut Maker, shape: &Shape, a: Vector, b: Vector, axis: Vector| maker.bar(&format!("bar at {:?}", a), shape, &Bar::between(a, b, axis));
    put("cube", "not-a-member", &|maker| maker.boxes("cube", &[[[0.0; 3], [1.0; 3]]]));
    put("plate with a rib", "not-a-member", &|maker| maker.boxes("plate", &[[[0.0; 3], [1.0, 1.0, 0.02]], [[0.4, 0.4, 0.0], [0.42, 0.9, 0.3]]]));
    put("tapered bar", "not-a-member", &|maker| {
        maker.hoop("taper", &[[0.05, 0.0], [0.1, 0.0], [0.08, 1.0], [0.05, 1.0]]);
    });
    put("bar with a collar", "not-a-member", &|maker| maker.boxes("collar", &[[[0.0; 3], [0.1, 0.1, 2.0]], [[-0.05, -0.05, 0.6], [0.15, 0.15, 0.62]]]));
    put("bar with a collar half way", "not-a-member", &|maker| maker.boxes("collar", &[[[0.0; 3], [0.1, 0.1, 2.0]], [[-0.05, -0.05, 0.95], [0.15, 0.15, 1.05]]]));
    put("tee", "not-supported", &|maker| maker.boxes("tee", &[[[0.0; 3], [0.1, 0.01, 1.0]], [[0.045, 0.0, 0.0], [0.055, 0.1, 1.0]]]));
    put("notched bar", "not-supported", &|maker| maker.boxes("notched", &[[[0.0; 3], [0.1, 0.07, 1.0]], [[0.0; 3], [0.07, 0.1, 1.0]]]));
    // The section is right half way along, and its area there times the length is the volume.
    put("bar that gets lower", "not-a-member", &|maker| {
        let corners = |x: f64, high: f64| [[x, 0.0, 0.0], [x, 0.1, 0.0], [x, 0.1, high], [x, 0.0, high]];
        let (a, b) = (corners(0.0, 0.25), corners(2.0, 0.05));
        maker.flat("start", &[a[3], a[2], a[1], a[0]], Vec::new());
        maker.flat("end", &b, Vec::new());
        (0..4).for_each(|k| { maker.flat(&format!("side {}", k), &[a[k], a[(k + 1) % 4], b[(k + 1) % 4], b[k]], Vec::new()); });
        maker.body("lower", BodyKind::Solid, &[]);
    });
    put("post with a thick foot", "not-a-member", &|maker| maker.boxes("post", &[[[0.0; 3], [0.1, 0.1, 1.0]], [[-0.1, -0.1, 0.0], [0.2, 0.2, 0.05]]]));
    let along = |maker: &mut Maker, shape: &Shape| maker.bar("bar", shape, &Bar::between([0.0; 3], [2.0, 0.0, 0.0], Z));
    let hole = |low: Point, high: Point| {
        let mut shape = rectangle(0.2, 0.1);
        let mut inner = block(low, high, 0.0);
        inner.reverse();
        shape.loops.push(inner);
        shape
    };
    put("box with thicker sides", "not-supported", &|maker| along(maker, &hole([-0.089, -0.04], [0.089, 0.04])));
    put("box with its hole aside", "not-supported", &|maker| along(maker, &hole([-0.085, -0.04], [0.095, 0.04])));
    put("pipe with its hole aside", "not-supported", &|maker| {
        along(maker, &Shape { loops: Vec::new(), circles: vec![([0.0; 2], 0.05, true), ([0.005, 0.0], 0.04, false)] })
    });
    put("very round bar", "not-supported", &|maker| along(maker, &Shape { loops: vec![block([0.0; 2], [0.1, 0.1], 0.045)], circles: Vec::new() }));
    let mirrored = |half: &[Point]| {
        let other: Vec<Point> = half.iter().rev().map(|&[x, y]| [-x, y]).collect();
        of_corners(&[half, &other[..]].concat())
    };
    put("beam with a web that gets thicker", "not-supported", &|maker| {
        along(maker, &mirrored(&[[0.05, 0.0], [0.05, 0.01], [0.004, 0.01], [0.006, 0.19], [0.05, 0.19], [0.05, 0.2]]))
    });
    put("beam with a flange that gets wider", "not-supported", &|maker| {
        along(maker, &mirrored(&[[0.05, 0.0], [0.05, 0.01], [0.005, 0.01], [0.005, 0.19], [0.045, 0.19], [0.05, 0.2]]))
    });
    put("beam with a flange that gets narrower", "not-supported", &|maker| {
        let mut shape = mirrored(&[[0.05, 0.0], [0.045, 0.01], [0.005, 0.01], [0.005, 0.19], [0.05, 0.19], [0.05, 0.2]]);
        shape.loops[0].rotate_left(2);
        along(maker, &shape);
    });
    put("angle with a bevelled toe", "not-supported", &|maker| {
        along(maker, &of_corners(&[[0.0, 0.0], [0.1, 0.0], [0.09, 0.01], [0.01, 0.01], [0.01, 0.1], [0.0, 0.1]]))
    });
    put("two bars side by side", "no-joint", &|maker| {
        bar(maker, &rectangle(0.1, 0.1), [0.0; 3], [2.0, 0.0, 0.0], Z);
        bar(maker, &rectangle(0.1, 0.12), [1.0, 0.1, 0.0], [3.0, 0.1, 0.0], Z);
    });
    // Its line would have to be straight and meet two that lie on different sides of it.
    put("beam beside two posts", "no-joint", &|maker| {
        bar(maker, &rectangle(0.2, 0.2), [0.0, 0.0, 0.0], [0.0, 0.0, 2.0], X);
        bar(maker, &rectangle(0.2, 0.2), [2.0, 0.1, 0.0], [2.0, 0.1, 2.0], X);
        bar(maker, &rectangle(0.05, 0.1), [0.1, 0.05, 1.0], [1.9, 0.05, 1.0], Y);
    });
    all
}
