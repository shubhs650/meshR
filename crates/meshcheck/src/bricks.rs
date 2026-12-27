//! Meshes of hexahedra, wedges, pyramids and tetrahedra together, whose parts may be tied. `docs/algorithms/hex-check.md` says what is established and why.

use std::ops::Range;

use exact::{LIMIT, Point, orient, six_volumes};

use crate::apart::{Bezier, Measure, Search};
use crate::around::Around;
use crate::at_once::in_parts;
use crate::curved::{self, Middles};
use crate::faces::{self, FACES, Owner};
use crate::file::{Brick, File, NONE, Outline};
use crate::lines;
use crate::measures::{self, Compared};
use crate::proved;
use crate::quality::{self, Extreme, FLAT, Quality, add_flat, cross, dot, length, sub};
use crate::refusal::Refusals;
use crate::ties::Ties;
use crate::tree::{Bounds, Tree};
use crate::whole::{Form, HEX_EDGES, Sign, WEDGE_EDGES, pyramid};

type Steps = [i64; 3];

/// Faces as places among the corners. They turn counterclockwise seen from outside.
const HEX_FACES: [&[usize]; 6] = [&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]];
const WEDGE_FACES: [&[usize]; 5] = [&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]];

const PYRAMID_FACES: [&[usize]; 5] = [&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]];

const PYRAMID_EDGES: [[usize; 2]; 8] = [[0, 1], [1, 2], [2, 3], [3, 0], [0, 4], [1, 4], [2, 4], [3, 4]];

pub(crate) fn faces_of(brick: &Brick) -> &'static [&'static [usize]] {
    match brick.corners().len() {
        5 => &PYRAMID_FACES,
        6 => &WEDGE_FACES,
        _ => &HEX_FACES,
    }
}

pub(crate) fn edges_of(brick: &Brick) -> &'static [[usize; 2]] {
    match brick.corners().len() {
        5 => &PYRAMID_EDGES,
        6 => &WEDGE_EDGES,
        _ => &HEX_EDGES,
    }
}

fn steps(file: &File, node: u32) -> Steps {
    let node = file.nodes[node as usize];
    [node.x(), node.y(), node.z()]
}

/// Middle nodes have to be within this, so that the control points of cut facets fit.
const FARTHEST: i64 = 1 << 38;

/// What a valid mesh holds
pub(crate) struct Judged {
    pub pieces: usize,
    pub quality: Quality,
    pub measures: Vec<Compared>,
    /// The numbers of tetrahedra, pyramids, wedges and hexahedra, and their volumes
    pub shapes: [(usize, f64); 4],
    /// The node on a tie that is furthest from the other side, and how far
    pub furthest: Option<(u32, f64)>,
}

pub(crate) fn judge(file: &File) -> Result<Judged, Refusals> {
    let (volumes, evenness) = check_elements(file)?;
    faces::check_nodes(file)?;
    check_faces(file)?;
    lines::check_lines(file)?;
    let (pieces, piece_of) = faces::boundary_pieces(file)?;
    proved::check_agreement_of_all(file)?;
    let (areas, furthest) = if file.is_second_order() {
        let middles = curved::check_middles(file)?;
        check_surface(file, &pieces, &piece_of, 6, Some(&middles), &|outline| cubic(file, &middles, outline))?
    } else {
        check_surface(file, &pieces, &piece_of, 2, None, &|outline| square(file, outline))?
    };
    let (quality, shapes) = figures(file, &volumes, evenness)?;
    let cube = file.step * file.step * file.step;
    let bodies = file.bodies();
    let mut sums = vec![0.0; bodies.len()];
    for (number, volume) in volumes.iter().enumerate() {
        sums[bodies.binary_search(&file.body(number)).expect("every region's body is listed")] += volume * cube;
    }
    let of_faces = file.outlines.iter().zip(areas).map(|(outline, area)| (file.facets[outline.facet as usize].face, area));
    let measures = measures::settle(file, measures::with_faces(file, &sums, of_faces))?;
    Ok(Judged { pieces: pieces.len(), quality, measures, shapes, furthest })
}

