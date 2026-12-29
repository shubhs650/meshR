//! crates: arena fault geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface samples
//! build: release
//! Triangles cover each face once, on the true surface, with the wanted sizes and good angles. Random polygons on a plane, a
//! cylinder and a torus have the area that a formula gives, or are refused.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use arena::Id;
use geom_analytic::Place;
use geom_api::vector::{Vector, add, between, cross, dot, length, scale, sub, unit};
use geom_api::{
    Body, BodyKind, CurvePoint, Edge, EdgeUse, Extent, Face, FaceUse, Geometry, Loop, OnCurve, OnSurface, Range, Shell,
    SurfacePoint, Topology, Where,
};
use mesh_core::Frame;
use mesh_line::mesh_edges;
use mesh_surface::{BAD_SIZE, LOOPS_CROSS, OPEN_FACE, TOO_LONG, mesh_faces, untangle, worths};
use samples::{Random, Sample, shapes};
use size_field::{Field, Sizes, Source, Uniform};
use skin::{Segment, Skin, Spot};

fn angles(skin: &Skin, nodes: [u32; 3]) -> f64 {
    let at = nodes.map(|node| skin.position(node));
    (0..3)
        .map(|k| {
            let (u, v) = (sub(at[(k + 1) % 3], at[k]), sub(at[(k + 2) % 3], at[k]));
            length(cross(u, v)).atan2(dot(u, v)).to_degrees()
        })
        .fold(180.0, f64::min)
}

fn area(skin: &Skin, nodes: [u32; 3]) -> f64 {
    let [a, b, c] = nodes.map(|node| skin.position(node));
    length(cross(sub(b, a), sub(c, a))) / 2.0
}

/// What holds for every skin: each face's triangles close around its loops and look along its surface, and nothing else does.
fn check(name: &str, geometry: &dyn Geometry, skin: &Skin) {
    let topology = geometry.topology();
    for face in topology.faces.ids() {
        let mut sides: Vec<[u32; 2]> = Vec::new();
        for triangle in skin.triangles.iter().filter(|triangle| triangle.face == face) {
            let [a, b, c] = triangle.nodes;
            sides.extend([[a, b], [b, c], [c, a]]);
            let at = triangle.nodes.map(|node| skin.position(node));
            let normal = unit(cross(sub(at[1], at[0]), sub(at[2], at[0]))).expect("a triangle has an area");
            let middle = [0, 1, 2].map(|k| (at[0][k] + at[1][k] + at[2][k]) / 3.0);
            let on = geometry.project_to_face(face, middle);
            let along = dot(normal, geometry.on_face(face, on.uv).normal);
            assert!(along > 0.5, "{}: a triangle looks away: {}", name, along);
            for (node, at) in triangle.nodes.iter().zip(at) {
                assert!(geometry.project_to_face(face, at).distance <= 3.0 * skin.snapped + 1e-12, "{}: node {}", name, node);
                if let Spot::Face(other, uv) = skin.spots[*node as usize] {
                    assert!(other == face && length(sub(geometry.on_face(face, uv).point, at)) <= skin.snapped + 1e-12);
                }
            }
        }
        sides.sort_unstable();
        assert!(sides.windows(2).all(|pair| pair[0] != pair[1]), "{}: a side is there twice", name);
        // The sides without a partner are the loops' segments, in their direction.
        let open: BTreeSet<[u32; 2]> = sides.iter().copied().filter(|&[a, b]| sides.binary_search(&[b, a]).is_err()).collect();
        let mut wanted = BTreeSet::new();
        for step in topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter()) {
            for segment in skin.segments.iter().filter(|segment| segment.edge == step.edge) {
                let [a, b] = segment.nodes;
                wanted.insert(if step.is_forward { [a, b] } else { [b, a] });
            }
        }
        assert_eq!(open, wanted, "{}: face {}", name, topology.faces[face].name);
    }
}

fn euler(skin: &Skin) -> i64 {
    // Every node has a triangle, and every side two.
    skin.nodes.len() as i64 - 3 * skin.triangles.len() as i64 / 2 + skin.triangles.len() as i64
}

fn frame_of(geometry: &dyn Geometry) -> Frame {
    let [low, high] = geometry.bounds();
    Frame::around(low, high).unwrap()
}

