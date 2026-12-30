//! crates: geom_api geom_shape
//! build: release
//! Curves and surfaces: derivatives against differences, B-splines against shapes that are known, and nearest points against
//! dense samples. A seed may be given.

use std::f64::consts::TAU;

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_shape::{Basic, Crossing, Curve, Fan, Free, Kind, Onto, Path, Piece, Place, SplineCurve, SplineSurface, Surface, Swept, Turned};

struct Random(u64);

impl Random {
    /// From -1 to 1
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (self.0 >> 12) as f64 / (1u64 << 51) as f64 - 1.0
    }

    fn within(&mut self, [low, high]: [f64; 2]) -> f64 {
        low + (high - low) * (self.next() + 1.0) / 2.0
    }

    fn vector(&mut self, size: f64) -> Vector {
        [size * self.next(), size * self.next(), size * self.next()]
    }

    fn place(&mut self) -> Place {
        let origin = self.vector(3.0);
        loop {
            if let Some(place) = Place::along(origin, self.vector(1.0), self.vector(1.0)) {
                return place;
            }
        }
    }

    /// Knots that grow, some of them twice, with full ends or not
    fn knots(&mut self, degree: usize, points: usize, has_full_ends: bool) -> Vec<f64> {
        let mut t = self.next();
        let mut knots = Vec::new();
        while knots.len() < points + degree + 1 {
            let place = knots.len();
            let is_end = has_full_ends && (place > 0 && place <= degree || place > points);
            let is_double = degree > 2 && self.next() > 0.6 && place > degree + 1 && place < points && knots[place - 1] > knots[place - 2];
            if !is_end && !is_double {
                t += 0.2 + (self.next() + 1.0) / 2.0;
            }
            knots.push(t);
        }
        knots
    }

    fn weights(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.within([0.4, 2.0])).collect()
    }
}

/// A full circle of radius 1 around z, in four quarters
fn circle(place: &Place, radius: f64) -> SplineCurve {
    let corners = [[1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1], [0, -1], [1, -1], [1, 0]];
    let points: Vec<Vector> = corners.iter().map(|&[x, y]| place.point([radius * x as f64, radius * y as f64, 0.0])).collect();
    let weights: Vec<f64> = (0..9).map(|k| if k % 2 == 0 { 1.0 } else { 0.5f64.sqrt() }).collect();
    let knots = [0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4].map(f64::from).to_vec();
    SplineCurve::new(2, knots, &points, Some(&weights)).expect("a circle")
}

fn random_spline(random: &mut Random, degree: usize, count: usize) -> SplineCurve {
    let points: Vec<Vector> = (0..count).map(|k| add([k as f64, 0.0, 0.0], random.vector(1.0))).collect();
    let has_full_ends = random.next() > -0.5;
    let knots = random.knots(degree, count, has_full_ends);
    let weights = random.weights(count);
    SplineCurve::new(degree, knots, &points, (random.next() > 0.0).then_some(&weights[..])).expect("a curve")
}

fn curves(random: &mut Random) -> Vec<(&'static str, Path)> {
    let mut all = Vec::new();
    for _ in 0..6 {
        let direction = random.vector(2.0);
        let line = Curve::Line { start: random.vector(3.0), direction };
        let arc_start = random.within([-4.0, 7.0]);
        let arc = [arc_start, arc_start + random.within([0.3, 6.2])];
        let ellipse = Curve::Ellipse { place: random.place(), radii: [2.0, random.within([0.3, 3.0])] };
        let hyperbola = Curve::Hyperbola { place: random.place(), radii: [1.0, random.within([0.3, 2.0])] };
        let parabola = Curve::Parabola { place: random.place(), focal: random.within([0.2, 1.0]) };
        all.push(("line", Path::new(line.clone(), [-0.5, 2.0], false)));
        all.push(("arc", Path::new(Curve::Ellipse { place: random.place(), radii: [2.0; 2] }, arc, false)));
        all.push(("circle", Path::new(Curve::Ellipse { place: random.place(), radii: [1.5; 2] }, [arc[0], arc[0] + TAU], true)));
        all.push(("ellipse", Path::new(ellipse.clone(), [arc[0], arc[0] + TAU], true)));
        all.push(("part of an ellipse", Path::new(ellipse.clone(), arc, false)));
        all.push(("hyperbola", Path::new(hyperbola, [-1.5, 1.0], false)));
        all.push(("parabola", Path::new(parabola, [-1.0, 2.0], false)));
        for degree in 1..=5 {
            let count = degree + 1 + (random.next().abs() * 8.0) as usize;
            let spline = Curve::Spline(random_spline(random, degree, count));
            let range = spline.range();
            all.push(("spline", Path::new(spline, range, false)));
        }
        let round = Curve::Spline(circle(&random.place(), 2.0));
        all.push(("circle as a spline", Path::new(round, [0.0, 4.0], true)));
        // A line, then a part of an ellipse backwards
        let start = ellipse.at(2.0).point;
        let line = Curve::Line { start, direction: random.vector(2.0) };
        let chain = Curve::Chain(vec![Piece { curve: ellipse, ends: [0.5, 2.0] }, Piece { curve: line, ends: [0.0, 1.5] }]);
        all.push(("chain", Path::new(chain, [0.0, 2.0], false)));
        let mut corners: Vec<Vector> = (0..4 + (random.next().abs() * 4.0) as usize).map(|_| random.vector(2.0)).collect();
        corners.push(corners[0]);
        let ring = Curve::Spline(SplineCurve::through(&corners).expect("a polygon"));
        all.push(("polygon", Path::new(ring, [0.0, corners.len() as f64 - 1.0], true)));
    }
    all
}

