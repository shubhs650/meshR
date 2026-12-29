//! crates: arena fault geom_api geom_analytic size_field mesh_core skin survey samples geom_model model_samples virtual_topo
//! build: release
//! Sizes follow curvature, walls, gaps and what is asked for, and the estimate knows what a thin vessel costs.

use geom_analytic::{Bolts, Model, Place};
use arena::Id;
use geom_api::{Edge, Geometry, SurfacePoint};
use geom_api::vector::{add, distance, scale};
use samples::shapes;
use size_field::Sizes;
use survey::{BAD_WISH, Survey, Wishes, survey};

fn tube(inner: f64, outer: f64, height: f64) -> Model {
    let mut model = Model::new();
    let part = model.tube("t", Place::HOME, inner, outer, height).unwrap();
    model.add_body("tube", part);
    model
}

/// The sizes that a face asks for on a grid of its parameters, least and most
fn on_face(model: &Model, survey: &Survey, name: &str) -> [f64; 2] {
    let topology = model.topology();
    let face = topology.faces.ids().find(|&face| topology.faces[face].name == name).unwrap();
    let ranges = model.face_range(face);
    let mut found = [f64::INFINITY, 0.0f64];
    for i in 0..60 {
        for j in 0..60 {
            let uv = [(ranges[0], i), (ranges[1], j)].map(|(range, k)| range.low + (range.high - range.low) * (k as f64 + 0.5) / 60.0);
            let size = survey.on_face(face, &model.on_face(face, uv));
            found = [found[0].min(size), found[1].max(size)];
        }
    }
    found
}

fn close(a: f64, b: f64, part: f64) -> bool {
    (a / b - 1.0).abs() <= part
}

fn walls() {
    for thickness in [0.2, 0.05, 0.01, 0.001] {
        let model = tube(1.0, 1.0 + thickness, 3.0);
        for through in [0.0, 1.0, 3.0] {
            let found = survey(&model, &Wishes { through, across: 0.0, ..Wishes::new(1.0) }).unwrap();
            let thinnest = found.thinnest.unwrap().thickness;
            assert!(close(thinnest, thickness, 1e-6), "{} for {}", thinnest, thickness);
            // Without elements across, chords still have to stay away from the other side.
            let chord = (1.6 * thickness).sqrt().min(30f64.to_radians());
            let wanted = if through > 0.0 { chord.min(thickness / through) } else { chord };
            for name in ["t.inside", "t.outside"] {
                let [least, most] = on_face(&model, &found, name);
                assert!(least > 0.95 * wanted && most < 1.1 * wanted * (1.0 + thickness), "{} {}: {} to {} for {}", name, thickness, least, most, wanted);
            }
            // The middle of the wall is as fine.
            let middle = found.at([1.0 + thickness / 2.0, 0.0, 1.0]);
            assert!(middle < 1.2 * wanted && middle > 0.95 * wanted);
        }
    }
    // A vessel of 1 m radius, 3 m length and 10 mm wall: 1.6 million regular tetrahedra for one layer, 13 for two. Ours
    // lie flatter in one layer.
    let model = tube(1.0, 1.01, 3.0);
    let layers = [1.0, 2.0].map(|through| survey(&model, &Wishes { through, ..Wishes::new(0.3) }).unwrap().estimate);
    assert!((1.0e6..2.0e6).contains(&layers[0]) && (8.0e6..18.0e6).contains(&layers[1]), "{:?}", layers);
}

fn curvature() {
    let mut model = Model::new();
    let part = model.cylinder("c", Place::HOME, 0.5, 4.0).unwrap();
    model.add_body("cylinder", part);
    for turn in [10.0f64, 30.0, 60.0] {
        let found = survey(&model, &Wishes { turn, through: 0.0, ..Wishes::new(2.0) }).unwrap();
        let wanted = 0.5 * turn.to_radians();
        let [least, most] = on_face(&model, &found, "c.side");
        assert!(close(least, wanted, 0.01) && close(most, wanted, 0.01), "{}: {} to {}", turn, least, most);
        // Growth from the side into the middle, over a distance of 0.5, less what a rough triangle stands for
        let middle = found.at([0.0, 0.0, 2.0]);
        assert!(middle > wanted + 0.3 * (0.5 - 0.8 * wanted) && middle < 1.4 * wanted + 0.15 + 0.01, "{} {}", turn, middle);
        let fine = survey(&model, &Wishes { turn, through: 0.0, ..Wishes::new(0.01) }).unwrap();
        assert!(on_face(&model, &fine, "c.side") == [0.01, 0.01]);
    }
    // The rules stop at the smallest size, and near a tip.
    let found = survey(&model, &Wishes { turn: 1.0, smallest: 0.2, ..Wishes::new(2.0) }).unwrap();
    assert!(on_face(&model, &found, "c.side") == [0.2, 0.2]);
    let mut model = Model::new();
    let part = model.cone("c", Place::HOME, [1.0, 0.0], 2.0).unwrap();
    model.add_body("cone", part);
    let found = survey(&model, &Wishes { through: 0.0, ..Wishes::new(2.0) }).unwrap();
    let least = on_face(&model, &found, "c.side")[0];
    assert!(least > 0.1 && least < 0.2, "{}", least);
    // With hexahedra in rows no diagonal turns further than a side may, which makes a difference where the surface bends both ways, and only on faces of that body.
    let mut model = Model::new();
    let ball = model.ball("s", Place::HOME, 0.5).unwrap();
    model.add_body("ball", ball);
    let bar = model.cylinder("c", Place { origin: [3.0, 0.0, 0.0], ..Place::HOME }, 0.5, 4.0).unwrap();
    model.add_body("bar", bar);
    let bodies: Vec<_> = model.topology().bodies.ids().collect();
    let side = 0.5 * 30f64.to_radians();
    for (in_rows, on_ball) in [(vec![], side), (vec![bodies[1]], side), (vec![bodies[0]], side / 2f64.sqrt()), (bodies.clone(), side / 2f64.sqrt())] {
        let found = survey(&model, &Wishes { through: 0.0, in_rows: in_rows.clone(), ..Wishes::new(2.0) }).unwrap();
        for (name, wanted) in [("s.sphere", on_ball), ("c.side", side)] {
            let [least, most] = on_face(&model, &found, name);
            assert!(close(least, wanted, 0.01) && close(most, wanted, 0.01), "{} with {:?} in rows: {} to {}", name, in_rows, least, most);
        }
    }
}

