//! crates: samples meshcheck mesh_core io exact
//! build: release
//! Solids of several shapes in one mesh, and parts that ties, links and springs hold together. The checker accepts good ones, agrees with a second
//! look at many points, and names what is wrong with the others.

use std::collections::BTreeMap;

use mesh_core::{Corner, Entity, Frame, Group, Hold, Link, Mesh, PointMass, Reach, Section, Shape, Spring, Tie};
use samples::{BrickDraft, Fill, Mixture, Random, Sheets, pipe, shell};

type Vector = [f64; 3];

fn reason(text: &str) -> String {
    match meshcheck::check(text.as_bytes()) {
        Ok(_) => "valid".to_string(),
        Err(refusals) => refusals.first[0].reason.to_string(),
    }
}

fn accepted(what: &str, mesh: &Mesh) -> meshcheck::Accepted {
    match meshcheck::check(io::native(mesh).as_bytes()) {
        Ok(accepted) => accepted,
        Err(found) => panic!("{} is refused: {}", what, found.first[0]),
    }
}

/// Steps in a unit of length
const SIZE: f64 = 1073741824.0;

fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn six_volumes([a, b, c, d]: [Vector; 4]) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    (u[1] * v[2] - u[2] * v[1]) * w[0] + (u[2] * v[0] - u[0] * v[2]) * w[1] + (u[0] * v[1] - u[1] * v[0]) * w[2]
}

// Pyramids by themselves

/// The determinant at a place on the base, by hand: the base is bilinear, and the way to the top doesn't change along it.
fn over_base(nodes: &[Vector], u: f64, v: f64) -> f64 {
    let mix = |weights: [f64; 4]| [0, 1, 2].map(|x| (0..4).map(|k| weights[k] * nodes[k][x]).sum::<f64>());
    let at = mix([(1.0 - u) * (1.0 - v), u * (1.0 - v), u * v, (1.0 - u) * v]);
    let (along, across) = (mix([v - 1.0, 1.0 - v, v, -v]), mix([u - 1.0, -u, u, 1.0 - u]));
    let plus = |a: Vector, b: Vector| [0, 1, 2].map(|x| a[x] + b[x]);
    six_volumes([at, plus(at, along), plus(at, across), nodes[4]])
}

fn random_pyramids(random: &mut Random) {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut maybe = 0;
    for round in 0..2000 {
        let unit = SIZE as i64;
        let mut nodes = vec![[-unit, -unit, 0], [unit, -unit, 0], [unit, unit, 0], [-unit, unit, 0], [0, 0, unit]];
        let most = 0.3 + 0.12 * (round % 10) as f64;
        nodes.iter_mut().for_each(|node| node.iter_mut().for_each(|x| *x += random.around((most * SIZE) as i64)));
        let mut draft = BrickDraft::plain(nodes.clone(), vec![(0, vec![0, 1, 2, 3, 4])], 1);
        draft.close_by(&|_, face| face as u32);
        let nodes: Vec<Vector> = nodes.iter().map(|node| node.map(|x| x as f64 / SIZE)).collect();
        let least = |fine: usize| {
            let part = |k: usize| k as f64 / fine as f64;
            (0..=fine).flat_map(|i| (0..=fine).map(move |j| (i, j))).map(|(i, j)| over_base(&nodes, part(i), part(j))).fold(f64::INFINITY, f64::min)
        };
        let answer = reason(&draft.text());
        match answer.as_str() {
            "inverted-element" => assert!(least(64) <= 1e-9, "a good pyramid is inverted: {}", least(64)),
            "element-not-shown-valid" => maybe += if least(64) > 0.0 { 1 } else { 0 },
            _ => assert!(least(16) > 0.0, "{} although the determinant is {}", answer, least(16)),
        }
        *kinds.entry(answer).or_default() += 1;
    }
    assert!(kinds["valid"] > 200 && kinds["inverted-element"] > 200, "{:?}", kinds);
    println!("  pyramids: {:?}, and {} of those not shown valid look good", kinds, maybe);
}

// Several shapes that share faces

fn bent([x, y, z]: Vector) -> Vector {
    [x + 0.1 * (y + 0.5 * z).sin(), y + 0.08 * (x * 1.7).cos(), z + 0.1 * (0.9 * x + 0.4 * y).sin()].map(|x| x * SIZE)
}

