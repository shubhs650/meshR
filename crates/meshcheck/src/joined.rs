//! What holds parts together that share no nodes, and what hangs at single nodes. `docs/algorithms/joined-check.md` says what is
//! established and why.

use std::collections::{BTreeMap, BTreeSet};

use exact::Point;

use crate::around::Around;
use crate::bend;
use crate::bricks;
use crate::crossing::{Triangle, meet};
use crate::curved::EDGES;
use crate::faces::{self, find};
use crate::file::{File, Link, NONE, Section};
use crate::overlaps;
use crate::refusal::Refusals;
use crate::thin::pierces;
use crate::tree::{Bounds, Tree};

/// What is known of joints
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joined {
    pub ties: usize,
    /// How far a node of a tie's first side is from the second one at most
    pub widest: f64,
    pub links: usize,
    /// How far a node is from the one that holds it at most
    pub longest: f64,
    pub springs: usize,
    pub masses: usize,
}

type Nodes = BTreeSet<u32>;

/// All that is held, in the order of the file
pub(crate) struct Held {
    pub links: Vec<Nodes>,
}

/// The nodes on faces, with those in the middle of sides
fn on_faces(file: &File, faces: &[u32]) -> Nodes {
    let faces: BTreeSet<u32> = faces.iter().copied().collect();
    let mut nodes = Nodes::new();
    let mut sides: BTreeSet<[u32; 2]> = BTreeSet::new();
    let side = |a: u32, b: u32| [a.min(b), a.max(b)];
    for (_, corners) in file.panels().iter().filter(|(facet, _)| faces.contains(&facet.face)) {
        nodes.extend(corners.iter().copied());
        sides.extend((0..corners.len()).map(|k| side(corners[k], corners[(k + 1) % corners.len()])));
    }
    if file.is_second_order() {
        for (tet, middles) in file.tets.iter().zip(&file.middles) {
            nodes.extend(EDGES.iter().zip(middles).filter(|([a, b], _)| sides.contains(&side(tet[*a], tet[*b]))).map(|(_, &middle)| middle));
        }
        for brick in &file.bricks {
            let corners = brick.corners();
            let edges = bricks::edges_of(brick).iter().zip(brick.middles());
            nodes.extend(edges.filter(|([a, b], _)| sides.contains(&side(corners[*a], corners[*b]))).map(|(_, &middle)| middle));
        }
    }
    file.flats.iter().filter(|flat| faces.contains(&file.tags(flat.region).0)).for_each(|flat| nodes.extend(flat.nodes().iter().copied()));
    nodes
}

impl Held {
    pub fn of(file: &File) -> Held {
        let nodes = |link: &Link| if link.has_faces { on_faces(file, &link.held) } else { link.held.iter().copied().collect() };
        Held { links: file.links.iter().map(nodes).collect() }
    }

    /// Whether one of two nodes holds the other
    fn is_direct(&self, file: &File, a: u32, b: u32) -> bool {
        file.links.iter().zip(&self.links).any(|(link, held)| (link.node == a && held.contains(&b)) || (link.node == b && held.contains(&a)))
            || file.springs.iter().any(|spring| [Some(spring.node), spring.other] == [Some(a), Some(b)] || [Some(spring.node), spring.other] == [Some(b), Some(a)])
    }
}

/// Each node belongs to an element, holds others or is at the end of a spring, and no two are in one place unless something joins them there.
pub(crate) fn check_nodes(file: &File, held: &Held) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let mut is_used = faces::used(file);
    file.links.iter().for_each(|link| is_used[link.node as usize] = true);
    file.springs.iter().flat_map(|spring| [Some(spring.node), spring.other]).flatten().for_each(|node| is_used[node as usize] = true);
    for (node, _) in is_used.iter().enumerate().filter(|(_, is_used)| !**is_used) {
        found.add("unused-node", Some(file.place(node as u32)), || format!("node {} is in no element", node));
    }
    let at = |node: u32| file.nodes[node as usize];
    let mut order: Vec<u32> = (0..file.nodes.len() as u32).collect();
    order.sort_unstable_by_key(|&node| (at(node), node));
    let mut of_ties: Option<Vec<[Nodes; 2]>> = None;
    let owners = overlaps::owners(file);
    for group in order.chunk_by(|&a, &b| at(a) == at(b)).filter(|group| group.len() > 1) {
        let ties = of_ties.get_or_insert_with(|| file.ties.iter().map(|tie| [on_faces(file, &tie.first), on_faces(file, &tie.second)]).collect());
        // The bodies of each one, where some may be in the same place
        let bodies: Vec<Nodes> = group.iter().map(|&node| overlaps::bodies_at(&owners, node)).collect();
        // Together with the first one, as far as something leads there
        let mut leader: Vec<u32> = (0..group.len() as u32).collect();
        for j in 1..group.len() {
            for i in 0..j {
                let (a, b) = (group[i], group[j]);
                let is_tied = ties.iter().any(|[first, second]| (first.contains(&a) && second.contains(&b)) || (first.contains(&b) && second.contains(&a)));
                let is_apart = overlaps::may_coincide(file, [&bodies[i], &bodies[j]]);
                if is_tied || is_apart || held.is_direct(file, a, b) {
                    let (one, other) = (find(&mut leader, i as u32), find(&mut leader, j as u32));
                    leader[one.max(other) as usize] = one.min(other);
                }
            }
        }
        if let Some(other) = (1..group.len()).find(|&j| find(&mut leader, j as u32) != 0) {
            let detail = || format!("nodes {} and {} are in one place", group[0], group[other]);
            found.add("coincident-nodes", Some(file.place(group[0])), detail);
        }
    }
    found.finish()
}

