//! Sheets and wires with everything that shells and beams meet: free edges, junctions, slits, tips, faces that look the other way

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use geom_api::BodyKind;
use geom_api::vector::{Vector, add, scale, sub};
use geom_model::Model;
use geom_shape::{Basic, Crossing, Curve, Kind, Path, Place, Surface};
use mesh_core::{Profile, Section};

use crate::{Maker, Step, X, Y, Z, ball, cylinder, place, plane, reversed};

pub struct SheetSample {
    pub name: &'static str,
    pub model: Model,
    /// One for each face
    pub faces: Vec<Section>,
    /// For the edges of wires, by number in the model
    pub edges: Vec<(usize, Section)>,
    /// Of all faces, if there is a formula
    pub area: Option<f64>,
    /// Of all wires
    pub length: f64,
    /// Free edges, junctions, free ends of beams, and parts
    pub counts: [usize; 4],
}

fn shell(thickness: f64) -> Section {
    Section::Shell { thickness, offset: 0.0 }
}

fn pipe(radius: f64, direction: Vector) -> Section {
    Section::Beam { profile: Profile::Pipe { radius, wall: 0.1 * radius }, direction, offset: [0.0; 2] }
}


impl Maker {
    /// The circle-like curve in which a tube along x, at a height, leaves a tube along z, seen from the middle of the latter
    pub fn mouth(&mut self, radii: [f64; 2], height: f64) -> Step {
        let [shell, nozzle] = radii;
        let surfaces = [cylinder([0.0; 3], Z, shell), cylinder([0.0, 0.0, height], X, nozzle)];
        let guide = Curve::Ellipse { place: place([shell, 0.0, height], X, Y), radii: [nozzle; 2] };
        let path = Path::new(Curve::Crossing(Box::new(Crossing { surfaces, guide, range: [0.0, TAU] })), [0.0, TAU], true);
        let start = self.vertex(path.at(0.0).point);
        self.edge([start; 2], path)
    }

    /// A tube between two closed curves around its axis, the lower one first. Its normal looks away from the axis.
    pub fn tube(&mut self, name: &str, origin: Vector, z: Vector, radius: f64, ends: [Step; 2], holes: Vec<Vec<Step>>) -> usize {
        let mut loops = vec![vec![ends[0]], reversed(&[ends[1]])];
        loops.extend(holes);
        self.face(name, cylinder(origin, z, radius), loops)
    }

    fn finish(self, name: &'static str, faces: Vec<Section>, edges: Vec<(Step, Section)>, area: Option<f64>, length: f64, counts: [usize; 4]) -> SheetSample {
        let finished = self.draft.finish().unwrap_or_else(|fault| panic!("{} can't be finished: {}", name, fault));
        let place = |edge: usize| finished.origins.edges.iter().position(|from| from.contains(&edge)).expect("the edge is there");
        let edges = edges.into_iter().map(|((edge, _), section)| (place(edge), section)).collect();
        SheetSample { name, model: finished.model, faces, edges, area, length, counts }
    }

    /// Lets each edge say which one it was, for `finish`.
    fn mark(&mut self) {
        for (number, edge) in self.draft.edges.iter_mut().enumerate() {
            edge.from = vec![number];
        }
    }
}

/// A plate with a hole, on which two plates stand that share an edge. Both end within it.
fn stiffened() -> SheetSample {
    let mut maker = Maker::default();
    let hole = maker.circle([0.5, 0.5, 0.0], Z, 0.2);
    let [a, b, c]: [Vector; 3] = [[1.1, 0.3, 0.0], [1.7, 0.3, 0.0], [1.7, 0.8, 0.0]];
    let feet = [maker.line(a, b), maker.line(b, c)];
    let slit = [feet[0], feet[1], (feet[1].0, false), (feet[0].0, false)].to_vec();
    maker.flat("plate", &[[0.0; 3], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]], vec![reversed(&[hole]), slit]);
    let up = |at: Vector| add(at, [0.0, 0.0, 0.3]);
    maker.flat("web", &[a, b, up(b), up(a)], Vec::new());
    maker.flat("wing", &[b, c, up(c), up(b)], Vec::new());
    maker.body("stiffened", BodyKind::Sheet, &[]);
    let area = 2.0 - 0.04 * PI + 0.3 * (0.6 + 0.5);
    maker.finish("stiffened", vec![shell(0.02), shell(0.01), shell(0.01)], Vec::new(), Some(area), 0.0, [9, 2, 0, 1])
}

