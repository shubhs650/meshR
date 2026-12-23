//! crates: exact
//! Writes random cases of the sign tests with the engine's answers, for `tests/exact_fuzz.py` to check.
//!
//!     exact_fuzz SEED COUNT > cases.txt
//!
//! A line holds five points, five ranks and the signs of `orient(a, b, c, d)`, `turn(a, b, c)` for each axis,
//! `in_sphere` and `in_sphere_moved`.
use std::io::{BufWriter, Write};

use exact::{Axis, LIMIT, Point, in_sphere, in_sphere_moved, orient, turn};

struct Random(u64);

impl Random {
    /// SplitMix64
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From -size to size
    fn within(&mut self, size: i64) -> i64 {
        (self.next() % (2 * size as u64 + 1)) as i64 - size
    }

    fn point(&mut self, size: i64) -> [i64; 3] {
        [self.within(size), self.within(size), self.within(size)]
    }
}

/// Five points of one kind. Each kind aims at another way to get the sign wrong.
fn case(kind: u64, random: &mut Random) -> [[i64; 3]; 5] {
    let mut points = [[0i64; 3]; 5];
    match kind {
        // The whole grid
        0 => for p in points.iter_mut() { *p = random.point(LIMIT); },
        // Few places, so that many tests are ties
        1 => for p in points.iter_mut() { *p = random.point(3); },
        // The grid's corners and faces, where the numbers are largest
        2 => for p in points.iter_mut() {
            for c in p.iter_mut() { *c = [-LIMIT, LIMIT, LIMIT - 1, 1 - LIMIT, 0][(random.next() % 5) as usize]; }
        },
        // One sphere exactly: the images of a point under the cube's symmetries, moved
        3 | 4 => {
            let size = 1i64 << (1 + random.next() % 38);
            let (seed, centre) = (random.point(size), random.point(LIMIT - size));
            for p in points.iter_mut() {
                let turn = (random.next() % 6) as usize;
                let order = [[0, 1, 2], [1, 2, 0], [2, 0, 1], [0, 2, 1], [2, 1, 0], [1, 0, 2]][turn];
                for k in 0..3 {
                    let sign = if random.next() % 2 == 0 { 1 } else { -1 };
                    p[k] = centre[k] + sign * seed[order[k]];
                }
            }
            // and one step off it
            if kind == 4 { let k = (random.next() % 3) as usize; points[4][k] += random.within(1); }
        }
        // Nearly in one plane, far from the origin
        5 => {
            let size = 1i64 << (1 + random.next() % 36);
            let (at, u, v) = (random.point(LIMIT - 8 * size), random.point(size), random.point(size));
            for p in points.iter_mut() {
                let (s, t) = (random.within(3), random.within(3));
                for k in 0..3 { p[k] = at[k] + s * u[k] + t * v[k]; }
            }
            if random.next() % 2 == 0 { points[3][(random.next() % 3) as usize] += random.within(1); }
        }
        // A small cluster anywhere
        _ => {
            let size = 1i64 << (random.next() % 30);
            let at = random.point(LIMIT - size);
            for p in points.iter_mut() { let d = random.point(size); for k in 0..3 { p[k] = at[k] + d[k]; } }
        }
    }
    points
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: u64 = args[1].parse().unwrap();
    let count: u64 = args[2].parse().unwrap();
    let mut random = Random(seed);
    let mut out = BufWriter::new(std::io::stdout());
    for i in 0..count {
        let raw = case(i % 7, &mut random);
        let mut ranks = [0u32; 5];
        for k in 0..5 {
            loop {
                ranks[k] = (random.next() % 9) as u32;
                if !ranks[..k].contains(&ranks[k]) { break; }
            }
        }
        let mut p = [Point::new(0, 0, 0).unwrap(); 5];
        for k in 0..5 { p[k] = Point::new(raw[k][0], raw[k][1], raw[k][2]).unwrap(); }
        for q in raw.iter() { write!(out, "{} {} {} ", q[0], q[1], q[2]).unwrap(); }
        for r in ranks.iter() { write!(out, "{} ", r).unwrap(); }
        writeln!(
            out, "{} {} {} {} {} {}",
            orient(p[0], p[1], p[2], p[3]),
            turn(p[0], p[1], p[2], Axis::X), turn(p[0], p[1], p[2], Axis::Y), turn(p[0], p[1], p[2], Axis::Z),
            in_sphere(p[0], p[1], p[2], p[3], p[4]),
            in_sphere_moved(p, ranks),
        ).unwrap();
    }
    out.flush().unwrap();
}