/// Curves on surfaces that are nearest to others
fn projected(random: &mut Random) -> Vec<(&'static str, Path)> {
    let surfaces = surfaces(random);
    surfaces.into_iter().map(|(name, surface, range)| {
        let ends = [0.35, 0.45].map(|part| {
            let uv = range.map(|[low, high]| low + part * (high - low));
            add(surface.at(uv).point, random.vector(0.05))
        });
        let curve = Curve::Line { start: ends[0], direction: sub(ends[1], ends[0]) };
        (name, Path::new(Curve::Onto(Box::new(Onto { curve, surface })), [0.0, 1.0], false))
    }).collect()
}

/// What lies beside a surface has its normals, and leads back to the same parameters.
fn raised(random: &mut Random) {
    let mut count = 0;
    for (name, surface, range) in surfaces(random) {
        for by in [0.03, -0.02] {
            let raised = surface.raised(by);
            for _ in 0..100 {
                let uv = range.map(|range| random.within(range));
                let at = surface.at(uv);
                let point = add(at.point, scale(at.normal, by));
                // Steep hills fold when they are raised, and then another part of them is nearer.
                if at.bends().is_none_or(|bends| bends.iter().any(|bend| bend.abs() * 0.03 > 0.5)) || surface.project(point).distance < by.abs() - 1e-9 {
                    continue;
                }
                count += 1;
                let on = raised.project(point);
                assert!(on.distance < 1e-11, "{} beside by {}: {} away", name, by, on.distance);
                is_near(name, raised.at(on.uv).normal, at.normal, 1e-9);
                let back = raised.raised(-by).project(at.point).distance;
                assert!(back < 1e-12, "{}: {} away after both ways", name, back);
            }
        }
    }
    assert!(count > 9000, "only {} places", count);
}

/// Lines and circles are found in curves of other kinds, and nothing else is taken for one.
fn plain(random: &mut Random) {
    for _ in 0..20 {
        let place = random.place();
        let of = |place: Place, kind: Kind| Surface::Basic(Basic { place, kind });
        let radius = random.within([1.0, 2.0]);
        let pipe = of(place, Kind::Cylinder { radius });
        let angles = [random.within([0.0, 2.0]), random.within([0.5, 4.0])];
        let guide = Curve::Ellipse { place, radii: [radius + 0.1; 2] };
        let crossing = |other: Surface, guide: Curve, range: [f64; 2], closes: bool| {
            Path::new(Curve::Crossing(Box::new(Crossing::new([pipe.clone(), other], guide, range))), range, closes)
        };
        let flat = of(place.moved([0.0, 0.0, 0.05]), Kind::Plane);
        for (range, closes) in [([0.0, TAU], true), ([angles[0], angles[0] + angles[1]], false)] {
            let path = crossing(flat.clone(), guide.clone(), range, closes);
            let found = path.plain(1e-10).expect("a circle");
            let Curve::Ellipse { place: own, radii } = found.curve() else { panic!("{:?} isn't a circle", found.curve()) };
            assert!((radii[0] - radius).abs() < 1e-11 && distance(own.origin, flat.at([0.0; 2]).point) < 1e-11);
            for part in [0.0, 0.3, 0.9, 1.0] {
                let at = |path: &Path| path.at(path.range().low + part * (path.range().high - path.range().low)).point;
                is_near("a circle", at(&found), at(&path), 1e-10);
            }
        }
        // Across the axis and slanted, it is a line and an ellipse.
        let along = Place { x: place.y, y: place.z, z: place.x, ..place };
        let line = Curve::Line { start: place.point([0.4, (radius * radius - 0.25).sqrt(), 0.0]), direction: place.z };
        let found = crossing(of(along.moved([0.0, 0.0, 0.5]), Kind::Plane), line, [-1.0, 2.0], false).plain(1e-10).expect("a line");
        assert!(matches!(found.curve(), Curve::Line { .. }) && (length(found.at(0.5).first) - 3.0).abs() < 1e-9);
        let slanted = Place::along(place.origin, add(place.z, scale(place.x, 0.01)), place.x).expect("a place");
        assert!(crossing(of(slanted, Kind::Plane), guide.clone(), [0.0, TAU], true).plain(1e-6).is_none(), "an ellipse isn't a circle");
    }
}

