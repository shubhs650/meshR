//! crates: exact fault arena geom_api geom_analytic mesh_core skin io samples tet_rules meshcheck
//! build: release
//! Curved elements and facets, judged by the checker and a second time by looking at many points.

use std::collections::BTreeMap;

use meshcheck::{CurvedTriangle, check, shown_apart};
use samples::{Draft, Random};

type Vector = [f64; 3];

fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

fn float(a: [i64; 3]) -> Vector {
    a.map(|at| at as f64)
}

// Facets, by the usual shape functions

/// The point for the second and third barycentric coordinate, and how it changes with them
fn on(t: &CurvedTriangle, [u, v]: [f64; 2]) -> [Vector; 3] {
    let w = 1.0 - u - v;
    let nodes = [t.corners[0], t.corners[1], t.corners[2], t.middles[0], t.middles[1], t.middles[2]].map(float);
    let mix = |weights: [f64; 6]| [0, 1, 2].map(|x| (0..6).map(|k| weights[k] * nodes[k][x]).sum::<f64>());
    [
        mix([w * (2.0 * w - 1.0), u * (2.0 * u - 1.0), v * (2.0 * v - 1.0), 4.0 * w * u, 4.0 * u * v, 4.0 * v * w]),
        mix([1.0 - 4.0 * w, 4.0 * u - 1.0, 0.0, 4.0 * (w - u), 4.0 * v, -4.0 * v]),
        mix([1.0 - 4.0 * w, 0.0, 4.0 * v - 1.0, -4.0 * u, 4.0 * u, 4.0 * (w - v)]),
    ]
}

/// How far a point of the triangle is from the corners that are shared, or the side between them, in barycentric coordinates
fn from_shared(t: &CurvedTriangle, other: &CurvedTriangle, [u, v]: [f64; 2]) -> f64 {
    let l = [1.0 - u - v, u, v];
    let is_shared = t.nodes.map(|node| other.nodes.contains(&node));
    let count = is_shared.iter().filter(|&&shared| shared).count();
    if count == 0 { 1.0 } else { (0..3).filter(|&k| !is_shared[k]).map(|k| l[k]).sum() }
}

/// Where two curved triangles cross away from what they share, found from a start near it
fn crossing(p: &CurvedTriangle, q: &CurvedTriangle, mut at: [f64; 4]) -> bool {
    let size = length(sub(float(p.corners[0]), float(p.corners[1])));
    for _ in 0..30 {
        let ([x, xu, xv], [y, yu, yv]) = (on(p, [at[0], at[1]]), on(q, [at[2], at[3]]));
        let away = sub(y, x);
        if length(away) < 1e-9 * size {
            let is_inside = |u: f64, v: f64| u > -1e-6 && v > -1e-6 && u + v < 1.0 + 1e-6;
            return is_inside(at[0], at[1])
                && is_inside(at[2], at[3])
                && from_shared(p, q, [at[0], at[1]]) > 0.01
                && from_shared(q, p, [at[2], at[3]]) > 0.01;
        }
        // The shortest step that closes the gap: J J^T z = gap, step = J^T z
        let ways = [xu, xv, yu.map(|c| -c), yv.map(|c| -c)];
        let rows = [0, 1, 2].map(|i| [0, 1, 2].map(|j| ways.iter().map(|way| way[i] * way[j]).sum::<f64>()));
        let whole = dot(rows[0], cross(rows[1], rows[2]));
        if whole.abs() < 1e-12 * length(rows[0]) * length(rows[1]) * length(rows[2]) {
            return false;
        }
        let part = [cross(rows[1], rows[2]), cross(rows[2], rows[0]), cross(rows[0], rows[1])];
        let z = [0, 1, 2].map(|x| (0..3).map(|k| part[k][x] * away[k]).sum::<f64>() / whole);
        for (k, way) in ways.iter().enumerate() {
            at[k] += dot(*way, z);
        }
    }
    false
}

