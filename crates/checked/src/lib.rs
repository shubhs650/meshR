//! Makes a mesh, writes it, and lets the checker read what was written. Only what the checker accepts comes out.
//!
//! This is the one crate that uses both the engine and the checker. It passes nothing but the file's text from one to the other, and the
//! names of the nodes in a refusal back.

use std::collections::BTreeSet;
use std::fmt;

use fault::Fault;
use geom_api::Geometry;
use io::Solver;
use meshcheck::{Accepted, Refusals};
use pipeline::{Made, Order, Request, mesh_solids};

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
        let input = io::abaqus(&self.made.mesh, solver).map_err(Trouble::Fault)?;
        match meshcheck::check_with_abaqus(self.text.as_bytes(), input.as_bytes()) {
            Ok(_) => Ok(input),
            Err(found) => Err(Trouble::Refused(found)),
        }
    }
}

/// The elements are made again this often at most.
const ROUNDS: usize = 20;

/// Meshes the solids of a model. If the checker can't show that some curved facets are apart, the middle nodes of their sides give way
/// towards the straight ones, as far as the request allows, until it can.
pub fn mesh_checked(geometry: &dyn Geometry, request: &Request) -> Result<Checked, Trouble> {
    let mut made = mesh_solids(geometry, request).map_err(Trouble::Fault)?;
    let mut asked: Vec<[u32; 2]> = Vec::new();
    for rounds in 0.. {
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
