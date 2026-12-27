//! crates: exact fault arena geom_api geom_analytic mesh_core skin io samples tet_rules meshcheck
//! build: release
//! Hexahedra and wedges, judged by the checker and a second time by looking at many points. Each kind of broken mesh is refused for the right
//! reason.

use std::collections::BTreeMap;

use meshcheck::check;
use samples::{BrickDraft, Grid, Random};

type Vector = [f64; 3];

fn reason(text: &str) -> String {
    match check(text.as_bytes()) {
        Ok(_) => "valid".to_string(),
        Err(refusals) => refusals.first[0].reason.to_string(),
    }
}

const HEX_EDGES: [[usize; 2]; 12] = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// The elements by the usual shape functions, on a cube from -1 to 1, or a triangle times a line from -1 to 1

const HEX: [Vector; 20] = [
    [-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0],
    [0.0, -1.0, -1.0], [1.0, 0.0, -1.0], [0.0, 1.0, -1.0], [-1.0, 0.0, -1.0], [0.0, -1.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0], [-1.0, 0.0, 1.0],
    [-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0],
];

/// The value of each node's function
fn shape(count: usize, [r, s, t]: Vector) -> Vec<f64> {
    match count {
        8 => HEX[..8].iter().map(|[a, b, c]| (1.0 + a * r) * (1.0 + b * s) * (1.0 + c * t) / 8.0).collect(),
        20 => HEX.iter().map(|[a, b, c]| {
            let whole = (1.0 + a * r) * (1.0 + b * s) * (1.0 + c * t);
            if *a == 0.0 {
                (1.0 - r * r) * (1.0 + b * s) * (1.0 + c * t) / 4.0
            } else if *b == 0.0 {
                (1.0 + a * r) * (1.0 - s * s) * (1.0 + c * t) / 4.0
            } else if *c == 0.0 {
                (1.0 + a * r) * (1.0 + b * s) * (1.0 - t * t) / 4.0
            } else {
                whole * (a * r + b * s + c * t - 2.0) / 8.0
            }
        }).collect(),
        6 => {
            let l = [1.0 - r - s, r, s];
            [-1.0, 1.0].iter().flat_map(|c| l.map(|l| l * (1.0 + c * t) / 2.0)).collect()
        }
        _ => {
            let l = [1.0 - r - s, r, s];
            let ends = [-1.0, 1.0];
            let corners = ends.iter().flat_map(|c| l.map(|l| l * (1.0 + c * t) * (2.0 * l - 2.0 + c * t) / 2.0));
            let across = ends.iter().flat_map(|c| [0, 1, 2].map(|k| 2.0 * l[k] * l[(k + 1) % 3] * (1.0 + c * t)));
            corners.chain(across).chain(l.map(|l| l * (1.0 - t * t))).collect()
        }
    }
}

fn at(nodes: &[Vector], place: Vector) -> Vector {
    shape(nodes.len(), place).iter().zip(nodes).fold([0.0; 3], |sum, (weight, node)| [0, 1, 2].map(|k| sum[k] + weight * node[k]))
}

/// By differences, which are exact to rounding, since the functions are of degree 2 along each axis
fn determinant(nodes: &[Vector], place: Vector) -> f64 {
    let ways = [0, 1, 2].map(|k| {
        let h = 0.125;
        let (mut up, mut down) = (place, place);
        up[k] += h;
        down[k] -= h;
        let (p, q) = (at(nodes, up), at(nodes, down));
        [0, 1, 2].map(|x| (p[x] - q[x]) / (2.0 * h))
    });
    dot(cross(ways[0], ways[1]), ways[2])
}

fn places(count: usize, fine: usize) -> Vec<Vector> {
    let n = fine as f64;
    let is_wedge = count == 6 || count == 15;
    let mut all = Vec::new();
    for i in 0..=fine {
        for j in 0..=fine {
            for k in 0..=fine {
                let (r, s, t) = (i as f64 / n, j as f64 / n, 2.0 * k as f64 / n - 1.0);
                if !is_wedge {
                    all.push([2.0 * r - 1.0, 2.0 * s - 1.0, t]);
                } else if i + j <= fine {
                    all.push([r, s, t]);
                }
            }
        }
    }
    all
}

/// By Gauss's rule with 4 points in each direction, where a wedge's triangle is a square with one side drawn together
fn volume(nodes: &[Vector]) -> f64 {
    let rule = [(-0.8611363115940526, 0.34785484513745385), (-0.33998104358485626, 0.6521451548625461), (0.33998104358485626, 0.6521451548625461), (0.8611363115940526, 0.34785484513745385)];
    let mut sum = 0.0;
    for (r, one) in rule {
        for (s, two) in rule {
            for (t, three) in rule {
                let (place, by) = if nodes.len() == 6 || nodes.len() == 15 {
                    let (u, v) = ((1.0 + r) / 2.0, (1.0 + s) / 2.0);
                    ([u * (1.0 - v), u * v, t], u / 4.0)
                } else {
                    ([r, s, t], 1.0)
                };
                sum += one * two * three * by * determinant(nodes, place);
            }
        }
    }
    sum
}

fn float(at: [i64; 3]) -> Vector {
    at.map(|at| at as f64)
}

const SIZE: f64 = (1u64 << 30) as f64;

