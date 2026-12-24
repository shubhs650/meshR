//! Edges

use fault::{Fault, Subject};
use geom_api::Range;
use geom_api::vector::{Vector, distance, dot, scale, unit};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::Path;

use crate::NOT_JOINABLE;

fn refused(subject: Subject, detail: String) -> Fault {
    Fault::new(NOT_JOINABLE, subject, detail)
}

/// The direction in which an edge leaves one of its ends
fn leaving(path: &Path, end: usize) -> Option<Vector> {
    let Range { low, high, .. } = path.range();
    let first = path.at(if end == 0 { low } else { high }).first;
    unit(if end == 0 { first } else { scale(first, -1.0) })
}

/// How two edges become one: each with the end at which they meet
#[derive(Clone, Debug)]
pub struct EdgeMerge {
    edges: [usize; 2],
    ends: [usize; 2],
}

/// Looks whether the edges that meet at a vertex can become one: they are two, and turn there by up to `turn` degrees.
pub fn plan_edge_merge(draft: &Draft, vertex: usize, turn: f64) -> Result<EdgeMerge, Fault> {
    let at = draft.vertices[vertex].point;
    let name = draft.vertices[vertex].name.clone();
    let no = |why: &str| refused(Subject::Vertex(vertex as u32), format!("{}: {}", name, why)).at(at);
    let is_used: Vec<usize> = (0..draft.edges.len()).filter(|&edge| draft.edges[edge].ends.contains(&vertex) && !draft.faces_at(edge).is_empty()).collect();
    let &[one, other] = &is_used[..] else { return Err(no("it isn't between two edges")) };
    if draft.edges[one].ends[0] == draft.edges[one].ends[1] || draft.edges[other].ends[0] == draft.edges[other].ends[1] {
        return Err(no("an edge starts and ends there"));
    }
    if draft.faces.iter().any(|face| face.inner.contains(&vertex)) {
        return Err(no("a face has its tip there"));
    }
    let ends = [one, other].map(|edge| if draft.edges[edge].ends[1] == vertex { 1 } else { 0 });
    let ways = [leaving(&draft.edges[one].path, ends[0]), leaving(&draft.edges[other].path, ends[1])];
    let [Some(a), Some(b)] = ways else { return Err(no("an edge has no direction there")) };
    let bend = (-dot(a, b)).max(-1.0).min(1.0).acos().to_degrees();
    if bend > turn {
        return Err(no(&format!("the edges turn by {:.1} degrees there, and {} are allowed", bend, turn)));
    }
    Ok(EdgeMerge { edges: [one, other], ends })
}

/// Makes one edge of the two that meet at a vertex, if `plan_edge_merge` allows it. The new edge has the place of the first one in the draft.
pub fn merge_edges(draft: &mut Draft, vertex: usize, turn: f64) -> Result<usize, Fault> {
    let EdgeMerge { edges: [one, other], ends } = plan_edge_merge(draft, vertex, turn)?;
    // Both have the same faces beside them, or the vertex would have more edges. From the start of the first one, over the vertex
    let is_forward = [ends[0] == 1, ends[1] == 0];
    let start = draft.edges[one].ends[1 - ends[0]];
    let end = draft.edges[other].ends[1 - ends[1]];
    let path = Path::joined(&[(&draft.edges[one].path, is_forward[0]), (&draft.edges[other].path, is_forward[1])], start == end);
    // Loops run along the new edge where they ran along the first one, and lose the other.
    draft.replace_edge(one, &[(one, is_forward[0])]);
    draft.replace_edge(other, &[]);
    let off = draft.edges[one].off.max(draft.edges[other].off);
    let from = std::mem::take(&mut draft.edges[other].from);
    let edge = &mut draft.edges[one];
    edge.path = path;
    edge.ends = [start, end];
    edge.off = off;
    edge.from.extend(from);
    edge.length = None;
    Ok(one)
}

/// Cuts an edge at a parameter, by a new vertex or by one that is near. The part after it is a new edge, which comes back with the vertex.
pub fn split_edge(draft: &mut Draft, edge: usize, t: f64, by: Option<usize>) -> Result<(usize, usize), Fault> {
    let Range { low, high, .. } = draft.edges[edge].path.range();
    if !(t > low && t < high) {
        return Err(refused(Subject::Edge(edge as u32), format!("{}: the place isn't between its ends", draft.edges[edge].name)));
    }
    let point = draft.edges[edge].path.at(t).point;
    let vertex = by.unwrap_or(draft.vertices.len());
    if by.is_none() {
        draft.vertices.push(DraftVertex { name: format!("on {}", draft.edges[edge].name), point, from: Vec::new() });
    }
    let away = distance(draft.vertices[vertex].point, point);
    let DraftEdge { name, ends, path, off, from, .. } = draft.edges[edge].clone();
    let parts = [path.part(low, t), path.part(t, high)];
    let new = draft.edges.len();
    let [first, second] = parts;
    draft.edges.push(DraftEdge { name: format!("{}+", name), ends: [vertex, ends[1]], path: second, off: off.max(away), from, length: None });
    let old = &mut draft.edges[edge];
    old.ends = [ends[0], vertex];
    old.path = first;
    old.off = off.max(away);
    draft.edge_changed(edge);
    draft.replace_edge(edge, &[(edge, true), (new, true)]);
    Ok((new, vertex))
}

/// Lets a closed edge start at another place, by a new vertex or by one that is near, which comes back. No other edge may need the vertex
/// at which it starts now.
pub fn split_ring(draft: &mut Draft, edge: usize, t: f64, by: Option<usize>) -> Result<usize, Fault> {
    let start = draft.edges[edge].ends[0];
    let is_needed = draft.edges.iter().enumerate().any(|(other, entity)| other != edge && entity.ends.contains(&start))
        || draft.faces.iter().any(|face| face.inner.contains(&start));
    if is_needed || draft.edges[edge].path.range().period.is_none() {
        return Err(refused(Subject::Edge(edge as u32), format!("{}: it isn't closed and free of vertices", draft.edges[edge].name)));
    }
    let path = draft.edges[edge].path.starting_at(t);
    let point = path.at(path.range().low).point;
    let vertex = by.unwrap_or(draft.vertices.len());
    if by.is_none() {
        draft.vertices.push(DraftVertex { name: format!("on {}", draft.edges[edge].name), point, from: Vec::new() });
    }
    let away = distance(draft.vertices[vertex].point, point);
    let entity = &mut draft.edges[edge];
    entity.path = path;
    entity.ends = [vertex; 2];
    entity.off = away;
    draft.edge_changed(edge);
    Ok(vertex)
}
