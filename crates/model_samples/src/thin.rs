//! Solids with thin walls: unions of boxes, hoops around an axis, and a nozzle through a shell

use std::collections::BTreeMap;

use geom_api::BodyKind;
use geom_api::vector::Vector;
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};

use crate::{Maker, Side, Step, X, Z, cylinder, plane, reversed, scaled};

/// What should come of a thin solid
pub struct ThinSample {
    pub name: &'static str,
    pub model: Model,
    /// The thickness, the offset without its sign, and the area of each face of the sheet, in any order
    pub plates: Vec<[f64; 3]>,
    /// Free edges, and edges where three or more sides of faces meet
    pub counts: [usize; 2],
    /// Whether all faces go around the middle and have to look away from it
    pub is_around: bool,
}

type Cell = [usize; 3];

impl Maker {
    /// One solid of boxes that touch or overlap, each by two corners
    pub fn boxes(&mut self, name: &str, boxes: &[[Vector; 2]]) {
        let lines = [0, 1, 2].map(|k| {
            let mut all: Vec<f64> = boxes.iter().flatten().map(|corner| corner[k]).collect();
            all.sort_by(f64::total_cmp);
            all.dedup();
            all
        });
        let is_full = |cell: [isize; 3]| {
            if (0..3).any(|k| cell[k] < 0 || cell[k] as usize + 1 >= lines[k].len()) {
                return false;
            }
            let middle = [0, 1, 2].map(|k| (lines[k][cell[k] as usize] + lines[k][cell[k] as usize + 1]) / 2.0);
            boxes.iter().any(|[low, high]| (0..3).all(|k| low[k] < middle[k] && middle[k] < high[k]))
        };
        let point = |at: Cell| [0, 1, 2].map(|k| lines[k][at[k]]);
        // The squares of the surface by plane and side, each with its lowest corner
        let mut squares: BTreeMap<(usize, usize, bool), Vec<Cell>> = BTreeMap::new();
        for x in 0..lines[0].len() {
            for y in 0..lines[1].len() {
                for z in 0..lines[2].len() {
                    let at = [x, y, z];
                    for k in 0..3 {
                        let cell = at.map(|i| i as isize);
                        let mut before = cell;
                        before[k] -= 1;
                        match (is_full(before), is_full(cell)) {
                            (true, false) => squares.entry((k, at[k], true)).or_default().push(at),
                            (false, true) => squares.entry((k, at[k], false)).or_default().push(at),
                            _ => {}
                        }
                    }
                }
            }
        }
        // Faces are squares that hang together, and their loops are the sides that only one square has.
        let mut faces: Vec<(usize, bool, Vec<Vec<Cell>>)> = Vec::new();
        for (&(k, _, is_up), all) in &squares {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let mut left = all.clone();
            while let Some(first) = left.pop() {
                let mut group = vec![first];
                let mut place = 0;
                while place < group.len() {
                    let at = group[place];
                    place += 1;
                    left.retain(|other| {
                        let is_beside = other[i] == at[i] && other[j].abs_diff(at[j]) == 1 || other[j] == at[j] && other[i].abs_diff(at[i]) == 1;
                        if is_beside {
                            group.push(*other);
                        }
                        !is_beside
                    });
                }
                let mut sides: Vec<[Cell; 2]> = Vec::new();
                for &at in &group {
                    let corner = |a: usize, b: usize| {
                        let mut to = at;
                        to[i] += a;
                        to[j] += b;
                        to
                    };
                    // Counterclockwise from above
                    let ring = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                    for n in 0..4 {
                        let side = if is_up { [ring[n], ring[(n + 1) % 4]] } else { [ring[(n + 1) % 4], ring[n]] };
                        match sides.iter().position(|other| *other == [side[1], side[0]]) {
                            Some(place) => {
                                sides.remove(place);
                            }
                            None => sides.push(side),
                        }
                    }
                }
                let mut loops = Vec::new();
                while let Some([start, mut end]) = sides.pop() {
                    let mut ring = vec![start];
                    while end != start {
                        ring.push(end);
                        let place = sides.iter().position(|side| side[0] == end).expect("the outline goes on");
                        end = sides.remove(place)[1];
                    }
                    loops.push(ring);
                }
                faces.push((k, is_up, loops));
            }
        }
        // A corner is where the outline of some face turns.
        let mut corners: Vec<Cell> = Vec::new();
        for ring in faces.iter().flat_map(|face| &face.2) {
            for n in 0..ring.len() {
                let (a, b, c) = (ring[(n + ring.len() - 1) % ring.len()], ring[n], ring[(n + 1) % ring.len()]);
                let is_straight = (0..3).any(|k| a[k] != b[k] && b[k] != c[k]);
                if !is_straight && !corners.contains(&b) {
                    corners.push(b);
                }
            }
        }
        for (k, is_up, loops) in faces {
            let rings: Vec<Vec<Step>> = loops.iter().map(|ring| {
                let own: Vec<Vector> = ring.iter().filter(|at| corners.contains(at)).map(|&at| point(at)).collect();
                (0..own.len()).map(|n| self.line(own[n], own[(n + 1) % own.len()])).collect()
            }).collect();
            let mut normal = [0.0; 3];
            normal[k] = if is_up { 1.0 } else { -1.0 };
            let number = self.draft.faces.len();
            self.face(&format!("flat {}", number), plane(point(loops[0][0]), normal), rings);
        }
        self.body(name, BodyKind::Solid, &[]);
    }

