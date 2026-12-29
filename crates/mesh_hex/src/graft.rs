//! Outlines within a side of a sweep, as where a boss stands on it: the net of the side is fitted to them. `docs/algorithms/graft.md` describes it.

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::vector::{Vector, add, between, distance, dot, length, scale, sub};
use geom_api::{Body, Edge, Face, Geometry};
use mesh_surface::{Net, Outline, Side};
use size_field::Sizes;
use skin::{Middles, Skin, Spot};

use crate::arc::Arc;
use crate::counts::{Counts, Wish};
use crate::faces::{Cell, Faces};
use crate::layers::{Brick, Filled};
use crate::relax::open_face;
use crate::spread::{Spread, sides_of};
use crate::sweep::{Band, Pair, Sweep};
use crate::turn::{Missing, turned};
use crate::view::View;
use crate::wrap::{BENT, cells, side, sides};

/// The rows and columns of a side don't get close enough to an outline within it to be fitted to it.
pub const OUTLINE_WITHOUT_ROOM: Reason = Reason("outline-without-room");

/// How far a side may turn at an outline, in degrees
const SMOOTH: f64 = 1.0;
/// How far what is within an outline may be off the surface of the side, in lengths of the outline
const OFF: f64 = 1e-4;
/// The least number of segments of an outline without corners
const LEAST: usize = 8;
/// By how much of their size cells grow with each step away from an outline
const GROW: f64 = 0.3;
/// How many cells the way from an outline to the end of its side has at least
const MARGIN: f64 = 1.0;
/// How wide the ring within an outline is, in cells of the block in it
const RING: f64 = 1.0;
/// How many blocks of each shape are compared for all turns: those whose middles are the nearest
const NEAREST: usize = 4;
/// An outline may be smaller than the block for it by this factor.
const SMALLER: f64 = 0.5;
/// How much a difference in size counts beside one in shape
const BY_SIZE: f64 = 0.25;
/// Rows and columns get closer by this factor when a block doesn't fit, and an outline gets this many times as many segments when all blocks have cells that are turned over. How often
/// that is done
const CLOSER: f64 = 1.25;
const MORE: f64 = 1.5;
pub const TRIES: usize = 8;
/// How many blocks are tried until all cells are worth at least so much
const BLOCKS: usize = 6;
const WORTH: f64 = 0.3;
/// How thick the part of a block is that stays below a cap, in layers of the cap
const LEFT: f64 = 1.5;
/// Cells that were good without the outline may be worth this part of that with it.
const KEPT: f64 = 0.9;
/// An outline as close to an edge of its side, or to another one, as this part of a segment is a strain of 1.
const NEAR: f64 = 0.01;
/// Nodes that an outline is closer to than this part of a segment have to be across from its own.
const ACROSS: f64 = 0.5;
/// The angle of a corner that is a strain of 1, in degrees, and from which angle on an outline has a corner
const SHARP: f64 = 40.0;
const INNER: f64 = 30.0;
/// The strain at an inner corner of an outline, for the root of its length over its width there
const DENT: f64 = 0.27;
/// How many places of an outline are looked at
const PLACES: usize = 64;

/// An outline within a side
#[derive(Clone, Debug)]
pub struct Graft {
    /// The face that goes on around it
    pub host: Id<Face>,
    /// Which loop of that face it is
    pub ring: usize,
    /// Faces between it and further outlines within it, from the outside in, each with its pairs of edges from one loop to the other
    pub rings: Vec<(Id<Face>, Vec<Pair>)>,
    /// The face within the last outline
    pub inside: Id<Face>,
}

impl Graft {
    /// All faces within it
    pub fn faces(&self) -> impl Iterator<Item = Id<Face>> + '_ {
        self.rings.iter().map(|ring| ring.0).chain([self.inside])
    }
}

/// The outlines on the faces of a body: loops where a face goes straight on into one other face. That one has no other loop, or goes on in the same way within a second one.
/// Also the vertices that two outlines lack which are within each other.
pub fn find(view: &View) -> (Vec<Graft>, Vec<Missing>) {
    let topology = view.geometry.topology();
    let (mut found, mut lacking) = (Vec::new(), Vec::new());
    for host in view.faces().filter(|&face| topology.faces[face].loops.len() > 1) {
        for ring in 0..topology.faces[host].loops.len() {
            let Some((between, inside)) = chain(view, host, ring) else { continue };
            // Four cells may meet at a corner of an outline here: two on each side of it.
            let pairs = |&(face, outer): &(Id<Face>, usize)| {
                let [low, high] = [outer, 1 - outer].map(|k| topology.faces[face].loops[k].edges.iter().map(|step| (step.edge, step.is_forward)).collect::<Side>());
                turned(view.geometry, face, &low, &high, 360.0, &|edge| view.strand(edge)).map(|pairs| (face, pairs))
            };
            match between.iter().map(pairs).collect::<Result<Vec<(Id<Face>, Vec<Pair>)>, Vec<Missing>>>() {
                Ok(rings) => found.push(Graft { host, ring, rings, inside }),
                Err(missing) => lacking.extend(missing),
            }
        }
    }
    (found, lacking)
}

/// What is within a loop of a face, if that is an outline: rings one within the other, each with the number of its outer loop, and the last face within them. Seen from a ring, the
/// side around it goes on in the same way, but not up to a last face.
fn chain(view: &View, host: Id<Face>, ring: usize) -> Option<(Vec<(Id<Face>, usize)>, Id<Face>)> {
    let topology = view.geometry.topology();
    let mut between = Vec::new();
    let mut at = (host, ring);
    loop {
        // Rings around a torus lead back to the first one.
        let inside = beyond(view, host, at).filter(|&face| face != host)?;
        let own = &topology.faces[inside];
        if own.loops.len() == 1 {
            return Some((between, inside));
        }
        let first = topology.faces[at.0].loops[at.1].edges[0].edge;
        let outer = own.loops.iter().position(|own| own.edges.iter().any(|step| step.edge == first)).filter(|_| own.loops.len() == 2)?;
        between.push((inside, outer));
        at = (inside, 1 - outer);
    }
}

/// The one face that a face goes straight on into at one of its loops, if that is on the surface of `host`
fn beyond(view: &View, host: Id<Face>, (face, ring): (Id<Face>, usize)) -> Option<Id<Face>> {
    let steps = view.ring(face, ring);
    let inside = view.across(steps.first()?.edge, face)?;
    let own = &view.geometry.topology().faces[inside];
    let goes_on = |edge: Id<Edge>| view.across(edge, face) == Some(inside) && view.beside(edge).is_some_and(|beside| beside.angles.turn() <= SMOOTH);
    // All of one loop, and nothing else
    let has_all = own.loops.iter().any(|ring| ring.edges.len() == steps.len() && ring.edges.iter().all(|step| steps.iter().any(|other| other.edge == step.edge)));
    (own.points.is_empty() && has_all && steps.iter().all(|step| goes_on(step.edge)) && is_on(view.geometry, host, (face, ring), inside)).then_some(inside)
}

