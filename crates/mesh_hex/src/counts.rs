//! How many segments each edge gets, and where, so that all sweeps of a model fit together

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, distance, dot, scale, sub};
use geom_api::{CurvePoint, Edge, Face, Geometry, SurfacePoint};
use mesh_line::{Course, whole};
use mesh_surface::{Outline, Side, Way};
use size_field::Sizes;

use crate::arc::Arc;
use crate::graft::Closer;
use crate::strain::{goes_around, ups};
use crate::sweep::{Pair, Sweep};
use crate::turn::Turn;
use crate::wall::Rise;

/// No numbers of segments satisfy all faces and bodies at once.
pub const COUNTS_DISAGREE: Reason = Reason("counts-disagree");
/// Edges with vertices are across from each other at different places.
pub const VERTICES_DISAGREE: Reason = Reason("vertices-disagree");

/// By how much a shift may differ on different ways through the model, as a part of the edge
const LOOSE: f64 = 0.02;

/// A count may be this many times what is wanted, and then some
const MOST: usize = 50;

/// Things with segments that have to be of the same number, and how parts of one belong to parts of another. The first ones are the edges, and
/// others are the ways up along bands without an edge.
struct Classes {
    above: Vec<usize>,
    /// From its own parts to those of the one above
    turns: Vec<Turn>,
    /// Whether it can begin anywhere
    is_ring: Vec<bool>,
    /// For the first of a class: whether some way through the model turns it round, so that its nodes have to be even from both ends
    is_two_way: Vec<bool>,
}

impl Classes {
    fn first(&self, mut item: usize) -> (usize, Turn) {
        let mut turn = Turn::NONE;
        while self.above[item] != item {
            turn = turn.then(self.turns[item]);
            item = self.above[item];
        }
        (item, turn)
    }

    /// Joins two classes. `turn` leads from parts of `a` to parts of `b`. Gives false if that contradicts what is known.
    fn join(&mut self, a: usize, b: usize, turn: Turn) -> bool {
        let ((one, up), (other, over)) = (self.first(a), self.first(b));
        // From the first of one class to that of the other
        let across = up.back().then(turn).then(over);
        if one == other {
            if across.is_back {
                self.is_two_way[one] = true;
                return true;
            }
            let off = if self.is_ring[one] { across.shift - across.shift.round() } else { across.shift };
            return off.abs() < LOOSE;
        }
        // One with a vertex stays first, since its parts are fixed. So does the lower number, whatever the order.
        let is_kept = |x: usize, y: usize| if self.is_ring[x] != self.is_ring[y] { !self.is_ring[x] } else { x < y };
        let (kept, gone, turn) = if is_kept(other, one) { (other, one, across) } else { (one, other, across.back()) };
        let is_fixed = !self.is_ring[gone];
        let plain = Turn::plain(!turn.is_back);
        if is_fixed && (turn.shift - plain.shift - (turn.shift - plain.shift).round()).abs() >= LOOSE {
            return false;
        }
        self.above[gone] = kept;
        self.turns[gone] = if is_fixed { plain } else { turn };
        self.is_two_way[kept] |= self.is_two_way[gone];
        true
    }
}

/// Edges or ways up bands one after the other, whose segments add up
#[derive(Clone, Debug, Default)]
struct Ladder {
    /// The numbers of the items that add up
    items: Vec<usize>,
    /// For each item, whether its own parts grow on the way up, and how long it is
    ways: Vec<(bool, f64)>,
}

/// Lets an item have its nodes where a ladder has them that it is across from, so that layers don't lean. `leads` has the number of the item, whether its own parts grow along the ladder, and the ladder. Each class
/// follows the first one that leads it. More rounds are needed where bodies lead each other in a row.
fn follow(classes: &Classes, leads: &[(usize, bool, &Ladder)], parts: &mut [Vec<f64>]) {
    let mut is_led = vec![false; parts.len()];
    let leads: Vec<&(usize, bool, &Ladder)> = leads.iter().filter(|(item, ..)| {
        let first = classes.first(*item).0;
        !classes.is_two_way[first] && !std::mem::replace(&mut is_led[first], true)
    }).collect();
    for _ in 0..leads.len() {
        let mut is_same = true;
        for (item, is_up, leader) in &leads {
            let places = leader.places(classes, parts);
            let (first, turn) = classes.first(*item);
            let mut own: Vec<f64> = places.into_iter().map(|part| turn.of(if *is_up { part } else { 1.0 - part })).collect();
            own.sort_by(f64::total_cmp);
            is_same &= own.iter().zip(&parts[first]).all(|(a, b)| (a - b).abs() < 1e-12);
            parts[first] = own;
        }
        if is_same {
            break;
        }
    }
}