/// Fine near a point, coarse elsewhere
fn graded(geometry: &dyn Geometry, size: f64) -> Field {
    let spot = geometry.on_face(geometry.topology().faces.ids().last().unwrap(), [0.1, 0.2]).point;
    Field::new(vec![Source { point: spot, radius: 0.0, size: size / 5.0 }], 0.25, 0.0, size)
}

/// Every shape in two places, of which this takes one in four
fn models_are_covered(turn: usize) -> (usize, usize) {
    let turned = Place::along([3.0, -2.0, 1.0], [0.3, 0.5, 0.8], [1.0, 0.1, 0.0]).unwrap();
    let (mut skins, mut triangles) = (0, 0);
    for (k, place) in [Place::HOME, turned].into_iter().enumerate() {
        for (j, Sample { name, model, euler: expected, radius, .. }) in shapes(place).into_iter().enumerate() {
            if (2 * k + j) % 4 != turn {
                continue;
            }
            for part in [0.7, 0.3, 0.1] {
                let size = part * if radius > 1.0 { 1.0 } else { radius };
                for sizes in [&Uniform(size) as &dyn Sizes, &graded(&model, size)] {
                    let mut skin = Skin::new(frame_of(&model));
                    mesh_edges(&model, sizes, &mut skin).unwrap();
                    let segments = skin.segments.clone();
                    if let Err(fault) = mesh_faces(&model, sizes, &mut skin) {
                        panic!("{} at {}: {}", name, size, fault);
                    }
                    assert!(skin.segments == segments);
                    check(name, &model, &skin);
                    assert_eq!(euler(&skin), expected, "{}", name);
                    for face in model.topology().faces.ids() {
                        let mine = skin.triangles.iter().filter(|t| t.face == face);
                        let (sum, truth) = (mine.map(|t| area(&skin, t.nodes)).sum::<f64>(), model.area(face).value);
                        // Chords cut off about part^2 / 8 of a circle's width, and up to twice that with both curvatures.
                        assert!((sum / truth - 1.0).abs() < 0.4 * part * part + 1e-9, "{} at {}: {} for {} with {}", name, size, sum, truth, skin.triangles.len());
                    }
                    if part < 0.5 {
                        let least = skin.triangles.iter().map(|t| angles(&skin, t.nodes)).fold(180.0, f64::min);
                        assert!(least > 17.0, "{} at {}: an angle of {}", name, size, least);
                        let good = skin.triangles.iter().filter(|t| angles(&skin, t.nodes) > 35.0).count();
                        assert!(good as f64 > 0.85 * skin.triangles.len() as f64, "{}: {} of {}", name, good, skin.triangles.len());
                    }
                    // The mean length of sides against the wanted size there
                    let (mut sum, mut count) = (0.0, 0);
                    for triangle in &skin.triangles {
                        let [a, b, _] = triangle.nodes;
                        sum += length(sub(skin.position(a), skin.position(b))) / sizes.at(skin.middle(a, b));
                        count += 1;
                    }
                    let mean = sum / count as f64;
                    assert!(part > 0.5 || (0.85..1.1).contains(&mean), "{} at {}: sides are {} of the size", name, size, mean);
                    skins += 1;
                    triangles += skin.triangles.len();
                }
            }
        }
    }
    (skins, triangles)
}

/// One face with polygons as loops, on a plane, a cylinder or a torus. Parameters are lengths on the plane and the cylinder.
struct Sheet {
    topology: Topology,
    periods: [Option<f64>; 2],
    polygons: Vec<Vec<[f64; 2]>>,
    /// Of the torus, whose tube has the radius 1
    major: f64,
}

const HEIGHT: f64 = 10.0;

impl Sheet {
    fn new(periods: [Option<f64>; 2], polygons: Vec<Vec<[f64; 2]>>) -> Sheet {
        let mut topology = Topology::default();
        let mut loops = Vec::new();
        for _ in &polygons {
            let edge = topology.edges.push(Edge { name: String::new(), ends: None });
            loops.push(Loop { edges: vec![EdgeUse { edge, is_forward: true }] });
        }
        let face = topology.faces.push(Face { name: String::new(), loops, points: Vec::new() });
        let shell = topology.shells.push(Shell { faces: vec![FaceUse { face, is_outward: true }] });
        topology.bodies.push(Body { name: String::new(), kind: BodyKind::Sheet, shells: vec![shell], edges: Vec::new() });
        Sheet { topology, periods, polygons, major: 3.0 }
    }

