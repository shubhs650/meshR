//! crates: arena fault geom_api geom_shape geom_model prep partition assembly mesh_core mesh_surface survey mesh_hex pipeline checked meshcheck model_samples step_samples
//! build: release
//! Outlines within the sides of a sweep, as where bosses and pipes stand on them: how many elements that gives, how good these are, and what is refused.

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use arena::Id;
use assembly::{share, tolerance_of};
use checked::{Checked, Trouble, mesh_checked};
use geom_api::vector::{Vector, add, distance, scale};
use geom_api::{BodyKind, Face, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use mesh_core::Mesh;
use mesh_hex::{NOT_SWEPT, OUTLINE_WITHOUT_ROOM, Steps, Sweep, sweep};
use model_samples::{Maker, Step, X, Z, ball, bar, changed, cylinder, place, plane, reversed, together, volume};
use partition::{WORK, cut_corners};
use pipeline::{Filling, Order, Request};
use prep::Work;
use step_samples::Random;
use survey::Wishes;

/// An outline around the middle of its print, counterclockwise as seen from outside: along the side, and up
#[derive(Clone, Debug)]
enum Shape {
    Lines(Vec<[f64; 2]>),
    /// A circle with a radius in this many parts, of which the first begins at an angle. With none, it closes at a vertex.
    Round(f64, usize, f64),
}

use Shape::{Lines, Round};

/// What is within the last outline
#[derive(Clone, Copy, Debug, PartialEq)]
enum Inside {
    Flat,
    /// Two faces beside each other
    Halves,
    /// A pit as deep as this
    Pit(f64),
    /// A part of a ball with this radius, which stands out a little
    Bump(f64),
}

/// Outlines on a side, each within the one before
#[derive(Clone)]
struct Print {
    side: usize,
    at: [f64; 2],
    shapes: Vec<Shape>,
    inside: Inside,
    /// Whether the normals of the faces within point into the solid
    is_turned: bool,
}

/// A box with a hole through it from below, and outlines on its sides. The first side is in front, and the others follow counterclockwise as seen from above.
#[derive(Clone)]
struct Block {
    name: &'static str,
    size: Vector,
    /// Where the hole is, and its radius
    hole: Option<([f64; 2], f64)>,
    prints: Vec<Print>,
    /// Whether the normals of its sides point into the solid
    is_turned: bool,
}

fn rectangle(wide: f64, high: f64) -> Shape {
    let [x, y] = [wide / 2.0, high / 2.0];
    Lines(vec![[-x, -y], [x, -y], [x, y], [-x, y]])
}

/// A polygon with all corners on a circle
fn even(corners: usize, radius: f64, from: f64) -> Shape {
    Lines((0..corners).map(|k| {
        let angle = from + TAU * k as f64 / corners as f64;
        [radius * angle.cos(), radius * angle.sin()]
    }).collect())
}

fn circle(radius: f64) -> Shape {
    Round(radius, 0, 0.0)
}

fn print(side: usize, at: [f64; 2], shapes: &[Shape]) -> Print {
    Print { side, at, shapes: shapes.to_vec(), inside: Inside::Flat, is_turned: false }
}

fn block(name: &'static str, prints: Vec<Print>) -> Block {
    Block { name, size: [6.0, 5.0, 4.0], hole: Some(([3.0, 2.5], 0.8)), prints, is_turned: false }
}

impl Block {
    /// Where a side begins and ends, and its direction to the right and to the outside
    fn side(&self, side: usize) -> ([Vector; 2], Vector, Vector) {
        let [a, b, _] = self.size;
        let around = [[0.0, 0.0, 0.0], [a, 0.0, 0.0], [a, b, 0.0], [0.0, b, 0.0]];
        let along = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]][side];
        ([around[side], around[(side + 1) % 4]], along, [along[1], -along[0], 0.0])
    }

    fn model(&self) -> Model {
        let mut maker = Maker::default();
        self.add(&mut maker);
        maker.finished(self.name)
    }

    fn add(&self, maker: &mut Maker) {
        let [a, b, c] = self.size;
        let up = |at: Vector, by: f64| add(at, [0.0, 0.0, by]);
        let rims = self.hole.map(|([x, y], radius)| [0.0, c].map(|z| maker.circle([x, y, z], Z, radius)));
        maker.flat("below", &[[0.0, 0.0, 0.0], [0.0, b, 0.0], [a, b, 0.0], [a, 0.0, 0.0]], rims.iter().map(|rims| vec![rims[0]]).collect());
        maker.flat("above", &[[0.0, 0.0, c], [a, 0.0, c], [a, b, c], [0.0, b, c]], rims.iter().map(|rims| reversed(&[rims[1]])).collect());
        let mut inwards = Vec::new();
        if let (Some(([x, y], radius)), Some(rims)) = (self.hole, rims) {
            inwards.push(maker.face("hole", cylinder([x, y, 0.0], Z, radius), vec![vec![rims[0]], reversed(&[rims[1]])]));
        }
        let mut others = Vec::new();
        for side in 0..4 {
            let (ends, along, out) = self.side(side);
            let mut loops = Vec::new();
            for (number, print) in self.prints.iter().enumerate().filter(|own| own.1.side == side) {
                let centre = up(add(ends[0], scale(along, print.at[0])), print.at[1]);
                let at = |[right, high]: [f64; 2]| up(add(centre, scale(along, right)), high);
                let rings: Vec<Vec<Step>> = print.shapes.iter().map(|shape| match shape {
                    Lines(corners) => (0..corners.len()).map(|k| maker.line(at(corners[k]), at(corners[(k + 1) % corners.len()]))).collect(),
                    Round(radius, 0, _) => vec![maker.circle_from(centre, out, along, *radius)],
                    Round(radius, parts, from) => {
                        let ends: Vec<Vector> = (0..*parts).map(|k| {
                            let angle = from + TAU * k as f64 / *parts as f64;
                            at([radius * angle.cos(), radius * angle.sin()])
                        }).collect();
                        (0..*parts).map(|k| maker.arc(centre, out, ends[k], ends[(k + 1) % parts])).collect()
                    }
                }).collect();
                loops.push(reversed(&rings[0]));
                let sign = if print.is_turned { -1.0 } else { 1.0 };
                for (k, ring) in rings.iter().enumerate().take(rings.len() - 1) {
                    let mut own = vec![ring.clone(), reversed(&rings[k + 1])];
                    if print.is_turned {
                        own = own.iter().map(|ring| reversed(ring)).collect();
                    }
                    let face = maker.face(&format!("print {} ring {}", number, k), plane(centre, scale(out, sign)), own);
                    inwards.extend(print.is_turned.then_some(face));
                }
                let last = &rings[rings.len() - 1];
                match (print.inside, &print.shapes[rings.len() - 1]) {
                    (Inside::Flat, _) => {
                        let own = if print.is_turned { reversed(last) } else { last.clone() };
                        let face = maker.face(&format!("print {}", number), plane(centre, scale(out, sign)), vec![own]);
                        inwards.extend(print.is_turned.then_some(face));
                    }
                    (Inside::Bump(large), Round(radius, ..)) => {
                        let foot = add(centre, scale(out, -(large * large - radius * radius).sqrt()));
                        maker.face(&format!("print {}", number), ball(foot, out, large), vec![last.clone()]);
                    }
                    // The first and the fourth of six corners are across from each other.
                    (Inside::Halves, Lines(corners)) => {
                        for own in [[0, 1, 2, 3], [3, 4, 5, 0]] {
                            others.push((format!("half {:?}", own), own.map(|k| at(corners[k])).to_vec()));
                        }
                    }
                    (Inside::Pit(deep), Lines(corners)) => {
                        let far = |k: usize| add(at(corners[k % corners.len()]), scale(out, -deep));
                        others.push((String::from("the ground of a pit"), (0..corners.len()).map(far).collect()));
                        others.extend((0..corners.len()).map(|k| (format!("wall {} of a pit", k), vec![at(corners[k]), at(corners[(k + 1) % corners.len()]), far(k + 1), far(k)])));
                    }
                    (inside, shape) => panic!("{:?} doesn't go with {:?}", inside, shape),
                }
            }
            let mut corners = vec![ends[0], ends[1], up(ends[1], c), up(ends[0], c)];
            if self.is_turned {
                corners.reverse();
                loops = loops.iter().map(|ring| reversed(ring)).collect();
            }
            let face = maker.flat(&format!("side {}", side), &corners, loops);
            inwards.extend(self.is_turned.then_some(face));
        }
        others.iter().for_each(|(name, corners)| { maker.flat(name, corners, Vec::new()); });
        maker.body(self.name, BodyKind::Solid, &inwards);
    }
}

