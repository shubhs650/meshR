//! crates: arena fault geom_api geom_shape geom_analytic geom_model step_file geom_source size_field mesh_core skin mesh_line samples
//! Sizes grow as promised, and edges are cut to them.

use geom_analytic::{Model, Nozzle, Place};
use arena::Id;
use geom_api::{CurvePoint, Edge, Geometry};
use geom_api::vector::{Vector, distance};
use mesh_core::Frame;
use mesh_line::{cut, mesh_edges, mesh_edges_alike, mesh_edges_in_rows, rows};
use samples::Random;
use size_field::{Field, Sizes, Source, Uniform};
use skin::Skin;

fn fields(random: &mut Random) {
    let mut place = |most: i64| [0, 1, 2].map(|_| random.around(most) as f64 / 1000.0);
    for count in [0, 1, 7, 8, 9, 100, 3000] {
        let sources: Vec<Source> = (0..count)
            .map(|k| {
                let radius = if k % 3 == 0 { 0.0 } else { 0.05 * (k % 11) as f64 };
                Source { point: place(1000), radius, size: 0.01 + 0.3 * (k * 7919 % 1000) as f64 / 1000.0 }
            })
            .collect();
        let field = Field::new(sources.clone(), 0.4, 0.02, 0.25);
        for _ in 0..200 {
            let point = place(1500);
            let by_hand = sources
                .iter()
                .map(|s| s.size.max(0.02) + 0.4 * (distance(s.point, point) - s.radius).max(0.0))
                .fold(0.25, f64::min);
            // Sources that hardly matter are dropped.
            assert!((field.at(point) - by_hand).abs() <= 0.0011 * by_hand, "{} {}", field.at(point), by_hand);
            let other = place(1500);
            assert!((field.at(point) - field.at(other)).abs() <= 0.4 * distance(point, other) + 1e-12);
        }
        assert!(field.len() <= count && field.is_empty() == (count == 0));
    }
}

struct Slope;

impl Sizes for Slope {
    fn at(&self, point: Vector) -> f64 {
        0.02 + 0.2 * point[2].abs()
    }
}

struct Broken;

impl Sizes for Broken {
    fn at(&self, point: Vector) -> f64 {
        if point[2] > 0.5 { f64::NAN } else { 0.1 }
    }
}

fn edges() {
    let mut model = Model::new();
    let block = model.block("block", Place::at([5.0, 0.0, 0.0]), [1.0, 2.0, 3.0]).unwrap();
    model.add_body("block", block);
    let shell = model.tube("shell", Place::HOME, 1.0, 1.1, 4.0).unwrap();
    let (inside, outside) = (model.face("shell.inside").unwrap(), model.face("shell.outside").unwrap());
    let nozzle = Nozzle { angle: 0.3, height: 2.0, offset: 0.2, inner: 0.3, outer: 0.4, length: 2.0 };
    let vessel = model.nozzle(shell, "nozzle", inside, outside, nozzle).unwrap();
    model.add_body("vessel", vessel);

    for (sizes, name) in [(&Uniform(0.1) as &dyn Sizes, "even"), (&Slope, "slope"), (&Uniform(100.0), "coarse")] {
        let [low, high] = model.bounds();
        let mut skin = Skin::new(Frame::around(low, high).unwrap());
        mesh_edges(&model, sizes, &mut skin).unwrap();
        for edge in model.topology().edges.ids() {
            let segments: Vec<_> = skin.segments.iter().filter(|s| s.edge == edge).copied().collect();
            let is_closed = model.topology().edges[edge].ends.is_none();
            assert!(segments.len() >= if is_closed { 3 } else { 1 });
            assert_eq!(segments[0].nodes[0] == segments.last().unwrap().nodes[1], is_closed);
            // Each one starts where the last one ends, and has the wanted size, but for the rounding of their number.
            let mut chords = 0.0;
            for (k, segment) in segments.iter().enumerate() {
                if k > 0 { assert_eq!(segments[k - 1].nodes[1], segment.nodes[0]); }
                skin.ends(&model, *segment).unwrap();
                let [a, b] = segment.nodes.map(|node| skin.position(node));
                let (size, wanted) = (distance(a, b), sizes.at(skin.middle(segment.nodes[0], segment.nodes[1])));
                chords += size;
                if name != "coarse" {
                    let rounding = 0.6 / segments.len() as f64;
                    assert!((size / wanted - 1.0).abs() < 0.04 + rounding, "{}: {} for {}", name, size, wanted);
                    assert!(size / wanted < 1.04 * 4.0 / 3.0, "{}: {} for {}", name, size, wanted);
                }
            }
            let true_length = model.length(edge).value;
            assert!(chords <= true_length * 1.000_000_1);
            if name == "even" { assert!(chords > 0.99 * true_length, "{} {}", chords, true_length); }
        }
        // Each vertex has one node.
        let vertices = skin.spots.iter().filter(|spot| matches!(spot, skin::Spot::Vertex(_))).count();
        assert_eq!(vertices, model.topology().vertices.len());
    }
    // An edge of 1.42 sizes gets two segments, since one would be too long by more than a third.
    for edge in model.topology().edges.ids().filter(|&edge| model.topology().edges[edge].ends.is_some()) {
        let length = model.length(edge).value;
        for (sizes, count) in [(1.3, 1), (1.42, 2), (2.4, 2), (2.6, 3)] {
            assert_eq!(cut(&model, &Uniform(length / sizes), edge).unwrap().len(), count + 1);
        }
    }
    let refused = model.topology().edges.ids().filter(|&edge| cut(&model, &Broken, edge).is_err()).count();
    assert!(refused > 5);
}