    /// The edges are meshed with the polygons' corners.
    fn skin(&self) -> Skin {
        let mut skin = Skin::new(frame_of(self));
        for (edge, polygon) in self.topology.edges.ids().zip(&self.polygons) {
            let first = skin.nodes.len() as u32;
            let count = polygon.len() as u32;
            for (k, &uv) in polygon.iter().enumerate() {
                skin.add_node(self.at(uv).point, Spot::Edge(edge, k as f64)).unwrap();
            }
            for k in 0..count {
                skin.segments.push(Segment { nodes: [first + k, first + (k + 1) % count], edge });
            }
        }
        skin
    }

    fn at(&self, [u, v]: [f64; 2]) -> SurfacePoint {
        let zero = [0.0; 3];
        match self.periods {
            [None, None] => SurfacePoint {
                point: [u, v, 0.0], du: [1.0, 0.0, 0.0], dv: [0.0, 1.0, 0.0], duu: zero, duv: zero, dvv: zero, normal: [0.0, 0.0, 1.0],
            },
            [Some(period), None] => {
                let radius = period / TAU;
                let (s, c) = (u / radius).sin_cos();
                SurfacePoint {
                    point: [radius * c, radius * s, v], du: [-s, c, 0.0], dv: [0.0, 0.0, 1.0],
                    duu: [-c / radius, -s / radius, 0.0], duv: zero, dvv: zero, normal: [c, s, 0.0],
                }
            }
            _ => {
                // u goes around the tube here, and v around the axis, both by angle.
                let ((s, c), (t, d)) = (u.sin_cos(), v.sin_cos());
                let away = self.major + c;
                SurfacePoint {
                    point: [away * d, -away * t, s], du: [-s * d, s * t, c], dv: [-away * t, -away * d, 0.0],
                    duu: zero, duv: zero, dvv: zero, normal: [c * d, -c * t, s],
                }
            }
        }
    }
}

impl Geometry for Sheet {
    fn topology(&self) -> &Topology { &self.topology }
    fn bounds(&self) -> [Vector; 2] { [-1.0, 1.0].map(|sign| [sign * HEIGHT.max(self.major + 1.0); 3]) }
    fn face_range(&self, _: Id<Face>) -> [Range; 2] {
        self.periods.map(|period| match period {
            Some(period) => Range { low: 0.0, high: period, period: Some(period) },
            None => Range { low: -HEIGHT, high: HEIGHT, period: None },
        })
    }
    fn on_face(&self, _: Id<Face>, uv: [f64; 2]) -> SurfacePoint { self.at(uv) }
    fn project_to_face(&self, _: Id<Face>, [x, y, z]: Vector) -> OnSurface {
        let uv = match self.periods {
            [None, None] => [x, y],
            [Some(period), None] => [y.atan2(x).rem_euclid(TAU) * period / TAU, z],
            _ => [z.atan2((x * x + y * y).sqrt() - self.major).rem_euclid(TAU), (-y).atan2(x).rem_euclid(TAU)],
        };
        let point = self.at(uv).point;
        OnSurface { uv, point, distance: length(sub(point, [x, y, z])) }
    }
    fn edge_range(&self, edge: Id<Edge>) -> Range {
        let count = self.polygons[edge.index()].len() as f64;
        Range { low: 0.0, high: count, period: Some(count) }
    }
    fn on_edge(&self, _: Id<Edge>, _: f64) -> CurvePoint { unreachable!("the edges are meshed") }
    fn project_to_edge(&self, _: Id<Edge>, _: Vector) -> OnCurve { unreachable!("the edges are meshed") }
    fn classify(&self, _: Id<Body>, _: Vector, _: f64) -> Where { unreachable!("a sheet has no inside") }
    fn volume(&self, _: Id<Body>) -> Extent { unreachable!("a sheet has no volume") }
    fn area(&self, _: Id<Face>) -> Extent { unreachable!("the test computes it") }
    fn length(&self, _: Id<Edge>) -> Extent { unreachable!("the edges are meshed") }
}

fn number(random: &mut Random, low: f64, high: f64) -> f64 {
    low + (high - low) * random.below(1 << 20) as f64 / (1 << 20) as f64
}

