//! Decides whether a mesh file is valid. `docs/algorithms/tet-check.md`, `curved-tets.md`, `hex-check.md` and `shell-check.md` say what
//! that means and why the steps are enough.
//!
//! This crate shares the exact sign tests with the engine and nothing else, so that a mistake in the engine's tables or
//! its adjacency can't hide here as well. Keep it that way. Its other dependency, `tet_rules`, is a part of the checker
//! that is a crate of its own because it is proved, and the engine doesn't use it.

mod abaqus;
mod abaqus_joined;
mod abaqus_thin;
mod apart;
mod around;
mod at_once;
mod bend;
mod bricks;
mod cover;
mod crossing;
mod curved;
mod faces;
mod file;
mod flatness;
mod joined;
mod lines;
mod measures;
mod overlaps;
mod proved;
mod quality;
mod refusal;
mod thin;
mod ties;
mod tree;
mod whole;

use std::fmt;

pub use at_once::use_threads;
pub use crossing::{Triangle, meet};
pub use curved::{CurvedTriangle, shown_apart};
pub use file::{File, Kind, Section};
pub use flatness::Figures;
pub use joined::Joined;
pub use measures::Compared;
pub use proved::{Found, find_hints, hints_of_quads, hints_of_triangles};
pub use quality::{Extreme, Quality};
pub use refusal::{Refusal, Refusals};
pub use thin::Thin;
pub use tree::{Bounds, Tree};

/// What a valid file holds.
pub struct Accepted {
    pub is_second_order: bool,
    pub nodes: usize,
    pub elements: usize,
    pub bodies: usize,
    /// What hangs together by nodes, ties, links and springs
    pub parts: usize,
    /// If there is any of these but nodes
    pub joined: Option<Joined>,
    /// Pairs of bodies that may be in the same place, since the file says so
    pub overlaps: usize,
    pub measures: Vec<Compared>,
    /// If it has solid elements
    pub solid: Option<Solid>,
    /// If it has shells, beams or 2D elements
    pub thin: Option<Thin>,
}

/// What a mesh of solid elements holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub facets: usize,
    /// Pieces of the outer surface: one for each body and one more for each cavity, if no two touch
    pub pieces: usize,
    pub quality: Quality,
    /// How many tetrahedra, pyramids, wedges and hexahedra there are, and their volumes
    pub shapes: [(usize, f64); 4],
    /// How far a node of a tie is from what it is glued to at most, if there are ties
    pub widest: Option<f64>,
}

impl fmt::Display for Accepted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "nodes {}", self.nodes)?;
        writeln!(f, "elements {}, {} order", self.elements, if self.is_second_order { "second" } else { "first" })?;
        if let Some(solid) = &self.solid {
            let whole: f64 = solid.shapes.iter().map(|shape| shape.1).sum();
            let own = |(name, (count, volume)): (&str, (usize, f64))| format!("{} {} ({:.1}%)", name, count, 100.0 * volume / whole);
            let names = ["tetrahedra", "pyramids", "wedges", "hexahedra"];
            let shapes: Vec<String> = names.into_iter().zip(solid.shapes).filter(|shape| shape.1.0 > 0).rev().map(own).collect();
            if shapes.len() > 1 {
                writeln!(f, "by volume: {}", shapes.join(", "))?;
            }
            writeln!(f, "facets {}", solid.facets)?;
        }
        if let Some(thin) = &self.thin {
            writeln!(f, "triangles {}, quadrilaterals {}, lines {}", thin.triangles, thin.quadrilaterals, thin.lines)?;
        }
        writeln!(f, "bodies {}", self.bodies)?;
        if let Some(solid) = &self.solid {
            writeln!(f, "boundary pieces {}", solid.pieces)?;
        }
        if let Some(thin) = &self.thin {
            writeln!(f, "free edges {}, junctions {}, free ends of beams {}", thin.free_edges, thin.junctions, thin.free_ends)?;
        }
        writeln!(f, "connected parts {}", self.parts)?;
        if let Some(joined) = &self.joined {
            writeln!(f, "ties {}, with nodes up to {} apart from what they are glued to", joined.ties, joined.widest)?;
            writeln!(f, "links {}, up to {} long; springs {}, masses {}", joined.links, joined.longest, joined.springs, joined.masses)?;
        }
        if self.overlaps > 0 {
            writeln!(f, "overlaps {}: these pairs of bodies may be in the same place, and nothing joins them there", self.overlaps)?;
        }
        for compared in &self.measures {
            let what = match compared.kind {
                Kind::Body => "volume",
                Kind::Edge => "length",
                _ => "area",
            };
            let part = |of: f64| 100.0 * of / compared.of_geometry;
            let off = part(compared.of_mesh - compared.of_geometry);
            writeln!(
                f, "{} {} {} {} against {}: {:+.6}% off, {:+.6}% expected, give or take {:.6}%", what, compared.kind.name(), compared.entity,
                compared.of_mesh, compared.of_geometry, off, part(compared.difference), part(compared.allowance)
            )?;
        }
        let mut figures: Vec<(&str, Extreme)> = Vec::new();
        if let Some(Solid { quality, .. }) = &self.solid {
            figures.extend([
                ("smallest dihedral angle", quality.smallest_angle),
                ("largest dihedral angle", quality.largest_angle),
                ("smallest scaled Jacobian", quality.scaled_jacobian),
                ("largest aspect ratio", quality.aspect),
            ]);
            figures.extend(quality.radius_ratio.map(|extreme| ("smallest radius ratio", extreme)));
            figures.extend(quality.warp.map(|extreme| ("largest warp in degrees", extreme)));
            figures.extend(quality.evenness.map(|extreme| ("least determinant over the mean one, at least", extreme)));
        }
        if let Some(of) = self.thin.and_then(|thin| thin.figures) {
            figures.extend([
                ("smallest corner angle", of.smallest_angle),
                ("largest corner angle", of.largest_angle),
                ("largest aspect ratio", of.aspect),
                ("largest skew", of.skew),
                ("largest warp in degrees", of.warp),
                ("smallest scaled Jacobian", of.scaled_jacobian),
            ]);
        }
        for (name, extreme) in figures {
            writeln!(f, "{} {:.4} in element {}", name, extreme.value, extreme.element)?;
        }
        Ok(())
    }
}

