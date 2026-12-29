//! The edges within one end of a sweep that have nothing across from them at the other end. `docs/algorithms/across.md` has the rules.

use std::f64::consts::PI;

use arena::Id;
use geom_api::vector::{Vector, add, between, distance, dot, length, scale, sub};
use geom_api::{Edge, Face, OnSurface};

use crate::spread::{Sides, Spread};
use crate::sweep::Pair;
use crate::turn::ASKEW;
use crate::view::View;

/// Where on an edge it is compared with those across from it, as parts of its length
const PARTS: [f64; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];

/// At how many places along a line it is said where it belongs, less one,
const PIECES: usize = 24;
/// and how many straight parts stand for an edge that is known at both ends
const ROUGH: usize = 12;

/// How much a wall between both ends may lean, as the tangent of an angle: 63 degrees, where 50 are a strain of 1
const STEEP: f64 = 2.0;

/// Nearer than this to a part of an edge, for its length, counts as on it.
const TOUCH: f64 = 1e-6;

/// The square of how many times as far away as it is long a part of an edge has to be to count as one place
const FAR: f64 = 16.0;

/// An edge that another end needs too
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub edge: Id<Edge>,
    /// The faces of the other end
    pub faces: Vec<Id<Face>>,
    /// Where it belongs there: places from its start to its end, or once around
    pub places: Vec<Vector>,
}

/// The edges between two faces of a group
fn within(view: &View, faces: &[Id<Face>]) -> Vec<Id<Edge>> {
    let topology = view.geometry.topology();
    let steps = faces.iter().flat_map(|&face| topology.faces[face].loops.iter().flat_map(move |ring| ring.edges.iter().map(move |step| (step.edge, face))));
    steps.filter(|&(edge, face)| view.across(edge, face).is_some_and(|other| face < other && faces.contains(&other))).map(|step| step.0).collect()
}

/// Takes places of one end to the other one: straight across, and further by as much as known places nearby are off that
struct Across<'v, 'a> {
    view: &'v View<'a>,
    faces: &'v [Id<Face>],
    /// The affine move that fits the known places best
    about: Box<dyn Fn(Vector) -> Vector>,
    /// The known places in rows, with what is left of their moves
    rest: Vec<Vec<(Vector, Vector)>>,
}

impl<'v, 'a> Across<'v, 'a> {
    /// `known` are rows of places with those across from them.
    fn new(view: &'v View<'a>, faces: &'v [Id<Face>], known: &[Vec<[Vector; 2]>]) -> Across<'v, 'a> {
        let all: Vec<[Vector; 2]> = known.iter().flatten().copied().collect();
        let moves: Vec<Vector> = all.iter().map(|&[from, to]| sub(to, straight(view, faces, from))).collect();
        let about = Spread::new(all.iter().map(|pair| pair[0]).collect(), &vec![true; all.len()], &Sides::new()).affine(&moves);
        let left: Vec<Vector> = all.iter().zip(moves).map(|(pair, by)| sub(by, about(pair[0]))).collect();
        // Mostly the walls around are square to both ends, and nothing is left.
        let is_even = all.iter().zip(&left).all(|(&[from, to], &by)| length(by) <= TOUCH * distance(from, to));
        let mut left = all.iter().map(|pair| pair[0]).zip(left);
        let rest = known.iter().map(|row| left.by_ref().take(row.len()).collect()).filter(|_| !is_even).collect();
        Across { view, faces, about: Box::new(about), rest }
    }

    fn place(&self, at: Vector) -> Vector {
        let there = straight(self.view, self.faces, at);
        // Further from all edges than it is to the other end, what is left counts for less than half.
        let (mut sum, mut weight) = ([0.0; 3], PI / distance(at, there));
        for pair in self.rest.iter().flat_map(|row| row.windows(2)) {
            let own = draw(at, pair[0].0, pair[1].0);
            sum = add(sum, add(scale(pair[0].1, own[0]), scale(pair[1].1, own[1])));
            weight += own[0] + own[1];
        }
        straight(self.view, self.faces, add(there, add((self.about)(at), scale(sum, 1.0 / weight))))
    }
}

/// The nearest place on some faces, or on their surfaces if it is on none of the faces
fn straight(view: &View, faces: &[Id<Face>], at: Vector) -> Vector {
    let mut all: Vec<(Id<Face>, OnSurface)> = faces.iter().map(|&face| (face, view.geometry.project_to_face(face, at))).collect();
    all.sort_by(|a, b| a.1.distance.total_cmp(&b.1.distance));
    // One alone needs no look at its loops, which takes long.
    let is_there = |(face, there): &&(Id<Face>, OnSurface)| faces.len() == 1 || view.geometry.is_within(*face, there.uv);
    all.iter().find(is_there).unwrap_or(&all[0]).1.point
}