/// Points along a loop, evenly on each of its edges
fn places(geometry: &dyn Geometry, face: Id<Face>, ring: usize) -> Vec<Vector> {
    let steps = &geometry.topology().faces[face].loops[ring].edges;
    let each = PLACES.div_ceil(steps.len());
    steps.iter().flat_map(|step| {
        let arc = Arc::new(geometry, step.edge);
        (0..each).map(move |k| arc.point(if step.is_forward { k as f64 } else { (each - k) as f64 } / each as f64)).collect::<Vec<Vector>>()
    }).collect()
}

/// Whether what is within a loop of a face is on the surface of `host`
fn is_on(geometry: &dyn Geometry, host: Id<Face>, (face, ring): (Id<Face>, usize), inside: Id<Face>) -> bool {
    let points = places(geometry, face, ring);
    let half = points.len() / 2;
    let long: f64 = distances(&points).iter().sum();
    (0..half).flat_map(|k| [0.25, 0.5, 0.75].map(|part| between(points[k], points[k + half], part))).all(|point| {
        let within = geometry.project_to_face(inside, point).point;
        geometry.project_to_face(host, within).distance <= OFF * long
    })
}

/// How close an outline comes to the edges of its side and to the others there
fn gap(geometry: &dyn Geometry, sweep: &Sweep, places: &[Vec<Vector>], number: usize) -> f64 {
    let graft = &sweep.grafts[number];
    let band = sweep.bands().find(|band| band.face == graft.host).expect("the outline is within a side");
    let sides: Vec<&Side> = match &band.outline {
        Outline::Corners(sides) => sides.iter().collect(),
        Outline::Rings(rings) => rings.iter().collect(),
    };
    let others: Vec<Vector> = sweep.grafts.iter().zip(places).filter(|own| own.0.host == graft.host && own.0.ring != graft.ring).flat_map(|own| own.1).copied().collect();
    places[number].iter().flat_map(|&point| {
        let to_edges = sides.iter().copied().flatten().map(move |step| geometry.project_to_edge(step.0, point).distance);
        to_edges.chain(others.iter().map(move |&other| distance(point, other)))
    }).fold(f64::INFINITY, f64::min)
}

/// How badly elements will be shaped because of outlines: up to 1 is good enough
pub fn strain(view: &View, sweep: &Sweep, size: f64) -> f64 {
    let geometry = view.geometry;
    let points: Vec<Vec<Vector>> = sweep.grafts.iter().map(|graft| places(geometry, graft.host, graft.ring)).collect();
    let mut strain = 0.0f64;
    for (k, graft) in sweep.grafts.iter().enumerate() {
        let around = distances(&points[k]).iter().sum::<f64>();
        // About how long its segments are
        let long = size.min(around / LEAST as f64);
        strain = strain.max(NEAR * long / gap(geometry, sweep, &points, k));

        // As seen from outside, the loop has the side on its left, and what is within on its right.
        let steps = view.ring(graft.host, graft.ring);
        let ends = |edge: Id<Edge>| geometry.edge_range(edge);
        for (angle, step) in view.corners(graft.host, graft.ring).iter().zip(&steps) {
            let Some(within) = angle.map(|angle| 360.0 - angle) else { continue };
            if within < 180.0 - INNER {
                strain = strain.max(SHARP / within);
            } else if within > 180.0 + INNER {
                let at = geometry.on_edge(step.edge, if step.is_forward { ends(step.edge).low } else { ends(step.edge).high }).point;
                strain = strain.max(DENT * (around / wide(&points[k], at)).sqrt());
            }
        }
    }
    strain
}

fn distances(points: &[Vector]) -> Vec<f64> {
    (0..points.len()).map(|k| distance(points[k], points[(k + 1) % points.len()])).collect()
}

/// How far a point of an outline is from other parts of it, which are at least twice as far away along it
fn wide(points: &[Vector], from: Vector) -> f64 {
    let steps = distances(points);
    let around: f64 = steps.iter().sum();
    let start = (0..points.len()).min_by(|&a, &b| distance(points[a], from).total_cmp(&distance(points[b], from))).expect("an outline has points");
    let mut along = 0.0;
    let mut least = around;
    for k in 1..points.len() {
        along += steps[(start + k - 1) % points.len()];
        let far = distance(points[(start + k) % points.len()], from);
        if along.min(around - along) > 2.0 * far.max(steps[start]) {
            least = least.min(far);
        }
    }
    least
}

/// All outlines of some sweeps, each once, with the number of the first sweep that has it and the side it is in
pub fn all(sweeps: &[Sweep]) -> Vec<(usize, &Band, &Graft)> {
    let mut known: BTreeSet<(Id<Face>, usize)> = BTreeSet::new();
    let mut all = Vec::new();
    for (number, sweep) in sweeps.iter().enumerate() {
        for graft in &sweep.grafts {
            let band = sweep.bands().find(|band| band.face == graft.host).expect("the outline is within a side");
            if known.insert((graft.host, graft.ring)) {
                all.push((number, band, graft));
            }
        }
    }
    all
}

/// The sides of what is within an outline, if that is a net by itself
pub fn corners(geometry: &dyn Geometry, inside: Id<Face>) -> Option<[Side; 4]> {
    match mesh_surface::outline(geometry, inside)? {
        Outline::Corners(sides) => Some(sides),
        Outline::Rings(_) => None,
    }
}

/// How many segments a loop has
fn around(geometry: &dyn Geometry, counts: &Counts, face: Id<Face>, ring: usize) -> usize {
    geometry.topology().faces[face].loops[ring].edges.iter().map(|step| counts.segments(step.edge)).sum()
}

/// Where the rings of nodes are on a face between two outlines, from 0 at the outer one to 1 at the inner one. Another sweep may have it as one of its sides, which then sets their number.
fn rows(geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], counts: &Counts, (face, pairs): (Id<Face>, &[Pair])) -> Vec<f64> {
    let on_band = |face: Id<Face>| sweeps.iter().enumerate().find_map(|(number, sweep)| sweep.bands().find(|band| band.face == face).map(|band| (band, counts.rows(number, face))));
    if let Some((band, mut parts)) = on_band(face) {
        let is_from_inside = matches!(&band.outline, Outline::Rings([low, _]) if low.iter().all(|step| pairs.iter().all(|pair| pair.edges[0] != step.0)));
        if is_from_inside {
            parts.reverse();
            parts.iter_mut().for_each(|part| *part = 1.0 - *part);
        }
        return parts;
    }
    // All faces across from it have as many.
    let all = across(sweeps, face);
    let count = all.iter().find_map(|&face| on_band(face)).map(|own| own.1.len() - 1).unwrap_or_else(|| {
        let face = all.first().copied().unwrap_or(face);
        let (mut points, mut long) = (Vec::new(), 0.0);
        for ring in 0..geometry.topology().faces[face].loops.len() {
            let own = places(geometry, face, ring);
            long += distances(&own).iter().sum::<f64>();
            points.extend(own.into_iter().step_by(PLACES / 8));
        }
        let size = points.iter().map(|&point| sizes.on_face(face, &geometry.on_face(face, geometry.project_to_face(face, point).uv))).sum::<f64>() / points.len() as f64;
        ((2.0 * geometry.area(face).value / long / size).round() as usize).max(1)
    });
    (0..=count).map(|row| row as f64 / count as f64).collect()
}

