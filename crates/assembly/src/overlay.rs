//! Cuts faces that lie on each other along each other's edges, so that what they have in common has the same outline in both

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::vector::{Vector, distance, dot};
use geom_model::{Draft, DraftFace, DraftVertex};
use geom_shape::Surface;
use prep::zip;
use virtual_topo::{Deviation, Region, divide_face, split_edge, split_ring};

use crate::TOUCH_UNCLEAR;
use crate::meet::meetings;

/// The edges of some faces, each once
fn edges_of(draft: &Draft, faces: &[usize]) -> Vec<usize> {
    let all: BTreeSet<usize> = faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect();
    all.into_iter().collect()
}

pub fn middle(draft: &Draft, edge: usize) -> Vector {
    let range = draft.edges[edge].path.range();
    draft.edges[edge].path.point((range.low + range.high) / 2.0)
}

/// The smallest and the largest coordinates of an edge, with room for what it bends between its points
pub fn around_edge(draft: &Draft, edge: usize, room: f64) -> [Vector; 2] {
    let points = draft.edges[edge].path.points();
    let bend = 0.1 * points.windows(2).map(|pair| distance(pair[0], pair[1])).fold(0.0, f64::max) + room;
    points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| {
        [[0, 1, 2].map(|k| low[k].min(at[k] - bend)), [0, 1, 2].map(|k| high[k].max(at[k] + bend))]
    })
}

pub fn is_apart(a: &[Vector; 2], b: &[Vector; 2]) -> bool {
    (0..3).any(|k| a[0][k] > b[1][k] || b[0][k] > a[1][k])
}

/// Whether an edge closes and nothing else needs the vertex where it starts
pub fn is_free_ring(draft: &Draft, edge: usize) -> bool {
    let start = draft.edges[edge].ends[0];
    draft.edges[edge].path.range().period.is_some()
        && !draft.edges.iter().enumerate().any(|(other, entity)| other != edge && entity.ends.contains(&start))
        && !draft.faces.iter().any(|face| face.inner.contains(&start))
}

/// Cuts edges of the first list of each pair where they cross some of the second one, by one vertex for all that cross at one place. Both are on
/// the pair's surface.
fn cross_all(draft: &mut Draft, pairs: &[([Vec<usize>; 2], Surface)], tolerance: f64) -> Result<(), Fault> {
    let mut places: Vec<(Vector, BTreeSet<usize>)> = Vec::new();
    let mut is_done: BTreeSet<[usize; 2]> = BTreeSet::new();
    for (edges, surface) in pairs {
        let boxes = edges.each_ref().map(|edges| edges.iter().map(|&edge| around_edge(draft, edge, tolerance)).collect::<Vec<[Vector; 2]>>());
        for (&a, a_box) in edges[0].iter().zip(&boxes[0]).filter(|(edge, _)| !edges[1].contains(edge)) {
            for (&b, b_box) in edges[1].iter().zip(&boxes[1]).filter(|(edge, _)| !edges[0].contains(edge)) {
                if is_apart(a_box, b_box) || !is_done.insert([a.min(b), a.max(b)]) {
                    continue;
                }
                let found = meetings([&draft.edges[a].path, &draft.edges[b].path], surface, tolerance).map_err(|(at, apart)| {
                    let names = [a, b].map(|edge| &draft.edges[edge].name);
                    let detail = match apart {
                        Some(apart) => format!("{} and {} run beside each other, {:.3e} apart, and the tolerance is {:.3e}. A larger one makes one edge of them", names[0], names[1], apart, tolerance),
                        None => format!("{} or {} jumps from here to another place", names[0], names[1]),
                    };
                    Fault::new(TOUCH_UNCLEAR, Subject::Edge(a as u32), detail).at(at)
                })?;
                for at in found {
                    match places.iter_mut().find(|place| distance(place.0, at) <= 2.0 * tolerance) {
                        Some(place) => place.1.extend([a, b]),
                        None => places.push((at, BTreeSet::from([a, b]))),
                    }
                }
            }
        }
    }
    let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (at, edges) in places {
        // One of them may end there.
        let ends = edges.iter().flat_map(|edge| pieces.get(edge).cloned().unwrap_or(vec![*edge])).filter(|&piece| !is_free_ring(draft, piece)).flat_map(|piece| draft.edges[piece].ends);
        let near = ends.map(|end| (distance(draft.vertices[end].point, at), end)).filter(|end| end.0 <= 2.0 * tolerance).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let vertex = near.map_or(draft.vertices.len(), |near| near.1);
        if near.is_none() {
            let first = edges.iter().next().expect("two edges meet there");
            draft.vertices.push(DraftVertex { name: format!("on {}", draft.edges[*first].name), point: at, from: Vec::new() });
        }
        for edge in edges {
            let own = pieces.entry(edge).or_insert_with(|| vec![edge]);
            let near = own.iter().copied().min_by(|&a, &b| {
                let far = |piece: usize| draft.edges[piece].path.project(at).distance;
                far(a).total_cmp(&far(b))
            });
            let piece = near.expect("an edge has a piece");
            if draft.edges[piece].ends.contains(&vertex) && !is_free_ring(draft, piece) {
                continue;
            }
            let t = draft.edges[piece].path.project(at).t;
            if is_free_ring(draft, piece) {
                split_ring(draft, piece, t, Some(vertex))?;
            } else {
                let (new, _) = split_edge(draft, piece, t, Some(vertex)).map_err(|fault| Fault { reason: TOUCH_UNCLEAR, ..fault }.at(at))?;
                own.push(new);
            }
        }
    }
    Ok(())
}