/// How much the two ends of a straight line count at a place: the integral of 1/r² over the line, shared as a value is that runs evenly from one end to the other
fn draw(at: Vector, a: Vector, b: Vector) -> [f64; 2] {
    let way = sub(b, a);
    let long = length(way);
    if long == 0.0 {
        return [0.0; 2];
    }
    let from = sub(between(a, b, 0.5), at);
    let far = dot(from, from);
    if far > FAR * long * long {
        return [0.5 * long / far; 2];
    }
    let way = scale(way, 1.0 / long);
    let low = dot(sub(a, at), way);
    let high = low + long;
    let off = length(sub(sub(a, at), scale(way, low))).max(TOUCH * long);
    let whole = ((high / off).atan() - (low / off).atan()) / off;
    let first = 0.5 * ((off * off + high * high) / (off * off + low * low)).ln();
    let far = (first - low * whole) / long;
    [whole - far, far]
}

/// The edges within the source that are missing within the target. `tops` are the edges around the ends that are across from each other. None if the walls between these, or those that the lines would give, lean too much.
pub(crate) fn lines(view: &View, [source, target]: [&[Id<Face>]; 2], tops: &[Pair]) -> Option<Vec<Line>> {
    let topology = view.geometry.topology();
    let own = within(view, source);
    if own.is_empty() {
        return Some(Vec::new());
    }
    let others = within(view, target);
    let parts = || (0..=ROUGH).map(|k| k as f64 / ROUGH as f64);
    let around: Vec<Vec<[Vector; 2]>> = tops.iter().map(|pair| {
        let [low, high] = pair.edges.map(|edge| view.strand(edge));
        parts().map(|part| [low.arc.point(part), high.point(pair.turn.of(part))]).collect()
    }).collect();
    // The nearest place on an edge within the target, if it is near enough
    let nearest = |across: &Across, at: Vector| {
        let there = across.place(at);
        let all = others.iter().map(|&edge| view.geometry.project_to_edge(edge, there));
        all.min_by(|a, b| a.distance.total_cmp(&b.distance)).filter(|near| near.distance <= ASKEW * distance(at, there)).map(|near| near.point)
    };
    let is_steep = |&[from, to]: &[Vector; 2]| {
        let there = straight(view, target, from);
        distance(to, there) > STEEP * distance(from, there)
    };
    if around.iter().flatten().any(is_steep) {
        return None;
    }
    let across = Across::new(view, target, &around);
    let (there, missing): (Vec<Id<Edge>>, Vec<Id<Edge>>) = own.into_iter().partition(|&edge| PARTS.iter().all(|&part| nearest(&across, view.strand(edge).arc.point(part)).is_some()));
    // Lines that both ends have say as well where others belong. How far to go along one is known if an edge at the target has both of its ends too.
    let known = there.iter().filter_map(|&edge| {
        let own = view.strand(edge);
        let ends = [0.0, 1.0].map(|part| own.arc.point(part));
        let wanted = ends.map(|at| across.place(at));
        let all = others.iter().filter(|_| topology.edges[edge].ends.is_some()).flat_map(|&other| [(other, [0.0, 1.0]), (other, [1.0, 0.0])]);
        let is_whole = |(other, parts): &(Id<Edge>, [f64; 2])| (0..2).all(|k| distance(view.strand(*other).arc.point(parts[k]), wanted[k]) <= ASKEW * distance(ends[k], wanted[k]));
        match all.filter(is_whole).next() {
            Some((other, [low, high])) => Some(parts().map(|part| [own.arc.point(part), view.strand(other).arc.point(low + (high - low) * part)]).collect()),
            None => parts().map(|part| own.arc.point(part)).map(|at| Some([at, nearest(&across, at)?])).collect::<Option<Vec<[Vector; 2]>>>(),
        }
    });
    let across = Across::new(view, target, &around.iter().cloned().chain(known).collect::<Vec<_>>());
    missing.into_iter().map(|edge| {
        let strand = view.strand(edge);
        let ways: Vec<[Vector; 2]> = (0..=PIECES).map(|k| strand.arc.point(k as f64 / PIECES as f64)).map(|at| [at, across.place(at)]).collect();
        (!ways.iter().any(is_steep)).then(|| Line { edge, faces: target.to_vec(), places: ways.iter().map(|way| way[1]).collect() })
    }).collect()
}
