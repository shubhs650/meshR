//! The elements one by one, and how their faces fit together and to the facets.

use exact::orient;

use crate::file::File;
use crate::refusal::Refusals;

/// The faces of a tetrahedron, as places among its nodes. If it is positive, they turn counterclockwise from outside.
pub(crate) const FACES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];

/// Each tetrahedron has four different nodes and positive volume.
pub(crate) fn check_elements(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    for (number, tet) in file.tets.iter().enumerate() {
        let [a, b, c, d] = *tet;
        if a == b || a == c || a == d || b == c || b == d || c == d {
            let detail = || format!("element {} has nodes {}, {}, {} and {}", number, a, b, c, d);
            found.add("repeated-node", Some(file.place(a)), detail);
            continue;
        }
        let sign = orient(at(file, a), at(file, b), at(file, c), at(file, d));
        if sign <= 0 {
            let (reason, how) = if sign < 0 { ("inverted-element", "negative") } else { ("flat-element", "no") };
            found.add(reason, Some(file.middle(tet)), || format!("element {} has {} volume", number, how));
        }
    }
    found.finish()
}

fn at(file: &File, node: u32) -> exact::Point {
    file.nodes[node as usize]
}

/// Each node belongs to an element, and no two are in one place.
pub(crate) fn check_nodes(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let mut is_used = vec![false; file.nodes.len()];
    for &node in file.tets.iter().flatten().chain(file.middles.iter().flatten()).chain(file.bricks.iter().flat_map(|brick| brick.nodes())) {
        is_used[node as usize] = true;
    }
    for &node in file.flats.iter().flat_map(|flat| flat.nodes()).chain(file.lines.iter().flat_map(|line| line.ends.iter().chain(&line.middle))) {
        is_used[node as usize] = true;
    }
    for (node, &is_used) in is_used.iter().enumerate() {
        if !is_used {
            found.add("unused-node", Some(file.place(node as u32)), || format!("node {} is in no element", node));
        }
    }
    let mut order: Vec<u32> = (0..file.nodes.len() as u32).collect();
    order.sort_unstable_by_key(|&node| (at(file, node), node));
    for pair in order.windows(2) {
        if at(file, pair[0]) == at(file, pair[1]) {
            let detail = || format!("nodes {} and {} are in one place", pair[0], pair[1]);
            found.add("coincident-nodes", Some(file.place(pair[0])), detail);
        }
    }
    found.finish()
}

/// One triangle as an element or a facet has it. The nodes are in increasing order.
#[derive(Clone, Copy)]
struct Use {
    middle: u32,
    high: u32,
    /// The element, or the facet's number after all elements
    owner: u32,
    /// Whether the owner's own order, or that of the face that points out of it, is an even permutation of this one
    is_even: bool,
}

pub(crate) fn sorted([a, b, c]: [u32; 3]) -> ([u32; 3], bool) {
    let (a, b, even) = if a < b { (a, b, true) } else { (b, a, false) };
    let (b, c, even) = if b < c { (b, c, even) } else { (c, b, !even) };
    let (a, b, even) = if a < b { (a, b, even) } else { (b, a, !even) };
    ([a, b, c], even)
}

/// Every triangle in the file, in groups by the smallest node. `starts[n]..starts[n + 1]` are those of node `n`.
fn triangles(file: &File) -> (Vec<usize>, Vec<Use>) {
    let elements = file.tets.iter().enumerate().flat_map(|(number, tet)| {
        FACES.iter().map(move |face| (number as u32, face.map(|k| tet[k])))
    });
    let facets = file.facets.iter().enumerate().map(|(number, facet)| ((file.tets.len() + number) as u32, facet.nodes));

    let mut starts = vec![0usize; file.nodes.len() + 2];
    for (_, nodes) in elements.clone().chain(facets.clone()) {
        starts[sorted(nodes).0[0] as usize + 2] += 1;
    }
    for node in 2..starts.len() {
        starts[node] += starts[node - 1];
    }
    let mut uses = vec![Use { middle: 0, high: 0, owner: 0, is_even: false }; starts[file.nodes.len() + 1]];
    for (owner, nodes) in elements.chain(facets) {
        let ([low, middle, high], is_even) = sorted(nodes);
        let next = &mut starts[low as usize + 1];
        uses[*next] = Use { middle, high, owner, is_even };
        *next += 1;
    }
    starts.pop();
    (starts, uses)
}

/// Faces match each other and the facets.
pub(crate) fn check_faces(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let (starts, mut uses) = triangles(file);
    let mut owners = Vec::new();
    for low in 0..file.nodes.len() {
        let group = &mut uses[starts[low]..starts[low + 1]];
        group.sort_unstable_by_key(|entry| (entry.middle, entry.high, entry.owner));
        let mut rest: &[Use] = group;
        while let Some(&first) = rest.first() {
            let is_same = |entry: &&Use| entry.middle == first.middle && entry.high == first.high;
            let (all, others) = rest.split_at(rest.iter().take_while(is_same).count());
            rest = others;
            owners.clear();
            owners.extend(all.iter().map(|entry| Owner { number: entry.owner, is_even: entry.is_even }));
            check_face(file, &[low as u32, first.middle, first.high], &owners, &mut found);
        }
    }
    found.finish()
}

fn body_name(body: Option<u32>) -> String {
    body.map_or("the outside".to_string(), |body| format!("body {}", body))
}