/// Four plates that stand on a line within another one, crosswise and with ends where it ends
fn crossed() -> SheetSample {
    let mut maker = Maker::default();
    let middle = [0.0; 3];
    let ways: [Vector; 4] = [[0.6, 0.0, 0.0], [0.0, 0.6, 0.0], [-0.6, 0.0, 0.0], [0.0, -0.6, 0.0]];
    let feet = ways.map(|way| maker.line(middle, way));
    // Out along each and back, one after the other clockwise, so that the plate is on the left
    let star = [0, 3, 2, 1].iter().flat_map(|&k: &usize| [feet[k], (feet[k].0, !feet[k].1)]).collect();
    maker.flat("plate", &[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]], vec![star]);
    let up = |at: Vector| add(at, [0.0, 0.0, 0.4]);
    for way in ways {
        maker.flat("wing", &[middle, way, up(way), up(middle)], Vec::new());
    }
    maker.body("crossed", BodyKind::Sheet, &[]);
    let area = 4.0 + 4.0 * 0.6 * 0.4;
    maker.finish("crossed", vec![shell(0.02); 5], Vec::new(), Some(area), 0.0, [4 + 8, 5, 0, 1])
}

/// A tube with a smaller one through its wall, which goes on inside
fn nozzle(is_through: bool) -> SheetSample {
    let mut maker = Maker::default();
    let rims = [-1.0, 1.2].map(|z| maker.circle([0.0, 0.0, z], Z, 1.0));
    let mouth = maker.mouth([1.0, 0.35], 0.1);
    let shoulder = maker.circle([1.7, 0.0, 0.1], X, 0.35);
    // The mouth turns around x, and the shell is seen from there. So its loop has the shell on its right.
    maker.tube("shell", [0.0; 3], Z, 1.0, rims, vec![reversed(&[mouth])]);
    maker.tube("nozzle", [0.0, 0.0, 0.1], X, 0.35, [mouth, shoulder], Vec::new());
    if is_through {
        let end = maker.circle([0.7, 0.0, 0.1], X, 0.35);
        maker.tube("end", [0.0, 0.0, 0.1], X, 0.35, [end, mouth], Vec::new());
    }
    maker.body("nozzle", BodyKind::Sheet, &[]);
    let (name, count, counts) = if is_through { ("nozzle through", 3, [4, 1, 0, 1]) } else { ("nozzle", 2, [3, 0, 0, 1]) };
    maker.finish(name, vec![shell(0.02); count], Vec::new(), None, 0.0, counts)
}

/// A tube on half a ball, with a skirt that goes on below where they meet
fn skirt() -> SheetSample {
    let mut maker = Maker::default();
    let [low, seam, high] = [-1.2, 0.0, 1.0].map(|z| maker.circle([0.0, 0.0, z], Z, 1.0));
    maker.tube("shell", [0.0; 3], Z, 1.0, [seam, high], Vec::new());
    // The pole is below, away from all edges.
    maker.face("head", ball([0.0; 3], Z, 1.0), vec![reversed(&[seam])]);
    maker.tube("skirt", [0.0; 3], Z, 1.0, [low, seam], Vec::new());
    maker.body("skirt", BodyKind::Sheet, &[]);
    let area = TAU * (1.0 + 1.2 + 1.0);
    maker.finish("skirt", vec![shell(0.02); 3], Vec::new(), Some(area), 0.0, [2, 1, 0, 1])
}

/// A whole ball, which has no edge at all
fn whole_ball() -> SheetSample {
    let mut maker = Maker::default();
    maker.face("ball", ball([0.0; 3], Z, 1.0), Vec::new());
    maker.body("ball", BodyKind::Sheet, &[]);
    maker.finish("ball", vec![shell(0.02)], Vec::new(), Some(2.0 * TAU), 0.0, [0, 0, 0, 1])
}

/// A cone with its tip, and a flat ring around it that looks the other way, but is used so that both agree
fn hat() -> SheetSample {
    let mut maker = Maker::default();
    let [brim, rim] = [1.5, 1.0].map(|radius| maker.circle([0.0; 3], Z, radius));
    let cone = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Cone { radius: 1.0, slope: -1.0 } });
    maker.face("cone", cone, vec![vec![rim]]);
    let brim = maker.face("brim", plane([0.0; 3], scale(Z, -1.0)), vec![reversed(&[brim]), vec![rim]]);
    maker.body("hat", BodyKind::Sheet, &[brim]);
    let area = PI * 2f64.sqrt() + PI * (2.25 - 1.0);
    maker.finish("hat", vec![shell(0.02), shell(0.03)], Vec::new(), Some(area), 0.0, [1, 0, 0, 1])
}