/// The curve where two pipes meet, as a spline. It has to be the same curve, whether or not the parameter of its guide runs evenly.
fn splined(random: &mut Random) {
    for _ in 0..12 {
        let place = random.place();
        let along = Place { x: place.y, y: place.z, z: place.x, ..place };
        let (large, small) = (random.within([1.0, 2.0]), random.within([0.2, 0.6]));
        let surfaces = [(place, large), (along, small)].map(|(place, radius)| Surface::Basic(Basic { place, kind: Kind::Cylinder { radius } }));
        // Around the small pipe, a bit beside the crossing
        let circle = Curve::Ellipse { place: along.moved([0.0, 0.0, large]), radii: [1.05 * small; 2] };
        let count = 14;
        let corners: Vec<Vector> = (0..=count).map(|k| circle.at(0.4 + 4.0 * k as f64 / count as f64).point).collect();
        // Pieces of degree 2 that are up to five times as long as others have jumps in how fast they run.
        let mut knots = vec![0.0; 3];
        (1..count - 1).for_each(|_| knots.push(knots[knots.len() - 1] + random.within([0.2, 1.0])));
        knots.extend([knots[knots.len() - 1] + 1.0; 3]);
        let uneven = Curve::Spline(SplineCurve::new(2, knots, &corners, None).expect("a spline"));
        for (guide, closes) in [(circle, true), (uneven, false)] {
            let range = guide.range();
            let path = Path::new(Curve::Crossing(Box::new(Crossing::new(surfaces.clone(), guide, range))), range, closes);
            let near = 1e-9;
            let found = path.spline(near).expect("a spline");
            assert_eq!(found.range().period.is_some(), closes);
            let place = |path: &Path, part: f64| path.at(path.range().low + part * (path.range().high - path.range().low));
            for part in [0.0, 1.0] {
                is_near("the end of a spline", place(&found, part).point, place(&path, part).point, 1e-12);
            }
            for k in 0..=100 {
                let part = k as f64 / 100.0;
                let away = found.project(place(&path, part).point).distance;
                assert!(away <= 2.0 * near, "a spline is {:e} beside the curve", away);
                let on = place(&found, part);
                let away = surfaces.iter().map(|surface| surface.project(on.point).distance).fold(0.0, f64::max);
                assert!(away <= 2.0 * near && (length(on.first) - 1.0).abs() < 1e-4, "a spline is {:e} beside a surface, at a speed of {}", away, length(on.first));
            }
        }
    }
    let line = |from: Vector, to: Vector| Piece { curve: Curve::Line { start: from, direction: sub(to, from) }, ends: [0.0, 1.0] };
    let corner = Curve::Chain(vec![line([0.0; 3], [1.0, 0.0, 0.0]), line([1.0, 0.0, 0.0], [1.0, 1.0, 0.0])]);
    assert!(Path::new(corner, [0.0, 2.0], false).spline(1e-9).is_none(), "no spline goes around a corner");
}

fn free(spline: SplineSurface, closes: [bool; 2]) -> Surface {
    Surface::Free(Box::new(Free::new(spline, closes)))
}

fn turned(place: Place, curve: Curve) -> Surface {
    let range = curve.range();
    Surface::Turned(Box::new(Turned::new(place, curve, range, false)))
}

