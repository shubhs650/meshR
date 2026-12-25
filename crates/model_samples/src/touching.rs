//! Solids that touch, each with its own faces, edges and vertices, as in a file of an assembly

use std::f64::consts::PI;

use geom_api::BodyKind;
use geom_api::vector::{Vector, add};
use geom_model::{Draft, Model};
use geom_shape::{Basic, Kind, Place, Surface};

use crate::{Maker, Side, Z, ball, changed, cylinder, place, plane, reversed, scaled};

/// All bodies of some models as they are, with nothing in common
pub fn together(models: &[Model]) -> Model {
    let mut all = Draft::default();
    for model in models {
        let own = model.draft();
        let [vertices, edges, faces] = [all.vertices.len(), all.edges.len(), all.faces.len()];
        all.uncertainty = all.uncertainty.max(own.uncertainty);
        all.tolerance = all.tolerance.max(own.tolerance);
        all.vertices.extend(own.vertices.into_iter().map(|mut vertex| {
            vertex.from.clear();
            vertex
        }));
        all.edges.extend(own.edges.into_iter().map(|mut edge| {
            edge.ends = edge.ends.map(|end| end + vertices);
            edge.from.clear();
            edge
        }));
        all.faces.extend(own.faces.into_iter().map(|mut face| {
            face.loops.iter_mut().flatten().for_each(|step| step.0 += edges);
            face.inner.iter_mut().for_each(|vertex| *vertex += vertices);
            face.from.clear();
            face.known = None;
            face
        }));
        all.bodies.extend(own.bodies.into_iter().map(|mut body| {
            body.shells.iter_mut().flatten().for_each(|side| side.0 += faces);
            body.edges.iter_mut().for_each(|edge| *edge += edges);
            body.from.clear();
            body
        }));
    }
    all.finish().unwrap_or_else(|fault| panic!("bodies can't be put together: {}", fault)).model
}

/// One solid of its own
pub fn alone(name: &str, build: &dyn Fn(&mut Maker)) -> Model {
    let mut maker = Maker::default();
    build(&mut maker);
    maker.finished(name)
}

pub fn boxed(name: &str, boxes: &[[Vector; 2]]) -> Model {
    alone(name, &|maker| maker.boxes(name, boxes))
}

/// A round bar along z
pub fn bar(name: &str, foot: Vector, radius: f64, height: f64) -> Model {
    alone(name, &|maker| {
        let rings = [foot, add(foot, [0.0, 0.0, height])].map(|at| maker.circle(at, Z, radius));
        maker.face("below", plane(foot, [0.0, 0.0, -1.0]), vec![reversed(&[rings[0]])]);
        maker.face("above", plane(add(foot, [0.0, 0.0, height]), Z), vec![vec![rings[1]]]);
        maker.face("around", cylinder(foot, Z, radius), vec![vec![rings[0]], reversed(&[rings[1]])]);
        maker.body(name, BodyKind::Solid, &[]);
    })
}

/// The same with its side in two halves, as many programs write it
pub fn halved_bar(name: &str, foot: Vector, radius: f64, height: f64) -> Model {
    let whole = alone(name, &|maker| {
        let outline = [Side::Around([radius, 0.0, 0.0], [0.0; 3], true), Side::Around([-radius, 0.0, 0.0], [0.0; 3], true)];
        maker.prism(&outline, height);
        maker.body(name, BodyKind::Solid, &[]);
    });
    changed(&whole, &Place::at(foot), 1.0, 1)
}

/// A plate from 0 to its size with a round hole through it, whose wall is one face
pub fn holed(name: &str, size: Vector, centre: [f64; 2], radius: f64) -> Model {
    alone(name, &|maker| {
        let rings = [0.0, size[2]].map(|z| maker.circle([centre[0], centre[1], z], Z, radius));
        maker.block(size, [vec![vec![rings[0]]], vec![reversed(&[rings[1]])]]);
        let wall = maker.face("wall", cylinder([centre[0], centre[1], 0.0], Z, radius), vec![vec![rings[0]], reversed(&[rings[1]])]);
        maker.body(name, BodyKind::Solid, &[wall]);
    })
}

pub fn whole_ball(name: &str, centre: Vector, radius: f64) -> Model {
    alone(name, &|maker| {
        maker.face("ball", ball(centre, Z, radius), Vec::new());
        maker.body(name, BodyKind::Solid, &[]);
    })
}

/// A block with a hollow for a ball
pub fn hollowed(name: &str, size: Vector, centre: Vector, radius: f64) -> Model {
    alone(name, &|maker| {
        let count = maker.block(size, [Vec::new(), Vec::new()]).len();
        let hollow = maker.face("hollow", ball(centre, [0.6, 0.0, 0.8], radius), Vec::new());
        maker.shells(name, &[count, 1], &[hollow]);
    })
}

/// The face of a cone that stands on its tip on the z axis, up to a circle
fn funnel(maker: &mut Maker, top: f64, radius: f64, deep: f64) -> usize {
    let rim = maker.circle([0.0, 0.0, top], Z, radius);
    let surface = Surface::Basic(Basic { place: Place::at([0.0, 0.0, top]), kind: Kind::Cone { radius, slope: radius / deep } });
    maker.face("cone", surface, vec![reversed(&[rim])])
}