/// By splitting: a pyramid holds the mean of what it holds with either diagonal of its base, and a hexahedron or wedge is made of pyramids on
/// all its faces.
fn volume_of(nodes: &[Vector]) -> f64 {
    let nodes = &nodes[..match nodes.len() { 4 | 10 => 4, 5 => 5, 6 | 15 => 6, _ => 8 }];
    let on = |base: [usize; 4], top: Vector| {
        let [a, b, c, d] = base.map(|k| nodes[k]);
        (six_volumes([a, b, c, top]) + six_volumes([a, c, d, top]) + six_volumes([a, b, d, top]) + six_volumes([b, c, d, top])) / 12.0
    };
    let middle = [0, 1, 2].map(|x| nodes.iter().map(|node| node[x]).sum::<f64>() / nodes.len() as f64);
    match nodes.len() {
        4 => six_volumes([nodes[0], nodes[1], nodes[2], nodes[3]]) / 6.0,
        5 => on([0, 1, 2, 3], nodes[4]),
        6 => {
            let ends = (six_volumes([nodes[0], nodes[1], nodes[2], middle]) + six_volumes([nodes[3], nodes[5], nodes[4], middle])) / 6.0;
            ends + on([0, 3, 4, 1], middle) + on([1, 4, 5, 2], middle) + on([2, 5, 3, 0], middle)
        }
        _ => [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]].iter().map(|&base| on(base, middle)).sum(),
    }
}

fn mixtures(random: &mut Random) -> usize {
    let mut count = 0;
    let mut check = |what: &str, draft: &BrickDraft| {
        let text = draft.text();
        let found = meshcheck::check(text.as_bytes()).unwrap_or_else(|found| panic!("{} is refused: {}", what, found.first[0]));
        for (number, &body) in draft.regions.iter().enumerate() {
            let own = draft.bricks.iter().filter(|brick| brick.0 as usize == number);
            let should: f64 = own.map(|(_, nodes)| volume_of(&nodes.iter().map(|&node| draft.nodes[node as usize].map(|x| x as f64)).collect::<Vec<_>>())).sum();
            let has = found.measures.iter().find(|measure| measure.kind == meshcheck::Kind::Body && measure.entity == body).unwrap().of_mesh;
            assert!((has / should - 1.0).abs() < 1e-9, "{}: body {} has {} and not {}", what, body, has, should);
        }
        count += 1;
        found
    };
    for fill in [Fill::Hex, Fill::Wedges, Fill::Tets, Fill::Pyramids, Fill::Between] {
        for is_second_order in [false, true] {
            if is_second_order && fill == Fill::Pyramids {
                continue;
            }
            // Two bodies in curved cells, straight between the corners
            let draft = Mixture { cells: [3, 2, 2], fill: &|[i, _, _]| Some((fill, (i == 2) as u32)), is_second_order, place: &bent }.draft();
            let found = check(&format!("{:?}, second order {}", fill, is_second_order), &if is_second_order { draft.straightened() } else { draft.clone() });
            assert_eq!(found.parts, 1);
            if is_second_order {
                assert_eq!(reason(&draft.text()), "valid", "{:?} with curved sides", fill);
            }
        }
    }
    let mut shapes: BTreeMap<usize, usize> = BTreeMap::new();
    for round in 0..40 {
        let cells = [1 + random.below(3), 1 + random.below(3), 1 + random.below(3)];
        let choice: Vec<usize> = (0..27).map(|_| random.below(7)).collect();
        let fill = |[i, j, k]: [usize; 3]| match choice[9 * i + 3 * j + k] {
            0 | 1 => Some((Fill::Hex, 0)),
            2 => Some((Fill::Pyramids, 0)),
            3 => Some((Fill::Hex, 1)),
            _ => Some((Fill::Between, 2)),
        };
        let draft = Mixture { cells, fill: &fill, is_second_order: false, place: &bent }.draft();
        draft.bricks.iter().for_each(|brick| *shapes.entry(brick.1.len()).or_default() += 1);
        check(&format!("mixture {}", round), &draft);
        assert_eq!(reason(&draft.renumbered(random).text()), "valid", "mixture {} in another order", round);
    }
    println!("  mixtures by corners of their elements: {:?}", shapes);
    count
}

