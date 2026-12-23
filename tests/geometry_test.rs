//! crates: arena fault geom_api geom_analytic
//! The faces, edges and solids of the analytic backend are three descriptions of one shape, so they have to agree.
use arena::Id;
use geom_analytic::{Model, Place};
use geom_api::vector::{add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, Geometry, Where};

/// A place with no axis along a coordinate
fn tilted() -> Place {
    Place::along([3.0, -2.0, 5.0], [1.0, 2.0, 3.0], [1.0, 0.0, 0.0]).unwrap()
}

fn models() -> Vec<(&'static str, Model, usize)> {
    let mut all = Vec::new();
    for (k, place) in [Place::HOME, tilted()].into_iter().enumerate() {
        let mut add = |name: &'static str, make: &dyn Fn(&mut Model) -> geom_analytic::Part, faces: usize| {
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
        assert!(k < 2);
    }
    all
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
            let n = 400;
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

fn main() {
    let all = models();
    for (name, model, faces) in all.iter() {
        let topology = model.topology();
        assert_eq!(topology.faces.len(), *faces, "{}", name);
        assert!(topology.faults().is_empty(), "{}: {:?}", name, topology.faults());
        let body = topology.bodies.ids().next().unwrap();
        check_faces(name, model, body);
        check_edges(name, model);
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
    check_refusals();
    println!("geom_api, geom_analytic: ok, {} models", all.len());
}