fn less(p: [f64; 3], q: [f64; 3]) -> [f64; 3] {
    [p[0] - q[0], p[1] - q[1], p[2] - q[2]]
}

fn size(p: [f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// How many dimensions some places span: 0 for one point, 1 for a line, and 2 for more
fn span(all: &[[f64; 3]]) -> usize {
    let Some(&first) = all.first() else { return 0 };
    let way = all.iter().map(|&at| less(at, first)).fold([0.0; 3], |most, way| if size(way) > size(most) { way } else { most });
    let long = size(way);
    if long == 0.0 {
        return 0;
    }
    let off = |at: [f64; 3]| {
        let to = less(at, first);
        size([way[1] * to[2] - way[2] * to[1], way[2] * to[0] - way[0] * to[2], way[0] * to[1] - way[1] * to[0]]) / long
    };
    if all.iter().any(|&at| off(at) > 1e-3 * long) { 2 } else { 1 }
}

/// The sides that only one shell or 2D element has, with its region: both corners, and the node between them or the first one again. None if the file has no links.
fn free_sides(file: &File) -> Vec<(u32, [u32; 3])> {
    let mut sides: BTreeMap<[u32; 2], (usize, u32, [u32; 3])> = BTreeMap::new();
    for flat in file.flats.iter().filter(|_| !file.links.is_empty()) {
        let corners = flat.corners();
        for (k, &a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            sides.entry([a.min(b), a.max(b)]).or_insert((0, flat.region, [a, b, flat.middles().get(k).copied().unwrap_or(a)])).0 += 1;
        }
    }
    sides.into_values().filter(|side| side.0 == 1).map(|side| (side.1, side.2)).collect()
}

/// What a shell's node holds may be this many times as far from it on the average as it is spread, seen along the shell's normal.
const LEVER: f64 = 2.0;

/// Whether a node of a shell can't move along the shell while what it holds stands still. The shell doesn't resist turning around its normal, so if all that is held is at one place beside the
/// node, seen along the normal, the node can go around it. Where shells meet at an angle, one resists what the other doesn't.
fn is_steady(at: [f64; 3], normals: &[[f64; 3]], side: f64, held: &[[f64; 3]]) -> bool {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let Some(&first) = normals.first() else { return false };
    // Their fronts may be on different sides.
    if normals.iter().any(|&other| dot(first, other).abs() < 0.8) {
        return true;
    }
    let sum = normals.iter().fold([0.0; 3], |sum, &other| { let sign = if dot(first, other) < 0.0 { -1.0 } else { 1.0 }; [0, 1, 2].map(|k| sum[k] + sign * other[k]) });
    let normal = sum.map(|x| x / size(sum));
    let ways: Vec<[f64; 3]> = held.iter().map(|&to| less(to, at)).map(|way| [0, 1, 2].map(|k| way[k] - dot(way, normal) * normal[k])).collect();
    let mean = size([0, 1, 2].map(|k| ways.iter().map(|way| way[k]).sum::<f64>() / ways.len() as f64));
    let spread = ways.iter().enumerate().flat_map(|(k, &one)| ways[k + 1..].iter().map(move |&other| size(less(one, other)))).fold(0.0, f64::max);
    !held.is_empty() && (mean <= 2e-3 * side || mean <= LEVER * spread)
}

/// Links, springs and masses are on nodes that can take them, and each node is held once at most.
pub(crate) fn check(file: &File, held: &Held, widest: f64) -> Result<Joined, Refusals> {
    let mut found = Refusals::new();
    let is_used = faces::used(file);
    let mut is_shell = vec![false; file.nodes.len()];
    file.flats.iter().flat_map(|flat| flat.nodes()).for_each(|&node| is_shell[node as usize] = true);
    let mut holder: BTreeMap<u32, String> = BTreeMap::new();
    for (number, tie) in file.ties.iter().enumerate() {
        on_faces(file, &tie.first).into_iter().for_each(|node| { holder.insert(node, format!("tie {}", number)); });
    }
    let mut longest = 0.0f64;
    let holding: BTreeMap<u32, usize> = file.links.iter().enumerate().map(|(number, link)| (link.node, number)).collect();
    for (number, (link, nodes)) in file.links.iter().zip(&held.links).enumerate() {
        let place = Some(file.place(link.node));
        if holding[&link.node] != number {
            found.add("bad-link", place, || format!("the links {} and {} are both at node {}", number, holding[&link.node], link.node));
        }
        if link.has_faces {
            let known: BTreeSet<u32> = file.facets.iter().map(|facet| facet.face).chain(file.flats.iter().map(|flat| file.tags(flat.region).0)).collect();
            if let Some(face) = link.held.iter().find(|face| !known.contains(face)) {
                found.add("bad-link", place, || format!("link {} holds face {}, which the mesh doesn't have", number, face));
            }
        } else if nodes.len() != link.held.len() {
            found.add("bad-link", place, || format!("link {} holds a node twice", number));
        }
        if nodes.contains(&link.node) {
            found.add("bad-link", place, || format!("node {} holds itself", link.node));
        }
        for &node in nodes {
            if holding.contains_key(&node) {
                found.add("held-twice", Some(file.place(node)), || format!("link {} holds node {}, which holds others itself", number, node));
            } else if !is_used[node as usize] {
                found.add("bad-link", Some(file.place(node)), || format!("link {} holds node {}, which is in no element", number, node));
            }
            if let Some(other) = holder.insert(node, format!("link {}", number)) {
                found.add("held-twice", Some(file.place(node)), || format!("node {} is held by {} and by link {}", node, other, number));
            }
            longest = longest.max(size(less(file.place(node), file.place(link.node))));
        }
        // Nodes on a line can turn around it, unless a shell holds the node that holds them.
        let needed = if link.is_rigid && is_shell[link.node as usize] { 1 } else { 2 };
        // A shell's own nodes don't turn against it either.
        let takes_turns = link.is_rigid && nodes.iter().any(|&node| is_shell[node as usize]);
        let spanned = span(&nodes.iter().map(|&node| file.place(node)).collect::<Vec<_>>());
        if spanned < needed && !(takes_turns && !nodes.is_empty()) {
            let what = ["at one place", "on one line"][spanned];
            found.add("loose-link", place, || format!("the {} nodes of link {} are {}, so what it holds can turn", nodes.len(), number, what));
        }
    }
    // A side of a shell turns around itself if all that its nodes hold, and those of the next sides, is on one line along it. Then a wall would stand on a hinge.
    let sides = free_sides(file);
    let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    sides.iter().enumerate().for_each(|(number, side)| side.1.iter().for_each(|&node| at.entry(node).or_default().push(number)));
    let mut normals: BTreeMap<u32, Vec<[f64; 3]>> = BTreeMap::new();
    for flat in &file.flats {
        let corners: Vec<[f64; 3]> = flat.corners().iter().map(|&node| file.place(node)).collect();
        let (one, other) = (less(corners[2], corners[0]), less(corners[corners.len() - 1], corners[1]));
        let normal = [one[1] * other[2] - one[2] * other[1], one[2] * other[0] - one[0] * other[2], one[0] * other[1] - one[1] * other[0]];
        flat.nodes().iter().filter(|node| holding.contains_key(node)).for_each(|&node| normals.entry(node).or_default().push(normal.map(|x| x / size(normal))));
    }
    for (region, nodes) in &sides {
        let Section::Shell { thickness, .. } = file.sections[file.regions[*region as usize].section as usize] else { continue };
        if !nodes.iter().any(|node| holding.contains_key(node)) {
            continue;
        }
        let around = nodes.iter().flat_map(|node| &at[node]).flat_map(|&side| &sides[side].1);
        let links: Vec<usize> = around.filter_map(|node| holding.get(node).copied()).collect::<BTreeSet<usize>>().into_iter().collect();
        let own: Vec<u32> = links.iter().flat_map(|&link| held.links[link].iter().copied()).collect();
        if own.iter().any(|&node| is_shell[node as usize]) || !links.iter().all(|&link| file.links[link].is_rigid) {
            continue;
        }
        let [a, b] = [file.place(nodes[0]), file.place(nodes[1])];
        let (first, way) = (file.place(own[0]), less(b, a));
        let long = size(way);
        let off = |at: [f64; 3]| {
            let to = less(at, first);
            size([way[1] * to[2] - way[2] * to[1], way[2] * to[0] - way[0] * to[2], way[0] * to[1] - way[1] * to[0]]) / long
        };
        if own.iter().all(|&node| off(file.place(node)) < thickness / 4.0) {
            found.add("loose-link", Some(a), || format!("what the nodes {:?} of a shell's side hold is on one line along it, so the wall can turn there", nodes));
        }
        let is_steady = |link: usize| {
            let (node, all) = (file.links[link].node, &held.links[link]);
            is_steady(file.place(node), &normals[&node], long, &all.iter().map(|&node| file.place(node)).collect::<Vec<_>>())
        };
        if !links.into_iter().any(is_steady) {
            found.add("loose-link", Some(a), || format!("each of the nodes {:?} of a shell's side, and of those beside it, holds one row across the shell, so the wall can slide along itself", nodes));
        }
    }
    for (number, spring) in file.springs.iter().enumerate() {
        let is_fine = spring.stiffness.iter().all(|&of| of >= 0.0) && spring.stiffness.iter().any(|&of| of > 0.0) && spring.other != Some(spring.node);
        if !is_fine {
            found.add("bad-spring", Some(file.place(spring.node)), || format!("spring {} has a stiffness of {:?}, from node {} to {:?}", number, spring.stiffness, spring.node, spring.other));
        }
    }
    for &(node, mass) in &file.masses {
        if !(mass > 0.0) {
            found.add("bad-mass", Some(file.place(node)), || format!("the mass at node {} is {}", node, mass));
        }
    }
    found.finish()?;
    Ok(Joined { ties: file.ties.len(), widest, links: file.links.len(), longest, springs: file.springs.len(), masses: file.masses.len() })
}

/// Counts the parts that hang together by nodes, ties, links and springs, and compares with what the file says.
pub(crate) fn parts(file: &File, held: &Held) -> Result<usize, Refusals> {
    let mut leader: Vec<u32> = (0..file.nodes.len() as u32).collect();
    let mut join = |a: u32, b: u32| {
        let (one, other) = (find(&mut leader, a), find(&mut leader, b));
        leader[one.max(other) as usize] = one.min(other);
    };
    let mut all = |nodes: &[u32]| nodes[1..].iter().for_each(|&node| join(nodes[0], node));
    file.tets.iter().for_each(|tet| all(tet));
    file.tets.iter().zip(&file.middles).for_each(|(tet, middles)| middles.iter().for_each(|&middle| all(&[tet[0], middle])));
    file.bricks.iter().for_each(|brick| all(brick.nodes()));
    file.flats.iter().for_each(|flat| all(flat.nodes()));
    file.lines.iter().for_each(|line| {
        all(&line.ends);
        line.middle.iter().for_each(|&middle| all(&[line.ends[0], middle]));
    });
    for (link, nodes) in file.links.iter().zip(&held.links) {
        nodes.iter().for_each(|&node| all(&[link.node, node]));
    }
    file.springs.iter().for_each(|spring| spring.other.iter().for_each(|&other| all(&[spring.node, other])));
    for tie in &file.ties {
        // A side may lie on several bodies, and what is on each of them is glued.
        let [first, second] = [&tie.first, &tie.second].map(|faces| on_faces(file, faces).into_iter().collect::<Vec<u32>>());
        if let (Some(&a), Some(&b)) = (first.first(), second.first()) {
            first.iter().for_each(|&node| all(&[a, node]));
            second.iter().for_each(|&node| all(&[b, node]));
            all(&[a, b]);
        }
    }
    let count = (0..file.nodes.len() as u32).filter(|&node| find(&mut leader, node) == node).count();
    let mut found = Refusals::new();
    if file.parts.is_some_and(|parts| parts as usize != count) {
        // Something of each part but the largest one
        let mut sizes: BTreeMap<u32, usize> = BTreeMap::new();
        (0..file.nodes.len() as u32).for_each(|node| *sizes.entry(find(&mut leader, node)).or_default() += 1);
        let mut order: Vec<(usize, u32)> = sizes.into_iter().map(|(node, size)| (size, node)).collect();
        order.sort_unstable_by_key(|&(size, node)| (std::cmp::Reverse(size), node));
        for &(size, node) in order.iter().skip(1).chain(order.first().filter(|_| count == 1)) {
            let detail = || format!("a part of {} nodes hangs together, of {} such parts in all, and the geometry has {}", size, count, file.parts.unwrap_or(0));
            found.add("wrong-parts", Some(file.place(node)), detail);
        }
    }
    found.finish()?;
    Ok(count)
}

/// Where the thin elements at links are once they start a quarter of their length away from the joint. Nothing else moves. Nodes are at a joint if they hold something, or
/// if they are on a free side of a shell element with another node that does: along an edge, the nodes between them have nothing left to hold if the solid's are further apart.
pub(crate) struct Drawn {
    is_joined: Vec<bool>,
}

impl Drawn {
    pub fn of(file: &File) -> Drawn {
        let mut is_holding = vec![false; file.nodes.len()];
        file.links.iter().for_each(|link| is_holding[link.node as usize] = true);
        let mut is_joined = is_holding.clone();
        for (_, nodes) in free_sides(file).into_iter().filter(|side| side.1.iter().any(|&node| is_holding[node as usize])) {
            nodes.iter().for_each(|&node| is_joined[node as usize] = true);
        }
        Drawn { is_joined }
    }

    pub fn is_joined(&self, node: u32) -> bool {
        self.is_joined[node as usize]
    }

    /// The places of nodes of an element whose corners are `corners`, and names for them, which are new ones for those that moved
    pub fn places<const K: usize>(&self, file: &File, corners: &[u32], nodes: [u32; K], who: u32) -> ([u32; K], [Point; K]) {
        let at = |node: u32| file.nodes[node as usize];
        let stay: Vec<u32> = corners.iter().copied().filter(|&node| !self.is_joined(node)).collect();
        let to = if stay.is_empty() { corners } else { &stay[..] };
        let sum = to.iter().fold([0i64; 3], |sum, &node| [sum[0] + at(node).x(), sum[1] + at(node).y(), sum[2] + at(node).z()]);
        let count = to.len() as i64;
        let moved = |node: u32| {
            let p = [at(node).x(), at(node).y(), at(node).z()];
            let [x, y, z] = [0, 1, 2].map(|k: usize| p[k] + (sum[k] - count * p[k]) / (4 * count));
            Point::new(x, y, z).unwrap_or(at(node))
        };
        let names = [0; K].map(|_: u32| 0);
        let mut made = (names, nodes.map(at));
        for k in 0..K {
            let is_moved = self.is_joined(nodes[k]);
            made.0[k] = if is_moved { NONE - (8 * who + k as u32) } else { nodes[k] };
            if is_moved {
                made.1[k] = moved(nodes[k]);
            }
        }
        made
    }
}

/// Shells and beams share no nodes with solids. Those don't turn, so what shares them would hang on hinges.
pub(crate) fn check_hinges(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let mut is_solid = vec![false; file.nodes.len()];
    (0..file.region.len()).flat_map(|element| file.corners(element)).for_each(|&node| is_solid[node as usize] = true);
    let mut is_met = BTreeSet::new();
    let thin = file.flats.iter().map(|flat| (flat.number, flat.corners())).chain(file.lines.iter().map(|line| (line.number, &line.ends[..])));
    for (number, corners) in thin {
        for &node in corners.iter().filter(|&&node| is_solid[node as usize]) {
            if is_met.insert(node) {
                found.add("hinge", Some(file.place(node)), || format!("element {} shares node {} with a solid element, and can turn there", number, node));
            }
        }
    }
    found.finish()
}

/// Shells and beams are outside of the solids, and touch them only where a link holds them.
pub(crate) fn check_between(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let drawn = Drawn::of(file);
    let mut middles: BTreeMap<[u32; 2], u32> = BTreeMap::new();
    if file.is_second_order() {
        let mut add = |corners: &[u32], edges: &[[usize; 2]], between: &[u32]| {
            edges.iter().zip(between).for_each(|(&[a, b], &middle)| { middles.insert([corners[a].min(corners[b]), corners[a].max(corners[b])], middle); });
        };
        file.tets.iter().zip(&file.middles).for_each(|(tet, between)| add(tet, &EDGES, between));
        file.bricks.iter().for_each(|brick| add(brick.corners(), bricks::edges_of(brick), brick.middles()));
    }
    // Flat triangles through all nodes of the outer facets
    let mut walls: Vec<Triangle> = Vec::new();
    let points = |nodes: [u32; 3]| nodes.map(|node| file.nodes[node as usize]);
    let mut around = Vec::new();
    for (facet, corners) in file.panels().into_iter().filter(|(facet, _)| facet.is_outside()) {
        let count = corners.len();
        let between: Vec<u32> = (0..count).filter_map(|k| {
            let (a, b) = (corners[k], corners[(k + 1) % count]);
            middles.get(&[a.min(b), a.max(b)]).copied()
        }).collect();
        for nodes in bend::cut(corners, &between) {
            walls.push(Triangle { nodes, points: points(nodes) });
            around.push((points(nodes), facet.front.is_none()));
        }
    }
    let tree = Tree::new(&walls.iter().map(|wall| Bounds::of(&wall.points)).collect::<Vec<_>>());
    // An element, its corners, and a triangle or a line of it
    let mut look = |number: u32, corners: &[u32], nodes: &[u32]| {
        let has_link = corners.iter().any(|&node| drawn.is_joined(node));
        let mut near = Vec::new();
        tree.touching(&Bounds::of(&nodes.iter().map(|&node| file.nodes[node as usize]).collect::<Vec<_>>()), |wall| near.push(wall as usize));
        for wall in near.into_iter().map(|wall| &walls[wall]) {
            let is_apart = |is_drawn: bool| match *nodes {
                [a, b, c] => {
                    let (nodes, points) = if is_drawn { drawn.places(file, corners, [a, b, c], 0) } else { ([a, b, c], points([a, b, c])) };
                    !meet(&Triangle { nodes, points }, wall)
                }
                _ => {
                    let ends = [nodes[0], nodes[1]];
                    let (nodes, points) = if is_drawn { drawn.places(file, corners, ends, 0) } else { (ends, ends.map(|node| file.nodes[node as usize])) };
                    !pierces(nodes, points, wall)
                }
            };
            if !is_apart(false) && !(has_link && is_apart(true)) {
                let detail = || format!("element {} meets the surface of a solid at the nodes {:?}, and no link holds it there", number, wall.nodes);
                found.add("solid-pierced", Some(file.middle(nodes)), detail);
            }
        }
    };
    for flat in &file.flats {
        bend::pieces(flat).iter().for_each(|nodes| look(flat.number, flat.corners(), nodes));
    }
    for line in &file.lines {
        match line.middle {
            Some(middle) => [[line.ends[0], middle], [middle, line.ends[1]]].iter().for_each(|nodes| look(line.number, &line.ends, nodes)),
            None => look(line.number, &line.ends, &line.ends),
        }
    }
    found.finish()?;

    // Nothing crosses, so each part is outside as a whole if one place of it is. Parts end where a link holds something.
    let mut found = Refusals::new();
    let around = Around::new(around);
    let mut leader: Vec<u32> = (0..file.nodes.len() as u32).collect();
    let elements: Vec<(u32, &[u32])> = file.flats.iter().map(|flat| (flat.number, flat.corners())).chain(file.lines.iter().map(|line| (line.number, &line.ends[..]))).collect();
    let free = |corners: &[u32]| corners.iter().copied().filter(|&node| !drawn.is_joined(node)).collect::<Vec<u32>>();
    for (_, corners) in &elements {
        for pair in free(corners).windows(2) {
            let (one, other) = (find(&mut leader, pair[0]), find(&mut leader, pair[1]));
            leader[one.max(other) as usize] = one.min(other);
        }
    }
    let mut is_seen = vec![false; file.nodes.len()];
    for (number, corners) in elements {
        let start = match free(corners).first() {
            Some(&node) => {
                if std::mem::replace(&mut is_seen[find(&mut leader, node) as usize], true) {
                    continue;
                }
                file.nodes[node as usize]
            }
            None => {
                let (_, [p, q]) = drawn.places(file, corners, [corners[0], corners[1]], 0);
                Point::new((p.x() + q.x()) / 2, (p.y() + q.y()) / 2, (p.z() + q.z()) / 2).unwrap_or(p)
            }
        };
        match around.turns(start, &|_| true) {
            Some(0) => {}
            turns => found.add("inside-solid", Some(file.middle(corners)), || {
                format!("element {} is inside of a solid{}", number, if turns.is_none() { ", or nothing shows that it isn't" } else { "" })
            }),
        }
    }
    found.finish()
}