/// Whether an edge that isn't in a face's loops is within them. The other face may go on where this one's surface ends, and there the nearest place
/// on that surface says nothing.
fn is_within(draft: &Draft, region: &Region, face: usize, edge: usize, tolerance: f64) -> bool {
    let surface = &draft.faces[face].surface;
    let path = &draft.edges[edge].path;
    let range = path.range();
    // The place that is the furthest from all edges tells the most.
    let places = [0.5, 0.29, 0.77].map(|part| path.point(range.low + part * (range.high - range.low)));
    let room = |at: Vector| region.nearest(at).map_or(f64::INFINITY, |near| near.1.distance);
    let best = places.into_iter().map(|at| (room(at), at)).max_by(|a, b| a.0.total_cmp(&b.0));
    best.is_some_and(|(_, at)| {
        let on = surface.project(at);
        on.distance <= 2.0 * tolerance && region.has(on.uv)
    })
}

/// Divides both faces of all pairs, which lie on each other, and gives the parts of each. Lines on each other become one edge, up to the
/// tolerance.
pub fn overlay(draft: &mut Draft, pairs: &[[usize; 2]], tolerance: f64) -> Result<(BTreeMap<usize, Vec<usize>>, Deviation), Fault> {
    let faces: Vec<usize> = pairs.iter().flatten().copied().collect::<BTreeSet<usize>>().into_iter().collect();
    let edges = edges_of(draft, &faces);
    let (_, first) = zip(draft, edges, tolerance, true)?;
    let crossing: Vec<([Vec<usize>; 2], Surface)> = pairs.iter().map(|pair| (pair.map(|face| edges_of(draft, &[face])), draft.faces[pair[0]].surface.clone())).collect();
    cross_all(draft, &crossing, tolerance)?;
    let edges = edges_of(draft, &faces);
    let (_, second) = zip(draft, edges, tolerance, true)?;

    let own: BTreeMap<usize, Vec<usize>> = faces.iter().map(|&face| (face, edges_of(draft, &[face]))).collect();
    let mut parts = BTreeMap::new();
    for &face in &faces {
        let partners = pairs.iter().filter(|pair| pair.contains(&face)).map(|pair| if pair[0] == face { pair[1] } else { pair[0] });
        let others: BTreeSet<usize> = partners.flat_map(|partner| &own[&partner]).copied().filter(|edge| !own[&face].contains(edge)).collect();
        let new: Vec<usize> = {
            let region = Region::new(draft, &draft.faces[face].surface, &draft.faces[face].loops);
            others.into_iter().filter(|&edge| is_within(draft, &region, face, edge, tolerance)).collect()
        };
        parts.insert(face, if new.is_empty() { vec![face] } else { divide_face(draft, face, &new, TOUCH_UNCLEAR)? });
    }
    Ok((parts, first.or(second)))
}