/// What the elements are like, and the numbers and volumes of each shape
fn figures(file: &File, volumes: &[f64], evenness: Extreme) -> Result<(Quality, [(usize, f64); 4]), Refusals> {
    let mut quality = measure(file)?;
    quality.evenness = Some(evenness);
    let cube = file.step * file.step * file.step;
    let mut shapes = [(0, 0.0); 4];
    for (number, volume) in volumes.iter().enumerate() {
        let kind = number.checked_sub(file.tets.len()).map_or(0, |brick| match file.bricks[brick].corners().len() {
            5 => 1,
            6 => 2,
            _ => 3,
        });
        shapes[kind].0 += 1;
        shapes[kind].1 += volume * cube;
    }
    Ok((quality, shapes))
}

/// The same with nothing but each element checked
pub(crate) fn of_elements(file: &File) -> Result<(Quality, [(usize, f64); 4]), Refusals> {
    let (volumes, evenness) = check_elements(file)?;
    figures(file, &volumes, evenness)
}

/// The volumes of the tetrahedra, and the least evenness if they are curved
fn check_tets(file: &File) -> Result<(Vec<f64>, Extreme), Refusals> {
    let none = Extreme { value: f64::INFINITY, element: 0 };
    faces::check_elements(file)?;
    if file.is_second_order() {
        let curved = curved::check_elements(file)?;
        return Ok((curved.volumes.iter().map(|&volume| volume as f64 / 720.0).collect(), curved.evenness));
    }
    let volume = |tet: &[u32; 4]| {
        let [a, b, c, d] = tet.map(|node| file.nodes[node as usize]);
        six_volumes(a, b, c, d) as f64 / 6.0
    };
    Ok((file.tets.iter().map(volume).collect(), if file.tets.is_empty() { none } else { Extreme { value: 1.0, element: 0 } }))
}

/// Each element has different corners, and a positive determinant everywhere. Comes back with the volumes in cubic steps and the least
/// determinant as a part of an element's mean one.
fn check_elements(file: &File) -> Result<(Vec<f64>, Extreme), Refusals> {
    let mut found = Refusals::new();
    let forms = [true, false].map(|is_hex| Form::new(is_hex, file.is_second_order()));
    let (mut volumes, mut evenness) = check_tets(file)?;
    volumes.reserve(file.bricks.len());
    for (part, least, more) in in_parts(file.bricks.len(), &|places| check_part(file, &forms, places)) {
        found.append(more);
        volumes.extend(part);
        evenness = evenness.least(least);
    }
    found.finish()?;
    Ok((volumes, evenness))
}

fn check_part(file: &File, [hex, wedge]: &[Form; 2], places: Range<usize>) -> (Vec<f64>, Extreme, Refusals) {
    let mut found = Refusals::new();
    let is_second_order = file.is_second_order();
    let (mut volumes, mut evenness) = (Vec::with_capacity(places.len()), Extreme { value: f64::INFINITY, element: 0 });
    for place in places {
        let (number, brick) = (file.tets.len() + place, &file.bricks[place]);
        let corners = brick.corners();
        let place = || Some(file.middle(corners));
        if (1..corners.len()).any(|k| corners[..k].contains(&corners[k])) {
            found.add("repeated-node", Some(file.place(corners[0])), || format!("element {} has nodes {:?}", number, corners));
            continue;
        }
        if is_second_order && brick.nodes().iter().any(|&node| steps(file, node).iter().any(|at| at.abs() > FARTHEST)) {
            found.add("curve-off-grid", place(), || format!("element {} is too far out for the arithmetic of curved faces", number));
            continue;
        }
        let first = steps(file, corners[0]);
        let nodes: Vec<[f64; 3]> = brick.nodes().iter().map(|&node| {
            let at = steps(file, node);
            [0, 1, 2].map(|k| (at[k] - first[k]) as f64)
        }).collect();
        let (sign, volume) = match corners.len() {
            5 => pyramid(&nodes),
            6 => wedge.sign(&wedge.points(&nodes)),
            _ => hex.sign(&hex.points(&nodes)),
        };
        volumes.push(volume);
        match sign {
            Sign::Positive { least, mean, is_cut } => {
                if least / mean < evenness.value {
                    evenness = Extreme { value: least / mean, element: number as u32 };
                }
                if !is_second_order && !is_cut && !proved::is_whole(file, corners) {
                    // Files of our own have at least as much room around the model.
                    let is_long = |k: usize| nodes.iter().any(|from| nodes.iter().any(|to| to[k] - from[k] > LIMIT as f64));
                    if (0..3).any(is_long) {
                        let detail = || format!("element {} is longer than half of the grid, which is too long for the arithmetic of its proof", number);
                        found.add("element-not-shown-valid", place(), detail);
                    } else {
                        let detail = || format!("element {} is positive everywhere, but the proof of that doesn't go through: a bug in meshcheck", number);
                        found.add("internal-disagreement", place(), detail);
                    }
                }
            }
            Sign::AtCorner(corner) => {
                let node = corners[corner];
                found.add("inverted-element", Some(file.place(node)), || format!("element {} is flat or turned over at node {}", number, node));
            }
            Sign::Inside => found.add("inverted-element", place(), || format!("element {} is flat or turned over inside, and not at its corners", number)),
            Sign::Unknown => {
                let detail = || format!("element {} may be flat or turned over somewhere inside: the bound of its determinant isn't positive", number);
                found.add("element-not-shown-valid", place(), detail);
            }
        }
    }
    (volumes, evenness, found)
}