impl Ladder {
    /// Where layers end, as parts of the whole way up
    fn places(&self, classes: &Classes, parts: &[Vec<f64>]) -> Vec<f64> {
        let whole: f64 = self.ways.iter().map(|way| way.1).sum();
        let mut places = vec![0.0];
        let mut below = 0.0;
        for (&item, &(is_up, long)) in self.items.iter().zip(&self.ways) {
            let (first, turn) = classes.first(item);
            let back = turn.back();
            let mut own: Vec<f64> = parts[first].iter().map(|&part| back.of(part)).map(|part| if is_up { part } else { 1.0 - part }).collect();
            own.sort_by(f64::total_cmp);
            places.extend(own[1..].iter().map(|part| (below + part * long) / whole));
            below += long;
        }
        let last = places.len() - 1;
        places[last] = 1.0;
        places
    }
}

/// The segments of all edges and the layers of all bodies
pub struct Counts {
    classes: Classes,
    /// For the first of each class: where nodes are, from 0 to 1
    parts: Vec<Vec<f64>>,
    /// For each sweep, how many layers it has
    pub layers: Vec<usize>,
    /// The items of the bands without an upright edge, by the sweep and the band's face, or the source if there is no band at all
    rows: BTreeMap<(usize, Id<Face>), usize>,
}

/// The most by which segments may get longer or shorter so that a node is across from another one
const STRETCH: f64 = 1.8;

/// Where segments are wanted: how many up to each part
pub type Wish = Vec<(f64, f64)>;

/// Where wishes come from
pub enum Wishes<'a> {
    Sizes(&'a dyn Sizes),
    /// As many segments as elements of this size need, for a quick look, with the length of each edge that counts
    Even(f64, &'a dyn Fn(Id<Edge>) -> f64),
}

impl Wishes<'_> {
    fn even(wanted: f64) -> Wish {
        vec![(0.0, 0.0), (1.0, wanted)]
    }

    fn of_edge(&self, geometry: &dyn Geometry, edge: Id<Edge>) -> Result<Wish, Fault> {
        match self {
            Wishes::Sizes(sizes) => wish_of_edge(geometry, *sizes, edge),
            Wishes::Even(size, long) => Ok(Wishes::even(long(edge) / size)),
        }
    }

    /// Of the way from one ring of a face to the other, which is about so long
    fn of_rings(&self, geometry: &dyn Geometry, face: Id<Face>, low: &Side, pairs: &[Pair], long: f64) -> Wish {
        match self {
            Wishes::Sizes(sizes) => wish_of_rings(geometry, *sizes, face, low, pairs),
            Wishes::Even(size, _) => Wishes::even(long / size),
        }
    }
}

/// The sizes along the layers of a sweep that goes around an axis. A narrow groove needs small elements across it, but not all around the axis, so they may be longer there
/// than wide. Where the edge bounds a strip of an end, they can't be much longer than those across the strip.
struct Around<'a> {
    sizes: &'a dyn Sizes,
    /// Pieces of the other sides of such strips, with the sizes there
    others: &'a [([Vector; 2], f64)],
}

/// By how much sizes across a strip may differ, as a part of how wide it is
const SPREAD: f64 = 0.5;

/// How many times longer they may be
const LONGER: f64 = 4.0;

impl Sizes for Around<'_> {
    fn at(&self, point: Vector) -> f64 {
        self.sizes.at(point)
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        let own = self.sizes.on_edge(edge, at);
        let across = self.others.iter().map(|&(piece, size)| size + SPREAD * to_piece(at.point, piece)).fold(f64::INFINITY, f64::min);
        own.max((LONGER * own).min(self.sizes.along_edge(edge, at)).min(across))
    }
}

/// How far a point is from a straight piece
fn to_piece(point: Vector, [start, end]: [Vector; 2]) -> f64 {
    let (way, there) = (sub(end, start), sub(point, start));
    let part = if dot(way, way) > 0.0 { (dot(there, way) / dot(way, way)).clamp(0.0, 1.0) } else { 0.0 };
    distance(there, scale(way, part))
}

/// The straight pieces between points on the edges of a loop, and the sizes there
fn pieces_of(geometry: &dyn Geometry, sizes: &dyn Sizes, ring: &geom_api::Loop) -> Vec<([Vector; 2], f64)> {
    let mut pieces = Vec::new();
    for step in &ring.edges {
        let range = geometry.edge_range(step.edge);
        let at = |piece: usize| geometry.on_edge(step.edge, range.low + (range.high - range.low) * piece as f64 / PIECES as f64);
        let points: Vec<(Vector, f64)> = (0..=PIECES).map(at).map(|at| (at.point, sizes.on_edge(step.edge, &at))).collect();
        pieces.extend(points.windows(2).map(|pair| ([pair[0].0, pair[1].0], pair[0].1.min(pair[1].1))));
    }
    pieces
}

fn wish_of_edge(geometry: &dyn Geometry, sizes: &dyn Sizes, edge: Id<Edge>) -> Result<Wish, Fault> {
    let arc = Arc::new(geometry, edge);
    Ok(Course::of(geometry, sizes, edge)?.table.iter().map(|&(t, sum)| (arc.part(t), sum)).collect())
}

/// How many pieces measure a way without an edge, and how many such ways are measured
const PIECES: usize = 16;
const WAYS: usize = 4;

