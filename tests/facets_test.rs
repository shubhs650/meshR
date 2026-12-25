//! crates: arena fault geom_api facets mesh_tet optimise fit io meshcheck
//! build: release
//! Closed surfaces of triangles that nobody made for elements: fans, needles, and triangles without an area. What is flat is one face, and
//! recovery may take other triangles there. Each solid is filled, and the checker accepts it with the right volume.
use std::f64::consts::TAU;

use facets::{Facets, INSIDE_OUT, NOT_CLOSED};
use geom_api::vector::{Vector, distance};
use geom_api::Geometry;
use mesh_tet::Options;

/// How the two ends of a prism are cut into triangles
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    /// All from one corner, as programs for 3D printing do
    Fan,
    /// From both ends of the outline at once, so that all triangles are strips across
    Strips,
}

/// A prism over an outline that turns counterclockwise
fn prism(outline: &[[f64; 2]], height: f64, ends: Ends) -> (Vec<Vector>, Vec<[u32; 3]>) {
    let count = outline.len() as u32;
    let mut flat = Vec::new();
    let (mut low, mut high) = (1, count - 1);
    match ends {
        Ends::Fan => flat.extend((1..count - 1).map(|k| [0, k, k + 1])),
        Ends::Strips => {
            flat.push([0, low, high]);
            while low + 1 < high {
                flat.push([low, low + 1, high]);
                low += 1;
                if low + 1 < high {
                    flat.push([low, high - 1, high]);
                    high -= 1;
                }
            }
        }
    }
    between_ends(outline, height, &flat)
}

/// The prism whose ends have these triangles
fn between_ends(outline: &[[f64; 2]], height: f64, flat: &[[u32; 3]]) -> (Vec<Vector>, Vec<[u32; 3]>) {
    let count = outline.len() as u32;
    let points = [0.0, height].iter().flat_map(|&z| outline.iter().map(move |&[x, y]| [x, y, z])).collect();
    let mut triangles: Vec<[u32; 3]> = flat.iter().flat_map(|&[a, b, c]| [[a, c, b], [a + count, b + count, c + count]]).collect();
    for k in 0..count {
        let next = (k + 1) % count;
        triangles.extend([[k, next, next + count], [k, next + count, k + count]]);
    }
    (points, triangles)
}