/// A face as an element or a facet has it
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Use {
    /// In increasing order, with `NONE` last for a triangle
    nodes: [u32; 4],
    /// The node across from the least one, or `NONE`
    across: u32,
    /// Even if its own order, or that of the face that points out of it, goes from the least node to the lesser of its neighbours
    owner: Owner,
}

impl Use {
    fn new(corners: &[u32], number: u32) -> Use {
        let count = corners.len();
        let least = (0..count).min_by_key(|&k| corners[k]).unwrap_or(0);
        let at = |k: usize| corners[(least + k) % count];
        let mut nodes = [NONE; 4];
        nodes[..count].copy_from_slice(corners);
        nodes.sort_unstable();
        Use { nodes, across: if count == 4 { at(2) } else { NONE }, owner: Owner { number, is_even: at(1) < at(count - 1) } }
    }

    fn corners(&self) -> &[u32] {
        if self.nodes[3] == NONE { &self.nodes[..3] } else { &self.nodes }
    }
}

/// Faces match each other and the facets.
fn check_faces(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let count = file.region.len() as u32;
    let mut uses: Vec<Use> = Vec::with_capacity(4 * file.tets.len() + 6 * file.bricks.len() + file.outlines.len());
    for (number, tet) in file.tets.iter().enumerate() {
        uses.extend(FACES.iter().map(|face| Use::new(&face.map(|k| tet[k]), number as u32)));
    }
    for (number, brick) in (file.tets.len()..).zip(&file.bricks) {
        for face in faces_of(brick) {
            let mut corners = [NONE; 4];
            for (corner, &k) in corners.iter_mut().zip(*face) {
                *corner = brick.corners()[k];
            }
            uses.push(Use::new(&corners[..face.len()], number as u32));
        }
    }
    uses.extend(file.outlines.iter().enumerate().map(|(number, outline)| Use::new(outline.corners(), count + number as u32)));
    uses.sort_unstable();

    let mut owners = Vec::new();
    let mut rest = &uses[..];
    while let Some(first) = rest.first() {
        let (all, others) = rest.split_at(rest.iter().take_while(|entry| entry.nodes == first.nodes).count());
        rest = others;
        let place = Some(file.middle(first.corners()));
        if let Some(other) = all.iter().find(|entry| entry.across != first.across) {
            let who = |entry: &Use| {
                let number = entry.owner.number;
                if number < count { format!("element {}", number) } else { format!("facet {}", number - count) }
            };
            found.add("faces-disagree", place, || format!("{} and {} have the nodes {:?} in different orders", who(first), who(other), first.corners()));
            continue;
        }
        owners.clear();
        owners.extend(all.iter().map(|entry| entry.owner));
        faces::check_face(file, first.corners(), &owners, &mut found);
    }
    found.finish()
}

impl<const N: usize> Half<N> {
    pub fn is_front(&self) -> bool {
        self.is_front
    }
}

/// How many places of a piece to try if none of its nodes will do
const PLACES: usize = 20;