    /// A solid that turns around z. The profile is a polygon with the radius and the height of each corner, which goes around the material
    /// counterclockwise with the radius to the right.
    pub fn hoop(&mut self, name: &str, profile: &[[f64; 2]]) {
        let at = |z: f64| [0.0, 0.0, z];
        let mut inwards = Vec::new();
        let count = profile.len();
        // Each circle starts at another angle, as in most files.
        let start = |k: usize| {
            let (s, c) = (0.7 * k as f64).sin_cos();
            [c, s, 0.0]
        };
        for k in 0..count {
            let next = (k + 1) % count;
            let ([a, y], [b, z]) = (profile[k], profile[next]);
            let rings = [self.circle_from(at(y), Z, start(k), a), self.circle_from(at(z), Z, start(next), b)];
            let number = self.draft.faces.len();
            let label = format!("ring {}", k);
            if y == z {
                // Outwards it looks down, and inwards up.
                let (outer, inner) = if b > a { (rings[1], rings[0]) } else { (rings[0], rings[1]) };
                let normal = if b > a { scaled(Z, -1.0) } else { Z };
                let loops = if b > a { vec![reversed(&[outer]), vec![inner]] } else { vec![vec![outer], reversed(&[inner])] };
                self.face(&label, plane(at(y), normal), loops);
                continue;
            }
            // The normal points away from the axis, which is out of the material on the way up.
            let (low, high) = if z > y { (rings[0], rings[1]) } else { (rings[1], rings[0]) };
            let surface = if a == b { cylinder(at(y), Z, a) } else {
                Surface::Basic(Basic { place: Place::at(at(y)), kind: Kind::Cone { radius: a, slope: (b - a) / (z - y) } })
            };
            self.face(&label, surface, vec![vec![low], reversed(&[high])]);
            if z < y {
                inwards.push(number);
            }
        }
        self.body(name, BodyKind::Solid, &inwards);
    }