/// The curve where a plane meets a sheet that is folded back on itself, so that its two leaves are close. It has to stay on the leaf beside its guide.
fn folded(random: &mut Random) {
    for gap in [0.4, 0.1, 0.02] {
        let profile = [[3.0, 0.0], [2.2, 0.0], [1.4, 0.0], [0.6, 0.0], [0.0, 0.0], [0.0, gap], [0.6, gap], [1.4, gap], [2.2, gap], [3.0, gap]];
        let place = random.place();
        let points: Vec<Vec<Vector>> = profile.iter().map(|&[x, y]| [0.0, 1.0, 2.0].map(|z| place.point([x, y, z])).to_vec()).collect();
        let knots = [[0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 7, 7, 7].map(f64::from).to_vec(), [0, 0, 1, 2, 2].map(f64::from).to_vec()];
        let sheet = free(SplineSurface::new([3, 1], knots, &points, None).expect("a surface"), [false; 2]);
        let slope = random.within([0.1, 0.5]);
        let across = Place::along(place.point([0.0, 0.0, 0.2]), sub(place.z, scale(place.x, slope)), place.y).expect("a place");
        let flat = Surface::Basic(Basic { place: across, kind: Kind::Plane });
        for (leaf, beside) in [(0.0, -0.1 * gap), (gap, 0.1 * gap)] {
            let [start, end] = [2.8, 0.9].map(|x| place.point([x, leaf + beside, 0.2 + slope * x]));
            let guide = Curve::Line { start, direction: sub(end, start) };
            let path = Path::new(Curve::Crossing(Box::new(Crossing::new([sheet.clone(), flat.clone()], guide, [0.0, 1.0]))), [0.0, 1.0], false);
            for k in 0..=200 {
                let t = k as f64 / 200.0;
                let on = path.at(t);
                let away = [&sheet, &flat].map(|surface| surface.project(on.point).distance);
                assert!(away.iter().all(|&away| away < 1e-11), "{:?} away from a folded sheet and a plane at {}", away, t);
                let [_, y, _] = place.local(on.point);
                assert!((y - leaf).abs() < 0.3 * gap, "at {} the curve is at {} and not on the leaf at {}", t, y, leaf);
                if k > 0 && k < 200 {
                    let [before, after] = [-1e-5, 1e-5].map(|by| path.point(t + by));
                    is_near("a folded sheet", scale(sub(after, before), 0.5e5), on.first, 1e-5);
                }
            }
        }
    }
}

/// Each with a range to take samples from
fn surfaces(random: &mut Random) -> Vec<(&'static str, Surface, [[f64; 2]; 2])> {
    let turn = [0.0, TAU];
    let mut all = Vec::new();
    for round in 0..4 {
        let place = random.place();
        let mut basic = |name, kind, v| all.push((name, Surface::Basic(Basic { place, kind }), [turn, v]));
        basic("plane", Kind::Plane, [-3.0, 3.0]);
        basic("cylinder", Kind::Cylinder { radius: 1.5 }, [-3.0, 3.0]);
        basic("cone", Kind::Cone { radius: 1.0, slope: 0.7 }, [-1.0, 2.0]);
        basic("sphere", Kind::Sphere { radius: 2.0 }, [-1.5, 1.5]);
        basic("torus", Kind::Torus { major: 2.0, minor: 0.7 }, turn);
        for slope in [0.7, -0.4] {
            let cone = Basic { place, kind: Kind::Cone { radius: 1.0, slope } };
            all.push(("fan", Surface::Fan(Fan::new(&cone, random.within(turn)).expect("a cone")), [[-1.0, 1.0], [0.2, 3.0]]));
        }

        // Hills over a plane, on lines that aren't at right angles
        for shear in [0.0, 1.0, 3.0] {
            let (count, row) = (4 + round, 6);
            let point = |i: usize, j: usize| [i as f64 + shear * j as f64, j as f64, 0.0];
            let points: Vec<Vec<Vector>> = (0..count).map(|i| (0..row).map(|j| add(point(i, j), random.vector(0.4))).collect()).collect();
            let knots = [random.knots(3, count, true), random.knots(2, row, round % 2 == 0)];
            let weights: Vec<Vec<f64>> = (0..count).map(|_| random.weights(row)).collect();
            let spline = SplineSurface::new([3, 2], knots, &points, (round > 1).then_some(&weights[..])).expect("a surface");
            let range = spline.range();
            all.push(("hills", free(spline, [false; 2]), range));
        }

        // A profile that stays away from the axis, and isn't in a plane with it
        let profile = Curve::Spline(random_spline(random, 3, 6).map(|[x, y, z]| place.point([3.0 + y, 0.5 * z, x])));
        let v = profile.range();
        all.push(("turned", turned(place, profile), [turn, v]));

        let curve = Curve::Spline(random_spline(random, 3, 6));
        let u = curve.range();
        let swept = Swept::new(curve, [0.3, 0.2, 2.0], u, false).expect("a direction");
        all.push(("swept", Surface::Swept(Box::new(swept)), [u, [-1.0, 1.5]]));
    }
    all
}

