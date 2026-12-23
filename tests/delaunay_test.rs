//! crates: exact mesh_tet samples
//! build: release
//! Delaunay tetrahedra of random points, and of points that share spheres and planes.

use std::thread;

use exact::{LIMIT, Point, in_sphere, six_volumes};
use mesh_tet::{Tets, delaunay};
use samples::Random;

fn point(at: [i64; 3]) -> Point {
    Point::new(at[0], at[1], at[2]).unwrap()
}

/// Different points of one kind
fn points(kind: usize, count: usize, random: &mut Random) -> Vec<Point> {
    let mut all: Vec<Point> = Vec::new();
    let mut tries = 0;
    while all.len() < count && tries < 20 * count {
        tries += 1;
        let at = match kind {
            // Anywhere
            0 => [0, 1, 2].map(|_| random.around(1 << 20) * (1 << 19)),
            // On a small grid, where most spheres hold more than four
            1 => [0, 1, 2].map(|_| random.around(3) * 1000),
            // In one plane, and then one more
            2 => { let [x, y] = [random.around(50), random.around(50)]; [x, y, if all.is_empty() { 7 } else { x + 2 * y }] }
            // On one line, and then two more
            3 => { let x = random.around(500); if all.len() < 2 { [x, 5, 3 * all.len() as i64] } else { [x, 2 * x, -x] } }
            // On the sphere x² + y² + z² = 5² · 13² · 17²: a few exact points of it, turned
            4 => {
                let parts: [[i64; 3]; 8] = [[3, 4, 0], [5, 0, 0], [0, 3, 4], [4, 0, 3], [4, 3, 0], [0, 0, 5], [0, 5, 0], [3, 0, 4]];
                let p = parts[random.below(8)];
                let q: [[i64; 3]; 4] = [[5, 12, 0], [12, 5, 0], [13, 0, 0], [3, 4, 12]];
                let q = q[random.below(4)];
                // Quaternion-like product isn't needed: scale one by the size of the other.
                let mut at = if random.below(2) == 0 { p.map(|c| c * 13) } else { q.map(|c| c * 5) };
                at.rotate_left(random.below(3));
                at.map(|c| if random.below(2) == 0 { c } else { -c })
            }
            // Close to one sphere, as on a vessel's head
            _ => {
                let v = [0, 1, 2].map(|_| random.around(1 << 20) as f64);
                let size = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                v.map(|c| (c / size * 1e11).round() as i64)
            }
        };
        let new = point(at);
        if !all.contains(&new) { all.push(new); }
    }
    all
}

fn volume(tets: &Tets) -> i128 {
    tets.all().map(|tet| { let [a, b, c, d] = tets.corners(tet).map(|node| tets.node(node)); six_volumes(a, b, c, d) }).sum()
}

fn cells(tets: &Tets) -> Vec<[u32; 4]> {
    let mut all: Vec<[u32; 4]> = tets.all().map(|tet| { let mut c = tets.corners(tet); c.sort_unstable(); c }).collect();
    all.sort_unstable();
    all
}

fn check_all(random: &mut Random, rounds: usize) -> [usize; 6] {
    let mut made = [0; 6];
    for round in 0..rounds {
        let kind = round % 6;
        let count = [5, 30, 120][round / 6 % 3];
        let all = points(kind, count, random);
        let tets = delaunay(&all).unwrap();
        tets.check().unwrap();
        // They fill the whole cube, so with positive volumes they can't overlap.
        assert_eq!(volume(&tets), 6 * (2 * LIMIT as i128).pow(3), "kind {}", kind);
        // Every point is there, and no sphere has one inside.
        for node in 0..tets.nodes().len() { assert!(tets.all().any(|tet| tets.corners(tet).contains(&(node as u32)))); }
        for tet in tets.all() {
            let [a, b, c, d] = tets.corners(tet).map(|node| tets.node(node));
            for &other in tets.nodes() { assert!(in_sphere(a, b, c, d, other) <= 0, "kind {}", kind); }
        }
        // The order of insertion makes no difference: a copy of the points far away changes it.
        if count < 100 {
            let mut more = Tets::whole_grid();
            for &p in &all { more.add_node(p); }
            for node in random.shuffled(all.len()) {
                let node = node as u32 + 8;
                let p = more.node(node);
                let mesh_tet::Found::Tet(tet) = more.locate(p, None, false) else { panic!() };
                assert!(more.dig(node, tet));
                more.fill(node);
            }
            assert_eq!(cells(&more), cells(&tets), "kind {}", kind);
        }
        made[kind] += tets.count();
    }
    made
}

fn main() {
    let same = [point([1, 2, 3]), point([4, 4, 4]), point([1, 2, 3])];
    assert!(matches!(delaunay(&same), Err([8, 10])));
    let threads: Vec<_> = (0..4).map(|seed| thread::spawn(move || check_all(&mut Random(77 + seed), 180))).collect();
    let mut made = [0; 6];
    for thread in threads {
        let Ok(some) = thread.join() else { unreachable!() };
        for k in 0..6 { made[k] += some[k]; }
    }
    println!("delaunay: ok, tetrahedra by kind {:?}", made);
}