/// The names of the corners of an outer triangle, its shape on the way from flat to curved, and its piece
pub(crate) struct Half<const N: usize> {
    pub nodes: [u32; 3],
    pub shape: Bezier<2, N>,
    pub face: u32,
    pub piece: u32,
    /// Whether the material is behind it
    is_front: bool,
}

/// The curved boundary closes around the material and around nothing else, but for parts that are tied, which may touch and overlap up to the
/// tie's tolerance. Comes back with the area of each facet as the file has it, in the units of the file, and the furthest node of a tie. `pieces` has one triangle of each piece and `piece_of` says to which each one belongs. The control points are `scale` times as large.
fn check_surface<const N: usize>(
    file: &File, pieces: &[u32], piece_of: &[u32], scale: i64, middles: Option<&Middles>, halves: &dyn Fn(&Outline) -> Vec<([u32; 3], Bezier<2, N>)>,
) -> Result<(Vec<f64>, Option<(u32, f64)>), Refusals> {
    let unit = file.step / scale as f64;
    let by = Measure::new();
    let mut areas = Vec::with_capacity(file.outlines.len());
    let mut all: Vec<Half<N>> = Vec::new();
    for outline in &file.outlines {
        let mut area = 0.0;
        for (k, (nodes, shape)) in halves(outline).into_iter().enumerate() {
            let number = outline.facet as usize + k;
            area += shape.area(&by);
            if file.facets[number].is_outside() {
                all.push(Half { nodes, shape, face: file.facets[number].face, piece: piece_of[number], is_front: file.facets[number].front.is_none() });
            }
        }
        areas.push(area * unit * unit);
    }
    let ties = Ties::of(file, &all, scale, middles)?;
    check_apart(file, &all, &ties)?;
    let around = Around::of(file, &all);
    check_cover(file, pieces, scale, &all, &around, &ties)?;
    // What a tie holds may touch, and a node that is further from the other side than the tie allows has to be outside of all that is beside it.
    let mut found = Refusals::new();
    for &(node, own) in &ties.far {
        if around.turns(file.nodes[node as usize], &|half| all[half].piece != own).is_none_or(|turns| turns != 0) {
            found.add("overlapping-elements", Some(file.place(node)), || format!("node {} is inside of the part that a tie joins its own to", node));
        }
    }
    found.finish()?;
    Ok((areas, ties.furthest))
}

/// The outer facets meet only in the nodes and edges that they share, and near a tie.
fn check_apart<const N: usize>(file: &File, all: &[Half<N>], ties: &Ties<N>) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let shapes: Vec<Bezier<1, N>> = all.iter().map(|half| Bezier { points: [*half.shape.last()] }).collect();
    let alone = in_parts(all.len(), &|numbers| {
        let (mut found, mut search) = (Refusals::new(), Search::<1, N>::new());
        for (half, shape) in all[numbers.clone()].iter().zip(&shapes[numbers]) {
            if !search.is_one_to_one(shape) {
                let detail = || format!("the facet at the nodes {:?} may cross itself", half.nodes);
                found.add_facets("facets-not-shown-apart", Some(file.middle(&half.nodes)), &[half.nodes], detail);
            }
        }
        found
    });
    let boxes: Vec<Bounds> = shapes.iter().map(|shape| Bounds::of_steps(shape.points.iter().flatten())).collect();
    let tree = Tree::new(&boxes);
    let in_pairs = in_parts(all.len(), &|places| {
        let (mut found, mut search) = (Refusals::new(), Search::<1, N>::new());
        tree.pairs_from(places, |one, other| {
            let (one, other) = (one as usize, other as usize);
            let (a, b) = (all[one].nodes, all[other].nodes);
            // Ties first, since two facets that lie on each other take the search the longest
            let near = [&shapes[one], &shapes[other]];
            if !ties.excuse(&mut search, [&all[one], &all[other]], near) && !search.are_apart(near, [a, b]) {
                let detail = || format!("the facets at the nodes {:?} and {:?} may meet where they share nothing", a, b);
                found.add_facets("facets-not-shown-apart", Some(file.middle(&a)), &[a, b], detail);
            }
        });
        found
    });
    alone.into_iter().chain(in_pairs).for_each(|part| found.append(part));
    found.finish()
}

