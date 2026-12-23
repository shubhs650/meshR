//! crates: exact
//! Times `orient`, and `in_sphere` with and without its floating-point filter, on random points.
use std::hint::black_box;
use std::time::Instant;

use exact::{LIMIT, Point, in_sphere, in_sphere_exactly, orient};

const POINTS: usize = 4096;

fn time(name: &str, calls: usize, test: impl Fn(usize) -> i32) {
    let start = Instant::now();
    let mut sum = 0i64;
    for i in 0..calls {
        sum += test(i % (POINTS - 5)) as i64;
    }
    println!("{:28} {:6.1} ns   (sum {})", name, start.elapsed().as_secs_f64() * 1e9 / calls as f64, black_box(sum));
}

fn main() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for (name, size) in [("grid 2^40", LIMIT), ("cluster 2^30", 1 << 30), ("cluster 2^20", 1 << 20), ("cluster 2^10", 1 << 10)] {
        let mut within = |size: i64| -> i64 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % (2 * size as u64 + 1)) as i64 - size
        };
        let far = LIMIT - size;
        let points: Vec<Point> = (0..POINTS)
            .map(|_| Point::new(far + within(size), within(size), within(size) - far).unwrap())
            .collect();
        let p = &points;
        println!("{}", name);
        let n = 4_000_000;
        time("  orient", n, |i| orient(p[i], p[i + 1], p[i + 2], p[i + 3]));
        time("  in_sphere", n, |i| in_sphere(p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4]));
        time("  in_sphere_exactly", n / 2, |i| in_sphere_exactly(p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4]));
    }
}
