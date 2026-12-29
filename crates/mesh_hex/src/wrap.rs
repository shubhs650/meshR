//! Puts a layer of elements all around a body inside of its surface, which stays as it is. Then no element has two of its sides on a surface that is smooth
//! between them. `docs/algorithms/wrap.md` describes it.

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use fault::{Fault, Subject};
use geom_api::Body;
use geom_api::vector::{Vector, add, between, cross, distance, scale, sub, unit};
use skin::{Middles, Skin, Spot};

use crate::faces::Cell;
use crate::layers::{Brick, Filled};
use crate::sweep::NOT_SWEPT;

/// How thick the layer is, in lengths of the shortest side around it
const THICK: f64 = 0.4;
/// How much sides under the layer bend, as a part of those above them. If they followed the surface closely, the elements under a smooth edge would have no
/// angle there either. Sides further in are straight.
pub const BENT: f64 = 0.5;

pub fn side(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// The cells around an element, each counterclockwise as seen from inside
pub fn cells(brick: &Brick) -> Vec<Cell> {
    let (low, high) = (&brick.low, &brick.high);
    let count = low.len();
    let mut cells = vec![low.clone(), high.iter().rev().copied().collect()];
    cells.extend((0..count).map(|k| vec![low[(k + 1) % count], low[k], high[k], high[(k + 1) % count]]));
    cells
}

/// The sides of an element
pub fn sides(brick: &Brick) -> impl Iterator<Item = [u32; 2]> {
    let count = brick.low.len();
    (0..count).flat_map(move |k| {
        let next = (k + 1) % count;
        [side(brick.low[k], brick.low[next]), side(brick.high[k], brick.high[next]), side(brick.low[k], brick.high[k])]
    })
}

/// The cells that only one element of the body has, in the order of their nodes
fn around(filled: &Filled, body: Id<Body>) -> Vec<Cell> {
    let mut around: BTreeMap<Vec<u32>, Option<Cell>> = BTreeMap::new();
    for cell in filled.bricks.iter().filter(|brick| brick.body == body).flat_map(cells) {
        let mut key = cell.clone();
        key.sort_unstable();
        around.entry(key).and_modify(|known| *known = None).or_insert(Some(cell));
    }
    around.into_values().flatten().collect()
}

/// The way from each node of the surface to its place under the layer
fn inward(skin: &Skin, around: &[Cell], sides: &BTreeSet<[u32; 2]>) -> Result<BTreeMap<u32, Vector>, Fault> {
    let mut ways: BTreeMap<u32, Vector> = BTreeMap::new();
    for cell in around {
        let count = cell.len();
        for k in 0..count {
            let [at, next, last] = [cell[k], cell[(k + 1) % count], cell[(k + count - 1) % count]].map(|node| skin.position(node));
            let own = ways.entry(cell[k]).or_insert([0.0; 3]);
            *own = add(*own, unit(cross(sub(next, at), sub(last, at))).unwrap_or([0.0; 3]));
        }
    }
    let mut short: BTreeMap<u32, f64> = ways.keys().map(|&node| (node, f64::INFINITY)).collect();
    for &[a, b] in sides {
        let long = distance(skin.position(a), skin.position(b));
        for node in [a, b] {
            if let Some(short) = short.get_mut(&node) {
                *short = short.min(long);
            }
        }
    }
    ways.into_iter().map(|(node, way)| {
        let way = unit(way).ok_or_else(|| Fault::new(NOT_SWEPT, Subject::Node(node), String::from("the surface folds here, and no layer fits under it")).at(skin.position(node)))?;
        Ok((node, scale(way, THICK * short[&node])))
    }).collect()
}

/// `truth` has the middles on the surface, for elements of second order.
pub fn wrap(skin: &mut Skin, filled: &mut Filled, body: Id<Body>, truth: Option<&Middles>) -> Result<(), Fault> {
    let around = around(filled, body);
    let sides: BTreeSet<[u32; 2]> = filled.bricks.iter().filter(|brick| brick.body == body).flat_map(sides).collect();
    let inward = inward(skin, &around, &sides)?;

    let mut under: BTreeMap<u32, u32> = BTreeMap::new();
    for (&node, &way) in &inward {
        under.insert(node, skin.add_node(add(skin.position(node), way), Spot::Inside)?);
    }
    let below = |node: u32| under.get(&node).copied().unwrap_or(node);
    if let Some(truth) = truth {
        for &[a, b] in &sides {
            let straight = |[a, b]: [u32; 2]| between(skin.position(a), skin.position(b), 0.5);
            let own = side(below(a), below(b));
            let is_under = under.contains_key(&a) && under.contains_key(&b);
            let bend = truth.find(a, b).filter(|_| is_under).map_or([0.0; 3], |middle| scale(sub(middle, straight([a, b])), BENT));
            filled.inside.remove(&[a, b]);
            filled.inside.insert(own, add(straight(own), bend));
        }
        for (&node, &other) in &under {
            filled.inside.insert(side(node, other), between(skin.position(node), skin.position(other), 0.5));
        }
    }
    for brick in filled.bricks.iter_mut().filter(|brick| brick.body == body) {
        brick.low.iter_mut().chain(&mut brick.high).for_each(|node| *node = below(*node));
    }
    filled.bricks.extend(around.into_iter().map(|cell| Brick { high: cell.iter().map(|&node| below(node)).collect(), low: cell, body }));
    Ok(())
}