/// A half circle that turns around its ends, as a B-spline surface: a whole sphere with two poles
fn ball(place: &Place, radius: f64) -> SplineSurface {
    let h = 0.5f64.sqrt();
    let round = [([1, 0], 1.0), ([1, 1], h), ([0, 1], 1.0), ([-1, 1], h), ([-1, 0], 1.0), ([-1, -1], h), ([0, -1], 1.0), ([1, -1], h), ([1, 0], 1.0)];
    let half = [([0, -1], 1.0), ([1, -1], h), ([1, 0], 1.0), ([1, 1], h), ([0, 1], 1.0)];
    let points: Vec<Vec<Vector>> = round.iter().map(|([x, y], _)| {
        half.iter().map(|([r, z], _)| place.point([radius * (r * x) as f64, radius * (r * y) as f64, radius * *z as f64])).collect()
    }).collect();
    let weights: Vec<Vec<f64>> = round.iter().map(|(_, a)| half.iter().map(|(_, b)| a * b).collect()).collect();
    let u = [0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4].map(f64::from).to_vec();
    let v = [0, 0, 0, 1, 1, 2, 2, 2].map(f64::from).to_vec();
    SplineSurface::new([2, 2], [u, v], &points, Some(&weights)).expect("a ball")
}

fn is_near(what: &str, a: Vector, b: Vector, tolerance: f64) {
    assert!(distance(a, b) <= tolerance, "{}: {:?} isn't {:?}", what, a, b);
}

fn derivatives(random: &mut Random) {
    let h = 1e-5;
    for (name, path) in curves(random) {
        let (range, breaks) = (path.range(), path.curve().breaks([path.range().low, path.range().high]));
        for _ in 0..50 {
            let t = random.within([range.low, range.high]);
            if breaks.iter().any(|&b| (b - t).abs() < 2.0 * h) {
                continue;
            }
            let [before, at, after] = [path.at(t - h), path.at(t), path.at(t + h)];
            let size = 1.0 + length(at.first) + length(at.second);
            is_near(name, scale(sub(after.point, before.point), 0.5 / h), at.first, 1e-6 * size);
            is_near(name, scale(sub(after.first, before.first), 0.5 / h), at.second, 1e-5 * size);
        }
    }
    // Nearest points are only good to the root of rounding along a surface, so this takes longer steps.
    // The bends of random splines jump at their knots, and the way along them does so with these.
    for (name, path) in projected(random).into_iter().filter(|(name, _)| !["hills", "turned", "swept"].contains(name)) {
        for _ in 0..20 {
            let (t, h) = (random.within([0.1, 0.9]), 1e-3);
            let [before, at, after] = [path.at(t - h), path.at(t), path.at(t + h)];
            is_near(name, scale(sub(after.point, before.point), 0.5 / h), at.first, 1e-4 * length(at.first));
        }
    }
    let mut all = surfaces(random);
    let first_raised = all.len();
    all.extend(all.clone().into_iter().map(|(name, surface, range)| (name, surface.raised(0.03), range)));
    let is_steep = |surface: &Surface, uv: [f64; 2]| surface.raised(-0.03).at(uv).bends().is_none_or(|bends| bends.iter().any(|bend| bend.abs() * 0.03 > 0.5));
    for (number, (name, surface, range)) in all.into_iter().enumerate() {
        let breaks = surface.breaks();
        for _ in 0..200 {
            let uv = range.map(|range| random.within(range));
            if (0..2).any(|k| breaks[k].iter().any(|&b| (b - uv[k]).abs() < 2.0 * h)) {
                continue;
            }
            // A surface that bends more than it is raised folds.
            if number >= first_raised && is_steep(&surface, uv) {
                continue;
            }
            let at = surface.at(uv);
            let [[ua, ub], [va, vb]] = [0, 1].map(|k| [-h, h].map(|by| {
                let mut uv = uv;
                uv[k] += by;
                surface.at(uv)
            }));
            let slope = |a: Vector, b: Vector| scale(sub(b, a), 0.5 / h);
            let size = [at.du, at.dv, at.duu, at.duv, at.dvv].map(length).iter().sum::<f64>() + 1.0;
            is_near(name, slope(ua.point, ub.point), at.du, 1e-6 * size);
            is_near(name, slope(va.point, vb.point), at.dv, 1e-6 * size);
            is_near(name, slope(ua.du, ub.du), at.duu, 1e-5 * size);
            is_near(name, slope(ua.dv, ub.dv), at.duv, 1e-5 * size);
            is_near(name, slope(va.du, vb.du), at.duv, 1e-5 * size);
            is_near(name, slope(va.dv, vb.dv), at.dvv, 1e-5 * size);
            let normal = cross(at.du, at.dv);
            is_near(name, scale(normal, 1.0 / length(normal)), at.normal, 1e-9);
        }
    }
}