/// Each edge has a size of its own.
struct Each(Vec<f64>);

impl Sizes for Each {
    fn at(&self, _: Vector) -> f64 {
        1.0
    }

    fn on_edge(&self, edge: Id<Edge>, _: &CurvePoint) -> f64 {
        self.0[edge.index()]
    }
}

/// Edges in pairs get the same number of segments if none has to take more than twice what it needs, and the closest pairs come first.
/// Small sizes along a part of a straight edge that runs up from `low`
struct Hooked {
    low: f64,
    from: f64,
    to: f64,
    size: f64,
}

impl Sizes for Hooked {
    fn at(&self, point: Vector) -> f64 {
        let up = point[2] - self.low;
        if self.from <= up && up <= self.to { self.size } else { 0.1 }
    }
}

/// A size that holds for less than a hundredth of the size beside it doesn't count, wherever it is, and one that holds for longer does.
fn hooks() {
    let mut model = Model::new();
    let block = model.block("block", Place::at([5.0, 0.0, 0.0]), [1.0, 2.0, 3.0]).unwrap();
    model.add_body("block", block);
    let edges = &model.topology().edges;
    let up = |edge: Id<Edge>| {
        let range = model.edge_range(edge);
        let [low, high] = [range.low, range.high].map(|t| model.on_edge(edge, t).point);
        (distance(low, high) - (high[2] - low[2])).abs() < 1e-9
    };
    let edge = edges.ids().find(|&edge| up(edge)).unwrap();
    let low = model.on_edge(edge, model.edge_range(edge).low).point[2];
    let count = |from: f64, long: f64, size: f64| cut(&model, &Hooked { low, from, to: from + long, size }, edge).unwrap().len() - 1;
    let plain = count(9.0, 1.0, 0.1);
    assert_eq!(plain, 30);
    for from in [0.0, 1.234, 2.0] {
        // The curves of files have such ends: a quarter of a circle with a radius of a billionth
        for (long, size) in [(1e-9, 1e-10), (1e-7, 1e-9), (1e-5, 1e-6), (4e-4, 1e-5)] {
            let from = if from == 2.0 { 3.0 - long } else { from };
            let own = count(from, long, size);
            assert_eq!(own, plain, "a hook of {} at {}", long, from);
        }
        for (long, size) in [(0.004, 0.0004), (0.02, 0.002), (0.2, 0.01)] {
            let from = if from == 2.0 { 3.0 - long } else { from };
            let own = count(from, long, size) as f64;
            let wanted = 30.0 - long / 0.1 + long / size;
            assert!((own - wanted).abs() < 1.6, "{} segments with {} of the size {} at {}, and not {}", own, long, size, from, wanted);
        }
    }
}

fn pairs() {
    let mut model = Model::new();
    let cube = model.block("cube", Place::HOME, [1.0; 3]).unwrap();
    model.add_body("cube", cube);
    let edges: Vec<Id<Edge>> = model.topology().edges.ids().collect();
    let cases: [(&[usize], &[[usize; 2]], &[usize]); 7] = [
        (&[20, 40], &[[0, 1]], &[40, 40]),
        (&[19, 40], &[[0, 1]], &[19, 40]),
        // Two more are never too many.
        (&[1, 3], &[[0, 1]], &[3, 3]),
        (&[1, 4], &[[0, 1]], &[1, 4]),
        // The first two would do together as well, but then the last one would be left alone.
        (&[64, 32, 30], &[[0, 1], [1, 2]], &[64, 32, 32]),
        (&[30, 32, 64], &[[0, 1], [1, 2]], &[32, 32, 64]),
        (&[10, 12, 14, 16], &[[3, 2], [0, 1], [2, 1]], &[16; 4]),
    ];
    for (wanted, pairs, found) in cases {
        let sizes = Each((0..edges.len()).map(|edge| wanted.get(edge).map_or(1.0, |&count| 1.0 / count as f64)).collect());
        let mut skin = Skin::new(Frame::around([-1.0; 3], [2.0; 3]).unwrap());
        let pairs: Vec<[Id<Edge>; 2]> = pairs.iter().map(|pair| pair.map(|edge| edges[edge])).collect();
        mesh_edges_alike(&model, &sizes, &mut skin, &pairs).unwrap_or_else(|fault| panic!("{:?}: {}", wanted, fault));
        let counts: Vec<usize> = edges[..wanted.len()].iter().map(|&edge| skin.segments.iter().filter(|segment| segment.edge == edge).count()).collect();
        assert_eq!(counts, found, "{:?} with {:?}", wanted, pairs);
    }
}