fn mesh(what: &str, model: &Model, size: f64, order: Order) -> Checked {
    let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
    mesh_checked(model, &request).unwrap_or_else(|trouble| panic!("{} with size {} and order {:?}: {}", what, size, order, trouble))
}

fn found(block: &Block, size: f64) -> Sweep {
    sweep(&block.model(), Id::new(0), size, Steps::Any).unwrap_or_else(|why| panic!("{}: {}", block.name, why))
}

/// The face of a model with this name
fn named(model: &Model, name: &str) -> Id<Face> {
    let faces = &model.topology().faces;
    faces.ids().find(|&face| faces[face].name == name).unwrap_or_else(|| panic!("there is no face {}", name))
}

fn cells(mesh: &Mesh, face: Id<Face>) -> usize {
    mesh.facets.iter().filter(|facet| facet.face == face.number()).count()
}

/// How many segments a loop of a face has
fn around(model: &Model, mesh: &Mesh, face: Id<Face>, ring: usize) -> usize {
    let edges: BTreeSet<u32> = model.topology().faces[face].loops[ring].edges.iter().map(|step| step.edge.number()).collect();
    mesh.segments.iter().filter(|segment| edges.contains(&segment.edge)).count()
}

/// How many segments the edge between two points has
fn upright(model: &Model, mesh: &Mesh, ends: [Vector; 2]) -> usize {
    let topology = model.topology();
    let is_it = |edge: &Id<geom_api::Edge>| topology.edges[*edge].ends.is_some_and(|own| {
        let own = own.map(|end| topology.vertices[end].point);
        [own, [own[1], own[0]]].iter().any(|own| distance(own[0], ends[0]) + distance(own[1], ends[1]) < 1e-9)
    });
    let edge = topology.edges.ids().find(is_it).expect("there is an edge between these points");
    mesh.segments.iter().filter(|segment| segment.edge == edge.number()).count()
}

