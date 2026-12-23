//! crates: meshcheck
//! Checks a mesh file: `meshcheck FILE`. It exits with 0 if the file is valid, 1 if not, and 2 if it can't be read.

use std::io::Read;
use std::process::ExitCode;

use meshcheck::{Accepted, Kind, check};

fn report(accepted: &Accepted) {
    println!("valid");
    println!("nodes {}", accepted.nodes);
    println!("elements {}, {} order", accepted.elements, if accepted.is_second_order { "second" } else { "first" });
    println!("facets {}", accepted.facets);
    println!("bodies {}", accepted.bodies);
    println!("boundary pieces {}", accepted.pieces);
    for compared in &accepted.measures {
        let what = if compared.kind == Kind::Body { "volume" } else { "area" };
        let part = |of: f64| 100.0 * of / compared.of_geometry;
        let off = part(compared.of_mesh - compared.of_geometry);
        println!(
            "{} {} {} {} against {}: {:+.6}% off, {:+.6}% expected, give or take {:.6}%",
            what, compared.kind.name(), compared.entity, compared.of_mesh, compared.of_geometry, off,
            part(compared.difference), part(compared.allowance)
        );
    }
    let quality = &accepted.quality;
    for (name, extreme) in [
        ("smallest dihedral angle", quality.smallest_angle),
        ("largest dihedral angle", quality.largest_angle),
        ("smallest radius ratio", quality.radius_ratio),
        ("smallest scaled Jacobian", quality.scaled_jacobian),
        ("largest aspect ratio", quality.aspect),
    ] {
        println!("{} {:.4} in element {}", name, extreme.value, extreme.element);
    }
    if let Some(extreme) = quality.evenness {
        println!("least determinant over the mean one, at least {:.4} in element {}", extreme.value, extreme.element);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let [_, path] = &args[..] else {
        eprintln!("usage: meshcheck FILE");
        return ExitCode::from(2);
    };
    let mut text = Vec::new();
    let read = std::fs::File::open(path).and_then(|mut file| file.read_to_end(&mut text));
    if let Err(error) = read {
        eprintln!("{}: {}", path, error);
        return ExitCode::from(2);
    }
    match check(&text) {
        Ok(accepted) => {
            report(&accepted);
            ExitCode::SUCCESS
        }
        Err(refusals) => {
            println!("refused: {} found", refusals.count);
            for refusal in &refusals.first {
                println!("{}", refusal);
            }
            ExitCode::from(1)
        }
    }
}
