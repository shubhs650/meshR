//! What a shell, a beam or a 2D element has across its nodes. Preparing a model finds it, and a mesh carries it.

mod profile;

pub use profile::Profile;

/// What an element's cross-section adds to its nodes.
#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Solid,
    /// `offset` is how far the reference surface lies from the middle one, along the normal, in thicknesses.
    Shell { thickness: f64, offset: f64 },
    /// `direction` is the section's first axis. The second one is the direction of the element times the first. `offset` is how far the
    /// middle of the section is from the element's line, along these axes.
    Beam { profile: Profile, direction: [f64; 3], offset: [f64; 2] },
    /// A bar with joints at its ends, which takes no bending
    Truss { area: f64 },
    PlaneStress { thickness: f64 },
    PlaneStrain { thickness: f64 },
    Axisymmetric,
}

impl Section {
    /// The volume for each unit of area or length. None for solids, and for axisymmetric elements, where it depends on the radius
    pub fn extent(&self) -> Option<f64> {
        match self {
            Section::Solid | Section::Axisymmetric => None,
            Section::Shell { thickness, .. } | Section::PlaneStress { thickness } | Section::PlaneStrain { thickness } => Some(*thickness),
            Section::Beam { profile, .. } => Some(profile.stiffness()[0]),
            Section::Truss { area } => Some(*area),
        }
    }
}