/// The numbers that a print leads to: the segments around it, the layers of its cap, and the cells of the block within
fn parts(model: &Model, mesh: &Mesh, print: &Print, number: usize) -> [usize; 3] {
    let inside = named(model, &format!("print {}", number));
    let rings: Vec<Id<Face>> = (1..print.shapes.len()).map(|k| named(model, &format!("print {} ring {}", number, k - 1))).collect();
    let around = around(model, mesh, rings.first().copied().unwrap_or(inside), 0);
    let mut rows = 0;
    for &ring in &rings {
        let own = cells(mesh, ring);
        assert!(own > 0 && own % around == 0, "{} cells in rings of {}", own, around);
        rows += own / around;
    }
    // Four sides that a net fits are the block itself, and in others a ring is around it.
    let is_net = matches!(&print.shapes[rings.len()], Lines(corners) if corners.len() == 4);
    let ring = if is_net { 0 } else { around };
    [around, rows + if is_net { 0 } else { 1 }, cells(mesh, inside) - ring]
}

/// As many as the cells above in each layer. A cap is a layer on all sides of the block but the one in front, and there it has as many cells as there are around it.
/// That holds if two cells above meet at each node at their edge. Where there are three, the one between them belongs to the block too, and there are more.
fn expected(block: &Block, model: &Model, mesh: &Mesh) -> usize {
    let layers = upright(model, mesh, [[0.0; 3], [0.0, 0.0, block.size[2]]]);
    let caps: usize = block.prints.iter().enumerate().map(|(number, print)| {
        let [around, layers, within] = parts(model, mesh, print, number);
        layers * (within + around)
    }).sum();
    cells(mesh, named(model, "above")) * layers + caps
}

/// Boxes with rectangles whose corners are at whole numbers, so that all elements of size 1 are cubes
fn cubes() -> usize {
    let mut count = 0;
    let one = print(0, [2.0, 1.5], &[rectangle(2.0, 1.0)]);
    let two = Print { is_turned: true, ..print(1, [2.5, 2.0], &[rectangle(3.0, 2.0)]) };
    let beside = print(0, [4.5, 2.0], &[rectangle(1.0, 2.0)]);
    for (name, size, prints) in [
        ("one", [4.0, 3.0, 3.0], vec![one.clone()]), ("two", [4.0, 5.0, 4.0], vec![one.clone(), two.clone()]), ("three", [6.0, 5.0, 4.0], vec![one, beside, two]),
    ] {
        let own = Block { name, size, prints, hole: None, is_turned: false };
        let model = own.model();
        let elements = (size[0] * size[1] * size[2]).round() as usize;
        assert!((volume(&model) - elements as f64).abs() < 1e-9, "{} isn't the solid that it should be", name);
        assert!(found(&own, 1.0).grafts.len() == own.prints.len() || name != "one", "{} is swept past its outline", name);
        for order in [Order::First, Order::Second] {
            let checked = mesh(name, &model, 1.0, order);
            let made = &checked.made.mesh;
            assert_eq!(made.element_count(), elements, "elements of {}", name);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > 1.0 - 1e-6 && quality.aspect.value < 1.0 + 1e-6, "{} has elements that aren't cubes", name);
            for face in model.topology().faces.ids() {
                let area = model.area(face).value.round() as usize;
                assert_eq!(cells(made, face), area, "cells of {} of {}", model.topology().faces[face].name, name);
            }
            count += 1;
        }
    }
    count
}