/// A closed box with a wall across it. The six outer faces look outwards.
fn chest() -> SheetSample {
    let mut maker = Maker::default();
    let size = [1.0, 0.8, 0.6];
    let [a, b, c] = size;
    let ring = |x: f64| [[x, 0.0, 0.0], [x, b, 0.0], [x, b, c], [x, 0.0, c]];
    for (start, end) in [(0.0, 0.4), (0.4, a)] {
        let (one, other) = (ring(start), ring(end));
        for k in 0..4 {
            let next = (k + 1) % 4;
            maker.flat("side", &[one[k], one[next], other[next], other[k]], Vec::new());
        }
    }
    for x in [0.0, 0.4, a] {
        maker.flat("wall", &ring(x), Vec::new());
    }
    // All walls look along x, which is into the chest for the first one.
    maker.body("chest", BodyKind::Sheet, &[8]);
    let area = 2.0 * (a * b + a * c + b * c) + b * c;
    maker.finish("chest", vec![shell(0.01); 11], Vec::new(), Some(area), 0.0, [0, 4, 0, 1])
}

/// A bent patch that no formula describes
fn sail() -> SheetSample {
    let mut maker = Maker::default();
    let height = [[0.0, 0.3, -0.1, 0.0], [0.2, 0.5, 0.3, -0.2], [0.0, 0.4, 0.6, 0.1], [0.1, -0.2, 0.2, 0.3]];
    let points: Vec<Vec<Vector>> = (0..4).map(|i| (0..4).map(|j| [i as f64 / 3.0, j as f64 / 3.0, height[i][j]]).collect()).collect();
    maker.patch("sail", &points);
    maker.body("sail", BodyKind::Sheet, &[]);
    maker.finish("sail", vec![shell(0.01)], Vec::new(), None, 0.0, [4, 0, 0, 1])
}

/// A round table: its legs stand on vertices within the plate, a hoop goes around them, and a beam runs along the plate's rim
fn table() -> SheetSample {
    let mut maker = Maker::default();
    let rim = maker.circle([0.0; 3], Z, 1.0);
    let plate = maker.face("plate", plane([0.0; 3], Z), vec![vec![rim]]);
    let feet: Vec<Vector> = (0..4).map(|k| (k as f64 * FRAC_PI_2 + 0.3).sin_cos()).map(|(s, c)| [0.6 * c, 0.6 * s, 0.0]).collect();
    let inner = feet.iter().map(|&at| maker.vertex(at)).collect();
    maker.draft.faces[plate].inner = inner;
    maker.body("plate", BodyKind::Sheet, &[]);
    let mut legs = Vec::new();
    for k in 0..4 {
        let (top, next) = (feet[k], feet[(k + 1) % 4]);
        let [knee, bow] = [top, next].map(|at| sub(at, [0.0, 0.0, 0.5]));
        legs.push((maker.line(top, knee), pipe(0.03, X)));
        legs.push((maker.line(knee, sub(knee, [0.0, 0.0, 0.7])), pipe(0.03, Y)));
        legs.push((maker.arc([0.0, 0.0, -0.5], Z, knee, bow), pipe(0.02, Z)));
    }
    maker.wire("legs", &legs.iter().map(|leg| leg.0).collect::<Vec<Step>>());
    maker.wire("hoop", &[rim]);
    legs.push((rim, Section::Beam { profile: Profile::Rectangle { width: 0.05, height: 0.02 }, direction: Z, offset: [0.0, 0.01] }));
    maker.mark();
    let length = 4.0 * 1.2 + TAU * 0.6 + TAU;
    maker.finish("table", vec![shell(0.02)], legs, Some(PI), length, [1, 0, 4, 1])
}

/// A mast that is held by two ropes, with no face at all, and a post beside it
fn mast() -> SheetSample {
    let mut maker = Maker::default();
    let [foot, top] = [[0.0; 3], [0.0, 0.0, 3.0]];
    let (mast, post) = (maker.line(foot, top), maker.line([5.0, 0.0, 0.0], [5.0, 0.0, 1.0]));
    let ropes = [[2.0, 0.0, 0.0], [-2.0, 0.0, 0.0]].map(|end| maker.line(top, end));
    maker.wire("mast", &[mast, post, ropes[0], ropes[1]]);
    let rope = Section::Truss { area: 1e-4 };
    let edges = vec![(mast, pipe(0.1, X)), (post, pipe(0.05, X)), (ropes[0], rope.clone()), (ropes[1], rope)];
    maker.mark();
    maker.finish("mast", Vec::new(), edges, None, 4.0 + 2.0 * 13f64.sqrt(), [0, 0, 5, 2])
}