fn everywhere(_: [usize; 3]) -> Option<u32> {
    Some(0)
}

fn never(_: [usize; 3]) -> bool {
    false
}

fn always(_: [usize; 3]) -> bool {
    true
}

fn straight(at: Vector) -> Vector {
    at.map(|x| x * SIZE)
}

/// Around the third axis, `inner` to 1 in radius
fn round(cells: [usize; 3], inner: f64, height: f64) -> impl Fn(Vector) -> Vector {
    move |[i, j, k]| {
        let (angle, radius) = (std::f64::consts::TAU * j / cells[1] as f64, inner + (1.0 - inner) * i / cells[0] as f64);
        [radius * angle.cos(), radius * angle.sin(), height * k / cells[2] as f64].map(|x| x * SIZE)
    }
}

/// A pipe bent into a ring
fn elbow(cells: [usize; 3]) -> impl Fn(Vector) -> Vector {
    move |[i, j, k]| {
        let turn = std::f64::consts::TAU;
        let (around, radius, along) = (turn * j / cells[1] as f64, 0.8 + 0.2 * i / cells[0] as f64, turn * k / cells[2] as f64);
        // Counterclockwise around its own axis, which goes around the third one
        let out = 3.0 - radius * around.cos();
        [out * along.cos(), out * along.sin(), radius * around.sin()].map(|x| x * SIZE / 4.0)
    }
}

fn good() -> Vec<(String, BrickDraft, usize)> {
    let mut all = Vec::new();
    for is_second_order in [false, true] {
        let order = if is_second_order { 2 } else { 1 };
        let mut add = |name: &str, pieces: usize, cells: [usize; 3], closed: [bool; 3], body: &dyn Fn([usize; 3]) -> Option<u32>, is_halved: &dyn Fn([usize; 3]) -> bool, place: &dyn Fn(Vector) -> Vector| {
            all.push((format!("{} of order {}", name, order), Grid { cells, closed, body, is_halved, is_second_order, place }.draft(), pieces));
        };
        let open = [false; 3];
        add("cube", 1, [1; 3], open, &everywhere, &never, &straight);
        add("two wedges", 1, [1; 3], open, &everywhere, &always, &straight);
        add("block", 1, [4, 3, 2], open, &everywhere, &|[i, j, _]| (i + j) % 3 == 0, &straight);
        add("two bodies", 1, [4, 3, 2], open, &|[i, _, _]| Some(if i < 2 { 7 } else { 3 }), &|[i, j, _]| (i + j) % 3 == 0, &straight);
        add("hollow block", 2, [3; 3], open, &|cell| if cell == [1; 3] { None } else { Some(0) }, &never, &straight);
        add("block with two hollows", 3, [5, 3, 3], open, &|cell| if cell == [1; 3] || cell == [3, 1, 1] { None } else { Some(0) }, &never, &straight);
        add("block in a hollow block", 1, [3; 3], open, &|cell| Some(if cell == [1; 3] { 1 } else { 0 }), &never, &straight);
        let twisted = |[i, j, k]: Vector| {
            let (x, y, angle) = (i - 1.0, j - 1.0, 0.25 * k);
            [x * angle.cos() - y * angle.sin(), x * angle.sin() + y * angle.cos(), k].map(|x| x * SIZE)
        };
        add("twisted bar", 1, [2, 2, 8], open, &everywhere, &|[i, j, _]| i == j, &twisted);
        // A cube with bulging sides and a wall of a hundredth, so that its facets bend by more than that
        let cushion = |at: Vector| {
            let at = at.map(|x| if x < 1.0 { -1.01 + 0.01 * x } else if x > 3.0 { 1.0 + 0.01 * (x - 3.0) } else { x - 2.0 });
            let under = at.map(|x| 1.0 - (x * x).min(1.0));
            [0, 1, 2].map(|k| at[k] * (1.0 + 0.15 * under[(k + 1) % 3] * under[(k + 2) % 3]) * SIZE)
        };
        let is_wall = |cell: [usize; 3]| cell.iter().any(|&k| k == 0 || k == 3);
        add("thin cushion", 2, [4; 3], open, &|cell| if is_wall(cell) { Some(0) } else { None }, &never, &cushion);
        add("full cushion", 1, [4; 3], open, &|cell| Some(if is_wall(cell) { 0 } else { 1 }), &never, &cushion);
        let around = [false, true, false];
        add("tube", 1, [2, 12, 3], around, &everywhere, &|[i, _, _]| i == 0, &round([2, 12, 3], 0.7, 2.0));
        add("thin tube", 1, [1, 48, 8], around, &everywhere, &never, &round([1, 48, 8], 0.99, 1.0));
        // The facets of these bend by more than the wall is thick.
        add("very thin tube", 1, [1, 24, 4], around, &everywhere, &never, &round([1, 24, 4], 0.998, 1.0));
        let wrapped = |at: Vector| {
            let [x, y, z] = round([1, 24, 6], 0.99, 1.5)(at);
            let (s, c) = (0.5 * z / SIZE).sin_cos();
            [x * c - y * s, x * s + y * c, z]
        };
        add("twisted tube", 1, [1, 24, 6], around, &everywhere, &never, &wrapped);
        add("ring of pipe", 2, [1, 16, 32], [false, true, true], &everywhere, &never, &elbow([1, 16, 32]));
        add("ring of wedges", 2, [1, 16, 32], [false, true, true], &everywhere, &always, &elbow([1, 16, 32]));
    }
    all
}

