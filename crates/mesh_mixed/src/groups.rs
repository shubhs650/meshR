//! Which bodies are meshed together

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use geom_api::{Body, Geometry};

use crate::Tied;
use crate::parts::Sets;

/// Puts bodies together that are of one kind. Those that share faces, edges or vertices stay together, and those that are tied don't, since
/// nodes of both would be in one place. The same holds for `loose` ones, which may be where others of them are. `kinds` has a number for each body, and lists with a lesser
/// one come first.
pub fn groups(geometry: &dyn Geometry, kinds: &[usize], ties: &[Tied], loose: &[Id<Body>]) -> Vec<(usize, Vec<Id<Body>>)> {
    let all = geometry.topology();
    let mut sets = Sets::new(kinds.len());
    // What has been seen of each kind, with its first body
    let mut owners: BTreeMap<(usize, usize, u32), usize> = BTreeMap::new();
    let mut at_face: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for body in all.bodies.ids() {
        let own = &all.bodies[body];
        let mut has = |what: usize, number: u32| {
            let first = *owners.entry((kinds[body.index()], what, number)).or_insert(body.index());
            sets.join(first, body.index());
        };
        let faces = own.shells.iter().flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face);
        let mut edges = own.edges.clone();
        for face in faces {
            at_face.entry(face.number()).or_default().push(body.index());
            has(0, face.number());
            edges.extend(all.faces[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| step.edge));
            all.faces[face].points.iter().for_each(|vertex| has(2, vertex.number()));
        }
        for edge in edges {
            has(1, edge.number());
            all.edges[edge].ends.iter().flatten().for_each(|vertex| has(2, vertex.number()));
        }
    }
    let mut foes: BTreeSet<[usize; 2]> = BTreeSet::new();
    for tie in ties {
        let of = |side: &[u32], sets: &mut Sets| {
            let bodies = side.iter().flat_map(|face| at_face.get(face).into_iter().flatten());
            bodies.map(|&body| sets.first(body)).collect::<BTreeSet<usize>>()
        };
        let [one, other] = tie.sides.each_ref().map(|side| of(side, &mut sets));
        for &a in &one {
            foes.extend(other.iter().flat_map(|&b| [[a, b], [b, a]]));
        }
    }
    let alone: BTreeSet<usize> = loose.iter().map(|body| sets.first(body.index())).collect();
    // Each set goes to the first list of its kind that has none that it is tied to, and no other loose one.
    let mut lists: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut place = vec![0; kinds.len()];
    for body in 0..kinds.len() {
        let first = sets.first(body);
        if first == body {
            let fits = |list: &(usize, Vec<usize>)| list.0 == kinds[body] && !list.1.iter().any(|&other| foes.contains(&[body, other]) || alone.contains(&body) && alone.contains(&other));
            place[body] = lists.iter().position(fits).unwrap_or_else(|| {
                lists.push((kinds[body], Vec::new()));
                lists.len() - 1
            });
            lists[place[body]].1.push(body);
        }
    }
    let mut groups: Vec<(usize, Vec<Id<Body>>)> = lists.iter().map(|list| (list.0, Vec::new())).collect();
    for body in 0..kinds.len() {
        groups[place[sets.first(body)]].1.push(Id::new(body));
    }
    groups.sort_by_key(|group| (group.0, group.1[0]));
    groups
}