/// Splines whose points are known otherwise
fn known_splines(random: &mut Random) {
    // Bernstein's polynomials: 1, t, t² and t³ from their control points
    let points = [[1.0, 0.0, 0.0], [1.0, 1.0 / 3.0, 0.0], [1.0, 2.0 / 3.0, 1.0 / 3.0], [1.0, 1.0, 1.0]];
    let cubic = SplineCurve::new(3, [0, 0, 0, 0, 1, 1, 1, 1].map(f64::from).to_vec(), &points, None).expect("a cubic");
    for k in 0..=20 {
        let t = k as f64 / 20.0;
        let [at, first, second] = cubic.at(t);
        is_near("cubic", at, [1.0, t, t * t], 1e-15);
        is_near("its slope", first, [0.0, 1.0, 2.0 * t], 1e-14);
        is_near("its bend", second, [0.0, 0.0, 2.0], 1e-13);
    }
    for degree in 1..=6 {
        // Control points at the means of p knots give the straight line x = t, whatever the knots are.
        let mut knots = random.knots(degree, degree + 9, degree % 2 == 0);
        if degree == 3 || degree == 5 {
            // Ends that count twice and lie within the knots
            knots[degree - 1] = knots[degree];
            knots[degree + 8] = knots[degree + 9];
        }
        let points: Vec<Vector> = (0..degree + 9).map(|k| [knots[k + 1..=k + degree].iter().sum::<f64>() / degree as f64, 1.0, 0.0]).collect();
        let line = SplineCurve::new(degree, knots, &points, None).expect("a line");
        let range = line.range();
        for t in [range[0], range[1]].into_iter().chain((0..100).map(|_| random.within(range))).chain(line.breaks()) {
            let [at, first, second] = line.at(t);
            is_near("straight spline", at, [t, 1.0, 0.0], 1e-13 * (1.0 + t.abs()));
            is_near("its slope", first, [1.0, 0.0, 0.0], 1e-12);
            is_near("its bend", second, [0.0; 3], 1e-10);
        }
    }
    let place = random.place();
    let (round, ball) = (circle(&place, 2.0), ball(&place, 2.0));
    for _ in 0..500 {
        let [at, first, second] = round.at(random.within([0.0, 4.0]));
        let away = sub(at, place.origin);
        assert!((length(away) - 2.0).abs() < 1e-14 && dot(away, place.z).abs() < 1e-14 && dot(away, first).abs() < 1e-13);
        // The curvature of a circle
        assert!((length(cross(first, second)) / length(first).powi(3) - 0.5).abs() < 1e-12);
        let [at, ..] = ball.at([random.within([0.0, 4.0]), random.within([0.0, 2.0])]);
        assert!((distance(at, place.origin) - 2.0).abs() < 1e-14);
    }
    let good = [0, 0, 0, 1, 2, 2, 2].map(f64::from).to_vec();
    let points = [[0.0; 3]; 4];
    assert!(SplineCurve::new(2, good.clone(), &points, None).is_some());
    let bad: [(usize, Vec<f64>, &[Vector], Option<&[f64]>); 9] = [
        (0, good.clone(), &points, None), (2, good[1..].to_vec(), &points, None), (2, good.clone(), &points[1..], None),
        (2, [0, 0, 0, 2, 1, 2, 2].map(f64::from).to_vec(), &points, None), (2, good.clone(), &points, Some(&[1.0; 3])),
        (2, good.clone(), &points, Some(&[1.0, 0.0, 1.0, 1.0])), (2, vec![0.0; 7], &points, None),
        (2, [0, 0, 0, 0, 1, 1, 1].map(f64::from).to_vec(), &points, None), (3, good.clone(), &points, None),
    ];
    for (degree, knots, points, weights) in bad {
        assert!(SplineCurve::new(degree, knots.clone(), points, weights).is_none(), "{} {:?}", degree, knots);
    }
}