/// Draws new lines, which are edges of no face yet, on faces of one surface, and divides those. What lies on an edge of a face becomes that edge, up to
/// the tolerance. Lines that end within a face divide nothing, so they are left out.
pub fn draw_on(draft: &mut Draft, faces: &[usize], lines: &[usize], tolerance: f64) -> Result<Deviation, Fault> {
    let Some(&first) = faces.first() else { return Ok(Deviation::default()) };
    // A face of no solid holds them, so that they change with the others.
    let holder = draft.faces.len();
    let own = draft.faces[first].clone();
    let loops = lines.iter().map(|&line| vec![(line, true)]).collect();
    draft.faces.push(DraftFace { loops, inner: Vec::new(), from: Vec::new(), known: None, ..own });
    let all: Vec<usize> = faces.iter().copied().chain([holder]).collect();
    let edges = edges_of(draft, &all);
    let (_, before) = zip(draft, edges, tolerance, true)?;
    let crossing = [([edges_of(draft, &[holder]), edges_of(draft, faces)], draft.faces[first].surface.clone())];
    cross_all(draft, &crossing, tolerance)?;
    let edges = edges_of(draft, &all);
    let (_, after) = zip(draft, edges, tolerance, true)?;

    let drawn = edges_of(draft, &[holder]);
    draft.faces.remove(holder);
    for &face in faces {
        divide_by(draft, face, &drawn, tolerance)?;
    }
    Ok(before.or(after))
}

/// Divides a face along those edges of a list that are within it. They only meet each other and the face's own edges at vertices. Edges that end within the face are left out.
pub fn divide_by(draft: &mut Draft, face: usize, edges: &[usize], tolerance: f64) -> Result<(), Fault> {
    let own = edges_of(draft, &[face]);
    let mut new: Vec<usize> = {
        let region = Region::new(draft, &draft.faces[face].surface, &draft.faces[face].loops);
        edges.iter().copied().filter(|edge| !own.contains(edge) && is_within(draft, &region, face, *edge, tolerance)).collect()
    };
    loop {
        let mut uses: BTreeMap<usize, usize> = BTreeMap::new();
        own.iter().chain(&new).flat_map(|&edge| draft.edges[edge].ends).for_each(|end| *uses.entry(end).or_default() += 1);
        let count = new.len();
        new.retain(|&edge| draft.edges[edge].ends.iter().all(|end| uses[end] > 1));
        if new.len() == count {
            break;
        }
    }
    if !new.is_empty() {
        divide_face(draft, face, &new, TOUCH_UNCLEAR)?;
    }
    Ok(())
}

/// If two faces have the same outline and lie on each other: whether their normals are opposite, and a place on both
pub fn same_place(draft: &Draft, [one, other]: [usize; 2], tolerance: f64) -> Option<(bool, Vector)> {
    let steps = [one, other].map(|face| draft.faces[face].loops.iter().flatten().copied().collect::<BTreeSet<(usize, bool)>>());
    if steps[0].len() != steps[1].len() {
        return None;
    }
    let surfaces = [one, other].map(|face| &draft.faces[face].surface);
    let region = Region::new(draft, surfaces[0], &draft.faces[one].loops);
    let mut places = region.places(4);
    if places.is_empty() {
        places.extend(region.circles().into_iter().map(|circle| circle.1).take(4));
    }
    let on_line = steps[0].iter().next().map(|step| middle(draft, step.0));
    let at = on_line.or(places.first().copied())?;
    let [a, b] = surfaces.map(|surface| surface.at(surface.project(at).uv).normal);
    let is_opposite = dot(a, b) < 0.0;
    let is_same = steps[0].iter().all(|&(edge, is_forward)| steps[1].contains(&(edge, is_forward != is_opposite)));
    let is_on = |at: &Vector| surfaces[1].project(*at).distance <= 2.0 * tolerance;
    (is_same && places.iter().all(is_on)).then(|| (is_opposite, places.first().copied().unwrap_or(at)))
}
