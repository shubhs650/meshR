//! crates: exact mesh_core samples io meshcheck
//! Valid meshes pass, wherever they are and however they are numbered. Each kind of broken mesh is refused for the right
//! reason.

use std::collections::{BTreeMap, BTreeSet};

use mesh_core::Mesh;
use meshcheck::check;
use samples::{Draft, Random};

fn reason(text: &str) -> String {
    match check(text.as_bytes()) {
        Ok(_) => "valid".to_string(),
        Err(refusals) => {
            assert!(refusals.count >= refusals.first.len() && !refusals.first.is_empty());
            refusals.first[0].reason.to_string()
        }
    }
}

fn good() -> Vec<(&'static str, Mesh)> {
    vec![
        ("one cube", samples::block(1, [1.0; 3])),
        ("block", samples::block(4, [1.0, 2.0, 300.0])),
        ("hollow block", samples::hollow_block(2)),
        ("cylinder", samples::cylinder(4)),
        ("ball", samples::ball(4)),
        ("hollow ball", samples::hollow_ball(3, 0.8, 2)),
        ("thin tube", samples::tube([48, 1, 6], 0.99, 3.0)),
        ("ring", samples::ring(3)),
        ("two blocks", samples::two_blocks(2)),
    ]
}

fn good_meshes_pass(random: &mut Random) -> usize {
    let mut count = 0;
    for (name, mesh) in good() {
        let text = io::native(&mesh);
        assert_eq!(text, io::native(&mesh));
        let accepted = check(text.as_bytes()).unwrap_or_else(|found| panic!("{}: {}", name, found.first[0]));
        assert_eq!(accepted.elements, mesh.element_count());
        assert_eq!(accepted.solid.unwrap().pieces, if name.starts_with("hollow") { 2 } else { 1 });
        let volume: f64 = accepted.measures.iter().filter(|m| m.kind.name() == "body").map(|m| m.of_mesh).sum();
        assert!((volume - samples::volume(&mesh)).abs() < 1e-9 * volume, "{}: volume {}", name, volume);
        let quality = accepted.solid.unwrap().quality;
        assert!(0.0 < quality.smallest_angle.value && quality.largest_angle.value < 180.0);
        let ratio = quality.radius_ratio.unwrap().value;
        assert!(0.0 < ratio && ratio <= 1.0);
        assert!(0.0 < quality.scaled_jacobian.value && quality.scaled_jacobian.value <= 1.0);
        assert!(quality.aspect.value >= 1.0);
        count += 1;

        // The draft says the same, and so do its images.
        let draft = Draft::of(&mesh);
        assert_eq!(reason(&draft.text()), "valid", "{}", name);
        for _ in 0..3 {
            assert_eq!(reason(&draft.renumbered(random).text()), "valid", "{} renumbered", name);
            count += 1;
        }
        let mut finer = draft.clone();
        let step = mesh.frame.step();
        finer.frame = format!("7e3 -4e6 1e0 {:e}", step);
        assert_eq!(reason(&finer.text()), "valid", "{} moved", name);
        count += 1;
        // Turned about each axis and halved, on the grid
        for axis in 0..3 {
            let mut turned = draft.clone();
            turned.measures.clear();
            for node in turned.nodes.iter_mut() {
                let [u, v] = [(axis + 1) % 3, (axis + 2) % 3];
                // By an angle whose sine is 3/5, and then smaller, so that all still fits
                let (a, b) = (node[u], node[v]);
                node[u] = (4 * a - 3 * b) / 8;
                node[v] = (3 * a + 4 * b) / 8;
                node[axis] = 5 * node[axis] / 8;
            }
            turned.measures = draft.measures.iter().map(|m| {
                let words: Vec<&str> = m.split(' ').collect();
                format!("{} {} {} 0e0 1e300", words[0], words[1], words[2])
            }).collect();
            assert_eq!(reason(&turned.text()), "valid", "{} turned", name);
            count += 1;
        }
    }
    count
}

/// Two copies of a mesh in one file, as bodies 0 and 1, the second one moved
fn twice(draft: &Draft, moved: &dyn Fn([i64; 3]) -> [i64; 3]) -> Draft {
    let mut both = draft.clone();
    let count = draft.nodes.len() as u32;
    both.nodes.extend(draft.nodes.iter().map(|&node| moved(node)));
    both.regions = vec![0, 1];
    both.tets.extend(draft.tets.iter().map(|&(_, tet)| (1, tet.map(|node| node + count))));
    both.close();
    both
}

