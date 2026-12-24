//! crates: arena geom_api geom_shape geom_source mesh_line survey size_field
use arena::Id;
use geom_api::Geometry;
use geom_api::vector::distance;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let import = geom_source::read(&std::fs::read(&args[1]).unwrap()).unwrap_or_else(|f| panic!("{}", f));
    let model = &import.model;
    let topology = model.topology();
    println!("uncertainty {:e}", import.uncertainty);
    for number in &args[2..] {
        let face = Id::new(number.parse().unwrap());
        println!("face {} {} area {:?} gap {:?}", number, topology.faces[face].name, model.area(face), model.gap_of_face(face));
        for (k, range) in model.face_range(face).iter().enumerate() { println!("  range {} {:?}", k, range); }
        for ring in &topology.faces[face].loops {
            println!(" loop");
            let mut last = None;
            for step in &ring.edges {
                let range = model.edge_range(step.edge);
                let [a, b] = [range.low, range.high].map(|t| model.on_edge(step.edge, t).point);
                let [a, b] = if step.is_forward { [a, b] } else { [b, a] };
                println!("  edge {} {} {} length {:.6} off {:.2e} jump {:.2e} from {:?} to {:?}", step.edge.index(), topology.edges[step.edge].name, step.is_forward, model.length(step.edge).value, model.gap_of_edge(step.edge), last.map_or(0.0, |last| distance(last, a)), a, b);
                last = Some(b);
                if args[1].contains("S9") {
                    let sizes = size_field::Uniform(20.0);
                    let cuts = mesh_line::cut(model, &sizes, step.edge).unwrap();
                    println!("   {:?}", cuts.iter().map(|&t| model.on_edge(step.edge, t).point).collect::<Vec<_>>());
                }
            }
        }
        println!("  points {:?}", topology.faces[face].points.iter().map(|&v| topology.vertices[v].point).collect::<Vec<_>>());
    }
}