/// The wish between two loops of a face, or two faces if there is none between
fn wish_across(ways: &[Vec<([f64; 3], f64)>]) -> Wish {
    let mut wish = vec![(0.0, 0.0)];
    for piece in 1..=PIECES {
        let steps = ways.iter().map(|way| 2.0 * distance(way[piece - 1].0, way[piece].0) / (way[piece - 1].1 + way[piece].1));
        let sum = wish[piece - 1].1 + steps.sum::<f64>() / ways.len() as f64;
        wish.push((piece as f64 / PIECES as f64, sum));
    }
    wish
}

fn wish_of_rings(geometry: &dyn Geometry, sizes: &dyn Sizes, face: Id<Face>, low: &Side, pairs: &[Pair]) -> Wish {
    let way = Way::new(geometry, face);
    let (step, is_forward) = low[0];
    let pair = pairs.iter().find(|pair| pair.edges[0] == step).expect("both rings are paired");
    let [from, to] = pair.edges.map(|edge| Arc::new(geometry, edge));
    let ways: Vec<Vec<([f64; 3], f64)>> = (0..WAYS).map(|k| {
        let part = (k as f64 + 0.5) / WAYS as f64;
        let along = scale(from.along(part), if is_forward { 1.0 } else { -1.0 });
        let (start, end) = (way.start(from.point(part), along), way.on(to.point(pair.turn.of(part))));
        (0..=PIECES).map(|piece| {
            let (at, uv) = way.at(&start, &end, piece as f64 / PIECES as f64);
            (at, sizes.on_face(face, &geometry.on_face(face, uv)))
        }).collect()
    }).collect();
    wish_across(&ways)
}

/// Where wishes are measured between opposite sides of a face that gets a net, as parts of the way from one to the other
const INSIDE: [f64; 3] = [0.25, 0.5, 0.75];

/// What the inside of a face asks for along its sides, if those across from each other have the same segments: a hill may be there that no edge knows
/// of. Sizes don't tell in which direction a face bends, and a round hole needs no more segments along its axis. So a row counts only as much as it
/// bends itself. Each wish comes with the edge whose parts it is measured by.
fn wishes_inside(geometry: &dyn Geometry, sizes: &dyn Sizes, classes: &Classes, face: Id<Face>) -> Vec<(Id<Edge>, Wish)> {
    let opposite: Vec<[Side; 2]> = match mesh_surface::outline(geometry, face) {
        Some(Outline::Corners([a, b, c, d])) => vec![[a, c], [b, d]],
        Some(Outline::Rings([one, other])) => vec![[one, other]],
        None => return Vec::new(),
    };
    let way = Way::new(geometry, face);
    let mut wishes = Vec::new();
    for [one, other] in opposite {
        for &(edge, is_forward) in &one {
            let (first, turn) = classes.first(edge.index());
            // The sides of a ring may have several edges in one class. The one across is that which is the nearest.
            let from = Arc::new(geometry, edge);
            let across = other.iter().filter(|step| classes.first(step.0.index()).0 == first).map(|step| {
                let (to, back) = (Arc::new(geometry, step.0), classes.first(step.0.index()).1.back());
                let ends: Vec<Vector> = (0..=PIECES).map(|piece| to.point(back.of(turn.of(piece as f64 / PIECES as f64)))).collect();
                (distance(from.point(0.5), ends[PIECES / 2]), ends)
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, ends)) = across else { continue };
            let ways: Vec<_> = ends.into_iter().enumerate().map(|(piece, end)| {
                let part = piece as f64 / PIECES as f64;
                let along = scale(from.along(part), if is_forward { 1.0 } else { -1.0 });
                (way.start(from.point(part), along), way.on(end))
            }).collect();
            wishes.extend(INSIDE.iter().map(|&inside| {
                let row: Vec<(SurfacePoint, f64)> = ways.iter().map(|(start, end)| {
                    let at = geometry.on_face(face, way.at(start, end, inside).1);
                    let size = sizes.on_face(face, &at);
                    (at, size)
                }).collect();
                let bend = |at: &SurfacePoint| at.bends().map_or(0.0, |[a, b]| a.abs().max(b.abs()));
                let mut wish = vec![(0.0, 0.0)];
                for (piece, pair) in row.windows(2).enumerate() {
                    let [(a, one), (b, other)] = pair else { break };
                    // As long as a way that turns as much where the face bends the most
                    let long = distance(a.normal, b.normal) / bend(a).max(bend(b));
                    let steps = if long.is_finite() { 2.0 * long.min(distance(a.point, b.point)) / (one + other) } else { 0.0 };
                    wish.push(((piece + 1) as f64 / PIECES as f64, wish[piece].1 + steps));
                }
                (edge, wish)
            }));
        }
    }
    wishes
}

