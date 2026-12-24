//! crates: samples meshcheck mesh_core io
//! The checker on shells, beams and 2D elements: it accepts good ones and names what is wrong with the others.


use mesh_core::{Mesh, Profile, Section, Shape};
use samples::{ThinDraft, angle, plate, portal, shell, table, tee, barrel};

const FLAT: [Shape; 4] = [Shape::Tri3, Shape::Quad4, Shape::Tri6, Shape::Quad8];

fn reason(text: &str) -> &'static str {
    match meshcheck::check(text.as_bytes()) {
        Ok(_) => "valid",
        Err(found) => found.first[0].reason,
    }
}

fn accepted(what: &str, mesh: &Mesh) -> meshcheck::Accepted {
    match meshcheck::check(io::native(mesh).as_bytes()) {
        Ok(accepted) => accepted,
        Err(found) => panic!("{} is refused: {}", what, found.first[0]),
    }
}

fn good_meshes_pass() -> usize {
    let mut count = 0;
    let mut check = |what: &str, mesh: &Mesh, numbers: [usize; 4]| {
        let found = accepted(what, mesh);
        let thin = found.thin.unwrap();
        assert!(found.solid.is_none() && found.elements == mesh.element_count());
        assert_eq!([thin.free_edges, thin.junctions, thin.free_ends, thin.parts], numbers, "{}", what);
        count += 1;
        found
    };
    let plane = [
        Section::PlaneStress { thickness: 0.1 }, Section::PlaneStrain { thickness: 1.0 }, Section::Axisymmetric, shell(0.01),
    ];
    for shape in FLAT {
        for section in &plane {
            let found = check("plate", &plate(shape, section), [4, 0, 0, 1]);
            assert!((found.measures[0].of_mesh - 2.0).abs() < 1e-9);
            let of = found.thin.unwrap().figures.unwrap();
            let is_quad = shape.corners() == 4;
            // Squares, or halves of squares with a longest side of the root of 2 over a height of a half of that
            let angles = if is_quad { [90.0, 90.0, 1.0, 0.0, 1.0] } else { [45.0, 90.0, 3f64.sqrt(), 0.25, 0.5f64.sqrt() / 0.75f64.sqrt()] };
            for (value, should) in [of.smallest_angle, of.largest_angle, of.aspect, of.skew, of.scaled_jacobian].iter().zip(angles) {
                assert!((value.value - should).abs() < 1e-6, "{:?}: {:?} and not {}", shape, value, should);
            }
        }
        let found = check("tube", &barrel(shape, 12), [2, 0, 0, 1]);
        let off = found.measures[0].of_mesh / found.measures[0].of_geometry - 1.0;
        // A polygon of 12 sides has a circumference of 24 sin 15 degrees. Parabolas are off by the fourth power of the angle.
        let should = if shape.is_second_order() { 0.0 } else { 24.0 * 15f64.to_radians().sin() / (2.0 * std::f64::consts::PI) - 1.0 };
        assert!((off - should).abs() < 1e-4, "{:?}: the tube's area is off by {} and not {}", shape, off, should);
        check("tee", &tee(shape), [9, 1, 0, 1]);
        check("angle", &angle(shape), [6, 0, 0, 1]);
    }
    for shape in [Shape::Line2, Shape::Line3] {
        // The two feet, one of which the brace shares
        check("portal", &portal(shape, 1), [0, 0, 1, 1]);
    }
    for (flat, line) in [(Shape::Quad4, Shape::Line2), (Shape::Tri3, Shape::Line2), (Shape::Quad8, Shape::Line3), (Shape::Tri6, Shape::Line3)] {
        check("table", &table(flat, line), [4, 0, 1, 1]);
    }
    // Any order of the elements and any first corner
    for shape in FLAT {
        let mut draft = ThinDraft::of(&tee(shape));
        let corners = shape.corners();
        for (k, (_, nodes)) in draft.blocks[0].1.iter_mut().enumerate() {
            nodes[..corners].rotate_left(k % corners);
            nodes[corners..].rotate_left(if shape.is_second_order() { k % corners } else { 0 });
        }
        draft.blocks[0].1.reverse();
        draft.segments.reverse();
        assert_eq!(reason(&draft.text()), "valid", "{:?} in another order", shape);
        count += 1;
    }
    count
}

