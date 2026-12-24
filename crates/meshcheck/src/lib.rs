//! Decides whether a mesh file is valid. `docs/algorithms/tet-check.md` and `curved-tets.md` say what that means and why the steps
//! are enough.
//!
//! This crate shares the exact sign tests with the engine and nothing else, so that a mistake in the engine's tables or
//! its adjacency can't hide here as well. Keep it that way. Its other dependency, `tet_rules`, is a part of the checker
//! that is a crate of its own because it is proved, and the engine doesn't use it.

mod abaqus;
mod apart;
mod cover;
mod crossing;
mod curved;
mod faces;
mod file;
mod lines;
mod measures;
mod proved;
mod quality;
mod refusal;
mod tree;

use std::fmt;

pub use crossing::{Triangle, meet};
pub use curved::{CurvedTriangle, shown_apart};
pub use file::{File, Kind};
pub use measures::Compared;
pub use proved::{Found, find_hints};
pub use quality::{Extreme, Quality};
pub use refusal::{Refusal, Refusals};
pub use tree::{Bounds, Tree};

/// What a valid file holds.
pub struct Accepted {
    pub is_second_order: bool,
    pub nodes: usize,
    pub elements: usize,
    pub facets: usize,
    pub bodies: usize,
    /// Pieces of the outer surface: one for each body and one more for each cavity, if no two touch
    pub pieces: usize,
    pub measures: Vec<Compared>,
    pub quality: Quality,
}

impl fmt::Display for Accepted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "nodes {}", self.nodes)?;
        writeln!(f, "elements {}, {} order", self.elements, if self.is_second_order { "second" } else { "first" })?;
        writeln!(f, "facets {}", self.facets)?;
        writeln!(f, "bodies {}", self.bodies)?;
        writeln!(f, "boundary pieces {}", self.pieces)?;
        for compared in &self.measures {
            let what = if compared.kind == Kind::Body { "volume" } else { "area" };
            let part = |of: f64| 100.0 * of / compared.of_geometry;
            let off = part(compared.of_mesh - compared.of_geometry);
            writeln!(
                f, "{} {} {} {} against {}: {:+.6}% off, {:+.6}% expected, give or take {:.6}%", what, compared.kind.name(), compared.entity,
                compared.of_mesh, compared.of_geometry, off, part(compared.difference), part(compared.allowance)
            )?;
        }
        let quality = &self.quality;
        for (name, extreme) in [
            ("smallest dihedral angle", quality.smallest_angle),
            ("largest dihedral angle", quality.largest_angle),
            ("smallest radius ratio", quality.radius_ratio),
            ("smallest scaled Jacobian", quality.scaled_jacobian),
            ("largest aspect ratio", quality.aspect),
        ] {
            writeln!(f, "{} {:.4} in element {}", name, extreme.value, extreme.element)?;
        }
        match quality.evenness {
            Some(extreme) => writeln!(f, "least determinant over the mean one, at least {:.4} in element {}", extreme.value, extreme.element),
            None => Ok(()),
        }
    }
}

/// Checks the text of a file. What it refuses comes from the first step that found anything.
pub fn check(text: &[u8]) -> Result<Accepted, Refusals> {
    judge(&file::read(text)?)
}

/// Checks the text of a file, and then whether an Abaqus input file holds exactly the same mesh, with names for its parts.
pub fn check_with_abaqus(text: &[u8], input: &[u8]) -> Result<Accepted, Refusals> {
    let file = file::read(text)?;
    let accepted = judge(&file)?;
    abaqus::compare(&file, input)?;
    Ok(accepted)
}

fn judge(file: &File) -> Result<Accepted, Refusals> {
    faces::check_elements(file)?;
    faces::check_nodes(file)?;
    faces::check_faces(file)?;
    lines::check_lines(file)?;
    let pieces = faces::boundary_pieces(file)?;
    crossing::check_boundary(file)?;
    cover::check_cover(file, &pieces)?;
    proved::check_agreement(file)?;
    let curved = if file.is_second_order() {
        let middles = curved::check_middles(file)?;
        let elements = curved::check_elements(file)?;
        curved::check_boundary(file, &middles)?;
        Some((elements, curved::areas(file, &middles)))
    } else {
        None
    };
    let measures = measures::check_measures(file, curved.as_ref())?;
    let mut quality = quality::measure(file);
    quality.evenness = curved.map(|(elements, _)| elements.evenness);
    Ok(Accepted {
        is_second_order: file.is_second_order(),
        nodes: file.nodes.len(),
        elements: file.tets.len(),
        facets: file.facets.len(),
        bodies: file.bodies().len(),
        pieces: pieces.len(),
        measures,
        quality,
    })
}
