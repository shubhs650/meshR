//! Sheets and wires that end on other bodies

use std::f64::consts::PI;

use geom_api::BodyKind;
use geom_api::vector::Vector;
use geom_model::Model;
use geom_shape::Place;
use mesh_core::{Profile, Section};

use crate::{Maker, Side, X, Y, Z, alone, boxed, changed, holed, reversed, together};

/// A model with ends, and what is known of them
pub struct Standing {
    pub name: &'static str,
    pub model: Model,
    /// For the sheets and wires, by the names of their bodies
    pub sections: Vec<(&'static str, Section)>,
    /// How many ends rest on something, and how many of those cover it from edge to edge
    pub ends: usize,
    pub flush: usize,
    /// How many faces hold ends
    pub floors: usize,
    /// How far the furthest end is from what it rests on
    pub away: f64,
    /// Of all solids, sheets and wires: volume, area and length
    pub sizes: [f64; 3],
}

pub fn wall(thickness: f64) -> Section {
    Section::Shell { thickness, offset: 0.0 }
}

pub fn tube_beam(radius: f64, direction: Vector) -> Section {
    Section::Beam { profile: Profile::Pipe { radius, wall: 0.1 * radius }, direction, offset: [0.0; 2] }
}

fn square_bar(size: f64, direction: Vector) -> Section {
    Section::Beam { profile: Profile::Rectangle { width: size, height: size }, direction, offset: [0.0; 2] }
}

pub fn line(name: &str, points: &[Vector]) -> Model {
    alone(name, &|maker| {
        let steps: Vec<(usize, bool)> = points.windows(2).map(|pair| maker.line(pair[0], pair[1])).collect();
        maker.wire(name, &steps);
    })
}

pub fn flat(name: &str, corners: &[Vector]) -> Model {
    alone(name, &|maker| {
        maker.flat(name, corners, Vec::new());
        maker.body(name, BodyKind::Sheet, &[]);
    })
}

/// A sheet around z between two heights
pub fn can(name: &str, radius: f64, [low, high]: [f64; 2]) -> Model {
    alone(name, &|maker| {
        let ends = [low, high].map(|z| maker.circle([0.0, 0.0, z], Z, radius));
        maker.tube(name, [0.0; 3], Z, radius, ends, Vec::new());
        maker.body(name, BodyKind::Sheet, &[]);
    })
}

fn hoop(name: &str, [inner, outer]: [f64; 2], [low, high]: [f64; 2]) -> Model {
    alone(name, &|maker| maker.hoop(name, &[[inner, low], [outer, low], [outer, high], [inner, high]]))
}

fn ring(inner: f64, outer: f64) -> f64 {
    PI * (outer * outer - inner * inner)
}

/// Every way in which a sheet or wire may end on something. Numbers are worked out by hand.
pub fn standing() -> Vec<Standing> {
    let mut all = Vec::new();
    let mut put = |name, models: &[Model], sections: Vec<(&'static str, Section)>, [ends, flush, floors]: [usize; 3], away, sizes| {
        all.push(Standing { name, model: together(models), sections, ends, flush, floors, away, sizes });
    };
    let block = boxed("block", &[[[0.0; 3], [2.0, 2.0, 1.0]]]);
    let above = |z: f64| [0.9, 1.1, z];

    put("a cylinder on a flange", &[hoop("flange", [0.8, 1.4], [0.0, 0.3]), can("shell", 1.0, [0.3, 1.8])], vec![("shell", wall(0.06))],
        [1, 0, 1], 0.0, [0.3 * ring(0.8, 1.4), 2.0 * PI * 1.5, 0.0]);
    put("a wall that goes on as a sheet", &[hoop("pipe", [0.95, 1.05], [0.0, 0.5]), can("shell", 1.0, [0.5, 1.8])], vec![("shell", wall(0.1))],
        [1, 1, 1], 0.0, [0.5 * ring(0.95, 1.05), 2.0 * PI * 1.3, 0.0]);
    put("a sheet between two solids", &[hoop("a", [0.95, 1.05], [0.0, 0.5]), can("shell", 1.0, [0.5, 1.5]), hoop("b", [0.8, 1.3], [1.5, 1.8])],
        vec![("shell", wall(0.1))], [2, 1, 2], 0.0, [0.5 * ring(0.95, 1.05) + 0.3 * ring(0.8, 1.3), 2.0 * PI, 0.0]);
    // The line is the inside of the wall, whose normal looks away from the axis.
    put("a wall on its inside", &[hoop("pipe", [1.0, 1.1], [0.0, 0.5]), can("shell", 1.0, [0.5, 1.8])], vec![("shell", Section::Shell { thickness: 0.1, offset: -0.5 })],
        [1, 1, 1], 0.0, [0.5 * ring(1.0, 1.1), 2.0 * PI * 1.3, 0.0]);
    put("a plate on a block", &[block.clone(), flat("plate", &[[0.4, 1.0, 1.0], [1.5, 1.0, 1.0], [1.5, 1.0, 1.8], [0.4, 1.0, 1.8]])], vec![("plate", wall(0.08))],
        [1, 0, 1], 0.0, [4.0, 1.1 * 0.8, 0.0]);
    let two_tops = alone("block", &|maker: &mut Maker| {
        let outline = [Side::Straight([0.0; 3]), Side::Straight([1.0, 0.0, 0.0]), Side::Straight([2.0, 0.0, 0.0]), Side::Straight([2.0, 1.0, 0.0]), Side::Straight([0.0, 1.0, 0.0])];
        maker.prism(&outline, 1.0);
        maker.body("block", BodyKind::Solid, &[]);
    });
    // The block's side has two faces.
    put("a plate over two faces", &[two_tops, flat("plate", &[[0.3, 0.0, 0.5], [1.7, 0.0, 0.5], [1.7, -0.8, 0.5], [0.3, -0.8, 0.5]])], vec![("plate", wall(0.08))],
        [1, 0, 2], 0.0, [2.0, 1.4 * 0.8, 0.0]);
    // Two of the faces are narrower than a ninth of the plate, and wider than the plate is thick.
    let strips = alone("block", &|maker: &mut Maker| {
        let along = [0.0, 0.6, 0.69, 1.0, 1.2, 1.29, 2.0].map(|x| Side::Straight([x, 0.0, 0.0]));
        let outline: Vec<Side> = along.into_iter().chain([Side::Straight([2.0, 1.0, 0.0]), Side::Straight([0.0, 1.0, 0.0])]).collect();
        maker.prism(&outline, 1.0);
        maker.body("block", BodyKind::Solid, &[]);
    });
    put("a plate over narrow faces", &[strips, flat("plate", &[[0.3, 0.0, 0.5], [1.7, 0.0, 0.5], [1.7, -0.8, 0.5], [0.3, -0.8, 0.5]])], vec![("plate", wall(0.08))],
        [1, 0, 6], 0.0, [2.0, 1.4 * 0.8, 0.0]);
    put("a leaning plate", &[block.clone(), flat("plate", &[[0.4, 1.0, 1.0], [1.5, 1.0, 1.0], [1.5, 1.6, 1.8], [0.4, 1.6, 1.8]])], vec![("plate", wall(0.08))],
        [1, 0, 1], 0.0, [4.0, 1.1, 0.0]);

    put("a post on a block", &[block.clone(), line("post", &[above(1.0), above(2.5)])], vec![("post", tube_beam(0.15, X))], [1, 0, 1], 0.0, [4.0, 0.0, 1.5]);
    put("a square post on a block", &[block.clone(), line("post", &[above(1.0), above(2.5)])], vec![("post", square_bar(0.25, [1.0, 1.0, 0.0]))],
        [1, 0, 1], 0.0, [4.0, 0.0, 1.5]);
    let aside = Section::Beam { profile: Profile::Rectangle { width: 0.3, height: 0.1 }, direction: Y, offset: [0.3, -0.2] };
    put("a post beside its line", &[block.clone(), line("post", &[above(1.0), above(2.5)])], vec![("post", aside)], [1, 0, 1], 0.0, [4.0, 0.0, 1.5]);
    put("a bar that goes on as a beam", &[boxed("bar", &[[[0.0; 3], [3.0, 0.4, 0.4]]]), line("beam", &[[3.0, 0.2, 0.2], [6.0, 0.2, 0.2]])],
        vec![("beam", square_bar(0.4, Y))], [1, 1, 1], 0.0, [0.48, 0.0, 3.0]);
    put("a beam between two blocks", &[block.clone(), boxed("other", &[[[4.0, 0.0, 0.0], [5.0, 2.0, 1.0]]]), line("beam", &[[2.0, 1.0, 0.5], [4.0, 1.0, 0.5]])],
        vec![("beam", tube_beam(0.12, Z))], [2, 0, 2], 0.0, [6.0, 0.0, 2.0]);
    put("a leaning post", &[block.clone(), line("post", &[above(1.0), [1.5, 1.1, 2.0]])], vec![("post", tube_beam(0.12, Y))], [1, 0, 1], 0.0, [4.0, 0.0, 1.36f64.sqrt()]);

    // Only its wall stands on something.
    put("a pipe around a hole", &[holed("block", [2.0, 2.0, 1.0], [0.9, 1.1], 0.08), line("pipe", &[above(1.0), above(2.5)])], vec![("pipe", tube_beam(0.15, X))],
        [1, 0, 1], 0.0, [4.0 - PI * 0.0064, 0.0, 1.5]);

    // What stands on a sheet ends at its wall's outside.
    let floor = flat("floor", &[[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]]);
    put("a post on a floor", &[floor.clone(), line("post", &[above(0.05), above(1.55)])], vec![("floor", wall(0.1)), ("post", tube_beam(0.15, X))], [1, 0, 1], 0.05, [0.0, 4.0, 1.5]);
    put("a rib on a floor", &[floor.clone(), flat("rib", &[[0.4, 1.0, 0.05], [1.5, 1.0, 0.05], [1.5, 1.0, 0.8], [0.4, 1.0, 0.8]])], vec![("floor", wall(0.1)), ("rib", wall(0.08))],
        [1, 0, 1], 0.05, [0.0, 4.0 + 1.1 * 0.75, 0.0]);
    put("a table", &[floor, line("a", &[[0.3, 0.3, -0.05], [0.3, 0.3, -1.0]]), line("b", &[[1.7, 0.4, -0.05], [1.7, 0.4, -1.0]]), line("c", &[[1.0, 1.7, -0.05], [1.0, 1.7, -1.0]])],
        vec![("floor", wall(0.1)), ("a", tube_beam(0.1, X)), ("b", tube_beam(0.1, X)), ("c", square_bar(0.15, X))], [3, 0, 1], 0.05, [0.0, 4.0, 3.0 * 0.95]);
    let holed_floor = alone("floor", &|maker: &mut Maker| {
        let hole = maker.circle(above(0.0), Z, 0.08);
        maker.flat("floor", &[[0.0; 3], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]], vec![reversed(&[hole])]);
        maker.body("floor", BodyKind::Sheet, &[]);
    });
    put("a pipe around a hole in a floor", &[holed_floor, line("pipe", &[above(0.05), above(1.55)])], vec![("floor", wall(0.1)), ("pipe", tube_beam(0.15, X))],
        [1, 0, 1], 0.05, [0.0, 4.0 - PI * 0.0064, 1.5]);
    put("a stub on a shell", &[can("shell", 1.0, [0.0, 2.0]), line("stub", &[[1.03, 0.0, 1.1], [1.8, 0.0, 1.1]])], vec![("shell", wall(0.06)), ("stub", tube_beam(0.15, Z))],
        [1, 0, 1], 0.03, [0.0, 4.0 * PI, 0.77]);
    let nozzle = alone("nozzle", &|maker: &mut Maker| {
        let ends = [maker.mouth([1.1, 0.4], 1.0), maker.circle_from([1.9, 0.0, 1.0], X, Y, 0.4)];
        maker.tube("nozzle", [0.0, 0.0, 1.0], X, 0.4, ends, Vec::new());
        maker.body("nozzle", BodyKind::Sheet, &[]);
    });
    put("a nozzle on a thick shell", &[hoop("shell", [1.0, 1.1], [0.0, 2.0]), nozzle], vec![("nozzle", wall(0.05))], [1, 0, 1], 0.0, [2.0 * ring(1.0, 1.1), 0.0, 0.0]);
    all
}

/// The same elsewhere, in another size, and with its bodies in another order
pub fn moved(sample: &Standing, place: &Place, size: f64, seed: u64) -> Standing {
    let sections = sample.sections.iter().map(|(name, section)| {
        let section = match section {
            Section::Shell { thickness, offset } => Section::Shell { thickness: size * thickness, offset: *offset },
            Section::Beam { profile, direction, offset } => {
                let profile = match profile {
                    Profile::Pipe { radius, wall } => Profile::Pipe { radius: size * radius, wall: size * wall },
                    Profile::Rectangle { width, height } => Profile::Rectangle { width: size * width, height: size * height },
                    other => panic!("{} has another profile, a {}", name, other.name()),
                };
                Section::Beam { profile, direction: place.direction(*direction), offset: offset.map(|x| size * x) }
            }
            other => panic!("{} has another section, {:?}", name, other),
        };
        (*name, section)
    });
    let [volume, area, length] = sample.sizes;
    Standing {
        name: sample.name, model: changed(&sample.model, place, size, seed), sections: sections.collect(), ends: sample.ends, flush: sample.flush,
        floors: sample.floors, away: size * sample.away, sizes: [volume * size * size * size, area * size * size, length * size],
    }
}