/// The nearest points of random places. A dense sample may never be nearer by more than rounding.
fn nearest(random: &mut Random) -> f64 {
    let mut worst = 0.0f64;
    let mut check = |name: &str, point: Vector, found: Vector, distance_found: f64, samples: &mut dyn Iterator<Item = Vector>| {
        assert!((distance(point, found) - distance_found).abs() < 1e-12, "{}: the distance", name);
        let least = samples.map(|sample| distance(sample, point)).fold(f64::INFINITY, f64::min);
        worst = worst.max(distance_found - least);
        assert!(distance_found <= least + 1e-12, "{}: {:?} is nearer than {} at {:?}", name, least, distance_found, point);
    };
    // It turns back within one step between samples, so the distance may rise on both ends of a part and fall between them.
    let cusp = SplineCurve::new(3, [0, 0, 0, 0, 1, 1, 1, 1].map(f64::from).to_vec(), &[[0.0; 3], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]], None);
    let cusp = Path::new(Curve::Spline(cusp.expect("a cusp")), [0.0, 1.0], false);
    for k in 0..=1000 {
        let on = cusp.project(cusp.at(k as f64 / 1000.0).point);
        assert!(on.distance < 1e-12, "cusp: {} away from itself", on.distance);
    }
    for (name, path) in curves(random).into_iter().chain([("cusp", cusp)]) {
        let range = path.range();
        for _ in 0..40 {
            let point = add(path.at(random.within([range.low, range.high])).point, random.vector(1.5));
            let on = path.project(point);
            is_near(name, path.at(on.t).point, on.point, 1e-13);
            assert!(on.t >= range.low && on.t <= range.high, "{}: {} is outside", name, on.t);
            check(name, point, on.point, on.distance, &mut (0..=2000).map(|k| path.at(range.low + (range.high - range.low) * k as f64 / 2000.0).point));
        }
    }
    for (name, surface, range) in surfaces(random) {
        let samples: Vec<Vector> = (0..=150)
            .flat_map(|i| (0..=150).map(move |j| [i, j].map(|k| k as f64 / 150.0)))
            .map(|[a, b]| surface.at([range[0][0] + a * (range[0][1] - range[0][0]), range[1][0] + b * (range[1][1] - range[1][0])]).point)
            .collect();
        for k in 0..100 {
            // Near the surface, and at some distance
            let away = if k % 2 == 0 { 0.02 } else { 0.8 };
            let point = add(surface.at(range.map(|range| random.within(range))).point, random.vector(away));
            let on = surface.project(point);
            is_near(name, surface.at(on.uv).point, on.point, 1e-12);
            let own = surface.range();
            assert!((0..2).all(|k| on.uv[k] >= own[k].low && on.uv[k] <= own[k].high), "{}: {:?} is outside", name, on.uv);
            check(name, point, on.point, on.distance, &mut samples.iter().copied());
        }
        // A point of the surface is its own nearest point.
        for _ in 0..100 {
            let at = surface.at(range.map(|range| random.within(range)));
            let on = surface.project(at.point);
            assert!(on.distance < 1e-12, "{}: {} away from itself", name, on.distance);
        }
    }
    worst
}

/// How far away a place is on the normal's side, and that normal, come out the same without angles as from the nearest point.
fn away(random: &mut Random) {
    for (name, surface, _) in surfaces(random) {
        for _ in 0..200 {
            let point = random.vector(5.0);
            let on = surface.project(point);
            let normal = surface.at(on.uv).normal;
            let (off, way) = surface.away(point);
            assert!((off.abs() - on.distance).abs() < 1e-9 * (1.0 + on.distance), "{}: {} away and not {}", name, off, on.distance);
            // Next to the surface neither its side nor its normal is certain, and at a tip there is no normal.
            if on.distance > 1e-6 && length(normal) > 0.5 && dot(sub(point, on.point), normal).abs() > 0.9 * on.distance {
                assert!(off * dot(sub(point, on.point), normal) > 0.0, "{}: the wrong side of it, {} away", name, off);
                is_near(name, way, normal, 1e-6);
            }
        }
    }
}