/// Between two closed surfaces
fn wish_of_wall(geometry: &dyn Geometry, sizes: &dyn Sizes, sweep: &Sweep) -> Wish {
    let mut ways = Vec::new();
    for &[from, to] in &sweep.caps {
        let ranges = geometry.face_range(from);
        for place in [[0.3, 0.3], [0.7, 0.6]] {
            let uv = [0, 1].map(|x| ranges[x].low + place[x] * (ranges[x].high - ranges[x].low));
            let start = geometry.on_face(from, uv).point;
            let end = geometry.project_to_face(to, start).point;
            ways.push((0..=PIECES).map(|piece| {
                let at = geom_api::vector::between(start, end, piece as f64 / PIECES as f64);
                (at, sizes.at(at))
            }).collect());
        }
    }
    wish_across(&ways)
}

/// A member of a class: how its parts belong to those of the first one, whether it can begin anywhere, and what it wants
type Member = (Turn, bool, Wish);

/// The least number of segments that satisfies each member of a class at each place, summed up over the parts of the first one
fn joined(members: &[Member], is_two_way: bool) -> Wish {
    // Each member as pieces with a rate, by the parts of the first
    let mut pieces: Vec<Vec<(f64, f64, f64)>> = Vec::new();
    let mut add = |turn: Turn, is_ring: bool, wish: &Wish| {
        let mut own = Vec::with_capacity(wish.len());
        for pair in wish.windows(2) {
            let (a, b) = (turn.of(pair[0].0), turn.of(pair[1].0));
            let (low, high) = (a.min(b), a.max(b));
            if !(high > low) {
                continue;
            }
            let rate = (pair[1].1 - pair[0].1) / (high - low);
            let down = if is_ring { low.floor() } else { 0.0 };
            let (low, high) = (low - down, high - down);
            if is_ring && high > 1.0 {
                own.push((low, 1.0, rate));
                own.push((0.0, high - 1.0, rate));
            } else {
                own.push((low.max(0.0), high.min(1.0), rate));
            }
        }
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        pieces.push(own);
    };
    for (turn, is_ring, wish) in members {
        add(*turn, *is_ring, wish);
        if is_two_way {
            add(turn.then(Turn::plain(false)), *is_ring, wish);
        }
    }
    let mut breaks: Vec<f64> = pieces.iter().flatten().flat_map(|piece| [piece.0, piece.1]).chain([0.0, 1.0]).collect();
    breaks.sort_by(f64::total_cmp);
    breaks.dedup_by(|b, a| *b - *a < 1e-12);
    let mut places = vec![0usize; pieces.len()];
    let mut joined = vec![(0.0, 0.0)];
    for pair in breaks.windows(2) {
        let middle = (pair[0] + pair[1]) / 2.0;
        let mut rate = 0.0f64;
        for (own, place) in pieces.iter().zip(&mut places) {
            while *place + 1 < own.len() && own[*place].1 < middle {
                *place += 1;
            }
            rate = rate.max(own[*place].2);
        }
        joined.push((pair[1], joined[joined.len() - 1].1 + rate * (pair[1] - pair[0])));
    }
    joined
}

/// Cuts a wish into equal numbers.
fn cut(wish: &Wish, count: usize) -> Vec<f64> {
    let whole = wish[wish.len() - 1].1;
    let mut place = 1;
    (0..=count).map(|k| {
        if k == 0 || k == count {
            return if k == 0 { 0.0 } else { 1.0 };
        }
        let wanted = whole * k as f64 / count as f64;
        while place + 1 < wish.len() && wish[place].1 < wanted {
            place += 1;
        }
        let ((a, from), (b, to)) = (wish[place - 1], wish[place]);
        a + (b - a) * ((wanted - from) / (to - from)).clamp(0.0, 1.0)
    }).collect()
}

/// What a source that isn't a simple net asks for on one of its edges
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub edge: Id<Edge>,
    /// 1, 2 or 4
    pub multiple: usize,
    pub least: usize,
}

/// Sides without an upright edge that are across from each other for a body between them have the same rows. `shared` are the sides that were counted,
/// each with an edge of its lower loop.
fn join_rows_across(geometry: &dyn Geometry, sweeps: &[Sweep], classes: &mut Classes, shared: &BTreeMap<Id<Face>, (usize, Id<Edge>)>) {
    let topology = geometry.topology();
    let is_one_loop = |face: Id<Face>, one: Id<Edge>, other: Id<Edge>| {
        topology.faces[face].loops.iter().any(|ring| [one, other].iter().all(|edge| ring.edges.iter().any(|step| step.edge == *edge)))
    };
    let mut across: BTreeMap<Id<Face>, Vec<(Id<Face>, usize, usize)>> = BTreeMap::new();
    for (number, sweep) in sweeps.iter().enumerate() {
        for &[from, to] in &sweep.caps {
            across.entry(from).or_default().push((to, number, 0));
            across.entry(to).or_default().push((from, number, 1));
        }
    }
    // They may be several bodies apart.
    let mut known: BTreeMap<Id<Face>, (usize, Id<Edge>)> = BTreeMap::new();
    for (&start, &place) in shared {
        if known.contains_key(&start) {
            continue;
        }
        known.insert(start, place);
        let mut queue = vec![start];
        while let Some(face) = queue.pop() {
            let (item, low) = known[&face];
            for &(to, number, end) in across.get(&face).into_iter().flatten() {
                let Some(pair) = sweeps[number].pairs.iter().find(|pair| pair.edges[end] == low) else { continue };
                let beyond = pair.edges[1 - end];
                if known.contains_key(&to) {
                    continue;
                }
                if let Some(&(own, edge)) = shared.get(&to) {
                    classes.join(item, own, Turn::plain(is_one_loop(to, edge, beyond)));
                }
                known.insert(to, (item, beyond));
                queue.push(to);
            }
        }
    }
}

