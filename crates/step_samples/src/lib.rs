//! Writes small STEP files, in all the ways in which a file may say the same. Only tests use it.

use std::f64::consts::{PI, TAU};

use geom_api::vector::{Vector, add, scale};
use geom_shape::Place;

pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (self.0 >> 12) as f64 / (1u64 << 51) as f64 - 1.0
    }

    pub fn coin(&mut self) -> bool {
        self.next() > 0.0
    }

    pub fn vector(&mut self, size: f64) -> Vector {
        [size * self.next(), size * self.next(), size * self.next()]
    }

    pub fn place(&mut self) -> Place {
        let origin = self.vector(5.0);
        loop {
            if let Some(place) = Place::along(origin, self.vector(1.0), self.vector(1.0)) {
                return place;
            }
        }
    }
}

/// A file while it is written. All geometry is given in the axes of `place`.
pub struct Step {
    pub entities: Vec<String>,
    pub place: Place,
    pub random: Random,
    /// Whether it uses all freedom, or says everything in the plainest way
    pub varies: bool,
    /// How much a whole turn is in the file's unit
    pub turn: f64,
    pub uncertainty: f64,
}

pub type Entity = usize;

#[derive(Clone, Copy)]
pub struct Arc {
    pub edge: Entity,
    /// Whether the file's edge runs as the one that was asked for
    pub is_same: bool,
}

pub fn flag(value: bool) -> &'static str {
    if value { ".T." } else { ".F." }
}

pub fn list(entities: &[Entity]) -> String {
    let names: Vec<String> = entities.iter().map(|entity| format!("#{}", entity)).collect();
    format!("({})", names.join(","))
}

pub fn opposite(way: Vector) -> Vector {
    scale(way, -1.0)
}

/// A plate from the origin to `size` with holes through it, each with its centre and radius. The faces are below, above, the four around it
/// from the one at y = 0 on, and the holes, named so.
pub fn plate(step: &mut Step, size: Vector, holes: &[([f64; 2], f64)]) -> Entity {
    let [a, b, c] = size;
    let around = [[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]];
    let ends = [0.0, c].map(|z| around.map(|[x, y]| step.vertex([x, y, z])));
    let rims = [0, 1].map(|k| {
        [0, 1, 2, 3].map(|i| {
            let (j, z) = ((i + 1) % 4, [0.0, c][k]);
            step.line([ends[k][i], ends[k][j]], [[around[i][0], around[i][1], z], [around[j][0], around[j][1], z]])
        })
    });
    let posts = [0, 1, 2, 3].map(|i| step.line([ends[0][i], ends[1][i]], [[around[i][0], around[i][1], 0.0], [around[i][0], around[i][1], c]]));
    let rings: Vec<[Arc; 2]> = holes
        .iter()
        .map(|&([x, y], radius)| {
            [0.0, c].map(|z| {
                let start = step.vertex([x + radius, y, z]);
                step.circle([start, start], [x, y, z], Z, X, [radius; 2])
            })
        })
        .collect();
    let mut below = vec![step.ring(&[3, 2, 1, 0].map(|i| (rims[0][i], false)))];
    let mut above = vec![step.ring(&[0, 1, 2, 3].map(|i| (rims[1][i], true)))];
    for ring in &rings {
        below.push(step.ring(&[(ring[0], true)]));
        above.push(step.ring(&[(ring[1], false)]));
    }
    let mut faces = vec![step.flat(&below, [0.0; 3], opposite(Z), X), step.flat(&above, [0.0, 0.0, c], Z, X)];
    let mut names = vec![String::from("below"), String::from("above")];
    for i in 0..4 {
        let j = (i + 1) % 4;
        let ring = step.ring(&[(rims[0][i], true), (posts[j], true), (rims[1][i], false), (posts[i], false)]);
        let way = [around[j][0] - around[i][0], around[j][1] - around[i][1], 0.0];
        faces.push(step.flat(&[ring], [around[i][0], around[i][1], 0.0], [way[1], -way[0], 0.0], way));
        names.push(format!("side {}", i));
    }
    for (number, (&([x, y], radius), ring)) in holes.iter().zip(&rings).enumerate() {
        let axes = step.axes([x, y, 0.0], Z, X);
        let surface = step.add(format!("CYLINDRICAL_SURFACE('',#{},{:?})", axes, radius));
        // A bound for each end, since its surface closes on itself
        let bounds = [step.ring(&[(ring[0], false)]), step.ring(&[(ring[1], true)])];
        faces.push(step.face(&bounds, surface, false));
        names.push(format!("hole {}", number));
    }
    for (&face, name) in faces.iter().zip(&names) {
        step.name(face, name);
    }
    step.solid(&faces, "plate")
}