fn broken_meshes_are_refused() -> usize {
    let mut kinds: Vec<(&'static str, &'static str, String)> = Vec::new();
    let mut add = |what, reason, text: String| kinds.push((what, reason, text));
    let damaged = |mesh: &Mesh, damage: &dyn Fn(&mut ThinDraft)| {
        let mut draft = ThinDraft::of(mesh);
        damage(&mut draft);
        draft.text()
    };
    let one = plate(Shape::Quad4, &shell(0.01));
    let fine = plate(Shape::Quad8, &shell(0.01));
    let (tee, bent, portal_, arch, table) = (tee(Shape::Quad4), angle(Shape::Tri3), portal(Shape::Line2, 1), portal(Shape::Line3, 1), table(Shape::Quad4, Shape::Line2));
    let plane = plate(Shape::Quad4, &Section::PlaneStress { thickness: 0.1 });
    let around = plate(Shape::Tri3, &Section::Axisymmetric);
    let node = |mesh: &Mesh, at: [f64; 3]| ThinDraft::of(mesh).node_at(at, mesh);
    let step = |mesh: &Mesh, size: f64| (size / mesh.frame.step()) as i64;

    // Tags
    add("a shell without thickness", "bad-section", damaged(&one, &|d| d.sections[0] = "shell 0e0 0e0".to_string()));
    add("a pipe that is all wall", "bad-section", damaged(&portal_, &|d| d.sections[0] = d.sections[0].replace("5e-3", "5e-2")));
    add("a beam without a direction", "bad-section", damaged(&portal_, &|d| d.sections[0] = d.sections[0].replace("beam 0e0 1e0 0e0", "beam 0e0 0e0 0e0")));
    add("a profile that isn't known", "bad-section", damaged(&portal_, &|d| d.sections[0] = d.sections[0].replace("pipe", "rail")));
    add("a shell with a beam's section", "wrong-section", damaged(&table, &|d| d.regions[0] = "0 face 0 0 1".to_string()));
    add("a beam with a shell's section", "wrong-section", damaged(&table, &|d| d.regions[1] = "0 edge 0 0 0".to_string()));
    add("a shell on an edge", "wrong-entity", damaged(&one, &|d| d.regions[0] = "0 edge 0 0 0".to_string()));
    add("a shell and a plane together", "wrong-section", damaged(&tee, &|d| d.sections[1] = "plane-stress 1e-2".to_string()));
    add("quadrilaterals with tetrahedra", "not-supported", damaged(&one, &|d| d.blocks.push(("tet4".to_string(), vec![(0, vec![0, 1, 2, 3])]))));
    add("elements of both orders", "not-supported", damaged(&one, &|d| d.blocks.push(("tri6".to_string(), vec![]))));
    add("one shape twice", "bad-structure", damaged(&one, &|d| d.blocks.push(("quad4".to_string(), vec![]))));
    add("a facet", "facet-without-face", damaged(&one, &|_| {}).replacen("facets 0", "facets 1\n0 0 - 3 0 1 2", 1));

    // Elements by themselves
    add("a node twice in an element", "repeated-node", damaged(&one, &|d| d.blocks[0].1[2].1[1] = d.blocks[0].1[2].1[0]));
    add("a triangle on a line", "flat-element", damaged(&bent, &|d| {
        let nodes = d.blocks[0].1[0].1.clone();
        let [p, q] = [nodes[0], nodes[1]].map(|node| d.nodes[node as usize]);
        d.nodes[nodes[2] as usize] = [0, 1, 2].map(|k| 2 * q[k] - p[k]);
    }));
    let middle = node(&one, [1.0, 0.5, 0.0]) as usize;
    add("a node beyond the opposite corner", "folded-element", damaged(&one, &|d| d.nodes[middle] = [0, 1, 2].map(|k| d.nodes[middle][k] - [step(&one, 0.7), step(&one, 0.7), 0][k])));
    add("a concave quadrilateral", "folded-element", damaged(&one, &|d| {
        d.nodes[middle] = [0, 1, 2].map(|k| d.nodes[middle][k] - [step(&one, 0.3), step(&one, 0.3), 0][k])
    }));
    add("a corner that is straight", "folded-element", damaged(&one, &|d| {
        d.nodes[middle] = [0, 1, 2].map(|k| d.nodes[middle][k] - [step(&one, 0.25), step(&one, 0.25), 0][k])
    }));
    add("corners in the wrong order", "flat-element", damaged(&one, &|d| d.blocks[0].1[0].1.swap(1, 2)));
    let within = node(&fine, [1.0, 0.25, 0.0]) as usize;
    add("a middle node beyond a corner", "folded-element", damaged(&fine, &|d| d.nodes[within][1] = d.nodes[within][1] * 5 / 2));
    add("a middle node at the quarter", "folded-element", damaged(&fine, &|d| d.nodes[within][1] -= step(&fine, 0.13)));
    add("a line that turns back", "folded-element", damaged(&arch, &|d| {
        let nodes = d.blocks[0].1[0].1.clone();
        let [p, q] = [nodes[0], nodes[1]].map(|node| d.nodes[node as usize]);
        d.nodes[nodes[2] as usize] = [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) / 5);
    }));

    // Nodes
    add("a node in no element", "unused-node", damaged(&one, &|d| d.nodes.push([5, 6, 7])));
    add("a crack between elements", "coincident-nodes", damaged(&one, &|d| {
        d.nodes.push(d.nodes[middle]);
        let last = d.nodes.len() as u32 - 1;
        *d.blocks[0].1.iter_mut().flat_map(|element| element.1.iter_mut()).find(|node| **node == middle as u32).unwrap() = last;
    }));
    add("a middle node of its own", "middles-disagree", damaged(&fine, &|d| {
        let at = d.nodes[within];
        d.nodes.push([at[0] + 10, at[1], at[2]]);
        let last = d.nodes.len() as u32 - 1;
        *d.blocks[0].1.iter_mut().flat_map(|element| element.1.iter_mut()).find(|node| **node == within as u32).unwrap() = last;
    }));

    // Sides
    add("a missing element at the border", "free-side", damaged(&one, &|d| { d.blocks[0].1.remove(2); }));
    let large = {
        let mut sheets = samples::Sheets::new([0.0; 3], [1.0; 3]);
        sheets.patch(0, &shell(0.01), Shape::Quad4, [5, 5], 1.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [u, v, 0.0]);
        sheets.finish()
    };
    add("a missing element inside", "free-side", damaged(&large, &|d| { d.blocks[0].1.remove(12); }));
    add("an element turned over", "normals-disagree", damaged(&large, &|d| d.blocks[0].1[12].1.reverse()));
    add("an element twice", "crowded-side", damaged(&large, &|d| { let again = d.blocks[0].1[12].clone(); d.blocks[0].1.push(again); }));
    add("three elements at a side", "crowded-side", damaged(&large, &|d| {
        let nodes = d.blocks[0].1[12].1.clone();
        let mut above = [nodes[1], nodes[0]].map(|node| d.nodes[node as usize]);
        above.iter_mut().for_each(|node| node[2] += 1 << 30);
        d.nodes.extend(above);
        let last = d.nodes.len() as u32;
        d.blocks[0].1.push((0, vec![nodes[0], nodes[1], last - 2, last - 1]));
    }));
    add("a junction without segments", "missing-edge", damaged(&tee, &|d| d.segments.retain(|segment| segment.0 != 6)));
    add("a junction that nobody knows", "edge-without-joint", damaged(&tee, &|d| d.joints.retain(|joint| joint.0 != 6)));
    add("two faces on no edge", "side-without-segment", damaged(&bent, &|d| {
        d.segments.retain(|segment| segment.0 != 1);
        d.joints.retain(|joint| joint.0 != 1);
        d.points.clear();
    }));
    add("a face that should be there", "joint-differs", damaged(&tee, &|d| d.joints[0].1.push((1, false))));
    add("a face that stands apart", "joint-differs", damaged(&tee, &|d| {
        // The upright plate gets its own nodes at the foot, a little higher.
        let foot: Vec<u32> = d.segments.iter().filter(|segment| segment.0 == 6).flat_map(|segment| segment.1).collect();
        let mut copies = std::collections::BTreeMap::new();
        for (_, nodes) in d.blocks[0].1.iter_mut().filter(|element| element.0 == 1) {
            for node in nodes.iter_mut().filter(|node| foot.contains(node)) {
                *node = *copies.entry(*node).or_insert_with(|| {
                    let [x, y, z] = d.nodes[*node as usize];
                    d.nodes.push([x, y, z + 1000]);
                    d.nodes.len() as u32 - 1
                });
            }
        }
    }));
    add("a joint in the wrong direction", "joint-differs", damaged(&tee, &|d| d.joints[0].1[0].1 = false));
    let turned = {
        let mut sheets = samples::Sheets::new([0.0; 3], [1.0; 3]);
        let part = |k: u32| Some((k, true));
        sheets.patch(0, &shell(0.02), Shape::Quad4, [2, 2], 1.0, [part(0), part(1), part(2), part(3)], &|[u, v]| [u, v, 0.0]);
        sheets.patch(1, &shell(0.02), Shape::Quad4, [2, 2], 1.0, [part(1), part(4), part(5), part(6)], &|[u, v]| [1.0, u, v]);
        sheets.finish()
    };
    add("two faces that look different ways", "normals-disagree", io::native(&turned));
    add("a segment through a face", "segment-without-element", damaged(&large, &|d| {
        let nodes = &d.blocks[0].1[12].1;
        d.segments.push((9, [nodes[0], nodes[2]]));
        d.joints.push((9, vec![]));
    }));
    add("a segment twice", "duplicate-segment", damaged(&large, &|d| d.segments.push(d.segments[0])));
    let folded = {
        let mut sheets = samples::Sheets::new([-1.0; 3], [1.0; 3]);
        sheets.allowance = 0.5;
        let place = |[u, v]: [f64; 2]| if u <= 0.5 { [2.0 * u, v, 0.0] } else { [2.0 - 2.0 * u, v, 0.2 * (u - 0.5)] };
        sheets.patch(0, &shell(0.01), Shape::Quad4, [2, 2], 2.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &place);
        sheets.finish()
    };
    add("a face with a sharp fold", "folded-surface", io::native(&folded));

    let square = {
        let mut sheets = samples::Sheets::new([0.0; 3], [1.0; 3]);
        let place = |[u, v]: [f64; 2]| if u <= 0.5 { [u, u, v] } else { [u, 1.0 - u, v] };
        sheets.patch(0, &shell(0.01), Shape::Quad4, [2, 2], 2f64.sqrt(), [0, 1, 2, 3].map(|edge| Some((edge, true))), &place);
        sheets.finish()
    };
    add("a face with a right angle", "folded-surface", io::native(&square));

    // Edges and vertices
    add("a point lost", "end-without-point", damaged(&one, &|d| { d.points.remove(0); }));
    add("a point beside the mesh", "point-without-element", damaged(&fine, &|d| d.points[0].1 = within as u32));
    add("an edge in two pieces", "broken-edge", damaged(&one, &|d| {
        d.segments.iter_mut().filter(|segment| segment.0 == 2).for_each(|segment| segment.0 = 0);
        d.joints.retain(|joint| joint.0 != 2);
    }));

    // What meets by accident
    let through = |height: f64| {
        let mut sheets = samples::Sheets::new([0.0, 0.0, -1.0], [2.0, 1.0, 1.0]);
        sheets.patch(0, &shell(0.02), Shape::Quad4, [3, 3], 2.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [2.0 * u, v, 0.0]);
        sheets.patch(1, &shell(0.02), Shape::Quad4, [2, 2], 0.5 * 0.2501f64.sqrt(), [4, 5, 6, 7].map(|edge| Some((edge, true))), &move |[u, v]| [0.9 + 0.01 * v, 0.2 + 0.5 * u, height + 0.5 * v]);
        sheets.finish()
    };
    add("a plate through a plate", "surface-crosses", io::native(&through(-0.2)));
    add("a plate that touches a plate", "surface-crosses", io::native(&through(0.0)));
    assert_eq!(accepted("a plate above a plate", &through(0.1)).thin.unwrap().parts, 2);
    let bars = |b: [[f64; 3]; 2], with_plate: bool| {
        let mut sheets = samples::Sheets::new([-1.0; 3], [2.0; 3]);
        let line = |[p, q]: [[f64; 3]; 2]| move |t: f64| [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t);
        let section = Section::Truss { area: 1e-3 };
        if with_plate {
            sheets.patch(0, &shell(0.02), Shape::Quad4, [2, 2], 1.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [u, v, 0.0]);
        } else {
            sheets.bar(8, &section, Shape::Line2, 1, 1.0, &line([[0.0, 0.5, 0.0], [1.0, 0.5, 0.0]]));
        }
        let length = (0..3).map(|k| (b[1][k] - b[0][k]).powi(2)).sum::<f64>().sqrt();
        sheets.bar(9, &section, Shape::Line2, 1, length, &line(b));
        sheets.finish()
    };
    add("bars that cross", "surface-crosses", io::native(&bars([[0.5, 0.0, 0.0], [0.5, 1.0, 0.0]], false)));
    add("a bar that ends on another", "surface-crosses", io::native(&bars([[0.5, 0.5, 0.0], [0.5, 1.0, 0.5]], false)));
    add("bars on one line", "surface-crosses", io::native(&bars([[0.5, 0.5, 0.0], [1.5, 0.5, 0.0]], false)));
    add("a bar back along another", "surface-crosses", io::native(&bars([[1.0, 0.5, 0.0], [0.25, 0.5, 0.0]], false)));
    add("a bar through a plate", "surface-crosses", io::native(&bars([[0.3, 0.3, -0.5], [0.4, 0.4, 0.5]], true)));
    add("a bar from a node into the plate", "surface-crosses", io::native(&bars([[0.5, 0.5, 0.0], [0.9, 0.7, 0.0]], true)));
    for (what, bar, with_plate) in [
        ("a bar above another", [[0.5, 0.0, 0.1], [0.5, 1.0, 0.1]], false),
        ("a bar that goes on", [[1.0, 0.5, 0.0], [1.5, 0.5, 0.0]], false),
        ("a bar beside another", [[1.0, 0.5, 0.0], [0.0, 1.0, 0.0]], false),
        ("a bar that stands on the plate", [[0.5, 0.5, 0.0], [0.9, 0.7, 0.5]], true),
        ("a bar that leaves the plate in its plane", [[1.0, 1.0, 0.0], [1.5, 1.2, 0.0]], true),
    ] {
        accepted(what, &bars(bar, with_plate));
    }

    // Beams
    add("a beam with a gap", "segment-without-element", damaged(&portal_, &|d| { d.blocks[0].1.remove(1); }));
    add("a stiffener with a gap", "beam-gap", damaged(&table, &|d| {
        let lines = d.blocks.iter_mut().find(|block| block.0 == "line2").unwrap();
        lines.1.remove(1);
    }));
    add("a beam that runs back", "beam-reversed", damaged(&portal_, &|d| d.blocks[0].1[1].1.swap(0, 1)));
    add("a beam twice", "duplicate-element", damaged(&portal_, &|d| { let again = d.blocks[0].1[1].clone(); d.blocks[0].1.push(again); }));
    add("a beam on another edge", "beam-without-segment", damaged(&portal_, &|d| d.blocks[0].1[0].0 = 1));
    add("a first axis along the beam", "bad-direction", damaged(&portal_, &|d| d.sections[0] = d.sections[0].replace("beam 0e0 1e0 0e0", "beam 1e-2 0e0 1e0")));
    add("a first axis along the end of an arch", "bad-direction", damaged(&arch, &|d| {
        d.sections.push(d.sections[0].replace("beam 0e0 1e0 0e0", "beam 0e0 0e0 1e0"));
        let last = d.sections.len() - 1;
        d.regions[3] = format!("0 edge 3 0 {}", last);
    }));

    // From along z to along x, and back
    for (what, is_back) in [("a first axis along the start", false), ("a first axis along the end", true)] {
        let mut sheets = samples::Sheets::new([0.0; 3], [2.0; 3]);
        sheets.allowance = 0.01;
        let turn = move |t: f64| std::f64::consts::PI / 2.0 * if is_back { 1.0 - t } else { t };
        sheets.bar(0, &samples::pipe([0.0, 0.0, 1.0]), Shape::Line3, 6, std::f64::consts::PI / 2.0, &move |t| [1.0 - turn(t).cos(), 0.0, turn(t).sin()]);
        add(what, "bad-direction", io::native(&sheets.finish()));
    }
    let mut fork = samples::Sheets::new([0.0; 3], [2.0; 3]);
    for (edge, y) in [(0, 0.0f64), (1, 0.1f64)] {
        fork.bar(edge, &samples::pipe([0.0, 0.0, 1.0]), Shape::Line3, 1, (1.0f64 + y * y).sqrt(), &move |t| [t, y * t, 0.0]);
    }
    add("two beams with one middle node", "middle-shared", damaged(&fork.finish(), &|d| {
        let shared = d.blocks[0].1[0].1[2];
        assert_eq!(d.blocks[0].1[1].1[2] as usize, d.nodes.len() - 1);
        d.blocks[0].1[1].1[2] = shared;
        d.nodes.pop();
    }));

    // 2D
    add("a node out of the plane", "off-plane", damaged(&plane, &|d| d.nodes[middle][2] += 1));
    add("a plane mesh seen from behind", "inverted-element", damaged(&plane, &|d| d.nodes.iter_mut().for_each(|node| node[1] = -node[1])));
    add("a corner a step beside a side", "flat-element", damaged(&plane, &|d| {
        let [x, y, z] = d.nodes[middle];
        let left = d.nodes.iter().filter(|node| node[1] == y && node[0] < x).map(|node| node[0]).max().unwrap();
        d.nodes[middle] = [left + 1, y, z];
    }));
    add("a node behind the axis", "behind-axis", damaged(&around, &|d| {
        let left = d.nodes.iter().map(|node| node[0]).min().unwrap();
        d.nodes.iter_mut().filter(|node| node[0] == left).for_each(|node| node[0] -= 1000);
    }));

    // Measures
    add("too small an area", "wrong-area", damaged(&one, &|d| d.measures[0] = "face 0 2.1e0 0e0 1e-3".to_string()));
    add("too long a beam", "wrong-length", damaged(&portal_, &|d| d.measures[0] = "edge 0 9e-1 0e0 1e-3".to_string()));
    add("a beam without a length", "missing-measure", damaged(&portal_, &|d| { d.measures.remove(0); }));
    add("a face without elements", "missing-entity", damaged(&one, &|d| d.measures.push("face 1 1e0 0e0 1e0".to_string())));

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

