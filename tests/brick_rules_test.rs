//! crates: samples meshcheck brick_rules tet_rules
//! The proved rule for the faces of all shapes says yes to good mixtures with the right hints, and no as soon as an element, a facet or a hint is
//! damaged. That a yes is right is proved. These tests are about the rest: that the hints are found, and that a yes is possible.

use brick_rules::{Cells, Quad, fit_together, quads, triangles, turned};
use meshcheck::{Found, hints_of_quads, hints_of_triangles};
use samples::{BrickDraft, Fill, Mixture, Random};
use tet_rules::Triangle;

#[derive(Clone, Default)]
struct Case {
    count: usize,
    tets: Vec<[u32; 4]>,
    pyramids: Vec<[u32; 5]>,
    wedges: Vec<[u32; 6]>,
    hexes: Vec<[u32; 8]>,
    three: Vec<Triangle>,
    four: Vec<Quad>,
}

impl Case {
    fn of(draft: &BrickDraft) -> Case {
        let mut case = Case { count: draft.nodes.len(), ..Case::default() };
        for (_, nodes) in &draft.bricks {
            match nodes[..] {
                [a, b, c, d] => case.tets.push([a, b, c, d]),
                [a, b, c, d, e] => case.pyramids.push([a, b, c, d, e]),
                [a, b, c, d, e, f] => case.wedges.push([a, b, c, d, e, f]),
                [a, b, c, d, e, f, g, h] => case.hexes.push([a, b, c, d, e, f, g, h]),
                _ => panic!("elements of first order have 4 to 8 nodes"),
            }
        }
        for (_, front, back, corners) in draft.facets.iter().filter(|facet| facet.1.is_none() || facet.2.is_none()) {
            assert!(front.is_some() != back.is_some());
            match corners[..] {
                [a, b, c] => case.three.push(if front.is_none() { (a, b, c) } else { (a, c, b) }),
                [a, b, c, d] => case.four.push(if front.is_none() { (a, b, c, d) } else { (a, d, c, b) }),
                _ => panic!("a facet has 3 or 4 corners"),
            }
        }
        case
    }

    fn cells(&self) -> Cells<'_> {
        Cells { tets: &self.tets, pyramids: &self.pyramids, wedges: &self.wedges, hexes: &self.hexes }
    }

    fn find(&self) -> Option<(Found, Found)> {
        let three = hints_of_triangles(self.count, &triangles(&self.tets, &self.pyramids, &self.wedges), &self.three)?;
        let four = hints_of_quads(self.count, &quads(&self.pyramids, &self.wedges, &self.hexes), &self.four)?;
        Some((three, four))
    }

    fn fits(&self, (three, four): &(Found, Found)) -> bool {
        fit_together(self.cells(), &self.three, &self.four, three.hints(), four.hints_of_quads())
    }

    /// Neither with the old hints nor with new ones
    fn is_refused(&self, found: &(Found, Found)) -> bool {
        !self.fits(found) && !self.find().is_some_and(|found| self.fits(&found))
    }
}

fn damaged_hints_are_refused(case: &Case, found: &mut (Found, Found), random: &mut Random) -> usize {
    let mut tried = 0;
    for round in 0..240 {
        let own = if round % 2 == 0 { &mut found.0 } else { &mut found.1 };
        let list = match round % 3 { 0 => &mut own.order, 1 => &mut own.rank, _ => &mut own.mate };
        if list.is_empty() {
            continue;
        }
        let place = random.below(list.len());
        let (right, wrong) = (list[place], random.below(list.len() + 2) as u32);
        if wrong == right {
            continue;
        }
        list[place] = wrong;
        assert!(!case.fits(found), "hint {} in round {} is {} instead of {}", place, round, wrong, right);
        let own = if round % 2 == 0 { &mut found.0 } else { &mut found.1 };
        match round % 3 { 0 => own.order[place] = right, 1 => own.rank[place] = right, _ => own.mate[place] = right }
        tried += 1;
    }
    assert!(case.fits(found));
    tried
}

