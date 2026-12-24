//! Faces that are glued onto others. `docs/algorithms/joined-check.md` says what is established and why.

use std::collections::{BTreeMap, BTreeSet};

use crate::apart::{Bezier, Search, Shrunk};
use crate::bricks::Half;
use crate::curved::Middles;
use crate::file::File;
use crate::refusal::Refusals;
use crate::tree::{Bounds, Tree};

/// One side of a tie
struct Side {
    faces: BTreeSet<u32>,
    nodes: BTreeSet<u32>,
}

/// How a facet is to a side
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    On,
    /// It has corners there.
    Beside,
    Away,
}

impl Side {
    fn place<const N: usize>(&self, half: &Half<N>) -> Place {
        if self.faces.contains(&half.face) {
            Place::On
        } else if half.nodes.iter().any(|node| self.nodes.contains(node)) {
            Place::Beside
        } else {
            Place::Away
        }
    }
}

pub(crate) struct Ties<const N: usize> {
    all: Vec<[Side; 2]>,
    shrunk: Shrunk<N>,
    /// Nodes of the second sides that are further from the first ones than the ties allow, with their pieces of the boundary
    pub far: Vec<(u32, u32)>,
    /// The node of a first side that is furthest from the second one, and how far
    pub furthest: Option<(u32, f64)>,
    /// The largest tolerance
    pub loosest: f64,
}

/// A tolerance may be up to this part of the longest side of the facets that it is about. Chords of a circle's sixth are a fifteenth of
/// their length off.
const LOOSEST: f64 = 0.25;