/// The triangles of a flat outline that turns counterclockwise, cut off at its corners one after the other from a given one on. That leaves long needles.
fn cut_ears(outline: &[[f64; 2]], start: usize) -> Vec<[u32; 3]> {
    let side = |[a, b, c]: [usize; 3]| {
        let ([ax, ay], [bx, by], [cx, cy]) = (outline[a], outline[b], outline[c]);
        (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
    };
    let mut left: Vec<usize> = (0..outline.len()).collect();
    let mut triangles = Vec::new();
    let mut k = start;
    while left.len() > 3 {
        let count = left.len();
        let [a, b, c] = [k % count, (k + 1) % count, (k + 2) % count].map(|k| left[k]);
        let holds = |p: usize| side([a, b, p]) >= 0.0 && side([b, c, p]) >= 0.0 && side([c, a, p]) >= 0.0;
        if side([a, b, c]) > 1e-9 && !left.iter().any(|&p| p != a && p != b && p != c && holds(p)) {
            triangles.push([a, b, c].map(|node| node as u32));
            left.remove((k + 1) % count);
        } else {
            k += 1;
        }
    }
    triangles.push([left[0], left[1], left[2]].map(|node| node as u32));
    triangles
}

/// A turned part: rings of so many corners with these radii and heights, from the bottom up, and flat ends. Where two rings are at the same height, a flat ledge is between them.
fn turned_part(rings: &[[f64; 2]], count: usize) -> (Vec<Vector>, Vec<[u32; 3]>, f64) {
    let circle: Vec<[f64; 2]> = (0..count).map(|k| { let (s, c) = (TAU * (k as f64 + 0.3) / count as f64).sin_cos(); [c, s] }).collect();
    let points = rings.iter().flat_map(|&[r, z]| circle.iter().map(move |&[c, s]| [r * c, r * s, z])).collect();
    let ends = cut_ears(&circle, 0);
    let top = (count * (rings.len() - 1)) as u32;
    let mut triangles: Vec<[u32; 3]> = ends.iter().flat_map(|&[a, b, c]| [[a, c, b], [a + top, b + top, c + top]]).collect();
    for ring in 0..rings.len() - 1 {
        for k in 0..count {
            let [a, b] = [k, (k + 1) % count].map(|k| (ring * count + k) as u32);
            let [c, d] = [b, a].map(|node| node + count as u32);
            triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    let part = 0.5 * count as f64 * (TAU / count as f64).sin();
    let volume = rings.windows(2).map(|two| { let [[r, y], [s, z]] = [two[0], two[1]]; part * (z - y) * (r * r + r * s + s * s) / 3.0 }).sum();
    (points, triangles, volume)
}

/// A prism in layers up to these heights. Which diagonal a side has in each layer comes from the seed.
fn layered(outline: &[[f64; 2]], heights: &[f64], flat: &[[u32; 3]], seed: u32) -> (Vec<Vector>, Vec<[u32; 3]>) {
    let count = outline.len() as u32;
    let top = count * (heights.len() as u32 - 1);
    let points = heights.iter().flat_map(|&z| outline.iter().map(move |&[x, y]| [x, y, z])).collect();
    let mut triangles: Vec<[u32; 3]> = flat.iter().flat_map(|&[a, b, c]| [[a, c, b], [a + top, b + top, c + top]]).collect();
    let mut dice = seed;
    for side in 0..top {
        let (a, b) = (side, side / count * count + (side + 1) % count);
        let (c, d) = (b + count, a + count);
        dice = dice.wrapping_mul(0x5851_F42D).wrapping_add(0x1405_7B7F);
        triangles.extend(if dice >> 16 & 1 == 0 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] });
    }
    (points, triangles)
}

/// A column that gets thicker and thinner, with pointed ends. Its corners are at uneven places around it, and about a third of the gaps are near `tiny` of the others. So
/// some triangles are needles, but no side is flat.
fn uneven_column(corners: usize, rings: usize, tiny: f64, high: f64, seed: u32) -> (Vec<Vector>, Vec<[u32; 3]>, f64) {
    let mut dice = seed;
    let mut next = || {
        dice = dice.wrapping_mul(0x5851_F42D).wrapping_add(0x1405_7B7F);
        (dice >> 8) as f64 / (1u32 << 24) as f64
    };
    let mut places = vec![0.0];
    for _ in 0..corners {
        let step = if next() < 0.3 { tiny * (0.5 + 1.5 * next()) } else { 0.3 + 1.4 * next() };
        places.push(places[places.len() - 1] + step);
    }
    let around = places.pop().expect("there is a last one");
    let mut points: Vec<Vector> = Vec::new();
    for ring in 0..rings {
        let radius = 1.0 + 0.3 * (3.0 * ring as f64).sin();
        let z = high * ring as f64 / (rings - 1) as f64;
        points.extend(places.iter().map(|&at| { let (s, c) = (TAU * at / around).sin_cos(); [radius * c, radius * s, z] }));
    }
    let count = corners as u32;
    let top = count * (rings as u32 - 1);
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for a in 0..top {
        let b = a / count * count + (a + 1) % count;
        let (c, d) = (b + count, a + count);
        triangles.extend(if next() < 0.5 { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] });
    }
    let end = points.len() as u32;
    points.extend([[0.05, 0.02, -0.1], [0.05, 0.02, high + 0.1]]);
    for a in 0..count {
        let b = (a + 1) % count;
        triangles.extend([[end, b, a], [end + 1, a + top, b + top]]);
    }
    let volume = triangles.iter().map(|nodes| {
        let [[a, b, c], [d, e, f], [g, h, i]] = nodes.map(|node| points[node as usize]);
        (a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)) / 6.0
    }).sum();
    (points, triangles, volume)
}

/// Fills it, and gives the number of flat faces, of nodes that came to the surface, and of tetrahedra, or what is wrong.
fn try_it(points: Vec<Vector>, triangles: Vec<[u32; 3]>, truth: f64) -> Result<[usize; 3], String> {
    let told = |fault: fault::Fault| fault.to_string();
    let model = Facets::new(points, triangles).map_err(told)?;
    let [low, high] = model.bounds();
    let size = distance(low, high);
    let volume = model.volume(arena_id()).value;
    if (volume - truth).abs() > 1e-6 * truth {
        return Err(format!("a volume of {} in place of {}", volume, truth));
    }
    let sizes = model.sizes(0.3, 0.2 * size);
    let mut filled = mesh_tet::fill(&model, model.skin().map_err(told)?, &sizes, Options::default()).map_err(told)?;
    optimise::optimise(&mut filled, optimise::Goals::default());
    let mesh = filled.into_mesh(&model).map_err(told)?;
    fit::check(&model, &mesh, 1e-9 * size + 2.0 * mesh.frame.step(), &[]).map_err(told)?;
    meshcheck::check(io::native(&mesh).as_bytes()).map_err(|found| found.first[0].to_string())?;
    Ok([model.topology().faces.len(), filled.recovery.splits, filled.tets.count()])
}

