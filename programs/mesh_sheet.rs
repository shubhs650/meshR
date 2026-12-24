//! crates: arena exact fault geom_api geom_shape geom_model virtual_topo prep size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline io tet_rules meshcheck checked model_samples
//! build: release
//! Meshes one of the sheets that tests use: `mesh_sheet NAME triangles|mostly-quads|quads 1|2 SIZE TURN OUTPUT.vtk`

use arena::Id;
use checked::mesh_checked;
use pipeline::{Cells, Order, Request};
use survey::Wishes;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, cells, order, size, turn, output] = &args[..] else {
        eprintln!("mesh_sheet NAME triangles|mostly-quads|quads 1|2 SIZE TURN OUTPUT.vtk");
        std::process::exit(2);
    };
    let sheets = model_samples::sheets();
    let Some(sample) = sheets.iter().find(|sample| sample.name == name.as_str()) else {
        eprintln!("there are: {}", sheets.iter().map(|sample| sample.name).collect::<Vec<&str>>().join(", "));
        std::process::exit(2);
    };
    let cells = match cells.as_str() { "triangles" => Cells::Triangles, "quads" => Cells::Quads, _ => Cells::MostlyQuads };
    let request = Request {
        faces: sample.faces.iter().enumerate().map(|(face, section)| (Id::new(face), section.clone(), 0)).collect(),
        edges: sample.edges.iter().map(|(edge, section)| (Id::new(*edge), section.clone(), 0)).collect(),
        order: if order == "2" { Order::Second } else { Order::First },
        cells,
        ..Request::with(Wishes { turn: turn.parse().expect("a turn"), ..Wishes::new(size.parse().expect("a size")) })
    };
    match mesh_checked(&sample.model, &request) {
        Ok(found) => {
            std::fs::write(output, io::vtk(&found.made.mesh)).expect("the output can be written");
            println!("{:?}\n{:?}", found.accepted.thin, found.made.steps);
        }
        Err(trouble) => {
            println!("refused: {}", trouble);
            std::process::exit(1);
        }
    }
}