/// A round block with a pit whose bottom is the tip of a cone, and a plug that fills it
pub fn plugged() -> [Model; 2] {
    let block = alone("block", &|maker| {
        let [foot, top, rim] = [(0.0, 1.0), (1.0, 1.0), (1.0, 0.5)].map(|(z, radius)| maker.circle([0.0, 0.0, z], Z, radius));
        maker.face("foot", plane([0.0; 3], scaled(Z, -1.0)), vec![reversed(&[foot])]);
        maker.tube("side", [0.0; 3], Z, 1.0, [foot, top], Vec::new());
        maker.face("top", plane([0.0, 0.0, 1.0], Z), vec![vec![top], reversed(&[rim])]);
        let pit = funnel(maker, 1.0, 0.5, 0.6);
        maker.body("block", BodyKind::Solid, &[pit]);
    });
    let plug = alone("plug", &|maker| {
        funnel(maker, 1.0, 0.5, 0.6);
        let rim = maker.circle([0.0, 0.0, 1.0], Z, 0.5);
        maker.face("lid", plane([0.0, 0.0, 1.0], Z), vec![vec![rim]]);
        maker.body("plug", BodyKind::Solid, &[]);
    });
    [block, plug]
}

/// Bodies that touch, and what comes of it when they share faces
pub struct Touching {
    pub name: &'static str,
    pub model: Model,
    /// Between how many pairs of faces, and the area of all common parts
    pub contacts: usize,
    pub area: f64,
    /// Faces, edges and vertices afterwards. Closed edges have no vertex.
    pub counts: [usize; 3],
}

fn turned(model: Model, origin: Vector, z: Vector, x: Vector) -> Model {
    changed(&model, &place(origin, z, x), 1.0, 5)
}