impl<const N: usize> Ties<N> {
    /// Each tie holds what it says: every node of its first faces is near the second ones, and in no other first side. `half` has the
    /// outer facets, with control points that are `scale` times as large as steps.
    pub fn of(file: &File, halves: &[Half<N>], scale: i64, middles: Option<&Middles>) -> Result<Ties<N>, Refusals> {
        let mut found = Refusals::new();
        let mut ties = Ties { all: Vec::new(), shrunk: Shrunk::new(), far: Vec::new(), furthest: None, loosest: 0.0 };
        let unit = file.step / scale as f64;
        let mut on_face: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        if !file.ties.is_empty() {
            halves.iter().enumerate().for_each(|(number, half)| on_face.entry(half.face).or_default().push(number));
        }
        let mut holder: BTreeMap<u32, usize> = BTreeMap::new();
        for (number, tie) in file.ties.iter().enumerate() {
            let sides = [&tie.first, &tie.second].map(|faces| faces.iter().copied().collect::<BTreeSet<u32>>());
            let mut wrong = |what: String| found.add("bad-tie", None, || format!("tie {} {}", number, what));
            if sides.iter().any(|faces| faces.is_empty()) || !sides[0].is_disjoint(&sides[1]) || !(tie.tolerance > 0.0) {
                wrong(String::from("has a side without faces, a face on both sides, or no tolerance"));
                continue;
            }
            if let Some(face) = sides.iter().flatten().find(|face| !on_face.contains_key(face)) {
                wrong(format!("has face {}, which no outer facet is on", face));
                continue;
            }
            let own = [0, 1].map(|k: usize| sides[k].iter().flat_map(|face| &on_face[face]).map(|&half| &halves[half]).collect::<Vec<&Half<N>>>());
            // With the middle nodes, if there are any. A quadrilateral's halves share a side that is no element's.
            let nodes = [0, 1].map(|k: usize| {
                let corners = own[k].iter().flat_map(|half| half.nodes.map(|node| (node, half.piece)));
                let between = own[k].iter().flat_map(|half| [0, 1, 2].map(|j: usize| ([half.nodes[j], half.nodes[(j + 1) % 3]], half.piece)));
                let between = between.filter_map(|([a, b], piece)| middles.and_then(|middles| middles.find(a, b)).map(|node| (node, piece)));
                corners.chain(between).collect::<BTreeMap<u32, u32>>()
            });
            if let Some(&node) = nodes[0].keys().find(|node| nodes[1].contains_key(node)) {
                found.add("bad-tie", Some(file.place(node)), || format!("tie {} has node {} on both sides", number, node));
                continue;
            }
            for &node in nodes[0].keys() {
                if let Some(other) = holder.insert(node, number) {
                    found.add("held-twice", Some(file.place(node)), || format!("node {} follows others in the ties {} and {}", node, other, number));
                }
            }
            let longest = own[1].iter().flat_map(|half| [0, 1, 2].map(|j: usize| [half.nodes[j], half.nodes[(j + 1) % 3]]));
            let longest = longest.map(|[a, b]| gap(file.place(a), file.place(b))).fold(0.0, f64::max);
            if tie.tolerance > LOOSEST * longest {
                found.add("tie-too-loose", None, || format!("tie {} has a tolerance of {}, and the longest side there is {}", number, tie.tolerance, longest));
                continue;
            }
            ties.loosest = ties.loosest.max(tie.tolerance);
            let trees = [0, 1].map(|k: usize| Tree::new(&own[k].iter().map(|half| Bounds::of_steps(half.shape.last().iter())).collect::<Vec<_>>()));
            let reach = (tie.tolerance / unit).ceil() as i64;
            // The distance of a node from the other side, or none if it is more than the tolerance
            let distance = |node: u32, side: usize| {
                let at = file.nodes[node as usize];
                let at = [at.x(), at.y(), at.z()].map(|x| x * scale);
                let mut least = f64::INFINITY;
                trees[side].touching(&Bounds { low: at.map(|x| x - reach), high: at.map(|x| x + reach) }, |half| {
                    least = least.min(own[side][half as usize].shape.distance(at) * unit);
                });
                Some(least).filter(|&least| least <= tie.tolerance)
            };
            for &node in nodes[0].keys() {
                match distance(node, 1) {
                    Some(least) if ties.furthest.is_none_or(|before| least > before.1) => ties.furthest = Some((node, least)),
                    Some(_) => {}
                    None => found.add("tie-gap", Some(file.place(node)), || {
                        format!("node {} on the first side of tie {} is further than {} from the second one", node, number, tie.tolerance)
                    }),
                }
            }
            ties.far.extend(nodes[1].iter().filter(|(&node, _)| distance(node, 0).is_none()).map(|(&node, &piece)| (node, piece)));
            let [first, second] = sides;
            let [on_first, on_second] = nodes.map(|nodes| nodes.into_keys().collect());
            ties.all.push([Side { faces: first, nodes: on_first }, Side { faces: second, nodes: on_second }]);
        }
        found.finish()?;
        ties.far.sort_unstable();
        ties.far.dedup();
        Ok(ties)
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether a node is on some side
    pub fn has(&self, node: u32) -> bool {
        self.all.iter().flatten().any(|side| side.nodes.contains(&node))
    }

    /// Whether a facet is on some side
    pub fn is_on(&self, half: &Half<N>) -> bool {
        self.all.iter().flatten().any(|side| side.faces.contains(&half.face))
    }

    /// Whether two facets may meet because of a tie: they are on its sides, or they start there and are apart from a quarter of their size on
    pub fn excuse(&self, search: &mut Search<1, N>, halves: [&Half<N>; 2], shapes: [&Bezier<1, N>; 2]) -> bool {
        self.all.iter().flat_map(|[first, second]| [[first, second], [second, first]]).any(|sides| {
            let places = [0, 1].map(|k: usize| sides[k].place(halves[k]));
            if places.contains(&Place::Away) {
                return false;
            }
            if places == [Place::On; 2] {
                return true;
            }
            let moves = [0, 1].map(|k: usize| halves[k].nodes.map(|node| places[k] == Place::Beside && sides[k].nodes.contains(&node)));
            let cut = [0, 1].map(|k: usize| self.shrunk.cut(shapes[k], moves[k]));
            // A corner that has moved is no longer that of its neighbours.
            let names = [0, 1].map(|k: usize| [0, 1, 2].map(|j: usize| if moves[k][j] { u32::MAX - (3 * k + j) as u32 } else { halves[k].nodes[j] }));
            search.are_apart([&cut[0], &cut[1]], names)
        })
    }
}

fn gap(p: [f64; 3], q: [f64; 3]) -> f64 {
    (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt()
}