/// Rows of elements through walls, and along the edges beside them, follow one rule that has no round number between two answers.
fn in_rows(random: &mut Random) {
    for (long, count) in [(0.01, 1), (1.0, 1), (1.4, 1), (1.42, 2), (2.0, 2), (2.44, 2), (2.5, 3), (3.4, 3), (3.5, 4), (9.4, 9), (9.5, 10)] {
        assert_eq!(rows(long), count, "{} sizes long", long);
    }
    for _ in 0..1000 {
        let long = 1.5 + random.around(1000) as f64 / 1001.0 + random.around(20).abs() as f64;
        let count = rows(long) as f64;
        // One row more would be off by a larger factor, and so would one row less.
        let off = |count: f64| (long / count).max(count / long);
        assert!(off(count) <= off(count + 1.0) && (count == 1.0 || off(count) <= off(count - 1.0)), "{} rows for {}", count, long);
    }
    let mut model = Model::new();
    let block = model.block("block", Place::HOME, [2.46, 1.0, 0.3]).unwrap();
    model.add_body("block", block);
    let mut skin = Skin::new(Frame::around([-1.0; 3], [3.0; 3]).unwrap());
    mesh_edges_in_rows(&model, &Uniform(1.0), &mut skin).unwrap();
    for edge in model.topology().edges.ids() {
        let count = skin.segments.iter().filter(|segment| segment.edge == edge).count();
        assert_eq!(count, rows(model.length(edge).value), "an edge that is {} long", model.length(edge).value);
    }
}

/// Of the edges between the same two vertices only the straightest may be a single segment, however coarse the size is.
fn twins() {
    let cases: [(&str, usize); 3] = [("prisms/crescent", 8), ("prisms/lens", 8), ("combined/lens_of_balls", 5)];
    for (file, wanted) in cases {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let model = geom_source::read(&text).unwrap_or_else(|fault| panic!("{}: {}", file, fault)).model;
        let edges = &model.topology().edges;
        let [low, high] = model.bounds();
        for is_in_rows in [false, true] {
            let mut skin = Skin::new(Frame::around(low, high).unwrap());
            let coarse = Uniform(1e3 * distance(low, high));
            if is_in_rows { mesh_edges_in_rows(&model, &coarse, &mut skin).unwrap() } else { mesh_edges(&model, &coarse, &mut skin).unwrap() }
            let mut ends: Vec<[u32; 2]> = skin.segments.iter().map(|segment| [segment.nodes[0].min(segment.nodes[1]), segment.nodes[0].max(segment.nodes[1])]).collect();
            assert_eq!(ends.len(), wanted, "{}", file);
            ends.sort();
            ends.dedup();
            assert_eq!(ends.len(), wanted, "{}: two segments have the same ends", file);
            for edge in edges.ids() {
                let count = |edge: Id<Edge>| skin.segments.iter().filter(|segment| segment.edge == edge).count();
                let long = |edge: Id<Edge>| model.length(edge).value;
                let is_beside = |other: Id<Edge>| other != edge && edges[other].ends.is_some_and(|ends| edges[edge].ends.is_some_and(|own| ends.iter().all(|end| own.contains(end))));
                let is_bent = edges.ids().any(|other| is_beside(other) && long(other) <= long(edge) && count(other) == 1);
                assert!(count(edge) == 1 || is_bent, "{}: a bent edge stands for a straight one", file);
            }
            // Those that are there already stay as they are, and the others keep away from them.
            let bent = edges.ids().find(|&edge| skin.segments.iter().filter(|segment| segment.edge == edge).count() == 2).unwrap();
            let mut again = Skin::new(Frame::around(low, high).unwrap());
            let ends = edges[bent].ends.unwrap();
            let nodes = ends.map(|vertex| again.add_node(model.topology().vertices[vertex].point, skin::Spot::Vertex(vertex)).unwrap());
            again.segments.push(skin::Segment { nodes, edge: bent });
            mesh_edges(&model, &coarse, &mut again).unwrap();
            assert_eq!(again.segments.len(), wanted, "{}", file);
            assert_eq!(again.segments.iter().filter(|segment| segment.edge == bent).count(), 1, "{}", file);
        }
    }
}

fn main() {
    let mut random = Random(0x6c69_6e65);
    twins();
    fields(&mut random);
    edges();
    hooks();
    pairs();
    in_rows(&mut random);
    println!("size_field, mesh_line: ok");
}