fn good_meshes_pass(random: &mut Random) -> usize {
    let mut count = 0;
    let mut wrong = 0;
    for (name, draft, pieces) in good() {
        let text = draft.text();
        let accepted = match check(text.as_bytes()) {
            Ok(accepted) => accepted,
            Err(found) => {
                println!("{}: {} times, {}", name, found.count, found.first[0]);
                wrong += 1;
                continue;
            }
        };
        assert_eq!(accepted.elements, draft.bricks.len());
        let solid = accepted.solid.unwrap();
        assert_eq!(solid.pieces, pieces, "{}", name);
        assert_eq!(solid.facets, draft.facets.len());
        let whole: f64 = draft.bricks.iter().map(|(_, nodes)| volume(&nodes.iter().map(|&node| float(draft.nodes[node as usize])).collect::<Vec<_>>())).sum();
        let found: f64 = accepted.measures.iter().filter(|m| m.kind.name() == "body").map(|m| m.of_mesh).sum();
        assert!((found / whole - 1.0).abs() < 1e-10, "{}: volume {} and {}", name, found, whole);
        let quality = solid.quality;
        assert!(0.0 < quality.smallest_angle.value && quality.largest_angle.value < 180.0);
        assert!(0.0 < quality.scaled_jacobian.value && quality.scaled_jacobian.value <= 1.0 + 1e-12, "{}: {}", name, quality.scaled_jacobian.value);
        assert!(quality.aspect.value >= 1.0 && quality.evenness.unwrap().value > 0.0 && quality.evenness.unwrap().value <= 1.0 + 1e-9);
        if name.starts_with("cube") {
            assert!((quality.smallest_angle.value - 90.0).abs() < 1e-9 && (quality.largest_angle.value - 90.0).abs() < 1e-9);
            assert!((quality.scaled_jacobian.value - 1.0).abs() < 1e-9 && (quality.aspect.value - 1.0).abs() < 1e-9);
            assert!(quality.warp.unwrap().value < 1e-6 && (quality.evenness.unwrap().value - 1.0).abs() < 1e-9);
            let areas: Vec<f64> = accepted.measures.iter().filter(|m| m.kind.name() == "face").map(|m| m.of_mesh / (SIZE * SIZE)).collect();
            assert!(areas.len() == 6 && areas.iter().all(|area| (area - 1.0).abs() < 1e-12), "{:?}", areas);
        }
        if name.starts_with("two wedges") {
            // With angles of 45, 45 and 90 degrees instead of 60
            let sharpest = (45f64.to_radians().sin() / 60f64.to_radians().sin(), 45.0, 2f64.sqrt());
            assert!((quality.scaled_jacobian.value - sharpest.0).abs() < 1e-9 && (quality.smallest_angle.value - sharpest.1).abs() < 1e-9 && (quality.aspect.value - sharpest.2).abs() < 1e-9);
        }
        count += 1;
        for _ in 0..3 {
            let moved = reason(&draft.renumbered(random).text());
            assert_eq!(moved, "valid", "{} renumbered", name);
            count += 1;
        }
    }
    assert_eq!(wrong, 0);
    count
}