fn gaps() {
    // Between the bore at 0.4 and bolts from 0.42 on, there are 0.02.
    let mut model = Model::new();
    let bolts = Bolts { count: 4, circle: 0.52, radius: 0.1, first: 0.0 };
    let part = model.flange("f", Place::HOME, 0.4, 1.0, 0.5, bolts).unwrap();
    model.add_body("flange", part);
    let [narrow, wide] = [[0.41, 0.0, 0.5], [0.9, 0.0, 0.5]];
    let with = survey(&model, &Wishes { through: 0.0, ..Wishes::new(0.3) }).unwrap();
    let without = survey(&model, &Wishes { through: 0.0, across: 0.0, ..Wishes::new(0.3) }).unwrap();
    assert!(with.at(narrow) < 0.025, "{}", with.at(narrow));
    // Chords alone: sqrt(1.6 * 0.02 / 10)
    assert!(without.at(narrow) > 0.045 && without.at(narrow) < 0.06, "{}", without.at(narrow));
    assert!(with.at(wide) > 0.1);
}

/// A bar in a tube, with a gap between them that is no wall of either. Chords stay on their own sides of it.
fn between_bodies() {
    for gap in [0.1, 0.02, 0.002, 1e-5] {
        let mut model = tube(0.5, 1.0, 3.0);
        let bar = model.cylinder("b", Place::HOME, 0.5 - gap, 3.0).unwrap();
        model.add_body("bar", bar);
        let found = survey(&model, &Wishes { through: 0.0, across: 0.0, ..Wishes::new(1.0) }).unwrap();
        let (chord, round) = ((1.6 * gap * (0.5 - gap)).sqrt(), 0.5 * 30f64.to_radians());
        // Both sides are the same place for elements that are never as small as that.
        let wanted = if gap < 1e-4 { round } else { chord.min(round) };
        for name in ["t.inside", "b.side"] {
            let [least, most] = on_face(&model, &found, name);
            assert!(least > 0.9 * wanted * (1.0 - 2.0 * gap) && most < 1.1 * wanted, "{} with a gap of {}: {} to {} for {}", name, gap, least, most, wanted);
        }
    }
}

fn own_sizes() {
    let model = tube(1.0, 1.1, 2.0);
    let topology = model.topology();
    let outside = topology.faces.ids().find(|&face| topology.faces[face].name == "t.outside").unwrap();
    let edge = topology.edges.ids().next().unwrap();
    let on_edge = model.on_edge(edge, 0.3);
    let wishes = Wishes { faces: vec![(outside, 0.02)], edges: vec![(edge, 0.005)], ..Wishes::new(0.5) };
    let found = survey(&model, &wishes).unwrap();
    assert!(on_face(&model, &found, "t.outside")[1] <= 0.02);
    assert!(found.on_edge(edge, &on_edge) == 0.005);
    let away = add(on_edge.point, scale([0.0, 0.0, if on_edge.point[2] > 1.0 { -1.0 } else { 1.0 }], 0.1));
    let near = found.at(away);
    assert!(near > 0.015 && near < 0.005 + 0.3 * distance(away, on_edge.point) + 0.01, "{}", near);
    // A fine face doesn't make what is well below it as fine.
    let mut block = Model::new();
    let part = block.block("b", Place::HOME, [1.0; 3]).unwrap();
    block.add_body("block", part);
    let topology = block.topology();
    let top = topology.faces.ids().find(|&face| topology.faces[face].name == "b.z+").unwrap();
    let found = survey(&block, &Wishes { faces: vec![(top, 0.02)], through: 0.0, ..Wishes::new(0.5) }).unwrap();
    let depths = [0.0, 0.1, 0.5].map(|depth| found.at([0.4, 0.3, 1.0 - depth]));
    assert!(depths[0] < 0.03 && depths[1] > 0.035 && depths[2] > 0.14, "{:?}", depths);
    // Coarser than the rules, as asked
    let coarse = survey(&model, &Wishes { faces: vec![(outside, 0.4)], through: 0.0, ..Wishes::new(0.5) }).unwrap();
    assert!(coarse.on_face(outside, &model.on_face(outside, [0.3, 1.0])) > 0.2);
}