/// How many cells each face within an outline has, and how many elements the caps under it have
pub fn numbers(geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], counts: &Counts, graft: &Graft) -> (Vec<(Id<Face>, usize)>, usize) {
    let long = |side: &Side| side.iter().map(|step| counts.segments(step.0)).sum::<usize>();
    let around = around(geometry, counts, graft.host, graft.ring);
    let mut cells: Vec<(Id<Face>, usize)> = graft.rings.iter().map(|own| (own.0, around * (rows(geometry, sizes, sweeps, counts, (own.0, &own.1)).len() - 1))).collect();
    let (within, ring) = match corners(geometry, graft.inside) {
        Some([a, b, ..]) => (long(&a) * long(&b), 0),
        None => ((around / 4) * (around / 2 - around / 4), around),
    };
    let layers = (cells.iter().map(|own| own.1).sum::<usize>() + ring) / around;
    cells.push((graft.inside, within + ring));
    (cells, layers * (within + around))
}

/// What an outline needs so that its block has room and good cells
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Need {
    /// By how much closer the rows and columns are than its size asks for
    pub closer: f64,
    /// The least number of its segments
    pub least: usize,
}

impl Need {
    pub const FIRST: Need = Need { closer: 1.0, least: LEAST };
}

/// Moves nodes on edges and other outlines that an outline is close to, so that they are across from its own. Between them there are cells much wider than high, which would lean a lot otherwise.
pub fn align(geometry: &dyn Geometry, sweeps: &[Sweep], counts: &mut Counts) {
    let all = all(sweeps);
    let steps = |graft: &Graft| -> Side { geometry.topology().faces[graft.host].loops[graft.ring].edges.iter().map(|step| (step.edge, step.is_forward)).collect() };
    let mut pinned: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (k, (_, band, graft)) in all.iter().enumerate() {
        let sides: Vec<&Side> = match &band.outline {
            Outline::Corners(sides) => sides.iter().collect(),
            Outline::Rings(rings) => rings.iter().collect(),
        };
        let others = all[k + 1..].iter().filter(|own| own.2.host == graft.host).flat_map(|own| steps(own.2));
        let edges: Vec<Id<Edge>> = sides.into_iter().flatten().copied().chain(others).map(|step| step.0).collect();
        let points: Vec<Vector> = counts.along(geometry, &steps(graft), true).into_iter().map(|(edge, k)| Arc::new(geometry, edge).point(counts.places(edge)[k].rem_euclid(1.0))).collect();
        let long = distances(&points);
        let mut wanted: Vec<(f64, Id<Edge>, f64)> = Vec::new();
        for &edge in &edges {
            for (k, &point) in points.iter().enumerate() {
                let on = geometry.project_to_edge(edge, point);
                let own = 0.5 * (long[k] + long[(k + points.len() - 1) % points.len()]);
                if on.distance < ACROSS * own {
                    wanted.push((on.distance / own, edge, Arc::new(geometry, edge).part(on.t)));
                }
            }
        }
        // The closest ones come first.
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, edge, part) in wanted {
            counts.pin(edge, part, &mut pinned);
        }
    }
}

/// What outlines ask of the net around them: segments along edges, and rows of sides that no edge leads up
#[derive(Default)]
pub struct Closer {
    pub edges: Vec<(Id<Edge>, Wish)>,
    pub rows: Vec<(usize, Id<Face>, Wish)>,
}

/// Edges one after the other, with where each starts
struct Chain<'a> {
    arcs: Vec<(Arc<'a>, bool, f64)>,
    long: f64,
    is_closed: bool,
}