/// One element with random nodes, alone in a file
fn single(random: &mut Random, count: usize, most: f64) -> BrickDraft {
    let is_wedge = count == 6 || count == 15;
    let unit = 1i64 << 30;
    let mut nodes: Vec<[i64; 3]> = HEX.iter().map(|at| at.map(|x| x as i64 * unit)).collect();
    if is_wedge {
        let corner = |k: usize| [[-unit, -unit], [unit, -unit], [-unit, unit]][k % 3];
        let corners: Vec<[i64; 3]> = (0..6).map(|k| [corner(k)[0], corner(k)[1], if k < 3 { -unit } else { unit }]).collect();
        let half = |a: usize, b: usize| [0, 1, 2].map(|x| (corners[a][x] + corners[b][x]) / 2);
        nodes = corners.iter().copied().chain([[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [0, 3], [1, 4], [2, 5]].map(|[a, b]| half(a, b))).collect();
    }
    nodes.truncate(count);
    let corners = if is_wedge { 6 } else { 8 };
    for (number, node) in nodes.iter_mut().enumerate() {
        let by = if number < corners { most } else { most / 2.0 };
        node.iter_mut().for_each(|x| *x += random.around((by * unit as f64) as i64));
    }
    let mut draft = BrickDraft::plain(nodes, vec![(0, (0..count as u32).collect())], 1);
    draft.close_by(&|_, face| face as u32);
    draft
}

fn random_elements(random: &mut Random) {
    for count in [8, 20, 6, 15] {
        let looked = places(count, 8);
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut maybe = 0;
        for round in 0..1000 {
            let draft = single(random, count, 0.3 + 0.12 * (round % 10) as f64);
            let nodes: Vec<Vector> = draft.nodes.iter().map(|&node| float(node)).collect();
            let regular = SIZE * SIZE * SIZE;
            let least = looked.iter().map(|&place| determinant(&nodes, place) / regular).fold(f64::INFINITY, f64::min);
            let answer = reason(&draft.text());
            match answer.as_str() {
                "inverted-element" => {
                    // Finer than the points of the first look
                    let finer = || places(count, 16).iter().map(|&place| determinant(&nodes, place) / regular).fold(f64::INFINITY, f64::min);
                    assert!(least <= 1e-9 || finer() <= 1e-9, "a good element of {} nodes is inverted: {}", count, least);
                }
                "element-not-shown-valid" => maybe += if least > 0.0 { 1 } else { 0 },
                _ => assert!(least > 0.0, "{} nodes: {} although the determinant is {}", count, answer, least),
            }
            *kinds.entry(answer).or_default() += 1;
        }
        assert!(kinds["valid"] > 100 && kinds["inverted-element"] > 100, "{:?}", kinds);
        println!("  {} nodes: {:?}, and {} of those not shown valid look good", count, kinds, maybe);
    }
}

/// Two copies of a mesh in one file, as bodies 0 and 1, the second one moved
fn twice(draft: &BrickDraft, moved: &dyn Fn([i64; 3]) -> [i64; 3]) -> BrickDraft {
    let mut both = draft.clone();
    let count = draft.nodes.len() as u32;
    both.nodes.extend(draft.nodes.iter().map(|&node| moved(node)));
    both.regions = vec![0, 1];
    both.bricks.extend(draft.bricks.iter().map(|(_, nodes)| (1, nodes.iter().map(|node| node + count).collect())));
    both.close();
    both
}

fn broken_meshes_are_refused(random: &mut Random) -> usize {
    let mut kinds: Vec<(String, &'static str, String)> = Vec::new();
    for is_second_order in [false, true] {
        let open = [false; 3];
        let grid = |cells: [usize; 3], body: &dyn Fn([usize; 3]) -> Option<u32>, is_halved: &dyn Fn([usize; 3]) -> bool, place: &dyn Fn(Vector) -> Vector| {
            Grid { cells, closed: open, body, is_halved, is_second_order, place }.draft()
        };
        let block = grid([2; 3], &everywhere, &never, &straight);
        let halved = grid([2; 3], &everywhere, &|[i, j, _]| i == j, &straight);
        let two = grid([2; 3], &|[i, _, _]| Some(i as u32), &never, &straight);
        let hollow = grid([3; 3], &|cell| if cell == [1; 3] { None } else { Some(0) }, &never, &straight);
        let unit = SIZE as i64;
        let node_at = |draft: &BrickDraft, at: [f64; 3]| draft.nodes.iter().position(|node| *node == at.map(|x| (x * SIZE) as i64)).unwrap() as u32;
        let middle = node_at(&block, [1.0; 3]);
        let mut add = |what: &str, reason, text: String| kinds.push((format!("{}, order {}", what, if is_second_order { 2 } else { 1 }), reason, text));
        let damaged = |draft: &BrickDraft, damage: &dyn Fn(&mut BrickDraft)| {
            let mut copy = draft.clone();
            damage(&mut copy);
            copy.text()
        };
        let text = block.text();
        let inner = grid([1; 3], &everywhere, &never, &straight);

        // The file
        let name = if is_second_order { "hex20" } else { "hex8" };
        add("tetrahedra behind hexahedra", "bad-structure", text.replacen("facets", if is_second_order { "elements tet10 0\nfacets" } else { "elements tet4 0\nfacets" }, 1));
        add("elements of two orders", "not-supported", text.replacen("facets", if is_second_order { "elements wedge6 0\nfacets" } else { "elements wedge15 0\nfacets" }, 1));
        if is_second_order {
            add("a pyramid without middle nodes beside those that have some", "not-supported", text.replacen("facets", "elements pyramid5 0\nfacets", 1));
        }
        add("the same shape twice", "bad-structure", text.replacen("facets", &format!("elements {} 0\nfacets", name), 1));
        add("a facet with five corners", "not-supported", damaged(&block, &|d| { let first = d.facets[0].3[0]; d.facets[0].3.push(first); }));
        add("a facet with two corners", "not-supported", damaged(&block, &|d| d.facets[0].3.truncate(2)));

        // Elements and nodes
        add("an element with a node twice", "repeated-node", damaged(&block, &|d| d.bricks[3].1[1] = d.bricks[3].1[0]));
        add("an element upside down", "inverted-element", damaged(&block, &|d| {
            let nodes = d.bricks[3].1.clone();
            for (place, from) in [4, 5, 6, 7, 0, 1, 2, 3, 12, 13, 14, 15, 8, 9, 10, 11].into_iter().enumerate().filter(|(place, _)| *place < nodes.len()) {
                d.bricks[3].1[place] = nodes[from];
            }
        }));
        add("a wedge upside down", "inverted-element", damaged(&halved, &|d| {
            let wedge = d.bricks.iter().position(|brick| brick.1.len() == 6 || brick.1.len() == 15).unwrap();
            let nodes = d.bricks[wedge].1.clone();
            for (place, from) in [3, 4, 5, 0, 1, 2, 9, 10, 11, 6, 7, 8].into_iter().enumerate().filter(|(place, _)| *place < nodes.len()) {
                d.bricks[wedge].1[place] = nodes[from];
            }
        }));
        add("a mirrored mesh", "inverted-element", damaged(&block, &|d| for node in d.nodes.iter_mut() { node[0] = -node[0] }));
        add("a node pulled through a face", "inverted-element", damaged(&block, &|d| d.nodes[middle as usize] = [-unit / 4, unit, unit]));
        // The determinants are positive, which is all that the exact signs ask for.
        if !is_second_order {
            add("an element a step high", "flat-element", damaged(&block, &|d| d.nodes[middle as usize] = [1, unit, unit]));
        }
        add("a node pulled onto a face", "inverted-element", damaged(&block, &|d| d.nodes[middle as usize] = [0, unit, unit]));
        add("a node in no element", "unused-node", damaged(&block, &|d| d.nodes.push([5, 6, 7])));
        add("two nodes in one place", "coincident-nodes", damaged(&block, &|d| {
            d.nodes.push([unit; 3]);
            let new = d.nodes.len() as u32 - 1;
            d.bricks[0].1.iter_mut().filter(|node| **node == middle).for_each(|node| *node = new);
            d.close();
        }));
        if is_second_order {
            let between = |d: &BrickDraft, a: usize| d.bricks[0].1[8 + a] as usize;
            add("a middle node past the quarter of its edge", "inverted-element", damaged(&block, &|d| { let node = between(d, 0); d.nodes[node][0] = unit / 5; }));
            add("a middle node at the quarter of its edge", "inverted-element", damaged(&block, &|d| { let node = between(d, 0); d.nodes[node][0] = unit / 4; }));
            add("an edge that bends through the element", "inverted-element", damaged(&block, &|d| { let node = between(d, 0); d.nodes[node] = [unit / 2, 3 * unit / 5, 3 * unit / 5]; }));
            add("two middle nodes for one edge", "middles-disagree", damaged(&block, &|d| {
                // The edge from the middle to the side is in four elements.
                let nodes = d.bricks[0].1.clone();
                let place = (0..12).find(|&k| nodes[8 + k] == node_at(d, [1.5, 1.0, 1.0]) || nodes[8 + k] == node_at(d, [1.0, 1.0, 0.5])).unwrap();
                let mut at = d.nodes[nodes[8 + place] as usize];
                at[0] += 1;
                d.nodes.push(at);
                d.bricks[0].1[8 + place] = d.nodes.len() as u32 - 1;
            }));
            // The second body has a corner where the first one has the middle of an edge.
            let start = [unit / 2, 0, 0];
            let mut both = twice(&block, &|node| [0, 1, 2].map(|k| start[k] + 9 * (node[k] - if k == 0 { 0 } else { 2 * unit }) / 10));
            let old = both.nodes.iter().rposition(|node| *node == start).unwrap() as u32;
            let kept = both.nodes.iter().position(|node| *node == start).unwrap() as u32;
            assert!(kept != old);
            both.nodes.remove(old as usize);
            both.bricks.iter_mut().flat_map(|brick| brick.1.iter_mut()).for_each(|node| *node = if *node == old { kept } else if *node > old { *node - 1 } else { *node });
            both.close();
            add("a middle node that is a corner", "middle-shared", both.text());
            // Apart as long as they are flat
            let bulged = |by: i64| {
                let mut both = twice(&block, &|[x, y, z]| [x + 21 * unit / 10, y, z]);
                let node = both.nodes.iter().position(|node| *node == [2 * unit, unit, unit / 2]).unwrap();
                both.nodes[node][0] += by;
                both.text()
            };
            assert_eq!(reason(&bulged(unit / 12)), "valid");
            add("two bodies of which one bulges into the other", "facets-not-shown-apart", bulged(unit / 8));
            // One side bulges, and a small body lies between that and the flat sides through the same corners. Then flat sides can't say whether it is
            // inside of the other one, and that is what the answer has to be.
            let mut bulging = block.clone();
            for node in bulging.nodes.iter_mut().filter(|node| node[0] == 2 * unit) {
                let around = |x: i64| 1.0 - (x as f64 / SIZE - 1.0).powi(2);
                node[0] += (0.5 * around(node[1]) * around(node[2]) * SIZE) as i64;
            }
            assert_eq!(reason(&bulging.text()), "valid");
            let count = bulging.nodes.len() as u32;
            let at = [2 * unit + 3 * unit / 10, unit / 2, 9 * unit / 10];
            bulging.nodes.extend(inner.nodes.iter().map(|node| [0, 1, 2].map(|k| at[k] + node[k] / 200)));
            bulging.regions.push(1);
            bulging.bricks.push((1, inner.bricks[0].1.iter().map(|node| node + count).collect()));
            bulging.close();
            let flat = bulging.nodes[count as usize][0] - bulging.nodes[node_at(&block, [2.0, 1.0, 1.0]) as usize][0];
            assert!(flat < 0, "it is behind the highest point");
            add("a body between a side's nodes and its bulge", "cover-not-shown", bulging.text());
            add("an element beyond the arithmetic", "curve-off-grid", damaged(&block, &|d| d.nodes.iter_mut().flatten().for_each(|x| *x *= 256)));
        }

        // Faces
        add("an element twice", "duplicate-element", damaged(&block, &|d| d.bricks.push(d.bricks[3].clone())));
        add("a missing element", "face-without-facet", damaged(&hollow, &|d| { d.bricks.remove(13); }));
        add("a missing facet", "face-without-facet", damaged(&block, &|d| { d.facets.remove(3); }));
        add("a facet twice", "duplicate-facet", damaged(&block, &|d| d.facets.push(d.facets[3].clone())));
        add("a facet with four corners as two with three", "face-without-facet", damaged(&block, &|d| {
            let (face, front, back, c) = d.facets.remove(3);
            d.facets.push((face, front, back, vec![c[0], c[1], c[2]]));
            d.facets.push((face, front, back, vec![c[2], c[3], c[0]]));
        }));
        add("a facet that no element has", "facet-without-face", damaged(&block, &|d| {
            let corners = vec![0, d.nodes.len() as u32 - 1, middle];
            d.facets.push((0, None, Some(0), corners));
        }));
        add("a facet turned around", "facet-reversed", damaged(&block, &|d| d.facets[3].3.reverse()));
        add("a facet whose corners are in a crossed order", "faces-disagree", damaged(&block, &|d| d.facets[3].3.swap(0, 1)));
        add("a facet with its sides swapped", "facet-reversed", damaged(&two, &|d| {
            let facet = d.facets.iter_mut().find(|facet| facet.1.is_some()).unwrap();
            *facet = (facet.0, facet.2, facet.1, facet.3.clone());
        }));
        add("a facet of another body", "facet-wrong-body", damaged(&two, &|d| {
            d.facets.iter_mut().find(|facet| facet.1.is_none() && facet.2 == Some(0)).unwrap().2 = Some(1);
        }));
        add("an interface without facets", "interface-without-facet", damaged(&two, &|d| d.facets.retain(|facet| facet.1.is_none())));
        add("a cavity full of elements", "facet-inside", {
            let mut full = grid([3; 3], &everywhere, &never, &straight);
            let number = |node: [i64; 3]| full.nodes.iter().position(|other| *other == node).unwrap() as u32;
            let moved = |corners: &[u32]| corners.iter().map(|&node| number(hollow.nodes[node as usize])).collect::<Vec<u32>>();
            let facets = hollow.facets.iter().map(|(face, front, back, corners)| (*face, *front, *back, moved(corners))).collect();
            full.facets = facets;
            full.text()
        });
        // An element whose far side goes to another place, with new nodes there
        let beside = |d: &mut BrickDraft, is_shared: bool| {
            let owners = d.faces().into_values().find(|owners| (owners.len() == 2) == is_shared).unwrap();
            let (number, _, face) = &owners[0];
            let nodes = d.bricks[*number].1.clone();
            let mut another = nodes.clone();
            for place in 0..8 {
                if !face.contains(&nodes[place]) {
                    let at = d.nodes[nodes[place] as usize];
                    let middle = [0, 1, 2].map(|x| nodes[..8].iter().map(|&node| d.nodes[node as usize][x]).sum::<i64>() / 8);
                    d.nodes.push([0, 1, 2].map(|x| (3 * at[x] + middle[x]) / 4));
                    another[place] = d.nodes.len() as u32 - 1;
                }
            }
            if is_second_order {
                for (k, [a, b]) in HEX_EDGES.into_iter().enumerate() {
                    if another[a] != nodes[a] || another[b] != nodes[b] {
                        let (p, q) = (d.nodes[another[a] as usize], d.nodes[another[b] as usize]);
                        d.nodes.push([0, 1, 2].map(|x| (p[x] + q[x]) / 2));
                        another[8 + k] = d.nodes.len() as u32 - 1;
                    }
                }
            }
            d.bricks.push((0, another));
        };
        add("three elements at one face", "crowded-face", damaged(&block, &|d| beside(d, true)));
        add("two elements on one side of a face", "overlapping-elements", damaged(&block, &|d| beside(d, false)));
        add("two wedges beside a hexahedron", "face-without-facet", {
            // Cut across the faces of the next one
            let mut wrong = grid([1, 1, 2], &everywhere, &always, &straight);
            let next = grid([1, 1, 1], &everywhere, &never, &|[x, y, z]| [x * SIZE, y * SIZE, (z + 2.0) * SIZE]);
            let places: Vec<u32> = next.nodes.iter().map(|node| wrong.nodes.iter().position(|other| other == node).unwrap_or_else(|| { wrong.nodes.push(*node); wrong.nodes.len() - 1 }) as u32).collect();
            wrong.bricks.push((0, next.bricks[0].1.iter().map(|&node| places[node as usize]).collect()));
            wrong.text()
        });

        // The boundary, with elements that are fine one by one and fit together
        let turn = |[x, y, z]: Vector| {
            // A bar around a ring that goes a little further than once, and through its start
            let (angle, radius) = (-0.62 * z, 3.0 + x);
            [radius * angle.cos(), -y - 0.02 * z, radius * angle.sin()].map(|x| x * SIZE)
        };
        add("a bar that runs through itself", "facets-not-shown-apart", grid([1, 1, 11], &everywhere, &never, &turn).text());
        let size = 2 * unit;
        let moved = |shift: [i64; 3]| twice(&block, &move |node| [0, 1, 2].map(|k| node[k] + shift[k])).text();
        add("two bodies that overlap", "facets-not-shown-apart", moved([unit / 3, unit / 5, unit / 7]));
        add("two bodies that touch in a face", "facets-not-shown-apart", moved([size, unit / 5, unit / 7]));
        add("two bodies that touch in an edge", "facets-not-shown-apart", moved([size, size, unit / 7]));
        let small = |node: [i64; 3]| node.map(|x| unit / 4 + x / 5);
        add("a body inside a solid one", "overlapping-elements", twice(&block, &small).text());
        let mut same = twice(&block, &small);
        same.regions = vec![0, 0];
        same.close();
        same.measures = vec!["body 0 1e0 0e0 1e300".to_string(), "face 0 1e0 0e0 1e300".to_string()];
        add("a part of a body that is there twice", "overlapping-elements", same.text());
        let mut filled = hollow.clone();
        let count = filled.nodes.len() as u32;
        filled.nodes.extend(inner.nodes.iter().map(|node| node.map(|x| 5 * unit / 4 + x / 2)));
        filled.regions.push(1);
        filled.bricks.push((1, inner.bricks[0].1.iter().map(|node| node + count).collect()));
        filled.close();
        assert_eq!(reason(&filled.text()), "valid", "a body in a cavity");
        // A body around another one without a cavity for it: the inner one comes first.
        add("a body around a solid one", "overlapping-elements", twice(&block, &|node| node.map(|x| 6 * x - 7 * unit / 2)).text());
        // Both touch in a node or an edge alone, and one is in the other.
        let along = grid([2, 2, 1], &everywhere, &never, &straight);
        let own = grid([1; 3], &everywhere, &never, &straight);
        for is_edge in [false, true] {
            let mut inside = along.clone();
            let place = |[x, y, z]: [i64; 3]| if is_edge { [(4 * x + y) / 10, (x + 4 * y) / 10, z + (x + y) / 10 * (unit - 2 * z).signum()] } else { [(4 * x + y + z) / 10, (x + 4 * y + z) / 10, (2 * x + 2 * y + 3 * z) / 10] };
            let mut names = Vec::new();
            for &node in &own.nodes {
                let at = place(node);
                names.push(inside.nodes.iter().position(|other| *other == at).unwrap_or_else(|| {
                    inside.nodes.push(at);
                    inside.nodes.len() - 1
                }) as u32);
            }
            let shared = names.iter().filter(|&&name| (name as usize) < along.nodes.len()).count();
            assert_eq!(shared, if !is_edge { 1 } else if is_second_order { 3 } else { 2 });
            inside.bricks.push((0, own.bricks[0].1.iter().map(|&node| names[node as usize]).collect()));
            inside.close();
            let what = if is_edge { "an edge" } else { "a node" };
            add(&format!("an element inside others that shares {} with them", what), "overlapping-elements", inside.text());
        }

        // Blocks of 8 elements that touch in edges alone. The sides of the one in the middle are on pieces of the boundary that don't close.
        let uneven = |[x, y, z]: Vector| [x + 0.1 * (y + z).sin(), y + 0.1 * (z + 2.0 * x).sin(), z + 0.1 * (x - y).sin()].map(|x| x * SIZE);
        let every_other = |[i, j, k]: [usize; 3]| if (i / 2 + j / 2 + k / 2) % 2 == 1 { Some(0) } else { None };
        add("blocks that touch in edges alone", "cover-not-shown", grid([6; 3], &every_other, &never, &uneven).text());

        // Edges and vertices
        let first = 0;
        add("a segment lost", "side-without-segment", damaged(&block, &|d| { d.segments.remove(first); }));
        add("a segment twice", "duplicate-segment", damaged(&block, &|d| d.segments.push(d.segments[first])));
        add("a segment across a facet", "segment-without-facet", damaged(&block, &|d| d.segments.push((12, [d.facets[0].3[0], d.facets[0].3[2]]))));
        add("a point lost", "end-without-point", damaged(&block, &|d| { d.points.remove(5); }));
        add("a point in the middle of the body", "point-without-facet", damaged(&block, &|d| d.points.push((8, middle))));

        // Measures
        let body = |value: &str| damaged(&block, &|d| { for m in d.measures.iter_mut() { if m.starts_with("body") { *m = format!("body 0 {} 0e0 1e25", value); } } });
        // Eight cubes of 2^30 steps
        let whole = 8.0 * SIZE * SIZE * SIZE;
        assert_eq!(reason(&body(&format!("{:e}", whole))), "valid");
        add("too little volume", "wrong-volume", body(&format!("{:e}", whole * 1.002)));
        let area = |value: f64| damaged(&block, &|d| { for m in d.measures.iter_mut() { if m.starts_with("face 2") { *m = format!("face 2 {:e} 0e0 1e16", value); } } });
        assert_eq!(reason(&area(4.0 * SIZE * SIZE)), "valid");
        add("too much area", "wrong-area", area(3.98 * SIZE * SIZE));

        // Whatever line a file stops after, it is refused.
        let two = two.text();
        for (end, _) in two.trim_end().char_indices().filter(|(at, _)| at % 7 == 0) {
            assert_ne!(reason(&two[..end]), "valid", "cut after {} bytes", end);
        }
    }
    // Elements that are fine at each corner and not inside
    let mut inside = 0;
    for count in [8, 20, 6, 15] {
        let found = (0..20000).find_map(|_| {
            let draft = single(random, count, if count == 8 { 1.1 } else { 0.8 });
            let nodes: Vec<Vector> = draft.nodes.iter().map(|&node| float(node)).collect();
            let corners: Vec<Vector> = places(count, 1);
            let is_good_there = corners.iter().all(|&place| determinant(&nodes, place) > 0.02 * SIZE * SIZE * SIZE);
            let is_bad_inside = is_good_there && places(count, 8).iter().any(|&place| determinant(&nodes, place) < -0.01 * SIZE * SIZE * SIZE);
            if is_bad_inside { Some(draft) } else { None }
        });
        if let Some(draft) = found {
            kinds.push((format!("an element of {} nodes that is turned over only inside", count), "inverted-element", draft.text()));
            inside += 1;
        }
    }
    assert!(inside >= 3, "{}", inside);
    // Between a good element and one that is turned over inside, there is one where the checker can't tell.
    let bad = kinds.iter().rfind(|kind| kind.0.contains("of 8 nodes that is turned over only inside")).unwrap().2.clone();
    let bad: Vec<[i64; 3]> = bad.lines().skip(3).take(8).map(|line| {
        let at: Vec<i64> = line.split(' ').map(|x| x.parse().unwrap()).collect();
        [at[0], at[1], at[2]]
    }).collect();
    let between = |by: f64| {
        let nodes = (0..8).map(|k| [0, 1, 2].map(|x| ((1.0 - by) * HEX[k][x] * SIZE + by * bad[k][x] as f64) as i64)).collect();
        let mut draft = BrickDraft::plain(nodes, vec![(0, (0..8).collect())], 1);
        draft.close_by(&|_, face| face as u32);
        draft
    };
    let (mut good, mut poor) = (0.0, 1.0);
    for _ in 0..40 {
        let middle = (good + poor) / 2.0;
        if reason(&between(middle).text()) == "inverted-element" { poor = middle } else { good = middle }
    }
    kinds.push(("an element that is hardly turned over".to_string(), "element-not-shown-valid", between(good).text()));
    // One cube on all of the grid is twice as long as the proof can take. No file of ours is like that.
    let cube = |half: i64| {
        let nodes = HEX[..8].iter().map(|at| at.map(|x| if x > 0.0 { half } else { -half })).collect();
        let mut draft = BrickDraft::plain(nodes, vec![(0, (0..8).collect())], 1);
        draft.close_by(&|_, face| face as u32);
        draft.text()
    };
    assert_eq!(reason(&cube(1 << 39)), "valid");
    kinds.push(("an element on all of the grid".to_string(), "element-not-shown-valid", cube(1 << 40)));

    let mut wrong = 0;
    for (what, expected, text) in &kinds {
        let actual = reason(text);
        if actual != *expected {
            println!("{}: expected {}, got {}", what, expected, actual);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0);
    kinds.len()
}

/// A cube as large as the checker takes, where the middle node of an edge is pulled across a side, mostly until close to the edge on the other side. The side is still one-to-one, but the
/// triangles that stand for it aren't. They are cut into parts again and again, whose numbers grow each time and must not get too large. Then the checker says that it can't tell.
fn large_folds(random: &mut Random) -> [usize; 2] {
    let half = 1i64 << 38;
    let mut counts = [0; 2];
    for round in 0..240 {
        let corners = HEX[..8].iter().map(|at| at.map(|x| if x > 0.0 { half } else { -half }));
        let middles = HEX_EDGES.iter().map(|&[a, b]| [0, 1, 2].map(|x| if HEX[a][x] == HEX[b][x] { if HEX[a][x] > 0.0 { half } else { -half } } else { 0 }));
        let mut nodes: Vec<[i64; 3]> = corners.chain(middles).collect();
        let edge = round % 12;
        let [a, b] = HEX_EDGES[edge];
        let across = (0..3).filter(|&x| HEX[a][x] == HEX[b][x]).nth(random.below(2)).unwrap();
        // How far it stays away from the other edge, as a part of the side
        let away = 10f64.powf(-6.0 * random.below(1 << 20) as f64 / (1 << 20) as f64);
        nodes[8 + edge][across] = (nodes[8 + edge][across] as f64 * (2.0 * away - 1.0)) as i64;
        let mut draft = BrickDraft::plain(nodes, vec![(0, (0..20).collect())], 1);
        draft.close_by(&|_, face| face as u32);
        let reason = reason(&draft.text());
        assert!(["valid", "facets-not-shown-apart"].contains(&reason.as_str()), "{} with {} left on edge {}", reason, away, edge);
        counts[usize::from(reason == "valid")] += 1;
    }
    counts
}

fn main() {
    let mut random = Random(0x6d65_7368_5200_0004);
    let good = good_meshes_pass(&mut random);
    let kinds = broken_meshes_are_refused(&mut random);
    random_elements(&mut random);
    let [refused, valid] = large_folds(&mut random);
    assert!(refused > 150 && valid > 5, "{} and {}", refused, valid);
    println!("bricks: ok, {} good meshes pass, {} kinds of broken ones are refused for the right reason, and {} of {} large cubes with an edge that is pulled across a side", good, kinds, refused, refused + valid);
}