/// In front of each piece of the boundary, there is nothing.
fn check_cover<const N: usize>(
    file: &File, pieces: &[u32], scale: i64, all: &[Half<N>], around: &Around, ties: &Ties<N>,
) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let (mut search, mut search_own): (Search<2, N>, Search<2, N>) = (Search::new(), Search::new());
    for &piece in pieces {
        let place = Some(file.middle(&file.facets[piece as usize].nodes));
        let (own, others): (Vec<&Half<N>>, Vec<&Half<N>>) = all.iter().partition(|half| half.piece == piece);
        let mut is_other = vec![false; file.nodes.len()];
        others.iter().flat_map(|half| half.nodes).for_each(|node| is_other[node as usize] = true);
        // Then the others turn as often around it as flat ones do.
        let mut is_passed = |at: Steps| others.iter().any(|half| !search.misses(at, &half.shape));
        let of_others = |half: usize| all[half].piece != piece;
        let is_free = |node: &u32| !is_other[*node as usize] && !ties.has(*node);
        let nodes = || own.iter().flat_map(|half| half.nodes);
        let first = nodes().find(is_free).or_else(|| nodes().find(|&node| ties.is_empty() && !is_other[node as usize]));
        let mut turns = first.filter(|&node| !is_passed(steps(file, node).map(|at| at * scale))).and_then(|node| around.turns(file.nodes[node as usize], &of_others));
        if turns.is_none() && !ties.is_empty() {
            // All its nodes are on ties, so a place between them has to do, or one behind the facets if all of those are on ties too.
            let middles = own.iter().filter(|half| !ties.is_on(half)).map(|half| half.shape.at([1.0 / 3.0; 3])[0]).take(PLACES);
            turns = middles.map(|at| at.map(|x| (x / scale as f64).round() as i64)).find_map(|at| {
                let start = Point::new(at[0], at[1], at[2])?;
                if is_passed(at.map(|x| x * scale)) { None } else { around.turns(start, &of_others) }
            }).or_else(|| {
                let behind = places_behind(&own, scale, 2.0 * ties.loosest * scale as f64 / file.step);
                behind.into_iter().find_map(|start| {
                    let at = [start.x(), start.y(), start.z()].map(|x| x * scale);
                    let is_in_material = own.iter().all(|half| search_own.misses(at, &half.shape))
                        && around.turns(start, &|half| !of_others(half)) == Some(if is_outer(&own)? { 1 } else { 0 });
                    if is_in_material && !is_passed(at) { around.turns(start, &of_others) } else { None }
                })
            });
        }
        let turns = turns.filter(|_| is_closed(&own)).and_then(|turns| Some((turns, is_outer(&own)?)));
        match turns {
            // Material is inside of a piece, or outside of it if it is a cavity.
            Some((0, true)) | Some((1, false)) => {}
            Some((count, is_outer)) => found.add("overlapping-elements", place, || {
                let what = if is_outer { "surface" } else { "cavity" };
                format!("the {} at the nodes {:?} is inside of {} others, counted as the material turns", what, file.facets[piece as usize].nodes, count)
            }),
            None => found.add("cover-not-shown", place, || {
                format!("nothing shows whether the piece of the boundary at the nodes {:?} is inside of another one", file.facets[piece as usize].nodes)
            }),
        }
    }
    found.finish()
}

/// Places in the material behind some facets that are more than `clear` away from all of them, in units of control points. What is tied to the facets doesn't
/// reach that far.
fn places_behind<const N: usize>(own: &[&Half<N>], scale: i64, clear: f64) -> Vec<Point> {
    let boxes: Vec<Bounds> = own.iter().map(|half| Bounds::of_steps(half.shape.last().iter())).collect();
    let tree = Tree::new(&boxes);
    let mut places = Vec::new();
    for half in own.iter().step_by(own.len().div_ceil(PLACES)) {
        let [at, u, v] = half.shape.at([1.0 / 3.0; 3]);
        let normal = cross(u, v);
        let size = length(normal);
        for by in [1.5 * clear, 0.2 * size.sqrt(), 0.5 * size.sqrt()] {
            let place = [0, 1, 2].map(|k| ((at[k] + if half.is_front { -by } else { by } * normal[k] / size) / scale as f64).round() as i64);
            let Some(start) = Point::new(place[0], place[1], place[2]) else { continue };
            let place = place.map(|x| x * scale);
            let reach = clear.ceil() as i64 + 1;
            let mut is_clear = by > clear;
            tree.touching(&Bounds { low: place.map(|x| x - reach), high: place.map(|x| x + reach) }, |near| {
                is_clear = is_clear && own[near as usize].shape.distance(place) > clear;
            });
            if is_clear {
                places.push(start);
            }
        }
    }
    places
}