fn has_edge(geometry: &dyn Geometry, face: Id<Face>, edge: Id<Edge>) -> bool {
    geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges).any(|step| step.edge == edge)
}

/// Two sides of a face whose segments have to be as many
pub type Even = (Id<Face>, [Side; 2]);

/// What asks for numbers of segments
#[derive(Default)]
pub struct Rules {
    /// Pairs of edges on both sides of mapped sources
    pub across: Vec<Pair>,
    /// Opposite sides of mapped sources that have different numbers of edges
    pub evens: Vec<Even>,
    /// Edges whose number has to be a multiple of 2 or 4 and at least another one
    pub multiples: Vec<Rule>,
    /// The least number of layers
    pub through: usize,
    /// What outlines within sides ask for around them
    pub closer: Closer,
}

/// Finds numbers that fit all sweeps.
pub fn count(geometry: &dyn Geometry, wishes_from: &Wishes, sweeps: &[Sweep], rules: &Rules) -> Result<Counts, Fault> {
    let topology = geometry.topology();
    let edges = topology.edges.len();
    let mut classes = Classes {
        above: (0..edges).collect(), turns: vec![Turn::NONE; edges], is_ring: topology.edges.ids().map(|edge| topology.edges[edge].ends.is_none()).collect(),
        is_two_way: vec![false; edges],
    };
    for pair in sweeps.iter().flat_map(|sweep| sweep.pairs.iter().chain(&sweep.rungs)).chain(&rules.across) {
        if !classes.join(pair.edges[0].index(), pair.edges[1].index(), pair.turn) {
            let detail = format!(
                "its places are across from other ones of edge {} than vertices say, by another way through the model; removing vertices or a cut may help",
                pair.edges[1].number()
            );
            return Err(Fault::new(VERTICES_DISAGREE, Subject::Edge(pair.edges[0].number()), detail));
        }
    }

    // Ways up
    let mut wishes: Vec<Option<Wish>> = vec![None; edges];
    let mut rows: BTreeMap<(usize, Id<Face>), usize> = BTreeMap::new();
    // With the number of the sweep
    let mut ladders: Vec<(usize, Ladder)> = Vec::new();
    // Sides without an upright edge that were counted, with the first edge below
    let mut shared: BTreeMap<Id<Face>, (usize, Id<Edge>)> = BTreeMap::new();
    let mut add = |classes: &mut Classes, wishes: &mut Vec<Option<Wish>>, wish: Wish| {
        classes.above.push(wishes.len());
        classes.turns.push(Turn::NONE);
        classes.is_ring.push(false);
        classes.is_two_way.push(false);
        wishes.push(Some(wish));
        wishes.len() - 1
    };
    let along = |side: &Side| Ladder {
        items: side.iter().map(|step| step.0.index()).collect(), ways: side.iter().map(|step| (step.1, geometry.length(step.0).value)).collect(),
    };
    for (number, sweep) in sweeps.iter().enumerate() {
        // The way up a band without an upright edge
        let mut across = |classes: &mut Classes, wishes: &mut Vec<Option<Wish>>, face: Id<Face>, [low, high]: [&Side; 2]| {
            let around = |side: &Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
            let long = 2.0 * geometry.area(face).value / (around(low) + around(high));
            let item = add(classes, wishes, wishes_from.of_rings(geometry, face, low, &sweep.rungs, long));
            // The body on the other side has the same rows, and may count them from the other end.
            let (known, from) = *shared.entry(face).or_insert((item, low[0].0));
            if known != item {
                classes.join(known, item, Turn::plain(from == low[0].0));
            }
            rows.insert((number, face), item);
            (item, long)
        };
        for rim in &sweep.rims {
            let mut ladder = Ladder::default();
            for bands in &rim.steps {
                match &bands[0].outline {
                    // All its upright edges are paired around the hole already.
                    Outline::Corners([_, right, _, _]) => {
                        if let Some(band) = bands.iter().find(|band| matches!(&band.outline, Outline::Corners([_, own, _, _]) if own.len() != right.len())) {
                            let detail = String::from("it has another number of edges on its way up than the face beside it");
                            return Err(Fault::new(COUNTS_DISAGREE, Subject::Face(band.face.number()), detail));
                        }
                        let own = along(right);
                        ladder.items.extend(own.items);
                        ladder.ways.extend(own.ways);
                    }
                    Outline::Rings([low, high]) => {
                        let (item, long) = across(&mut classes, &mut wishes, bands[0].face, [low, high]);
                        ladder.items.push(item);
                        ladder.ways.push((true, long));
                    }
                }
            }
            ladders.push((number, ladder));
        }
        for wall in &sweep.walls {
            let mut rings: BTreeMap<Id<Face>, (usize, f64)> = BTreeMap::new();
            for band in &wall.bands {
                if let Outline::Rings([low, high]) = &band.outline {
                    rings.insert(band.face, across(&mut classes, &mut wishes, band.face, [low, high]));
                }
            }
            let mut ladder = Ladder::default();
            for rise in &wall.way {
                let (item, way) = match *rise {
                    Rise::Along(edge, is_forward) => (edge.index(), (is_forward, geometry.length(edge).value)),
                    Rise::Across(face) => (rings[&face].0, (true, rings[&face].1)),
                };
                ladder.items.push(item);
                ladder.ways.push(way);
            }
            ladders.push((number, ladder));
        }
        if sweep.is_closed() {
            let wish = match wishes_from {
                Wishes::Sizes(sizes) => wish_of_wall(geometry, *sizes, sweep),
                Wishes::Even(..) => Wishes::even(1.0),
            };
            let item = add(&mut classes, &mut wishes, wish);
            ladders.push((number, Ladder { items: vec![item], ways: vec![(true, 1.0)] }));
            rows.insert((number, sweep.caps[0][0]), item);
        }
    }
    join_rows_across(geometry, sweeps, &mut classes, &shared);

    // Opposite sides with different edges. Those with the same ones are in the same classes already.
    let of_walls = sweeps.iter().flat_map(|sweep| &sweep.walls).flat_map(|wall| &wall.bands).filter_map(|band| match &band.outline {
        Outline::Corners(sides) => Some((band.face, sides)),
        Outline::Rings(_) => None,
    });
    let opposite = of_walls.flat_map(|(face, [low, right, high, left])| [(face, [low, high]), (face, [right, left])]);
    let mut balances: Vec<(Id<Face>, [Ladder; 2])> = Vec::new();
    for (face, sides) in opposite.chain(rules.evens.iter().map(|(face, [one, other])| (*face, [one, other]))) {
        // Both in the same direction
        let back = |ladder: Ladder| Ladder { items: ladder.items.into_iter().rev().collect(), ways: ladder.ways.into_iter().rev().map(|(is_up, long)| (!is_up, long)).collect() };
        let [one, other] = sides.map(along);
        let other = back(other);
        let firsts = |ladder: &Ladder| ladder.items.iter().map(|&item| classes.first(item).0).collect::<Vec<usize>>();
        if firsts(&one) != firsts(&other) {
            balances.push((face, [one, other]));
        }
    }

    // What leads up in every sweep that has it, and always around an axis
    let mut around: BTreeSet<usize> = BTreeSet::new();
    for sweep in sweeps.iter().filter(|sweep| goes_around(geometry, sweep)) {
        around.extend(ups(sweep).map(|step| classes.first(step.0.index()).0));
    }
    // What is across from such an edge on the end of another body
    let mut across: BTreeMap<usize, Vec<([Vector; 2], f64)>> = BTreeMap::new();
    let measured = if let Wishes::Sizes(sizes) = wishes_from { Some(sizes) } else { None };
    for (face, sizes) in sweeps.iter().flat_map(|sweep| &sweep.caps).flatten().filter_map(|&face| Some((&topology.faces[face], measured?))) {
        for (number, ring) in face.loops.iter().enumerate() {
            for step in ring.edges.iter().filter(|step| around.contains(&classes.first(step.edge.index()).0)) {
                let others = face.loops.iter().enumerate().filter(|other| other.0 != number);
                across.entry(step.edge.index()).or_default().extend(others.flat_map(|other| pieces_of(geometry, *sizes, other.1)));
            }
        }
    }
    let mut members: Vec<Vec<Member>> = vec![Vec::new(); wishes.len()];
    let mut least = vec![1usize; wishes.len()];
    for (item, wish) in wishes.into_iter().enumerate() {
        let (first, turn) = classes.first(item);
        let wish = match wish {
            Some(wish) => wish,
            None => {
                let edge = Id::new(item);
                if topology.edges[edge].ends.is_none_or(|ends| ends[0] == ends[1]) {
                    least[first] = 3;
                }
                match wishes_from {
                    Wishes::Sizes(sizes) if around.contains(&first) => wish_of_edge(geometry, &Around { sizes: *sizes, others: across.get(&item).map_or(&[], |pieces| pieces) }, edge)?,
                    _ => wishes_from.of_edge(geometry, edge)?,
                }
            }
        };
        members[first].push((turn, classes.is_ring[item], wish));
    }
    if let Wishes::Sizes(sizes) = wishes_from {
        let bands: BTreeSet<Id<Face>> = sweeps.iter().flat_map(Sweep::bands).map(|band| band.face).collect();
        let is_mapped = |face: Id<Face>| rules.across.iter().any(|pair| has_edge(geometry, face, pair.edges[0])) || rules.evens.iter().any(|even| even.0 == face);
        for face in topology.faces.ids().filter(|&face| bands.contains(&face) || is_mapped(face)) {
            for (edge, wish) in wishes_inside(geometry, *sizes, &classes, face) {
                let (first, turn) = classes.first(edge.index());
                if !around.contains(&first) {
                    members[first].push((turn, classes.is_ring[edge.index()], wish));
                }
            }
        }
    }
    for (edge, wish) in &rules.closer.edges {
        let (first, turn) = classes.first(edge.index());
        members[first].push((turn, classes.is_ring[edge.index()], wish.clone()));
    }
    for (number, face, wish) in &rules.closer.rows {
        let item = rows[&(*number, *face)];
        let (first, turn) = classes.first(item);
        members[first].push((turn, classes.is_ring[item], wish.clone()));
    }
    let joined: Vec<Wish> = members.iter().enumerate().map(|(item, members)| {
        if members.is_empty() { Vec::new() } else { joined(members, classes.is_two_way[item]) }
    }).collect();
    let wanted: Vec<f64> = joined.iter().map(|wish| wish.last().map_or(0.0, |last| last.1)).collect();
    let mut multiples = vec![1; wanted.len()];
    for rule in &rules.multiples {
        let (first, _) = classes.first(rule.edge.index());
        multiples[first] = multiples[first].max(rule.multiple);
        least[first] = least[first].max(rule.least);
    }
    let mut counts: Vec<usize> = wanted.iter().zip(&least).map(|(&wanted, &least)| whole(wanted).max(least)).collect();
    let firsts = |ladder: &Ladder| ladder.items.iter().map(|&item| classes.first(item).0).collect::<Vec<usize>>();
    let ups: Vec<(usize, Vec<usize>)> = ladders.iter().map(|(number, ladder)| (*number, firsts(ladder))).collect();
    let evens: Vec<(Id<Face>, [Vec<usize>; 2])> = balances.iter().map(|(face, sides)| (*face, sides.each_ref().map(firsts))).collect();
    let layers = fit(&mut counts, &wanted, &multiples, &ups, &evens, sweeps, rules.through)?;
    let mut parts: Vec<Vec<f64>> = joined.iter().zip(&counts).map(|(wish, &count)| if wish.is_empty() { Vec::new() } else { cut(wish, count) }).collect();

    // An edge follows several that are across from it, and sides with one step follow the first one of the same body that has the most. So a hole has its layers where the outside has them, and none lean in
    // a thin wall between both.
    let mut leads: Vec<(usize, bool, &Ladder)> = Vec::new();
    for (_, [one, other]) in &balances {
        for (ladder, leader) in [(one, other), (other, one)] {
            if let (&[item], true) = (&ladder.items[..], leader.items.len() > 1) {
                leads.push((item, ladder.ways[0].0, leader));
            }
        }
    }
    for (number, ladder) in &ladders {
        let own = || ladders.iter().filter(|other| other.0 == *number).map(|other| &other.1);
        let most = own().map(|other| other.items.len()).max().unwrap_or(0);
        let leader = own().find(|other| other.items.len() == most).expect("it has a ladder itself");
        if let (&[item], true) = (&ladder.items[..], leader.items != ladder.items) {
            leads.push((item, ladder.ways[0].0, leader));
        }
    }
    follow(&classes, &leads, &mut parts);
    Ok(Counts { classes, parts, layers, rows })
}

