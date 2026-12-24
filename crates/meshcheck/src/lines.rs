//! What lies on the edges and vertices of the geometry. Groups of them are only as good as this.

use std::collections::BTreeMap;

use crate::faces;
use crate::file::File;
use crate::refusal::Refusals;

fn side(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// Segments are the sides where faces meet, and make one path or one ring for each edge, with points at its ends.
pub(crate) fn check_lines(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    check_sides(file, &mut found);
    let mut is_outer = vec![false; file.nodes.len()];
    for &node in file.facets.iter().flat_map(|facet| &facet.nodes) {
        is_outer[node as usize] = true;
    }
    check_points(file, &is_outer, &mut found);
    found.finish()?;
    let mut found = Refusals::new();
    check_edges(file, &mut found);
    found.finish()
}

/// The same for a mesh of shells and beams, whose segments were compared with its elements before
pub(crate) fn check_ends(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let mut is_corner = vec![false; file.nodes.len()];
    for &node in file.flats.iter().flat_map(|flat| flat.corners()).chain(file.lines.iter().flat_map(|line| &line.ends)) {
        is_corner[node as usize] = true;
    }
    check_points(file, &is_corner, &mut found);
    found.finish()?;
    let mut found = Refusals::new();
    check_edges(file, &mut found);
    found.finish()
}

/// Each segment is a side of facets, and no other segment is the same one. Each side that isn't between two facets of one face is a segment.
fn check_sides(file: &File, found: &mut Refusals) {
    // The sides of all facets with their faces, and the segments, in one order
    let mut sides: Vec<([u32; 2], u32)> = Vec::with_capacity(4 * file.facets.len());
    let mut add = |corners: &[u32], face: u32| sides.extend((0..corners.len()).map(|k| (side(corners[k], corners[(k + 1) % corners.len()]), face)));
    if file.outlines.is_empty() {
        file.facets.iter().for_each(|facet| add(&facet.nodes, facet.face));
    }
    file.outlines.iter().for_each(|outline| add(outline.corners(), file.facets[outline.facet as usize].face));
    sides.sort_unstable();
    let mut segments: Vec<([u32; 2], u32)> = file.segments.iter().map(|&(edge, [a, b])| (side(a, b), edge)).collect();
    segments.sort_unstable();
    for pair in segments.windows(2) {
        let ([a, b], edges) = (pair[0].0, [pair[0].1, pair[1].1]);
        if pair[0].0 == pair[1].0 {
            let detail = || format!("the side {}-{} is on edge {} and on edge {}", a, b, edges[0], edges[1]);
            found.add("duplicate-segment", Some(file.middle(&[a, b])), detail);
        }
    }

    let mut segments = segments.into_iter().peekable();
    let mut rest = &sides[..];
    while let Some(&([a, b], face)) = rest.first() {
        let (all, others) = rest.split_at(rest.iter().take_while(|entry| entry.0 == [a, b]).count());
        rest = others;
        while let Some(&([c, d], edge)) = segments.peek().filter(|segment| segment.0 < [a, b]) {
            loose(file, [c, d], edge, found);
            segments.next();
        }
        let mut is_segment = false;
        while segments.peek().is_some_and(|segment| segment.0 == [a, b]) {
            is_segment = true;
            segments.next();
        }
        let is_within = all.len() == 2 && all[1].1 == face;
        if !is_within && !is_segment {
            found.add("side-without-segment", Some(file.middle(&[a, b])), || {
                let faces: Vec<String> = all.iter().map(|entry| entry.1.to_string()).collect();
                format!("the side {}-{} is where facets of the faces {} meet, and on no edge", a, b, faces.join(", "))
            });
        }
    }
    for (nodes, edge) in segments {
        loose(file, nodes, edge, found);
    }
}

fn loose(file: &File, [a, b]: [u32; 2], edge: u32, found: &mut Refusals) {
    let detail = || format!("the segment {}-{} of edge {} is no side of a facet", a, b, edge);
    found.add("segment-without-facet", Some(file.middle(&[a, b])), detail);
}

/// No vertex and no node comes twice, and all are on the surface, or at corners of elements if those are the surface. A node that is in no
/// element holds others, and may have a vertex of its own.
fn check_points(file: &File, is_outer: &[bool], found: &mut Refusals) {
    let is_used = faces::used(file);
    let mut vertices: BTreeMap<u32, u32> = BTreeMap::new();
    let mut nodes: BTreeMap<u32, u32> = BTreeMap::new();
    for &(vertex, node) in &file.points {
        let place = Some(file.place(node));
        if !is_outer[node as usize] && is_used[node as usize] {
            let (reason, what) = if file.is_thin() { ("point-without-element", "no corner of an element") } else { ("point-without-facet", "on no facet") };
            found.add(reason, place, || format!("node {} at vertex {} is {}", node, vertex, what));
        }
        if let Some(other) = vertices.insert(vertex, node) {
            found.add("duplicate-point", place, || format!("vertex {} is at the nodes {} and {}", vertex, other, node));
        }
        if let Some(other) = nodes.insert(node, vertex) {
            found.add("duplicate-point", place, || format!("node {} is at the vertices {} and {}", node, other, vertex));
        }
    }
}

/// Follows each edge from an end of it, or around it if it has none.
fn check_edges(file: &File, found: &mut Refusals) {
    let mut is_point = vec![false; file.nodes.len()];
    for &(_, node) in &file.points {
        is_point[node as usize] = true;
    }
    let mut edges: BTreeMap<u32, BTreeMap<u32, Vec<u32>>> = BTreeMap::new();
    for &(edge, [a, b]) in &file.segments {
        let next = edges.entry(edge).or_default();
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    for (edge, next) in &edges {
        if let Some((&node, others)) = next.iter().find(|(_, others)| others.len() > 2) {
            let detail = || format!("{} segments of edge {} meet at node {}", others.len(), edge, node);
            found.add("broken-edge", Some(file.place(node)), detail);
            continue;
        }
        let end = next.iter().find(|(_, others)| others.len() == 1).map(|(&node, _)| node);
        let Some(start) = end.or_else(|| next.keys().next().copied()) else { continue };
        let (mut before, mut node, mut count, mut within) = (start, start, 1, 0);
        // Along the segments, to the other end or back to the start
        while let Some(&to) = next[&node].iter().find(|&&to| to != before) {
            (before, node) = (node, to);
            if node == start {
                break;
            }
            count += 1;
            if is_point[node as usize] && next[&node].len() == 2 {
                within += 1;
            }
        }
        if count < next.len() {
            let detail = || format!("the segments of edge {} are in several pieces, and one of them has {} of its {} nodes", edge, count, next.len());
            found.add("broken-edge", Some(file.place(start)), detail);
            continue;
        }
        let is_ring = end.is_none();
        for node in [start, node] {
            if !is_ring && !is_point[node as usize] {
                let detail = || format!("edge {} ends at node {}, which is at no vertex", edge, node);
                found.add("end-without-point", Some(file.place(node)), detail);
            }
        }
        if within + (is_ring && is_point[start as usize]) as usize > is_ring as usize {
            let detail = || format!("edge {} runs over a vertex", edge);
            found.add("point-within-edge", Some(file.place(start)), detail);
        }
    }
}