    /// A tube with a smaller one through its wall, which goes on inside: the solid around the middle of `nozzle through` among the sheets
    fn pierced(&mut self, thick: [f64; 2]) {
        let [shell, neck] = thick.map(|thick| thick / 2.0);
        let start = self.draft.faces.len();
        let at = [0.0, 0.0, 0.1];
        for sign in [1.0, -1.0] {
            let radius = 1.0 + sign * shell;
            let rims = [-1.0, 1.2].map(|z| self.circle([0.0, 0.0, z], Z, radius));
            let mouth = self.mouth([radius, 0.35 + neck], 0.1);
            self.tube(if sign > 0.0 { "shell outside" } else { "shell inside" }, [0.0; 3], Z, radius, rims, vec![reversed(&[mouth])]);
        }
        for (z, normal) in [(-1.0, scaled(Z, -1.0)), (1.2, Z)] {
            let [outer, inner] = [1.0 + shell, 1.0 - shell].map(|radius| self.circle([0.0, 0.0, z], Z, radius));
            let loops = if z > 0.0 { vec![vec![outer], reversed(&[inner])] } else { vec![reversed(&[outer]), vec![inner]] };
            self.face("rim", plane([0.0, 0.0, z], normal), loops);
        }
        let [end, shoulder] = [0.7, 1.7].map(|x| [0.35 + neck, 0.35 - neck].map(|radius| self.circle([x, 0.0, 0.1], X, radius)));
        let mouths = [1.0 + shell, 1.0 - shell].map(|radius| self.mouth([radius, 0.35 + neck], 0.1));
        self.tube("neck outside", at, X, 0.35 + neck, [mouths[0], shoulder[0]], Vec::new());
        self.tube("neck within", at, X, 0.35 + neck, [end[0], mouths[1]], Vec::new());
        self.tube("bore", at, X, 0.35 - neck, [end[1], shoulder[1]], Vec::new());
        self.face("shoulder", plane([1.7, 0.0, 0.1], X), vec![vec![shoulder[0]], reversed(&[shoulder[1]])]);
        self.face("end", plane([0.7, 0.0, 0.1], scaled(X, -1.0)), vec![reversed(&[end[0]]), vec![end[1]]]);
        self.body("pierced", BodyKind::Solid, &[start + 1, start + 6]);
    }

    fn thin(self, name: &'static str, plates: Vec<[f64; 3]>, counts: [usize; 2]) -> ThinSample {
        let finished = self.draft.finish().unwrap_or_else(|fault| panic!("{} can't be finished: {}", name, fault));
        assert!(finished.open.is_empty(), "{} is open: {}", name, finished.open[0]);
        ThinSample { name, model: finished.model, plates, counts, is_around: ["closed box", "tube", "stepped tube", "cone"].contains(&name) }
    }
}

fn of_boxes(name: &'static str, boxes: &[[Vector; 2]], plates: &[[f64; 3]], counts: [usize; 2]) -> ThinSample {
    let mut maker = Maker::default();
    maker.boxes(name, boxes);
    maker.thin(name, plates.to_vec(), counts)
}

fn of_hoop(name: &'static str, profile: &[[f64; 2]], plates: &[[f64; 3]], counts: [usize; 2]) -> ThinSample {
    let mut maker = Maker::default();
    maker.hoop(name, profile);
    maker.thin(name, plates.to_vec(), counts)
}

/// The outline of a plate that is bent along sharp edges, by the angle of each flat part in degrees and its length
fn folded(ways: &[(f64, f64)], wall: f64) -> Vec<Side> {
    let units: Vec<[f64; 2]> = ways.iter().map(|way| way.0.to_radians()).map(|angle| [angle.cos(), angle.sin()]).collect();
    let mut middle = vec![[0.0, 0.0]];
    for (unit, way) in units.iter().zip(ways) {
        let last = middle[middle.len() - 1];
        middle.push([last[0] + way.1 * unit[0], last[1] + way.1 * unit[1]]);
    }
    // Half of the wall to one side of it. At a bend, that is where both sides cross.
    let side = |by: f64| -> Vec<Vector> {
        (0..middle.len()).map(|k| {
            let [a, b] = [units[k.max(1) - 1], units[k.min(units.len() - 1)]];
            let far = by / (1.0 + a[0] * b[0] + a[1] * b[1]);
            [middle[k][0] + far * (a[1] + b[1]), middle[k][1] - far * (a[0] + b[0]), 0.0]
        }).collect()
    };
    side(wall / 2.0).into_iter().chain(side(-wall / 2.0).into_iter().rev()).map(Side::Straight).collect()
}

/// The same as a solid, with one face of the sheet for each part
fn of_folds(name: &'static str, ways: &[(f64, f64)], wall: f64) -> ThinSample {
    let mut maker = Maker::default();
    maker.prism(&folded(ways, wall), 1.0);
    maker.body(name, BodyKind::Solid, &[]);
    maker.thin(name, ways.iter().map(|way| [wall, 0.0, way.1]).collect(), [2 * ways.len() + 2, 0])
}