impl<'a> Chain<'a> {
    fn new(geometry: &'a dyn Geometry, side: &Side, is_closed: bool) -> Chain<'a> {
        let mut long = 0.0;
        let arcs = side.iter().map(|&(edge, is_forward)| {
            let arc = Arc::new(geometry, edge);
            let start = long;
            long += arc.length();
            (arc, is_forward, start)
        }).collect();
        Chain { arcs, long, is_closed }
    }

    /// The length up to the place that is the nearest to a point
    fn up_to(&self, geometry: &dyn Geometry, side: &Side, point: Vector) -> f64 {
        let near = |k: usize| {
            let on = geometry.project_to_edge(side[k].0, point);
            let (arc, is_forward, start) = &self.arcs[k];
            let part = arc.part(on.t);
            (on.distance, start + arc.length() * if *is_forward { part } else { 1.0 - part })
        };
        (0..side.len()).map(near).min_by(|a, b| a.0.total_cmp(&b.0)).expect("a side has an edge").1
    }

    /// Between which lengths some points are. On a closed chain the first one may be below 0.
    fn reach(&self, geometry: &dyn Geometry, side: &Side, points: &[Vector]) -> [f64; 2] {
        let middle = self.up_to(geometry, side, mean(points));
        let off = |&point: &Vector| {
            let off = self.up_to(geometry, side, point) - middle;
            if self.is_closed { off - self.long * (off / self.long).round() } else { off }
        };
        let [low, high] = points.iter().map(off).fold([0.0f64, 0.0f64], |[low, high], off| [low.min(off), high.max(off)]);
        [middle + low, middle + high]
    }
}

fn mean(points: &[Vector]) -> Vector {
    scale(points.iter().fold([0.0; 3], |sum, &point| add(sum, point)), 1.0 / points.len() as f64)
}

/// How many cells fit up to each part of a piece of a chain, from `start` on, if they are of some size between two places and grow away from there
fn wish(start: f64, long: f64, is_forward: bool, chain: (f64, bool), [low, high]: [f64; 2], size: f64) -> Wish {
    const PIECES: usize = 256;
    let (whole, is_closed) = chain;
    let rate = |at: f64| {
        let off = |at: f64| if at < low { [low - at, low] } else if at > high { [at - high, whole - high] } else { [0.0, f64::INFINITY] };
        let [far, gap] = if is_closed { [at - whole, at, at + whole].map(off).into_iter().fold([f64::INFINITY; 2], |best, own| if own[0] < best[0] { own } else { best }) } else { off(at) };
        // No end is in the way along a closed chain, but the outline itself is.
        let gap = if is_closed { whole - (high - low) } else { gap };
        let near = 1.0 / (size + GROW * (far - size).max(0.0));
        if gap < MARGIN * size { near.max(MARGIN / gap.max(1e-3 * size)) } else { near }
    };
    let mut wish = vec![(0.0, 0.0)];
    for piece in 0..PIECES {
        let part = (piece as f64 + 0.5) / PIECES as f64;
        let at = start + long * if is_forward { part } else { 1.0 - part };
        wish.push(((piece + 1) as f64 / PIECES as f64, wish[piece].1 + rate(at) * long / PIECES as f64));
    }
    wish
}

/// How close the rows and columns around each outline have to be for the segments that it has
pub fn closer(geometry: &dyn Geometry, sweeps: &[Sweep], counts: &Counts, needs: &[Need]) -> Closer {
    let mut asked = Closer::default();
    for (&(number, band, graft), need) in all(sweeps).iter().zip(needs) {
        let points = places(geometry, graft.host, graft.ring);
        let around = around(geometry, counts, graft.host, graft.ring);
        // The sides along rows and those along columns, and whether they are closed
        let (along, up, is_closed): ([&Side; 2], Option<[&Side; 2]>, bool) = match &band.outline {
            Outline::Corners([low, right, high, left]) => ([low, high], Some([right, left]), false),
            Outline::Rings([low, high]) => ([low, high], None, true),
        };
        let chains = |sides: [&Side; 2], is_closed: bool| sides.map(|side| {
            let chain = Chain::new(geometry, side, is_closed);
            let reach = chain.reach(geometry, side, &points);
            (chain, reach)
        });
        let wide = |reach: &[f64; 2]| reach[1] - reach[0];
        let along = chains(along, is_closed);
        let up = up.map(|up| chains(up, false));
        // Without an edge upwards, the part of the way up is known by how far both rings are.
        let rows = up.is_none().then(|| {
            let far = |chain: &Chain, point: Vector| chain.arcs.iter().map(|(arc, ..)| geometry.project_to_edge(arc.edge(), point).distance).fold(f64::INFINITY, f64::min);
            let parts = points.iter().map(|&point| {
                let [low, high] = [0, 1].map(|k| far(&along[k].0, point));
                low / (low + high)
            });
            let long = 2.0 * geometry.area(graft.host).value / (along[0].0.long + along[1].0.long);
            let [low, high] = parts.fold([1.0f64, 0.0f64], |[low, high], part| [low.min(part), high.max(part)]);
            (long, [low * long, high * long])
        });
        let a = (wide(&along[0].1) + wide(&along[1].1)) / 2.0;
        let b = match (&up, &rows) {
            (Some(up), _) => (wide(&up[0].1) + wide(&up[1].1)) / 2.0,
            (_, Some(rows)) => wide(&rows.1),
            _ => a,
        };
        let half = around / 2;
        let [k, m] = match corners(geometry, graft.inside) {
            Some([one, other, ..]) => {
                let long = |side: &Side| side.iter().map(|step| counts.segments(step.0)).sum::<usize>().max(1);
                // Whether the first side runs along the rows
                let ends: Vec<Vector> = one.iter().flat_map(|step| [0.0, 1.0].map(|part| Arc::new(geometry, step.0).point(part))).collect();
                let inner = places(geometry, graft.inside, 0);
                let [own, whole] = [&ends, &inner].map(|points| wide(&along[0].0.reach(geometry, side_of(&band.outline, 0), points)));
                if 2.0 * own > whole { [long(&one), long(&other)] } else { [long(&other), long(&one)] }
            }
            None => {
                let k = ((half as f64 * a / (a + b)).round() as usize).clamp(1, half.max(2) - 1);
                [k, half.max(2) - k]
            }
        };
        // A square with as much area as a circle is smaller than the square around it.
        let area: f64 = graft.faces().map(|face| geometry.area(face).value).sum();
        let shrink = (area / (a * b)).sqrt().min(1.0) / need.closer;
        for (chains, count) in std::iter::once((&along, k)).chain(up.iter().map(|up| (up, m))) {
            for (chain, reach) in chains {
                for (arc, is_forward, start) in &chain.arcs {
                    let size = shrink * wide(reach) / count as f64;
                    asked.edges.push((arc.edge(), wish(*start, arc.length(), *is_forward, (chain.long, chain.is_closed), *reach, size)));
                }
            }
        }
        if let Some((long, reach)) = rows {
            asked.rows.push((number, graft.host, wish(0.0, long, true, (long, false), reach, shrink * wide(&reach) / m as f64)));
        }
    }
    asked
}

/// What the number of segments of each edge of an outline has to be a multiple of. If it is round, the corners of the block are best halfway between the directions of rows and columns, so the
/// whole needs a multiple of 8.
pub fn multiple(geometry: &dyn Geometry, inside: Id<Face>) -> usize {
    let edges = geometry.topology().faces[inside].loops[0].edges.len();
    if mesh_surface::disc(geometry, inside).is_some() { (1..=8).find(|multiple| multiple * edges % 8 == 0).unwrap_or(8).next_power_of_two() } else { 2 }
}

fn side_of(outline: &Outline, k: usize) -> &Side {
    match outline {
        Outline::Corners(sides) => &sides[k],
        Outline::Rings(rings) => &rings[k],
    }
}

/// The nodes of an outline, counterclockwise as seen with the normal of the side towards the eye
struct Print<'a> {
    /// Its number among all outlines
    number: usize,
    graft: &'a Graft,
    ring: Vec<u32>,
    points: Vec<Vector>,
    /// The nodes of each outline within it, across from its own
    inner: Vec<Vec<u32>>,
    /// Which of them have to be at the corners of the block, in their order
    corners: Option<[usize; 4]>,
    /// Whether the cells of the block stay as they are within the outline
    is_net: bool,
}

impl Print<'_> {
    fn at(&self, place: usize) -> u32 {
        self.ring[place % self.ring.len()]
    }

    /// The nodes of the last outline
    fn last(&self) -> &[u32] {
        self.inner.last().unwrap_or(&self.ring)
    }
}

/// A part of a net: its first column and row, how many it has of both, and which node of the outline its first corner gets
#[derive(Clone, Copy, Debug)]
struct Block {
    first: [usize; 2],
    cells: [usize; 2],
    turn: usize,
}

impl Block {
    /// The points around it, counterclockwise from the first corner on
    fn around(&self, width: usize) -> Vec<usize> {
        let ([i, j], [k, m]) = (self.first, self.cells);
        let steps = (0..k).map(|a| [a, 0]).chain((0..m).map(|b| [k, b])).chain((0..k).map(|a| [k - a, m])).chain((0..m).map(|b| [0, m - b]));
        steps.map(|[a, b]| (j + b) * width + (i + a) % width).collect()
    }

    /// All its points with their column and row in it
    fn points(&self, width: usize) -> impl Iterator<Item = (usize, [usize; 2])> {
        let ([i, j], [k, m]) = (self.first, self.cells);
        (0..=m).flat_map(move |b| (0..=k).map(move |a| ((j + b) * width + (i + a) % width, [a, b])))
    }
}

/// How far some points are from their middle: the root of the mean square
fn radius(points: &[Vector], middle: Vector) -> f64 {
    (points.iter().map(|&point| distance(point, middle).powi(2)).sum::<f64>() / points.len() as f64).sqrt()
}

