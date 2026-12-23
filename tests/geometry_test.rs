//! crates: arena fault geom_api geom_analytic
//! build: release
//! The faces, edges and solids of the analytic backend are three descriptions of one shape, so they have to agree.
use arena::Id;
use std::f64::consts::{FRAC_PI_4, PI, TAU};
use std::thread;

use geom_analytic::{Bolts, Model, Nozzle, Part, Place};
use geom_api::vector::{add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, Geometry, Where};

/// A place with no axis along a coordinate
fn tilted() -> Place {
    Place::along([3.0, -2.0, 5.0], [1.0, 2.0, 3.0], [1.0, 0.0, 0.0]).unwrap()
}

fn models() -> Vec<(&'static str, Model, usize)> {
    let mut all = Vec::new();
    for (k, place) in [Place::HOME, tilted()].into_iter().enumerate() {
        let mut add = |name: &'static str, make: &dyn Fn(&mut Model) -> Part, faces: usize| {
            let mut model = Model::new();
            let part = make(&mut model);
            model.add_body(name, part);
            all.push((name, model, faces));
        };
        add("block", &|m| m.block("a", place, [1.0, 2.0, 0.5]).unwrap(), 6);
        add("cylinder", &|m| m.cylinder("a", place, 1.5, 2.0).unwrap(), 3);
        add("cone", &|m| m.cone("a", place, [2.0, 0.5], 1.0).unwrap(), 3);
        add("widening cone", &|m| m.cone("a", place, [0.5, 1.0], 3.0).unwrap(), 3);
        add("pointed cone", &|m| m.cone("a", place, [1.0, 0.0], 2.0).unwrap(), 2);
        add("tube", &|m| m.tube("a", place, 0.9, 1.0, 3.0).unwrap(), 4);
        add("ball", &|m| m.ball("a", place, 1.25).unwrap(), 1);
        add("ring", &|m| m.ring("a", place, 2.0, 0.5).unwrap(), 1);
        add("hollow ball", &|m| {
            let (outer, inner) = (m.ball("a", place, 1.0).unwrap(), m.ball("b", place, 0.99).unwrap());
            m.hollow(outer, inner).unwrap()
        }, 2);
        add("closed vessel", &|m| {
            let outer = m.cylinder("a", place, 1.0, 3.0).unwrap();
            let inner = m.cylinder("b", place.moved([0.0, 0.0, 0.01]), 0.99, 2.98).unwrap();
            m.hollow(outer, inner).unwrap()
        }, 6);
        add("flange", &|m| m.flange("a", place, 0.5, 1.0, 0.2, BOLTS).unwrap(), 4 + 8);
        add("drilled plate", &|m| {
            let plate = m.block("a", place, [2.0, 1.0, 0.1]).unwrap();
            // From the top down, and from one side to the other
            let through = [m.face("a.z+").unwrap(), m.face("a.z-").unwrap()];
            let plate = m.drill(plate, "b", through, place.point([0.5, 0.4, 7.0]), 0.3).unwrap();
            let across = [m.face("a.x-").unwrap(), m.face("a.x+").unwrap()];
            m.drill(plate, "c", across, place.point([0.0, 0.85, 0.05]), 0.03).unwrap()
        }, 8);
        for (title, nozzle) in nozzles() {
            add(title, &|m| on_shell(m, place, nozzle), 7);
        }
        add("two nozzles", &|m| {
            let part = on_shell(m, place, nozzles()[0].1);
            let [inside, outside] = ["a.inside", "a.outside"].map(|face| m.face(face).unwrap());
            let other = Nozzle { angle: 2.5, height: 0.7, offset: 0.0, inner: 0.1, outer: 0.12, length: 1.4 };
            m.nozzle(part, "c", inside, outside, other).unwrap()
        }, 10);
        add("vessel with a nozzle", &|m| {
            let outer = m.cylinder("a", place, 1.0, 3.0).unwrap();
            let inner = m.cylinder("b", place.moved([0.0, 0.0, 0.1]), 0.9, 2.8).unwrap();
            let vessel = m.hollow(outer, inner).unwrap();
            let [inside, outside] = ["b.side", "a.side"].map(|face| m.face(face).unwrap());
            m.nozzle(vessel, "c", inside, outside, nozzles()[2].1).unwrap()
        }, 9);
        add("hole into a cavity", &|m| {
            let whole = m.block("a", place, [1.0, 1.0, 1.0]).unwrap();
            let cavity = m.block("b", place.moved([0.3; 3]), [0.4; 3]).unwrap();
            let hollow = m.hollow(whole, cavity).unwrap();
            let [inside, outside] = ["b.z+", "a.z+"].map(|face| m.face(face).unwrap());
            m.drill(hollow, "c", [outside, inside], place.point([0.5, 0.5, 0.0]), 0.1).unwrap()
        }, 13);
        assert!(k < 2);
    }
    all
}