/// Outlines of all kinds, with the least scaled Jacobian that their elements may have
fn blocks() -> Vec<(Block, f64)> {
    let middle = [3.0, 2.0];
    let l_shape = Lines(vec![[-1.2, -1.2], [1.2, -1.2], [1.2, -0.2], [0.0, -0.2], [0.0, 1.2], [-1.2, 1.2]]);
    vec![
        (block("boss", vec![print(0, middle, &[circle(1.0)])]), 0.3),
        (block("boss with turned normals", vec![Print { is_turned: true, ..print(1, [2.5, 2.0], &[circle(1.0)]) }]), 0.3),
        (Block { is_turned: true, ..block("boss on a side with turned normals", vec![print(0, middle, &[circle(1.3)])]) }, 0.3),
        (block("circle in five parts", vec![print(2, middle, &[Round(1.0, 5, 0.3)])]), 0.25),
        (block("boss near an edge", vec![print(0, [3.0, 1.23], &[circle(1.2)])]), 0.25),
        (block("two bosses", vec![print(0, [1.5, 2.0], &[circle(0.9)]), print(0, [4.4, 1.8], &[circle(1.1)])]), 0.25),
        (block("three sides", vec![print(0, middle, &[circle(1.0)]), print(1, [2.5, 1.7], &[even(6, 1.0, 0.0)]), print(2, middle, &[rectangle(2.0, 1.5)])]), 0.25),
        (block("triangle", vec![print(0, middle, &[even(3, 1.3, 0.3)])]), 0.12),
        (block("turned square", vec![print(0, middle, &[even(4, 1.3, 0.0)])]), 0.2),
        (block("L", vec![print(0, middle, &[l_shape])]), 0.15),
        (block("pipe", vec![print(0, middle, &[circle(1.4), circle(0.9)])]), 0.25),
        (block("pipe with turned normals", vec![Print { is_turned: true, ..print(3, [2.5, 2.0], &[circle(1.5), circle(1.0)]) }]), 0.25),
        (block("three circles", vec![print(0, middle, &[circle(1.6), circle(1.1), circle(0.5)])]), 0.25),
        (block("square pipe", vec![print(0, middle, &[rectangle(2.8, 2.8), rectangle(1.8, 1.8)])]), 0.25),
        (block("round hole in a square", vec![print(0, middle, &[rectangle(2.8, 2.8), Round(0.9, 4, PI / 4.0)])]), 0.15),
    ]
}

/// Without a hole, the cells above are in rows, and all elements can be counted. The outline on another side leaves one direction to sweep them.
fn counted() -> usize {
    let mut count = 0;
    for (own, _) in blocks() {
        let mut prints = own.prints.clone();
        let is_free = |side: usize| own.prints.iter().all(|print| print.side % 2 != side);
        prints.extend((0..2).filter(|&side| is_free(side)).map(|side| print(side, [2.5, 2.2], &[circle(0.9)])));
        let own = Block { hole: None, prints, ..own };
        let model = own.model();
        for (size, order) in [(1.1, Order::First), (0.6, Order::Second), (0.37, Order::First)] {
            let checked = mesh(own.name, &model, size, order);
            let made = &checked.made.mesh;
            assert_eq!(made.element_count(), expected(&own, &model, made), "elements of {} with size {}", own.name, size);
            let expected = checked.made.estimate / made.element_count() as f64;
            assert!((0.99..1.01).contains(&expected), "{} with size {} was expected to have {} times as many elements", own.name, size, expected);
            count += 1;
        }
    }
    count
}

/// Around a hole, in several sizes and both orders
fn sizes() -> usize {
    let mut count = 0;
    for (own, least) in blocks() {
        let model = own.model();
        let strain = found(&own, 0.5).strain;
        assert!(strain <= 1.0, "{} has a strain of {}", own.name, strain);
        for (size, order) in [(1.2, Order::First), (0.8, Order::Second), (0.5, Order::First), (0.5, Order::Second), (0.33, Order::First)] {
            let checked = mesh(own.name, &model, size, order);
            let made = &checked.made.mesh;
            assert!(made.element_count() >= expected(&own, &model, made), "elements of {} with size {}", own.name, size);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > least, "{} with size {} and order {:?} has a scaled Jacobian of {}", own.name, size, order, quality.scaled_jacobian.value);
            let expected = checked.made.estimate / made.element_count() as f64;
            assert!((0.6..1.5).contains(&expected), "{} with size {} was expected to have {} times as many elements", own.name, size, expected);
            // Only the hole through it is round, whose rows are straight.
            let measure = &checked.accepted.measures[0];
            let off = measure.of_mesh / measure.of_geometry - 1.0;
            assert!(off.abs() < if order == Order::Second { 2e-4 } else { 0.02 }, "{} with size {}: the volume is off by {}", own.name, size, off);
            count += 1;
        }
    }
    count
}

