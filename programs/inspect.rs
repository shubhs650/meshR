//! crates: fault arena geom_api geom_model geom_source
//! build: release
//! Says what a STEP file holds: `inspect FILE...`
use std::time::Instant;

use geom_api::Geometry;

fn main() {
    let mut refused = 0;
    let mut count = 0;
    for path in std::env::args().skip(1) {
        count += 1;
        let name = path.rsplit('/').next().unwrap_or(&path);
        let text = std::fs::read(&path).expect("the file can be read");
        let start = Instant::now();
        match geom_source::read(&text) {
            Ok(import) => {
                let model = &import.model;
                let all = model.topology();
                let volumes: Vec<f64> = all.bodies.ids().map(|body| model.volume(body).value).collect();
                let error: f64 = all.bodies.ids().map(|body| model.volume(body).error).sum();
                let area: f64 = all.faces.ids().map(|face| model.area(face).value).sum();
                let gap = all.faces.ids().map(|face| model.gap_of_face(face).0).fold(0.0, f64::max);
                println!(
                    "read {}: {} bodies, {} faces, {} edges, {} vertices, volume {:?} ± {:.1e}, area {}, unit {}, gap {:.1e}, {} notes, {:.3} s",
                    name, all.bodies.len(), all.faces.len(), all.edges.len(), all.vertices.len(), volumes, error, area, import.unit, gap,
                    import.notes.len(), start.elapsed().as_secs_f64()
                );
            }
            Err(fault) => {
                refused += 1;
                println!("refused {}: {}", name, fault);
            }
        }
    }
    println!("{} files, {} refused", count, refused);
}