/// The blocks whose boundaries are the most like an outline, the best first, one cell away from the ends of the net and from what is taken. There is none if there is no room for one, or if they are far apart.
fn choose(net: &Net, is_taken: &[bool], print: &Print) -> Vec<Block> {
    let (width, height, count) = (net.width(), net.height(), print.ring.len());
    let middle = mean(&print.points);
    let long = radius(&print.points, middle);
    let shapes: Vec<([usize; 2], Vec<usize>)> = match print.corners {
        Some(corners) => (0..4).filter_map(|first| {
            let step = |k: usize| (corners[(first + k + 1) % 4] + count - corners[(first + k) % 4]) % count;
            (step(0) == step(2) && step(1) == step(3)).then(|| ([step(0), step(1)], vec![corners[first]]))
        }).collect(),
        None => (1..count / 2).map(|k| ([k, count / 2 - k], (0..count).collect())).collect(),
    };
    let mut found: Vec<(f64, Block)> = Vec::new();
    for (cells @ [k, m], turns) in shapes {
        if k + 2 >= width || m + 2 >= height {
            continue;
        }
        let columns = if net.is_ring() { 0..width } else { 1..width - 1 - k };
        let mut near: Vec<(f64, Block)> = Vec::new();
        for first in columns.flat_map(|i| (1..height - 1 - m).map(move |j| [i, j])) {
            let block = Block { first, cells, turn: 0 };
            let point = |a: usize, b: usize| net.point((first[1] + b) * width + (first[0] + a) % width);
            let own = mean(&[point(k / 2, m / 2), point(k.div_ceil(2), m.div_ceil(2))]);
            near.push((distance(own, middle), block));
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let is_free = |block: &Block| block.points(width).all(|(point, _)| !is_taken[point]);
        for (_, block) in near.into_iter().filter(|own| is_free(&own.1)).take(NEAREST) {
            let around: Vec<Vector> = block.around(width).into_iter().map(|point| net.point(point)).collect();
            let own = mean(&around);
            let larger = long / radius(&around, own);
            if larger < SMALLER || distance(own, middle) > long {
                continue;
            }
            let costs = turns.iter().map(|&turn| {
                let off = (0..count).map(|q| {
                    let [from, to] = [sub(around[q], own), sub(print.points[(q + turn) % count], middle)];
                    distance(scale(from, larger), to).powi(2)
                }).sum::<f64>() / count as f64;
                ((off + distance(own, middle).powi(2)) / long.powi(2) + BY_SIZE * larger.ln().powi(2), turn)
            });
            // A little more doesn't count, so that rounding doesn't choose.
            found.extend(costs.reduce(|best, own| if own.0 < best.0 * (1.0 - 1e-9) { own } else { best }).map(|(cost, turn)| (cost, Block { turn, ..block })));
        }
    }
    found.sort_by(|a, b| if (a.0 - b.0).abs() <= 1e-9 * a.0 { std::cmp::Ordering::Equal } else { a.0.total_cmp(&b.0) });
    found.into_iter().map(|own| own.1).take(BLOCKS).collect()
}

/// The elements behind a block whose boundary went to an outline
pub struct Cap {
    pub host: Id<Face>,
    /// The cells of the block, with the nodes of the outline around them
    pub cells: Vec<Cell>,
    /// For each of these nodes, those on the way into the outline. The block has the last one instead.
    pub under: BTreeMap<u32, Vec<u32>>,
}


/// Where a block is within an outline, by the part of the way from its left to its right side and up. The outline is between its corners (Coons).
fn within(points: &[Vector], block: &Block, [u, v]: [f64; 2]) -> Vector {
    let ([k, m], count) = (block.cells, points.len());
    let at = |along: f64| {
        let along = along.rem_euclid(count as f64);
        let first = (along.floor() as usize).min(count - 1);
        between(points[(block.turn + first) % count], points[(block.turn + first + 1) % count], along - first as f64)
    };
    let (wide, high) = (k as f64, m as f64);
    let [low, right, above, left] = [at(u * wide), at(wide + v * high), at(wide + high + (1.0 - u) * wide), at(2.0 * wide + high + (1.0 - v) * high)];
    let ends = [at(0.0), at(wide), at(wide + high), at(2.0 * wide + high)];
    let corners = between(between(ends[0], ends[1], u), between(ends[3], ends[2], u), v);
    sub(add(between(low, above, v), between(left, right, u)), corners)
}

impl Faces {
    /// Lays the nets of all sides with outlines, and the cells within these. If that can't be done, it gives false, and `needs` says what each outline needs for the next try.
    pub fn add_grafts(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, sweeps: &[Sweep], by_edge: &[Vec<[u32; 2]>], needs: &mut [Need]) -> Result<bool, Fault> {
        let all = all(sweeps);
        let mut hosts: BTreeMap<Id<Face>, Vec<usize>> = BTreeMap::new();
        all.iter().enumerate().for_each(|(number, own)| hosts.entry(own.2.host).or_default().push(number));
        // The corners of blocks that others have to follow
        let mut given: BTreeMap<Id<Face>, [u32; 4]> = BTreeMap::new();
        let mut is_done = true;
        for (&host, grafts) in &hosts {
            let (first, band, _) = all[grafts[0]];
            let net = self.net_of(geometry, (first, &sweeps[first]), band)?;
            let mut prints: Vec<Print> = grafts.iter().map(|&number| self.print(geometry, number, all[number].2, &given)).collect::<Result<_, Fault>>()?;
            let rows: BTreeMap<Id<Face>, Vec<f64>> =
                prints.iter().flat_map(|print| &print.graft.rings).map(|(face, pairs)| (*face, rows(geometry, sizes, sweeps, &self.counts, (*face, pairs)))).collect();
            // The largest one chooses first.
            prints.sort_by_key(|print| (std::cmp::Reverse(print.ring.len()), print.number));
            let before = (self.skin.clone(), self.caps.len());
            // What the worst cell was worth in the best try, and which one that was
            let mut best: Option<(f64, usize)> = None;
            let mut lay = |faces: &mut Faces, pick: usize| -> Result<Option<(f64, Vec<Block>)>, Fault> {
                let mut is_taken = vec![false; net.width() * net.height()];
                let mut blocks = Vec::new();
                for print in &prints {
                    let found = choose(&net, &is_taken, print);
                    let Some(block) = found.get(pick.min(found.len().max(1) - 1)).copied() else {
                        needs[print.number].closer *= CLOSER;
                        return Ok(None);
                    };
                    block.points(net.width()).for_each(|(point, _)| is_taken[point] = true);
                    blocks.push(block);
                }
                faces.skin.clone_from(&before.0);
                faces.caps.truncate(before.1);
                Ok(Some((faces.fit(geometry, host, &net, &prints, &blocks, by_edge, &rows)?, blocks)))
            };
            let mut last = None;
            for pick in 0..BLOCKS {
                last = lay(self, pick)?;
                let Some((worth, _)) = &last else { break };
                if best.is_none_or(|best| *worth > best.0) {
                    best = Some((*worth, pick));
                }
                if *worth >= WORTH {
                    break;
                }
            }
            let Some((worth, pick)) = best else {
                is_done = false;
                continue;
            };
            if worth <= 0.0 {
                grafts.iter().for_each(|&number| needs[number].least = (needs[number].least as f64 * MORE).ceil() as usize);
                is_done = false;
                continue;
            }
            if last.as_ref().is_none_or(|last| last.0 < worth) {
                last = lay(self, pick)?;
            }
            for (print, block) in prints.iter().zip(last.iter().flat_map(|last| &last.1)).filter(|own| !own.0.is_net) {
                let [k, m] = block.cells;
                let last = print.last();
                self.pass_on(sweeps, print.graft.inside, [0, k, k + m, 2 * k + m].map(|step| last[(block.turn + step) % last.len()]), &mut given);
            }
        }
        Ok(is_done)
    }

    fn print<'a>(&self, geometry: &dyn Geometry, number: usize, graft: &'a Graft, given: &BTreeMap<Id<Face>, [u32; 4]>) -> Result<Print<'a>, Fault> {
        // The loop has the side on its left, so the other way round it has what is within there.
        let steps: Side = geometry.topology().faces[graft.host].loops[graft.ring].edges.iter().rev().map(|step| (step.edge, !step.is_forward)).collect();
        let mut along = self.counts.along(geometry, &steps, true);
        let ring: Vec<u32> = along.iter().map(|&at| self.node(at)).collect();
        let mut inner: Vec<Vec<u32>> = Vec::new();
        for (_, pairs) in &graft.rings {
            along = along.into_iter().map(|(edge, k)| {
                let pair = pairs.iter().find(|pair| pair.edges[0] == edge).expect("both loops are paired");
                (pair.edges[1], self.counts.across(pair, k))
            }).collect();
            inner.push(along.iter().map(|&at| self.node(at)).collect());
        }
        let sides = corners(geometry, graft.inside);
        let is_net = sides.is_some();
        let nodes = match sides {
            Some(sides) => Some(sides.map(|side| self.node(self.counts.along(geometry, &side, false)[0]))),
            None => given.get(&graft.inside).copied(),
        };
        let last = inner.last().unwrap_or(&ring);
        let mut corners = None;
        if let Some(nodes) = nodes {
            let mut own = [0; 4];
            for (own, node) in own.iter_mut().zip(nodes) {
                let missing = || Fault::new(INTERNAL, Subject::Face(graft.inside.number()), String::from("a corner of an outline isn't one of its nodes"));
                *own = last.iter().position(|&own| own == node).ok_or_else(missing)?;
            }
            own.sort_unstable();
            corners = Some(own);
        }
        let points = ring.iter().map(|&node| self.skin.position(node)).collect();
        Ok(Print { number, graft, ring, points, inner, corners, is_net })
    }

    /// Tells the faces across from one within an outline, over all bodies between them, which nodes are at the corners of its block.
    fn pass_on(&self, sweeps: &[Sweep], from: Id<Face>, corners: [u32; 4], given: &mut BTreeMap<Id<Face>, [u32; 4]>) {
        given.insert(from, corners);
        let mut queue = vec![from];
        while let Some(face) = queue.pop() {
            for sweep in sweeps {
                let beyond = sweep.caps.iter().find_map(|&[a, b]| if a == face { Some((true, b)) } else if b == face { Some((false, a)) } else { None });
                let Some((is_source, to)) = beyond.filter(|own| !given.contains_key(&own.1)) else { continue };
                let mut across: BTreeMap<u32, u32> = BTreeMap::new();
                for pair in sweep.pairs.iter().map(|pair| if is_source { *pair } else { pair.back() }) {
                    let [own, other] = pair.edges.map(|edge| &self.strung[edge.index()]);
                    across.extend(own.iter().enumerate().map(|(k, &node)| (node, other[self.counts.across(&pair, k)])));
                }
                if let [Some(a), Some(b), Some(c), Some(d)] = given[&face].map(|node| across.get(&node).copied()) {
                    given.insert(to, [a, b, c, d]);
                    queue.push(to);
                }
            }
        }
    }

    /// Moves the points of a net so that the boundary of each block is at its outline, and lays the cells there. Says what the worst of them is worth.
    fn fit(&mut self, geometry: &dyn Geometry, host: Id<Face>, net: &Net, prints: &[Print], blocks: &[Block], by_edge: &[Vec<[u32; 2]>], rows: &BTreeMap<Id<Face>, Vec<f64>>) -> Result<f64, Fault> {
        let width = net.width();
        let count = width * net.height();
        let grid = net.cells();
        let mut nodes: Vec<Option<u32>> = (0..count).map(|point| net.node(point)).collect();
        let mut moved: Vec<Option<Vector>> = nodes.iter().map(|node| node.map(|_| [0.0; 3])).collect();
        // Which block each point is in, and whether it is at its boundary
        let mut block_of: Vec<Option<(usize, bool)>> = vec![None; count];
        for (number, (print, block)) in prints.iter().zip(blocks).enumerate() {
            block.points(width).for_each(|(point, _)| block_of[point] = Some((number, false)));
            for (k, point) in block.around(width).into_iter().enumerate() {
                let node = print.at(k + block.turn);
                block_of[point] = Some((number, true));
                nodes[point] = Some(node);
                moved[point] = Some(sub(self.skin.position(node), net.point(point)));
            }
        }
        let block_of_cell = |cell: &[usize; 4]| {
            let [first, rest @ ..] = cell.map(|point| block_of[point].map(|own| own.0));
            first.filter(|_| rest.iter().all(|&own| own == first))
        };
        let outer: Vec<[usize; 4]> = grid.iter().copied().filter(|cell| block_of_cell(cell).is_none()).collect();

        // What each cell was worth before anything moved
        let mut plain = Skin::new(self.skin.frame.clone());
        for point in 0..count {
            plain.add_node(net.point(point), Spot::Face(host, net.uv(point)))?;
        }
        let by_point: Vec<Cell> = outer.iter().map(|cell| cell.iter().map(|&point| point as u32).collect()).collect();
        let point_of: BTreeMap<u32, u32> = (0..count).filter_map(|point| net.node(point).map(|node| (node, point as u32))).collect();
        let on_points: Vec<Vec<[u32; 2]>> = by_edge.iter().map(|segments| {
            segments.iter().filter_map(|ends| Some([*point_of.get(&ends[0])?, *point_of.get(&ends[1])?])).collect()
        }).collect();
        let worths = mesh_surface::worths(geometry, &plain, host, &by_point, &on_points);
        let goals: Vec<f64> = worths.into_iter().map(|worth| if worth > 1e-6 { KEPT * worth } else { worth - 1e-6 }).collect();

        // The points outside of the blocks go along with those that are moved.
        let own: Vec<usize> = (0..count).filter(|&point| block_of[point].is_none_or(|own| own.1)).collect();
        let place = |point: usize| own.binary_search(&point).expect("it is outside of the blocks");
        let at: Vec<Vector> = own.iter().map(|&point| net.point(point)).collect();
        let sides = sides_of(&at, outer.iter().map(|cell| cell.iter().map(|&point| place(point)).collect()));
        let is_known: Vec<bool> = own.iter().map(|&point| moved[point].is_some()).collect();
        let mut off: Vec<[f64; 3]> = own.iter().map(|&point| moved[point].unwrap_or([0.0; 3])).collect();
        let most = off.iter().map(|&off| length(off)).fold(0.0, f64::max);
        Spread::new(at.clone(), &is_known, &sides).over(&mut off, 1e-9 * most);
        for (k, &point) in own.iter().enumerate() {
            if nodes[point].is_none() {
                nodes[point] = Some(self.skin.add_on_face(geometry, host, add(at[k], off[k]))?);
            }
        }
        let numbered = |cells: &[[usize; 4]], nodes: &[Option<u32>]| -> Vec<Cell> {
            cells.iter().map(|cell| cell.iter().map(|&point| nodes[point].expect("all points of the cells have nodes")).collect()).collect()
        };
        let cells = numbered(&outer, &nodes);
        // Sides should be as long as they were.
        let mut long: BTreeMap<[u32; 2], f64> = BTreeMap::new();
        for (cell, own) in cells.iter().zip(&outer) {
            for k in 0..4 {
                long.insert(side(cell[k], cell[(k + 1) % 4]), distance(net.point(own[k]), net.point(own[(k + 1) % 4])));
            }
        }
        let mut worst = self.even_cells(geometry, host, &cells, by_edge, Some(&goals), &|a, b| long[&side(a, b)])?;
        self.cells[host.index()] = cells;

        for (number, (print, block)) in prints.iter().zip(blocks).enumerate() {
            let (worth, under) = self.fit_inside(geometry, print, block, by_edge, (width, &mut nodes), rows)?;
            worst = worst.min(worth);
            if !under.is_empty() {
                let own: Vec<[usize; 4]> = grid.iter().copied().filter(|cell| block_of_cell(cell) == Some(number)).collect();
                self.caps.push(Cap { host, cells: numbered(&own, &nodes), under });
            }
        }
        self.nets.insert(host, numbered(&grid, &nodes));
        Ok(worst)
    }

    /// Lays the cells within an outline, and gives the points within the block their nodes. Says what the worst cell is worth, and which nodes are on the way in from each of the outline.
    fn fit_inside(
        &mut self, geometry: &dyn Geometry, print: &Print, block: &Block, by_edge: &[Vec<[u32; 2]>], (width, nodes): (usize, &mut [Option<u32>]), rows: &BTreeMap<Id<Face>, Vec<f64>>,
    ) -> Result<(f64, BTreeMap<u32, Vec<u32>>), Fault> {
        let count = print.ring.len();
        let normal = |face: Id<Face>| geometry.on_face(face, geometry.project_to_face(face, mean(&print.points)).uv).normal;
        let up = normal(print.graft.host);
        let mut worst = 1.0f64;
        // The nodes around the block, from the outline in
        let mut rings: Vec<Vec<u32>> = vec![print.ring.clone()];
        for ((face, _), inner) in print.graft.rings.iter().zip(&print.inner) {
            let is_same = dot(up, normal(*face)) > 0.0;
            // The first ring has to have the face on its left, as seen with its own normal.
            let in_turn = |ring: &[u32]| if is_same { ring.to_vec() } else { ring.iter().rev().copied().collect::<Vec<u32>>() };
            let net = mesh_surface::net_between_rings(geometry, &self.skin, *face, [&in_turn(&rings[rings.len() - 1]), &in_turn(inner)], &rows[face]);
            let first = rings.len() - 1;
            for row in 1..rows[face].len() - 1 {
                let own: Vec<u32> = (0..count).map(|k| self.skin.add_on_face(geometry, *face, net.point(row * count + k))).collect::<Result<_, Fault>>()?;
                rings.push(in_turn(&own));
            }
            rings.push(inner.clone());
            let cells = between_rings(&rings[first..], is_same);
            let long = (geometry.area(*face).value / cells.len() as f64).sqrt();
            worst = worst.min(self.even_cells(geometry, *face, &cells, by_edge, None, &|_, _| long)?);
            self.cells[face.index()] = cells;
        }

        let [k, m] = block.cells;
        let (inside, last) = (print.graft.inside, print.last());
        let points: Vec<Vector> = last.iter().map(|&node| self.skin.position(node)).collect();
        let margin = if print.is_net { 0.0 } else { RING };
        // The nodes of the block, row by row, and their places in it
        let mut own: Vec<u32> = Vec::with_capacity((k + 1) * (m + 1));
        let small = Block { first: [0, 0], ..*block };
        let mut edge: BTreeMap<usize, usize> = small.around(k + 1).into_iter().enumerate().map(|(step, point)| (point, step)).collect();
        for (number, (point, [a, b])) in block.points(width).enumerate() {
            let at_edge = edge.get(&number).copied();
            own.push(match at_edge.filter(|_| print.is_net) {
                Some(step) => last[(block.turn + step) % count],
                None => {
                    let part = [(a, k), (b, m)].map(|(at, count)| (margin + at as f64) / (2.0 * margin + count as f64));
                    self.skin.add_on_face(geometry, inside, within(&points, block, part))?
                }
            });
            if at_edge.is_none() {
                nodes[point] = own.last().copied();
            }
        }
        let is_same = dot(up, normal(inside)) > 0.0;
        let at = |a: usize, b: usize| own[b * (k + 1) + a];
        let mut cells: Vec<Cell> = (0..m).flat_map(|b| (0..k).map(move |a| [[a, b], [a + 1, b], [a + 1, b + 1], [a, b + 1]])).map(|cell| cell.map(|[a, b]| at(a, b)).to_vec()).collect();
        if !is_same {
            cells.iter_mut().for_each(|cell| cell.reverse());
        }
        if !print.is_net {
            let mut core = vec![0; count];
            while let Some((point, step)) = edge.pop_first() {
                core[(block.turn + step) % count] = own[point];
            }
            rings.push(core);
            cells.extend(between_rings(&rings[rings.len() - 2..], is_same));
        }
        let long = (geometry.area(inside).value / cells.len() as f64).sqrt();
        worst = worst.min(self.even_cells(geometry, inside, &cells, by_edge, None, &|_, _| long)?);
        self.cells[inside.index()] = cells;
        let under = if rings.len() == 1 { BTreeMap::new() } else { (0..count).map(|k| (rings[0][k], rings[1..].iter().map(|ring| ring[k]).collect())).collect() };
        Ok((worst, under))
    }
}

