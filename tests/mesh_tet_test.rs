//! crates: fault geom_api mesh_core skin mesh_tet samples io meshcheck
//! build: release
//! The skins of sample meshes, filled with tetrahedra.

use std::time::Instant;

use geom_api::Geometry;
use mesh_core::Mesh;
use mesh_tet::{Volume, fill_skin};
use samples::{Random, shuffled, skin_of};

fn checked(name: &str, volume: &Volume, geometry: &dyn Geometry) -> meshcheck::Accepted {
    let mesh = volume.into_mesh(geometry).unwrap();
    match meshcheck::check(io::native(&mesh).as_bytes()) {
        Ok(accepted) => accepted,
        Err(found) => panic!("{}: {} found, first {}", name, found.count, found.first[0]),
    }
}

fn shapes() -> Vec<(String, Mesh, Box<dyn Geometry>)> {
    let mut all: Vec<(String, Mesh, Box<dyn Geometry>)> = Vec::new();
    fn add<G: Geometry + 'static>(all: &mut Vec<(String, Mesh, Box<dyn Geometry>)>, name: &str, (mesh, model): (Mesh, G)) {
        all.push((name.to_string(), mesh, Box::new(model)));
    }
    for n in [1, 2, 5] { add(&mut all, &format!("block {}", n), samples::block_model(n, [1.0, 2.0, 3.0])); }
    add(&mut all, "flat block", samples::block_model(6, [1.0, 1.0, 0.03]));
    for n in [1, 3] { add(&mut all, &format!("hollow block {}", n), samples::hollow_block_model(n)); }
    for n in [2, 6] { add(&mut all, &format!("cylinder {}", n), samples::cylinder_model(n)); }
    for n in [2, 8] { add(&mut all, &format!("ball {}", n), samples::ball_model(n)); }
    add(&mut all, "hollow ball", samples::hollow_ball_model(3, 0.6, 2));
    add(&mut all, "thin hollow ball", samples::hollow_ball_model(12, 0.98, 1));
    add(&mut all, "coarse thin hollow ball", samples::hollow_ball_model(5, 0.98, 1));
    add(&mut all, "thin tube", samples::tube_model([64, 1, 8], 0.99, 3.0));
    add(&mut all, "coarse thin tube", samples::tube_model([24, 1, 8], 0.99, 3.0));
    for n in [2, 4] { add(&mut all, &format!("ring {}", n), samples::ring_model(n)); }
    for n in [1, 4] { add(&mut all, &format!("two blocks {}", n), samples::two_blocks_model(n)); }
    for degrees in [30.0, 10.0, 3.0, 1.0] { add(&mut all, &format!("wedge {}", degrees), samples::wedge_model(5, degrees)); }
    all
}

fn main() {
    let mut random = Random(99);
    for (name, mesh, model) in shapes() {
        let skin = skin_of(&mesh, model.as_ref());
        for round in 0..3 {
            let skin = if round == 0 { skin.clone() } else { shuffled(&skin, &mut random) };
            let start = Instant::now();
            let volume = match fill_skin(model.as_ref(), skin) {
                Ok(volume) => volume,
                Err(fault) => panic!("{}, round {}: {}", name, round, fault),
            };
            let time = start.elapsed().as_secs_f64();
            volume.tets.check().unwrap();
            let accepted = checked(&name, &volume, model.as_ref());
            if round == 0 {
                println!("{:24} {:6} tets {:.4} s, {:?}, angle {:.2}", name, accepted.elements, time, volume.recovery, accepted.quality.smallest_angle.value);
            }
        }
    }
}