/// Counterclockwise around a point, with corners at random distances
fn star(random: &mut Random, centre: [f64; 2], radii: [f64; 2], count: usize) -> Vec<[f64; 2]> {
    (0..count)
        .map(|k| {
            let angle = TAU * (k as f64 + number(random, 0.0, 0.6)) / count as f64;
            let radius = number(random, radii[0], radii[1]);
            [centre[0] + radius * angle.cos(), centre[1] + radius * angle.sin()]
        })
        .collect()
}

fn polygon_area(polygon: &[[f64; 2]]) -> f64 {
    (0..polygon.len())
        .map(|k| { let ([a, b], [c, d]) = (polygon[k], polygon[(k + 1) % polygon.len()]); (a * d - b * c) / 2.0 })
        .sum()
}

fn reversed(mut polygon: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    polygon.reverse();
    polygon
}

/// The signed area of the triangles in the plane of the parameters. It is right if they cover the inside once.
fn flat_area(sheet: &Sheet, skin: &Skin) -> f64 {
    let face = sheet.topology.faces.ids().next().unwrap();
    skin.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.nodes.map(|node| sheet.project_to_face(face, skin.position(node)).uv);
            let near = |to: [f64; 2]| [0, 1].map(|k| match sheet.periods[k] {
                Some(period) => (to[k] - a[k] + period / 2.0).rem_euclid(period) - period / 2.0,
                None => to[k] - a[k],
            });
            let (b, c) = (near(b), near(c));
            let doubled = b[0] * c[1] - b[1] * c[0];
            // Where the surface bends, a flat triangle between long segments may look well along it and still turn there.
            assert!(doubled > 0.0 || sheet.periods != [None, None], "a triangle is turned over");
            doubled / 2.0
        })
        .sum()
}

fn random_polygons(random: &mut Random) -> usize {
    let mut seen = [0; 3];
    for round in 0..900 {
        let kind = round % 3;
        let period = 8.0;
        let count = 3 + random.below(40);
        let (sheet, area) = match kind {
            // A star with holes, some of which run into it or into each other
            0 => {
                let mut polygons = vec![star(random, [0.5, 0.2], [3.0, 5.0], count)];
                for _ in 0..random.below(4) {
                    let centre = [number(random, -2.0, 2.0), number(random, -2.0, 2.0)];
                    let count = 3 + random.below(12);
                    polygons.push(reversed(star(random, centre, [0.2, 1.0], count)));
                }
                let area = polygons.iter().map(|p| polygon_area(p)).sum::<f64>();
                (Sheet::new([None, None], polygons), area)
            }
            // Around a cylinder between two rims that go up and down, maybe with a hole across the end of the period
            1 => {
                let count = 12 + random.below(40);
                let mut rim = |level: f64| -> Vec<[f64; 2]> {
                    (0..count).map(|k| [period * k as f64 / count as f64, level + number(random, 0.0, 1.0)]).collect()
                };
                let (low, high) = (rim(-3.0), rim(2.0));
                let under = |rim: &[[f64; 2]]| rim.iter().map(|p| p[1]).sum::<f64>() * period / count as f64;
                let mut area = under(&high) - under(&low);
                let mut polygons = vec![low, reversed(high)];
                if random.below(3) > 0 {
                    let hole = star(random, [number(&mut Random(round as u64 + 1), -1.0, 1.0), 0.0], [0.5, 1.5], 9);
                    area -= polygon_area(&hole);
                    polygons.push(reversed(hole).iter().map(|&[u, v]| [u.rem_euclid(period), v]).collect());
                }
                (Sheet::new([Some(period), None], polygons), area)
            }
            // A torus with a hole, or only the piece that would be the hole
            _ => {
                let centre = [number(random, 0.0, TAU), number(random, 0.0, TAU)];
                let hole = star(random, centre, [0.7, 1.2], 24);
                let is_piece = random.below(2) == 0;
                let area = if is_piece { polygon_area(&hole) } else { TAU * TAU - polygon_area(&hole) };
                let hole = if is_piece { hole } else { reversed(hole) };
                let hole = hole.iter().map(|&[u, v]| [u.rem_euclid(TAU), v.rem_euclid(TAU)]).collect();
                (Sheet::new([Some(TAU), Some(TAU)], vec![hole]), area)
            }
        };
        let mut skin = sheet.skin();
        match mesh_faces(&sheet, &Uniform(0.5), &mut skin) {
            Ok(()) => {
                check("sheet", &sheet, &skin);
                let sum = flat_area(&sheet, &skin);
                assert!((sum - area).abs() < 1e-6, "round {}: {} for {}", round, sum, area);
                seen[kind] += 1;
            }
            Err(fault) => {
                assert!(kind == 0 && [LOOPS_CROSS, OPEN_FACE].contains(&fault.reason) || fault.reason == TOO_LONG, "round {}: {}", round, fault);
                if kind == 0 { assert!(sheet.polygons.len() > 1 || fault.reason != LOOPS_CROSS, "{}", fault); }
            }
        }
    }
    assert!(seen[0] > 100 && seen[1] > 200 && seen[2] > 200, "{:?}", seen);
    seen.iter().sum()
}