/// Raises counts until all are multiples of what they have to be, all ways up through a body have the same sum, and so have opposite sides. `ladders` has the ways up with the numbers of their sweeps, and `evens` the
/// sides. Gives the numbers of layers.
fn fit(
    counts: &mut [usize], wanted: &[f64], multiples: &[usize], ladders: &[(usize, Vec<usize>)], evens: &[(Id<Face>, [Vec<usize>; 2])], sweeps: &[Sweep], through: usize,
) -> Result<Vec<usize>, Fault> {
    let most: Vec<usize> = counts.iter().map(|&count| MOST * (count + through + 1)).collect();
    let sum = |counts: &[usize], items: &[usize]| -> usize { items.iter().map(|&item| counts[item]).sum() };
    // Brings some items nearer to a sum, by the one whose segments are the longest for what is wanted. Gives a number that got too large.
    let raise = |counts: &mut [usize], items: &[usize], lacks: usize| {
        let long = |item: usize| wanted[item] / counts[item] as f64;
        let item = *items.iter().rev().max_by(|&&a, &&b| long(a).total_cmp(&long(b))).expect("a way has a step");
        counts[item] += if items.len() == 1 { lacks } else { 1 };
        (counts[item] > most[item]).then_some(most[item])
    };
    loop {
        let mut is_done = true;
        for (count, multiple) in counts.iter_mut().zip(multiples) {
            *count = count.next_multiple_of(*multiple);
        }
        let mut layers = vec![through.max(1); sweeps.len()];
        for (number, items) in ladders {
            layers[*number] = layers[*number].max(sum(counts, items));
        }
        for (number, items) in ladders {
            let own = sum(counts, items);
            if own < layers[*number] {
                is_done = false;
                if let Some(most) = raise(counts, items, layers[*number] - own) {
                    let detail = format!("no numbers of layers fit all sides of the body: one of them would need more than {}", most);
                    return Err(Fault::new(COUNTS_DISAGREE, Subject::Body(sweeps[*number].body.number()), detail));
                }
            }
        }
        for (face, [one, other]) in evens {
            let sums = [one, other].map(|items| sum(counts, items));
            if sums[0] != sums[1] {
                is_done = false;
                if let Some(most) = raise(counts, if sums[0] < sums[1] { one } else { other }, sums[0].abs_diff(sums[1])) {
                    let detail = format!("no numbers of segments fit opposite sides of the face: one of its edges would need more than {}", most);
                    return Err(Fault::new(COUNTS_DISAGREE, Subject::Face(face.number()), detail));
                }
            }
        }
        if is_done {
            return Ok(layers);
        }
    }
}

