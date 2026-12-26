//! Reads solids and sheets from STEP files into a model that answers as `geom_api` asks. `docs/algorithms/step-import.md` has the
//! steps, and what is refused.

mod bodies;
mod build;
mod entities;
mod shapes;
mod units;

use fault::{Fault, Reason, Subject};
use geom_api::vector::scale;
use geom_model::Draft;
use geom_shape::Place;
use step_file::File;

pub use bodies::NO_BODIES;
pub use build::{EDGE_OFF_CURVE, SENSE_IGNORED};
pub use entities::CONTENT;
pub use geom_model::{EDGE_OFF_SURFACE, LOOPS_REVERSED, Model, OPEN_FACE};

/// A note: the file has surfaces or wires beside its solids, which aren't read.
pub const LEFT_OUT: Reason = Reason("left-out");

/// A model and what its numbers mean
#[derive(Clone, Debug)]
pub struct Import {
    pub model: Model,
    /// The name of the unit of length, such as `mm`, and its size
    pub unit: String,
    pub metres: f64,
    /// How exact the file says it is, in the model's unit
    pub uncertainty: f64,
    /// What was changed or left out
    pub notes: Vec<Fault>,
    /// Solids whose faces don't close. `read` never lets them through, and `read_open` does, for someone who repairs them.
    pub open: Vec<Fault>,
}

/// If a file doesn't say how exact it is, this part of a unit counts.
const UNCERTAINTY: f64 = 1e-6;

/// Reads the text of a STEP file.
pub fn read(text: &[u8]) -> Result<Import, Fault> {
    let import = read_open(text, None, 0.0)?;
    match import.open.first() {
        Some(fault) => Err(fault.clone()),
        None => Ok(import),
    }
}

/// Reads the text of a STEP file whose solids may be open. Their volumes mean nothing. `unit` is the name of the model's unit of length and its
/// size in metres, if that isn't to be the file's. Vertices may be up to `tolerance` away from their edges and edges from their faces, or more if the
/// file's own exactness or their size allows it.
pub fn read_open(text: &[u8], unit: Option<(&str, f64)>, tolerance: f64) -> Result<Import, Fault> {
    let file = File::read(text)?;
    let bodies = bodies::bodies(&file)?;
    let mut first = bodies.found[0].units.clone();
    if let Some((name, metres)) = unit {
        first.uncertainty = first.uncertainty.map(|given| given * first.metres / metres);
        first.name = String::from(name);
        first.metres = metres;
    }
    let mut notes = Vec::new();
    if bodies.loose_sheets > 0 {
        let detail = format!("{} surfaces beside the solids aren't read", bodies.loose_sheets);
        notes.push(Fault::new(LEFT_OUT, Subject::Request, detail));
    }
    let uncertainty = first.uncertainty.filter(|given| *given > 0.0 && given.is_finite()).unwrap_or(UNCERTAINTY);
    let mut draft = Draft { uncertainty, tolerance, ..Draft::default() };
    let mut names: Vec<String> = Vec::new();
    for found in &bodies.found {
        let own = entities::part(found.item, &["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "SHELL_BASED_SURFACE_MODEL"]);
        let own = own.map_or("", |part| part.text(0));
        let name = [own, found.product].into_iter().find(|name| !name.is_empty() && *name != "NONE").unwrap_or("body");
        let mut full = String::from(name);
        let mut count = 1;
        while names.contains(&full) {
            count += 1;
            full = format!("{}:{}", name, count);
        }
        names.push(full.clone());
        let place = Place { origin: scale(found.place.origin, 1.0 / first.metres), ..found.place };
        let shapes = shapes::Shapes { file: &file, size: found.units.metres / first.metres, radians: found.units.radians, place, uncertainty };
        let mut builder = build::Builder::new(shapes);
        builder.add_body(found, full, &mut draft)?;
        notes.append(&mut builder.notes);
    }
    let finished = draft.finish()?;
    Ok(Import { model: finished.model, unit: first.name, metres: first.metres, uncertainty, notes, open: finished.open })
}
