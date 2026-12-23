//! Models that every generator is tried on

use geom_analytic::{Bolts, Model, Nozzle, Part, Place};

pub struct Sample {
    pub name: &'static str,
    pub model: Model,
    /// Euler's number of all its shells
    pub euler: i64,
    /// The least radius of curvature, or 1e9 if all is flat
    pub radius: f64,
    /// The least thickness of material
    pub wall: f64,
}

/// One body each
pub fn shapes(place: Place) -> Vec<Sample> {
    let mut all = Vec::new();
    let mut add = |name, euler, radius, wall, build: &dyn Fn(&mut Model) -> Part| {
        let mut model = Model::new();
        let part = build(&mut model);
        model.add_body(name, part);
        all.push(Sample { name, model, euler, radius, wall });
    };
    let bolts = Bolts { count: 8, circle: 1.5, radius: 0.15, first: 0.1 };
    let nozzle = |m: &mut Model, offset, radii: [f64; 2]| {
        let shell = m.tube("s", place, 1.0, 1.1, 4.0).unwrap();
        let (inside, outside) = (m.face("s.inside").unwrap(), m.face("s.outside").unwrap());
        let nozzle = Nozzle { angle: 0.3, height: 2.0, offset, inner: radii[0], outer: radii[1], length: 2.0 };
        m.nozzle(shell, "n", inside, outside, nozzle).unwrap()
    };
    add("block", 2, 1e9, 1.0, &|m| m.block("b", place, [1.0, 2.0, 3.0]).unwrap());
    add("cylinder", 2, 1.0, 2.0, &|m| m.cylinder("c", place, 1.0, 2.0).unwrap());
    add("long cylinder", 2, 0.5, 1.0, &|m| m.cylinder("c", place, 0.5, 40.0).unwrap());
    add("cone", 2, 0.3, 0.6, &|m| m.cone("c", place, [1.0, 0.3], 2.0).unwrap());
    add("tip", 2, 1.0, 2.0, &|m| m.cone("c", place, [1.0, 0.0], 2.0).unwrap());
    add("ball", 2, 1.0, 2.0, &|m| m.ball("b", place, 1.0).unwrap());
    add("hollow ball", 4, 0.9, 0.1, &|m| {
        let (whole, hole) = (m.ball("b", place, 1.0).unwrap(), m.ball("h", place, 0.9).unwrap());
        m.hollow(whole, hole).unwrap()
    });
    add("ring", 0, 0.6, 1.2, &|m| m.ring("r", place, 2.0, 0.6).unwrap());
    add("tube", 0, 1.0, 0.1, &|m| m.tube("t", place, 1.0, 1.1, 2.0).unwrap());
    add("flange", 2 - 2 * 9, 0.15, 0.4, &|m| m.flange("f", place, 0.8, 2.0, 0.4, bolts).unwrap());
    add("nozzle", 2 - 2 * 2, 0.4, 0.1, &|m| nozzle(m, 0.0, [0.4, 0.5]));
    add("hillside", 2 - 2 * 2, 0.2, 0.05, &|m| nozzle(m, 0.5, [0.2, 0.25]));
    all
}