/// The cells between rings of nodes, each within the one before it and counterclockwise as seen with the normal towards the eye, or clockwise if it isn't the same
fn between_rings(rings: &[Vec<u32>], is_same: bool) -> Vec<Cell> {
    rings.windows(2).flat_map(|pair| {
        let count = pair[0].len();
        (0..count).map(move |k| {
            let next = (k + 1) % count;
            let mut cell = vec![pair[0][k], pair[0][next], pair[1][next], pair[1][k]];
            if !is_same {
                cell.reverse();
            }
            cell
        })
    }).collect()
}

/// A face and all those across from it, over all bodies between them
fn across(sweeps: &[Sweep], from: Id<Face>) -> BTreeSet<Id<Face>> {
    let mut all = BTreeSet::from([from]);
    let mut queue = vec![from];
    while let Some(face) = queue.pop() {
        for &[a, b] in sweeps.iter().flat_map(|sweep| &sweep.caps) {
            for (own, other) in [(a, b), (b, a)] {
                if own == face && all.insert(other) {
                    queue.push(other);
                }
            }
        }
    }
    all
}

impl Faces {
    /// Evens out the cells of a face, and says what the worst one is worth then. If that isn't enough, they are laid anew as a whole, with sides about as long as `long` says.
    fn even_cells(
        &mut self, geometry: &dyn Geometry, face: Id<Face>, cells: &[Cell], by_edge: &[Vec<[u32; 2]>], goals: Option<&[f64]>, long: &dyn Fn(u32, u32) -> f64,
    ) -> Result<f64, Fault> {
        // One that reaches its goal may be bad for another reason, as at a corner of the side where its edges go on smoothly.
        let worst = |skin: &Skin| {
            let worths = mesh_surface::worths(geometry, skin, face, cells, by_edge);
            worths.into_iter().enumerate().filter(|&(cell, worth)| goals.is_none_or(|goals| worth < goals[cell])).map(|own| own.1).fold(1.0, f64::min)
        };
        let start = self.skin.clone();
        mesh_surface::even(geometry, &mut self.skin, face, cells, by_edge, goals)?;
        let first = worst(&self.skin);
        if first >= WORTH {
            return Ok(first);
        }
        let evened = std::mem::replace(&mut self.skin, start);
        open_face(geometry, &mut self.skin, face, cells, long)?;
        mesh_surface::even(geometry, &mut self.skin, face, cells, by_edge, goals)?;
        let other = worst(&self.skin);
        if other <= first {
            self.skin = evened;
        }
        Ok(first.max(other))
    }
}