const BOLTS: Bolts = Bolts { count: 8, circle: 0.75, radius: 0.06, first: FRAC_PI_4 / 2.0 };

/// On a shell with radii 0.9 and 1 and a height of 3
fn nozzles() -> [(&'static str, Nozzle); 4] {
    let radial = Nozzle { angle: 0.4, height: 1.6, offset: 0.0, inner: 0.35, outer: 0.4, length: 1.5 };
    [
        ("radial nozzle", radial),
        ("small nozzle", Nozzle { angle: -2.0, inner: 0.02, outer: 0.03, length: 1.01, ..radial }),
        ("hillside nozzle", Nozzle { offset: -0.45, inner: 0.3, outer: 0.35, ..radial }),
        // As wide as it may be
        ("wide nozzle", Nozzle { inner: 0.8, outer: 0.854, length: 2.0, ..radial }),
    ]
}

fn on_shell(m: &mut Model, place: Place, nozzle: Nozzle) -> Part {
    let shell = m.tube("a", place, 0.9, 1.0, 3.0).unwrap();
    let [inside, outside] = ["a.inside", "a.outside"].map(|face| m.face(face).unwrap());
    m.nozzle(shell, "b", inside, outside, nozzle).unwrap()
}

/// Nodes and weights of Gauss's rule for the integral from `low` to `high`, by Newton's method on Legendre's polynomial
fn gauss(count: usize, low: f64, high: f64) -> Vec<[f64; 2]> {
    let mut all = Vec::new();
    for k in 0..count {
        let mut x = (PI * (k as f64 + 0.75) / (count as f64 + 0.5)).cos();
        let mut slope = 1.0;
        for _ in 0..50 {
            let (mut before, mut value) = (1.0, x);
            for n in 2..=count {
                let next = ((2 * n - 1) as f64 * x * value - (n - 1) as f64 * before) / n as f64;
                (before, value) = (value, next);
            }
            slope = count as f64 * (x * value - before) / (x * x - 1.0);
            x -= value / slope;
        }
        all.push([(low + high) / 2.0 + (high - low) / 2.0 * x, (high - low) / ((1.0 - x * x) * slope * slope)]);
    }
    all
}

/// Where along a line from 0 to `end` the answer changes, found by halving. Steps of `end / 256` have to see each part.
fn changes(end: f64, is_in: &dyn Fn(f64) -> bool) -> Vec<f64> {
    let mut found = Vec::new();
    for k in 0..256 {
        let (mut low, mut high) = (end * k as f64 / 256.0, end * (k + 1) as f64 / 256.0);
        let first = is_in(low);
        if is_in(high) == first { continue; }
        for _ in 0..60 {
            let half = (low + high) / 2.0;
            if is_in(half) == first { low = half } else { high = half }
        }
        found.push(high);
    }
    found
}

/// The nozzle's integrals once more, in other variables, with nothing of the backend's but `classify`.
fn check_nozzles() -> f64 {
    let mut worst = 0.0f64;
    for (name, nozzle) in nozzles() {
        let mut model = Model::new();
        let part = on_shell(&mut model, Place::HOME, nozzle);
        let body = model.add_body("a", part);
        let mut plain = Model::new();
        let part = plain.tube("a", Place::HOME, 0.9, 1.0, 3.0).unwrap();
        let old = plain.add_body("a", part);
        let (s, c) = (nozzle.angle.sin(), nozzle.angle.cos());
        // How much material a line along the nozzle's axis passes, from the plane through the shell's axis
        let column = |model: &Model, body: Id<Body>, y: f64, z: f64| {
            let is_in = |x: f64| {
                let sideways = nozzle.offset + y;
                let point = [x * c - sideways * s, x * s + sideways * c, nozzle.height + z];
                model.classify(body, point, 0.0) == Where::Inside
            };
            let found = changes(nozzle.length + 0.1, &is_in);
            assert!(found.len() % 2 == 0 && !is_in(0.0), "{}: {:?}", name, found);
            found.chunks(2).map(|part| part[1] - part[0]).sum::<f64>()
        };
        let mut added = 0.0;
        let turns = 48;
        for (low, high) in [(0.0, nozzle.inner), (nozzle.inner, nozzle.outer)] {
            for [radius, weight] in gauss(20, low, high) {
                for k in 0..turns {
                    let angle = TAU * (k as f64 + 0.25) / turns as f64;
                    let (y, z) = (radius * angle.cos(), radius * angle.sin());
                    let more = column(&model, body, y, z) - column(&plain, old, y, z);
                    added += weight * radius * TAU / turns as f64 * more;
                }
            }
        }
        let (volume, before) = (model.volume(body), plain.volume(old));
        worst = worst.max((volume.value - before.value - added).abs() / volume.value);
        assert!(volume.error < 1e-13 * volume.value, "{}: {:?}", name, volume);

        for (radius, shell, title) in [(nozzle.inner, 0.9, "inside"), (nozzle.outer, 1.0, "outside")] {
            // The hole in the shell, in strips around it. At a height of radius * sin t, a strip spans an angle.
            let count = 4000;
            let mut hole = 0.0;
            for k in 0..count {
                let t = PI * (k as f64 + 0.5) / count as f64 - PI / 2.0;
                let half = radius * t.cos();
                let width = ((nozzle.offset + half) / shell).asin() - ((nozzle.offset - half) / shell).asin();
                hole += shell * width * half * PI / count as f64;
            }
            let area = model.area(model.face(&format!("a.{}", title)).unwrap());
            let whole = TAU * shell * 3.0;
            worst = worst.max((area.value + hole - whole).abs() / whole);
            assert!(area.error < 1e-13 * whole, "{}: {:?}", name, area);

            // The nozzle's side, from strips along it that end where one of its sides is in the shell's wall or its bore
            let face = model.face(&format!("b.{}", title)).unwrap();
            let mut side = 0.0;
            for k in 0..256 {
                let u = TAU * k as f64 / 256.0;
                let is_edge = |v: f64| {
                    // The rim itself is an edge of the end as well.
                    let at = model.on_face(face, [u, nozzle.length - v.max(1e-7)]);
                    let sides = [1e-9, -1e-9].map(|by| model.classify(body, add(at.point, scale(at.normal, by)), 0.0));
                    sides[0] != sides[1]
                };
                side += changes(nozzle.length, &is_edge)[0] * radius * TAU / 256.0;
            }
            let area = model.area(face);
            // Only as good as the step of 1e-9 to each side
            assert!((side - area.value).abs() < 1e-8, "{}: {} for {:?}", name, side, area);
            assert!(area.error < 1e-13 * area.value.max(1e-2), "{}: {:?}", name, area);
        }
    }
    assert!(worst < 1e-12, "{}", worst);
    worst
}

/// The nearest point of a nozzle's foot against a fine search
fn check_nearest() {
    let place = tilted();
    for (name, nozzle) in nozzles() {
        let mut model = Model::new();
        let part = on_shell(&mut model, place, nozzle);
        model.add_body("a", part);
        for edge in model.topology().edges.ids() {
            if !model.topology().edges[edge].name.contains("foot") { continue; }
            let samples: Vec<[f64; 3]> = (0..20_000).map(|k| model.on_edge(edge, TAU * k as f64 / 20_000.0).point).collect();
            let middle = scale(add(samples[0], samples[10_000]), 0.5);
            let mut away = 1u64;
            for _ in 0..150 {
                let point = [0, 1, 2].map(|k| {
                    away = away.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
                    middle[k] + 3.0 * nozzle.outer * ((away >> 40) as f64 / (1u64 << 23) as f64 - 1.0)
                });
                let least = samples.iter().map(|&at| distance(at, point)).fold(f64::INFINITY, f64::min);
                let on = model.project_to_edge(edge, point);
                assert!(on.distance <= least + 1e-15 && on.distance > least - 1e-6, "{}: {:?} for {}", name, on, least);
                assert!((0.0..TAU).contains(&on.t) && distance(on.point, model.on_edge(edge, on.t).point) == 0.0);
                // A right angle there
                let along = model.on_edge(edge, on.t).first;
                assert!(dot(sub(point, on.point), along).abs() < 1e-12 * length(along), "{}: {:?}", name, on);
            }
        }
    }
}

/// `excess` promises a distance that is never too large. So classify with that tolerance never misses the boundary.
fn check_reach(name: &str, model: &Model, body: Id<Body>) {
    let [low, high] = model.bounds();
    let mut state = 7u64;
    let mut next = || {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (state >> 33) as f64 / (1u64 << 31) as f64
    };
    for _ in 0..4000 {
        let from = [0, 1, 2].map(|k| low[k] + (high[k] - low[k]) * next());
        let is_in = model.classify(body, from, 0.0);
        // The largest tolerance, by halving, at which the point doesn't count as on the boundary
        let (mut near, mut far) = (0.0, distance(low, high));
        for _ in 0..40 {
            let half = (near + far) / 2.0;
            if model.classify(body, from, half) == Where::Boundary { far = half } else { near = half }
        }
        // Everything within that distance is on the same side.
        for _ in 0..4 {
            let to = [0, 1, 2].map(|_| next() - 0.5);
            let point = add(from, scale(to, 0.999_999 * near / length(to)));
            assert_eq!(model.classify(body, point, 0.0), is_in, "{}: {:?} is within {} of {:?}", name, point, near, from);
        }
    }
}

/// Whether a point of the face's surface is on the face itself: next to it, one side is material and one isn't.
fn check_faces(name: &str, model: &Model, body: Id<Body>) {
    let topology = model.topology();
    let (mut volume, tiny) = (0.0, 1e-7);
    for &shell in topology.bodies[body].shells.iter() {
        for face_use in topology.shells[shell].faces.iter() {
            let face = face_use.face;
            let [u, v] = model.face_range(face);
            // Midpoint rule on a grid, which leaves out the points that the loops do
            let at = model.on_face(face, [(u.low + u.high) / 2.0, (v.low + v.high) / 2.0]);
            let range = (u.high - u.low) * (v.high - v.low) * length(cross(at.du, at.dv));
            // A face that covers little of its range, such as a thin rim, needs a finer grid.
            let n = if model.area(face).value < 0.2 * range { 1000 } else { 400 };
            let (hu, hv) = ((u.high - u.low) / n as f64, (v.high - v.low) / n as f64);
            let (mut area, mut flux) = (0.0, 0.0);
            for i in 0..n {
                for j in 0..n {
                    let uv = [u.low + (i as f64 + 0.5) * hu, v.low + (j as f64 + 0.5) * hv];
                    let at = model.on_face(face, uv);
                    let out = scale(at.normal, if face_use.is_outward { tiny } else { -tiny });
                    let sides = [sub(at.point, out), add(at.point, out)].map(|p| model.classify(body, p, 0.0));
                    if sides != [Where::Inside, Where::Outside] {
                        assert_eq!(topology.faces[face].loops.is_empty(), false, "{}: a bad side at {:?}", name, uv);
                        assert_eq!(sides[0], sides[1], "{}: a bad side at {:?}", name, uv);
                        continue;
                    }
                    let size = length(cross(at.du, at.dv)) * hu * hv;
                    area += size;
                    flux += size * dot(out, at.point) / tiny / 3.0;
                    if (i + 7 * j) % 97 == 0 { check_point(name, model, face, uv); }
                }
            }
            let exact = model.area(face);
            assert!((area - exact.value).abs() < 2e-3 * exact.value, "{}: area {} for {:?}", name, area, exact);
            volume += flux;
        }
    }
    let exact = model.volume(body);
    assert!((volume - exact.value).abs() < 2e-3 * (exact.value + 10.0), "{}: volume {} for {:?}", name, volume, exact);
}

fn check_point(name: &str, model: &Model, face: Id<geom_api::Face>, uv: [f64; 2]) {
    let at = model.on_face(face, uv);
    let normal = cross(at.du, at.dv);
    if length(normal) > 1e-9 {
        assert!(distance(scale(normal, 1.0 / length(normal)), at.normal) < 1e-12, "{}: a normal", name);
    }
    // Derivatives against differences
    let h = 1e-5;
    let near = |a: f64, b: f64| model.on_face(face, [uv[0] + a * h, uv[1] + b * h]);
    let slope = |a: [f64; 3], b: [f64; 3]| scale(sub(a, b), 0.5 / h);
    assert!(distance(slope(near(1.0, 0.0).point, near(-1.0, 0.0).point), at.du) < 1e-8, "{}: du", name);
    assert!(distance(slope(near(0.0, 1.0).point, near(0.0, -1.0).point), at.dv) < 1e-8, "{}: dv", name);
    assert!(distance(slope(near(1.0, 0.0).du, near(-1.0, 0.0).du), at.duu) < 1e-8, "{}: duu", name);
    assert!(distance(slope(near(0.0, 1.0).du, near(0.0, -1.0).du), at.duv) < 1e-8, "{}: duv", name);
    assert!(distance(slope(near(0.0, 1.0).dv, near(0.0, -1.0).dv), at.dvv) < 1e-8, "{}: dvv", name);
    // A point a little off the surface comes back to where it left.
    for off in [0.0, 0.01, -0.01] {
        // Near a cone's tip, a step inwards crosses the axis, and another part of the surface is nearer.
        if off < 0.0 && length(at.du) < 0.03 { continue; }
        let from = add(at.point, scale(at.normal, off));
        let back = model.project_to_face(face, from);
        assert!((back.distance - f64::abs(off)).abs() < 1e-9, "{}: {:?} from {:?} by {}", name, back, uv, off);
        assert!(distance(back.point, at.point) < 1e-9 && distance(model.on_face(face, back.uv).point, back.point) < 1e-12);
    }
}

fn check_edges(name: &str, model: &Model) {
    let topology = model.topology();
    for face in topology.faces.ids() {
        for ring in topology.faces[face].loops.iter() {
            for step in ring.edges.iter() {
                let range = model.edge_range(step.edge);
                let (mut sum, n) = (0.0, 100);
                for k in 0..n {
                    let t = range.low + (range.high - range.low) * (k as f64 + 0.5) / n as f64;
                    let at = model.on_edge(step.edge, t);
                    sum += length(at.first) * (range.high - range.low) / n as f64;
                    let on = model.project_to_face(face, at.point);
                    assert!(on.distance < 1e-12, "{}: an edge leaves its face by {}", name, on.distance);
                    // The face lies to the left: a step that way stays on the body's boundary, and one to the right doesn't.
                    let along = scale(at.first, if step.is_forward { 1.0 } else { -1.0 } / length(at.first));
                    let normal = model.on_face(face, on.uv).normal;
                    let left = scale(cross(normal, along), 1e-4);
                    let body = topology.bodies.ids().next().unwrap();
                    let probe = |to: [f64; 3]| model.classify(body, model.project_to_face(face, add(at.point, to)).point, 1e-9);
                    assert_eq!(probe(left), Where::Boundary, "{}: a loop has its face on the right", name);
                    assert!(probe(scale(left, -1.0)) != Where::Boundary, "{}: a face goes on past its edge", name);
                    let back = model.project_to_edge(step.edge, add(at.point, scale(normal, 1e-3)));
                    assert!(distance(back.point, at.point) < 1e-5, "{}: an edge's projection", name);
                }
                assert!((sum - model.length(step.edge).value).abs() < 1e-9, "{}: an edge's length", name);
                if let Some([start, end]) = topology.edges[step.edge].ends {
                    assert!(distance(topology.vertices[start].point, model.on_edge(step.edge, range.low).point) < 1e-12);
                    assert!(distance(topology.vertices[end].point, model.on_edge(step.edge, range.high).point) < 1e-12);
                }
            }
        }
    }
}

/// Two holes in a plate and two nozzles on a shell, anywhere: the second one is refused if and only if it doesn't fit.
fn check_random_cuts() {
    let mut state = 11u64;
    let mut next = |low: f64, high: f64| {
        state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        low + (high - low) * (state >> 33) as f64 / (1u64 << 31) as f64
    };
    let mut seen = [0; 4];
    for _ in 0..400 {
        let (one, other) = ([next(0.3, 1.7), next(0.3, 0.7)], [next(0.0, 2.0), next(0.0, 1.0)]);
        let (r, s) = (next(0.05, 0.29), next(0.02, 0.4));
        let mut m = Model::new();
        let plate = m.block("a", Place::HOME, [2.0, 1.0, 0.1]).unwrap();
        let through = [m.face("a.z-").unwrap(), m.face("a.z+").unwrap()];
        let plate = m.drill(plate, "b", through, [one[0], one[1], 0.0], r).unwrap();
        let away = distance([one[0], one[1], 0.0], [other[0], other[1], 0.0]) - r - s;
        let room = away.min(other[0] - s).min(2.0 - other[0] - s).min(other[1] - s).min(1.0 - other[1] - s);
        let fits = m.drill(plate, "c", through, [other[0], other[1], 0.0], s).is_ok();
        assert_eq!(fits, room > 0.0, "{:?} {} and {:?} {} with {}", one, r, other, s, room);
        seen[fits as usize] += 1;
    }
    for _ in 0..200 {
        let mut any = || {
            let outer = next(0.1, 0.4);
            Nozzle {
                angle: next(0.0, 2.0), height: next(0.5, 1.5), offset: next(-0.4, 0.4), inner: 0.9 * outer, outer, length: next(1.1, 2.0),
            }
        };
        let (one, other) = (any(), any());
        let mut m = Model::new();
        let part = on_shell(&mut m, Place::HOME, one);
        let [inside, outside] = ["a.inside", "a.outside"].map(|face| m.face(face).unwrap());
        let fits = m.nozzle(part, "c", inside, outside, other).is_ok();
        // Points of the first pipe in the coordinates of the second: how far they are from it, at the least
        let mut least = f64::INFINITY;
        for k in 0..60 * 40 * 2 {
            let t = TAU * (k % 60) as f64 / 60.0;
            // Its inside starts at the shell's inside, and its outside at the shell's outside. Within the wall, two
            // pipes may overlap, since all is material there.
            let (radius, shell) = [(one.inner, 0.9), (one.outer, 1.0)][k / 60 / 40];
            let (y, z) = (one.offset + radius * t.cos(), one.height + radius * t.sin());
            let low = f64::sqrt((shell - y) * (shell + y));
            let x = low + (one.length - low) * (k / 60 % 40) as f64 / 39.0;
            let turn = one.angle - other.angle;
            let [x, y] = [x * turn.cos() - y * turn.sin(), x * turn.sin() + y * turn.cos()];
            let (y, z) = (y - other.offset, z - other.height);
            let side = (y * y + z * z).sqrt() - other.outer;
            // The second one's place reaches past its end by its own radius.
            least = least.min(side.max(-x).max(x - other.length - other.outer));
        }
        assert!(if fits { least > 0.0 } else { least < 0.04 }, "{:?} and {:?}: {} with {}", one, other, fits, least);
        seen[2 + fits as usize] += 1;
    }
    assert!(seen.iter().all(|&count| count > 40), "{:?}", seen);
}

fn check_refusals() {
    let mut m = Model::new();
    let whole = m.ball("a", Place::HOME, 1.0).unwrap();
    for (at, radius) in [(0.0, 1.0), (0.5, 0.5), (0.5, 0.6), (3.0, 0.5), (0.0, 2.0), (0.0, 1.0 - 1e-15)] {
        let hole = m.ball("b", Place::at([at, 0.0, 0.0]), radius).unwrap();
        assert_eq!(m.hollow(whole.clone(), hole).unwrap_err().reason.0, "not-within", "{} {}", at, radius);
    }
    assert!(m.block("c", Place::HOME, [1.0, 0.0, 1.0]).is_err() && m.block("c", Place::HOME, [1.0, f64::NAN, 1.0]).is_err());
    assert!(m.cone("c", Place::HOME, [0.0, 0.0], 1.0).is_err() && m.cone("c", Place::HOME, [-1.0, 1.0], 1.0).is_err());
    assert!(m.tube("c", Place::HOME, 1.0, 1.0, 1.0).is_err() && m.ring("c", Place::HOME, 1.0, 1.0).is_err());
    assert!(m.ball("c", Place::HOME, f64::INFINITY).is_err());

    // Holes that reach something
    let reason = |result: Result<Part, fault::Fault>| result.err().map_or("none", |found| found.reason.0);
    for (x, y, radius, expected) in [
        (0.5, 0.5, 0.2, "none"),
        (0.5, 0.5, 0.5, "not-within"),
        (0.2, 0.5, 0.2, "not-within"),
        (0.2, 0.2, 0.25, "not-within"),
        (-3.0, 0.5, 0.1, "not-within"),
        (1.0, 0.5, 0.19, "none"),
        (1.0, 0.5, 0.2, "not-within"),
        // Within the first hole, the same again, and around it
        (1.45, 0.5, 0.05, "not-within"),
        (1.45, 0.5, 0.25, "not-within"),
        (1.45, 0.5, 0.45, "not-within"),
        (0.5, 0.5, 0.0, "bad-request"),
    ] {
        let mut m = Model::new();
        let plate = m.block("a", Place::HOME, [3.0, 1.0, 0.5]).unwrap();
        let through = [m.face("a.z-").unwrap(), m.face("a.z+").unwrap()];
        let plate = m.drill(plate, "b", through, [1.45, 0.5, 0.0], 0.25).unwrap();
        assert_eq!(reason(m.drill(plate, "c", through, [x, y, 0.0], radius)), expected, "{} {} {}", x, y, radius);
    }
    let mut m = Model::new();
    let plate = m.block("a", Place::HOME, [3.0, 1.0, 0.5]).unwrap();
    let [low, side, high] = ["a.z-", "a.x+", "a.z+"].map(|face| m.face(face).unwrap());
    assert_eq!(reason(m.drill(plate.clone(), "b", [low, side], [0.5; 3], 0.1)), "bad-request");
    assert_eq!(reason(m.drill(plate.clone(), "b", [low, low], [0.5; 3], 0.1)), "bad-request");
    // A cavity in the way, and one beside it
    let cavity = m.ball("b", Place::at([1.0, 0.5, 0.25]), 0.2).unwrap();
    let hollow = m.hollow(plate, cavity).unwrap();
    assert_eq!(reason(m.drill(hollow.clone(), "c", [low, high], [1.25, 0.5, 0.0], 0.06)), "not-within");
    assert_eq!(reason(m.drill(hollow, "c", [low, high], [1.25, 0.5, 0.0], 0.04)), "none");
    let flange = |bolts: Bolts| reason(Model::new().flange("a", Place::HOME, 0.5, 1.0, 0.2, bolts));
    assert_eq!(flange(Bolts { circle: 0.93, ..BOLTS }), "none");
    for bolts in [
        Bolts { circle: 0.95, ..BOLTS }, Bolts { circle: 0.55, ..BOLTS }, Bolts { circle: 0.5, ..BOLTS },
        Bolts { count: 40, ..BOLTS }, Bolts { circle: 0.0, ..BOLTS }, Bolts { circle: 2.0, ..BOLTS },
    ] {
        assert_eq!(flange(bolts), "not-within", "{:?}", bolts);
    }

    // Nozzles that don't fit
    let good = nozzles()[0].1;
    for (nozzle, expected) in [
        (good, "none"),
        (Nozzle { outer: 0.86, ..good }, "nozzle-too-wide"),
        (Nozzle { inner: 0.9, outer: 1.0, length: 2.0, ..good }, "nozzle-too-wide"),
        (Nozzle { offset: 0.5, ..good }, "nozzle-too-wide"),
        (Nozzle { offset: -0.5, ..good }, "nozzle-too-wide"),
        (Nozzle { inner: 0.4, ..good }, "bad-request"),
        (Nozzle { length: 1.0, ..good }, "bad-request"),
        (Nozzle { offset: f64::NAN, ..good }, "bad-request"),
        (Nozzle { height: 0.4, ..good }, "not-within"),
        (Nozzle { height: 0.41, ..good }, "none"),
        (Nozzle { height: 2.7, ..good }, "not-within"),
        (Nozzle { height: 9.0, ..good }, "not-within"),
    ] {
        let mut m = Model::new();
        let shell = m.tube("a", Place::HOME, 0.9, 1.0, 3.0).unwrap();
        let [inside, outside] = ["a.inside", "a.outside"].map(|face| m.face(face).unwrap());
        assert_eq!(reason(m.nozzle(shell.clone(), "b", inside, outside, nozzle)), expected, "{:?}", nozzle);
        assert_eq!(reason(m.nozzle(shell, "b", outside, inside, nozzle)), "bad-request");
    }
    for (second, expected) in [
        (Nozzle { angle: good.angle + 1.0, ..good }, "none"),
        (Nozzle { angle: good.angle + 0.8, ..good }, "not-within"),
        (Nozzle { height: 1.61, inner: 0.1, outer: 0.2, ..good }, "not-within"),
        (Nozzle { inner: 0.45, outer: 0.5, ..good }, "not-within"),
        (good, "not-within"),
        // Within the material of the first one's wall, where it ends
        (Nozzle { offset: 0.375, inner: 0.005, outer: 0.01, length: 1.2, ..good }, "not-within"),
        // The same, on past the end
        (Nozzle { offset: 0.375, inner: 0.005, outer: 0.01, length: 1.7, ..good }, "not-within"),
    ] {
        let mut m = Model::new();
        let part = on_shell(&mut m, Place::HOME, good);
        let [inside, outside] = ["a.inside", "a.outside"].map(|face| m.face(face).unwrap());
        assert_eq!(reason(m.nozzle(part, "c", inside, outside, second)), expected, "{:?}", second);
    }

    check_random_cuts();

    // A shell that lacks a face is noticed.
    let mut open = Model::new();
    let part = open.block("d", Place::HOME, [1.0; 3]).unwrap();
    open.add_body("d", part);
    let mut topology = open.topology().clone();
    assert!(topology.faults().is_empty());
    let shell = topology.shells.ids().next().unwrap();
    topology.shells[shell].faces.pop();
    assert_eq!(topology.faults()[0].reason.0, "open-shell");
    let mut topology = open.topology().clone();
    topology.shells[shell].faces[2].is_outward = false;
    assert_eq!(topology.faults()[0].reason.0, "open-shell");
}

fn check_model(name: &str, model: &Model, faces: usize) {
    let topology = model.topology();
    assert_eq!(topology.faces.len(), faces, "{}", name);
    assert!(topology.faults().is_empty(), "{}: {:?}", name, topology.faults());
    let body = topology.bodies.ids().next().unwrap();
    let cavities = ["hollow ball", "closed vessel"].contains(&name) as usize;
    assert_eq!(topology.bodies[body].shells.len(), 1 + cavities, "{}", name);
    check_faces(name, model, body);
    check_edges(name, model);
    check_reach(name, model, body);
    let [low, high] = model.bounds();
    for face in topology.faces.ids() {
        assert!(topology.sides(face).iter().flatten().count() == 1);
        let [u, v] = model.face_range(face);
        for k in 0..50 {
            let at = model.on_face(face, [u.low + (u.high - u.low) * (k * 7 % 50) as f64 / 49.0, v.low + (v.high - v.low) * k as f64 / 49.0]).point;
            assert!((0..3).all(|k| low[k] <= at[k] && at[k] <= high[k]));
        }
    }
}

const THREADS: usize = 4;

fn main() {
    let all = models();
    let mut worst = 0.0;
    thread::scope(|scope| {
        for first in 0..THREADS {
            let all = &all;
            scope.spawn(move || {
                for (name, model, faces) in all.iter().skip(first).step_by(THREADS) {
                    check_model(name, model, *faces);
                }
            });
        }
        scope.spawn(check_refusals);
        scope.spawn(check_nearest);
        worst = check_nozzles();
    });
    println!("geom_api, geom_analytic: ok, {} models, nozzles' volumes and areas within {:.1e}", all.len(), worst);
}
