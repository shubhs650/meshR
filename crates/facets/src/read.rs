//! STL, the usual format of triangles: a header of 80 bytes, a count, and 50 bytes for each triangle, or the same as text.

use std::collections::HashMap;

use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;

/// The bytes aren't an STL file.
pub const NOT_TRIANGLES: Reason = Reason("not-triangles");

/// The points and triangles of a file. STL repeats the corners for each triangle, so those with the same coordinates are one point here. A triangle with two corners in one
/// place is left out, as it has no area and its neighbours meet without it.
pub fn read_stl(bytes: &[u8]) -> Result<(Vec<Vector>, Vec<[u32; 3]>), Fault> {
    let refuse = |detail: String| Err(Fault::new(NOT_TRIANGLES, Subject::Request, detail));
    let mut corners: Vec<[f32; 3]> = Vec::new();
    let count = bytes.get(80..84).map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]) as usize);
    // Some files with bytes begin like text, so the size decides.
    match count {
        Some(count) if bytes.len() == 84 + 50 * count => {
            let number = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
            for triangle in 0..count {
                for corner in 1..4 {
                    let at = 84 + 50 * triangle + 12 * corner;
                    corners.push([number(at), number(at + 4), number(at + 8)]);
                }
            }
        }
        _ => {
            let Ok(text) = std::str::from_utf8(bytes) else { return refuse(String::from("it is neither text nor as long as its count of triangles says")) };
            let mut words = text.split_ascii_whitespace();
            while let Some(word) = words.next() {
                if word != "vertex" {
                    continue;
                }
                let mut place = [0.0f32; 3];
                for part in place.iter_mut() {
                    let Some(value) = words.next().and_then(|word| word.parse().ok()) else { return refuse(String::from("a vertex without three numbers")) };
                    *part = value;
                }
                corners.push(place);
            }
        }
    }
    if corners.is_empty() || corners.len() % 3 != 0 {
        return refuse(format!("{} corners are no triangles", corners.len()));
    }
    let mut known: HashMap<[u32; 3], u32> = HashMap::with_capacity(corners.len() / 5);
    let mut points: Vec<Vector> = Vec::new();
    let mut nodes: Vec<u32> = Vec::with_capacity(corners.len());
    for corner in corners {
        if corner.iter().any(|value| !value.is_finite()) {
            return refuse(String::from("a coordinate isn't a number"));
        }
        // -0 and 0 are one place.
        let place = corner.map(|value| value + 0.0);
        nodes.push(*known.entry(place.map(f32::to_bits)).or_insert_with(|| {
            points.push(place.map(f64::from));
            points.len() as u32 - 1
        }));
    }
    let triangles = nodes.chunks_exact(3).map(|three| [three[0], three[1], three[2]]).filter(|[a, b, c]| a != b && b != c && c != a).collect();
    Ok((points, triangles))
}