impl Counts {
    /// The first of the class of an edge, and how the edge's parts belong to the first one's
    fn of(&self, edge: Id<Edge>) -> (usize, Turn) {
        self.classes.first(edge.index())
    }

    /// How many segments an edge has
    pub fn segments(&self, edge: Id<Edge>) -> usize {
        self.parts[self.of(edge).0].len() - 1
    }

    /// The parts of an edge where its nodes are, in the order of its class
    pub fn places(&self, edge: Id<Edge>) -> Vec<f64> {
        let (first, turn) = self.of(edge);
        let back = turn.back();
        self.parts[first].iter().map(|&part| back.of(part)).collect()
    }

    /// Moves the node of an edge that is the nearest to a part of it to that place, with those on both sides of it up to the next ones that stay, which `pinned` has for each class. Nothing is
    /// done where segments would get too long or too short by that.
    pub fn pin(&mut self, edge: Id<Edge>, part: f64, pinned: &mut BTreeMap<usize, BTreeSet<usize>>) {
        let (first, turn) = self.of(edge);
        let own = pinned.entry(first).or_default();
        let parts = &mut self.parts[first];
        let last = parts.len() - 1;
        let to = turn.of(part);
        let to = if (0.0..=1.0).contains(&to) { to } else { to.rem_euclid(1.0) };
        let Some(k) = (1..last).min_by(|&a, &b| (parts[a] - to).abs().total_cmp(&(parts[b] - to).abs())) else { return };
        if own.contains(&k) {
            return;
        }
        let [low, high] = [own.range(..k).next_back().copied().unwrap_or(0), own.range(k..).next().copied().unwrap_or(last)];
        let from = parts[k];
        let by = [low, high].map(|end| (to - parts[end]) / (from - parts[end]));
        if by.iter().all(|by| (1.0 / STRETCH..=STRETCH).contains(by)) {
            let ends = [low, high].map(|end| parts[end]);
            for (place, part) in parts.iter_mut().enumerate().take(high).skip(low + 1) {
                let side = if place <= k { 0 } else { 1 };
                *part = ends[side] + (*part - ends[side]) * by[side];
            }
            parts[k] = to;
            own.insert(k);
        }
    }