fn broken_mixtures() -> usize {
    let mut kinds: Vec<(&str, &str, String)> = Vec::new();
    let straight = |at: Vector| at.map(|x| x * SIZE);
    let fill = |[i, _, _]: [usize; 3]| Some((if i == 0 { Fill::Hex } else { Fill::Between }, 0));
    let block = Mixture { cells: [2, 1, 1], fill: &fill, is_second_order: false, place: &straight }.draft();
    let pyramid = block.bricks.iter().position(|brick| brick.1.len() == 5).unwrap();
    let tet = block.bricks.iter().position(|brick| brick.1.len() == 4).unwrap();
    let mut add = |what, reason, damage: &dyn Fn(&mut BrickDraft)| {
        let mut copy = block.clone();
        damage(&mut copy);
        kinds.push((what, reason, copy.text()));
    };
    let top = block.bricks[pyramid].1[4] as usize;
    let unit = SIZE as i64;
    add("a pyramid that is turned over", "inverted-element", &|d| d.bricks[pyramid].1.swap(1, 3));
    add("a pyramid with its top in its base", "inverted-element", &|d| d.nodes[top][0] = unit);
    add("a pyramid with a node twice", "repeated-node", &|d| d.bricks[pyramid].1[1] = d.bricks[pyramid].1[0]);
    add("a missing pyramid", "face-without-facet", &|d| { d.bricks.remove(pyramid); });
    add("a pyramid whose base has its corners in another order", "inverted-element", &|d| d.bricks[pyramid].1.swap(1, 2));
    add("a missing tetrahedron at the surface", "facet-without-face", &|d| { d.bricks.remove(tet); });
    add("tetrahedra on a face with four corners", "face-without-facet", &|d| {
        let (region, nodes) = d.bricks.remove(pyramid);
        d.bricks.push((region, vec![nodes[0], nodes[1], nodes[2], nodes[4]]));
        d.bricks.push((region, vec![nodes[0], nodes[2], nodes[3], nodes[4]]));
    });
    add("the same pyramid twice", "duplicate-element", &|d| { let again = d.bricks[pyramid].clone(); d.bricks.push(again); });
    add("a pyramid of another body", "interface-without-facet", &|d| {
        d.regions.push(1);
        d.measures.push("body 1 1e0 0e0 1e300".to_string());
        d.bricks[pyramid].0 = 1;
    });
    add("a top far out", "inverted-element", &|d| d.nodes[top][0] = 5 * unit);
    let mut wrong = 0;
    for (what, reason_, text) in &kinds {
        let answer = reason(text);
        if answer != *reason_ {
            println!("{}: expected {}, got {}", what, reason_, answer);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0);
    kinds.len()
}

// Parts that are tied

/// A frame that holds all of these tests
fn frame() -> Frame {
    Frame::for_curves([-3.0; 3], [3.0; 3]).unwrap()
}

/// A block between two corners, bent afterwards
fn block(fill: Fill, is_second_order: bool, cells: [usize; 3], low: Vector, high: Vector, place: &dyn Fn(Vector) -> Vector) -> Mesh {
    let at = |at: Vector| place([0, 1, 2].map(|k| low[k] + (high[k] - low[k]) * at[k] / cells[k] as f64)).map(|x| x * SIZE);
    Mixture { cells, fill: &|_| Some((fill, 0)), is_second_order, place: &at }.draft().mesh_in(frame(), 1.0 / SIZE)
}

/// Numbers for the second mesh that the first one doesn't have
const NEXT: u32 = 100;

fn moved(entity: Entity) -> Entity {
    match entity {
        Entity::Body(id) => Entity::Body(id + NEXT),
        Entity::Face(id) => Entity::Face(id + NEXT),
        Entity::Edge(id) => Entity::Edge(id + NEXT),
        Entity::Vertex(id) => Entity::Vertex(id + NEXT),
        Entity::Back(id) => Entity::Back(id + NEXT),
    }
}

fn both(one: &Mesh, other: &Mesh) -> Mesh {
    let mut all = one.clone();
    all.append(other, &moved);
    all
}

/// The faces of a mesh whose facets all have their corners where something holds
fn faces_where(mesh: &Mesh, holds: &dyn Fn(Vector) -> bool) -> Vec<u32> {
    let mut faces: BTreeMap<u32, bool> = BTreeMap::new();
    for facet in &mesh.facets {
        let is_there = facet.corners().iter().all(|&node| holds(mesh.position(node)));
        *faces.entry(facet.face).or_insert(true) &= is_there;
    }
    faces.into_iter().filter(|(_, is_there)| *is_there).map(|(face, _)| face).collect()
}

fn near(x: f64, y: f64) -> bool {
    (x - y).abs() < 1e-6
}

/// A small block on a large one, with the small one's lower face tied. `lift` is how far it is above. Unless its width is a round one, it is a
/// bit off the middle, so that no nodes of both are in one place.
fn stack(fills: [Fill; 2], is_second_order: bool, cells: [[usize; 3]; 2], width: f64, lift: f64, place: &dyn Fn(Vector) -> Vector) -> Mesh {
    let lower = block(fills[0], is_second_order, cells[0], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], &|at| at);
    let off = if width == 0.55 { 0.02 } else { 0.0 };
    let (low, high) = ([-width, off - width, 1.0 + lift], [width - off, width, 2.0 + lift]);
    let upper = block(fills[1], is_second_order, cells[1], low, high, &|at| at);
    let second = faces_where(&lower, &|at| near(at[2], 1.0));
    let first = faces_where(&upper, &|at| near(at[2], 1.0 + lift));
    // The same nodes, bent
    let (lower, upper) = if place([0.5; 3]) == [0.5; 3] { (lower, upper) } else {
        (block(fills[0], is_second_order, cells[0], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], place),
         block(fills[1], is_second_order, cells[1], low, high, place))
    };
    let mut all = both(&lower, &upper);
    let first = first.into_iter().map(|face| face + NEXT).collect();
    all.ties.push(Tie { first, second, tolerance: 1e-3 });
    all.parts = Some(1);
    all
}

