//! crates: exact mesh_core samples meshcheck tet_rules
//! The proved rules say yes to good meshes with the right hints, and no as soon as the mesh or a hint is damaged. That a
//! yes is right is proved. These tests are about the rest: that the hints are found, and that a yes is possible.

use exact::Point;
use mesh_core::Mesh;
use meshcheck::{Found, find_hints};
use samples::Random;
use tet_rules::{Triangle, all_positive, fit_together, turned};

struct Case {
    nodes: Vec<Point>,
    tets: Vec<[u32; 4]>,
    outer: Vec<Triangle>,
}

impl Case {
    fn of(mesh: &Mesh) -> Case {
        let block = &mesh.blocks()[0];
        let outer = mesh.facets.iter().filter(|facet| facet.front.is_none());
        Case {
            nodes: mesh.nodes().to_vec(),
            tets: (0..block.len()).map(|k| { let n = block.nodes(k); [n[0], n[1], n[2], n[3]] }).collect(),
            outer: outer.map(|facet| { let n = facet.corners(); (n[0], n[1], n[2]) }).collect(),
        }
    }

    fn find(&self) -> Option<Found> {
        find_hints(self.nodes.len(), &self.tets, &self.outer)
    }

    fn fits(&self, found: &Found) -> bool {
        fit_together(&self.tets, &self.outer, found.hints())
    }
}

fn damaged_hints_are_refused(case: &Case, found: &mut Found, random: &mut Random) {
    let count = found.order.len();
    for round in 0..300 {
        let place = random.below(count);
        let list = match round % 3 { 0 => &mut found.order, 1 => &mut found.rank, _ => &mut found.mate };
        let right = list[place];
        // Beyond the end is a wrong number like any other.
        let wrong = random.below(count + 2) as u32;
        if wrong == right {
            continue;
        }
        list[place] = wrong;
        assert!(!case.fits(found), "hint {} of kind {} is {} instead of {}", place, round % 3, wrong, right);
        match round % 3 { 0 => found.order[place] = right, 1 => found.rank[place] = right, _ => found.mate[place] = right }
    }
    for kind in 0..3 {
        let list = match kind { 0 => &mut found.order, 1 => &mut found.rank, _ => &mut found.mate };
        let last = list.pop().unwrap();
        assert!(!case.fits(found));
        match kind { 0 => found.order.push(last), 1 => found.rank.push(last), _ => found.mate.push(last) }
    }
    assert!(case.fits(found));
}

fn damaged_meshes_are_refused(case: &mut Case, found: &Found, random: &mut Random) {
    for _ in 0..100 {
        let (tet, other) = (random.below(case.tets.len()), random.below(case.outer.len()));
        let was = case.tets[tet];
        case.tets[tet].swap(0, 1);
        assert!(!all_positive(&case.nodes, &case.tets));
        assert!(!case.fits(found));
        case.tets[tet] = [was[0], was[1], was[2], case.nodes.len() as u32];
        assert!(!all_positive(&case.nodes, &case.tets));
        assert!(!case.fits(found));
        case.tets[tet] = [was[0], was[1], was[2], was[0]];
        assert!(!all_positive(&case.nodes, &case.tets));
        assert!(!case.fits(found) && case.find().is_none());
        case.tets[tet] = was;

        // Without an element, its faces have nobody in front, or its facets nobody behind.
        let last = case.tets.pop().unwrap();
        assert!(all_positive(&case.nodes, &case.tets));
        assert!(!case.fits(found) && case.find().is_none());
        case.tets.push(last);

        let (a, b, c) = case.outer[other];
        case.outer[other] = (a, c, b);
        assert!(!case.fits(found) && !case.find().is_some_and(|found| case.fits(&found)));
        case.outer[other] = (b, c, a);
        assert!(case.fits(found));
        case.outer.push((a, b, c));
        assert!(!case.fits(found) && !case.find().is_some_and(|found| case.fits(&found)));
        case.outer.pop();
        // Two facets that face each other with no element between them
        case.outer.push((0, 1, u32::MAX));
        case.outer.push((0, u32::MAX, 1));
        assert!(!case.fits(found) && !case.find().is_some_and(|found| case.fits(&found)));
        case.outer.pop();
        case.outer.pop();
        case.outer[other] = (a, b, c);
    }
}

fn main() {
    assert_eq!(turned((5, 3, 4)), Some((3, 4, 5)));
    assert_eq!(turned((5, 3, 3)), None);
    let mut random = Random(0x6d65_7368_5200_0002);
    let meshes = [
        samples::block(1, [1.0; 3]),
        samples::block(3, [1.0, 2.0, 3.0]),
        samples::hollow_block(1),
        samples::ball(2),
        samples::ring(1),
        samples::two_blocks(2),
    ];
    for mesh in &meshes {
        let mut case = Case::of(mesh);
        assert!(all_positive(&case.nodes, &case.tets));
        let mut found = case.find().expect("a good mesh fits together");
        assert!(case.fits(&found));
        damaged_hints_are_refused(&case, &mut found, &mut random);
        damaged_meshes_are_refused(&mut case, &found, &mut random);
    }
    println!("tet_rules: ok, {} meshes, each with 300 damaged hints and 100 times 7 kinds of damage", meshes.len());
}