/// Two corners of an element change places, an element is missing or there twice, and so on.
fn damaged_meshes_are_refused(case: &Case, found: &(Found, Found), random: &mut Random) -> usize {
    let mut tried = 0;
    let mut refused = |what: &str, change: &mut dyn FnMut(&mut Case)| {
        let mut other = case.clone();
        change(&mut other);
        assert!(other.is_refused(found), "{} is accepted", what);
        tried += 1;
    };
    macro_rules! damage {
        ($list:ident, $name:expr) => {
            if !case.$list.is_empty() {
                let place = random.below(case.$list.len());
                let size = case.$list[place].len();
                let first = random.below(size);
                let second = (first + 1 + random.below(size - 1)) % size;
                refused(concat!("a ", $name, " with two corners that changed places"), &mut |case| case.$list[place].swap(first, second));
                refused(concat!("a ", $name, " with a corner twice"), &mut |case| case.$list[place][first] = case.$list[place][second]);
                refused(concat!("a ", $name, " with a node of its own"), &mut |case| { case.$list[place][first] = case.count as u32; case.count += 1; });
                refused(concat!("a missing ", $name), &mut |case| { case.$list.remove(place); });
                refused(concat!("a ", $name, " that is there twice"), &mut |case| { let again = case.$list[place]; case.$list.push(again); });
            }
        };
    }
    for _ in 0..10 {
        damage!(tets, "tetrahedron");
        damage!(pyramids, "pyramid");
        damage!(wedges, "wedge");
        damage!(hexes, "hexahedron");
        if !case.three.is_empty() {
            let place = random.below(case.three.len());
            let (a, b, c) = case.three[place];
            refused("a triangle that looks inside", &mut |case| case.three[place] = (a, c, b));
            refused("a triangle that is there twice", &mut |case| case.three.push((b, c, a)));
            refused("a missing triangle", &mut |case| { case.three.remove(place); });
            // Two facets that face each other with no element between them
            refused("two triangles by themselves", &mut |case| case.three.extend([(a, b, case.count as u32), (a, case.count as u32, b)]));
        }
        if !case.four.is_empty() {
            let place = random.below(case.four.len());
            let (a, b, c, d) = case.four[place];
            refused("a quadrilateral that looks inside", &mut |case| case.four[place] = (a, d, c, b));
            refused("a quadrilateral with its corners in another order", &mut |case| case.four[place] = (a, b, d, c));
            refused("a quadrilateral that is there twice", &mut |case| case.four.push((c, d, a, b)));
            refused("a missing quadrilateral", &mut |case| { case.four.remove(place); });
            refused("a quadrilateral as two triangles", &mut |case| { case.four.remove(place); case.three.extend([(a, b, c), (a, c, d)]); });
            refused("two quadrilaterals by themselves", &mut |case| {
                let e = case.count as u32;
                case.count += 1;
                case.four.extend([(a, b, c, e), (a, e, c, b)]);
            });
        }
    }
    tried
}

fn main() {
    assert_eq!(turned((5, 3, 4, 9)), Some((3, 4, 9, 5)));
    assert_eq!(turned((9, 5, 3, 4)), Some((3, 4, 9, 5)));
    assert_eq!(turned((5, 3, 3, 4)), None);
    let mut random = Random(0x6d65_7368_5200_0061);
    let (mut meshes, mut hints, mut damages) = (0, 0, 0);
    let mut totals = [0; 4];
    for round in 0..45 {
        let cells = if round < 5 { [3, 2, 2] } else { [1 + random.below(3), 1 + random.below(3), 1 + random.below(3)] };
        let choice: Vec<usize> = (0..27).map(|_| random.below(7)).collect();
        let fills = [Fill::Hex, Fill::Wedges, Fill::Tets, Fill::Pyramids, Fill::Between];
        // The first five have one shape in all cells. The others have hexahedra, pyramids or holes, and shapes between them that fit all sides.
        let fill = |[i, j, k]: [usize; 3]| if round < 5 {
            Some((fills[round], (i == 2) as u32))
        } else {
            match choice[9 * i + 3 * j + k] { 0 => None, 1 | 2 => Some((Fill::Hex, 0)), 3 => Some((Fill::Pyramids, 0)), _ => Some((Fill::Between, 1)) }
        };
        let draft = Mixture { cells, fill: &fill, is_second_order: false, place: &|at| at.map(|x| x * 1024.0) }.draft();
        if draft.bricks.is_empty() {
            continue;
        }
        let draft = draft.renumbered(&mut random);
        let case = Case::of(&draft);
        for (total, more) in totals.iter_mut().zip([case.tets.len(), case.pyramids.len(), case.wedges.len(), case.hexes.len()]) {
            *total += more;
        }
        let mut found = case.find().expect("a good mesh fits together");
        assert!(case.fits(&found));
        hints += damaged_hints_are_refused(&case, &mut found, &mut random);
        damages += damaged_meshes_are_refused(&case, &found, &mut random);
        meshes += 1;
    }
    assert!(totals.iter().all(|&count| count >= 20), "{:?}", totals);
    println!("brick_rules: ok, {} meshes with {:?} tetrahedra, pyramids, wedges and hexahedra, {} damaged hints and {} damaged meshes", meshes, totals, hints, damages);
}