/// Checks the text of a file. What it refuses comes from the first step that found anything.
pub fn check(text: &[u8]) -> Result<Accepted, Refusals> {
    judge(&file::read(text)?)
}

/// Checks the text of a file, and then whether an Abaqus input file holds exactly the same mesh, with names for its parts.
pub fn check_with_abaqus(text: &[u8], input: &[u8]) -> Result<Accepted, Refusals> {
    let accepted = check(text)?;
    compare_with_abaqus(text, input)?;
    Ok(accepted)
}

/// Checks only that an Abaqus input file holds exactly the same mesh as a text that `check` has accepted.
pub fn compare_with_abaqus(accepted: &[u8], input: &[u8]) -> Result<(), Refusals> {
    abaqus::compare(&file::read(accepted)?, input)
}

fn judge(file: &File) -> Result<Accepted, Refusals> {
    thin::check_tags(file)?;
    let parts = file.split();
    let (solid, thin, measures) = match &parts {
        Some([solid, thin]) => {
            joined::check_hinges(file)?;
            let ((solid, mut measures), (thin, more)) = (of_all_solids(solid)?, thin::judge(thin)?);
            measures.extend(more);
            (Some(solid), Some(thin), measures)
        }
        None if file.is_thin() => {
            if !file.overlaps.is_empty() {
                return Err(refusal::one("bad-overlap", String::from("the file has overlaps and no solid elements")));
            }
            let (thin, measures) = thin::judge(file)?;
            (None, Some(thin), measures)
        }
        None => {
            let (solid, measures) = of_all_solids(file)?;
            (Some(solid), None, measures)
        }
    };
    let held = joined::Held::of(file);
    if parts.is_some() {
        joined::check_nodes(file, &held)?;
        joined::check_between(file)?;
    }
    let widest = solid.as_ref().and_then(|solid| solid.widest).unwrap_or(0.0);
    let joined = joined::check(file, &held, widest)?;
    Ok(Accepted {
        is_second_order: file.is_second_order(),
        nodes: file.nodes.len(),
        elements: file.elements(),
        bodies: file.bodies().len(),
        parts: joined::parts(file, &held)?,
        joined: Some(joined).filter(|joined| joined.ties + joined.links + joined.springs + joined.masses > 0),
        overlaps: file.overlaps.len(),
        measures,
        solid,
        thin,
    })
}

fn of_all_solids(file: &File) -> Result<(Solid, Vec<Compared>), Refusals> {
    if file.overlaps.is_empty() { of_solids(file) } else { overlaps::judge(file) }
}

fn of_solids(file: &File) -> Result<(Solid, Vec<Compared>), Refusals> {
    if !file.has_tets_alone() {
        let judged = bricks::judge(file)?;
        let widest = judged.furthest.map(|(_, distance)| distance);
        return Ok((Solid { facets: file.outlines.len(), pieces: judged.pieces, quality: judged.quality, shapes: judged.shapes, widest }, judged.measures));
    }
    faces::check_elements(file)?;
    faces::check_nodes(file)?;
    faces::check_faces(file)?;
    lines::check_lines(file)?;
    let (pieces, _) = faces::boundary_pieces(file)?;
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
    let mut quality = quality::measure(file)?;
    quality.evenness = curved.map(|(elements, _)| elements.evenness);
    let volume = measures.iter().filter(|own| own.kind == Kind::Body).map(|own| own.of_mesh).sum();
    let shapes = [(file.tets.len(), volume), (0, 0.0), (0, 0.0), (0, 0.0)];
    Ok((Solid { facets: file.facets.len(), pieces: pieces.len(), quality, shapes, widest: None }, measures))
}