/// The corners of small flat triangles all over the curved one, by their parameters
fn pieces(fine: usize) -> Vec<[[f64; 2]; 3]> {
    let at = |i: usize, j: usize| [i as f64 / fine as f64, j as f64 / fine as f64];
    let mut all = Vec::new();
    for i in 0..fine {
        for j in 0..fine - i {
            all.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
            if i + j + 1 < fine {
                all.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
    }
    all
}

/// Where the segment meets the flat triangle: how far along it, and the second and third barycentric coordinate
fn hit([p, q]: [Vector; 2], [a, b, c]: [Vector; 3]) -> Option<[f64; 3]> {
    let (way, u, v) = (sub(q, p), sub(b, a), sub(c, a));
    let normal = cross(u, v);
    let whole = -dot(way, normal);
    if whole == 0.0 {
        return None;
    }
    let from = sub(p, a);
    let along = dot(from, normal) / whole;
    let turned = cross(from, way);
    let (s, t) = (dot(v, turned) / whole, -dot(u, turned) / whole);
    if along >= 0.0 && along <= 1.0 && s >= 0.0 && t >= 0.0 && s + t <= 1.0 { Some([along, s, t]) } else { None }
}

/// Whether two curved triangles surely cross away from what they share
fn cross_somewhere(p: &CurvedTriangle, q: &CurvedTriangle, pieces: &[[[f64; 2]; 3]]) -> bool {
    let places = |t: &CurvedTriangle| -> Vec<[Vector; 3]> { pieces.iter().map(|piece| piece.map(|at| on(t, at)[0])).collect() };
    let (at_p, at_q) = (places(p), places(q));
    let mix = |a: [f64; 2], b: [f64; 2], by: f64| [a[0] + by * (b[0] - a[0]), a[1] + by * (b[1] - a[1])];
    for (one, corners) in pieces.iter().zip(&at_p) {
        for (other, beside) in pieces.iter().zip(&at_q) {
            let apart = (0..3).any(|k| {
                let range = |all: &[Vector; 3]| (all[0][k].min(all[1][k]).min(all[2][k]), all[0][k].max(all[1][k]).max(all[2][k]));
                let ((a, b), (c, d)) = (range(corners), range(beside));
                b < c || d < a
            });
            if apart {
                continue;
            }
            for k in 0..3 {
                let next = (k + 1) % 3;
                let inside = |piece: &[[f64; 2]; 3], s: f64, t: f64| {
                    let [a, b, c] = *piece;
                    [a[0] + s * (b[0] - a[0]) + t * (c[0] - a[0]), a[1] + s * (b[1] - a[1]) + t * (c[1] - a[1])]
                };
                let found = [
                    hit([corners[k], corners[next]], *beside).map(|[by, s, t]| (mix(one[k], one[next], by), inside(other, s, t))),
                    hit([beside[k], beside[next]], *corners).map(|[by, s, t]| (inside(one, s, t), mix(other[k], other[next], by))),
                ];
                for (a, b) in found.into_iter().flatten() {
                    if crossing(p, q, [a[0], a[1], b[0], b[1]]) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn random_triangle(random: &mut Random, bulge: f64) -> CurvedTriangle {
    let corners = [0, 1, 2].map(|_| [0, 1, 2].map(|_| random.around(1_000_000)));
    let mut t = CurvedTriangle { nodes: [0, 1, 2], corners, middles: [[0; 3]; 3] };
    bend(&mut t, random, bulge);
    t
}

/// Puts each middle within a part of the side's length from its straight place.
fn bend(t: &mut CurvedTriangle, random: &mut Random, bulge: f64) {
    for k in 0..3 {
        let (a, b) = (t.corners[k], t.corners[(k + 1) % 3]);
        let most = (bulge * length(sub(float(a), float(b)))) as i64;
        t.middles[k] = [0, 1, 2].map(|x| (a[x] + b[x]) / 2 + random.around(most.max(1)));
    }
}

/// The triangle with its middles only a part of the way from straight
fn partly(t: &CurvedTriangle, part: f64) -> CurvedTriangle {
    let mut other = *t;
    for k in 0..3 {
        let (a, b) = (t.corners[k], t.corners[(k + 1) % 3]);
        other.middles[k] = [0, 1, 2].map(|x| {
            let straight = (a[x] + b[x]) as f64 / 2.0;
            (straight + part * (t.middles[k][x] as f64 - straight)).round() as i64
        });
    }
    other
}

/// Whether the triangle turns so far that its normals at some two points are over 90 degrees apart
fn is_folded(t: &CurvedTriangle, pieces: &[[[f64; 2]; 3]]) -> bool {
    let normal = |at: &[f64; 2]| { let [_, u, v] = on(t, *at); cross(u, v) };
    let normals: Vec<Vector> = pieces.iter().map(|piece| normal(&piece[0])).chain([normal(&[1.0, 0.0]), normal(&[0.0, 1.0])]).collect();
    normals.iter().any(|&a| normals.iter().any(|&b| dot(a, b) <= 0.0))
}

/// Pairs that share 0, 1 or 2 corners: [apart, crossing, crossing on the way or folded, none of these]
fn random_pairs(random: &mut Random) -> [[usize; 4]; 3] {
    let pieces = pieces(8);
    let mut counts = [[0; 4]; 3];
    for round in 0..9000 {
        let shared = round % 3;
        let bulge = [0.02, 0.1, 0.2][round / 3 % 3];
        let (p, mut q) = (random_triangle(random, bulge), random_triangle(random, bulge));
        q.nodes = [3, 4, 5];
        for k in 0..shared {
            // In the other order, as neighbours have it
            q.nodes[shared - 1 - k] = p.nodes[k];
            q.corners[shared - 1 - k] = p.corners[k];
        }
        bend(&mut q, random, bulge);
        if shared == 2 {
            q.middles[0] = p.middles[0];
        }
        // Any corner may come first.
        let start = random.below(3);
        let turned = |all: [[i64; 3]; 3]| [0, 1, 2].map(|k| all[(k + start) % 3]);
        q = CurvedTriangle { nodes: [0, 1, 2].map(|k| q.nodes[(k + start) % 3]), corners: turned(q.corners), middles: turned(q.middles) };
        let is_apart = shown_apart(&p, &q);
        let is_crossed = cross_somewhere(&p, &q, &pieces);
        assert!(!(is_apart && is_crossed), "said to be apart, and they cross: {:?} {:?}", p, q);
        let is_hard = || {
            let on_the_way = |part| cross_somewhere(&partly(&p, part), &partly(&q, part), &pieces);
            is_folded(&p, &pieces) || is_folded(&q, &pieces) || [0.0, 0.25, 0.5, 0.75].into_iter().any(on_the_way)
        };
        counts[shared][if is_apart { 0 } else if is_crossed { 1 } else if is_hard() { 2 } else { 3 }] += 1;
    }
    counts
}

/// Two triangles at a common side, one or both of them needles, whose sides bend by a small part of their height. They have to be shown
/// apart if they don't lie on each other.
fn needles(random: &mut Random) -> usize {
    let pieces = pieces(4);
    let long = 1e7;
    let mut thin = 0;
    for round in 0..4000 {
        let mut part = || random.below(1 << 20) as f64 / (1 << 20) as f64;
        let heights = [10f64.powf(-3.5 * part()), if round % 2 == 0 { 10f64.powf(-3.5 * part()) } else { 1.0 }];
        let turn = part() * 6.0;
        let apart = turn + 0.6 + 5.0 * part();
        let corner = |k: usize, along: f64| {
            let (s, c) = [turn, apart][k].sin_cos();
            [along, heights[k] * c, heights[k] * s].map(|at| (long * at) as i64)
        };
        let (v, w) = ([0; 3], [long as i64, 0, 0]);
        let mut sides = [0, 1].map(|k| CurvedTriangle { nodes: [0, 1, 2 + k as u32], corners: [v, w, corner(k, 1.4 * part() - 0.2)], middles: [v; 3] });
        let least = heights[0].min(heights[1]);
        for t in &mut sides {
            for k in 0..3 {
                let (a, b) = (t.corners[k], t.corners[(k + 1) % 3]);
                t.middles[k] = [0, 1, 2].map(|x| (a[x] + b[x]) / 2 + (0.04 * least * long * (2.0 * part() - 1.0)) as i64);
            }
        }
        let [p, mut q] = sides;
        q.middles[0] = p.middles[0];
        // Neighbours have their common side in the other order.
        let q = CurvedTriangle { nodes: [1, 0, 3], corners: [w, v, q.corners[2]], middles: [q.middles[0], q.middles[2], q.middles[1]] };
        assert!(!cross_somewhere(&p, &q, &pieces), "{:?} {:?}", p, q);
        assert!(shown_apart(&p, &q), "not shown apart: {:?} {:?}", p, q);
        thin += usize::from(least < 0.01);
    }
    thin
}

// Elements

fn reason(text: &str) -> &'static str {
    check(text.as_bytes()).map_or_else(|found| found.first[0].reason, |_| "valid")
}

/// Six times the determinant's integral over the element, and its lowest value among many points
fn look(nodes: &[Vector; 10]) -> [f64; 2] {
    let determinant = |l: [f64; 4]| {
        // How the shape functions change with each barycentric coordinate
        let mut ways = [[0.0; 3]; 4];
        for (k, way) in ways.iter_mut().enumerate() {
            for x in 0..3 {
                way[x] = (4.0 * l[k] - 1.0) * nodes[k][x];
                for (middle, [a, b]) in samples::EDGES.into_iter().enumerate() {
                    if a == k || b == k {
                        way[x] += 4.0 * l[a + b - k] * nodes[4 + middle][x];
                    }
                }
            }
        }
        dot(cross(sub(ways[1], ways[0]), sub(ways[2], ways[0])), sub(ways[3], ways[0]))
    };
    const N: usize = 10;
    let mut least = f64::INFINITY;
    for i in 0..=N {
        for j in 0..=N - i {
            for k in 0..=N - i - j {
                least = least.min(determinant([i, j, k, N - i - j - k].map(|part| part as f64 / N as f64)));
            }
        }
    }
    // Exact for cubic polynomials
    let mut whole = -0.8 * determinant([0.25; 4]);
    for k in 0..4 {
        let mut l = [1.0 / 6.0; 4];
        l[k] = 0.5;
        whole += 0.45 * determinant(l);
    }
    [whole, least]
}

/// One element with middles moved at random: how many have each verdict, and how many were refused that look good
fn random_elements(random: &mut Random) -> (BTreeMap<&'static str, usize>, usize) {
    let mut counts = BTreeMap::new();
    let mut refused = 0;
    let grids = [pieces(8), pieces(16)];
    for round in 0..6000 {
        let nodes: Vec<[i64; 3]> = (0..4).map(|_| [0, 1, 2].map(|_| random.around(1_000_000))).collect();
        let mut draft = Draft::plain(nodes, vec![(0, [0, 1, 2, 3])], 1);
        draft.close();
        if reason(&draft.text()) != "valid" {
            draft.tets[0].1 = [1, 0, 2, 3];
            draft.close();
        }
        let mut draft = draft.raised();
        let bulge = [0.03, 0.08, 0.2][round % 3];
        for (place, [a, b]) in samples::EDGES.into_iter().enumerate() {
            let (a, b) = (draft.tets[0].1[a] as usize, draft.tets[0].1[b] as usize);
            let most = (bulge * length(sub(float(draft.nodes[a]), float(draft.nodes[b])))) as i64;
            let node = draft.middles[0][place] as usize;
            for x in 0..3 {
                draft.nodes[node][x] += random.around(most.max(1));
            }
        }
        let tet = draft.tets[0].1;
        let mut nodes = [[0.0; 3]; 10];
        for (k, &node) in tet.iter().chain(&draft.middles[0]).enumerate() {
            nodes[k] = float(draft.nodes[node as usize]);
        }
        let [whole, least] = look(&nodes);
        match check(draft.text().as_bytes()) {
            Ok(accepted) => {
                assert!(least > 0.0, "accepted with a determinant of {}: {:?}", least, nodes);
                let evenness = accepted.solid.unwrap().quality.evenness.unwrap().value;
                assert!(evenness > 0.0 && evenness <= least / whole + 1e-9);
                let [of_volume, of_area] = [0, 1].map(|k| accepted.measures[k].of_mesh);
                assert!((of_volume - whole / 6.0).abs() < 1e-9 * of_volume, "{} and {}", of_volume, whole / 6.0);
                let (mut flat, mut is_creased) = ([0.0; 2], false);
                for &(_, _, _, [a, b, c]) in &draft.facets {
                    let middle = |a: u32, b: u32| {
                        let edge = samples::EDGES.iter().position(|&[i, j]| [tet[i], tet[j]] == [a, b] || [tet[i], tet[j]] == [b, a]);
                        draft.nodes[draft.middles[0][edge.unwrap()] as usize]
                    };
                    let corners = [a, b, c].map(|node| draft.nodes[node as usize]);
                    let facet = CurvedTriangle { nodes: [a, b, c], corners, middles: [middle(a, b), middle(b, c), middle(c, a)] };
                    let stretch = |at: &[f64; 2]| { let [_, u, v] = on(&facet, *at); length(cross(u, v)) };
                    let most = grids[1].iter().map(|piece| stretch(&piece[0])).fold(0.0, f64::max);
                    is_creased |= grids[1].iter().any(|piece| piece.iter().any(|at| stretch(at) < 0.3 * most));
                    for (sum, pieces) in flat.iter_mut().zip(&grids) {
                        for piece in pieces {
                            let [p, q, r] = piece.map(|at| on(&facet, at)[0]);
                            *sum += length(cross(sub(q, p), sub(r, p))) / 2.0;
                        }
                    }
                }
                // Halving the pieces leaves a quarter of their error.
                let true_area = (4.0 * flat[1] - flat[0]) / 3.0;
                let allowed = if is_creased { 1e-3 } else { 1e-5 };
                assert!((of_area / true_area - 1.0).abs() < allowed, "area {} and {}", of_area, true_area);
                *counts.entry("valid").or_insert(0) += 1;
            }
            Err(found) => {
                let reason = found.first[0].reason;
                *counts.entry(reason).or_insert(0) += 1;
                assert!(reason != "inverted-element" || least <= 0.0);
                if reason == "element-not-shown-valid" && least > 0.0 {
                    refused += 1;
                }
            }
        }
    }
    (counts, refused)
}

/// Moves each node, about the middle of the grid, by turning each slice across z a little more than the one below, which keeps the
/// volume, and by bending the whole thing.
fn twisted(draft: &Draft, turn: f64, bend: f64) -> Draft {
    let mut other = draft.clone();
    let largest = draft.nodes.iter().flatten().map(|at| at.abs()).max().unwrap() as f64;
    for node in other.nodes.iter_mut() {
        let [x, y, z] = float(*node).map(|at| at / largest);
        let (sine, cosine) = (turn * z).sin_cos();
        *node = [x * cosine - y * sine + bend * z * z, x * sine + y * cosine, z].map(|at| (at * largest).round() as i64);
    }
    other
}

/// A draft with room around it for curves
fn raised(mesh: &mesh_core::Mesh) -> Draft {
    let mut draft = Draft::of(mesh);
    for at in draft.nodes.iter_mut().flatten() {
        *at /= 64;
    }
    draft.close();
    draft.raised()
}

fn good_meshes_pass(random: &mut Random) -> usize {
    let mut count = 0;
    for (name, mesh) in [
        ("one cube", samples::block(1, [1.0; 3])),
        ("block", samples::block(4, [1.0, 2.0, 3.0])),
        ("hollow block", samples::hollow_block(2)),
        ("cylinder", samples::cylinder(4)),
        ("ball", samples::ball(4)),
        ("hollow ball", samples::hollow_ball(3, 0.8, 2)),
        ("thin tube", samples::tube([48, 1, 6], 0.99, 3.0)),
        ("ring", samples::ring(3)),
        ("two blocks", samples::two_blocks(2)),
    ] {
        let straight = raised(&mesh);
        let volume = |draft: &Draft| {
            let accepted = check(draft.text().as_bytes()).unwrap_or_else(|found| panic!("{}: {}", name, found.first[0]));
            assert!(accepted.is_second_order && accepted.elements == mesh.element_count());
            let evenness = accepted.solid.unwrap().quality.evenness.unwrap().value;
            (accepted.measures.iter().filter(|m| m.kind.name() == "body").map(|m| m.of_mesh).sum::<f64>(), evenness)
        };
        let (whole, evenness) = volume(&straight);
        assert!(evenness > 0.999, "{} has straight edges, and its determinants are uneven: {}", name, evenness);
        for (turn, bend) in [(0.1, 0.0), (0.15, 0.05)] {
            let curved = twisted(&straight, turn, bend);
            for draft in [&curved, &curved.renumbered(random)] {
                let (of_mesh, bent) = volume(draft);
                assert!((of_mesh / whole - 1.0).abs() < 2e-3, "{}: volume {} for {}", name, of_mesh, whole);
                assert!(bent < evenness - 1e-6, "{}: {} bent and {} straight", name, bent, evenness);
                count += 1;
            }
        }
    }
    count
}

fn broken_meshes_are_refused() -> usize {
    let block = twisted(&raised(&samples::block(2, [1.0; 3])), 0.2, 0.1);
    let damaged = |damage: &dyn Fn(&mut Draft)| {
        let mut copy = block.clone();
        damage(&mut copy);
        copy
    };
    let (tet, middles) = (block.tets[0].1, block.middles[0]);
    let size = length(sub(float(block.nodes[tet[0] as usize]), float(block.nodes[tet[1] as usize]))) as i64;
    let first = middles[0] as usize;
    // Two blocks with a small gap between them, and a middle node that bulges over it
    let gap = |bulge: i64| {
        let one = samples::block(1, [1.0; 3]);
        let draft = Draft::of(&one);
        let corner = draft.nodes.iter().flatten().max().copied().unwrap() / 64;
        let mut both = draft.clone();
        both.nodes = draft.nodes.iter().map(|node| node.map(|at| at / 64)).collect();
        let count = both.nodes.len() as u32;
        let moved: Vec<[i64; 3]> = both.nodes.iter().map(|&[x, y, z]| [x + 2 * corner + corner / 20, y, z]).collect();
        both.nodes.extend(moved);
        both.regions = vec![0, 1];
        both.tets.extend(draft.tets.iter().map(|&(_, tet)| (1, tet.map(|node| node + count))));
        both.close();
        let mut both = both.raised();
        // The middle of the diagonal on the near face of the first one
        let node = (0..both.nodes.len()).find(|&k| both.nodes[k] == [4 * corner, 0, 0]).unwrap();
        both.nodes[node][0] += bulge * (4 * corner / 20) / 10;
        both
    };
    assert_eq!(reason(&block.text()), "valid");
    assert_eq!(reason(&gap(0).text()), "valid");
    assert_eq!(reason(&gap(7).text()), "valid");
    let kinds = [
        ("a middle node for one element alone", "middles-disagree", damaged(&|d| {
            let at = d.nodes[first];
            d.nodes.push([at[0] + 1, at[1], at[2]]);
            // Its neighbours keep the old one.
            d.middles[0][0] = d.nodes.len() as u32 - 1;
        })),
        ("one middle node for two edges", "middle-shared", damaged(&|d| {
            let (old, new) = (d.middles[0][0], d.middles[0][1]);
            for node in d.middles.iter_mut().flatten().filter(|node| **node == old) { *node = new; }
            d.nodes[old as usize] = d.nodes[d.nodes.len() - 1];
            let last = d.nodes.len() as u32 - 1;
            for node in d.middles.iter_mut().flatten().filter(|node| **node == last) { *node = old; }
            d.nodes.pop();
        })),
        ("a corner as a middle", "middle-shared", damaged(&|d| {
            let old = d.middles[0][0];
            for node in d.middles.iter_mut().flatten().filter(|node| **node == old) { *node = tet[2]; }
            let last = d.nodes.len() as u32 - 1;
            d.nodes[old as usize] = d.nodes[last as usize];
            for node in d.middles.iter_mut().flatten().filter(|node| **node == last) { *node = old; }
            d.nodes.pop();
        })),
        ("a middle far away", "curve-off-grid", damaged(&|d| d.nodes[first][0] = 1 << 38)),
        ("a middle too close to a corner", "inverted-element", damaged(&|d| {
            let [a, b] = [tet[0], tet[1]].map(|node| d.nodes[node as usize]);
            d.nodes[first] = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) / 5);
        })),
        ("a middle in the place of another", "coincident-nodes", damaged(&|d| d.nodes[first] = d.nodes[middles[1] as usize])),
        ("a middle that isn't there", "no-such-node", damaged(&|d| d.middles[0][3] = d.nodes.len() as u32)),
        ("a middle in no element", "unused-node", damaged(&|d| d.nodes.push([size, size / 3, 7]))),
        ("a bulge over a gap", "facets-not-shown-apart", gap(12)),
        ("a bulge that just touches", "facets-not-shown-apart", gap(10)),
        ("corners that are turned over", "inverted-element", damaged(&|d| d.tets[0].1.swap(0, 1))),
    ];
    for (what, expected, draft) in &kinds {
        assert_eq!(reason(&draft.text()), *expected, "{}", what);
    }
    kinds.len()
}

fn main() {
    let mut random = Random(0x6375_7276);
    let good = good_meshes_pass(&mut random);
    let kinds = broken_meshes_are_refused();
    let (elements, refused) = random_elements(&mut random);
    println!("  random elements: {:?}, and {} of those not shown valid look good at 286 points", elements, refused);
    println!("  pairs sharing 0, 1 and 2 corners, [shown apart, crossing, crossing on the way or folded, not shown]: {:?}", random_pairs(&mut random));
    let thin = needles(&mut random);
    println!("curved: ok, {} good meshes pass, {} kinds of broken ones are refused for the right reason, {} needles are apart", good, kinds, thin);
}