/// A plate with a hole in the plane. Its normal looks down, and 2D elements have to turn as seen from above.
fn slice(name: &'static str, section: Section) -> SheetSample {
    let mut maker = Maker::default();
    let hole = maker.circle([1.5, 0.5, 0.0], Z, 0.2);
    maker.flat("slice", &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 0.0, 0.0]], vec![vec![hole]]);
    maker.body("slice", BodyKind::Sheet, &[]);
    maker.finish(name, vec![section], Vec::new(), Some(1.0 - 0.04 * PI), 0.0, [5, 0, 0, 1])
}

/// A flat face with two sides that touch at a corner with no angle between them, so that no element there can follow both
fn blade() -> SheetSample {
    let mut maker = Maker::default();
    let turn = 1.4f64;
    let (s, c) = turn.sin_cos();
    let tip = [s, 1.0 - c, 0.0];
    let loops = vec![maker.line([0.0; 3], scale(X, 2.0)), maker.line(scale(X, 2.0), tip), {
        let (edge, _) = maker.arc(Y, Z, [0.0; 3], tip);
        (edge, false)
    }];
    let arc = loops[2];
    maker.face("blade", plane([0.0; 3], Z), vec![loops]);
    maker.body("blade", BodyKind::Sheet, &[]);
    maker.wire("back", &[arc]);
    maker.mark();
    maker.finish("blade", vec![shell(0.01)], vec![(arc, pipe(0.01, Z))], Some(1.0 - c - (turn - s) / 2.0), turn, [3, 0, 0, 1])
}

/// Flat rings, and a tube whose rims start on both sides of where its angle does. The tube and the wide ring map well, and a narrow hole
/// needs fewer segments than the rim around it.
fn rings() -> SheetSample {
    let mut maker = Maker::default();
    let at = |z: f64| [0.0, 0.0, z];
    let ways = [0.1f64, -0.1].map(|turn| [turn.cos(), turn.sin(), 0.0]);
    let low = maker.circle_from(at(0.0), Z, ways[0], 1.0);
    let high = maker.circle_from(at(1.0), Z, ways[1], 1.0);
    let [wide, narrow] = [0.7, 0.2].map(|radius| maker.circle(at(if radius > 0.5 { 0.0 } else { 1.0 }), Z, radius));
    maker.tube("cuff", at(0.0), Z, 1.0, [low, high], Vec::new());
    maker.face("wide", plane(at(0.0), scale(Z, -1.0)), vec![reversed(&[low]), vec![wide]]);
    maker.face("narrow", plane(at(1.0), Z), vec![vec![high], reversed(&[narrow])]);
    maker.body("rings", BodyKind::Sheet, &[]);
    let area = TAU + PI * (1.0 - 0.49) + PI * (1.0 - 0.04);
    maker.finish("rings", vec![shell(0.01); 3], Vec::new(), Some(area), 0.0, [2, 0, 0, 1])
}

/// Two plates side by side below a long one, so that one of its sides has two edges
fn panels() -> SheetSample {
    let mut maker = Maker::default();
    let at = |x: f64, y: f64| [x, y, 0.0];
    maker.flat("left", &[at(0.0, 0.0), at(0.35, 0.0), at(0.35, 0.5), at(0.0, 0.5)], Vec::new());
    maker.flat("right", &[at(0.35, 0.0), at(1.0, 0.0), at(1.0, 0.5), at(0.35, 0.5)], Vec::new());
    maker.flat("above", &[at(0.0, 0.5), at(0.35, 0.5), at(1.0, 0.5), at(1.0, 1.0), at(0.0, 1.0)], Vec::new());
    maker.body("panels", BodyKind::Sheet, &[]);
    maker.finish("panels", vec![shell(0.01); 3], Vec::new(), Some(1.0), 0.0, [7, 0, 0, 1])
}

pub fn sheets() -> Vec<SheetSample> {
    vec![
        stiffened(), crossed(), nozzle(false), nozzle(true), skirt(), whole_ball(), hat(), chest(), sail(), table(), mast(),
        slice("plane stress", Section::PlaneStress { thickness: 0.1 }), slice("plane strain", Section::PlaneStrain { thickness: 1.0 }),
        slice("axisymmetric", Section::Axisymmetric), blade(), rings(), panels(),
    ]
}
