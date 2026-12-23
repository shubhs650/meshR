//! crates: exact samples meshcheck
//! build: release
//! Random small meshes and pairs of triangles, judged by the checker and a second time, slowly, straight from the
//! definitions.

use std::collections::{BTreeMap, BTreeSet};
use std::thread;

use exact::Point;
use meshcheck::{Bounds, Tree, Triangle, check, meet};
use samples::{Draft, Random};

// The definitions again, on small coordinates, in fractions

/// x, y, z and what to divide them by, which is positive
type Exact = [i128; 4];

fn reduced(point: Exact) -> Exact {
    let gcd = point.iter().fold(0i128, |mut a, &b| {
        let mut b = b.abs();
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a
    });
    point.map(|c| c / gcd)
}

/// The part of a convex polygon where `normal * point >= offset`
fn clipped(polygon: &[Exact], normal: [i128; 3], offset: i128) -> Vec<Exact> {
    let height = |p: &Exact| normal[0] * p[0] + normal[1] * p[1] + normal[2] * p[2] - offset * p[3];
    let mut kept = Vec::new();
    for (k, p) in polygon.iter().enumerate() {
        let q = &polygon[(k + 1) % polygon.len()];
        let (at_p, at_q) = (height(p), height(q));
        if at_p >= 0 {
            kept.push(*p);
        }
        if (at_p > 0 && at_q < 0) || (at_p < 0 && at_q > 0) {
            kept.push(reduced([0, 1, 2, 3].map(|c| p[c] * at_q.abs() + q[c] * at_p.abs())));
        }
    }
    kept
}

type Small = [i128; 3];

