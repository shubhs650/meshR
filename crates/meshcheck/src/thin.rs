//! Meshes of shells, beams and 2D elements. `docs/algorithms/shell-check.md` says what is established and why.

use std::collections::{BTreeMap, BTreeSet};

use exact::{Axis, Point, orient, turn};

use crate::bend::{self, Normal, Wide};
use crate::crossing::{Triangle, meet, open_axis, touches};
use crate::curved;
use crate::faces;
use crate::file::{File, Flat, Kind, Section};
use crate::flatness::{self, Figures};
use crate::joined::Drawn;
use crate::lines;
use crate::measures::{self, Compared};
use crate::refusal::{Refusals, one};
use crate::tree::{Bounds, Tree};

/// What a mesh of shells and beams holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thin {
    pub triangles: usize,
    pub quadrilaterals: usize,
    /// Elements of beams and trusses
    pub lines: usize,
    /// CAD edges where one face ends
    pub free_edges: usize,
    /// CAD edges where three or more faces meet, or one goes on behind the edge while another ends there
    pub junctions: usize,
    /// Nodes where a single beam ends, and nothing else is
    pub free_ends: usize,
    /// None if there are only lines
    pub figures: Option<Figures>,
}

fn side(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

pub(crate) fn judge(file: &File) -> Result<(Thin, Vec<Compared>), Refusals> {
    if let Some(facet) = file.facets.first() {
        return Err(one("facet-without-face", format!("a mesh without solid elements has a facet of face {}", facet.face)));
    }
    let facings = check_shapes(file)?;
    faces::check_nodes(file)?;
    check_plane(file, &facings)?;
    let (free_edges, junctions) = check_sides(file, &facings)?;
    check_beams(file)?;
    lines::check_ends(file)?;
    if file.is_second_order() {
        curved::check_middles(file)?;
    }
    check_crossing(file)?;
    let compared = measures::settle(file, sizes(file))?;
    let triangles = file.flats.iter().filter(|flat| flat.corners().len() == 3).count();
    let thin = Thin {
        triangles,
        quadrilaterals: file.flats.len() - triangles,
        lines: file.lines.len(),
        free_edges,
        junctions,
        free_ends: free_ends(file),
        figures: flatness::measure(file)?,
    };
    Ok((thin, compared))
}

/// Sections fit the elements and can exist, and regions are on entities of the same dimension.
pub(crate) fn check_tags(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    for (number, section) in file.sections.iter().enumerate() {
        if let Err(what) = can_exist(section) {
            found.add("bad-section", None, || format!("section {} has {}", number, what));
        }
    }
    let is_plane = |section: &Section| matches!(section, Section::PlaneStress { .. } | Section::PlaneStrain { .. } | Section::Axisymmetric);
    // Whether a region was seen with lines, flat elements and solid ones
    let mut seen = [0, 1, 2].map(|_| vec![false; file.regions.len()]);
    file.lines.iter().for_each(|line| seen[0][line.region as usize] = true);
    file.flats.iter().for_each(|flat| seen[1][flat.region as usize] = true);
    file.region.iter().for_each(|&region| seen[2][region as usize] = true);
    let mut models = BTreeSet::new();
    for (its_kind, seen) in [Kind::Edge, Kind::Face, Kind::Body].into_iter().zip(seen) {
        for (number, _) in seen.into_iter().enumerate().filter(|(_, is_seen)| *is_seen) {
            let (kind, entity) = file.regions[number].entity;
            let section = file.tags(number as u32).1;
            let its_section = match section {
                Section::Solid => Kind::Body,
                Section::Beam { .. } | Section::Truss { .. } => Kind::Edge,
                _ => Kind::Face,
            };
            if its_section != its_kind {
                found.add("wrong-section", None, || format!("region {} has elements that its section {:?} isn't for", number, section));
            }
            if kind != its_kind {
                found.add("wrong-entity", None, || format!("region {} is on {} {}, and its elements aren't", number, kind.name(), entity));
            }
            // Whether it is in space, in the plane, or around the axis
            models.insert(if !is_plane(section) { 0 } else if *section == Section::Axisymmetric { 2 } else { 1 });
        }
    }
    let bodies = |all: &mut dyn Iterator<Item = u32>| all.map(|region| file.regions[region as usize].body).collect::<BTreeSet<u32>>();
    let solids = bodies(&mut file.region.iter().copied());
    if let Some(body) = bodies(&mut file.flats.iter().map(|flat| flat.region).chain(file.lines.iter().map(|line| line.region))).intersection(&solids).next() {
        found.add("wrong-entity", None, || format!("body {} has solid elements and others", body));
    }
    let faces: BTreeSet<u32> = file.facets.iter().map(|facet| facet.face).collect();
    if let Some(flat) = file.flats.iter().find(|flat| !file.region.is_empty() && faces.contains(&file.tags(flat.region).0)) {
        let detail = || format!("face {} is on the surface of a solid, and has element {} as well", file.tags(flat.region).0, flat.number);
        found.add("wrong-entity", Some(file.middle(flat.corners())), detail);
    }
    if models.len() > 1 {
        let detail = || String::from("elements in space, in a plane and around an axis can't be in one mesh");
        found.add("wrong-section", None, detail);
    }
    found.finish()
}

/// Says what is wrong with a section.
fn can_exist(section: &Section) -> Result<(), String> {
    let positive = |sizes: &[f64]| sizes.iter().all(|&size| size > 0.0);
    let fine = match section {
        Section::Solid | Section::Axisymmetric => true,
        Section::Shell { thickness, .. } | Section::PlaneStress { thickness } | Section::PlaneStrain { thickness } => *thickness > 0.0,
        Section::Truss { area } => *area > 0.0,
        Section::Beam { profile, sizes, direction, .. } => {
            if direction.iter().map(|c| c * c).sum::<f64>() <= 0.0 {
                return Err(String::from("a first axis without a direction"));
            }
            match (profile.as_str(), &sizes[..]) {
                ("circle", &[radius]) => positive(&[radius]),
                ("pipe", &[radius, wall]) => positive(&[wall, radius - wall]),
                ("rectangle", &[width, height]) => positive(&[width, height]),
                ("box", &[width, height, wall]) => positive(&[wall, width - 2.0 * wall, height - 2.0 * wall]),
                ("i", &[height, b1, b2, t1, t2, web]) => positive(&[t1, t2, web, height - t1 - t2, b1 - web, b2 - web]),
                ("path", [x, y, rest @ ..]) if !rest.is_empty() && rest.len() % 3 == 0 => {
                    let mut before = [*x, *y];
                    rest.chunks(3).all(|wall| {
                        let has_length = before != [wall[0], wall[1]];
                        before = [wall[0], wall[1]];
                        has_length && wall[2] > 0.0
                    })
                }
                _ => return Err(format!("the profile {} with {} sizes, which isn't known", profile, sizes.len())),
            }
        }
    };
    if fine { Ok(()) } else { Err(format!("sizes that can't be: {:?}", section)) }
}

/// Elements have different nodes, an area or a length, and don't fold. Returns where each flat one faces.
fn check_shapes(file: &File) -> Result<Vec<Wide>, Refusals> {
    let mut found = Refusals::new();
    let mut facings = Vec::with_capacity(file.flats.len());
    let repeats = |nodes: &[u32]| nodes.iter().enumerate().any(|(k, node)| nodes[..k].contains(node));
    for flat in &file.flats {
        let place = Some(file.middle(flat.corners()));
        let facing = bend::facing(file, flat);
        facings.push(facing);
        if repeats(flat.nodes()) {
            found.add("repeated-node", place, || format!("element {} has nodes {:?}", flat.number, flat.nodes()));
        } else if facing == [0; 3] {
            found.add("flat-element", place, || format!("element {} has no area", flat.number));
        } else if !Normal::of(file, flat).is_along(facing) || !bend::are_pieces_along(file, flat, facing) {
            found.add("folded-element", place, || format!("the normal of element {} turns by 90 degrees or more, or may do so", flat.number));
        }
    }
    for line in &file.lines {
        let [a, b] = line.ends;
        let place = Some(file.middle(&line.ends));
        if a == b || line.middle.is_some_and(|middle| middle == a || middle == b) {
            found.add("repeated-node", place, || format!("element {} has nodes {}, {} and {:?}", line.number, a, b, line.middle));
            continue;
        }
        // Twice the derivative at the ends, along the line from one to the other
        let [p, q] = line.ends.map(|node| bend::steps(file, node));
        let along = |from: [i64; 3], to: [i64; 3]| (0..3).map(|k| (to[k] - from[k]) as i128 * (q[k] - p[k]) as i128).sum::<i128>();
        let turns_back = line.middle.is_some_and(|middle| {
            let middle = bend::steps(file, middle);
            // Less than a quarter and more than three quarters of the way put the derivative at an end to 0.
            4 * along(p, middle) <= along(p, q) || 4 * along(middle, q) <= along(p, q)
        });
        if turns_back {
            found.add("folded-element", place, || format!("element {} turns back between its ends", line.number));
        }
    }
    found.finish()?;
    Ok(facings)
}

/// 2D elements are in the plane that solvers want, and turn as they want.
fn check_plane(file: &File, facings: &[Wide]) -> Result<(), Refusals> {
    let section = |flat: &Flat| file.tags(flat.region).1;
    let Some(first) = file.flats.first().filter(|first| !matches!(section(first), Section::Shell { .. })) else { return Ok(()) };
    let mut found = Refusals::new();
    let height = file.nodes[first.corners()[0] as usize].z();
    for (node, point) in file.nodes.iter().enumerate() {
        let place = Some(file.place(node as u32));
        if point.z() != height {
            found.add("off-plane", place, || format!("node {} isn't in the plane of node {}", node, first.corners()[0]));
        }
        // The axis may lie between two grid points.
        if *section(first) == Section::Axisymmetric && file.place(node as u32)[0] < -file.step {
            found.add("behind-axis", place, || format!("node {} is at a negative distance from the axis", node));
        }
    }
    for (flat, facing) in file.flats.iter().zip(facings) {
        if facing[2] <= 0 {
            let detail = || format!("element {} turns clockwise seen from +z", flat.number);
            found.add("inverted-element", Some(file.middle(flat.corners())), detail);
        }
    }
    found.finish()
}

/// An element at a side, and whether it runs from the smaller node to the larger one there
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Use {
    nodes: [u32; 2],
    /// Among the flat elements
    owner: u32,
    is_up: bool,
}

/// Sides fit together and to the joints. Returns the numbers of free edges and junctions.
fn check_sides(file: &File, facings: &[Wide]) -> Result<(usize, usize), Refusals> {
    let mut found = Refusals::new();
    let mut joints: BTreeMap<u32, Vec<(u32, bool)>> = BTreeMap::new();
    for joint in &file.joints {
        let mut sides = joint.sides.clone();
        sides.sort_unstable();
        if joints.insert(joint.edge, sides).is_some() {
            return Err(one("bad-structure", format!("edge {} has two joints", joint.edge)));
        }
    }
    let meshed: BTreeSet<u32> = file.segments.iter().map(|segment| segment.0).collect();
    for edge in joints.keys().filter(|edge| !meshed.contains(edge)) {
        found.add("missing-edge", None, || format!("edge {} has a joint and no segments", edge));
    }
    for edge in meshed.iter().filter(|edge| !joints.contains_key(edge)) {
        found.add("edge-without-joint", None, || format!("edge {} has segments, and the file doesn't say what meets there", edge));
    }
    found.finish()?;

    let mut found = Refusals::new();
    let mut uses: Vec<Use> = Vec::with_capacity(4 * file.flats.len());
    for (owner, flat) in file.flats.iter().enumerate() {
        let corners = flat.corners();
        for (k, &a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            uses.push(Use { nodes: side(a, b), owner: owner as u32, is_up: a < b });
        }
    }
    uses.sort_unstable();
    let mut segments: Vec<([u32; 2], u32, bool)> = file.segments.iter().map(|&(edge, [a, b])| (side(a, b), edge, a < b)).collect();
    segments.sort_unstable();
    for pair in segments.windows(2) {
        if pair[0].0 == pair[1].0 {
            let ([a, b], edges) = (pair[0].0, [pair[0].1, pair[1].1]);
            let detail = || format!("the side {}-{} is on edge {} and on edge {}", a, b, edges[0], edges[1]);
            found.add("duplicate-segment", Some(file.middle(&[a, b])), detail);
        }
    }
    let beams: BTreeSet<[u32; 2]> = file.lines.iter().map(|line| side(line.ends[0], line.ends[1])).collect();
    let mut is_met = vec![false; segments.len()];
    let face = |entry: &Use| file.tags(file.flats[entry.owner as usize].region).0;
    let number = |entry: &Use| file.flats[entry.owner as usize].number;
    let mut rest = &uses[..];
    while let Some(first) = rest.first() {
        let nodes = first.nodes;
        let (all, others) = rest.split_at(rest.iter().take_while(|entry| entry.nodes == nodes).count());
        rest = others;
        let place = Some(file.middle(&nodes));
        let shown = || {
            let owners: Vec<String> = all.iter().map(|entry| format!("{} of face {}", number(entry), face(entry))).collect();
            format!("the side {}-{} of the elements {}", nodes[0], nodes[1], owners.join(", "))
        };
        let segment = segments.partition_point(|segment| segment.0 < nodes);
        if let Some(&(_, edge, is_up)) = segments.get(segment).filter(|segment| segment.0 == nodes) {
            is_met[segment] = true;
            let mut sides: Vec<(u32, bool)> = all.iter().map(|entry| (face(entry), entry.is_up == is_up)).collect();
            sides.sort_unstable();
            if sides != joints[&edge] {
                let list = |sides: &[(u32, bool)]| {
                    let all: Vec<String> = sides.iter().map(|&(face, is_along)| format!("{}{}", face, if is_along { '+' } else { '-' })).collect();
                    if all.is_empty() { String::from("none") } else { all.join(" ") }
                };
                found.add("joint-differs", place, || {
                    format!("{} is on edge {}, where the faces {} should meet and not {}", shown(), edge, list(&joints[&edge]), list(&sides))
                });
            }
            continue;
        }
        match all {
            [_] => found.add("free-side", place, || format!("{} is on no CAD edge and has no neighbour", shown())),
            [one, other] if face(one) != face(other) => {
                found.add("side-without-segment", place, || format!("{} is where two faces meet, and on no edge", shown()))
            }
            [one, other] if one.is_up == other.is_up => {
                let mut nodes = [one, other].map(|entry| file.flats[entry.owner as usize].corners().to_vec());
                nodes.iter_mut().for_each(|nodes| nodes.sort_unstable());
                let reason = if nodes[0] == nodes[1] { "duplicate-element" } else { "normals-disagree" };
                found.add(reason, place, || format!("{} is passed in the same direction by both", shown()))
            }
            [one, other] => {
                if !bend::is_alike(facings[one.owner as usize], facings[other.owner as usize]) {
                    found.add("folded-surface", place, || format!("{} is where the face turns by 90 degrees or more", shown()));
                }
            }
            _ => found.add("crowded-side", place, || format!("{} is on no CAD edge", shown())),
        }
    }
    for (&(nodes, edge, _), _) in segments.iter().zip(&is_met).filter(|(segment, is_met)| !**is_met && !beams.contains(&segment.0)) {
        let detail = || format!("the segment {}-{} of edge {} is no side of an element, and no beam", nodes[0], nodes[1], edge);
        found.add("segment-without-element", Some(file.middle(&nodes)), detail);
    }
    // A beam alone is no reason for a joint without elements.
    for (&(nodes, edge, _), _) in segments.iter().zip(&is_met).filter(|(segment, is_met)| !**is_met && beams.contains(&segment.0)) {
        if !joints[&edge].is_empty() {
            let detail = || format!("the segment {}-{} of edge {} has a beam and none of the {} faces", nodes[0], nodes[1], edge, joints[&edge].len());
            found.add("joint-differs", Some(file.middle(&nodes)), detail);
        }
    }
    for (edge, sides) in &joints {
        if let [one, other] = sides[..] {
            if one.1 == other.1 {
                found.add("normals-disagree", None, || format!("the faces {} and {} both pass edge {} in the same direction", one.0, other.0, edge));
            }
        }
    }
    found.finish()?;
    Ok((joints.values().filter(|sides| sides.len() == 1).count(), joints.values().filter(|sides| sides.len() > 2).count()))
}

/// Beams follow their edges from end to end.
fn check_beams(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let segments: BTreeMap<[u32; 2], (u32, u32)> = file.segments.iter().map(|&(edge, [a, b])| (side(a, b), (edge, a))).collect();
    let mut met: BTreeMap<[u32; 2], u32> = BTreeMap::new();
    let mut edges: BTreeMap<u32, usize> = BTreeMap::new();
    for line in &file.lines {
        let [a, b] = line.ends;
        let place = Some(file.middle(&line.ends));
        let (edge, section) = file.tags(line.region);
        match segments.get(&side(a, b)) {
            Some(&(on, start)) if on == edge => {
                if start != a {
                    found.add("beam-reversed", place, || format!("element {} runs against edge {}", line.number, edge));
                }
            }
            _ => found.add("beam-without-segment", place, || format!("element {} isn't on a segment of edge {}, which its region is on", line.number, edge)),
        }
        if let Some(other) = met.insert(side(a, b), line.number) {
            found.add("duplicate-element", place, || format!("elements {} and {} are the same beam", other, line.number));
        }
        *edges.entry(edge).or_default() += 1;
        if let Section::Beam { direction, .. } = section {
            let [p, q] = line.ends.map(|node| file.place(node));
            let less = |p: [f64; 3], q: [f64; 3]| [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
            let tangents = match line.middle.map(|middle| file.place(middle)) {
                // At both ends and in the middle
                Some(m) => {
                    let (one, other, whole) = (less(p, m), less(m, q), less(p, q));
                    vec![[0, 1, 2].map(|k| 4.0 * one[k] - whole[k]), whole, [0, 1, 2].map(|k| 4.0 * other[k] - whole[k])]
                }
                None => vec![less(p, q)],
            };
            if tangents.into_iter().any(|tangent| sine(tangent, *direction) < 0.0175) {
                let detail = || format!("the first axis {:?} of element {} is along the beam", direction, line.number);
                found.add("bad-direction", place, detail);
            }
        }
    }
    let mut of_edge: BTreeMap<u32, usize> = BTreeMap::new();
    for &(edge, _) in &file.segments {
        *of_edge.entry(edge).or_default() += 1;
    }
    found.finish()?;
    let mut found = Refusals::new();
    for (edge, count) in edges {
        let should = of_edge.get(&edge).copied().unwrap_or(0);
        if count != should {
            found.add("beam-gap", None, || format!("edge {} has {} segments and only {} beam elements", edge, should, count));
        }
    }
    found.finish()
}

/// Of the angle between two directions
fn sine(p: [f64; 3], q: [f64; 3]) -> f64 {
    let size = |v: [f64; 3]| v.iter().map(|c| c * c).sum::<f64>().sqrt();
    let cross = [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    size(cross) / (size(p) * size(q))
}

/// Elements meet only in nodes and sides that they share, and near a node that holds others.
fn check_crossing(file: &File) -> Result<(), Refusals> {
    let drawn = Drawn::of(file);
    let mut corners: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    if !file.links.is_empty() {
        file.flats.iter().for_each(|flat| { corners.insert(flat.number, flat.corners().to_vec()); });
        file.lines.iter().for_each(|line| { corners.insert(line.number, line.ends.to_vec()); });
    }
    let holds = |owner: u32| corners.get(&owner).is_some_and(|corners| corners.iter().any(|&node| drawn.is_holding(node)));
    let mut triangles: Vec<(u32, Triangle)> = Vec::new();
    for flat in &file.flats {
        for nodes in bend::pieces(flat) {
            triangles.push((flat.number, Triangle { nodes, points: nodes.map(|node| file.nodes[node as usize]) }));
        }
    }
    let mut bars: Vec<(u32, [u32; 2])> = Vec::new();
    for line in &file.lines {
        let [a, b] = line.ends;
        match line.middle {
            Some(middle) => bars.extend([(line.number, [a, middle]), (line.number, [middle, b])]),
            None => bars.push((line.number, [a, b])),
        }
    }
    let points = |bar: &[u32; 2]| bar.map(|node| file.nodes[node as usize]);
    let mut boxes: Vec<Bounds> = triangles.iter().map(|(_, triangle)| Bounds::of(&triangle.points)).collect();
    boxes.extend(bars.iter().map(|(_, bar)| Bounds::of(&points(bar))));
    let mut found = Refusals::new();
    Tree::new(&boxes).pairs(|one, other| {
        let (one, other) = (one as usize, other as usize);
        // Triangles come first.
        let (owners, nodes, is_met) = if other < triangles.len() {
            let (one, other) = (&triangles[one], &triangles[other]);
            ([one.0, other.0], one.1.nodes.to_vec(), meet(&one.1, &other.1))
        } else if one < triangles.len() {
            let (triangle, bar) = (&triangles[one], &bars[other - triangles.len()]);
            ([triangle.0, bar.0], bar.1.to_vec(), pierces(bar.1, points(&bar.1), &triangle.1))
        } else {
            let (one, other) = (&bars[one - triangles.len()], &bars[other - triangles.len()]);
            ([one.0, other.0], one.1.to_vec(), bars_meet([one.1, other.1], [points(&one.1), points(&other.1)]))
        };
        // Then a quarter less of what holds something has to be apart.
        let is_met = is_met && owners[0] != owners[1] && !((holds(owners[0]) || holds(owners[1])) && {
            let triangle = |number: usize, who: u32| {
                let (owner, triangle) = &triangles[number];
                let (nodes, points) = drawn.places(file, &corners[owner], triangle.nodes, who);
                Triangle { nodes, points }
            };
            let bar = |number: usize, who: u32| {
                let (owner, bar) = &bars[number - triangles.len()];
                drawn.places(file, &corners[owner], *bar, who)
            };
            if other < triangles.len() {
                !meet(&triangle(one, 0), &triangle(other, 1))
            } else if one < triangles.len() {
                let (nodes, points) = bar(other, 1);
                !pierces(nodes, points, &triangle(one, 0))
            } else {
                let (one, other) = (bar(one, 0), bar(other, 1));
                !bars_meet([one.0, other.0], [one.1, other.1])
            }
        });
        if is_met {
            let detail = || format!("elements {} and {} meet where they share nothing", owners[0], owners[1]);
            found.add("surface-crosses", Some(file.middle(&nodes)), detail);
        }
    });
    found.finish()
}

/// Whether a bar meets a triangle anywhere but in the nodes that they share
pub(crate) fn pierces(bar: [u32; 2], [p, q]: [Point; 2], triangle: &Triangle) -> bool {
    let [a, b, c] = triangle.points;
    let shared = bar.map(|node| triangle.nodes.iter().position(|&corner| corner == node));
    let (corner, far) = match shared {
        [None, None] => return touches(p, q, triangle.points),
        [Some(_), Some(_)] => return false,
        [Some(corner), None] => (corner, q),
        [None, Some(corner)] => (corner, p),
    };
    if orient(a, b, c, far) != 0 {
        return false;
    }
    // In the plane, it enters the triangle between the two sides at the corner, or runs along one of them.
    let axis = open_axis(triangle.points).expect("a triangle has an area");
    let way = turn(a, b, c, axis);
    let at = |k: usize| triangle.points[(corner + k) % 3];
    turn(at(0), at(1), far, axis) * way >= 0 && turn(at(2), at(0), far, axis) * way >= 0
}

/// Whether two bars meet anywhere but in a node that they share
fn bars_meet(nodes: [[u32; 2]; 2], [[p, q], [a, b]]: [[Point; 2]; 2]) -> bool {
    let axes = [Axis::X, Axis::Y, Axis::Z];
    let on_line = |point| axes.iter().all(|&axis| turn(p, q, point, axis) == 0);
    let steps = |point: Point| [point.x(), point.y(), point.z()];
    let along = |from: Point, to: Point| (0..3).map(|k| (steps(to)[k] - steps(from)[k]) as i128 * (steps(q)[k] - steps(p)[k]) as i128).sum::<i128>();
    let shared = nodes[0].iter().position(|node| nodes[1].contains(node));
    if on_line(a) && on_line(b) {
        // By how far each end is along the first one
        let (whole, [low, high]) = (along(p, q), { let (a, b) = (along(p, a), along(p, b)); [a.min(b), a.max(b)] });
        return if shared.is_some() { low < whole && high > 0 } else { low <= whole && high >= 0 };
    }
    if shared.is_some() || orient(p, q, a, b) != 0 {
        return false;
    }
    // In one plane, seen from where it has an area
    let Some(axis) = axes.into_iter().find(|&axis| [turn(p, q, a, axis), turn(p, q, b, axis)] != [0, 0] && [turn(a, b, p, axis), turn(a, b, q, axis)] != [0, 0])
    else {
        return false;
    };
    turn(p, q, a, axis) * turn(p, q, b, axis) <= 0 && turn(a, b, p, axis) * turn(a, b, q, axis) <= 0
}

/// The area on each face and the length on each edge that has beams
fn sizes(file: &File) -> Vec<(Kind, u32, f64)> {
    let mut all: BTreeMap<(Kind, u32), f64> = BTreeMap::new();
    for flat in &file.flats {
        *all.entry((Kind::Face, file.tags(flat.region).0)).or_default() += Normal::of(file, flat).area() * file.step * file.step;
    }
    for line in &file.lines {
        let [p, q] = line.ends.map(|node| file.place(node));
        let middle = line.middle.map_or([0, 1, 2].map(|k| (p[k] + q[k]) / 2.0), |middle| file.place(middle));
        let length: f64 = curved::gauss::<8>()
            .iter()
            .map(|[t, weight]| {
                // The derivative of the parabola through three points
                let slope = [0, 1, 2].map(|k| (4.0 * t - 3.0) * p[k] + (4.0 - 8.0 * t) * middle[k] + (4.0 * t - 1.0) * q[k]);
                weight * slope.iter().map(|c| c * c).sum::<f64>().sqrt()
            })
            .sum();
        *all.entry((Kind::Edge, file.tags(line.region).0)).or_default() += length;
    }
    all.into_iter().map(|((kind, entity), size)| (kind, entity, size)).collect()
}

fn free_ends(file: &File) -> usize {
    let mut count = vec![0usize; file.nodes.len()];
    file.lines.iter().flat_map(|line| line.ends).for_each(|node| count[node as usize] += 1);
    file.flats.iter().flat_map(|flat| flat.corners()).for_each(|&node| count[node as usize] += 2);
    let ends = file.lines.iter().flat_map(|line| line.ends).filter(|&node| count[node as usize] == 1);
    ends.count()
}