struct Broken;

impl Sizes for Broken {
    fn at(&self, point: Vector) -> f64 {
        if point[0] > 0.4 { 0.0 } else { 0.5 }
    }
}

/// Fillets of a quarter turn, all around a wide ring, with sizes of 30 degrees of it. No side may cut across.
fn fillets() -> usize {
    const MAJOR: f64 = 18.0;
    let mut count = 0;
    for quarter in 0..12 {
        let from = quarter as f64 * TAU / 12.0 + 0.01;
        let size = TAU / 12.0;
        let rim = |u: f64| {
            let around = (TAU * (MAJOR + u.cos()) / size).round() as usize;
            (0..around).map(|k| [u, TAU * k as f64 / around as f64]).collect::<Vec<_>>()
        };
        let sheet = Sheet { major: MAJOR, ..Sheet::new([Some(TAU), Some(TAU)], vec![rim(from + TAU / 4.0), reversed(rim(from))]) };
        let mut skin = sheet.skin();
        mesh_faces(&sheet, &Uniform(size), &mut skin).unwrap_or_else(|fault| panic!("the fillet from {}: {}", from, fault));
        check("a fillet", &sheet, &skin);
        let face = sheet.topology.faces.ids().next().unwrap();
        let normal = |node: u32| sheet.at(sheet.project_to_face(face, skin.position(node)).uv).normal;
        for [a, b, c] in skin.triangles.iter().map(|triangle| triangle.nodes) {
            for (a, b) in [(a, b), (b, c), (c, a)] {
                let turn = dot(normal(a), normal(b)).clamp(-1.0, 1.0).acos().to_degrees();
                assert!(turn < 50.0, "the fillet from {}: a side turns by {} degrees", from, turn);
            }
        }
        count += 1;
    }
    count
}

/// Long pipes with rims that rise and fall. Far from both, triangles go once around and meet themselves.
fn wavy_rims(random: &mut Random) -> usize {
    let mut count = 0;
    for _ in 0..200 {
        let period = 6.0;
        let long = number(random, 5.0, 28.0);
        let mut rim = |level: f64| {
            let around = number(random, 13.0, 25.0).floor();
            let [start, first, wave, second] = [6.0, 6.0, 0.8, 0.4].map(|most| number(random, 0.0, most));
            (0..around as usize).map(|k| {
                let u = (start + k as f64 / around * period) % period;
                [u, level + wave * ((u - first) * TAU / period).sin() + second * (2.0 * u * TAU / period).sin()]
            }).collect::<Vec<_>>()
        };
        let sheet = Sheet::new([Some(period), None], vec![rim(0.0), reversed(rim(long))]);
        let mut skin = sheet.skin();
        mesh_faces(&sheet, &Uniform(0.7), &mut skin).unwrap_or_else(|fault| panic!("a pipe of length {}: {}", long, fault));
        check("a pipe with wavy rims", &sheet, &skin);
        count += 1;
    }
    count
}

/// Long, narrow holes through a plate that isn't square to them, with few nodes around: 6 to 9 of them nearly in a row
fn leaning_holes(random: &mut Random) -> usize {
    let mut count = 0;
    for degrees in [0.0, 0.3, 1.0, 3.0, 7.0, 12.0, 20.0, 28.0] {
        for around in 6..10 {
            let period = 6.0;
            let wave = f64::to_radians(degrees).tan() * period / TAU;
            let mut rim = |level: f64| {
                let [start, first] = [6.0; 2].map(|most| number(random, 0.0, most));
                let at = |k: i32| (start + k as f64 / around as f64 * period) % period;
                (0..around).map(|k| [at(k), level + wave * ((at(k) - first) * TAU / period).sin()]).collect::<Vec<_>>()
            };
            let sheet = Sheet::new([Some(period), None], vec![rim(0.0), reversed(rim(27.0))]);
            let mut skin = sheet.skin();
            mesh_faces(&sheet, &Uniform(1.2), &mut skin).unwrap_or_else(|fault| panic!("a hole {} degrees off with {} nodes around: {}", degrees, around, fault));
            check("a hole that leans", &sheet, &skin);
            count += 1;
        }
    }
    count
}