/// A plate whose end leans by an angle in degrees
fn leaning(angle: f64) -> ThinSample {
    let by = 0.01 * angle.to_radians().tan();
    let mut maker = Maker::default();
    maker.prism(&[[0.0, 0.0, 0.0], [1.0 - by, 0.0, 0.0], [1.0 + by, 0.02, 0.0], [0.0, 0.02, 0.0]].map(Side::Straight), 1.0);
    maker.body("plate with a leaning end", BodyKind::Solid, &[]);
    maker.thin("plate with a leaning end", vec![[0.02, 0.0, 1.0]], [4, 0])
}

/// A pipe below a ball that it holds. Its end leans by 42 degrees on the inner side and by 54 on the outer one.
fn leg() -> ThinSample {
    let (radius, long, aside, wall, ball) = (0.066, 1.7, 0.75, 0.008, crate::ball([0.0; 3], Z, 1.012));
    let (from, down) = ([aside, 0.0, 0.0], [0.0, 0.0, -1.0]);
    let mut maker = Maker::default();
    let [outer, inner] = [radius + wall / 2.0, radius - wall / 2.0].map(|radius| {
        [maker.junction(&ball, from, down, radius), maker.circle([aside, 0.0, -long], down, radius)]
    });
    maker.tube("outside", from, down, radius + wall / 2.0, outer, Vec::new());
    let inside = maker.tube("inside", from, down, radius - wall / 2.0, inner, Vec::new());
    let top = maker.face("top", ball, vec![vec![outer[0]], reversed(&[inner[0]])]);
    maker.face("foot", crate::plane([aside, 0.0, -long], down), vec![vec![outer[1]], reversed(&[inner[1]])]);
    maker.body("leg", BodyKind::Solid, &[inside, top]);
    // Equal steps around a circle are exact for something as smooth as this.
    let turn = std::f64::consts::TAU / 1000.0;
    let below = |angle: f64| 1.012 * 1.012 - (aside + radius * angle.cos()).powi(2) - (radius * angle.sin()).powi(2);
    let area = (0..1000).map(|k| radius * turn * (long - below(k as f64 * turn).sqrt())).sum::<f64>();
    maker.thin("leg", vec![[wall, 0.0, area]], [2, 0])
}

/// A plate through another one, behind which it goes on at an angle in degrees. The middles of all three parts meet in one line.
fn bent_within(angle: f64) -> ThinSample {
    let (s, c) = angle.to_radians().sin_cos();
    // Places on both sides of the part that slants, by the distance along it
    let at = |along: f64, side: f64| [1.01 + along * c - side * s, along * s + side * c, 0.0];
    let root = |side: f64| at((0.01 + side * s) / c, side);
    let outline = [
        [0.0, -0.01, 0.0], [1.0, -0.01, 0.0], [1.0, -0.3, 0.0], [1.02, -0.3, 0.0], root(-0.01), at(0.5, -0.01), at(0.5, 0.01), root(0.01), [1.02, 0.3, 0.0],
        [1.0, 0.3, 0.0], [1.0, 0.01, 0.0], [0.0, 0.01, 0.0],
    ];
    let mut maker = Maker::default();
    maker.prism(&outline.map(Side::Straight), 1.0);
    maker.body("plate bent within a plate", BodyKind::Solid, &[]);
    maker.thin("plate bent within a plate", [1.01, 0.5, 0.3, 0.3].map(|area| [0.02, 0.0, area]).to_vec(), [12, 1])
}

/// A ring of tube, closed both ways, so that there is no edge at all
fn of_ring(major: f64, [outer, inner]: [f64; 2]) -> ThinSample {
    let mut maker = Maker::default();
    let around = |minor: f64| Surface::Basic(Basic { place: Place::HOME, kind: Kind::Torus { major, minor } });
    maker.face("outside", around(outer), Vec::new());
    let inside = maker.face("inside", around(inner), Vec::new());
    maker.body("ring of tube", BodyKind::Solid, &[inside]);
    let around = std::f64::consts::TAU;
    maker.thin("ring of tube", vec![[outer - inner, 0.0, around * major * around * (outer + inner) / 2.0]], [0, 0])
}

