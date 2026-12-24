//! Moves nodes inside of bodies where elements are bad, as where layers run into a side at a small angle

use std::collections::{BTreeMap, HashMap};

use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use skin::{Middles, Skin, Spot};

use crate::layers::{Brick, Filled};

/// Corners with a scaled Jacobian of this much are left alone.
const GOOD: f64 = 0.2;
const ROUNDS: usize = 60;
/// How far a node may move at once, as parts of its shortest side
const STEPS: [f64; 4] = [0.4, 0.15, 0.05, 0.015];
/// A step has to take away this part of what is bad around a node.
const WORTH: f64 = 1e-3;

/// How bad an element is: the sum over its corners of the square of what their scaled Jacobian lacks. That is the volume of the corner's unit sides,
/// which is 1 for a cube, and is made 1 for a wedge with equal sides. A sum gets less with each node that moves the right way, also where a whole row
/// has to move before the worst corner gets better. `bends` is what comes on top of a straight side's direction at both of its ends.
fn badness(nodes: &[Vec<u32>; 2], at: &dyn Fn(u32) -> Vector, bends: &HashMap<[u32; 2], Vector>) -> f64 {
    let count = nodes[0].len();
    let most = if count == 3 { 0.75f64.sqrt() } else { 1.0 };
    let mut sum = 0.0;
    for (end, way) in [(0, 1.0), (1, -1.0)] {
        for k in 0..count {
            let (node, own) = (nodes[end][k], at(nodes[end][k]));
            let [next, last, over] = [nodes[end][(k + 1) % count], nodes[end][(k + count - 1) % count], nodes[1 - end][k]].map(|other| {
                let straight = sub(at(other), own);
                bends.get(&[node.min(other), node.max(other)]).map_or(straight, |&bend| add(straight, bend))
            });
            let size = length(next) * length(last) * length(over);
            sum += (GOOD - way * dot(cross(next, last), over) / size.max(f64::MIN_POSITIVE) / most).max(0.0).powi(2);
        }
    }
    sum
}

/// The six ways along the axes and the eight to the corners of a cube
fn ways() -> Vec<Vector> {
    let mut ways = Vec::new();
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                let way = [x, y, z];
                if matches!(way.iter().filter(|&&x| x != 0.0).count(), 1 | 3) {
                    ways.push(scale(way, 1.0 / length(way)));
                }
            }
        }
    }
    ways
}

/// For sides with a middle node, what comes on top of the straight way to the other end in their direction at an end: four times what the middle is off
/// the straight side, the same at both ends
fn bends(skin: &Skin, filled: &Filled, truth: &Middles) -> HashMap<[u32; 2], Vector> {
    let mut bends = HashMap::new();
    for Brick { low, high, .. } in &filled.bricks {
        let count = low.len();
        let sides = (0..count).flat_map(|k| [[low[k], low[(k + 1) % count]], [high[k], high[(k + 1) % count]], [low[k], high[k]]]);
        for [a, b] in sides.map(|[a, b]| [a.min(b), a.max(b)]) {
            bends.entry([a, b]).or_insert_with(|| {
                let straight = between(skin.position(a), skin.position(b), 0.5);
                let middle = truth.find(a, b).or_else(|| filled.inside.get(&[a, b]).copied()).unwrap_or(straight);
                scale(sub(middle, straight), 4.0)
            });
        }
    }
    bends
}

/// Improves bad elements by moving nodes inside, one after another. Middles go along by half of what their ends move, and `truth` has those on the
/// surface if there are any.
pub fn relax(skin: &mut Skin, filled: &mut Filled, truth: Option<&Middles>) -> Result<(), Fault> {
    let bends = truth.map_or_else(HashMap::new, |truth| bends(skin, filled, truth));
    let bricks: Vec<[Vec<u32>; 2]> = filled.bricks.iter().map(|brick| [brick.low.clone(), brick.high.clone()]).collect();
    let mut points: Vec<Vector> = (0..skin.nodes.len()).map(|node| skin.position(node as u32)).collect();
    let mut bad: Vec<f64> = bricks.iter().map(|brick| badness(brick, &|node| points[node as usize], &bends)).collect();
    if bad.iter().all(|&bad| bad == 0.0) {
        return Ok(());
    }
    let mut around: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (number, brick) in bricks.iter().enumerate() {
        for &node in brick.iter().flatten().filter(|&&node| matches!(skin.spots[node as usize], Spot::Inside)) {
            around.entry(node).or_default().push(number);
        }
    }
    let ways = ways();
    for _ in 0..ROUNDS {
        let mut is_done = true;
        for (&node, own) in &around {
            let now: f64 = own.iter().map(|&brick| bad[brick]).sum();
            if now == 0.0 {
                continue;
            }
            let at = points[node as usize];
            // The ends of the sides that lead to it
            let mut beside: Vec<u32> = Vec::new();
            for &brick in own {
                for (end, nodes) in bricks[brick].iter().enumerate() {
                    if let Some(k) = nodes.iter().position(|&other| other == node) {
                        let count = nodes.len();
                        beside.extend([nodes[(k + 1) % count], nodes[(k + count - 1) % count], bricks[brick][1 - end][k]]);
                    }
                }
            }
            beside.sort_unstable();
            beside.dedup();
            let near = beside.iter().map(|&other| distance(points[other as usize], at)).fold(f64::INFINITY, f64::min);
            let mean = scale(beside.iter().fold([0.0; 3], |sum, &other| add(sum, points[other as usize])), 1.0 / beside.len() as f64);
            let mut best = (now * (1.0 - WORTH), None);
            for goal in std::iter::once(mean).chain(STEPS.iter().flat_map(|step| ways.iter().map(move |&way| add(at, scale(way, step * near))))) {
                let place = |other: u32| if other == node { goal } else { points[other as usize] };
                let mut sum = 0.0;
                for &brick in own {
                    sum += badness(&bricks[brick], &place, &bends);
                    if sum >= best.0 {
                        break;
                    }
                }
                if sum < best.0 {
                    best = (sum, Some(goal));
                }
            }
            if let Some(goal) = best.1 {
                is_done = false;
                points[node as usize] = goal;
                for &brick in own {
                    bad[brick] = badness(&bricks[brick], &|node| points[node as usize], &bends);
                }
            }
        }
        if is_done {
            break;
        }
    }
    let mut moved: BTreeMap<u32, Vector> = BTreeMap::new();
    for &node in around.keys() {
        let by = sub(points[node as usize], skin.position(node));
        if by != [0.0; 3] {
            skin.nodes[node as usize] = skin.frame.snap(points[node as usize])?;
            moved.insert(node, by);
        }
    }
    for (ends, middle) in &mut filled.inside {
        for node in ends {
            if let Some(&by) = moved.get(node) {
                *middle = add(*middle, scale(by, 0.5));
            }
        }
    }
    Ok(())
}