/// Outlines on both sides of a plate with one element through it get one cap around the block that leads from one to the other.
fn through() -> usize {
    let plate = |name: &'static str, prints: Vec<Print>| Block { name, size: [6.0, 1.0, 4.0], hole: Some(([0.6, 0.5], 0.2)), prints, is_turned: false };
    let on = |side: usize, shapes: &[Shape]| print(side, [if side == 0 { 3.5 } else { 2.5 }, 2.0], shapes);
    let both = plate("boss on both sides", vec![on(0, &[circle(1.2)]), on(2, &[circle(1.2)])]);
    let model = both.model();
    let checked = mesh(both.name, &model, 1.0, Order::First);
    let made = &checked.made.mesh;
    let [one, other] = [0, 1].map(|number| parts(&model, made, &both.prints[number], number));
    assert!(one == other && one[1] == 1, "{:?} and {:?}", one, other);
    let layers = upright(&model, made, [[0.0; 3], [0.0, 0.0, 4.0]]);
    // With a cap of its own on each side, there would be as many elements again below each block.
    let more = made.element_count().checked_sub(cells(made, named(&model, "above")) * layers + one[0]);
    assert!(more.is_some_and(|more| more < one[0] + 2 * one[2]), "{} elements more than expected in {}", more.map_or(-1.0, |more| more as f64), both.name);

    // A pipe needs a layer more than what is opposite.
    let pipe = plate("a pipe opposite a boss", vec![on(0, &[circle(1.4), circle(0.9)]), on(2, &[circle(0.9)])]);
    let request = Request { filling: Filling::Hexes, ..Request::with(Wishes::new(1.0)) };
    match mesh_checked(&pipe.model(), &request) {
        Err(Trouble::Fault(fault)) if fault.reason == OUTLINE_WITHOUT_ROOM => {}
        Err(why) => panic!("{}: {}", pipe.name, why),
        Ok(_) => panic!("{}: there is a mesh", pipe.name),
    }
    2
}

/// A round shaft with a hole, and a part of its side that four edges go around. No edge leads up the side, so the rows there have to follow the outline.
fn on_shaft() -> usize {
    let (radius, height, half, [low, high]) = (3.0, 4.0, 0.4f64, [1.1, 2.7]);
    let mut maker = Maker::default();
    let rims = [0.0, height].map(|z| [radius, 1.0].map(|radius| maker.circle_from([0.0, 0.0, z], Z, [0.0, 1.0, 0.0], radius)));
    let corners = [[-half, low], [half, low], [half, high], [-half, high]].map(|[angle, z]| [radius * angle.cos(), radius * angle.sin(), z]);
    let arcs = [(0, 1), (3, 2)].map(|(from, to)| maker.arc([0.0, 0.0, corners[from][2]], Z, corners[from], corners[to]));
    let outline = vec![arcs[0], maker.line(corners[1], corners[2]), reversed(&[arcs[1]])[0], maker.line(corners[3], corners[0])];
    maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&[rims[0][0]]), vec![rims[0][1]]]);
    maker.face("above", plane([0.0, 0.0, height], Z), vec![vec![rims[1][0]], reversed(&[rims[1][1]])]);
    maker.face("side", cylinder([0.0; 3], Z, radius), vec![vec![rims[0][0]], reversed(&[rims[1][0]]), reversed(&outline)]);
    maker.face("print 0", cylinder([0.0; 3], Z, radius), vec![outline]);
    let hole = maker.face("hole", cylinder([0.0; 3], Z, 1.0), vec![vec![rims[0][1]], reversed(&[rims[1][1]])]);
    maker.body("shaft", BodyKind::Solid, &[hole]);
    let model = maker.finished("shaft");
    let mut count = 0;
    for (size, order) in [(1.0, Order::First), (0.6, Order::Second), (0.4, Order::First)] {
        let checked = mesh("shaft", &model, size, order);
        let made = &checked.made.mesh;
        let [above, side, within, hole] = ["above", "side", "print 0", "hole"].map(|name| cells(made, named(&model, name)));
        let ring = around(&model, made, named(&model, "above"), 0);
        let layers = (side + within) / ring;
        // The outline is a part of the net, which needs no cap.
        assert!(layers * ring == side + within && hole % layers == 0 && made.element_count() == above * layers, "{} elements with {} cells above in {} layers", made.element_count(), above, layers);
        let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
        assert!(quality.scaled_jacobian.value > 0.4, "the shaft has a scaled Jacobian of {}", quality.scaled_jacobian.value);
        count += 1;
    }
    count
}