/// The same surfaces in two forms
fn twins(random: &mut Random) {
    for slope in [0.5, -0.8] {
        let cone = Basic { place: random.place(), kind: Kind::Cone { radius: 1.0, slope } };
        let middle = random.within([0.0, TAU]);
        let fan = Surface::Fan(Fan::new(&cone, middle).expect("a cone"));
        for _ in 0..300 {
            let at = cone.at([middle + 3.0 * random.next(), -1.0 / slope + slope.signum() * random.within([0.01, 3.0])]);
            let on = fan.project(at.point);
            assert!(on.distance < 1e-14, "the fan is {} away from its cone", on.distance);
            let there = fan.at(on.uv);
            is_near("normal of a fan", there.normal, at.normal, 1e-12);
            // Unrolling keeps lengths, and the curvatures come out the same.
            assert!((dot(there.du, there.du) - 1.0).abs() < 1e-12 && dot(there.du, there.dv).abs() < 1e-12);
            let (a, b) = (there.bends().expect("bends"), at.bends().expect("bends"));
            assert!((a[0] - b[0]).abs() < 1e-9 * b[0].abs() && a[1].abs() < 1e-9 && b[1].abs() < 1e-9, "{:?} and {:?}", a, b);
        }
        let tip = fan.project(add(cone.at([0.3, -1.0 / slope]).point, [1e-15; 3]));
        assert!(length([tip.uv[0], tip.uv[1], 0.0]) < 1e-14 && fan.at([0.0; 2]).normal == [0.0; 3]);
    }

    // A ball whose poles are in its parameters: every point has its normal, and searches end there too.
    let place = random.place();
    let half = SplineCurve::new(2, [0, 0, 0, 1, 1, 2, 2, 2].map(f64::from).to_vec(), &[[0.0, 0.0, -2.0], [2.0, 0.0, -2.0], [2.0, 0.0, 0.0],
        [2.0, 0.0, 2.0], [0.0, 0.0, 2.0]].map(|at| place.point(at)), Some(&[1.0, 0.5f64.sqrt(), 1.0, 0.5f64.sqrt(), 1.0]));
    let turned = turned(place, Curve::Spline(half.expect("a half circle")));
    for (name, surface) in [("ball", free(ball(&place, 2.0), [true, false])), ("turned ball", turned)] {
        let [u, v] = surface.range();
        for k in 0..400 {
            let at = surface.at([random.within([u.low, u.high]), [v.low, v.high, random.within([v.low, v.high])][k % 3]]);
            let out = scale(sub(at.point, place.origin), 0.5);
            assert!((length(out) - 1.0).abs() < 1e-12);
            is_near(name, at.normal, out, 1e-9);
            let from = add(place.point([0.0, 0.0, if k % 2 == 0 { 2.0 } else { -2.0 }]), random.vector(if k % 5 == 0 { 0.0 } else { 0.1 }));
            let on = surface.project(from);
            assert!((on.distance - (distance(from, place.origin) - 2.0).abs()).abs() < 1e-12, "{}: {} away", name, on.distance);
        }
        // Past the seam
        is_near(name, surface.at([u.high + 0.3, 0.7]).point, surface.at([u.low + 0.3, 0.7]).point, 1e-12);
        is_near(name, surface.at([u.low - 0.3, 0.7]).point, surface.at([u.high - 0.3, 0.7]).point, 1e-12);
    }

    // Moved curves
    for (name, path) in curves(random) {
        let to = random.place();
        let moved = path.curve().moved(&to, 25.4);
        for _ in 0..20 {
            let t = random.within([path.range().low, path.range().high]);
            is_near(name, moved.at(t).point, to.point(scale(path.curve().at(t).point, 25.4)), 1e-11);
        }
    }

    // Turned over, u and v change places.
    let knots = [random.knots(3, 5, true), random.knots(2, 4, true)];
    let points: Vec<Vec<Vector>> = (0..5).map(|_| (0..4).map(|_| random.vector(1.0)).collect()).collect();
    let spline = SplineSurface::new([3, 2], knots, &points, None).expect("a surface");
    let over = spline.turned_over();
    let [u, v] = spline.range().map(|range| random.within(range));
    let ([at, du, dv, duu, duv, dvv], [bt, eu, ev, euu, euv, evv]) = (spline.at([u, v]), over.at([v, u]));
    for (a, b) in [(at, bt), (du, ev), (dv, eu), (duu, evv), (duv, euv), (dvv, euu)] {
        is_near("turned over", a, b, 1e-12);
    }
}

fn main() {
    let seed = std::env::args().nth(1).map_or(7, |seed| seed.parse().expect("a number"));
    let mut random = Random(seed);
    known_splines(&mut random);
    derivatives(&mut random);
    twins(&mut random);
    away(&mut random);
    raised(&mut random);
    plain(&mut random);
    splined(&mut random);
    folded(&mut random);
    let worst = nearest(&mut random);
    println!("ok: no sample is nearer than the nearest point by more than {:.1e}", worst.max(0.0));
}