fn minus(a: Small, b: Small) -> Small {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn times(a: Small, b: Small) -> i128 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Small, b: Small) -> Small {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn small(point: [i64; 3]) -> Small {
    point.map(|c| c as i128)
}

/// Whether the triangles have a point in common that isn't on the point or segment between the nodes they share
fn meet_slowly(one: [u32; 3], other: [u32; 3], nodes: &[[i64; 3]]) -> bool {
    let shared: Vec<Small> = one.iter().filter(|n| other.contains(n)).map(|&n| small(nodes[n as usize])).collect();
    if shared.len() == 3 {
        return true;
    }
    let mut left: Vec<Exact> = one.iter().map(|&n| { let [x, y, z] = small(nodes[n as usize]); [x, y, z, 1] }).collect();
    let [a, b, c] = other.map(|n| small(nodes[n as usize]));
    let normal = cross(minus(b, a), minus(c, a));
    left = clipped(&left, normal, times(normal, a));
    left = clipped(&left, normal.map(|c| -c), -times(normal, a));
    for (p, q) in [(a, b), (b, c), (c, a)] {
        let inward = cross(normal, minus(q, p));
        left = clipped(&left, inward, times(inward, p));
    }
    // A corner of what is left that isn't between the shared nodes
    left.iter().any(|&[x, y, z, by]| match &shared[..] {
        [] => true,
        [v] => [x, y, z] != v.map(|c| c * by),
        [v, w, ..] => {
            let along = minus(*w, *v);
            cross(minus([x, y, z], v.map(|c| c * by)), along) != [0; 3]
        }
    })
}

fn triangles_meet_as_defined(random: &mut Random, rounds: usize) -> [usize; 6] {
    let mut seen = [0; 6];
    for round in 0..rounds {
        let most = [1, 2, 3, 6][round % 4];
        let nodes: Vec<[i64; 3]> = (0..6)
            .map(|_| {
                let flat = if round % 5 == 0 { 0 } else { most };
                [random.around(most), random.around(most), random.around(flat)]
            })
            .collect();
        if (0..6).any(|k| (0..k).any(|j| nodes[j] == nodes[k])) {
            continue;
        }
        let shared = round / 20 % 3;
        let one = [0, 1, 2];
        let start = random.below(3);
        let mut other = [0, 1, 2].map(|k| if k < shared { (start + k) as u32 % 3 } else { 3 + k as u32 });
        other.rotate_left(random.below(3));
        if random.below(2) == 0 {
            other.swap(0, 1);
        }
        let triangle = |numbers: [u32; 3]| Triangle {
            nodes: numbers,
            points: numbers.map(|n| { let [x, y, z] = nodes[n as usize]; Point::new(x, y, z).unwrap() }),
        };
        let is_flat = |numbers: [u32; 3]| {
            let [a, b, c] = numbers.map(|n| small(nodes[n as usize]));
            cross(minus(b, a), minus(c, a)) == [0; 3]
        };
        if is_flat(one) || is_flat(other) {
            continue;
        }
        let expected = meet_slowly(one, other, &nodes);
        assert_eq!(meet_slowly(other, one, &nodes), expected);
        assert_eq!(meet(&triangle(one), &triangle(other)), expected, "{:?} {:?} of {:?}", one, other, nodes);
        assert_eq!(meet(&triangle(other), &triangle(one)), expected);
        seen[2 * shared + expected as usize] += 1;
    }
    seen
}

/// Valid by definition: positive elements, and any two of them meet in what their common nodes span
fn is_valid_slowly(draft: &Draft) -> bool {
    let six_volumes = |[a, b, c, d]: [Small; 4]| times(cross(minus(b, a), minus(c, a)), minus(d, a));
    let corners = |tet: [u32; 4]| tet.map(|node| small(draft.nodes[node as usize]));
    if draft.tets.iter().any(|(_, tet)| six_volumes(corners(*tet)) <= 0) {
        return false;
    }
    if draft.nodes.iter().collect::<BTreeSet<_>>().len() < draft.nodes.len() {
        return false;
    }
    let parts = |[a, b, c, d]: [u32; 4]| [[b, c, d], [a, c, d], [a, b, d], [a, b, c]];
    let holds = |tet: [u32; 4], node: u32| {
        let point = small(draft.nodes[node as usize]);
        (0..4).all(|k| { let mut all = corners(tet); all[k] = point; six_volumes(all) > 0 })
    };
    let range = |tet: [u32; 4], k: usize| {
        let all = corners(tet).map(|corner| corner[k]);
        (*all.iter().min().unwrap(), *all.iter().max().unwrap())
    };
    for (number, &(_, one)) in draft.tets.iter().enumerate() {
        for &(_, other) in &draft.tets[..number] {
            if (0..3).any(|k| range(one, k).1 < range(other, k).0 || range(other, k).1 < range(one, k).0) {
                continue;
            }
            if one.iter().any(|&node| holds(other, node)) || other.iter().any(|&node| holds(one, node)) {
                return false;
            }
            for face in parts(one) {
                for beside in parts(other) {
                    // A face that they share is fine if they are on its two sides, and nothing else would notice if not.
                    if face.iter().all(|node| beside.contains(node)) {
                        let top = |tet: [u32; 4]| *tet.iter().find(|node| !face.contains(node)).unwrap();
                        let side = |node: u32| {
                            let [a, b, c] = face.map(|node| small(draft.nodes[node as usize]));
                            six_volumes([a, b, c, small(draft.nodes[node as usize])]) > 0
                        };
                        if side(top(one)) == side(top(other)) {
                            return false;
                        }
                    } else if meet_slowly(face, beside, &draft.nodes) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn random_meshes_are_judged_as_defined(random: &mut Random, rounds: usize) -> ([usize; 2], BTreeMap<&'static str, usize>) {
    let lattice = |n: i64, size: i64| {
        let mut draft = Draft::plain(Vec::new(), Vec::new(), 1);
        let place = |[i, j, k]: [i64; 3]| (((i * (n + 1)) + j) * (n + 1) + k) as u32;
        for i in 0..=n { for j in 0..=n { for k in 0..=n { draft.nodes.push([i, j, k].map(|c| c * size)); } } }
        for i in 0..n { for j in 0..n { for k in 0..n {
            for ([a, b, c], is_even) in [([0, 1, 2], true), ([1, 2, 0], true), ([2, 0, 1], true), ([0, 2, 1], false), ([2, 1, 0], false), ([1, 0, 2], false)] {
                let mut corner = [i, j, k];
                let mut tet = [place(corner); 4];
                for (step, axis) in [a, b, c].into_iter().enumerate() {
                    corner[axis] += 1;
                    tet[step + 1] = place(corner);
                }
                if !is_even { tet.swap(0, 1); }
                draft.tets.push((0, tet));
            }
        } } }
        draft
    };
    let (large, tiny) = (lattice(2, 4), lattice(1, 1));
    let mut seen = [0; 2];
    let mut reasons = BTreeMap::new();
    for round in 0..rounds {
        let mut draft = large.clone();
        match round % 4 {
            // Nodes go astray, and some elements are missing.
            0 | 1 => {
                for _ in 0..1 + random.below(3) {
                    let node = random.below(draft.nodes.len());
                    for c in draft.nodes[node].iter_mut() { *c += random.around(3); }
                }
                for _ in 0..random.below(30) * (round % 2) {
                    draft.tets.remove(random.below(draft.tets.len()));
                }
            }
            // A second body, somewhere, with a part of the first one missing
            2 => {
                let shift = [0, 1, 2].map(|_| 3 + random.around(7));
                let count = draft.nodes.len() as u32;
                for _ in 0..random.below(47) {
                    draft.tets.remove(random.below(draft.tets.len()));
                }
                draft.nodes.extend(tiny.nodes.iter().map(|node| [0, 1, 2].map(|k| node[k] + shift[k])));
                draft.tets.extend(tiny.tets.iter().map(|(_, tet)| (1, tet.map(|node| node + count))));
                draft.regions = vec![0, 1];
            }
            // A new element on any four nodes, turned to be positive if it isn't flat
            _ => {
                for _ in 0..random.below(47) {
                    draft.tets.remove(random.below(draft.tets.len()));
                }
                let mut tet = [0u32; 4];
                for k in 0..4 { tet[k] = random.below(draft.nodes.len()) as u32; }
                let [a, b, c, d] = tet.map(|node| small(draft.nodes[node as usize]));
                if times(cross(minus(b, a), minus(c, a)), minus(d, a)) < 0 { tet.swap(0, 1); }
                draft.tets.push((0, tet));
            }
        }
        // Only the nodes in use
        let mut used: Vec<u32> = draft.tets.iter().flat_map(|(_, tet)| tet.iter().copied()).collect();
        used.sort_unstable();
        used.dedup();
        draft.nodes = used.iter().map(|&node| draft.nodes[node as usize]).collect();
        for (_, tet) in draft.tets.iter_mut() {
            *tet = tet.map(|node| used.binary_search(&node).unwrap() as u32);
        }
        draft.close();

        let expected = is_valid_slowly(&draft);
        let actual = match check(draft.text().as_bytes()) { Ok(_) => "valid", Err(found) => found.first[0].reason };
        assert_eq!(actual == "valid", expected, "round {}: {}\n{}", round, actual, draft.text());
        seen[expected as usize] += 1;
        *reasons.entry(actual).or_insert(0) += 1;
    }
    (seen, reasons)
}

/// The tree finds each pair once, and all of them.
fn boxes_are_paired(random: &mut Random) -> usize {
    let mut pairs = 0;
    for count in 0..300 {
        // From crowded to sparse, and as large as the grid
        let (most, unit) = [(4, 1), (40, 1), (1 << 20, 1), (1 << 20, 1 << 19)][count % 4];
        let point = |random: &mut Random| [0, 1, 2].map(|_| unit * random.around(most));
        let boxes: Vec<Bounds> = (0..count)
            .map(|_| {
                let (low, size) = (point(random), point(random));
                let high = [0, 1, 2].map(|k| low[k] + size[k].abs() / 2);
                let points = [low, high].map(|[x, y, z]| Point::new(x, y, z).unwrap());
                Bounds::of(&points)
            })
            .collect();
        let mut found = Vec::new();
        Tree::new(&boxes).pairs(|one, other| found.push((one, other)));
        found.sort_unstable();
        let apart = |a: &Bounds, b: &Bounds| (0..3).any(|k| a.high[k] < b.low[k] || b.high[k] < a.low[k]);
        let mut expected = Vec::new();
        for one in 0..count {
            for other in one + 1..count {
                if !apart(&boxes[one], &boxes[other]) {
                    expected.push((one as u32, other as u32));
                }
            }
        }
        assert_eq!(found, expected);
        pairs += found.len();
    }
    pairs
}

const THREADS: u64 = 4;

fn main() {
    let work = |seed| {
        let mut random = Random(0x6d65_7368_5200_0001 + seed);
        assert!(boxes_are_paired(&mut random) > 1000);
        (triangles_meet_as_defined(&mut random, 50_000), random_meshes_are_judged_as_defined(&mut random, 1500))
    };
    let threads: Vec<_> = (0..THREADS).map(|seed| thread::spawn(move || work(seed))).collect();
    let (mut pairs, mut meshes, mut reasons) = ([0; 6], [0; 2], BTreeMap::new());
    for thread in threads {
        // A panic ends the whole program, so there is no error to handle.
        let Ok((some_pairs, (some_meshes, some_reasons))) = thread.join() else { unreachable!() };
        for (sum, count) in pairs.iter_mut().zip(some_pairs) { *sum += count; }
        for (sum, count) in meshes.iter_mut().zip(some_meshes) { *sum += count; }
        for (reason, count) in some_reasons { *reasons.entry(reason).or_insert(0) += count; }
    }
    // Each case has to come up often for the comparison to mean something.
    assert!(pairs.iter().all(|&count| count > 1000), "{:?}", pairs);
    assert!(meshes.iter().all(|&count| count > 500), "{:?}", meshes);
    println!("meshcheck by definition: ok");
    println!("  pairs of triangles with 0, 1 and 2 shared nodes, apart and meeting: {:?}", pairs);
    println!("  random meshes: {} broken, {} valid, by reason {:?}", meshes[0], meshes[1], reasons);
}