impl Step {
    pub fn new(seed: u64, varies: bool) -> Step {
        let mut random = Random(seed.wrapping_mul(977).wrapping_add(5));
        random.next();
        let place = if varies { random.place() } else { Place::HOME };
        Step { entities: Vec::new(), place, random, varies, turn: TAU, uncertainty: 1e-6 }
    }

    pub fn add(&mut self, text: String) -> Entity {
        self.entities.push(text);
        self.entities.len()
    }

    /// Gives a name to an entity that has none
    pub fn name(&mut self, entity: Entity, name: &str) {
        let text = &mut self.entities[entity - 1];
        *text = text.replacen("('',", &format!("('{}',", name), 1);
    }

    pub fn coin(&mut self) -> bool {
        self.varies && self.random.coin()
    }

    pub fn numbers([x, y, z]: Vector) -> String {
        format!("({:?},{:?},{:?})", x, y, z).replace('e', "E").replace("E-", "E-0")
    }

    pub fn point(&mut self, at: Vector) -> Entity {
        let at = self.place.point(at);
        self.add(format!("CARTESIAN_POINT('',{})", Step::numbers(at)))
    }

    pub fn way(&mut self, way: Vector) -> Entity {
        // Directions need no length of 1.
        let size = if self.varies { 1.5 + self.random.next() } else { 1.0 };
        let way = scale(self.place.direction(way), size);
        self.add(format!("DIRECTION('',{})", Step::numbers(way)))
    }

    pub fn axes(&mut self, origin: Vector, z: Vector, x: Vector) -> Entity {
        let (origin, z, x) = (self.point(origin), self.way(z), self.way(x));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{},#{},#{})", origin, z, x))
    }

    pub fn vertex(&mut self, at: Vector) -> Entity {
        let point = self.point(at);
        self.add(format!("VERTEX_POINT('',#{})", point))
    }

    /// An edge along a curve that runs from the first end to the second one, or the other way
    pub fn edge(&mut self, ends: [Entity; 2], curve: Entity, is_along: bool) -> Arc {
        let is_same = !self.coin();
        let [a, b] = if is_same { ends } else { [ends[1], ends[0]] };
        let edge = self.add(format!("EDGE_CURVE('',#{},#{},#{},{})", a, b, curve, flag(is_along == is_same)));
        Arc { edge, is_same }
    }

    pub fn line(&mut self, ends: [Entity; 2], [a, b]: [Vector; 2]) -> Arc {
        let is_along = !self.coin();
        let way = if is_along { add(b, opposite(a)) } else { add(a, opposite(b)) };
        let start = add(a, scale(way, self.random.next()));
        let (start, way) = (self.point(start), self.way(way));
        let way = self.add(format!("VECTOR('',#{},{:?})", way, 2.0));
        let curve = self.add(format!("LINE('',#{},#{})", start, way));
        self.edge(ends, curve, is_along)
    }

    /// Counterclockwise around z
    pub fn circle(&mut self, ends: [Entity; 2], centre: Vector, z: Vector, x: Vector, radii: [f64; 2]) -> Arc {
        let is_along = !self.coin();
        let axes = self.axes(centre, if is_along { z } else { opposite(z) }, x);
        let curve = self.add(if radii[0] == radii[1] {
            format!("CIRCLE('',#{},{:?})", axes, radii[0])
        } else {
            format!("ELLIPSE('',#{},{:?},{:?})", axes, radii[0], radii[1])
        });
        // The curve may be one that is cut, and that turns it around.
        let is_against = self.coin();
        let curve = if is_against { self.cut(curve, [self.turn, 0.0], false) } else { curve };
        self.edge(ends, curve, is_along != is_against)
    }

    /// A part of a curve between two parameters
    pub fn cut(&mut self, curve: Entity, [from, to]: [f64; 2], is_along: bool) -> Entity {
        let [from, to] = [from, to].map(|t| format!("(PARAMETER_VALUE({:?}))", t));
        self.add(format!("TRIMMED_CURVE('',#{},{},{},{},.PARAMETER.)", curve, from, to, flag(is_along)))
    }

    /// Straight up or down, or somewhere else, with any length
    pub fn vector(&mut self, way: Vector, size: f64) -> Entity {
        let way = self.way(way);
        self.add(format!("VECTOR('',#{},{:?})", way, size))
    }