/// A side whose edge goes on smoothly at two of its corners, from a straight end into an arc. The cells there are nearly flat, whatever is within the side.
fn smooth_corners() -> usize {
    let mut maker = Maker::default();
    let [wide, high, deep] = [4.0, 2.0, 3.0];
    // The arc leans out by a tiny bit, as it does in files after rounding, so the corner has a little more than 180 degrees.
    let centre = |z: f64| [wide / 2.0, high + 2e-7, z];
    let ground = [[0.0, 0.0], [wide, 0.0], [wide, high], [0.0, high]];
    let rings = [0.0, deep].map(|z| {
        let [a, b, c, d] = ground.map(|[x, y]| [x, y, z]);
        [maker.line(a, b), maker.line(b, c), maker.arc(centre(z), Z, c, d), maker.line(d, a)]
    });
    let up: Vec<Step> = ground.iter().map(|&[x, y]| maker.line([x, y, 0.0], [x, y, deep])).collect();
    let print = maker.circle([wide / 2.0, 1.8, deep], Z, 0.9);
    maker.face("back", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&rings[0])]);
    maker.face("front", plane([0.0, 0.0, deep], Z), vec![rings[1].to_vec(), reversed(&[print])]);
    maker.face("print 0", plane([0.0, 0.0, deep], Z), vec![vec![print]]);
    for (k, normal) in [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]].into_iter().enumerate() {
        let surface = if k == 2 { cylinder(centre(0.0), Z, wide / 2.0) } else { plane([ground[k][0], ground[k][1], 0.0], normal) };
        let next = (k + 1) % 4;
        maker.face(&format!("side {}", k), surface, vec![vec![rings[0][k], up[next], reversed(&[rings[1][k]])[0], reversed(&[up[k]])[0]]]);
    }
    maker.body("loaf", BodyKind::Solid, &[]);
    let model = maker.finished("loaf");
    let found = sweep(&model, Id::new(0), 0.8, Steps::Any).unwrap_or_else(|why| panic!("a loaf: {}", why));
    assert_eq!(found.grafts.len(), 1, "the outline is within a side");
    for order in [Order::First, Order::Second] {
        mesh("a loaf", &model, 0.8, order);
    }
    2
}

/// A pipe along z whose outside is a square or a circle
fn pipe(name: &str, outside: &Shape, inner: f64, height: f64) -> Model {
    let mut maker = Maker::default();
    let holes = [0.0, height].map(|z| maker.circle([0.0, 0.0, z], Z, inner));
    let outer = [0.0, height].map(|z| match outside {
        Lines(corners) => (0..corners.len()).map(|k| [corners[k], corners[(k + 1) % corners.len()]].map(|[x, y]| [x, y, z])).map(|[a, b]| maker.line(a, b)).collect(),
        Round(radius, ..) => vec![maker.circle([0.0, 0.0, z], Z, *radius)],
    });
    maker.face("foot", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&outer[0]), vec![holes[0]]]);
    maker.face("top", plane([0.0, 0.0, height], Z), vec![outer[1].clone(), reversed(&[holes[1]])]);
    match outside {
        Lines(corners) => (0..corners.len()).for_each(|k| {
            let [a, b] = [corners[k], corners[(k + 1) % corners.len()]];
            maker.flat("outside", &[[a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], height], [a[0], a[1], height]], Vec::new());
        }),
        Round(radius, ..) => {
            maker.face("outside", cylinder([0.0; 3], Z, *radius), vec![outer[0].clone(), reversed(&outer[1])]);
        }
    }
    let within = maker.face("within", cylinder([0.0; 3], Z, inner), vec![vec![holes[0]], reversed(&[holes[1]])]);
    maker.body(name, BodyKind::Solid, &[within]);
    maker.finished(name)
}

/// A place at a point, with y as the way up
fn lying(foot: Vector) -> Place {
    Place::along(foot, [0.0, 1.0, 0.0], X).expect("a place")
}

/// Bars and pipes that end on blocks at both ends, whose faces are shared. The cells of one end lead to the other one, so that both blocks have the same ones within the outline.
fn bars() -> usize {
    let mut count = 0;
    for (name, radii, is_far) in [("bar", vec![1.0], false), ("pipe", vec![1.3, 0.9], false), ("pipe that is thick", vec![1.5, 0.6], true)] {
        let plain = |name: &'static str| block(name, Vec::new()).model();
        let far = if is_far { 6.0 } else { 7.0 };
        let mut models = vec![plain("one"), changed(&plain("other"), &Place::at([0.5, far, 0.2]), 1.0, 3)];
        let own = if let [outer, inner] = radii[..] { pipe(name, &circle(outer), inner, far - 5.0) } else { bar(name, [0.0; 3], radii[0], far - 5.0) };
        models.push(changed(&own, &lying([3.2, 5.0, 2.1]), 1.0, 5));
        let mut work = Work::new(together(&models), Vec::new());
        let tolerance = tolerance_of(work.model());
        share(&mut work, &[0, 1, 2], tolerance).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        let model = work.model();
        let draft = model.draft();
        let common: Vec<Id<Face>> = model.topology().faces.ids().filter(|face| draft.sides(face.index()).len() == 2).collect();
        assert_eq!(common.len(), 2, "faces that belong to the {} and a block", name);
        for (size, order) in [(0.9, Order::First), (0.5, Order::Second), (0.4, Order::First)] {
            let checked = mesh(name, model, size, order);
            let made = &checked.made.mesh;
            let [one, other] = [0, 1].map(|k| cells(made, common[k]));
            let own: usize = made.blocks().iter().map(|block| (0..block.len()).filter(|&element| made.regions[block.region(element) as usize].body == 2).count()).sum();
            assert!(one == other && own % one == 0, "the {} has {} elements between {} and {} cells", name, own, one, other);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > 0.2, "the {} with size {} has a scaled Jacobian of {}", name, size, quality.scaled_jacobian.value);
            count += 1;
        }
    }
    count
}