/// Whether the triangles pass each edge as often forward as back
fn is_closed<const N: usize>(all: &[&Half<N>]) -> bool {
    let mut sides: Vec<([u32; 2], i32)> = Vec::with_capacity(3 * all.len());
    for half in all {
        for k in 0..3 {
            let (from, to) = (half.nodes[k], half.nodes[(k + 1) % 3]);
            sides.push(([from.min(to), from.max(to)], if (from < to) == half.is_front { 1 } else { -1 }));
        }
    }
    sides.sort_unstable();
    sides.chunk_by(|one, other| one.0 == other.0).all(|side| side.iter().map(|side| side.1).sum::<i32>() == 0)
}

/// Whether a closed surface has the space that it encloses behind it. None if that is too close to tell.
fn is_outer<const N: usize>(all: &[&Half<N>]) -> Option<bool> {
    let top = all[0].shape.last()[0];
    let by = Measure::new();
    let parts: Vec<f64> = all.iter().map(|half| half.shape.cone(&by, top) * if half.is_front { 1.0 } else { -1.0 }).collect();
    let (sum, size) = (parts.iter().sum::<f64>(), parts.iter().map(|part| part.abs()).sum::<f64>());
    if sum.abs() > 1e-9 * size { Some(sum > 0.0) } else { None }
}

fn total(parts: &[(i64, Steps)]) -> Steps {
    [0, 1, 2].map(|k| parts.iter().map(|(factor, at)| factor * at[k]).sum())
}

/// The halves of a facet of first order as curved triangles with twice their control points, and the names of their corners. Within a
/// facet with four corners, the diagonal is a parabola.
fn square(file: &File, outline: &Outline) -> Vec<([u32; 3], Bezier<2, 6>)> {
    let count = outline.corners().len() - 2;
    let halves = &file.facets[outline.facet as usize..outline.facet as usize + count];
    let sum = |nodes: [u32; 2]| total(&nodes.map(|node| (1, steps(file, node))));
    (0..count).map(|k| {
        let [a, b, c] = halves[k].nodes;
        let straight = [sum([a, a]), sum([b, b]), sum([c, c]), sum([a, b]), sum([b, c]), sum([c, a])];
        let mut bent = straight;
        if count == 2 {
            bent[5] = sum([b, halves[1 - k].nodes[1]]);
        }
        ([a, b, c], Bezier { points: [straight, bent] })
    }).collect()
}

/// The same for a facet of second order, with 6 times the control points
fn cubic(file: &File, middles: &Middles, outline: &Outline) -> Vec<([u32; 3], Bezier<2, 10>)> {
    let count = outline.corners().len() - 2;
    let halves = &file.facets[outline.facet as usize..outline.facet as usize + count];
    let middle = |a: u32, b: u32| steps(file, middles.of(a, b));
    (0..count).map(|k| {
        let nodes = halves[k].nodes;
        let [a, b, c] = nodes.map(|node| steps(file, node));
        let near = |p: Steps, q: Steps| total(&[(4, p), (2, q)]);
        let straight =
            [total(&[(6, a)]), total(&[(6, b)]), total(&[(6, c)]), near(a, b), near(b, a), near(b, c), near(c, b), near(c, a), near(a, c), total(&[(2, a), (2, b), (2, c)])];
        let (ab, bc) = (middle(nodes[0], nodes[1]), middle(nodes[1], nodes[2]));
        // Along a side the control points are thirds of a parabola's.
        let side = |m: Steps, far: Steps| total(&[(8, m), (-2, far)]);
        let (at_a, at_c, inner) = if count == 1 {
            let ca = middle(nodes[2], nodes[0]);
            (side(ca, c), side(ca, a), total(&[(4, ab), (4, bc), (4, ca), (-2, a), (-2, b), (-2, c)]))
        } else {
            let fourth = halves[1 - k].nodes[1];
            let d = steps(file, fourth);
            let (cd, da) = (middle(nodes[2], fourth), middle(fourth, nodes[0]));
            (
                total(&[(8, ab), (8, da), (-6, a), (-2, b), (-2, d)]),
                total(&[(8, bc), (8, cd), (-6, c), (-2, b), (-2, d)]),
                total(&[(4, ab), (4, bc), (4, cd), (4, da), (-3, a), (-1, b), (-3, c), (-3, d)]),
            )
        };
        let bent = [straight[0], straight[1], straight[2], side(ab, b), side(ab, a), side(bc, c), side(bc, b), at_c, at_a, inner];
        (nodes, Bezier { points: [straight, bent] })
    }).collect()
}

