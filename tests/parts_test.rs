//! crates: section arena fault geom_api geom_model prep idealise pipeline io mesh_core survey meshcheck checked job
//! build: release
//! Parts of the collection that once were broken, refused or never done, cut and meshed with hexahedra again. `tests/corpus/run.py` judges the
//! whole collection by other means. This is what has to stay as it is in the few that each showed a fault of its own.

use checked::Trouble;
use geom_api::Geometry;
use job::{mesh, prepare, read};

struct Part {
    file: &'static str,
    /// A part of the diagonal
    size: u32,
    pieces: usize,
    /// How many elements are too few and too many
    elements: [usize; 2],
    /// What the worst corner's scaled Jacobian has to reach, in the first and in the second order
    worst: [f64; 2],
}

const fn part(file: &'static str, size: u32, pieces: usize, elements: [usize; 2], worst: [f64; 2]) -> Part {
    Part { file, size, pieces, elements, worst }
}

const PARTS: [Part; 11] = [
    // Five ridges that turn by 54 degrees: layers follow the ridges, and the ends are no discs.
    part("freeform/star_column", 10, 1, [8937, 10923], [0.697, 0.697]),
    // A steep move of the hole from one end to the other
    part("pierced/plate_slanted_hole", 10, 1, [1462, 1786], [0.257, 0.255]),
    // A groove that only inner nodes can give way to. In the second order the elements at its bottom are only just valid.
    part("turned/pulley", 10, 4, [5976, 7304], [0.169, 0.0]),
    // Two equal pipes meet in halves of ellipses, whose planes are the only good cuts.
    part("combined/tee_equal", 12, 3, [221, 271], [0.487, 0.487]),
    // No edge says where to cut a ring. It takes a plane through its axis.
    part("turned/torus", 5, 2, [907, 1109], [0.8, 0.8]),
    part("turned/napkin_ring", 10, 2, [178, 218], [0.341, 0.341]),
    // Only the inside of a face bends, not its edges.
    part("freeform/bump", 10, 1, [130, 158], [0.673, 0.673]),
    part("freeform/rod_bent", 10, 1, [2016, 2464], [0.577, 0.577]),
    part("freeform/twist_whole", 10, 1, [157, 191], [0.67, 0.67]),
    part("turned/bearing_ring", 10, 2, [1782, 2178], [0.639, 0.639]),
    part("prisms/washer_eccentric_200", 10, 1, [117, 143], [0.589, 0.592]),
];

/// Parts that can't be cut into sweeps, with what the reason says
const REFUSED: [(&str, u32, &str, &str); 5] = [
    ("polyhedra/sponge_2", 12, "no-cuts-found", "after as much work as one search may do"),
    ("pierced/rod_cross_hole", 10, "no-cuts-found", "2 cuts at inner corners leave a piece"),
    ("turned/ball_half", 10, "no-cuts-found", "the source and the target touch"),
    ("polyhedra/octahedron", 10, "no-cuts-found", "between two others"),
    ("turned/torus_fat", 10, "segments-too-long", ""),
];

/// How many times as many elements there may be as the plan says, and the other way round
const ABOUT: f64 = 1.6;

/// The number of pieces, the number of elements that the plan says, and what the checker found
fn meshed(file: &str, size: u32, elements: &str) -> Result<(usize, f64, meshcheck::Accepted), Trouble> {
    let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
    let job = read(&format!("meshr-job 1\ngeometry part.step\nsize 1/{}\ncut corners\nelements {}\n", size, elements)).expect("a good job");
    let ready = prepare(&job, &text).map_err(Trouble::Fault)?;
    let checked = mesh(&job, &ready)?;
    Ok((ready.model().topology().bodies.ids().count(), checked.made.estimate, checked.accepted))
}

fn main() {
    let mut wrong = 0;
    let mut all = 0;
    for part in &PARTS {
        for (order, elements) in ["hex8", "hex20"].iter().enumerate() {
            let (pieces, estimate, accepted) = match meshed(part.file, part.size, elements) {
                Ok(made) => made,
                Err(trouble) => {
                    println!("{} {}: {}", part.file, elements, trouble);
                    wrong += 1;
                    continue;
                }
            };
            let worst = accepted.solid.expect("it has solids").quality.scaled_jacobian;
            let [few, many] = part.elements;
            let share = accepted.elements as f64 / estimate;
            let is_right = pieces == part.pieces && few <= accepted.elements && accepted.elements <= many && worst.value >= part.worst[order]
                && 1.0 / ABOUT < share && share < ABOUT;
            if !is_right {
                println!(
                    "{} {}: {} pieces, {} elements, {:.2} of the estimate, worst {:.4} in {}", part.file, elements, pieces, accepted.elements, share,
                    worst.value, worst.element
                );
                wrong += 1;
            }
            all += accepted.elements;
        }
    }
    for (file, size, reason, words) in REFUSED {
        match meshed(file, size, "hex8") {
            Err(Trouble::Fault(fault)) if fault.reason.0 == reason && fault.detail.contains(words) && fault.place.is_some() => {}
            Err(trouble) => {
                println!("{}: {}", file, trouble);
                wrong += 1;
            }
            Ok((pieces, _, accepted)) => {
                println!("{}: {} pieces and {} elements, where it was refused", file, pieces, accepted.elements);
                wrong += 1;
            }
        }
    }
    assert!(wrong == 0, "{} results have changed", wrong);
    println!("parts: ok, {} meshed twice with {} elements, {} refused for the right reason", PARTS.len(), all, REFUSED.len());
}