/// Each has one thing that is bad about it, whose strain can be worked out by hand.
fn strains() -> usize {
    let of = |name: &'static str, at: [f64; 2], shapes: &[Shape], should: f64| {
        let strain = found(&block(name, vec![print(0, at, shapes)]), 0.5).strain;
        assert!((strain - should).abs() < 0.01 * should, "{}: a strain of {} and not {}", name, strain, should);
    };
    // Segments of 0.5 at 0.01 from the edge, where a hundredth of a segment is a strain of 1
    of("near an edge", [3.0, 1.01], &[circle(1.0)], 0.5);
    // At 1/8 of the way around, a segment of a small circle is less than that.
    of("small and near an edge", [3.0, 0.21], &[circle(0.2)], 0.01 * (TAU * 0.2 / 8.0) / 0.01);
    // 40 degrees are a strain of 1.
    let wide = 15.0f64.to_radians().tan();
    of("sharp", [3.0, 2.0], &[Lines(vec![[-1.5, 0.0], [0.0, -1.5 * wide], [1.5, 0.0], [0.0, 1.5 * wide]])], 40.0 / 30.0);
    // A cross whose arms are as long as wide: it is 12 of its widths around, and 0.27 times the root of that is the strain.
    let cross = [[-3, -1], [-1, -1], [-1, -3], [1, -3], [1, -1], [3, -1], [3, 1], [1, 1], [1, 3], [-1, 3], [-1, 1], [-3, 1]].map(|[x, y]| [0.5 * x as f64, 0.5 * y as f64]);
    of("cross", [3.0, 2.0], &[Lines(cross.to_vec())], 0.27 * 12.0f64.sqrt());
    let two = block("near each other", vec![print(0, [1.9, 2.0], &[circle(1.0)]), print(0, [3.908, 2.0], &[circle(1.0)])]);
    let strain = found(&two, 0.5).strain;
    assert!((strain - 0.005 / 0.008).abs() < 0.01, "{}: a strain of {}", two.name, strain);
    5
}

/// What isn't an outline within a side
fn refused() -> usize {
    let middle = [3.0, 2.0];
    let six = Lines(vec![[0.0, -1.0], [1.0, -1.0], [1.0, 1.0], [0.0, 1.0], [-1.0, 1.0], [-1.0, -1.0]]);
    let of = |name: &'static str, shape: Shape, inside: Inside| block(name, vec![Print { inside, ..print(0, middle, &[shape]) }]);
    let all = [
        of("a pit", rectangle(2.0, 2.0), Inside::Pit(0.5)),
        of("two faces within an outline", six, Inside::Halves),
        // It meets the side at half a degree, but is off it by 0.005.
        of("a flat bump", circle(1.0), Inside::Bump(100.0)),
    ];
    for own in &all {
        let model = own.model();
        let fault = sweep(&model, Id::new(0), 0.5, Steps::Any).map(|sweep| sweep.strain).expect_err(own.name);
        assert!(fault.reason == NOT_SWEPT, "{}: {}", own.name, fault);
    }
    // What two loops lack across from each other is only asked for if they are outlines. The search for cuts would try it at each step, for nothing.
    let lacks = |inside: Inside| {
        let own = block("a square one in a round one", vec![Print { inside, ..print(0, middle, &[circle(1.4), rectangle(1.2, 1.2)]) }]);
        pipeline::lacking(&own.model(), Id::new(0)).iter().filter(|lack| matches!(lack, pipeline::Lack::Vertices(_))).count()
    };
    assert_eq!([Inside::Flat, Inside::Pit(0.5)].map(lacks), [1, 0], "lists of vertices that are missing");
    // The same ones work if nothing is within them.
    assert!((volume(&of("no pit", rectangle(2.0, 2.0), Inside::Flat).model()) - volume(&all[0].model()) - 2.0).abs() < 1e-9);
    found(&of("no pit", rectangle(2.0, 2.0), Inside::Flat), 0.5);
    all.len()
}