fn measure(file: &File) -> Result<Quality, Refusals> {
    let mut flat = Refusals::new();
    let mut quality = quality::measure(file)?;
    if file.tets.is_empty() {
        quality.radius_ratio = None;
    }
    if !file.bricks.is_empty() {
        quality.warp = Some(Extreme { value: 0.0, element: 0 });
    }
    for (element, brick) in (file.tets.len()..).zip(&file.bricks) {
        let element = element as u32;
        let corners: Vec<[f64; 3]> = brick.corners().iter().map(|&node| file.place(node)).collect();
        let least = |extreme: &mut Extreme, value: f64| if value < extreme.value { *extreme = Extreme { value, element } };
        let most = |extreme: &mut Extreme, value: f64| if value > extreme.value { *extreme = Extreme { value, element } };
        let edges = edges_of(brick);
        let lengths = edges.iter().map(|&[a, b]| length(sub(corners[a], corners[b])));
        let (short, long) = lengths.fold((f64::INFINITY, 0.0f64), |(short, long), edge| (short.min(edge), long.max(edge)));
        most(&mut quality.aspect, long / short);
        let mut height = f64::INFINITY;
        // The top of a pyramid has four edges, and the angles at them are met at the other corners.
        for k in 0..if corners.len() == 5 { 4 } else { corners.len() } {
            // The three edges at a corner
            let mut ways = edges.iter().filter(|edge| edge.contains(&k)).map(|&[a, b]| sub(corners[a + b - k], corners[k]));
            let ways = [0, 1, 2].map(|_| ways.next().expect("three edges meet at each corner"));
            let size = ways.iter().map(|&way| length(way)).product::<f64>();
            let regular = match corners.len() {
                5 => 0.5f64.sqrt(),
                6 => 0.75f64.sqrt(),
                _ => 1.0,
            };
            let volume = dot(cross(ways[0], ways[1]), ways[2]).abs();
            least(&mut quality.scaled_jacobian, volume / (size * regular));
            height = (0..3).map(|m| volume / length(cross(ways[m], ways[(m + 1) % 3]))).fold(height, f64::min);
            for m in 0..3 {
                // Around one edge, from the face with the second to that with the third
                let (one, other) = (cross(ways[m], ways[(m + 1) % 3]), cross(ways[m], ways[(m + 2) % 3]));
                let angle = length(cross(one, other)).atan2(dot(one, other)).to_degrees();
                least(&mut quality.smallest_angle, angle);
                most(&mut quality.largest_angle, angle);
            }
        }
        for face in faces_of(brick).iter().filter(|face| face.len() == 4) {
            let at = |k: usize| corners[face[k % 4]];
            let normal = |k: usize| cross(sub(at(k + 1), at(k)), sub(at(k + 3), at(k)));
            for k in 0..2 {
                let (one, other) = (normal(k), normal(k + 2));
                if let Some(warp) = &mut quality.warp {
                    most(warp, length(cross(one, other)).atan2(dot(one, other)).to_degrees());
                }
            }
        }
        if !(height >= FLAT * long) {
            add_flat(&mut flat, element, file.middle(brick.corners()), height / long);
        }
    }
    flat.finish()?;
    Ok(quality)
}