/// Curvatures don't depend on the parameters: here z = a x^2 / 2 + b y^2 / 2 at the origin, where x and y are mixed from u and v.
fn bends() {
    for [a, b] in [[1.0, 0.0], [0.5, 2.0], [-1.0, 3.0], [-2.0, -2.0]] {
        for [p, q, r, s] in [[1.0, 0.0, 0.0, 1.0], [2.0, 1.0, 0.0, 1.0], [1.0, -3.0, 0.5, 0.2], [0.0, 1.0, -4.0, 1.0]] {
            let zz = |i: [f64; 2], j: [f64; 2]| [0.0, 0.0, a * i[0] * j[0] + b * i[1] * j[1]];
            let (u, v) = ([p, r], [q, s]);
            let at = SurfacePoint {
                point: [0.0; 3], du: [p, r, 0.0], dv: [q, s, 0.0], duu: zz(u, u), duv: zz(u, v), dvv: zz(v, v), normal: [0.0, 0.0, 1.0],
            };
            let found = at.bends().unwrap();
            assert!((found[0] - a.min(b)).abs() < 1e-7 && (found[1] - a.max(b)).abs() < 1e-7, "{:?} for {} {}", found, a, b);
            assert!(SurfacePoint { dv: at.du, ..at }.bends().is_none());
        }
    }
}

/// The search along an edge comes to an end even if its range is so short that adding a small part of it changes no number.
fn short_edge() {
    let mut draft = model_samples::boxed("block", &[[[0.0; 3], [4.0, 2.0, 1.0]]]).draft();
    let range = draft.edges[0].path.range();
    let middle = range.low + 0.75 * (range.high - range.low);
    let (rest, _) = virtual_topo::split_edge(&mut draft, 0, middle, None).unwrap();
    virtual_topo::split_edge(&mut draft, rest, middle + 1e-13, None).unwrap();
    let model = draft.finish().unwrap().model;
    let is_short = |edge: &Id<Edge>| { let range = model.edge_range(*edge); range.high - range.low < 1e-12 };
    assert!(model.topology().edges.ids().filter(is_short).count() == 1);
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell.send(survey(&model, &Wishes::new(1.0)).is_ok()));
    let found = told.recv_timeout(std::time::Duration::from_secs(60));
    // The two vertices are too near each other to be told apart, so there may be a reason in place of a result.
    assert!(found.is_ok(), "a short edge takes forever");
}

fn wrong_wishes() -> usize {
    let model = tube(1.0, 1.1, 2.0);
    let good = Wishes::new(0.5);
    let face = model.topology().faces.ids().next().unwrap();
    let cases = [
        Wishes::new(0.0),
        Wishes::new(f64::NAN),
        Wishes::new(f64::INFINITY),
        Wishes { smallest: 1.0, ..good.clone() },
        Wishes { growth: 0.0, ..good.clone() },
        Wishes { turn: 0.0, ..good.clone() },
        Wishes { turn: 61.0, ..good.clone() },
        Wishes { through: -1.0, ..good.clone() },
        Wishes { across: f64::NAN, ..good.clone() },
        Wishes { faces: vec![(face, -0.1)], ..good.clone() },
    ];
    for wishes in &cases {
        let Err(fault) = survey(&model, wishes) else { panic!("{:?} went through", wishes) };
        assert_eq!(fault.reason, BAD_WISH);
    }
    cases.len()
}

fn main() {
    walls();
    curvature();
    gaps();
    between_bodies();
    own_sizes();
    bends();
    short_edge();
    let wrong = wrong_wishes();
    let turned = Place::along([3.0, -2.0, 1.0], [0.3, 0.5, 0.8], [1.0, 0.1, 0.0]).unwrap();
    let mut count = 0;
    for (here, there) in shapes(Place::HOME).iter().zip(&shapes(turned)) {
        let [one, two] = [here, there].map(|sample| survey(&sample.model, &Wishes::new(1.0)).unwrap());
        // Samples lie elsewhere, so sizes differ a little.
        for found in [&one, &two] {
            let thinnest = found.thinnest.map_or(here.wall, |least| least.thickness);
            assert!(thinnest > 0.7 * here.wall && (thinnest < 1.01 * here.wall || here.name == "cone"), "{}: a wall of {}", here.name, thinnest);
        }
        assert!(close(one.estimate, two.estimate, 0.2), "{}: {} and {}", here.name, one.estimate, two.estimate);
        count += 1;
    }
    println!("survey: ok, walls, curvature, gaps, own sizes, {} shapes in two places, {} wrong wishes", count, wrong);
}
