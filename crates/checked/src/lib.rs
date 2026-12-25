//! Makes a mesh, writes it, and lets the checker read what was written. Only what the checker accepts comes out.
//!
//! This is the one crate that uses both the engine and the checker. It passes nothing but the file's text from one to the other, and the
//! names of the nodes in a refusal back.

use std::collections::BTreeSet;
use std::fmt;

use fault::Fault;
use geom_api::Geometry;
use io::Solver;
use mesh_core::Mesh;
use meshcheck::{Accepted, Refusals};
use pipeline::{Made, Order, Request, mesh};

/// A mesh that the checker accepted
pub struct Checked {
    pub made: Made,
    /// The file in our own format, as the checker read it
    pub text: String,
    pub accepted: Accepted,
    /// How often the elements were made again because the checker could not show that curved facets are apart
    pub rounds: usize,
}

/// Why there is no mesh
pub enum Trouble {
    /// The engine refuses
    Fault(Fault),
    /// The checker refuses what the engine made
    Refused(Refusals),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::Fault(fault) => write!(f, "{}", fault),
            Trouble::Refused(found) => write!(f, "{} ({} found by the checker)", found.first[0], found.count),
        }
    }
}

impl Checked {
    /// The mesh as an input file for a solver, in which the checker found the same mesh
    pub fn abaqus(&self, solver: Solver) -> Result<String, Trouble> {
        abaqus(&self.made.mesh, &self.text, solver)
    }
}

/// A mesh in our own format, which was made some other time, if the checker accepts it
pub struct Kept {
    pub mesh: Mesh,
    pub accepted: Accepted,
    text: String,
}

impl Kept {
    pub fn read(text: String) -> Result<Kept, Trouble> {
        let accepted = meshcheck::check(text.as_bytes()).map_err(Trouble::Refused)?;
        let mesh = io::read_native(&text).map_err(Trouble::Fault)?;
        Ok(Kept { mesh, accepted, text })
    }

    /// As `Checked::abaqus`
    pub fn abaqus(&self, solver: Solver) -> Result<String, Trouble> {
        abaqus(&self.mesh, &self.text, solver)
    }
}

fn abaqus(mesh: &Mesh, text: &str, solver: Solver) -> Result<String, Trouble> {
    let input = io::abaqus(mesh, solver).map_err(Trouble::Fault)?;
    meshcheck::compare_with_abaqus(text.as_bytes(), input.as_bytes()).map_err(Trouble::Refused)?;
    Ok(input)
}

/// The elements are made again this often at most.
const ROUNDS: usize = 20;

/// Meshes a model. If the checker can't show that some curved facets are apart, the middle nodes of their sides give way
/// towards the straight ones, as far as the request allows, until it can.
pub fn mesh_checked(geometry: &dyn Geometry, request: &Request) -> Result<Checked, Trouble> {
    let mut made = mesh(geometry, request).map_err(Trouble::Fault)?;
    let mut asked: Vec<[u32; 2]> = Vec::new();
    for rounds in 0.. {
        crew::begin("the check of the mesh");
        let text = io::native(&made.mesh);
        let found = match meshcheck::check(text.as_bytes()) {
            Ok(accepted) => return Ok(Checked { made, text, accepted, rounds }),
            Err(found) => found,
        };
        let sides: BTreeSet<[u32; 2]> = found
            .first
            .iter()
            .flat_map(|refusal| &refusal.facets)
            .flat_map(|&[a, b, c]| [[a.min(b), a.max(b)], [b.min(c), b.max(c)], [a.min(c), a.max(c)]])
            .collect();
        if rounds == ROUNDS || request.order == Order::First || sides.is_empty() {
            return Err(Trouble::Refused(found));
        }
        asked.extend(sides);
        let before = made.curved.clone();
        made.straighten(geometry, request, &asked).map_err(Trouble::Fault)?;
        // The same mesh would be refused again.
        if made.curved == before {
            return Err(Trouble::Refused(found));
        }
    }
    unreachable!("the last round returns")
}