fn refusals() -> usize {
    let square = |low: f64, high: f64| vec![[low, low], [high, low], [high, high], [low, high]];
    let plane = |polygons| Sheet::new([None, None], polygons);
    let cylinder = |polygons| Sheet::new([Some(6.0), None], polygons);
    let rim = |level: f64| (0..12).map(|k| [k as f64 / 2.0, level]).collect::<Vec<_>>();
    let bow = vec![[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]];
    let cases = [
        ("loops that cross", plane(vec![square(-2.0, 2.0), reversed(square(1.0, 3.0))]), LOOPS_CROSS),
        ("loops that touch at a node", plane(vec![square(-2.0, 2.0), reversed(vec![[2.0, 0.0], [1.0, 0.5], [1.0, -0.5]])]), LOOPS_CROSS),
        ("a loop through itself", plane(vec![bow]), LOOPS_CROSS),
        ("a hole that turns the wrong way", plane(vec![square(-2.0, 2.0), square(-1.0, 1.0)]), OPEN_FACE),
        ("a hole alone", plane(vec![reversed(square(-2.0, 2.0))]), OPEN_FACE),
        ("a cylinder with one rim", cylinder(vec![rim(0.0)]), OPEN_FACE),
        ("a cylinder with two lower rims", cylinder(vec![rim(0.0), rim(1.0)]), OPEN_FACE),
        ("a cylinder with a rim of three nodes", cylinder(vec![vec![[0.0, 0.0], [2.0, 0.0], [4.0, 0.0]], reversed(rim(5.0))]), TOO_LONG),
    ];
    for (what, sheet, reason) in &cases {
        let mut skin = sheet.skin();
        match mesh_faces(sheet, &Uniform(0.5), &mut skin) {
            Ok(()) => panic!("{} went through", what),
            Err(fault) => assert_eq!(fault.reason, *reason, "{}: {}", what, fault),
        }
    }
    let sheet = plane(vec![square(-1.0, 1.0)]);
    assert_eq!(mesh_faces(&sheet, &Broken, &mut sheet.skin()).unwrap_err().reason, BAD_SIZE);
    cases.len() + 1
}

