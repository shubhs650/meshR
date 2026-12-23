//! crates: exact fault geom_api geom_analytic size_field mesh_core skin mesh_tet optimise samples io meshcheck
//! build: release
//! Meshes a sample and tells time and quality: tet_quality NAME N SIZE

use std::time::Instant;

use geom_api::Geometry;
use mesh_core::Mesh;
use mesh_tet::{EDGES, Options, Tets, Volume, fill, fill_skin};
use samples::skin_of;
use size_field::Uniform;

fn angles(tets: &Tets, tet: u32) -> [f64; 6] {
    let corners = tets.corners(tet).map(|node| { let p = tets.node(node); [p.x() as f64, p.y() as f64, p.z() as f64] });
    use geom_api::vector::{cross, dot, length, sub};
    EDGES.map(|[a, b, c, d]| {
        let (u, v) = (cross(sub(corners[b], corners[a]), sub(corners[c], corners[a])), cross(sub(corners[b], corners[a]), sub(corners[d], corners[a])));
        length(cross(u, v)).atan2(dot(u, v)).to_degrees()
    })
}

fn tell(name: &str, volume: &Volume, seconds: f64) {
    let tets = &volume.tets;
    let mut rows = [0usize; 9];
    let (mut least, mut most, mut typical) = (180.0f64, 0.0f64, 0.0);
    let mut lengths = (0.0, 0usize);
    for tet in tets.all() {
        let all = angles(tets, tet);
        let small = all.iter().fold(180.0f64, |a, &b| a.min(b));
        least = least.min(small);
        most = all.iter().fold(most, |a, &b| a.max(b));
        typical += small;
        let row = [1.0, 5.0, 10.0, 15.0, 20.0, 30.0, 40.0, 50.0].iter().position(|&end| small < end).unwrap_or(8);
        rows[row] += 1;
        for [a, b, _, _] in EDGES {
            let corners = tets.corners(tet);
            let (p, q) = (volume.skin.frame.position(tets.node(corners[a])), volume.skin.frame.position(tets.node(corners[b])));
            lengths = (lengths.0 + geom_api::vector::distance(p, q), lengths.1 + 1);
        }
    }
    let count = tets.count();
    println!("{:10} {:8} tets {:7.3} s {:8.0}/s angles {:5.2} to {:6.2}, mean smallest {:.1}, mean edge {:.4}", name, count, seconds, count as f64 / seconds, least, most, typical / count as f64, lengths.0 / lengths.1 as f64);
    println!("           smallest angle below 1, 5, 10, 15, 20, 30, 40, 50, more: {:?}", rows);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: usize = args[2].parse().unwrap();
    let size: f64 = args[3].parse().unwrap();
    let angle: f64 = args.get(4).map_or(30.0, |word| word.parse().unwrap());
    let (mesh, model): (Mesh, Box<dyn Geometry>) = match args[1].as_str() {
        "block" => { let (mesh, model) = samples::block_model(n, [1.0; 3]); (mesh, Box::new(model)) }
        "cylinder" => { let (mesh, model) = samples::cylinder_model(n); (mesh, Box::new(model)) }
        "ball" => { let (mesh, model) = samples::ball_model(n); (mesh, Box::new(model)) }
        "ring" => { let (mesh, model) = samples::ring_model(n); (mesh, Box::new(model)) }
        "shell" => { let (mesh, model) = samples::hollow_ball_model(n, 0.98, 1); (mesh, Box::new(model)) }
        _ => panic!("no such sample"),
    };
    let skin = skin_of(&mesh, model.as_ref());
    println!("{} triangles", skin.triangles.len());
    let start = Instant::now();
    let volume = fill_skin(model.as_ref(), skin.clone()).unwrap_or_else(|fault| panic!("{}", fault));
    tell("skin only", &volume, start.elapsed().as_secs_f64());
    let start = Instant::now();
    let mut volume = fill(model.as_ref(), skin, &Uniform(size), Options::default()).unwrap_or_else(|fault| panic!("{}", fault));
    tell("refined", &volume, start.elapsed().as_secs_f64());
    let start = Instant::now();
    let outcome = optimise::optimise(&mut volume, optimise::Goals { angle, ..Default::default() });
    tell("optimised", &volume, start.elapsed().as_secs_f64());
    println!("{:?}", outcome);
    let mut ring = mesh_tet::Ring::default();
    let mut shown = 0;
    for tet in volume.tets.all() {
        let all = angles(&volume.tets, tet);
        if all.iter().all(|&angle| angle > 5.0) || shown > 5 { continue; }
        shown += 1;
        let corners = volume.tets.corners(tet);
        println!("tet {:?} inside {:?} angles {:.1?} walls {:?} lengths {:.4?}", corners, corners.map(|node| !volume.is_on_skin(node)), all, [0, 1, 2, 3].map(|k| volume.tets.is_shut(tet, k)), EDGES.map(|[i, j, _, _]| geom_api::vector::distance(volume.skin.frame.position(volume.tets.node(corners[i])), volume.skin.frame.position(volume.tets.node(corners[j])))));
        for [i, j, _, _] in EDGES {
            let closed = volume.tets.ring(tet, corners[i], corners[j], &mut ring);
            println!("   edge {} {} closed {} ring {:?} {:?}", corners[i], corners[j], closed, ring.nodes, ring.nodes.iter().map(|&node| !volume.is_on_skin(node)).collect::<Vec<_>>());
        }
    }
    volume.tets.check().unwrap();
    let mesh = volume.into_mesh(model.as_ref()).unwrap_or_else(|fault| panic!("{}", fault));
    match meshcheck::check(io::native(&mesh).as_bytes()) { Ok(_) => println!("accepted"), Err(found) => println!("REFUSED: {}", found.first[0]) }
}