fn key(cell: &[u32]) -> Vec<u32> {
    let mut key = cell.to_vec();
    key.sort_unstable();
    key
}

/// What is known of the blocks on the surface of a body
struct Open {
    cells: BTreeSet<Vec<u32>>,
    /// The sides between two cells of a block
    sides: BTreeSet<[u32; 2]>,
    /// The nodes on the way into the outline for each one on it
    given: BTreeMap<u32, Vec<u32>>,
}

impl Open {
    /// The nodes of an element that are on a block that it is behind. Where the cells of the source are irregular, only one side of an element may be there.
    fn front(&self, brick: &Brick) -> BTreeSet<u32> {
        let cells = cells(brick).into_iter().filter(|cell| self.cells.contains(&key(cell))).flatten();
        cells.chain(sides(brick).filter(|side| self.sides.contains(side)).flatten()).collect()
    }
}

/// Puts the caps of a body between the blocks within outlines and the elements around them.
pub fn cap(skin: &mut Skin, filled: &mut Filled, sweep: &Sweep, caps: &[Cap], truth: Option<&Middles>) -> Result<(), Fault> {
    let own: Vec<&Cap> = caps.iter().filter(|cap| sweep.grafts.iter().any(|graft| graft.host == cap.host)).collect();
    let mut open = Open { cells: BTreeSet::new(), sides: BTreeSet::new(), given: BTreeMap::new() };
    let mut once: BTreeSet<[u32; 2]> = BTreeSet::new();
    for cap in own {
        for cell in &cap.cells {
            open.cells.insert(key(cell));
            open.sides.extend((0..cell.len()).map(|k| side(cell[k], cell[(k + 1) % cell.len()])).filter(|&side| !once.insert(side)));
        }
        open.given.extend(cap.under.iter().map(|(&node, way)| (node, way.clone())));
    }
    let mut blocks: Vec<usize> = (0..filled.bricks.len()).filter(|&number| filled.bricks[number].body == sweep.body && !open.front(&filled.bricks[number]).is_empty()).collect();
    // Those that hang together get one cap.
    while let Some(first) = blocks.first().copied() {
        let mut part = vec![first];
        let mut next = 0;
        while next < part.len() {
            let faces: BTreeSet<Vec<u32>> = cells(&filled.bricks[part[next]]).iter().map(|cell| key(cell)).collect();
            next += 1;
            for &number in &blocks {
                if !part.contains(&number) && cells(&filled.bricks[number]).iter().any(|cell| faces.contains(&key(cell))) {
                    part.push(number);
                }
            }
        }
        blocks.retain(|number| !part.contains(number));
        cap_one(skin, filled, sweep.body, &part, &open, truth)?;
    }
    Ok(())
}

