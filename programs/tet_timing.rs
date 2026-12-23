//! crates: exact mesh_tet samples
//! Times the Delaunay insertion of random points: `tet_timing COUNT`
use exact::Point;
use samples::Random;
use std::time::Instant;

fn main() {
    let count: usize = std::env::args().nth(1).map(|n| n.parse().unwrap()).unwrap_or(100_000);
    let mut random = Random(5);
    let mut any = || random.around(1 << 30) << 9;
    let points: Vec<Point> = (0..count).map(|_| Point::new(any(), any(), any()).unwrap()).collect();
    let start = Instant::now();
    let order = mesh_tet::insertion_order(&points, 0);
    println!("order {:.3} s, first {}", start.elapsed().as_secs_f64(), order[0]);
    let start = Instant::now();
    let tets = mesh_tet::delaunay(&points).unwrap();
    let time = start.elapsed().as_secs_f64();
    println!("{} points, {} tetrahedra in {:.3} s: {:.0} per second", count, tets.count(), time, tets.count() as f64 / time);
}