fn same(at: Vector) -> Vector {
    at
}

/// Around the axis of y, with z as the radius from there and x as the angle
fn rolled([x, y, z]: Vector) -> Vector {
    let (radius, angle) = (z + 0.5, 0.8 * x);
    [radius * angle.sin(), y, radius * angle.cos()]
}

fn good_ties() -> usize {
    let mut count = 0;
    let firsts = [Fill::Hex, Fill::Wedges, Fill::Tets, Fill::Between];
    for is_second_order in [false, true] {
        for lower in firsts {
            for upper in firsts {
                for (width, cells) in [(1.0, [[2, 2, 1], [3, 3, 1]]), (0.5, [[3, 3, 1], [2, 2, 1]]), (0.5, [[2, 2, 1], [3, 2, 1]])] {
                    let what = format!("{:?} on {:?}, second order {}, {}", upper, lower, is_second_order, width);
                    let found = accepted(&what, &stack([lower, upper], is_second_order, cells, width, 0.0, &same));
                    let joined = found.joined.unwrap();
                    assert!(joined.ties == 1 && joined.widest < 1e-9 && found.parts == 1, "{}: {:?}", what, joined);
                    // A bit above or below, and by as much as nodes may be off
                    for lift in [9e-4, -9e-4] {
                        let widest = accepted(&what, &stack([lower, upper], is_second_order, cells, width, lift, &same)).joined.unwrap().widest;
                        assert!((widest - 9e-4).abs() < 1e-7, "{}: {}", what, widest);
                    }
                    let mut bent = stack([lower, upper], is_second_order, cells, width, 0.0, &rolled);
                    bent.ties[0].tolerance = if is_second_order { 0.02 } else { 0.12 };
                    let widest = accepted(&format!("{}, rolled", what), &bent).joined.unwrap().widest;
                    // Chords of 0.8 / cells radians at a radius of 1.5 are off by 1 - cos of half of that at most, on both sides
                    let off = |cells: usize, width: f64| 1.5 * (1.0 - (0.8 * width / cells as f64).cos());
                    let most = off(cells[0][0], 1.0) + off(cells[1][0], width);
                    assert!(widest <= if is_second_order { 0.1 * most } else { most } + 1e-9, "{}, rolled: {} and at most {}", what, widest, most);
                    count += 4;
                }
            }
        }
    }
    count
}