/// The stiffness of profiles, against formulas for thin walls and by hand
fn profiles_have_the_right_size() {
    let near = |a: [f64; 3], b: [f64; 3]| assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-9 * b[0].max(b[k])), "{:?} and not {:?}", a, b);
    near(Profile::Rectangle { width: 2.0, height: 3.0 }.stiffness(), [6.0, 4.5, 2.0]);
    near(Profile::Box { width: 4.0, height: 6.0, wall: 1.0 }.stiffness(), [16.0, 72.0 - 128.0 / 12.0, 32.0 - 32.0 / 12.0]);
    // Two flanges of 4 by 1 at a distance of 2.5 from the middle, and a web of 1 by 4
    let i = Profile::I { height: 6.0, widths: [4.0; 2], flanges: [1.0; 2], web: 1.0 };
    near(i.stiffness(), [12.0, 2.0 * (4.0 / 12.0 + 4.0 * 6.25) + 64.0 / 12.0, 2.0 * 64.0 / 12.0 + 4.0 / 12.0]);
    assert_eq!(i.middle(), [0.0, 3.0]);
    // The same outline by its middle line. Its ends and corners differ a little from the true angle, as in Abaqus.
    let angle = Profile::Path { points: vec![[4.0, 0.0], [0.0, 0.0], [0.0, 4.0]], walls: vec![1.0; 2] };
    assert_eq!(angle.middle(), [1.0, 1.0]);
    let each = 64.0 / 12.0 + 4.0 / 12.0 + 4.0 * 2.0;
    near(angle.stiffness(), [8.0, each, each]);
    let slanted = Profile::Path { points: vec![[0.0, 0.0], [3.0, 4.0]], walls: vec![0.6] };
    let [area, one, two] = slanted.stiffness();
    // A turned strip has the same sum of both.
    assert!((area - 3.0).abs() < 1e-12 && (one + two - (3.0 * 25.0 + 3.0 * 0.36) / 12.0).abs() < 1e-12 && one > two);
}

fn main() {
    let good = good_meshes_pass();
    let kinds = broken_meshes_are_refused();
    profiles_have_the_right_size();
    println!("thin: ok, {} good meshes pass, {} kinds of broken ones are refused for the right reason", good, kinds);
}
