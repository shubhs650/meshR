//! Moves middle nodes inside, where an element that follows the surface on one side isn't good enough

use exact::Point;
use geom_api::vector::{Vector, add, dot, scale, sub};
use mesh_core::Mesh;
use optimise::uphill;

use crate::bounds::{bounds, evenness, straight};
use crate::{EDGES, GOAL, steps};

/// How often to go through the elements that aren't good enough
const ROUNDS: usize = 20;
const STEPS: usize = 12;

/// Moves those middle nodes that `free` allows, and returns how often. Node `first + k` belongs to `free[k]`.
pub(crate) fn relax(mesh: &mut Mesh, elements: &[[u32; 10]], first: usize, free: &[bool]) -> usize {
    let mut nodes: Vec<Vector> = mesh.nodes().iter().map(|&node| steps(node)).collect();
    let is_bad = |nodes: &[Vector], number: u32| evenness(&elements[number as usize].map(|node| nodes[node as usize])) < GOAL;
    let mut bad: Vec<u32> = (0..elements.len() as u32).filter(|&number| is_bad(&nodes, number)).collect();
    if bad.is_empty() {
        return 0;
    }

    // The elements at each middle node
    let mut starts = vec![0usize; free.len() + 1];
    for &node in elements.iter().flat_map(|element| &element[4..]) {
        starts[node as usize - first + 1] += 1;
    }
    for k in 1..starts.len() {
        starts[k] += starts[k - 1];
    }
    let mut next = starts.clone();
    let mut around = vec![0u32; 6 * elements.len()];
    for (number, element) in elements.iter().enumerate() {
        for &node in &element[4..] {
            let place = &mut next[node as usize - first];
            around[*place] = number as u32;
            *place += 1;
        }
    }

    let mut moves = 0;
    for _ in 0..ROUNDS {
        let before = moves;
        let mut touched = Vec::new();
        for &number in &bad {
            for &node in &elements[number as usize][4..] {
                let node = node as usize;
                if !free[node - first] {
                    continue;
                }
                let star = &around[starts[node - first]..starts[node - first + 1]];
                let Some(way) = best_way(&nodes, elements, node, star) else { continue };
                nodes[node] = add(nodes[node], way);
                touched.extend_from_slice(star);
                moves += 1;
            }
        }
        touched.sort_unstable();
        touched.dedup();
        bad = touched.into_iter().filter(|&number| is_bad(&nodes, number)).collect();
        if moves == before || bad.is_empty() {
            break;
        }
    }
    for (k, _) in free.iter().enumerate().filter(|(_, is_free)| **is_free) {
        let [x, y, z] = nodes[first + k].map(|at| at.round() as i64);
        if let Some(point) = Point::new(x, y, z) {
            mesh.set_node((first + k) as u32, point);
        }
    }
    moves
}

/// How far a middle node has to go to where the worst bound of the elements around it is largest, if that is better than where it is.
/// Each bound changes evenly along the way, since a determinant has the node's own term only once.
fn best_way(nodes: &[Vector], elements: &[[u32; 10]], node: usize, star: &[u32]) -> Option<Vector> {
    // Each bound where the node is now, and its slope
    let mut all: Vec<(f64, Vector)> = Vec::with_capacity(20 * star.len());
    let mut size = f64::INFINITY;
    for &number in star {
        let element = &elements[number as usize];
        let places = element.map(|node| nodes[node as usize]);
        let own = element.iter().position(|&other| other as usize == node).expect("the node is in the element");
        let [a, b] = EDGES[own - 4];
        let side = sub(places[a], places[b]);
        size = size.min(dot(side, side).sqrt());
        let (here, whole) = (bounds(&places), straight(&places));
        let mut slopes = [[0.0; 3]; 20];
        for x in 0..3 {
            let mut moved = places;
            moved[own][x] += size;
            for ((slope, there), here) in slopes.iter_mut().zip(bounds(&moved)).zip(here) {
                slope[x] = (there - here) / (whole * size);
            }
        }
        all.extend(here.iter().zip(slopes).map(|(bound, slope)| (bound / whole, slope)));
    }

    let worst_at = |at: Vector| all.iter().map(|&(value, slope)| value + dot(slope, at)).fold(f64::INFINITY, f64::min);
    let (mut at, first) = ([0.0; 3], worst_at([0.0; 3]));
    let mut worst = first;
    for _ in 0..STEPS {
        if worst >= GOAL {
            break;
        }
        let active: Vec<Vector> =
            all.iter().filter(|&&(value, slope)| value + dot(slope, at) < worst + 1e-3).map(|&(_, slope)| slope).collect();
        let way = uphill(&active);
        let speed = dot(way, way);
        if !(speed.sqrt() * size > 1e-3) {
            break;
        }
        // As far as it takes until another bound is the worst
        let mut far = 0.5 * size / speed.sqrt();
        for &(value, slope) in &all {
            let (gap, closing) = (value + dot(slope, at) - worst, speed - dot(slope, way));
            if gap >= 1e-3 && closing > 0.0 {
                far = far.min(gap / closing);
            }
        }
        let there = add(at, scale(way, far));
        let better = worst_at(there);
        if better < worst + 1e-4 {
            break;
        }
        (at, worst) = (there, better);
    }
    if worst > first + 1e-3 { Some(at) } else { None }
}
