//! In which order to insert nodes, so that each is close to the last one and the mesh grows evenly.

use exact::{LIMIT, Point};

/// Spreads 21 bits so that two others fit between each.
fn spread(number: u64) -> u64 {
    let mut bits = number & 0x1f_ffff;
    for (shift, mask) in [
        (32, 0x1f_0000_0000_ffff),
        (16, 0x1f_0000_ff00_00ff),
        (8, 0x100f_00f0_0f00_f00f),
        (4, 0x10c3_0c30_c30c_30c3),
        (2, 0x1249_2492_4924_9249),
    ] {
        bits = (bits | bits << shift) & mask;
    }
    bits
}

/// The place of a point along Hilbert's curve through the grid, at 21 bits for each axis. After J. Skilling's
/// description of the curve: from the top bit down, each step undoes the turn that the bits above have made.
fn along_curve(point: Point) -> u64 {
    let mut x = [point.x(), point.y(), point.z()].map(|c| ((c + LIMIT) >> 20).min(0x1f_ffff) as u64);
    let top = 1u64 << 20;
    let mut bit = top;
    while bit > 1 {
        let below = bit - 1;
        for k in 0..3 {
            if x[k] & bit != 0 {
                x[0] ^= below;
            } else {
                let swap = (x[0] ^ x[k]) & below;
                x[0] ^= swap;
                x[k] ^= swap;
            }
        }
        bit >>= 1;
    }
    x[1] ^= x[0];
    x[2] ^= x[1];
    let mut turn = 0;
    let mut bit = top;
    while bit > 1 {
        if x[2] & bit != 0 {
            turn ^= bit - 1;
        }
        bit >>= 1;
    }
    let [a, b, c] = x.map(|c| spread(c ^ turn));
    a << 2 | b << 1 | c
}

/// Rounds of about doubling size, each a random sample of what is left, and each along the curve. `first` is the number of
/// the first point.
pub fn insertion_order(points: &[Point], first: u32) -> Vec<u32> {
    let rounds = (points.len() / 64).max(1).ilog2() + 1;
    let mut keys: Vec<(u32, u64, u32)> = points
        .iter()
        .enumerate()
        .map(|(number, &point)| {
            // Any fixed scramble of the number does for chance.
            let chance = (number as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let chance = (chance ^ chance >> 32).wrapping_mul(0xd6e8_feb8_6659_fd93) >> 32;
            let round = rounds - (chance as u32).trailing_ones().min(rounds);
            (round, along_curve(point), first + number as u32)
        })
        .collect();
    keys.sort_unstable();
    keys.into_iter().map(|(_, _, number)| number).collect()
}