/// Solids whose sheets are known
pub fn thin_solids() -> Vec<ThinSample> {
    use std::f64::consts::TAU;
    let plate = [[0.0, 0.0, -0.01], [2.0, 1.0, 0.01]];
    let band = |radius: f64, long: f64| TAU * radius * long;
    let disc = |outer: f64, inner: f64| TAU / 2.0 * (outer * outer - inner * inner);
    let mut all = vec![
        of_boxes("plate", &[plate], &[[0.02, 0.0, 2.0]], [4, 0]),
        leaning(60.0),
        leg(),
        // Its foot is a slit in the plate.
        of_boxes("rib within", &[plate, [[0.5, 0.49, 0.0], [1.5, 0.505, 0.3]]], &[[0.02, 0.0, 2.0], [0.015, 0.0, 0.3]], [7, 1]),
        // Nothing but the middle of the plate knows that the ribs cross.
        of_boxes(
            "ribs on both sides", &[plate, [[0.0, 0.49, 0.0], [2.0, 0.51, 0.3]], [[0.8, 0.0, -0.4], [0.815, 1.0, 0.0]]],
            &[[0.02, 0.0, 0.8075 * 0.5], [0.02, 0.0, 0.8075 * 0.5], [0.02, 0.0, 1.1925 * 0.5], [0.02, 0.0, 1.1925 * 0.5], [0.02, 0.0, 0.6], [0.015, 0.0, 0.4]], [14, 4],
        ),
        // One half of its top is thicker, and flush outside.
        of_boxes(
            "closed box", &[
                [[0.0, 0.0, 0.0], [1.0, 0.8, 0.02]], [[0.0, 0.0, 0.58], [1.0, 0.8, 0.6]], [[0.5, 0.0, 0.57], [1.0, 0.8, 0.6]], [[0.0, 0.0, 0.0], [1.0, 0.02, 0.6]], [[0.0, 0.78, 0.0], [1.0, 0.8, 0.6]],
                [[0.0, 0.0, 0.0], [0.03, 0.8, 0.6]], [[0.96, 0.0, 0.0], [1.0, 0.8, 0.6]],
            ], &[
                [0.02, 0.0, 0.965 * 0.78], [0.02, 0.0, 0.485 * 0.78], [0.03, 0.5 / 3.0, 0.48 * 0.78], [0.02, 0.0, 0.965 * 0.58], [0.02, 0.0, 0.965 * 0.58],
                [0.03, 0.0, 0.78 * 0.58], [0.04, 0.0, 0.78 * 0.58],
            ], [0, 0],
        ),
        // The larger part has its middle, and the other one goes on from there.
        of_boxes("flush step", &[plate, [[2.0, 0.0, -0.01], [2.5, 1.0, 0.02]]], &[[0.02, 0.0, 2.0], [0.03, 0.5 / 3.0, 0.5]], [6, 0]),
        of_boxes("step on both sides", &[plate, [[2.0, 0.0, -0.02], [2.5, 1.0, 0.02]]], &[[0.02, 0.0, 2.0], [0.04, 0.0, 0.5]], [6, 0]),
        // The middle of the larger one would be outside of the smaller one.
        of_boxes("large step", &[plate, [[2.0, 0.0, -0.01], [5.0, 1.0, 0.09]]], &[[0.02, 0.5, 2.0], [0.1, 0.3, 3.0]], [6, 0]),
        // Neither has its middle, but they share the surface in the part that both have.
        of_boxes("plates that overlap a little", &[plate, [[2.0, 0.0, 0.006], [5.0, 1.0, 0.026]]], &[[0.02, 0.5, 2.0], [0.02, 0.3, 3.0]], [6, 0]),
        of_boxes("doubler", &[plate, [[0.5, 0.2, 0.0], [1.0, 0.8, 0.03]]], &[[0.02, 0.0, 1.7], [0.04, 0.25, 0.3]], [4, 0]),
        of_boxes(
            "beam of plates", &[[[-0.1, 0.0, 0.0], [0.1, 2.0, 0.01]], [[-0.1, 0.0, 0.29], [0.1, 2.0, 0.3]], [[-0.004, 0.0, 0.0], [0.004, 2.0, 0.3]]],
            &[[0.01, 0.0, 0.2], [0.01, 0.0, 0.2], [0.01, 0.0, 0.2], [0.01, 0.0, 0.2], [0.008, 0.0, 0.58]], [14, 2],
        ),
        // A foot that ends where the plate does, on one side
        of_boxes("rib at an edge", &[plate, [[0.0, 0.49, 0.0], [1.5, 0.51, 0.3]]], &[[0.02, 0.0, 2.0], [0.02, 0.0, 0.45]], [8, 1]),
        of_hoop("tube", &[[0.5, 0.0], [0.51, 0.0], [0.51, 1.0], [0.5, 1.0]], &[[0.01, 0.0, band(0.505, 1.0)]], [2, 0]),
        // A ring inside at one height and a collar outside at another one
        of_hoop(
            "rings on both sides", &[
                [0.5, 0.0], [0.51, 0.0], [0.51, 0.6], [0.6, 0.6], [0.6, 0.62], [0.51, 0.62], [0.51, 1.0], [0.5, 1.0], [0.5, 0.315], [0.45, 0.315], [0.45, 0.305], [0.5, 0.305],
            ], &[
                [0.01, 0.0, band(0.505, 0.31)], [0.01, 0.0, band(0.505, 0.3)], [0.01, 0.0, band(0.505, 0.39)], [0.02, 0.0, disc(0.6, 0.505)], [0.01, 0.0, disc(0.505, 0.45)],
            ], [4, 2],
        ),
        // Its first two faces are the sides of the wide part, from outside in, and then come those of the narrow one, from inside out.
        of_hoop(
            "stepped tube", &[[0.536, 1.0], [0.536, 3.0], [0.516, 3.0], [0.516, 1.0], [0.5, 1.0], [0.5, 0.0], [0.52, 0.0], [0.52, 1.0]],
            &[[0.02, 0.5, band(0.52, 1.0)], [0.02, 0.3, band(0.52, 2.0)]], [2, 0],
        ),
        // Next to these large circles, straight steps between places on them are further away than the rings are wide.
        of_hoop("narrow ring", &[[0.985, 0.0], [1.0, 0.0], [1.0, 0.005], [0.985, 0.005]], &[[0.005, 0.0, disc(1.0, 0.985)]], [2, 0]),
        of_hoop("wire ring", &[[0.997, 0.0], [1.0, 0.0], [1.0, 0.001], [0.997, 0.001]], &[[0.001, 0.0, disc(1.0, 0.997)]], [2, 0]),
        // Two walls that lie flat on each other for a short way. The surface is where they touch, since nothing else is within both.
        of_boxes("lap of plates", &[[[0.0, 0.0, 0.0], [2.0, 1.0, 0.02]], [[1.9, 0.0, 0.02], [4.0, 1.0, 0.04]]], &[[0.02, 0.5, 1.9], [0.04, 0.0, 0.1], [0.02, 0.5, 2.0]], [8, 0]),
        of_boxes("lap of other plates", &[[[0.0, 0.0, 0.0], [2.0, 1.0, 0.02]], [[1.9, 0.0, 0.02], [4.0, 1.0, 0.05]]], &[[0.02, 0.5, 1.9], [0.05, 0.1, 0.1], [0.03, 0.5, 2.0]], [8, 0]),
        of_hoop(
            "lap of tubes", &[[0.5, 0.0], [0.51, 0.0], [0.51, -1.0], [0.52, -1.0], [0.52, 0.05], [0.51, 0.05], [0.51, 1.0], [0.5, 1.0]],
            &[[0.01, 0.5, band(0.51, 1.0)], [0.02, 0.0, band(0.51, 0.05)], [0.01, 0.5, band(0.51, 0.95)]], [2, 0],
        ),
        // A skirt that laps over the end of a shell, where its head begins, which is a cone here
        of_hoop(
            "skirt over a shell", &[
                [0.31 - BEVEL, BEVEL - 0.2], [0.31, -0.2], [0.51, 0.0], [0.51, -1.0], [0.52, -1.0], [0.52, 0.05], [0.51, 0.05], [0.51, 1.0], [0.5, 1.0], [0.5, 2.0 * BEVEL - 0.01],
            ], &[
                [0.01, 0.5, band(0.51, 1.0 + BEVEL)], [0.02, 0.0, band(0.51, 0.05 - BEVEL)], [0.01, 0.5, band(0.51, 0.95)],
                [0.01, 0.0, band((0.82 - BEVEL / 2.0) / 2.0, (0.2 + BEVEL / 2.0) * 2f64.sqrt())],
            ], [3, 1],
        ),
        // A cone outside and a ring inside, which meet the tube at one line
        of_hoop(
            "cone and ring", &[
                [0.5, 0.0], [0.51, 0.0], [0.51, 0.605 - BEVEL], [0.6, 0.695 - BEVEL], [0.6, 0.695 + BEVEL], [0.51, 0.605 + BEVEL], [0.51, 1.0], [0.5, 1.0],
                [0.5, 0.605], [0.45, 0.605], [0.45, 0.595], [0.5, 0.595],
            ], &[
                [0.01, 0.0, band(0.505, 0.6)], [0.01, 0.0, band(0.505, 0.4)], [0.01, 0.0, disc(0.505, 0.45)], [0.01, 0.0, band(0.5525, 0.095 * 2f64.sqrt())],
            ], [4, 1],
        ),
        // The parts on both sides of another plate have only their front and back edges in common with each other, and are flush below.
        of_boxes(
            "plate through a plate", &[[[0.0, 0.0, 0.0], [1.0, 1.0, 0.02]], [[1.0, 0.0, -0.3], [1.02, 1.0, 0.3]], [[1.02, 0.0, 0.0], [1.5, 1.0, 0.03]]],
            &[[0.02, 0.0, 1.01], [0.03, 0.5 / 3.0, 0.49], [0.02, 0.0, 0.31], [0.02, 0.0, 0.29]], [12, 1],
        ),
        bent_within(3.0),
        // Far from a slight bend, one part is less than two thicknesses above the plane of the other one, and that is no step.
        of_folds("bend of 5 degrees", &[(0.0, 0.3), (5.0, 0.3)], 0.02),
        of_folds("bend of 2 degrees", &[(0.0, 0.3), (2.0, 0.3)], 0.02),
        of_folds("joggle", &[(0.0, 1.0), (5.0, 0.2), (0.0, 0.8)], 0.02),
        of_folds("plate rolled in strips", &[3.0, 6.0, 9.0, 12.0, 15.0, 18.0, 21.0, 24.0].map(|angle| (angle, 0.05)), 0.02),
        // A cone between two tubes, whose walls meet at their middles
        of_hoop(
            "cone", &[[1.0, 0.0], [1.02, 0.0], [1.02, 1.0], [0.52, 2.0], [0.52, 2.5], [0.5, 2.5], [0.5, 2.0 - CONE], [1.0, 1.0 - CONE]],
            &[
                [0.02, 0.0, band(1.01, 1.0 - CONE / 2.0)], [0.02, 0.0, TAU * 0.76 * 1.25f64.sqrt()], [0.02, 0.0, band(0.51, 0.5 + CONE / 2.0)],
            ], [2, 0],
        ),
        of_ring(0.5, [0.1, 0.09]),
    ];
    let mut maker = Maker::default();
    maker.pierced([0.02, 0.015]);
    // The areas are those of the sheet with the same middle.
    let middle = crate::sheets().into_iter().find(|sample| sample.name == "nozzle through").expect("a sheet").model;
    use geom_api::Geometry;
    let area = |face: u32| middle.area(arena::Id::new(face as usize)).value;
    all.push(maker.thin("nozzle through", vec![[0.02, 0.0, area(0)], [0.015, 0.0, area(1)], [0.015, 0.0, area(2)]], [4, 1]));
    all
}