/// Cells in 8 rows of 8 whose nodes inside are anywhere: mirrored, all at one place, or thrown about. They are laid out anew without a fold, and what has none stays.
fn folds_are_undone() -> usize {
    const ROWS: usize = 8;
    // A square, half a disc and a strip, each with its four corners in the grid
    let square = |side: usize, part: f64| match side {
        0 => [part, 0.0],
        1 => [1.0, part],
        2 => [1.0 - part, 1.0],
        _ => [0.0, 1.0 - part],
    };
    let half = |side: usize, part: f64| {
        let turn = TAU / 6.0 * (side as f64 - 1.0 + part);
        if side == 0 { [2.0 * part - 1.0, 0.0] } else { [turn.cos(), turn.sin()] }
    };
    let strip = |side: usize, part: f64| square(side, part).map(|own| own * 0.5).into_iter().zip([1.0, 0.1]).map(|(own, wide)| own * wide).collect::<Vec<f64>>().try_into().unwrap();
    // Four corners, the third of which turns inwards. No theorem holds for these.
    let dart = |depth: f64| move |side: usize, part: f64| {
        let corners = [[0.0, 0.0], [1.0, 0.0], [0.5 - depth, 0.5 - depth], [0.0, 1.0]];
        let [[a, b], [c, d]] = [corners[side], corners[(side + 1) % 4]];
        [a + part * (c - a), b + part * (d - b)]
    };
    let darts = [0.1, 0.2, 0.25, 0.3, 0.35].map(dart);
    let mut outlines: Vec<&dyn Fn(usize, f64) -> [f64; 2]> = vec![&square, &half, &strip];
    outlines.extend(darts.iter().map(|dart| dart as &dyn Fn(usize, f64) -> [f64; 2]));
    let mut kept = 0;
    let mut count = 0;
    for (which, outline) in outlines.into_iter().enumerate() {
        let polygon: Vec<[f64; 2]> = (0..4 * ROWS).map(|k| outline(k / ROWS, (k % ROWS) as f64 / ROWS as f64)).collect();
        let sheet = Sheet::new([None, None], vec![polygon]);
        let face = sheet.topology.faces.ids().next().unwrap();
        let random = &mut Random(0x666f_6c64 + which as u64);
        for start in 0..4 {
            let mut skin = sheet.skin();
            let middle = scale((0..4 * ROWS as u32).fold([0.0; 3], |sum, node| add(sum, skin.position(node))), 1.0 / (4 * ROWS) as f64);
            let mut nodes = [[0u32; ROWS + 1]; ROWS + 1];
            for (k, node) in (0..4 * ROWS).zip(0..) {
                let on = k % ROWS;
                let [i, j] = [[on, 0], [ROWS, on], [ROWS - on, ROWS], [0, ROWS - on]][k / ROWS];
                nodes[i][j] = node;
            }
            for i in 1..ROWS {
                for j in 1..ROWS {
                    let [low, high] = [nodes[i][0], nodes[i][ROWS]].map(|node| skin.position(node));
                    let part = j as f64 / ROWS as f64;
                    let place = match start {
                        0 => between(high, low, part),
                        1 => middle,
                        2 => add(middle, [0.01 * number(random, -1.0, 1.0), 0.01 * number(random, -1.0, 1.0), 0.0]),
                        _ => between(low, high, part),
                    };
                    nodes[i][j] = skin.add_on_face(&sheet, face, place).unwrap();
                }
            }
            let cells: Vec<Vec<u32>> = (0..ROWS * ROWS).map(|k| (k / ROWS, k % ROWS)).map(|(i, j)| vec![nodes[i][j], nodes[i + 1][j], nodes[i + 1][j + 1], nodes[i][j + 1]]).collect();
            let by_edge = vec![Vec::new(); sheet.topology.edges.len()];
            let worst = |skin: &Skin| worths(&sheet, skin, face, &cells, &by_edge).into_iter().fold(1.0, f64::min);
            let (before, old) = (worst(&skin), skin.clone());
            let has_changed = untangle(&sheet, &mut skin, face, &cells, &by_edge).unwrap();
            if which > 2 {
                let after = worst(&skin);
                assert!(if has_changed { after > before } else { after == before && skin.nodes == old.nodes }, "outline {} from start {}: {} before and {} after", which, start, before, after);
                kept += (before <= 0.0 && !has_changed) as usize;
            } else if start == 3 {
                assert!(before > 0.0 && !has_changed && skin.nodes == old.nodes, "outline {} had no fold", which);
            } else {
                // Four corners of a grid are never wider here than those of a hexagon.
                assert!(before <= 0.0 && has_changed && worst(&skin) > 0.02, "outline {} from start {}: {} before and {} after", which, start, before, worst(&skin));
                assert!((0..4 * ROWS).all(|node| skin.nodes[node] == old.nodes[node]), "a node of an edge has moved");
            }
            count += 1;
        }
    }
    assert!(kept > 0, "what is no better was never seen");
    count
}

fn main() {
    let work = |k: usize| match k {
        0..4 => models_are_covered(k),
        _ => (random_polygons(&mut Random(0x7375_7266 + k as u64)), 0),
    };
    let threads: Vec<_> = (0..6).map(|k| std::thread::spawn(move || work(k))).collect();
    let (mut counts, mut triangles) = ([0; 6], 0);
    for (k, thread) in threads.into_iter().enumerate() {
        let Ok((count, more)) = thread.join() else { unreachable!() };
        counts[k] = count;
        triangles += more;
    }
    let (fillets, pipes, holes, refused) = (fillets(), wavy_rims(&mut Random(0x7069_7065)), leaning_holes(&mut Random(0x686f_6c65)), refusals());
    println!(
        "mesh_surface: ok, {} skins of 12 shapes with {} triangles, {} random sheets, {} fillets, {} long pipes, {} holes that lean, {} folded nets, {} refusals",
        counts[..4].iter().sum::<usize>(), triangles, counts[4] + counts[5], fillets, pipes, holes, folds_are_undone(), refused
    );
}