/// A square bar of `n` cells, bent by `place`
fn bar(n: usize, place: &dyn Fn([i64; 3]) -> [i64; 3]) -> Draft {
    let mut nodes = Vec::new();
    for i in 0..=n as i64 {
        for j in 0..2 {
            for k in 0..2 {
                nodes.push(place([i, j, k]));
            }
        }
    }
    let mut tets = Vec::new();
    for i in 0..n as u32 {
        for [a, b] in [[1, 2], [2, 4], [4, 1]] {
            // From corner 0 of the cell over an edge and a face to corner 7. Corner 4 is one along the bar. The bar turns
            // counterclockwise with corner 2 on the outside, which mirrors the cell.
            for (first, last, is_mirrored) in [(a, b, false), (b, a, true)] {
                let place = |corner: u32| 4 * i + corner;
                let tet = [place(0), place(first), place(first + last), place(7)];
                tets.push((0, if is_mirrored { [tet[1], tet[0], tet[2], tet[3]] } else { tet }));
            }
        }
    }
    let mut draft = Draft::plain(nodes, tets, 1);
    draft.close();
    draft
}

fn broken_meshes_are_refused() -> usize {
    let mut block = Draft::of(&samples::block(2, [1.0, 1.0, 1.0]));
    // Corners at 0 instead of the middle, which makes the damage easier to state
    let low = *block.nodes.iter().flatten().min().unwrap();
    for c in block.nodes.iter_mut().flatten() {
        *c -= low;
    }
    let half = -low;
    let middle = block.nodes.iter().position(|node| *node == [half; 3]).unwrap();
    let two = Draft::of(&samples::two_blocks(2));
    let hollow = Draft::of(&samples::hollow_block(1));
    let mut kinds: Vec<(&'static str, &'static str, String)> = Vec::new();
    let mut add = |what, reason, text: String| kinds.push((what, reason, text));
    let damaged = |draft: &Draft, damage: &dyn Fn(&mut Draft)| {
        let mut copy = draft.clone();
        damage(&mut copy);
        copy.text()
    };
    let text = block.text();
    let line = |start: &str| text.lines().find(|line| line.starts_with(start)).unwrap().to_string();

    // The file
    add("another kind of file", "bad-header", text.replacen("meshr-mesh", "solid", 1));
    add("an empty file", "bad-header", String::new());
    add("a later version", "bad-header", text.replacen("meshr-mesh 5", "meshr-mesh 6", 1));
    add("a count beyond the file", "truncated", text.replacen(&line("nodes"), "nodes 4000000000", 1));
    add("a count that is too high", "bad-number", text.replacen(&line("nodes"), "nodes 28", 1));
    add("a count that is too low", "bad-structure", text.replacen(&line("nodes"), "nodes 26", 1));
    add("a coordinate that is no integer", "bad-number", text.replacen("\n0 0 0\n", "\n0 0.5 0\n", 1));
    add("a node outside the grid", "node-off-grid", damaged(&block, &|d| d.nodes[0][1] = (1 << 40) + 1));
    add("a step that is no power of two", "bad-frame", damaged(&block, &|d| d.frame = "0e0 0e0 0e0 3e-1".to_string()));
    add("a step that isn't finite", "bad-number", damaged(&block, &|d| d.frame = "0e0 0e0 0e0 inf".to_string()));
    add("a node that isn't there", "no-such-node", damaged(&block, &|d| d.tets[5].1[2] = 27));
    add("a region that isn't there", "no-such-region", damaged(&block, &|d| d.tets[5].0 = 1));
    add("a material that isn't there", "no-such-material", text.replacen("0 body 0 0 0", "0 body 0 1 0", 1));
    add("a material without a name", "bad-material", text.replacen("STEEL", "", 1));
    add("a region on a face", "wrong-entity", text.replacen("0 body 0 0 0", "0 face 0 0 0", 1));
    add("a section that isn't there", "no-such-section", text.replacen("0 body 0 0 0", "0 body 0 0 1", 1));
    for (what, member) in [("body", "body 1"), ("the back of a facet", "back 0"), ("face", "face 77"), ("edge", "edge 12"), ("vertex", "vertex 8")] {
        add(what, "no-such-entity", text.replacen("groups 0", &format!("groups 1\nload\n1 {}", member), 1));
    }
    add("two groups with one name", "bad-group", text.replacen("groups 0", "groups 2\nload\n1 face 1\nload\n1 face 2", 1));
    add("a group without a name", "bad-group", text.replacen("groups 0", "groups 1\n\n1 face 1", 1));
    add("more after the end", "trailing-data", format!("{}end\n", text));
    add("a shape that nobody knows", "bad-structure", text.replacen("tet4", "tet5", 1));
    add("two kinds of elements", "not-supported", text.replacen("facets", "elements tet10 0\nfacets", 1));
    add("a shell section", "wrong-section", text.replacen("\nsolid", "\nshell 1e0 0e0", 1));
    add("no elements", "no-elements", damaged(&block, &|d| d.tets.clear()));

    // Elements and nodes
    add("an element with a node twice", "repeated-node", damaged(&block, &|d| d.tets[7].1[1] = d.tets[7].1[0]));
    add("an element turned inside out", "inverted-element", damaged(&block, &|d| d.tets[7].1.swap(0, 1)));
    add("a mirrored mesh", "inverted-element", damaged(&block, &|d| for node in d.nodes.iter_mut() { node[0] = -node[0] }));
    // The middle node moves within a layer of nodes until some elements are flat, and then further.
    add("a flat element", "flat-element", damaged(&block, &|d| d.nodes[middle] = [0, half, half]));
    // It has a volume, which is all that the exact signs ask for.
    add("an element a step high", "flat-element", damaged(&block, &|d| d.nodes[middle] = [1, half, half]));
    add("a node pulled through a face", "inverted-element", damaged(&block, &|d| d.nodes[middle] = [-half / 2, half, half]));
    add("a node in no element", "unused-node", damaged(&block, &|d| d.nodes.push([5, 6, 7])));
    // Element 0 gets its own copy of a node, which opens a crack of no width.
    add("two nodes in one place", "coincident-nodes", damaged(&block, &|d| {
        d.nodes.push(d.nodes[d.tets[0].1[0] as usize]);
        d.tets[0].1[0] = d.nodes.len() as u32 - 1;
        d.close();
    }));

    // Faces
    add("an element twice", "duplicate-element", damaged(&block, &|d| d.tets.push(d.tets[3])));
    add("a missing element", "face-without-facet", damaged(&block, &|d| { d.tets.remove(3); }));
    add("a missing facet", "face-without-facet", damaged(&block, &|d| { d.facets.remove(3); }));
    add("a facet twice", "duplicate-facet", damaged(&block, &|d| d.facets.push(d.facets[3])));
    add("a facet that no element has", "facet-without-face", damaged(&block, &|d| {
        let corners = [0, d.nodes.len() as u32 - 1, middle as u32];
        d.facets.push((0, None, Some(0), corners));
    }));
    add("a facet turned around", "facet-reversed", damaged(&block, &|d| d.facets[3].3.swap(0, 1)));
    add("a facet with its sides swapped", "facet-reversed", damaged(&two, &|d| {
        let facet = d.facets.iter_mut().find(|facet| facet.1.is_some()).unwrap();
        *facet = (facet.0, facet.2, facet.1, facet.3);
    }));
    add("a facet of another body", "facet-wrong-body", damaged(&two, &|d| {
        d.facets.iter_mut().find(|facet| facet.1.is_none() && facet.2 == Some(0)).unwrap().2 = Some(1);
    }));
    add("an interface without facets", "interface-without-facet", damaged(&two, &|d| {
        d.facets.retain(|facet| facet.1.is_none());
    }));
    add("a cavity full of elements", "facet-inside", damaged(&hollow, &|d| {
        // The solid block of the same cells has the elements that the hollow one leaves out.
        let full = Draft::of(&samples::block(3, [3.0; 3]));
        let place = |of: &Draft, node: u32| of.nodes[node as usize];
        let known: BTreeMap<[i64; 3], u32> = d.nodes.iter().enumerate().map(|(k, &at)| (at, k as u32)).collect();
        let mut has: BTreeSet<[u32; 4]> = d.tets.iter().map(|(_, tet)| *tet).collect();
        for (_, tet) in &full.tets {
            let tet = tet.map(|node| known[&place(&full, node)]);
            if has.insert(tet) {
                d.tets.push((0, tet));
            }
        }
        assert_eq!(d.tets.len(), full.tets.len());
    }));
    // An element whose fourth node goes to another place on the same side of a face that two others share already
    add("three elements at one face", "crowded-face", damaged(&block, &|d| {
        let (face, owners) = d.faces().into_iter().find(|(_, owners)| owners.len() == 2).unwrap();
        let tet = d.tets[owners[0].0].1;
        let top = tet.iter().position(|node| !face.contains(node)).unwrap();
        d.nodes.push([0, 1, 2].map(|k| {
            let corners: i64 = tet.iter().map(|&node| d.nodes[node as usize][k]).sum();
            corners / 4
        }));
        let mut another = tet;
        another[top] = d.nodes.len() as u32 - 1;
        d.tets.push((0, another));
    }));
    add("two elements on one side of a face", "overlapping-elements", damaged(&block, &|d| {
        let (face, owners) = d.faces().into_iter().find(|(_, owners)| owners.len() == 1).unwrap();
        let tet = d.tets[owners[0].0].1;
        let top = tet.iter().position(|node| !face.contains(node)).unwrap();
        d.nodes.push([0, 1, 2].map(|k| tet.iter().map(|&node| d.nodes[node as usize][k]).sum::<i64>() / 4));
        let mut another = tet;
        another[top] = d.nodes.len() as u32 - 1;
        d.tets.push((0, another));
    }));
    // One element is split at the middle of the cell's diagonal, and the five others around it aren't.
    let split = |d: &mut Draft| {
        let tet = d.tets[0].1;
        let far = |p: u32, q: u32| (0..3).map(|k| (d.nodes[p as usize][k] - d.nodes[q as usize][k]).abs()).sum::<i64>();
        let (p, q) = tet.iter().flat_map(|&p| tet.iter().map(move |&q| (p, q))).max_by_key(|&(p, q)| far(p, q)).unwrap();
        let [from, to] = [p, q].map(|node| d.nodes[node as usize]);
        d.nodes.push([0, 1, 2].map(|k| (from[k] + to[k]) / 2));
        let half = d.nodes.len() as u32 - 1;
        d.tets[0].1 = tet.map(|node| if node == p { half } else { node });
        d.tets.push((0, tet.map(|node| if node == q { half } else { node })));
    };
    add("a hanging node", "face-without-facet", damaged(&block, &split));
    add("a hanging node on a slit", "boundary-crosses", damaged(&block, &|d| { split(d); d.close(); }));

    // The boundary, with elements that are fine one by one and fit together
    let turn = |[i, j, k]: [i64; 3]| {
        // A bar of 10 cells around a square with corners of 45 degrees, so that its end goes through its start
        let (outer, inner) = ([[9, 0], [9, 5], [5, 9], [-5, 9], [-9, 5], [-9, -5], [-5, -9], [5, -9], [9, -5], [10, 1], [7, 6]], 2);
        let [x, y] = outer[i as usize];
        let scale = if j == 0 { 2 * inner } else { 3 * inner };
        [x * scale * 10 + i, y * scale * 10 - i, 100 * k + i]
    };
    add("a bar that runs through itself", "boundary-crosses", bar(10, &turn).text());
    let size = 2 * half;
    let beside = |shift: [i64; 3]| twice(&block, &move |node| [0, 1, 2].map(|k| node[k] + shift[k])).text();
    add("two bodies that overlap", "boundary-crosses", beside([half / 3, half / 5, half / 7]));
    add("two bodies that touch in a face", "boundary-crosses", beside([size, half / 5, half / 7]));
    add("two bodies that touch in an edge", "boundary-crosses", beside([size, size, half / 7]));
    add("a node on another body's face", "boundary-crosses", {
        // The second body becomes a slanted one whose corner alone touches the first.
        twice(&block, &|[x, y, z]| [size + (x + y + z) / 4, half / 3 + y / 4 - x / 16, half / 3 + z / 4 - y / 16]).text()
    });
    let small = |node: [i64; 3]| node.map(|c| half / 4 + c / 5);
    add("a body inside a solid one", "overlapping-elements", twice(&block, &small).text());
    let mut same = twice(&block, &small);
    same.regions = vec![0, 0];
    same.close();
    same.measures = vec!["body 0 1e0 0e0 1e300".to_string(), "face 0 1e0 0e0 1e300".to_string()];
    add("a part of a body that is there twice", "overlapping-elements", same.text());

    // Edges and vertices
    let ring = Draft::of(&samples::cylinder(3));
    let (of_edge, touching) = {
        let nodes = |edge: u32| -> BTreeSet<u32> { block.segments.iter().filter(|segment| segment.0 == edge).flat_map(|segment| segment.1).collect() };
        let place = |edge: u32| block.segments.iter().position(|segment| segment.0 == edge).unwrap();
        let next = (1..12).find(|&edge| nodes(0).intersection(&nodes(edge)).count() == 1).unwrap();
        (place, next)
    };
    let apart = (1..12).find(|&edge| {
        let nodes = |edge: u32| block.segments.iter().filter(move |segment| segment.0 == edge).flat_map(|segment| segment.1);
        nodes(0).all(|node| nodes(edge).all(|other| node != other))
    }).unwrap();
    let renamed = |from: u32, to: u32| damaged(&block, &move |d| {
        for segment in d.segments.iter_mut().filter(|segment| segment.0 == from) {
            segment.0 = to;
        }
    });
    let first = of_edge(0);
    add("a segment lost", "side-without-segment", damaged(&block, &|d| { d.segments.remove(first); }));
    add("a segment twice", "duplicate-segment", damaged(&block, &|d| d.segments.push(d.segments[first])));
    add("a segment on two edges", "duplicate-segment", damaged(&block, &|d| d.segments.push((12, d.segments[first].1))));
    add("a segment through the body", "segment-without-facet", damaged(&block, &|d| d.segments.push((12, [d.points[0].1, middle as u32]))));
    add("a segment that is a node", "segment-without-facet", damaged(&block, &|d| d.segments.push((12, [d.points[0].1; 2]))));
    add("a segment on the wrong edge", "end-without-point", damaged(&block, &|d| d.segments[first].0 = apart));
    add("two edges far apart as one", "broken-edge", renamed(apart, 0));
    add("two edges at a vertex as one", "point-within-edge", renamed(touching, 0));
    add("an edge that goes on into a face", "end-without-point", damaged(&block, &|d| {
        // From the end of edge 0 to a node in the middle of a face
        let is_on_edge = |node: u32| d.segments.iter().any(|segment| segment.1.contains(&node));
        let ends: Vec<u32> = d.points.iter().map(|point| point.1).filter(|node| d.segments.iter().any(|s| s.0 == 0 && s.1.contains(node))).collect();
        let side = d.facets.iter().flat_map(|f| [[f.3[0], f.3[1]], [f.3[1], f.3[2]], [f.3[2], f.3[0]]]);
        let found = side.clone().find(|&[a, b]| ends.contains(&a) && !is_on_edge(b)).unwrap();
        d.segments.push((12, found));
    }));
    add("three edges as one", "broken-edge", damaged(&block, &|d| {
        let node = d.points[0].1;
        let edges: Vec<u32> = d.segments.iter().filter(|segment| segment.1.contains(&node)).map(|segment| segment.0).collect();
        assert_eq!(edges.len(), 3);
        for segment in d.segments.iter_mut().filter(|segment| edges.contains(&segment.0)) {
            segment.0 = edges[0];
        }
    }));
    add("a point lost", "end-without-point", damaged(&block, &|d| { d.points.remove(5); }));
    add("a point twice", "duplicate-point", damaged(&block, &|d| d.points.push(d.points[5])));
    add("a vertex at two nodes", "duplicate-point", damaged(&block, &|d| d.points[5].0 = 4));
    add("a point in the middle of the body", "point-without-facet", damaged(&block, &|d| d.points.push((8, middle as u32))));
    add("a point in the middle of an edge", "point-within-edge", damaged(&block, &|d| {
        let corners: Vec<u32> = d.points.iter().map(|point| point.1).collect();
        d.points.push((8, d.segments[first].1.into_iter().find(|node| !corners.contains(node)).unwrap()));
    }));
    add("a node at two vertices", "duplicate-point", damaged(&block, &|d| d.points.push((8, d.points[5].1))));
    add("a segment behind all sides", "segment-without-facet", damaged(&block, &|d| {
        // The node in the middle of the body gets the largest number, so the segment to it comes after all sides.
        let (old, new) = (middle as u32, d.nodes.len() as u32 - 1);
        let other = |node: &mut u32| *node = if *node == old { new } else if *node == new { old } else { *node };
        d.nodes.swap(middle, new as usize);
        d.tets.iter_mut().flat_map(|tet| tet.1.iter_mut()).for_each(other);
        d.facets.iter_mut().flat_map(|facet| facet.3.iter_mut()).for_each(other);
        d.segments.iter_mut().flat_map(|segment| segment.1.iter_mut()).for_each(other);
        d.points.iter_mut().for_each(|point| other(&mut point.1));
        assert_eq!(reason(&d.text()), "valid");
        d.segments.push((12, [new - 1, new]));
    }));
    add("all edges as one", "broken-edge", damaged(&block, &|d| d.segments.iter_mut().for_each(|segment| segment.0 = 0)));
    add("three facets of one face at a side", "side-without-segment", damaged(&two, &|d| {
        d.close();
        assert!(!d.segments.is_empty() && reason(&d.text()) == "valid");
        d.segments.clear();
        d.points.clear();
    }));
    let around: Vec<u32> = ring.segments.iter().filter(|segment| segment.0 == 0).map(|segment| segment.1[0]).collect();
    assert!(ring.points.is_empty() && around.len() > 4, "both edges of a cylinder close on themselves");
    add("a ring with two points", "point-within-edge", damaged(&ring, &|d| d.points = vec![(0, around[0]), (1, around[3])]));
    add("a ring with a gap", "end-without-point", damaged(&ring, &|d| {
        let gap = d.segments.iter().position(|segment| segment.0 == 0).unwrap();
        d.segments[gap].0 = 2;
        d.points = d.segments[gap].1.iter().take(1).map(|&node| (0, node)).collect();
    }));

    // Measures
    let of_body = block.measures.iter().position(|m| m.starts_with("body")).unwrap();
    let of_face = block.measures.iter().position(|m| m.starts_with("face 2")).unwrap();
    add("too much volume", "wrong-volume", damaged(&block, &|d| d.measures[of_body] = "body 0 9.985e-1 0e0 1e-3".to_string()));
    add("too little area", "wrong-area", damaged(&block, &|d| d.measures[of_face] = "face 2 1.0015e0 0e0 1e-3".to_string()));
    add("less volume than flat elements explain", "wrong-volume", damaged(&block, &|d| d.measures[of_body] = "body 0 1e0 -2e-3 1e-3".to_string()));
    add("a difference that leaves nothing", "bad-measure", damaged(&block, &|d| d.measures[of_body] = "body 0 1e0 -1e0 1e300".to_string()));
    add("no volume to compare with", "missing-measure", damaged(&block, &|d| { d.measures.remove(of_body); }));
    add("a volume twice", "duplicate-measure", damaged(&block, &|d| { let again = d.measures[of_body].clone(); d.measures.push(again); }));
    add("a missing body", "missing-entity", damaged(&block, &|d| d.measures.push("body 1 1e0 0e0 1e300".to_string())));
    add("a missing face", "missing-entity", damaged(&block, &|d| d.measures.push("face 6 1e0 0e0 1e300".to_string())));
    add("a negative allowance", "bad-measure", damaged(&block, &|d| d.measures[0] = "body 0 1e0 0e0 -1e0".to_string()));
    add("an area that isn't a number", "bad-number", damaged(&block, &|d| d.measures[0] = "body 0 NaN 0e0 1e0".to_string()));

    let mut wrong = 0;
    for (what, expected, text) in &kinds {
        let actual = reason(text);
        if actual != *expected {
            println!("{}: expected {}, got {}", what, expected, actual);
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0);
    let close = damaged(&block, &|d| d.measures[of_body] = "body 0 9.995e-1 0e0 1e-3".to_string());
    assert_eq!(reason(&close), "valid");
    for point in [around[0], around[3]] {
        assert_eq!(reason(&damaged(&ring, &|d| d.points = vec![(0, point)])), "valid", "a ring may start at a vertex");
    }
    let named = text.replacen("groups 0", "groups 2\nload\n3 face 5 edge 11 vertex 7\nall of it\n1 body 0", 1);
    assert_eq!(reason(&named), "valid");
    let explained = damaged(&block, &|d| d.measures[of_body] = "body 0 1.5e0 -5e-1 1e-3".to_string());
    assert_eq!(reason(&explained), "valid");

    // Whatever line a file stops after, or in the middle of, it is refused.
    let two = two.text();
    let whole = two.trim_end().len();
    for end in 0..whole {
        assert_ne!(reason(&two[..end]), "valid", "cut after {} bytes", end);
    }
    kinds.len()
}

fn main() {
    let mut random = Random(0x6d65_7368_5200_0001);
    let good = good_meshes_pass(&mut random);
    let kinds = broken_meshes_are_refused();
    println!("meshcheck: ok, {} good meshes pass, {} kinds of broken ones are refused for the right reason", good, kinds);
}