fn filled(name: &str, points: Vec<Vector>, triangles: Vec<[u32; 3]>, truth: f64) -> [usize; 3] {
    try_it(points, triangles, truth).unwrap_or_else(|wrong| panic!("{}: {}", name, wrong))
}

fn arena_id() -> arena::Id<geom_api::Body> {
    arena::Id::new(0)
}

/// Turned around two axes, so that nothing is along the grid's
fn turned([x, y, z]: Vector, angle: f64) -> Vector {
    let ((s, c), (t, d)) = (angle.sin_cos(), (0.7 * angle).sin_cos());
    let [x, y] = [c * x - s * y, s * x + c * y];
    [x, d * y - t * z, t * y + d * z]
}

fn main() {
    let circle = |count: usize| -> Vec<[f64; 2]> {
        (0..count).map(|k| { let (s, c) = (TAU * (k as f64 + 0.3) / count as f64).sin_cos(); [c, s] }).collect()
    };
    let area = |outline: &[[f64; 2]]| {
        (0..outline.len()).map(|k| { let ([a, b], [c, d]) = (outline[k], outline[(k + 1) % outline.len()]); (a * d - b * c) / 2.0 }).sum::<f64>()
    };
    let (mut count, mut most) = (0, 0);
    for corners in [7, 40, 200] {
        for height in [1.0, 0.1, 0.01] {
            for ends in [Ends::Fan, Ends::Strips] {
                for angle in [0.0, 0.4] {
                    let outline = circle(corners);
                    let (points, triangles) = prism(&outline, height, ends);
                    let name = format!("a prism of {} corners, {} high, {:?}, turned by {}", corners, height, ends, angle);
                    let points = points.into_iter().map(|point| turned(point, angle)).collect();
                    let [faces, splits, _] = filled(&name, points, triangles, height * area(&outline));
                    assert_eq!(faces, corners + 2, "{}", name);
                    count += 1;
                    most = most.max(splits);
                }
            }
        }
    }
    // Gears, whose ends aren't convex. Of 600 of these, the last three are ones that fail without Delaunay's rule around new nodes, or keep a flat element if `optimise` asks for
    // too much in its place.
    for k in (0..20).chain([111, 149, 200]) {
        let teeth = 3 + k % 17;
        let deep = 0.95 - 0.8 * ((k * 7 % 11) as f64 / 11.0);
        let outline: Vec<[f64; 2]> = (0..4 * teeth).map(|j| {
            let radius = if j % 4 < 2 { 1.0 } else { deep };
            let (s, c) = (TAU * (j as f64 + 0.2) / (4 * teeth) as f64).sin_cos();
            [radius * c, radius * s]
        }).collect();
        let height = [0.02, 0.3, 1.0, 5.0][k % 4];
        let (points, triangles) = between_ends(&outline, height, &cut_ears(&outline, k));
        let angle = [0.0, 0.4, 0.0, 1.1, 0.7][k % 5];
        let points = points.into_iter().map(|point| turned(point, angle)).collect();
        let name = format!("gear {} with {} teeth, {:.3} deep, {} high, turned by {}", k, teeth, deep, height, angle);
filled(&name, points, triangles, height * area(&outline));
    }
    // Gears in layers, one of them of a ten-thousandth of the width or less. Of 52, without small gains in `optimise` 13 keep a flat element, 4, 7, 13, 16, 28 and 33 among them.
    // Gear 22 keeps one if edges come back in the order of their numbers.
    for k in [3, 4, 7, 13, 16, 22, 28, 33] {
        let teeth = 5 + k * 5 % 23;
        let deep = 0.95 - 0.8 * ((k * 7 % 11) as f64 / 11.0);
        let outline: Vec<[f64; 2]> = (0..4 * teeth).map(|j| {
            let radius = 10.0 * if j % 4 < 2 { 1.0 } else { deep };
            let (s, c) = (TAU * j as f64 / (4 * teeth) as f64).sin_cos();
            [radius * c, radius * s]
        }).collect();
        let high = [4.0, 0.5, 30.0][k % 3];
        let low = 0.02 + 0.3 * (k * 5 % 13) as f64 / 13.0;
        let heights = [0.0, low * high, (0.97 - 0.1 * (k % 4) as f64) * high, 0.9997 * high, high];
        let (points, triangles) = layered(&outline, &heights, &cut_ears(&outline, k), k as u32);
        let points = points.into_iter().map(|point| turned(point, [0.4, 1.1, 0.0][k / 3 % 3])).collect();
        filled(&format!("gear {} in layers, with {} teeth, {:.3} deep, {} high", k, teeth, deep, high), points, triangles, high * area(&outline));
    }
    // Turned parts with ledges. Of 400, the last one is the one that has a node of our own exactly in the plane of a triangle.
    for k in (0..20).chain([194]) {
        let count = 5 + k % 37;
        let mut rings = vec![[4.0 + (k % 3) as f64, 0.0]];
        for step in 0..2 + k % 4 {
            let [r, z] = rings[rings.len() - 1];
            let next = [r, z + [1.0, 4.0, 2.0, 0.5, 8.0][(k + 3 * step) % 5]];
            let wide = [2.0, 7.0, 5.0, 9.0, 3.0, 4.5][(k / 2 + step) % 6];
            rings.push(next);
            if wide != r && step + 1 < 2 + k % 4 {
                rings.push([wide, next[1]]);
            }
        }
        let (points, triangles, truth) = turned_part(&rings, count);
filled(&format!("turned part {} of {} corners, {:?}", k, count, rings), points, triangles, truth);
    }
    // In 18,000 random shapes, a new node came to lie in a triangle's plane three times and couldn't leave it by a few steps of the grid: beside another edge, in the first of
    // these, and in the others in two planes at once, where the triangle has to be divided.
    let turned_ones: [(usize, &[[f64; 2]]); 2] = [
        (21, &[[5.0, 0.0], [5.0, 8.0], [6.9, 8.0], [6.9, 9.0], [4.1, 9.0], [4.1, 9.5], [5.05, 9.5], [5.05, 12.5], [2.0, 12.5], [2.0, 14.5]]),
        (28, &[[6.0, 0.0], [6.0, 0.1], [3.0, 0.1], [3.0, 4.1], [4.1, 4.1], [4.1, 12.1], [7.0, 12.1], [7.0, 13.1]]),
    ];
    for (count, rings) in turned_ones {
        let (points, triangles, truth) = turned_part(rings, count);
        filled(&format!("a turned part of {} corners, {:?}", count, rings), points, triangles, truth);
    }
    // Columns with needles all over. If `optimise` looks at angles alone, four of them keep a flat element, whose angles are fine for a needle. The third keeps one if merely bad
    // elements may take all steps of the slow search.
    for (corners, rings, tiny, high, seed) in [(40, 2, 1e-3, 20.0, 55), (20, 4, 3e-4, 20.0, 57), (60, 3, 3e-4, 20.0, 52), (80, 4, 1e-4, 5.0, 5), (80, 4, 3e-4, 20.0, 14)] {
        let (points, triangles, truth) = uneven_column(corners, rings, tiny, high, seed);
        filled(&format!("a column of {} corners and {} rings, {} high", corners, rings, high), points, triangles, truth);
    }
    let (points, triangles, truth) = uneven_column(40, 2, 1e-4, 20.0, 10);
    let wrong = try_it(points, triangles, truth).expect_err("one of its triangles is too flat");
    assert!(wrong.starts_with("flat-triangle"), "{}", wrong);
    // Corners in the middle of straight sides: a fan from one of them has triangles without an area.
    let square: Vec<[f64; 2]> = (0..24).map(|k| {
        let (side, along) = (k / 6, (k % 6) as f64 / 6.0);
        match side { 0 => [along, 0.0], 1 => [1.0, along], 2 => [1.0 - along, 1.0], _ => [0.0, 1.0 - along] }
    }).collect();
    let (points, triangles) = prism(&square, 0.5, Ends::Fan);
    let [faces, ..] = filled("a square with corners along its sides", points, triangles, 0.5);
    assert_eq!(faces, 6);

    let (points, mut triangles) = prism(&circle(9), 1.0, Ends::Fan);
    let gone = triangles.pop();
    assert_eq!(Facets::new(points.clone(), triangles.clone()).err().unwrap().reason, NOT_CLOSED);
    triangles.extend(gone);
    triangles.iter_mut().for_each(|nodes| nodes.reverse());
    assert_eq!(Facets::new(points, triangles).err().unwrap().reason, INSIDE_OUT);
    println!("facets: ok, {} prisms with flat ends of needles, up to {} new nodes on the surface, 23 gears, 8 in layers, 23 turned parts and 5 uneven columns", count, most);
}