/// How far each side of a wall of 0.01 at 45 degrees is above or below its middle
const BEVEL: f64 = 0.005 * std::f64::consts::SQRT_2;

/// How much lower the inside of a cone is than its outside, if both sides of the wall are 0.02 apart and it narrows by 1 in 2
const CONE: f64 = 0.02 * (1.118_033_988_749_895 - 1.0) / 0.5;

/// Solids that are no sheet, with the name of the reason
pub fn thick_solids() -> Vec<(&'static str, Model, &'static str)> {
    let plate = [[0.0, 0.0, -0.01], [2.0, 1.0, 0.01]];
    let of_boxes = |name: &'static str, boxes: &[[Vector; 2]], reason: &'static str| {
        let mut maker = Maker::default();
        maker.boxes(name, boxes);
        (name, maker.thin(name, Vec::new(), [0; 2]).model, reason)
    };
    let of_hoop = |name: &'static str, profile: &[[f64; 2]], reason: &'static str| {
        let mut maker = Maker::default();
        maker.hoop(name, profile);
        (name, maker.thin(name, Vec::new(), [0; 2]).model, reason)
    };
    // A bend of 5 degrees with a radius of 0.01 inside, whose round faces are narrower than the wall is thick
    let of_bend = |name: &'static str, reason: &'static str| {
        let (s, c) = 5f64.to_radians().sin_cos();
        let centre = [1.0, 0.03, 0.0];
        let at = |radius: f64, along: f64| [1.0 + radius * s + along * c, 0.03 - radius * c + along * s, 0.0];
        let mut maker = Maker::default();
        let faces = maker.prism(&[
            Side::Straight([0.0; 3]), Side::Around([1.0, 0.0, 0.0], centre, true), Side::Straight(at(0.03, 0.0)), Side::Straight(at(0.03, 1.0)),
            Side::Straight(at(0.01, 1.0)), Side::Around(at(0.01, 0.0), centre, false), Side::Straight([1.0, 0.02, 0.0]), Side::Straight([0.0, 0.02, 0.0]),
        ], 1.0);
        maker.body(name, BodyKind::Solid, &[faces[7]]);
        (name, maker.thin(name, Vec::new(), [0; 2]).model, reason)
    };
    vec![
        of_boxes("cube", &[[[0.0; 3], [1.0; 3]]], "not-thin"),
        // Its end looks like the other side of a wall.
        ("plate with an end of 75 degrees", leaning(75.0).model, "tapered"),
        of_boxes("bar", &[[[0.0; 3], [0.1, 0.1, 2.0]]], "not-thin"),
        of_boxes("lug on a plate", &[plate, [[0.9, 0.4, 0.0], [1.1, 0.6, 0.2]]], "not-thin"),
of_boxes(
            "three plates without a common part", &[[[0.0, 0.0, 0.0], [2.0, 1.0, 0.02]], [[2.0, 0.0, 0.015], [4.0, 1.0, 0.035]], [[4.0, 0.0, 0.03], [6.0, 1.0, 0.05]]],
            "no-common-surface",
        ),
        // The ribs are so low that much of them is counted within the plate, too.
        of_boxes(
            "low ribs", &[
                [[0.0, 0.0, 0.0], [1.0, 1.0, 0.1]], [[0.1, 0.0, 0.1], [0.2, 1.0, 0.22]], [[0.4, 0.0, 0.1], [0.5, 1.0, 0.22]], [[0.7, 0.0, 0.1], [0.8, 1.0, 0.22]],
            ], "other-volume",
        ),
        of_bend("small round bend", "not-supported"),
        of_hoop("tapered tube", &[[0.5, 0.0], [0.53, 0.0], [0.51, 1.0], [0.5, 1.0]], "tapered"),
        of_hoop("tube with a bevel", &[[0.5, 0.0], [0.505, 0.0], [0.51, 0.003], [0.51, 1.0], [0.5, 1.0]], "not-supported"),
    ]
}