fn cap_one(skin: &mut Skin, filled: &mut Filled, body: Id<Body>, part: &[usize], open: &Open, truth: Option<&Middles>) -> Result<(), Fault> {
    let mut around: BTreeMap<Vec<u32>, Option<Cell>> = BTreeMap::new();
    // For each node behind the block, those in front of it: next to it, or else in the same element
    let mut before: BTreeMap<u32, [BTreeSet<u32>; 2]> = BTreeMap::new();
    for brick in part.iter().map(|&number| &filled.bricks[number]) {
        for cell in cells(brick) {
            around.entry(key(&cell)).and_modify(|known| *known = None).or_insert(Some(cell));
        }
        let front = open.front(brick);
        for &node in brick.low.iter().chain(&brick.high).filter(|node| !front.contains(node)) {
            let own = before.entry(node).or_default();
            own[1].extend(front.iter().copied());
            own[0].extend(sides(brick).filter(|side| side.contains(&node)).flatten().filter(|other| front.contains(other)));
        }
    }
    let around: Vec<Cell> = around.into_iter().filter(|(key, _)| !open.cells.contains(key)).filter_map(|own| own.1).collect();
    // How many layers the cap has
    let ways = || part.iter().flat_map(|&number| open.front(&filled.bricks[number])).filter_map(|node| open.given.get(&node)).map(Vec::len);
    let layers = ways().max().unwrap_or(1);
    if ways().any(|own| own != layers) {
        let node = part.iter().flat_map(|&number| open.front(&filled.bricks[number])).next().unwrap_or(0);
        let detail = String::from("the elements under outlines on both sides of a wall touch and need different numbers of layers. With three elements or more through the wall they don't");
        return Err(Fault::new(OUTLINE_WITHOUT_ROOM, Subject::Node(node), detail).at(skin.position(node)));
    }
    let mut under: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &node in around.iter().flatten().collect::<BTreeSet<&u32>>() {
        let own = match open.given.get(&node) {
            Some(own) => own.clone(),
            None => {
                let missing = || Fault::new(INTERNAL, Subject::Node(node), String::from("it is behind an outline, but nothing is in front of it"));
                let [near, all] = before.get(&node).ok_or_else(missing)?;
                let fronts = if near.is_empty() { all } else { near };
                (0..layers).map(|layer| {
                    // As far off as the block's node in front is moved, and then a part of the way to that
                    let places: Vec<Vector> = fronts.iter().map(|front| {
                        let [old, new] = [*front, open.given.get(front).map_or(*front, |way| way[layer])].map(|node| skin.position(node));
                        between(add(skin.position(node), sub(new, old)), new, (layer + 1) as f64 / (layers as f64 + LEFT))
                    }).collect();
                    skin.add_node(mean(&places), Spot::Inside)
                }).collect::<Result<_, Fault>>()?
            }
        };
        under.insert(node, own);
    }
    // The node of each layer in place of another one, where the first layer is the outside
    let below = |node: u32, layer: usize| if layer == 0 { node } else { under.get(&node).map_or(node, |way| way[layer - 1]) };
    if let Some(truth) = truth {
        let straight = |a: u32, b: u32| between(skin.position(a), skin.position(b), 0.5);
        for [a, b] in part.iter().flat_map(|&number| sides(&filled.bricks[number])).collect::<BTreeSet<[u32; 2]>>() {
            let bend = truth.find(a, b).or_else(|| filled.inside.get(&[a, b]).copied()).map_or([0.0; 3], |middle| sub(middle, straight(a, b)));
            for layer in 1..=layers {
                let own = side(below(a, layer), below(b, layer));
                if own != [a, b] {
                    let kept = 1.0 - (1.0 - BENT) * layer as f64 / layers as f64;
                    filled.inside.insert(own, add(straight(own[0], own[1]), scale(bend, kept)));
                }
            }
        }
        for &node in under.keys() {
            for layer in 1..=layers {
                let [one, other] = [layer - 1, layer].map(|layer| below(node, layer));
                filled.inside.insert(side(one, other), straight(one, other));
            }
        }
    }
    for &number in part {
        let brick = &mut filled.bricks[number];
        brick.low.iter_mut().chain(&mut brick.high).for_each(|node| *node = below(*node, layers));
    }
    for cell in around {
        filled.bricks.extend((1..=layers).map(|layer| {
            let [low, high] = [layer - 1, layer].map(|layer| cell.iter().map(|&node| below(node, layer)).collect());
            Brick { low, high, body }
        }));
    }
    Ok(())
}
