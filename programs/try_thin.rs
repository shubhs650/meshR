//! crates: arena fault geom_api geom_shape geom_model geom_source virtual_topo prep idealise
//! build: release
//! Makes a sheet of each solid of a STEP file and says what came of it: `try_thin FILE [TAPER]`.

use std::time::Instant;

use geom_api::Geometry;
use idealise::Limits;
use prep::Work;

fn main() {
    let name = std::env::args().nth(1).expect("a file");
    let taper = std::env::args().nth(2).map_or(Limits::default().taper, |taper| taper.parse().expect("a number"));
    let import = geom_source::read(&std::fs::read(&name).expect("a file that can be read")).unwrap_or_else(|fault| panic!("{}", fault));
    let mut work = Work::new(import.model, Vec::new());
    work.merge_same_faces(1e-6);
    let model = work.model();
    for body in 0..model.topology().bodies.len() {
        let start = Instant::now();
        match idealise::thin(model, body, &Limits { taper, ..Limits::default() }) {
            Ok(thinned) => {
                let [solid, sheet] = thinned.volume;
                println!("{}: {} faces, volume {:.6e} of {:.6e}, {:.0} ms", name, thinned.plates.len(), sheet, solid, start.elapsed().as_secs_f64() * 1e3);
                for (face, plate) in thinned.draft.faces.iter().zip(&thinned.plates) {
                    let area = face.known.as_ref().map_or(0.0, |known| known.area.value);
                    println!(
                        "  {} area {:.3} thickness {:.4} from {:.4} to {:.4}, offset {:.4}, front {:?}, back {:?}, loops {:?}",
                        face.name, area, plate.thickness, plate.range[0], plate.range[1], plate.offset, plate.front, plate.back, face.loops
                    );
                }
            }
            Err(fault) => println!("{}: {}", name, fault),
        }
    }
}