    pub fn ring(&mut self, steps: &[(Arc, bool)]) -> Entity {
        let is_same = !self.coin();
        let mut parts: Vec<Entity> = Vec::new();
        for (arc, is_forward) in steps {
            let is_forward = (*is_forward == arc.is_same) == is_same;
            parts.push(self.add(format!("ORIENTED_EDGE('',*,*,#{},{})", arc.edge, flag(is_forward))));
        }
        if !is_same {
            parts.reverse();
        }
        // A loop starts anywhere.
        if self.varies {
            let by = ((self.random.next() + 1.0) * 100.0) as usize % parts.len();
            parts.rotate_left(by);
        }
        let ring = self.add(format!("EDGE_LOOP('',{})", list(&parts)));
        self.add(format!("FACE_BOUND('',#{},{})", ring, flag(is_same)))
    }

    pub fn face(&mut self, rings: &[Entity], surface: Entity, is_same: bool) -> Entity {
        self.add(format!("ADVANCED_FACE('',{},#{},{})", list(rings), surface, flag(is_same)))
    }

    /// A flat face with its loops counterclockwise around z
    pub fn flat(&mut self, rings: &[Entity], origin: Vector, z: Vector, x: Vector) -> Entity {
        let is_same = !self.coin();
        // A plane may have its origin far from the face.
        let far = if self.varies { 50.0 * self.random.next() } else { 0.0 };
        let axes = self.axes(add(origin, scale(x, far)), if is_same { z } else { opposite(z) }, x);
        let plane = self.add(format!("PLANE('',#{})", axes));
        self.face(rings, plane, is_same)
    }

    pub fn shell(&mut self, faces: &[Entity], kind: &str) -> Entity {
        self.add(format!("{}('',{})", kind, list(faces)))
    }

    pub fn solid(&mut self, faces: &[Entity], name: &str) -> Entity {
        let shell = self.shell(faces, "CLOSED_SHELL");
        self.add(format!("MANIFOLD_SOLID_BREP('{}',#{})", name, shell))
    }

    pub fn units(&mut self, length: Entity, angle: Entity, uncertainty: f64) -> Entity {
        let solid = self.add(String::from("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())"));
        let uncertainty = self.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({:?}),#{},'','')", uncertainty, length));
        self.add(format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{})) \
             GLOBAL_UNIT_ASSIGNED_CONTEXT((#{},#{},#{})) REPRESENTATION_CONTEXT('',''))",
            uncertainty, length, angle, solid,
        ))
    }

    pub fn metric(&mut self) -> Entity {
        let length = self.add(String::from("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))"));
        let angle = self.add(String::from("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))"));
        self.units(length, angle, self.uncertainty)
    }

    /// Inches and degrees
    pub fn imperial(&mut self) -> Entity {
        let metre = self.add(String::from("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.))"));
        let factor = self.add(format!("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(2.54),#{})", metre));
        let inch = self.add(format!("(CONVERSION_BASED_UNIT('INCH',#{}) LENGTH_UNIT() NAMED_UNIT(*))", factor));
        let radian = self.add(String::from("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))"));
        let factor = self.add(format!("PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE({:?}),#{})", PI / 180.0, radian));
        let degree = self.add(format!("(CONVERSION_BASED_UNIT('DEGREE',#{}) NAMED_UNIT(*) PLANE_ANGLE_UNIT())", factor));
        self.units(inch, degree, self.uncertainty)
    }

    pub fn representation(&mut self, items: &[Entity], context: Entity) -> Entity {
        self.add(format!("SHAPE_REPRESENTATION('',{},#{})", list(items), context))
    }

    /// With a product of that name. Its product definition comes back.
    pub fn product(&mut self, name: &str, representation: Entity) -> Entity {
        let product = self.add(format!("PRODUCT('{}','{}','',())", name, name));
        let version = self.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{})", product));
        let definition = self.add(format!("PRODUCT_DEFINITION('design','',#{},$)", version));
        let shape = self.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{})", definition));
        self.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{},#{})", shape, representation));
        definition
    }

    pub fn text(&self) -> String {
        let mut text = String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n");
        text += "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n";
        for (number, entity) in self.entities.iter().enumerate() {
            text += &format!("#{}={};\n", number + 1, entity);
        }
        text + "ENDSEC;\nEND-ISO-10303-21;\n"
    }
}

pub const X: Vector = [1.0, 0.0, 0.0];
pub const Y: Vector = [0.0, 1.0, 0.0];
pub const Z: Vector = [0.0, 0.0, 1.0];