    /// The nodes along a side, each as an edge and its place in the edge's class. A ring has its first node only once.
    pub fn along(&self, geometry: &dyn Geometry, side: &Side, is_ring: bool) -> Vec<(Id<Edge>, usize)> {
        let mut nodes = Vec::new();
        for &(edge, is_forward) in side {
            let places = self.places(edge);
            let count = places.len() - 1;
            // The class's own order may be against the edge.
            let is_up = if geometry.topology().edges[edge].ends.is_none() { places[count] > places[0] } else { places[0] < places[count] };
            let order: Vec<usize> = if is_up == is_forward { (0..=count).collect() } else { (0..=count).rev().collect() };
            if !nodes.is_empty() {
                nodes.pop();
            }
            nodes.extend(order.into_iter().map(|k| (edge, k)));
        }
        if is_ring {
            nodes.pop();
        }
        nodes
    }

    /// Which node of the second edge is across from the node `k` of the first one, both in the order of their classes
    pub fn across(&self, pair: &Pair, k: usize) -> usize {
        let count = self.segments(pair.edges[0]) as i64;
        let [(_, one), (_, other)] = pair.edges.map(|edge| self.of(edge));
        let turn = one.back().then(pair.turn).then(other);
        let place = (turn.shift * count as f64).round() as i64 + if turn.is_back { -(k as i64) } else { k as i64 };
        if place >= 0 && place <= count { place as usize } else { place.rem_euclid(count) as usize }
    }

    /// The parts of the way up a band where rows are, for a band that has no upright edge, or of the way from a source to its target if there is no band
    pub fn rows(&self, sweep: usize, face: Id<Face>) -> Vec<f64> {
        let (first, turn) = self.classes.first(self.rows[&(sweep, face)]);
        let back = turn.back();
        let mut rows: Vec<f64> = self.parts[first].iter().map(|&part| back.of(part)).collect();
        rows.sort_by(f64::total_cmp);
        rows
    }
}