/// Rings around a torus lie one within the other without an end. Each is on the surface of the first one, and none of them is an outline.
fn rounds() -> usize {
    let all = [2, 3, 5];
    for number in all {
        let mut maker = Maker::default();
        let circles: Vec<Step> = (0..number).map(|k| {
            let (sin, cos) = (0.3 + TAU * k as f64 / number as f64).sin_cos();
            maker.circle([2.0 * cos, 2.0 * sin, 0.0], [-sin, cos, 0.0], 0.5)
        }).collect();
        for k in 0..number {
            let surface = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major: 2.0, minor: 0.5 } });
            maker.face("ring", surface, vec![vec![circles[k]], reversed(&[circles[(k + 1) % number]])]);
        }
        maker.body("torus", BodyKind::Solid, &[]);
        let model = maker.finished("torus");
        assert!((volume(&model) - PI * PI).abs() < 1e-6, "the volume of a torus");
        // Of five rings, two could be the ends, but not good ones.
        assert!(sweep(&model, Id::new(0), 0.3, Steps::Any).map_or(true, |sweep| sweep.strain > 1.0), "a torus of {} rings has no good ends", number);
    }
    all.len()
}

/// A square pipe with a round hole on a side. The circle closes without a vertex, and needs four for the corners of the square. Then both can be paired.
fn completed() -> usize {
    let models = [block("block", Vec::new()).model(), changed(&pipe("pipe", &rectangle(2.8, 2.8), 0.9, 2.0), &lying([3.0, 5.0, 2.0]), 1.0, 1)];
    let mut work = Work::new(together(&models), Vec::new());
    let tolerance = tolerance_of(work.model());
    share(&mut work, &[0, 1], tolerance).unwrap_or_else(|fault| panic!("the pipe on a block: {}", fault));
    assert!(sweep(work.model(), Id::new(0), 0.5, Steps::Any).is_err(), "the outlines have no vertices across from each other");
    let judge = |model: &Model, body| pipeline::strain(model, body, 0.5, Steps::Any);
    let lacking = |model: &Model, body| pipeline::lacking(model, body).into_iter().map(|lack| match lack {
        pipeline::Lack::Vertices(list) => partition::Lack::Vertices(list.into_iter().map(|own| (own.edge, own.at)).collect()),
        pipeline::Lack::Lines(list) => partition::Lack::Lines(list.into_iter().map(|own| partition::Line { edge: own.edge, faces: own.faces, places: own.places }).collect()),
    }).collect();
    let before = work.model().topology().faces.len();
    cut_corners(&mut work, &[0, 1], &[&judge], &lacking, WORK, false).unwrap_or_else(|why| panic!("the pipe on a block: {}", why));
    let faces = &work.model().topology().faces;
    assert_eq!(faces.len(), before, "nothing is cut");
    let draft = work.model().draft();
    let common = faces.ids().find(|face| draft.sides(face.index()).len() == 2).expect("both have a face in common");
    let vertices: Vec<usize> = faces[common].loops.iter().map(|ring| ring.edges.len()).collect();
    assert_eq!(vertices, [4, 4], "vertices of both outlines");
    mesh("a square pipe on a block", work.model(), 0.5, Order::Second);
    1
}

/// Copies that are moved, turned, scaled and numbered in another way have as many elements, and about as good ones.
fn copies() -> usize {
    let mut random = Random(23);
    let mut count = 0;
    for (k, (own, least)) in blocks().into_iter().enumerate() {
        let model = own.model();
        let elements = mesh(own.name, &model, 0.6, Order::First).made.mesh.element_count();
        for (seed, size) in [(1, 1.0), (2, 1000.0), (3, 0.02)] {
            let copy = changed(&model, &random.place(), size, seed + 10 * k as u64);
            let checked = mesh(own.name, &copy, 0.6 * size, if seed % 2 == 0 { Order::First } else { Order::Second });
            let own_elements = checked.made.mesh.element_count();
            assert!(own_elements.abs_diff(elements) * 5 <= elements, "a copy of {} has {} elements in place of {}", own.name, own_elements, elements);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > least, "a copy of {} has a scaled Jacobian of {}", own.name, quality.scaled_jacobian.value);
            count += 1;
        }
    }
    count
}

fn main() {
    println!(
        "graft: ok, {} meshes of cubes, {} of 15 outlines with all elements counted, {} of them around a hole, {} through a plate, {} on a shaft, {} beside smooth corners, {} with bars and pipes, {} strains, {} refused, {} rounds, {} completed, {} copies",
        cubes(), counted(), sizes(), through(), on_shaft(), smooth_corners(), bars(), strains(), refused(), rounds(), completed(), copies()
    );
}