/// An element or a facet that has a face
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Owner {
    /// Of the element, or of the facet after all elements
    pub number: u32,
    /// Whether it turns the face the same way as the others that say so, seen from outside of the element or from the front of the facet
    pub is_even: bool,
}

/// `owners` are all elements and then all facets with this face.
pub(crate) fn check_face(file: &File, nodes: &[u32], owners: &[Owner], found: &mut Refusals) {
    let count = file.region.len();
    let (elements, facets) = owners.split_at(owners.iter().take_while(|owner| (owner.number as usize) < count).count());
    let place = Some(file.middle(nodes));
    let shown = || format!("the face with the nodes {:?}", nodes);
    let corners = |owner: &Owner| {
        let number = owner.number as usize;
        let mut all = if file.bricks.is_empty() { file.tets[number].to_vec() } else { file.bricks[number].corners().to_vec() };
        all.sort_unstable();
        all
    };
    for (k, one) in elements.iter().enumerate() {
        for other in &elements[..k] {
            if one.is_even == other.is_even && corners(one) == corners(other) {
                let detail = || format!("elements {} and {} have the same nodes", other.number, one.number);
                return found.add("duplicate-element", place, detail);
            }
        }
    }
    if elements.len() > 2 {
        let owners: Vec<String> = elements.iter().map(|entry| entry.number.to_string()).collect();
        let detail = || format!("{} is in {} elements: {}", shown(), elements.len(), owners.join(", "));
        return found.add("crowded-face", place, detail);
    }
    if let [one, other] = elements {
        if one.is_even == other.is_even {
            let detail = || format!("elements {} and {} are on the same side of {}", one.number, other.number, shown());
            return found.add("overlapping-elements", place, detail);
        }
    }

    // An element lies behind its own outward face.
    let behind = |is_even| {
        elements.iter().find(|entry| entry.is_even == is_even).map(|entry| file.body(entry.number as usize))
    };
    let [facet, more @ ..] = facets else {
        let (front, back) = (behind(false), behind(true));
        if front == back {
            return;
        }
        let reason = if elements.len() == 2 { "interface-without-facet" } else { "face-without-facet" };
        let detail = || format!("{} is between {} and {}, and is no facet", shown(), body_name(front), body_name(back));
        return found.add(reason, place, detail);
    };
    let number = facet.number as usize - count;
    let its_own = &file.facets[file.outlines.get(number).map_or(number, |outline| outline.facet as usize)];
    if !more.is_empty() {
        return found.add("duplicate-facet", place, || format!("{} is in {} facets", shown(), facets.len()));
    }
    if elements.is_empty() {
        return found.add("facet-without-face", place, || format!("facet {} is no element's face", number));
    }
    let stated = (its_own.front, its_own.back);
    let actual = (behind(!facet.is_even), behind(facet.is_even));
    if stated == actual {
        return;
    }
    let reason = if stated == (actual.1, actual.0) {
        "facet-reversed"
    } else if (stated.0.is_none() && actual.0.is_some()) || (stated.1.is_none() && actual.1.is_some()) {
        "facet-inside"
    } else {
        "facet-wrong-body"
    };
    found.add(reason, place, || {
        let [front, back, is_front, is_back] = [stated.0, stated.1, actual.0, actual.1].map(body_name);
        format!("facet {} says {} in front and {} behind, but there are {} and {}", number, front, back, is_front, is_back)
    });
}

/// The boundary is closed. Returns one facet of each of its pieces, which are connected through edges with two facets, and for each outer
/// facet that of its piece.
pub(crate) fn boundary_pieces(file: &File) -> Result<(Vec<u32>, Vec<u32>), Refusals> {
    let mut edges: Vec<(u32, u32, u32, bool)> = Vec::new();
    for (number, facet) in file.facets.iter().enumerate().filter(|(_, facet)| facet.is_outside()) {
        // Seen from the outside, whichever side that is
        let is_front = facet.front.is_none();
        for k in 0..3 {
            let (from, to) = (facet.nodes[k], facet.nodes[(k + 1) % 3]);
            edges.push((from.min(to), from.max(to), number as u32, (from < to) == is_front));
        }
    }
    edges.sort_unstable();

    let mut found = Refusals::new();
    let mut leader: Vec<u32> = (0..file.facets.len() as u32).collect();
    let mut rest = &edges[..];
    while let Some(&(low, high, first, _)) = rest.first() {
        let (all, others) = rest.split_at(rest.iter().take_while(|edge| edge.0 == low && edge.1 == high).count());
        rest = others;
        let forward = all.iter().filter(|edge| edge.3).count();
        if 2 * forward != all.len() {
            found.add("open-boundary", Some(file.middle(&[low, high])), || {
                format!("the boundary passes the edge {}-{} {} times forward and {} back", low, high, forward, all.len() - forward)
            });
        }
        if all.len() == 2 {
            let (one, other) = (find(&mut leader, first), find(&mut leader, all[1].2));
            leader[one.max(other) as usize] = one.min(other);
        }
    }
    found.finish()?;
    let piece_of: Vec<u32> = (0..file.facets.len() as u32).map(|number| find(&mut leader, number)).collect();
    let is_first = |&number: &u32| piece_of[number as usize] == number && file.facets[number as usize].is_outside();
    let pieces = (0..file.facets.len() as u32).filter(is_first).collect();
    Ok((pieces, piece_of))
}

pub(crate) fn find(leader: &mut [u32], mut number: u32) -> u32 {
    while leader[number as usize] != number {
        let up = leader[leader[number as usize] as usize];
        leader[number as usize] = up;
        number = up;
    }
    number
}