/// Every kind of touch between simple solids. Counts and areas are worked out by hand.
pub fn touching() -> Vec<Touching> {
    let mut all = Vec::new();
    let mut add = |name, models: &[Model], contacts, area, counts| all.push(Touching { name, model: together(models), contacts, area, counts });
    let cube = |name: &str, at: Vector, size: Vector| boxed(name, &[[at, [at[0] + size[0], at[1] + size[1], at[2] + size[2]]]]);
    let base = cube("base", [0.0; 3], [2.0, 2.0, 1.0]);
    // 12 faces less one, 24 edges less four, 16 vertices less four
    add("two equal blocks", &[cube("a", [0.0; 3], [1.0; 3]), cube("b", [0.0, 0.0, 1.0], [1.0; 3])], 1, 1.0, [11, 20, 12]);
    // The base's top becomes two faces, and one of them is the pad's.
    add("a pad on a block", &[base.clone(), cube("pad", [0.5, 0.5, 1.0], [1.0, 1.0, 0.25])], 1, 1.0, [12, 24, 16]);
    add("a pad flush with one side", &[base.clone(), cube("pad", [0.0, 0.5, 1.0], [1.0, 1.0, 0.25])], 1, 1.0, [12, 25, 16]);
    add("a pad flush with a corner", &[base.clone(), cube("pad", [0.0, 0.0, 1.0], [1.0, 1.0, 0.25])], 1, 1.0, [12, 24, 15]);
    // Edges along x are cut at 0.5 and at 1, and their middle parts are common.
    add("blocks that are half on each other", &[cube("a", [0.0; 3], [1.0; 3]), cube("b", [0.5, 0.0, 1.0], [1.0; 3])], 1, 0.5, [13, 26, 16]);
    add("a corner on a corner", &[cube("a", [0.0; 3], [1.0; 3]), cube("b", [0.6, 0.7, 1.0], [1.0; 3])], 1, 0.12, [13, 28, 18]);
    add("two bars across", &[cube("a", [0.0, 1.0, 0.0], [3.0, 1.0, 0.5]), cube("b", [1.0, 0.0, 0.5], [1.0, 3.0, 0.5])], 1, 1.0, [15, 32, 20]);
    let diagonal = turned(cube("b", [-1.0, -1.0, 0.0], [2.0, 2.0, 1.0]), [1.0, 1.0, 1.0], Z, [1.0, 1.0, 0.0]);
    add("a square turned on a square", &[base.clone(), diagonal], 1, 8.0 * (2.0f64.sqrt() - 1.0), [19, 40, 24]);
    let round = PI * 0.25;
    add("a round pad", &[base.clone(), bar("pad", [1.0, 0.9, 1.0], 0.5, 0.3)], 1, round, [9, 14, 8]);
    add("a round pad in halves", &[base.clone(), halved_bar("pad", [1.0, 0.9, 1.0], 0.5, 0.3)], 1, round, [10, 18, 12]);
    // The circle and the base's edge cut each other at two places.
    add("a round pad half over an edge", &[base.clone(), bar("pad", [1.0, 0.0, 1.0], 0.5, 0.3)], 1, 0.5 * round, [10, 17, 10]);
    add("a round pad over an edge", &[base.clone(), bar("pad", [1.0, 0.3, 1.0], 0.5, 0.3)], 1, {
        let (r, d) = (0.5f64, 0.3f64);
        round - (r * r * (d / r).acos() - d * (r * r - d * d).sqrt())
    }, [10, 17, 10]);
    // It touches all four edges, and leaves four corners.
    add("a round pad as wide as the block", &[base.clone(), bar("pad", [1.0, 1.0, 1.0], 1.0, 0.3)], 1, PI, [12, 21, 12]);
    let plate = holed("plate", [2.0, 2.0, 0.5], [0.9, 1.0], 0.4);
    let wall = 2.0 * PI * 0.4 * 0.5;
    add("a pin through a plate", &[plate.clone(), bar("pin", [0.9, 1.0, -0.3], 0.4, 1.2)], 1, wall, [11, 16, 8]);
    add("a pin that fills a hole", &[plate.clone(), bar("pin", [0.9, 1.0, 0.0], 0.4, 0.5)], 1, wall, [9, 14, 8]);
    add("a pin that ends within a plate", &[plate.clone(), bar("pin", [0.9, 1.0, 0.2], 0.4, 1.0)], 1, 0.6 * wall, [11, 16, 8]);
    // The seams cut the hole's wall into halves.
    add("a pin in halves", &[plate.clone(), halved_bar("pin", [0.9, 1.0, 0.0], 0.4, 0.5)], 2, wall, [10, 18, 12]);
    add("a pin in halves through a plate", &[plate.clone(), halved_bar("pin", [0.9, 1.0, -0.3], 0.4, 1.2)], 2, wall, [14, 26, 16]);
    add("a collar on a pipe", &[
        alone("pipe", &|maker| maker.hoop("pipe", &[[0.9, 0.0], [1.0, 0.0], [1.0, 2.0], [0.9, 2.0]])),
        alone("collar", &|maker| maker.hoop("collar", &[[1.0, 0.5], [1.3, 0.5], [1.3, 0.8], [1.0, 0.8]])),
    ], 1, 2.0 * PI * 0.3, [9, 8, 0]);
    add("a ring on a ring", &[
        alone("flange", &|maker| maker.hoop("flange", &[[0.5, 0.0], [1.0, 0.0], [1.0, 0.2], [0.5, 0.2]])),
        alone("gasket", &|maker| maker.hoop("gasket", &[[0.6, 0.2], [1.2, 0.2], [1.2, 0.3], [0.6, 0.3]])),
    ], 1, PI * (1.0 - 0.36), [9, 8, 0]);
    add("a ball in a hollow", &[hollowed("block", [2.0, 2.0, 2.0], [1.0, 1.1, 0.9], 0.5), whole_ball("ball", [1.0, 1.1, 0.9], 0.5)], 1, PI, [7, 12, 8]);
    let slant = (0.25f64 + 0.36).sqrt();
    add("a cone in its pit", &plugged(), 1, PI * 0.5 * slant, [5, 3, 1]);
    add("a block in a corner", &[
        boxed("corner", &[[[0.0; 3], [2.0, 1.0, 0.2]], [[0.0, 0.0, 0.2], [0.2, 1.0, 1.0]]]),
        cube("block", [0.2, 0.0, 0.2], [0.5, 1.0, 0.5]),
    ], 2, 0.5 + 0.5, [14, 29, 18]);
    let slab = cube("slab", [0.0; 3], [2.0, 1.0, 1.0]);
    add("two blocks on a slab that touch each other", &[slab.clone(), cube("b", [0.0, 0.0, 1.0], [1.0; 3]), cube("c", [1.0, 0.0, 1.0], [1.0; 3])], 3, 3.0, [16, 28, 16]);
    add("two blocks apart on a slab", &[slab.clone(), cube("b", [0.0, 0.0, 1.0], [0.5, 1.0, 1.0]), cube("c", [1.2, 0.0, 1.0], [0.8, 1.0, 1.0])], 2, 1.3, [18, 34, 20]);
    add("a slab between two blocks", &[slab.clone(), cube("b", [0.0, 0.0, 1.0], [2.0, 1.0, 1.0]), cube("c", [0.5, 0.2, -1.0], [1.0, 0.6, 1.0])], 2, 2.6, [17, 32, 20]);
    // The line between the upper ones crosses the slab's edge, where none of the three has a corner.
    add("two blocks that go over the edge of a slab", &[slab.clone(), cube("b", [0.0, 0.0, 1.0], [1.0, 2.0, 1.0]), cube("c", [1.0, 0.0, 1.0], [1.0, 2.0, 1.0])], 3, 4.0, [18, 33, 19]);
    add("four blocks around an edge", &[cube("a", [0.0; 3], [1.0; 3]), cube("b", [1.0, 0.0, 0.0], [1.0; 3]), cube("c", [0.0, 1.0, 0.0], [1.0; 3]), cube("d", [1.0, 1.0, 0.0], [1.0; 3])], 4, 4.0, [20, 33, 18]);
    all
}
