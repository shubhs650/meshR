//! How many segments each edge gets, and where, so that all sweeps of a model fit together

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, distance, scale};
use geom_api::{Edge, Face, Geometry, SurfacePoint};
use mesh_line::{Course, whole};
use mesh_surface::{Outline, Side, Way};
use size_field::Sizes;

use crate::arc::Arc;
use crate::sweep::{Pair, Sweep};
use crate::turn::Turn;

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

/// One way up, along which layers are counted
#[derive(Clone, Debug, Default)]
pub struct Ladder {
    pub body: usize,
    /// The numbers of the items that add up
    items: Vec<usize>,
    /// For each item, whether its own parts grow on the way up, and how long it is
    ways: Vec<(bool, f64)>,
}

/// Lets sides with one step have their layers where sides of the same body with several steps have them, so that layers don't lean. Each class
/// follows the first one that leads it. More rounds are needed where bodies lead each other in a row.
fn follow(classes: &Classes, ladders: &[Ladder], parts: &mut [Vec<f64>]) {
    // For each ladder, the one that leads it
    let mut leaders: Vec<Option<usize>> = vec![None; ladders.len()];
    let mut is_led = vec![false; parts.len()];
    for (number, ladder) in ladders.iter().enumerate() {
        let own = || ladders.iter().enumerate().filter(|(_, other)| other.body == ladder.body);
        let Some(most) = own().map(|(_, other)| other.items.len()).max() else { continue };
        let &[item] = &ladder.items[..] else { continue };
        let first = classes.first(item).0;
        if most > 1 && !classes.is_two_way[first] && !std::mem::replace(&mut is_led[first], true) {
            leaders[number] = own().find(|(_, other)| other.items.len() == most).map(|found| found.0);
        }
    }
    for _ in 0..ladders.len() {
        let mut is_same = true;
        for (ladder, leader) in ladders.iter().zip(&leaders) {
            let Some(leader) = leader else { continue };
            let places = ladders[*leader].places(classes, parts);
            let (first, turn) = classes.first(ladder.items[0]);
            let mut own: Vec<f64> = places.into_iter().map(|part| turn.of(if ladder.ways[0].0 { part } else { 1.0 - part })).collect();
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
    /// The items of the bands without an upright edge, by sweep, hole, step
    rows: Vec<Vec<Vec<usize>>>,
}

/// Where segments are wanted: how many up to each part
type Wish = Vec<(f64, f64)>;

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

/// Finds numbers that fit all sweeps. `across` are pairs of edges on both sides of mapped sources, `rules` the edges whose number has to
/// be a multiple of 2 or 4 and at least another one, and `through` the least number of layers.
pub fn count(
    geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], across: &[Pair], rules: &[Rule], through: usize,
) -> Result<Counts, Fault> {
    let topology = geometry.topology();
    let edges = topology.edges.len();
    let mut classes = Classes {
        above: (0..edges).collect(), turns: vec![Turn::NONE; edges], is_ring: topology.edges.ids().map(|edge| topology.edges[edge].ends.is_none()).collect(),
        is_two_way: vec![false; edges],
    };
    for pair in sweeps.iter().flat_map(|sweep| sweep.pairs.iter().chain(&sweep.rungs)).chain(across) {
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
    let mut rows = Vec::new();
    let mut ladders = Vec::new();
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
    for (number, sweep) in sweeps.iter().enumerate() {
        let mut of_rims = Vec::new();
        for rim in &sweep.rims {
            let mut of_steps = Vec::new();
            let mut ladder = Ladder { body: number, ..Ladder::default() };
            for bands in &rim.steps {
                match &bands[0].outline {
                    // All its upright edges are paired around the hole already.
                    Outline::Corners([_, right, _, _]) => {
                        if let Some(band) = bands.iter().find(|band| matches!(&band.outline, Outline::Corners([_, own, _, _]) if own.len() != right.len())) {
                            let detail = String::from("it has another number of edges on its way up than the face beside it");
                            return Err(Fault::new(COUNTS_DISAGREE, Subject::Face(band.face.number()), detail));
                        }
                        ladder.items.extend(right.iter().map(|step| step.0.index()));
                        ladder.ways.extend(right.iter().map(|step| (step.1, geometry.length(step.0).value)));
                        of_steps.push(right[0].0.index());
                    }
                    Outline::Rings([low, high]) => {
                        let face = bands[0].face;
                        let item = add(&mut classes, &mut wishes, wish_of_rings(geometry, sizes, face, low, &sweep.rungs));
                        // The body on the other side has the same rows, and may count them from the other end.
                        let (known, from) = *shared.entry(face).or_insert((item, low[0].0));
                        if known != item {
                            classes.join(known, item, Turn::plain(from == low[0].0));
                        }
                        ladder.items.push(item);
                        let around = |side: &Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
                        ladder.ways.push((true, 2.0 * geometry.area(face).value / (around(low) + around(high))));
                        of_steps.push(item);
                    }
                }
            }
            of_rims.push(of_steps);
            ladders.push(ladder);
        }
        if sweep.rims.is_empty() {
            let item = add(&mut classes, &mut wishes, wish_of_wall(geometry, sizes, sweep));
            ladders.push(Ladder { body: number, items: vec![item], ways: vec![(true, 1.0)] });
            of_rims.push(vec![item]);
        }
        rows.push(of_rims);
    }
    join_rows_across(geometry, sweeps, &mut classes, &shared);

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
                wish_of_edge(geometry, sizes, edge)?
            }
        };
        members[first].push((turn, classes.is_ring[item], wish));
    }
    let is_band = |face: Id<Face>| sweeps.iter().any(|sweep| sweep.rims.iter().any(|rim| rim.steps.iter().flatten().any(|band| band.face == face)));
    for face in topology.faces.ids().filter(|&face| is_band(face) || across.iter().any(|pair| has_edge(geometry, face, pair.edges[0]))) {
        for (edge, wish) in wishes_inside(geometry, sizes, &classes, face) {
            let (first, turn) = classes.first(edge.index());
            members[first].push((turn, classes.is_ring[edge.index()], wish));
        }
    }
    let joined: Vec<Wish> = members.iter().enumerate().map(|(item, members)| {
        if members.is_empty() { Vec::new() } else { joined(members, classes.is_two_way[item]) }
    }).collect();
    let wanted: Vec<f64> = joined.iter().map(|wish| wish.last().map_or(0.0, |last| last.1)).collect();
    let mut multiples = vec![1; wanted.len()];
    for rule in rules {
        let (first, _) = classes.first(rule.edge.index());
        multiples[first] = multiples[first].max(rule.multiple);
        least[first] = least[first].max(rule.least);
    }
    let mut counts: Vec<usize> = wanted.iter().zip(&least).map(|(&wanted, &least)| whole(wanted).max(least)).collect();
    let firsts: Vec<Ladder> = ladders.iter().map(|ladder| Ladder { items: ladder.items.iter().map(|&item| classes.first(item).0).collect(), ..ladder.clone() }).collect();
    let layers = fit(&mut counts, &wanted, &multiples, &firsts, sweeps, through)?;
    let mut parts: Vec<Vec<f64>> = joined.iter().zip(&counts).map(|(wish, &count)| if wish.is_empty() { Vec::new() } else { cut(wish, count) }).collect();
    follow(&classes, &ladders, &mut parts);
    Ok(Counts { classes, parts, layers, rows })
}

