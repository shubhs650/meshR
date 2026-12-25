//! How slender a solid is and how thin its walls are, which tells whether beams or shells are fair to it

use fault::Fault;
use geom_model::Model;
use section::Profile;

use crate::members::member;
use crate::walls::Side;
use crate::{Limits, thin};

/// A straight member of a frame
#[derive(Clone, Debug)]
pub struct Slender {
    pub profile: Profile,
    pub length: f64,
    /// The larger side of a rectangle around its section
    pub width: f64,
    /// The faces at its ends
    pub ends: Vec<usize>,
}

/// A wall of a solid
#[derive(Clone, Copy, Debug)]
pub struct Plank {
    pub thickness: f64,
    /// The width of the largest circle in a face of it or of those into which it goes on, or its own radius of curvature if that is less
    pub span: f64,
    pub volume: f64,
}

/// A solid that is all walls
#[derive(Clone, Debug)]
pub struct Walled {
    pub walls: Vec<Plank>,
    /// The faces at the ends of walls
    pub ends: Vec<usize>,
}

impl Walled {
    /// Which part of the volume is in walls no thicker than this part of their span
    pub fn thin_part(&self, limit: f64) -> f64 {
        let sum = |only_thin: bool| -> f64 {
            self.walls.iter().filter(|wall| !only_thin || wall.thickness <= limit * wall.span).map(|wall| wall.volume).sum()
        };
        // A sum of nothing is -0.
        (sum(true) + 0.0) / sum(false)
    }
}

/// The member that a solid is, or why it is none
pub fn slender(model: &Model, body: usize, limits: &Limits) -> Result<Slender, Fault> {
    let draft = model.draft();
    let member = member(model, &draft, body, limits)?;
    let [low, high] = member.around;
    let ends = draft.bodies[body].shells.iter().flatten().map(|side| side.0).filter(|face| !member.sides.contains(face)).collect();
    Ok(Slender { length: member.extent[1] - member.extent[0], width: (high[0] - low[0]).max(high[1] - low[1]), ends, profile: member.profile })
}

/// The walls of which a solid is made, or why a sheet can't stand for it
pub fn walled(model: &Model, body: usize, limits: &Limits) -> Result<Walled, Fault> {
    let thinned = thin(model, body, limits)?;
    let sides: Vec<Side> = (0..thinned.plates.len()).map(|face| Side::new(&thinned.draft, face, true)).collect();
    let walls = thinned.plates.iter().enumerate().map(|(face, plate)| {
        let side = &sides[face];
        let bend = |point: &[f64; 3]| side.surface.at(side.surface.project(*point).uv).bends().map_or(0.0, |bends| bends[0].abs().max(bends[1].abs()));
        let most = side.places.iter().map(bend).fold(0.0, f64::max);
        let width = thinned.plates.iter().zip(&sides).filter(|(other, _)| other.run == plate.run).map(|(_, side)| side.width).fold(0.0, f64::max);
        let area = thinned.draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value);
        Plank { thickness: plate.thickness, span: if most * width > 1.0 { 1.0 / most } else { width }, volume: area * plate.thickness }
    });
    let walls = walls.collect();
    Ok(Walled { walls, ends: thinned.ends.keys().copied().collect() })
}
