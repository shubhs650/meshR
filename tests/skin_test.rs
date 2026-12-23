//! crates: fault mesh_core geom_api geom_analytic size_field skin
//! Nodes that are added to a skin lie on the true curve or surface.

use geom_analytic::{Model, Place};
use geom_api::Geometry;
use geom_api::vector::length;
use mesh_core::Frame;
use size_field::{Sizes, Uniform};
use skin::{Segment, Skin, Spot};

fn main() {
    let mut model = Model::new();
    let part = model.cylinder("c", Place::HOME, 1.0, 2.0).unwrap();
    model.add_body("c", part);
    let [low, high] = model.bounds();
    let mut skin = Skin::new(Frame::around(low, high).unwrap());
    // Three nodes around the first rim, whose last segment runs over the end of the parameter
    let rim = model.topology().edges.ids().next().unwrap();
    for t in [0.5, 2.5, 4.5] {
        skin.add_node(model.on_edge(rim, t).point, Spot::Edge(rim, t)).unwrap();
    }
    let turn = std::f64::consts::TAU;
    for (nodes, middle) in [([0, 1], 1.5), ([1, 2], 3.5), ([2, 0], (5.0 + turn) / 2.0)] {
        let node = skin.add_on_segment(&model, Segment { nodes, edge: rim }, 0.5).unwrap();
        let Spot::Edge(edge, t) = skin.spots[node as usize] else { panic!("not on an edge") };
        assert!(edge == rim && (t - middle).abs() < 1e-12, "{} for {}", t, middle);
        let [x, y, _] = skin.position(node);
        assert!((length([x, y, 0.0]) - 1.0).abs() < 1e-11);
    }
    let last = skin.add_on_segment(&model, Segment { nodes: [2, 0], edge: rim }, 0.9).unwrap();
    assert!(matches!(skin.spots[last as usize], Spot::Edge(_, t) if t >= 0.0 && t < 0.5));

    let side = model.topology().faces.ids().last().unwrap();
    let node = skin.add_on_face(&model, side, skin.middle(0, 1)).unwrap();
    let [x, y, _] = skin.position(node);
    assert!((length([x, y, 0.0]) - 1.0).abs() < 1e-11);
    assert!(skin.snapped > 0.0 && skin.snapped < 1e-11);
    assert_eq!(Uniform(0.5).at([0.0; 3]), 0.5);
    println!("skin: ok");
}