/// Raises counts until all are multiples of what they have to be, and all ways up through a body have the same sum. Gives the numbers of layers.
fn fit(
    counts: &mut [usize], wanted: &[f64], multiples: &[usize], ladders: &[Ladder], sweeps: &[Sweep], through: usize,
) -> Result<Vec<usize>, Fault> {
    let most: Vec<usize> = counts.iter().map(|&count| MOST * (count + through + 1)).collect();
    loop {
        let mut is_done = true;
        for (count, multiple) in counts.iter_mut().zip(multiples) {
            *count = count.next_multiple_of(*multiple);
        }
        let mut layers = vec![through.max(1); sweeps.len()];
        for ladder in ladders {
            layers[ladder.body] = layers[ladder.body].max(ladder.items.iter().map(|&item| counts[item]).sum());
        }
        for ladder in ladders {
            let sum: usize = ladder.items.iter().map(|&item| counts[item]).sum();
            if sum < layers[ladder.body] {
                is_done = false;
                // The one whose segments are the longest for what is wanted
                let long = |item: usize| wanted[item] / counts[item] as f64;
                let item = *ladder.items.iter().rev().max_by(|&&a, &&b| long(a).total_cmp(&long(b))).expect("a way up has a step");
                counts[item] += if ladder.items.len() == 1 { layers[ladder.body] - sum } else { 1 };
                if counts[item] > most[item] {
                    let detail = format!("no numbers of layers fit all sides of the body: one of them would need more than {}", most[item]);
                    return Err(Fault::new(COUNTS_DISAGREE, Subject::Body(sweeps[ladder.body].body.number()), detail));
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

    /// Which node of the second edge is across from the node `k` of the first one, both in the order of their classes
    pub fn across(&self, pair: &Pair, k: usize) -> usize {
        let count = self.segments(pair.edges[0]) as i64;
        let [(_, one), (_, other)] = pair.edges.map(|edge| self.of(edge));
        let turn = one.back().then(pair.turn).then(other);
        let place = (turn.shift * count as f64).round() as i64 + if turn.is_back { -(k as i64) } else { k as i64 };
        if place >= 0 && place <= count { place as usize } else { place.rem_euclid(count) as usize }
    }

    /// The parts of the way up a band where rows are, for a band that has no upright edge
    pub fn rows(&self, sweep: usize, rim: usize, step: usize) -> Vec<f64> {
        let (first, turn) = self.classes.first(self.rows[sweep][rim][step]);
        let back = turn.back();
        let mut rows: Vec<f64> = self.parts[first].iter().map(|&part| back.of(part)).collect();
        rows.sort_by(f64::total_cmp);
        rows
    }
}