fn broken_ties() -> usize {
    let mut kinds: Vec<(String, &str, String)> = Vec::new();
    for is_second_order in [false, true] {
        for fills in [[Fill::Hex, Fill::Tets], [Fill::Tets, Fill::Hex], [Fill::Hex, Fill::Hex], [Fill::Tets, Fill::Tets]] {
            let cells = [[3, 3, 1], [2, 2, 1]];
            let good = stack(fills, is_second_order, cells, 0.55, 0.0, &same);
            let mut add = |what: &str, reason, mesh: &Mesh| kinds.push((format!("{}, {:?}, second order {}", what, fills, is_second_order), reason, io::native(mesh)));
            let damaged = |damage: &dyn Fn(&mut Mesh)| {
                let mut copy = good.clone();
                damage(&mut copy);
                copy
            };
            add("a gap", "tie-gap", &stack(fills, is_second_order, cells, 0.55, 2e-3, &same));
            add("a block that is pushed in", "tie-gap", &stack(fills, is_second_order, cells, 0.55, -2e-3, &same));
            add("one that hangs over", "tie-gap", &stack(fills, is_second_order, cells, 1.2, 0.0, &same));
            // Tetrahedra alone are judged by exact signs.
            let apart = if fills == [Fill::Tets; 2] { "boundary-crosses" } else { "facets-not-shown-apart" };
            add("no tie", apart, &damaged(&|mesh| { mesh.ties.clear(); mesh.parts = None; }));
            add("no tolerance", "bad-tie", &damaged(&|mesh| mesh.ties[0].tolerance = 0.0));
            add("too much tolerance", "tie-too-loose", &damaged(&|mesh| mesh.ties[0].tolerance = 0.5));
            add("a side without faces", "bad-tie", &damaged(&|mesh| mesh.ties[0].first.clear()));
            add("a face that isn't there", "bad-tie", &damaged(&|mesh| mesh.ties[0].second.push(77)));
            add("a face on both sides", "bad-tie", &damaged(&|mesh| { let face = mesh.ties[0].first[0]; mesh.ties[0].second.push(face); }));
            add("sides that share nodes", "bad-tie", &damaged(&|mesh| {
                let beside = faces_where(&good, &|at| near(at[0], 0.53) && at[2] > 0.99);
                mesh.ties[0].second.extend(beside);
            }));
            add("two ties for one side", "held-twice", &damaged(&|mesh| { let again = mesh.ties[0].clone(); mesh.ties.push(again); }));
            add("the wrong face", "tie-gap", &damaged(&|mesh| mesh.ties[0].second = faces_where(&good, &|at| near(at[2], 0.0))));
            add("a wrong number of parts", "wrong-parts", &damaged(&|mesh| mesh.parts = Some(2)));
            // A node of the large block in the middle of the small one's face rises into it, where no node of that is near.
            let rise = |by: f64| {
                let mut mesh = stack(fills, is_second_order, [[6, 6, 1], [1, 1, 1]], 0.55, 0.0, &same);
                let node = (0..mesh.nodes().len() as u32).find(|&node| mesh.position(node).iter().zip([0.0, 0.0, 1.0]).all(|(&x, y)| near(x, y))).unwrap();
                let point = mesh.frame.snap([0.0, 0.0, 1.0 + by]).unwrap();
                mesh.set_node(node, point);
                mesh
            };
            if !is_second_order {
                add("a node of the other side within", "overlapping-elements", &rise(0.05));
                assert_eq!(reason(&io::native(&rise(5e-4))), "valid", "a node that is hardly within");
            }
            // The large block's side nodes on a slant through the small one: two walls that cross beside the tie
            let through = {
                let mut mesh = both(&good, &{
                    let one = block(fills[1], is_second_order, [1, 1, 1], [0.4, -0.2, 0.5], [0.9, 0.2, 1.5], &same);
                    let mut renamed = Mesh::new(one.frame);
                    renamed.append(&one, &moved);
                    renamed
                });
                mesh.ties = good.ties.clone();
                mesh.parts = None;
                mesh
            };
            add("a third block that goes through both", "facets-not-shown-apart", &through);
        }
    }
    let mut wrong = 0;
    for (what, reason_, text) in &kinds {
        let answer = reason(text);
        if answer != *reason_ {
            println!("{}: expected {}, got {}", what, reason_, answer);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0);
    kinds.len()
}

// Links, springs and masses

/// A block with a beam or a shell that goes on from its end, held by links to the nodes that are near
fn held(flat: Option<Shape>, line: Option<Shape>, is_second_order: bool, start: f64) -> Mesh {
    let solid = block(Fill::Hex, is_second_order, [2, 3, 3], [-1.0, -0.5, -0.1], [0.0, 0.5, 0.1], &same);
    let mut sheets = Sheets::new([-3.0; 3], [3.0; 3]);
    if let Some(shape) = flat {
        sheets.patch(0, &shell(0.2), shape, [3, 2], 1.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [start + u, v - 0.5, 0.0]);
    }
    if let Some(shape) = line {
        sheets.bar(4, &pipe([0.0, 1.0, 0.0]), shape, 3, 1.0, &|t| [start + t, 0.0, 0.0]);
    }
    let thin = sheets.finish();
    let mut placed = Mesh::new(frame());
    let ends: Vec<u32> = (0..thin.nodes().len() as u32).filter(|&node| near(thin.position(node)[0], start)).collect();
    let thin = in_frame(&thin);
    placed.append(&thin, &|entity| entity);
    let mut all = both(&solid, &placed);
    let count = solid.nodes().len() as u32;
    let end: Vec<u32> = (0..count).filter(|&node| near(solid.position(node)[0], 0.0)).collect();
    let mut reach: Vec<Vec<u32>> = vec![Vec::new(); ends.len()];
    for node in end {
        let [_, y, _] = solid.position(node);
        let far = |k: usize| (thin.position(ends[k])[1] - y).abs();
        let nearest = (0..ends.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap();
        reach[nearest].push(node);
    }
    for (&node, nodes) in ends.iter().zip(reach) {
        all.links.push(Link { hold: Hold::Rigid, node: count + node, reach: Reach::Nodes(nodes) });
    }
    all.parts = Some(1);
    all
}

/// The same mesh in the frame of all these tests
fn in_frame(mesh: &Mesh) -> Mesh {
    let mut other = mesh.clone();
    other.frame = frame();
    for node in 0..mesh.nodes().len() as u32 {
        let point = other.frame.snap(mesh.position(node)).unwrap();
        other.set_node(node, point);
    }
    other
}

/// A block with a node above it that holds its upper face
fn loaded(hold: Hold) -> Mesh {
    let mut mesh = block(Fill::Hex, false, [2, 2, 1], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], &same);
    let faces = faces_where(&mesh, &|at| near(at[2], 1.0));
    let point = mesh.frame.snap([0.2, 0.0, 2.0]).unwrap();
    let node = mesh.add_node(point);
    mesh.corners.push(Corner { vertex: 50, node });
    mesh.groups.push(Group { name: "LOAD".to_string(), members: vec![Entity::Vertex(50)] });
    mesh.links.push(Link { hold, node, reach: Reach::Faces(faces) });
    mesh.masses.push(PointMass { node, mass: 12.5 });
    mesh.springs.push(Spring { node, other: None, stiffness: [0.0, 0.0, 1e3] });
    mesh.parts = Some(1);
    mesh
}

fn good_links() -> usize {
    let mut count = 0;
    let mut check = |what: &str, mesh: &Mesh, links: usize| {
        let found = accepted(what, mesh);
        let joined = found.joined.unwrap();
        assert!(joined.links == links && found.parts == 1, "{}: {:?}, {} parts", what, joined, found.parts);
        count += 1;
        joined
    };
    for (is_second_order, flats, line) in [(false, [Shape::Quad4, Shape::Tri3], Shape::Line2), (true, [Shape::Quad8, Shape::Tri6], Shape::Line3)] {
        // At the solid, in front of it, and a little inside, as on a surface that was cut in flat pieces
        for start in [0.0, 0.05, -0.02] {
            for flat in flats {
                check(&format!("{:?} on a block from {}", flat, start), &held(Some(flat), None, is_second_order, start), if is_second_order { 5 } else { 3 });
            }
            check(&format!("{:?} on a block from {}", line, start), &held(None, Some(line), is_second_order, start), 1);
        }
    }
    for hold in [Hold::Rigid, Hold::Distributing] {
        let joined = check("a node above a block", &loaded(hold), 1);
        assert!((joined.longest - (1.2f64 * 1.2 + 1.0 + 1.0).sqrt()).abs() < 1e-6 && joined.masses == 1 && joined.springs == 1);
    }
    // A beam that starts on a plate, between its nodes
    let post = post(0.0);
    check("a beam on a plate", &post, 1);
    // Two blocks with a spring between them
    let mut apart = both(&block(Fill::Hex, false, [1; 3], [0.0; 3], [1.0; 3], &same), &block(Fill::Hex, false, [1; 3], [0.0, 0.0, 1.5], [1.0, 1.0, 2.5], &same));
    assert_eq!(accepted("two blocks", &apart).parts, 2);
    apart.springs.push(Spring { node: 1, other: Some(9), stiffness: [1.0; 3] });
    check("a spring between blocks", &apart, 0);
    count
}

/// A plate and a column on it, which starts at the middle of an element and holds that one's nodes
fn post(x: f64) -> Mesh {
    let mut sheets = Sheets::new([-3.0; 3], [3.0; 3]);
    sheets.patch(0, &shell(0.02), Shape::Quad4, [3, 3], 4.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [2.0 * u - 1.0, 2.0 * v - 1.0, 0.0]);
    let plate = sheets.finish();
    let mut sheets = Sheets::new([-3.0; 3], [3.0; 3]);
    sheets.bar(0, &pipe([0.0, 1.0, 0.0]), Shape::Line2, 2, 1.0, &|t| [x, 0.0, t]);
    let mut all = both(&plate, &sheets.finish());
    let node = (0..all.nodes().len() as u32).find(|&node| all.position(node) == [x, 0.0, 0.0]).unwrap();
    let nodes = (0..plate.nodes().len() as u32).filter(|&node| { let [a, b, _] = plate.position(node); a.abs() < 0.4 && b.abs() < 0.4 }).collect();
    all.links.push(Link { hold: Hold::Rigid, node, reach: Reach::Nodes(nodes) });
    all.parts = Some(1);
    all
}

fn broken_links() -> usize {
    let mut kinds: Vec<(&str, &str, String)> = Vec::new();
    let mut add = |what, reason, mesh: &Mesh, damage: &dyn Fn(&mut Mesh)| {
        let mut copy = mesh.clone();
        damage(&mut copy);
        kinds.push((what, reason, io::native(&copy)));
    };
    let (beam, wall, load) = (held(None, Some(Shape::Line2), false, 0.0), held(Some(Shape::Quad4), None, false, 0.0), loaded(Hold::Rigid));
    let nodes = |mesh: &Mesh, link: usize| match &mesh.links[link].reach {
        Reach::Nodes(nodes) => nodes.clone(),
        Reach::Faces(_) => Vec::new(),
    };
    let set = |mesh: &mut Mesh, link: usize, nodes: Vec<u32>| mesh.links[link].reach = Reach::Nodes(nodes);
    add("a beam on nothing", "solid-pierced", &beam, &|mesh| { mesh.links.clear(); mesh.parts = None; });
    add("a beam that nothing holds, beside the solid", "wrong-parts", &held(None, Some(Shape::Line2), false, 0.1), &|mesh| mesh.links.clear());
    add("a beam that goes far into the solid", "solid-pierced", &held(None, Some(Shape::Line2), false, -0.5), &|_| {});
    add("a shell that goes far into the solid", "solid-pierced", &held(Some(Shape::Quad4), None, false, -0.5), &|_| {});
    add("a beam that goes through the solid", "solid-pierced", &held(None, Some(Shape::Line2), false, -1.5), &|_| {});
    add("a link to nodes on one line", "loose-link", &beam, &|mesh| {
        let all = nodes(mesh, 0).into_iter().filter(|&node| near(mesh.position(node)[1], 0.5)).collect();
        set(mesh, 0, all);
    });
    add("a link to one node", "loose-link", &wall, &|mesh| { let one = nodes(mesh, 0)[..1].to_vec(); set(mesh, 0, one); });
    add("a link to nothing", "loose-link", &load, &|mesh| set(mesh, 0, vec![]));
    add("a link to a node twice", "bad-link", &beam, &|mesh| { let mut all = nodes(mesh, 0); all.push(all[0]); set(mesh, 0, all); });
    add("a node that holds itself", "bad-link", &beam, &|mesh| { let mut all = nodes(mesh, 0); all.push(mesh.links[0].node); set(mesh, 0, all); });
    add("a face that isn't there", "bad-link", &load, &|mesh| mesh.links[0].reach = Reach::Faces(vec![77]));
    add("two links at one node", "bad-link", &beam, &|mesh| {
        let all = nodes(mesh, 0);
        set(mesh, 0, all[..4].to_vec());
        mesh.links.push(Link { hold: Hold::Rigid, node: mesh.links[0].node, reach: Reach::Nodes(all[4..].to_vec()) });
    });
    add("a node that two links hold", "held-twice", &wall, &|mesh| { let mut all = nodes(mesh, 0); all.push(nodes(mesh, 1)[0]); set(mesh, 0, all); });
    add("a node that holds others and is held", "held-twice", &load, &|mesh| {
        let point = mesh.frame.snap([0.0, 0.0, 2.5]).unwrap();
        let node = mesh.add_node(point);
        let mut all: Vec<u32> = (0..3).collect();
        all.push(mesh.links[0].node);
        mesh.links.push(Link { hold: Hold::Rigid, node, reach: Reach::Nodes(all) });
    });
    add("a free node that holds nothing", "unused-node", &load, &|mesh| mesh.links.clear());
    add("a held node in no element", "unused-node", &load, &|mesh| {
        let point = mesh.frame.snap([0.0, 0.0, 2.5]).unwrap();
        let node = mesh.add_node(point);
        set(mesh, 0, vec![0, 1, 2, node]);
    });
    add("a spring to itself", "bad-spring", &load, &|mesh| mesh.springs[0].other = Some(mesh.springs[0].node));
    add("a spring without stiffness", "bad-spring", &load, &|mesh| mesh.springs[0].stiffness = [0.0; 3]);
    add("a spring that pushes", "bad-spring", &load, &|mesh| mesh.springs[0].stiffness = [-1.0, 0.0, 2.0]);
    add("a mass of 0", "bad-mass", &load, &|mesh| mesh.masses[0].mass = 0.0);
    add("a beam that starts in a node of the solid", "hinge", &beam, &|mesh| {
        // A node of the solid there, instead of the beam's own
        let node = nodes(mesh, 0).into_iter().find(|&node| mesh.position(node)[1..].iter().all(|x| x.abs() < 0.2)).unwrap();
        let own = mesh.links[0].node;
        mesh.links.clear();
        *mesh = replaced(mesh, own, node);
    });
    add("a beam within the solid", "inside-solid", &{
        let solid = block(Fill::Hex, false, [2, 2, 2], [-1.0; 3], [1.0; 3], &same);
        let mut sheets = Sheets::new([-3.0; 3], [3.0; 3]);
        sheets.bar(0, &pipe([0.0, 1.0, 0.0]), Shape::Line2, 2, 0.5, &|t| [0.5 * t, 0.1, 0.1]);
        let mut mesh = both(&solid, &in_frame(&sheets.finish()));
        mesh.parts = Some(2);
        mesh
    }, &|_| {});
    add("a beam on a plate that nothing holds", "surface-crosses", &post(0.0), &|mesh| { mesh.links.clear(); mesh.parts = None; });
    add("a face with one number in a solid and in a sheet", "wrong-entity", &wall, &|mesh| {
        let face = mesh.facets[0].face;
        let solid = held(Some(Shape::Quad4), None, false, 0.0);
        mesh.regions.iter_mut().filter(|region| matches!(region.entity, Entity::Face(_))).for_each(|region| region.entity = Entity::Face(face));
        mesh.joints.iter_mut().for_each(|joint| joint.sides.iter_mut().for_each(|side| side.0 = face));
        mesh.measures = solid.measures.iter().filter(|measure| measure.entity != Entity::Face(NEXT)).copied().collect();
    });
    let mut wrong = 0;
    for (what, reason_, text) in &kinds {
        let answer = reason(text);
        if answer != *reason_ {
            println!("{}: expected {}, got {}", what, reason_, answer);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0);
    kinds.len()
}

/// The mesh with one node in place of another, which it no longer has
fn replaced(mesh: &Mesh, old: u32, by: u32) -> Mesh {
    let to = |node: u32| { let node = if node == old { by } else { node }; if node > old { node - 1 } else { node } };
    let mut made = Mesh::new(mesh.frame);
    (0..mesh.nodes().len()).filter(|&node| node as u32 != old).for_each(|node| { made.add_node(mesh.nodes()[node]); });
    (made.regions, made.sections, made.materials) = (mesh.regions.clone(), mesh.sections.clone(), mesh.materials.clone());
    for block in mesh.blocks() {
        for element in 0..block.len() {
            let nodes: Vec<u32> = block.nodes(element).iter().map(|&node| to(node)).collect();
            made.add_element(block.shape(), &nodes, block.region(element));
        }
    }
    made.facets = mesh.facets.iter().map(|facet| {
        let corners = facet.corners();
        mesh_core::Facet::quadrilateral([0, 1, 2, 3].map(|k| to(corners[k])), facet.face, facet.front, facet.back)
    }).collect();
    made.segments = mesh.segments.iter().map(|segment| mesh_core::Segment { edge: segment.edge, nodes: segment.nodes.map(to) }).collect();
    made.corners = mesh.corners.iter().map(|corner| Corner { vertex: corner.vertex, node: to(corner.node) }).collect();
    (made.joints, made.measures) = (mesh.joints.clone(), mesh.measures.clone());
    made
}

fn main() {
    let mut random = Random(77);
    random_pyramids(&mut random);
    let mixed = mixtures(&mut random);
    let broken = broken_mixtures();
    let tied = good_ties();
    let loose = broken_ties();
    let linked = good_links();
    let unlinked = broken_links();
    let _ = Section::Solid;
    println!("joined: ok, {} mixtures, {} ties and {} links pass, {} + {} + {} broken ones are refused for the right reason", mixed, tied, linked, broken, loose, unlinked);
}
