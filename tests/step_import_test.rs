//! crates: arena fault geom_api geom_shape geom_source
//! build: release
//! Small STEP files written here, in all the ways in which a file may say the same: solids whose volumes, areas and edges are known,
//! and files with one flaw, each of which has its reason. A seed may be given.

use std::f64::consts::PI;

use arena::Id;
use fault::Reason;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale};
use geom_api::{Body, BodyKind, Face, Geometry, OPEN_SHELL, Where};
use geom_shape::Place;
use geom_source::{EDGE_OFF_CURVE, EDGE_OFF_SURFACE, Import, LEFT_OUT, LOOPS_REVERSED, NO_BODIES, OPEN_FACE, SENSE_IGNORED, read};

struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        (self.0 >> 12) as f64 / (1u64 << 51) as f64 - 1.0
    }

    fn coin(&mut self) -> bool {
        self.next() > 0.0
    }

    fn vector(&mut self, size: f64) -> Vector {
        [size * self.next(), size * self.next(), size * self.next()]
    }

    fn place(&mut self) -> Place {
        let origin = self.vector(5.0);
        loop {
            if let Some(place) = Place::along(origin, self.vector(1.0), self.vector(1.0)) {
                return place;
            }
        }
    }
}

/// A file while it is written. All geometry is given in the axes of `place`.
struct Step {
    entities: Vec<String>,
    place: Place,
    random: Random,
    /// Whether it uses all freedom, or says everything in the plainest way
    varies: bool,
}

type Entity = usize;

#[derive(Clone, Copy)]
struct Arc {
    edge: Entity,
    /// Whether the file's edge runs as the one that was asked for
    is_same: bool,
}

fn flag(value: bool) -> &'static str {
    if value { ".T." } else { ".F." }
}

fn list(entities: &[Entity]) -> String {
    let names: Vec<String> = entities.iter().map(|entity| format!("#{}", entity)).collect();
    format!("({})", names.join(","))
}

fn opposite(way: Vector) -> Vector {
    scale(way, -1.0)
}

impl Step {
    fn new(seed: u64, varies: bool) -> Step {
        let mut random = Random(seed.wrapping_mul(977).wrapping_add(5));
        random.next();
        let place = if varies { random.place() } else { Place::HOME };
        Step { entities: Vec::new(), place, random, varies }
    }

    fn add(&mut self, text: String) -> Entity {
        self.entities.push(text);
        self.entities.len()
    }

    fn coin(&mut self) -> bool {
        self.varies && self.random.coin()
    }

    fn numbers([x, y, z]: Vector) -> String {
        format!("({:?},{:?},{:?})", x, y, z).replace('e', "E").replace("E-", "E-0")
    }

    fn point(&mut self, at: Vector) -> Entity {
        let at = self.place.point(at);
        self.add(format!("CARTESIAN_POINT('',{})", Step::numbers(at)))
    }

    fn way(&mut self, way: Vector) -> Entity {
        // Directions need no length of 1.
        let size = if self.varies { 1.5 + self.random.next() } else { 1.0 };
        let way = scale(self.place.direction(way), size);
        self.add(format!("DIRECTION('',{})", Step::numbers(way)))
    }

    fn axes(&mut self, origin: Vector, z: Vector, x: Vector) -> Entity {
        let (origin, z, x) = (self.point(origin), self.way(z), self.way(x));
        self.add(format!("AXIS2_PLACEMENT_3D('',#{},#{},#{})", origin, z, x))
    }

    fn vertex(&mut self, at: Vector) -> Entity {
        let point = self.point(at);
        self.add(format!("VERTEX_POINT('',#{})", point))
    }

    /// An edge along a curve that runs from the first end to the second one, or the other way
    fn edge(&mut self, ends: [Entity; 2], curve: Entity, is_along: bool) -> Arc {
        let is_same = !self.coin();
        let [a, b] = if is_same { ends } else { [ends[1], ends[0]] };
        let edge = self.add(format!("EDGE_CURVE('',#{},#{},#{},{})", a, b, curve, flag(is_along == is_same)));
        Arc { edge, is_same }
    }

    fn line(&mut self, ends: [Entity; 2], [a, b]: [Vector; 2]) -> Arc {
        let is_along = !self.coin();
        let way = if is_along { add(b, opposite(a)) } else { add(a, opposite(b)) };
        let start = add(a, scale(way, self.random.next()));
        let (start, way) = (self.point(start), self.way(way));
        let way = self.add(format!("VECTOR('',#{},{:?})", way, 2.0));
        let curve = self.add(format!("LINE('',#{},#{})", start, way));
        self.edge(ends, curve, is_along)
    }

    /// Counterclockwise around z
    fn circle(&mut self, ends: [Entity; 2], centre: Vector, z: Vector, x: Vector, radii: [f64; 2]) -> Arc {
        let is_along = !self.coin();
        let axes = self.axes(centre, if is_along { z } else { opposite(z) }, x);
        let curve = self.add(if radii[0] == radii[1] {
            format!("CIRCLE('',#{},{:?})", axes, radii[0])
        } else {
            format!("ELLIPSE('',#{},{:?},{:?})", axes, radii[0], radii[1])
        });
        self.edge(ends, curve, is_along)
    }

    fn ring(&mut self, steps: &[(Arc, bool)]) -> Entity {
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

    fn face(&mut self, rings: &[Entity], surface: Entity, is_same: bool) -> Entity {
        self.add(format!("ADVANCED_FACE('',{},#{},{})", list(rings), surface, flag(is_same)))
    }

    /// A flat face with its loops counterclockwise around z
    fn flat(&mut self, rings: &[Entity], origin: Vector, z: Vector, x: Vector) -> Entity {
        let is_same = !self.coin();
        let axes = self.axes(origin, if is_same { z } else { opposite(z) }, x);
        let plane = self.add(format!("PLANE('',#{})", axes));
        self.face(rings, plane, is_same)
    }

    fn shell(&mut self, faces: &[Entity], kind: &str) -> Entity {
        self.add(format!("{}('',{})", kind, list(faces)))
    }

    fn solid(&mut self, faces: &[Entity], name: &str) -> Entity {
        let shell = self.shell(faces, "CLOSED_SHELL");
        self.add(format!("MANIFOLD_SOLID_BREP('{}',#{})", name, shell))
    }

    fn units(&mut self, length: Entity, angle: Entity, uncertainty: f64) -> Entity {
        let solid = self.add(String::from("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())"));
        let uncertainty = self.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({:?}),#{},'','')", uncertainty, length));
        self.add(format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{})) \
             GLOBAL_UNIT_ASSIGNED_CONTEXT((#{},#{},#{})) REPRESENTATION_CONTEXT('',''))",
            uncertainty, length, angle, solid,
        ))
    }

    fn metric(&mut self) -> Entity {
        let length = self.add(String::from("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))"));
        let angle = self.add(String::from("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))"));
        self.units(length, angle, 1e-6)
    }

    /// Inches and degrees
    fn imperial(&mut self) -> Entity {
        let metre = self.add(String::from("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.))"));
        let factor = self.add(format!("LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(2.54),#{})", metre));
        let inch = self.add(format!("(CONVERSION_BASED_UNIT('INCH',#{}) LENGTH_UNIT() NAMED_UNIT(*))", factor));
        let radian = self.add(String::from("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))"));
        let factor = self.add(format!("PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE({:?}),#{})", PI / 180.0, radian));
        let degree = self.add(format!("(CONVERSION_BASED_UNIT('DEGREE',#{}) NAMED_UNIT(*) PLANE_ANGLE_UNIT())", factor));
        self.units(inch, degree, 1e-6)
    }

    fn representation(&mut self, items: &[Entity], context: Entity) -> Entity {
        self.add(format!("SHAPE_REPRESENTATION('',{},#{})", list(items), context))
    }

    /// With a product of that name. Its product definition comes back.
    fn product(&mut self, name: &str, representation: Entity) -> Entity {
        let product = self.add(format!("PRODUCT('{}','{}','',())", name, name));
        let version = self.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{})", product));
        let definition = self.add(format!("PRODUCT_DEFINITION('design','',#{},$)", version));
        let shape = self.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{})", definition));
        self.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{},#{})", shape, representation));
        definition
    }

    fn text(&self) -> String {
        let mut text = String::from("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n");
        text += "FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n";
        for (number, entity) in self.entities.iter().enumerate() {
            text += &format!("#{}={};\n", number + 1, entity);
        }
        text + "ENDSEC;\nEND-ISO-10303-21;\n"
    }

    /// Closes the file around some solids or sheets.
    fn read(mut self, items: &[Entity]) -> Result<Import, fault::Fault> {
        let context = self.metric();
        self.representation(items, context);
        read(self.text().as_bytes())
    }
}

const X: Vector = [1.0, 0.0, 0.0];
const Y: Vector = [0.0, 1.0, 0.0];
const Z: Vector = [0.0, 0.0, 1.0];

/// The side of a full cylinder, cone or other surface that turns around z, between two rings, with a seam. `up` and `down` are the
/// lower and the upper ring, each with its way as seen from outside.
fn side(step: &mut Step, surface: Entity, [low, high]: [Arc; 2], seam: Arc, is_outward: bool) -> Entity {
    let ring = if is_outward {
        step.ring(&[(low, true), (seam, true), (high, false), (seam, false)])
    } else {
        step.ring(&[(seam, true), (high, true), (seam, false), (low, false)])
    };
    step.face(&[ring], surface, is_outward)
}

/// A block with a round hole along z through its middle. The faces are bottom, top, four sides and the hole.
fn block(step: &mut Step, corner: Vector, [a, b, c]: Vector, radius: f64) -> Vec<Entity> {
    let at = |x: f64, y: f64, z: f64| add(corner, [x * a, y * b, z * c]);
    let feet = [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), at(1.0, 1.0, 0.0), at(0.0, 1.0, 0.0)];
    let heads = feet.map(|foot| add(foot, [0.0, 0.0, c]));
    let low = feet.map(|foot| step.vertex(foot));
    let high = heads.map(|head| step.vertex(head));
    let sides = [0, 1, 2, 3];
    let below = sides.map(|k| step.line([low[k], low[(k + 1) % 4]], [feet[k], feet[(k + 1) % 4]]));
    let above = sides.map(|k| step.line([high[k], high[(k + 1) % 4]], [heads[k], heads[(k + 1) % 4]]));
    let posts = sides.map(|k| step.line([low[k], high[k]], [feet[k], heads[k]]));
    let mut floor = vec![step.ring(&[3, 2, 1, 0].map(|k| (below[k], false)))];
    let mut lid = vec![step.ring(&sides.map(|k| (above[k], true)))];
    let mut faces = Vec::new();
    if radius > 0.0 {
        let centres = [at(0.5, 0.5, 0.0), at(0.5, 0.5, 1.0)];
        let starts = centres.map(|centre| add(centre, [radius, 0.0, 0.0]));
        let ends = starts.map(|start| step.vertex(start));
        let rings = [0, 1].map(|k| step.circle([ends[k]; 2], centres[k], Z, X, [radius; 2]));
        let seam = step.line(ends, starts);
        floor.push(step.ring(&[(rings[0], true)]));
        lid.push(step.ring(&[(rings[1], false)]));
        let axes = step.axes(centres[0], Z, X);
        let surface = step.add(format!("CYLINDRICAL_SURFACE('',#{},{:?})", axes, radius));
        faces.push(side(step, surface, rings, seam, false));
    }
    let mut all = vec![step.flat(&floor, feet[0], opposite(Z), X), step.flat(&lid, heads[0], Z, X)];
    for (k, (out, along)) in [(opposite(Y), X), (X, Y), (Y, X), (opposite(X), Y)].into_iter().enumerate() {
        let ring = step.ring(&[(below[k], true), (posts[(k + 1) % 4], true), (above[k], false), (posts[k], false)]);
        all.push(step.flat(&[ring], feet[k], out, along));
    }
    all.append(&mut faces);
    all
}

/// A ball around a point, whole or with a seam from pole to pole
fn ball(step: &mut Step, centre: Vector, radius: f64, has_seam: bool) -> Entity {
    let axes = step.axes(centre, Z, X);
    let surface = step.add(format!("SPHERICAL_SURFACE('',#{},{:?})", axes, radius));
    let poles = [add(centre, [0.0, 0.0, -radius]), add(centre, [0.0, 0.0, radius])];
    let south = step.vertex(poles[0]);
    let bound = if has_seam {
        let north = step.vertex(poles[1]);
        let seam = step.circle([south, north], centre, opposite(Y), X, [radius; 2]);
        step.ring(&[(seam, true), (seam, false)])
    } else {
        let ring = step.add(format!("VERTEX_LOOP('',#{})", south));
        step.add(format!("FACE_BOUND('',#{},.T.)", ring))
    };
    step.face(&[bound], surface, true)
}

/// Upside down on its tip: the side and the lid
fn cone(step: &mut Step, radius: f64, height: f64, angle: f64) -> Vec<Entity> {
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("CONICAL_SURFACE('',#{},{:?},{:?})", axes, 0.0, angle));
    let (tip, start) = (step.vertex([0.0; 3]), step.vertex([radius, 0.0, height]));
    let ring = step.circle([start; 2], [0.0, 0.0, height], Z, X, [radius; 2]);
    let seam = step.line([tip, start], [[0.0; 3], [radius, 0.0, height]]);
    let bound = step.ring(&[(seam, true), (ring, false), (seam, false)]);
    let around = step.face(&[bound], surface, true);
    let lid = step.ring(&[(ring, true)]);
    vec![around, step.flat(&[lid], [0.0, 0.0, height], Z, X)]
}

fn volume(what: &str, import: &Import, body: usize) -> f64 {
    let volume = import.model.volume(Id::new(body));
    assert!(volume.error <= 1e-7 * (1.0 + volume.value.abs()), "{}: the error of a volume is {:e}", what, volume.error);
    volume.value
}

fn area(import: &Import) -> f64 {
    import.model.topology().faces.ids().map(|face| import.model.area(face).value).sum()
}

fn is_close(what: &str, value: f64, truth: f64) {
    assert!((value - truth).abs() <= 1e-9 * truth.abs().max(1.0), "{}: {} in place of {}", what, value, truth);
}

/// The numbers of faces, edges and vertices, and that each face is left of its edges, with its normal out of the solid
fn check(what: &str, import: &Import, counts: [usize; 3]) {
    let model = &import.model;
    let topology = model.topology();
    assert_eq!([topology.faces.len(), topology.edges.len(), topology.vertices.len()], counts, "{}: faces, edges and vertices", what);
    assert!(topology.faults().is_empty(), "{}: {:?}", what, topology.faults());
    let [low, high] = model.bounds();
    // Farther than a circle is from the straight lines between its samples
    let step = 0.01 * distance(low, high);
    for body in topology.bodies.ids() {
        for &shell in &topology.bodies[body].shells {
            for face_use in &topology.shells[shell].faces {
                for used in topology.faces[face_use.face].loops.iter().flat_map(|ring| &ring.edges) {
                    let range = model.edge_range(used.edge);
                    let on = model.on_edge(used.edge, range.low + 0.4 * (range.high - range.low));
                    let along = scale(on.first, if used.is_forward { 1.0 } else { -1.0 } / length(on.first));
                    let uv = model.project_to_face(face_use.face, on.point).uv;
                    let place = model.on_face(face_use.face, uv);
                    let normal = place.normal;
                    let left = cross(normal, along);
                    // The surface may end there, so that nothing beyond could be projected to it.
                    let within = |by: f64| {
                        let size = dot(cross(place.du, place.dv), normal);
                        let u = dot(cross(left, place.dv), normal) / size;
                        let v = dot(cross(place.du, left), normal) / size;
                        model.is_within(face_use.face, [uv[0] + by * u, uv[1] + by * v])
                    };
                    assert!(within(step) && !within(-step), "{}: face {:?} is not left of edge {:?}", what, face_use.face, used.edge);
                    if topology.bodies[body].kind == BodyKind::Solid {
                        let out = scale(normal, if face_use.is_outward { step } else { -step });
                        let side = |way: Vector| model.classify(body, add(add(on.point, scale(left, step)), way), 1e-3 * step);
                        assert_eq!(side(out), Where::Outside, "{}: out of face {:?}", what, face_use.face);
                        assert_eq!(side(opposite(out)), Where::Inside, "{}: below face {:?}", what, face_use.face);
                    }
                }
            }
        }
    }
}

fn solids(seed: u64, varies: bool) {
    let what = |name: &str| format!("{} with seed {}{}", name, seed, if varies { "" } else { ", plain" });

    let name = what("block");
    let mut step = Step::new(seed, varies);
    let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
    let solid = step.solid(&faces, "plate");
    let import = step.read(&[solid]).expect("a block with a hole");
    is_close(&name, volume(&name, &import, 0), 24.0 - 2.0 * PI);
    is_close(&name, area(&import), 52.0 - 2.0 * PI + 4.0 * PI);
    check(&name, &import, [7, 14, 8]);
    assert_eq!(import.model.topology().bodies[Id::<Body>::new(0)].name, "plate");
    assert!(import.notes.is_empty(), "{:?}", import.notes);

    // Its loops come back turned around if a face is turned around, and the oriented face turns it back.
    let name = what("turned faces");
    let mut step = Step::new(seed, varies);
    let mut faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
    for face in &mut faces {
        let turned = step.entities[*face - 1].clone();
        let (start, flag) = turned.split_at(turned.len() - 4);
        let flag = if flag == ".T.)" { ".F.)" } else { ".T.)" };
        step.entities[*face - 1] = format!("{}{}", start, flag);
        for bound in 0..step.entities.len() {
            if step.entities[bound].starts_with("FACE_BOUND") && start.contains(&format!("#{}", bound + 1)) && {
                let names = start[start.find('(').unwrap() + 4..].to_string();
                names.trim_start_matches('(').split(')').next().unwrap().split(',').any(|name| name == format!("#{}", bound + 1))
            } {
                let is_kept = step.entities[bound].ends_with(".T.)");
                let text = step.entities[bound].clone();
                step.entities[bound] = format!("{}{})", &text[..text.len() - 4], if is_kept { ".F." } else { ".T." });
            }
        }
        *face = step.add(format!("ORIENTED_FACE('',*,#{},.F.)", *face));
    }
    let solid = step.solid(&faces, "");
    let import = step.read(&[solid]).expect("a block of turned faces");
    is_close(&name, volume(&name, &import, 0), 24.0 - 2.0 * PI);
    check(&name, &import, [7, 14, 8]);

    for has_seam in [false, true] {
        let name = what("hollow ball");
        let mut step = Step::new(seed, varies);
        let outer = ball(&mut step, [0.0; 3], 2.0, has_seam);
        let inner = ball(&mut step, [0.5, 0.0, 0.0], 1.0, has_seam);
        let shells = [outer, inner].map(|face| step.shell(&[face], "CLOSED_SHELL"));
        let void = step.add(format!("ORIENTED_CLOSED_SHELL('',*,#{},.F.)", shells[1]));
        let solid = step.add(format!("BREP_WITH_VOIDS('',#{},(#{}))", shells[0], void));
        let place = step.place;
        let import = step.read(&[solid]).expect("a hollow ball");
        is_close(&name, volume(&name, &import, 0), 28.0 * PI / 3.0);
        is_close(&name, area(&import), 20.0 * PI);
        check(&name, &import, [2, 0, 0]);
        let sides = [[0.5, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 2.5]].map(|at| import.model.classify(Id::new(0), place.point(at), 1e-6));
        assert_eq!(sides, [Where::Outside, Where::Inside, Where::Outside], "{}", name);
        let [low, high] = import.model.bounds();
        assert!((0..3).all(|k| high[k] - low[k] > 4.0 && high[k] - low[k] < 4.5), "{}: bounds {:?} to {:?}", name, low, high);
    }

    let name = what("cone");
    let mut step = Step::new(seed, varies);
    let faces = cone(&mut step, 1.0, 2.0, 0.5f64.atan());
    let solid = step.solid(&faces, "");
    let place = step.place;
    let import = step.read(&[solid]).expect("a cone");
    is_close(&name, volume(&name, &import, 0), 2.0 * PI / 3.0);
    is_close(&name, area(&import), PI * 5f64.sqrt() + PI);
    check(&name, &import, [2, 1, 1]);
    let topology = import.model.topology();
    let points = &topology.faces[Id::<Face>::new(0)].points;
    assert!(points.len() == 1 && distance(topology.vertices[points[0]].point, place.origin) < 1e-9, "{}: the tip", name);

    let name = what("ring");
    let mut step = Step::new(seed, varies);
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("TOROIDAL_SURFACE('',#{},{:?},{:?})", axes, 3.0, 1.0));
    let start = step.vertex([4.0, 0.0, 0.0]);
    let around = step.circle([start; 2], [0.0; 3], Z, X, [4.0; 2]);
    let through = step.circle([start; 2], [3.0, 0.0, 0.0], opposite(Y), X, [1.0; 2]);
    let ring = step.ring(&[(around, true), (through, true), (around, false), (through, false)]);
    let face = step.face(&[ring], surface, true);
    let solid = step.solid(&[face], "");
    let import = step.read(&[solid]).expect("a ring");
    is_close(&name, volume(&name, &import, 0), 6.0 * PI * PI);
    check(&name, &import, [1, 0, 0]);

    // A side that is swept, and one that is turned, between the same ellipses or circles
    for (kind, radii) in [("swept", [2.0, 1.0]), ("turned", [1.0, 1.0])] {
        let name = what(kind);
        let mut step = Step::new(seed, varies);
        let centres = [[0.0; 3], [0.0, 0.0, 3.0]];
        let starts = centres.map(|centre| add(centre, [radii[0], 0.0, 0.0]));
        let ends = starts.map(|start| step.vertex(start));
        let rings = [0, 1].map(|k| step.circle([ends[k]; 2], centres[k], Z, X, radii));
        let seam = step.line(ends, starts);
        let surface = if kind == "swept" {
            // The curve runs around z, so that the normal points out.
            let axes = step.axes([0.0, 0.0, 1.0], Z, X);
            let curve = step.add(format!("ELLIPSE('',#{},{:?},{:?})", axes, radii[0], radii[1]));
            let way = step.way(Z);
            let way = step.add(format!("VECTOR('',#{},1.)", way));
            step.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{},#{})", curve, way))
        } else {
            let (start, way) = (step.point([1.0, 0.0, -1.0]), step.way(Z));
            let way = step.add(format!("VECTOR('',#{},1.)", way));
            let curve = step.add(format!("LINE('',#{},#{})", start, way));
            let (origin, z) = (step.point([0.0, 0.0, 7.0]), step.way(Z));
            let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
            step.add(format!("SURFACE_OF_REVOLUTION('',#{},#{})", curve, axis))
        };
        let around = side(&mut step, surface, rings, seam, true);
        let (floor, lid) = (step.ring(&[(rings[0], false)]), step.ring(&[(rings[1], true)]));
        let faces = [around, step.flat(&[floor], centres[0], opposite(Z), X), step.flat(&[lid], centres[1], Z, X)];
        let solid = step.solid(&faces, "");
        let import = step.read(&[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        is_close(&name, volume(&name, &import, 0), 3.0 * PI * radii[0] * radii[1]);
        check(&name, &import, [3, 2, 0]);
    }

    // A flat face whose surface is a B-spline of degree 1, larger than the face
    let name = what("spline face");
    let mut step = Step::new(seed, varies);
    let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
    let points = [[-1.0, -1.0], [-1.0, 5.0], [6.0, -1.0], [6.0, 5.0]].map(|[x, y]| step.point([x, y, 2.0]));
    let surface = step.add(format!(
        "B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#{},#{}),(#{},#{})),.UNSPECIFIED.,.F.,.F.,.F.,(2,2),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.)",
        points[0], points[1], points[2], points[3],
    ));
    let lid = step.entities[faces[1] - 1].clone();
    let end = lid.rfind(",#").expect("it has a surface");
    step.entities[faces[1] - 1] = format!("{},#{},.T.)", &lid[..end], surface);
    let solid = step.solid(&faces, "");
    let import = step.read(&[solid]).expect("a block with a spline");
    is_close(&name, volume(&name, &import, 0), 24.0 - 2.0 * PI);
    check(&name, &import, [7, 14, 8]);
}

/// Twice the area between the line from `a` to `b` and a curve of degree 2 with one inner point, to the right of the line
fn bow(a: [f64; 2], c: [f64; 2], b: [f64; 2]) -> f64 {
    2.0 / 3.0 * ((c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]))
}

/// A prism over an outline with one edge of each kind of curve, and its sides swept from the same curves
fn prism(seed: u64) {
    let name = format!("prism with seed {}", seed);
    let mut step = Step::new(seed, true);
    let height = 1.5;
    let half = 0.5f64.sqrt();
    let corners: [[f64; 2]; 8] = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [3.0, 5.0], [0.0, 4.0], [-2.0, 3.0], [-2.0, 1.0], [-1.0, 0.0]];
    let count = corners.len();
    // The area of the polygon, and of what the curves add to it
    let mut area: f64 = (0..count).map(|k| {
        let ([a, b], [c, d]) = (corners[k], corners[(k + 1) % count]);
        (a * d - b * c) / 2.0
    }).sum();
    let hyperbola = 2.0 * (2f64.sqrt() - 1f64.asinh());
    area += 8.0 / 3.0 + hyperbola + (PI / 4.0 - 0.5);
    // The composite curve has the corners (3, 5), (2, 5), (1, 5), (0, 4), with a half circle above the middle.
    area += 1.0 + PI / 8.0;
    area += bow(corners[4], [-1.0, 5.0], corners[5]) / 2.0;
    let middle = [-3.0, 2.0];
    area += (bow(corners[5], [-3.0, 2.5], middle) + bow(middle, [-3.0, 1.5], corners[6])) / 2.0 + 1.0;
    area += bow(corners[6], [-2.0, 0.0], corners[7]) / 2.0;
    area += 0.3 * (1.0 + 0.4) / 2.0;

    // Each curve at some height, and whether it runs counterclockwise
    let mut curves: Vec<[(Entity, bool); 2]> = Vec::new();
    for k in 0..count {
        curves.push([0.0, height].map(|z| {
            let at = |x: f64, y: f64| [x, y, z];
            let points = |step: &mut Step, points: &[[f64; 2]]| {
                let points: Vec<Entity> = points.iter().map(|&[x, y]| step.point(at(x, y))).collect();
                list(&points)
            };
            match k {
                // Around an axis that points up, both run clockwise.
                0 | 1 => {
                    let is_along = step.coin();
                    let up = if is_along { opposite(Z) } else { Z };
                    if k == 0 {
                        let axes = step.axes(at(2.0, -1.0), up, Y);
                        (step.add(format!("PARABOLA('',#{},1.)", axes)), is_along)
                    } else {
                        let axes = step.axes(at(4.0 + 2f64.sqrt(), 2.0), up, opposite(X));
                        (step.add(format!("HYPERBOLA('',#{},1.,2.)", axes)), is_along)
                    }
                }
                2 => {
                    let points = points(&mut step, &[[4.0, 4.0], [4.0, 5.0], [3.0, 5.0]]);
                    let text = format!(
                        "(BOUNDED_CURVE() B_SPLINE_CURVE(2,{},.UNSPECIFIED.,.F.,.F.) \
                         B_SPLINE_CURVE_WITH_KNOTS((3,3),(2.,5.),.UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() \
                         RATIONAL_B_SPLINE_CURVE((1.,{:?},1.)) REPRESENTATION_ITEM(''))",
                        points, half,
                    );
                    (step.add(text), true)
                }
                3 => {
                    let mut segments = Vec::new();
                    for (from, to) in [([3.0, 5.0], [2.0, 5.0]), ([2.0, 5.0], [1.0, 5.0]), ([1.0, 5.0], [0.0, 4.0])] {
                        // Each is cut out of its curve along it or against it, and the segment may turn it around once more.
                        let (is_along, is_cut_along, is_by_point) = (step.coin(), step.coin(), step.coin());
                        let is_arc = to[0] == 1.0;
                        let (a, b) = if is_along { (from, to) } else { (to, from) };
                        let (basis, ends) = if is_arc {
                            // It starts 0.7 before the first of the two points.
                            let turn = if is_along { Z } else { opposite(Z) };
                            let (c, s) = (0.7f64.cos(), 0.7f64.sin());
                            let x = if is_along { [c, -s, 0.0] } else { [-c, -s, 0.0] };
                            let axes = step.axes(at(1.5, 5.0), turn, x);
                            (step.add(format!("CIRCLE('',#{},0.5)", axes)), [0.7, 0.7 + PI])
                        } else {
                            let way = [b[0] - a[0], b[1] - a[1], 0.0];
                            let size = length(way);
                            let (start, way) = (step.point(at(a[0] - way[0], a[1] - way[1])), step.way(way));
                            let way = step.add(format!("VECTOR('',#{},{:?})", way, 0.5));
                            (step.add(format!("LINE('',#{},#{})", start, way)), [2.0 * size, 4.0 * size])
                        };
                        let places = [a, b].map(|[x, y]| step.point(at(x, y)));
                        let trim = |k: usize| if is_by_point { format!("#{}", places[k]) } else { format!("PARAMETER_VALUE({:?})", ends[k]) };
                        let trims = if is_cut_along { [trim(0), trim(1)] } else { [trim(1), trim(0)] };
                        let by = if is_by_point { ".CARTESIAN." } else { ".PARAMETER." };
                        let cut = step.add(format!("TRIMMED_CURVE('',#{},({}),({}),{},{})", basis, trims[0], trims[1], flag(is_cut_along), by));
                        segments.push(step.add(format!("COMPOSITE_CURVE_SEGMENT(.CONTINUOUS.,{},#{})", flag(is_along == is_cut_along), cut)));
                    }
                    (step.add(format!("COMPOSITE_CURVE('',{},.F.)", list(&segments))), true)
                }
                4 => {
                    let points = points(&mut step, &[corners[4], [-1.0, 5.0], corners[5]]);
                    (step.add(format!("BEZIER_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                5 => {
                    let points = points(&mut step, &[corners[5], [-3.0, 2.5], [-3.0, 1.5], corners[6]]);
                    (step.add(format!("QUASI_UNIFORM_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                6 => {
                    let points = points(&mut step, &[[-2.0, 2.0], [-2.0, 0.0], [0.0, 0.0]]);
                    (step.add(format!("UNIFORM_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                _ => {
                    let points = points(&mut step, &[corners[7], [-0.7, -0.3], [-0.3, -0.3], [0.0, 0.0]]);
                    (step.add(format!("POLYLINE('',{})", points)), true)
                }
            }
        }));
    }
    let places = |z: f64| corners.map(|[x, y]| [x, y, z]);
    let (feet, heads) = (places(0.0), places(height));
    let (low, high) = (feet.map(|at| step.vertex(at)), heads.map(|at| step.vertex(at)));
    let mut rims = Vec::new();
    for k in 0..count {
        let next = (k + 1) % count;
        let [below, above] = curves[k];
        let below = step.edge([low[k], low[next]], below.0, below.1);
        let above = step.edge([high[k], high[next]], above.0, above.1);
        rims.push((below, above, step.line([low[k], high[k]], [feet[k], heads[k]])));
    }
    let floor: Vec<(Arc, bool)> = (0..count).rev().map(|k| (rims[k].0, false)).collect();
    let lid: Vec<(Arc, bool)> = (0..count).map(|k| (rims[k].1, true)).collect();
    let (floor, lid) = (step.ring(&floor), step.ring(&lid));
    let mut faces = vec![step.flat(&[floor], [0.0; 3], opposite(Z), X), step.flat(&[lid], [0.0, 0.0, height], Z, X)];
    for k in 0..count {
        let ring = step.ring(&[(rims[k].0, true), (rims[(k + 1) % count].2, true), (rims[k].1, false), (rims[k].2, false)]);
        let (curve, is_along) = curves[k][0];
        // Turned around once more by a sweep down
        let is_up = !step.coin();
        let way = step.way(if is_up { Z } else { opposite(Z) });
        let way = step.add(format!("VECTOR('',#{},{:?})", way, height));
        let surface = step.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{},#{})", curve, way));
        faces.push(step.face(&[ring], surface, is_along == is_up));
    }
    let solid = step.solid(&faces, "");
    let import = step.read(&[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    is_close(&name, volume(&name, &import, 0), area * height);
    check(&name, &import, [count + 2, 3 * count, 2 * count]);
}

/// Domes of an ellipse that turns, which the file writes whole or cut
fn domes(seed: u64) {
    for kind in ["whole", "half", "cut", "cut against"] {
        let name = format!("{} dome with seed {}", kind, seed);
        let mut step = Step::new(seed, true);
        let (radius, height) = (2.0, 1.0);
        let (rim, top) = (step.vertex([radius, 0.0, 0.0]), step.vertex([0.0, 0.0, height]));
        let around = step.circle([rim; 2], [0.0; 3], Z, X, [radius; 2]);
        let seam = step.circle([rim, top], [0.0; 3], opposite(Y), X, [radius, height]);
        let axes = step.axes([0.0; 3], opposite(Y), X);
        let whole = step.add(format!("ELLIPSE('',#{},{:?},{:?})", axes, radius, height));
        let is_along = kind != "cut against";
        let [from, to] = match kind {
            "half" => [-PI / 2.0, PI / 2.0],
            "cut" => [0.0, PI / 2.0],
            _ => [PI / 2.0, 0.0],
        };
        let curve = if kind == "whole" { whole } else {
            step.add(format!(
                "TRIMMED_CURVE('',#{},(PARAMETER_VALUE({:?})),(PARAMETER_VALUE({:?})),{},.PARAMETER.)", whole, from, to, flag(is_along),
            ))
        };
        let is_up = !step.coin();
        let (origin, z) = (step.point([0.0, 0.0, 7.0]), step.way(if is_up { Z } else { opposite(Z) }));
        let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
        let surface = step.add(format!("SURFACE_OF_REVOLUTION('',#{},#{})", curve, axis));
        // Up along the ellipse and counterclockwise around the axis, the normal points out.
        let ring = step.ring(&[(around, true), (seam, true), (seam, false)]);
        let dome = step.face(&[ring], surface, is_up == is_along);
        let floor = step.ring(&[(around, false)]);
        let faces = [dome, step.flat(&[floor], [0.0; 3], opposite(Z), X)];
        let solid = step.solid(&faces, "");
        let import = step.read(&[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        is_close(&name, volume(&name, &import, 0), 2.0 / 3.0 * PI * radius * radius * height);
        check(&name, &import, [2, 1, 0]);
    }
}

/// Units, products, assemblies, mapped items, sheets, and what is left out
fn files(seed: u64) {
    // A part in inches and degrees, whose cone has its angle in degrees
    let mut step = Step::new(seed, true);
    let faces = cone(&mut step, 1.0, 2.0, 0.5f64.atan() * 180.0 / PI);
    let solid = step.solid(&faces, "");
    let context = step.imperial();
    let representation = step.representation(&[solid], context);
    step.product("funnel", representation);
    let import = read(step.text().as_bytes()).expect("a cone in inches");
    is_close("cone in inches", volume("cone in inches", &import, 0), 2.0 * PI / 3.0);
    assert_eq!(import.unit, "in");
    is_close("an inch", import.metres, 0.0254);
    is_close("uncertainty", import.uncertainty, 1e-6);
    assert_eq!(import.model.topology().bodies[Id::<Body>::new(0)].name, "funnel");

    // Two placed uses of a block in inches, in an assembly in millimetres beside a block of its own. The product says which of the two
    // representations is the part.
    for is_swapped in [false, true] {
        let mut step = Step::new(seed, true);
        step.place = Place::HOME;
        let metric = step.metric();
        let own = block(&mut step, [0.0; 3], [1.0, 1.0, 1.0], 0.0);
        let own = step.solid(&own, "own");
        let part = block(&mut step, [0.0; 3], [1.0, 2.0, 3.0], 0.0);
        let part = step.solid(&part, "part");
        let imperial = step.imperial();
        let mut uses = Vec::new();
        for _ in 0..2 {
            let (from, to) = (step.random.place(), step.random.place());
            let axes = [from, to].map(|place| step.axes(place.origin, place.z, place.x));
            uses.push((from, to, axes));
        }
        let items: Vec<Entity> = std::iter::once(own).chain(uses.iter().map(|one| one.2[1])).collect();
        let whole = step.representation(&items, metric);
        let items: Vec<Entity> = std::iter::once(part).chain(uses.iter().map(|one| one.2[0])).collect();
        let child = step.representation(&items, imperial);
        let definitions = [step.product("whole", whole), step.product("part", child)];
        for (_, _, [from, to]) in &uses {
            let (first, second) = if is_swapped { ((to, whole), (from, child)) } else { ((from, child), (to, whole)) };
            let moved = step.add(format!("ITEM_DEFINED_TRANSFORMATION('','',#{},#{})", first.0, second.0));
            let relation = step.add(format!(
                "(REPRESENTATION_RELATIONSHIP('','',#{},#{}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{}) \
                 SHAPE_REPRESENTATION_RELATIONSHIP())",
                first.1, second.1, moved,
            ));
            let usage = step.add(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#{},#{},$)", definitions[0], definitions[1]));
            let shape = step.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{})", usage));
            step.add(format!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{},#{})", relation, shape));
        }
        let import = read(step.text().as_bytes()).unwrap_or_else(|fault| panic!("an assembly: {}", fault));
        let bodies = &import.model.topology().bodies;
        let names: Vec<&str> = bodies.items().iter().map(|body| body.name.as_str()).collect();
        assert_eq!(names, ["own", "part", "part:2"]);
        assert_eq!(import.unit, "mm");
        is_close("own block", volume("own block", &import, 0), 1.0);
        let inch = 25.4f64;
        for (k, (from, to, _)) in uses.iter().enumerate() {
            is_close("placed block", volume("placed block", &import, k + 1), 6.0 * inch.powi(3));
            // Origins of the part are in inches, and those of the whole in millimetres.
            for (at, is_inside) in [([0.1, 0.1, 0.1], true), ([0.9, 1.9, 2.9], true), ([1.1, 1.0, 1.0], false), ([0.5, 0.5, 3.1], false)] {
                let place = to.point(scale(from.local(at), inch));
                let expected = if is_inside { Where::Inside } else { Where::Outside };
                assert_eq!(import.model.classify(Id::new(k + 1), place, 1e-6), expected, "{:?} of a placed block", at);
            }
        }
    }

    // A mapped item, and a relation without a placement that ties the shape to its product
    let mut step = Step::new(seed, true);
    step.place = Place::HOME;
    let context = step.metric();
    let faces = block(&mut step, [0.0; 3], [1.0, 2.0, 3.0], 0.0);
    let solid = step.solid(&faces, "");
    let child = step.representation(&[solid], context);
    let places = [step.random.place(), step.random.place()];
    let axes = places.map(|place| step.axes(place.origin, place.z, place.x));
    let map = step.add(format!("REPRESENTATION_MAP(#{},#{})", axes[0], child));
    let mapped = step.add(format!("MAPPED_ITEM('',#{},#{})", map, axes[1]));
    let whole = step.representation(&[mapped], context);
    let named = step.representation(&[axes[0]], context);
    step.add(format!("SHAPE_REPRESENTATION_RELATIONSHIP('','',#{},#{})", named, whole));
    step.product("tied", named);
    let import = read(step.text().as_bytes()).expect("a mapped item");
    assert_eq!(import.model.topology().bodies.len(), 1);
    let place = places[1].point(places[0].local([0.9, 1.9, 2.9]));
    assert_eq!(import.model.classify(Id::new(0), place, 1e-6), Where::Inside);

    // One solid in two representations of a product is one solid. A sheet beside it is left out, and one alone isn't.
    for has_solid in [true, false] {
        let mut step = Step::new(seed, true);
        let context = step.metric();
        let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
        let lid = block(&mut step, [0.0, 0.0, 9.0], [4.0, 3.0, 2.0], 1.0)[1];
        let shell = step.shell(&[lid], "OPEN_SHELL");
        let sheet = step.add(format!("SHELL_BASED_SURFACE_MODEL('',(#{}))", shell));
        let solid = step.solid(&faces, "");
        let items = if has_solid { vec![solid, sheet] } else { vec![sheet] };
        let first = step.representation(&items, context);
        let second = step.representation(&items, context);
        step.add(format!("SHAPE_REPRESENTATION_RELATIONSHIP('','',#{},#{})", first, second));
        let import = read(step.text().as_bytes()).expect("a solid and a sheet");
        let bodies = &import.model.topology().bodies;
        assert_eq!(bodies.len(), 1);
        let kind = bodies[Id::<Body>::new(0)].kind;
        assert_eq!(kind, if has_solid { BodyKind::Solid } else { BodyKind::Sheet });
        assert_eq!(import.notes.iter().map(|note| note.reason).collect::<Vec<Reason>>(), if has_solid { vec![LEFT_OUT] } else { vec![] });
        if !has_solid {
            is_close("sheet", area(&import), 12.0 - PI);
            check("sheet", &import, [1, 5, 4]);
        }
    }
}

/// The number of the k-th entity of a kind
fn find(step: &Step, kind: &str, k: usize) -> usize {
    let mut found = step.entities.iter().enumerate().filter(|(_, text)| text.starts_with(&format!("{}(", kind)));
    found.nth(k).expect("there is one").0
}

fn flipped(text: &str) -> String {
    let end = text.len() - 4;
    format!("{}{}", &text[..end], if &text[end..] == ".T.)" { ".F.)" } else { ".T.)" })
}

fn refusals(seed: u64) {
    let block_with = |flaw: &dyn Fn(&mut Step, &mut Vec<Entity>)| {
        let mut step = Step::new(seed, false);
        let mut faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
        flaw(&mut step, &mut faces);
        let solid = step.solid(&faces, "");
        step.read(&[solid])
    };
    let refused = |what: &str, result: Result<Import, fault::Fault>, reason: Reason| match result {
        Ok(_) => panic!("{} is accepted", what),
        Err(fault) => assert_eq!(fault.reason, reason, "{}: {}", what, fault),
    };
    let replace = |step: &mut Step, at: usize, old: &str, new: &str| {
        assert!(step.entities[at].contains(old), "{} has no {}", step.entities[at], old);
        step.entities[at] = step.entities[at].replace(old, new);
    };
    assert!(block_with(&|_, _| {}).is_ok());
    refused("a missing face", block_with(&|_, faces| drop(faces.pop())), OPEN_SHELL);
    let moved_vertex = block_with(&|step, _| {
        let at = find(step, "VERTEX_POINT", 0);
        let point = step.point([0.1, -0.1, 0.0]);
        step.entities[at] = format!("VERTEX_POINT('',#{})", point);
    });
    refused("a vertex off its edges", moved_vertex, EDGE_OFF_CURVE);
    let raised_lid = block_with(&|step, _| {
        let at = find(step, "PLANE", 1);
        let axes = step.axes([0.0, 0.0, 2.1], Z, X);
        step.entities[at] = format!("PLANE('',#{})", axes);
    });
    refused("a face off its edges", raised_lid, EDGE_OFF_SURFACE);
    // The hole of the lid, or its rim, turned around
    let turned_rim = block_with(&|step, faces| {
        let lid = step.entities[faces[1] - 1].clone();
        let first: usize = lid[lid.find('#').unwrap() + 1..lid.rfind(",#").unwrap()].split(&[',', ')'][..]).next().unwrap().parse().unwrap();
        step.entities[first - 1] = flipped(&step.entities[first - 1]);
    });
    assert!(matches!(&turned_rim, Err(fault) if [LOOPS_REVERSED, OPEN_SHELL, OPEN_FACE].contains(&fault.reason)), "{:?}", turned_rim.err());
    let turned_face = block_with(&|step, faces| step.entities[faces[2] - 1] = flipped(&step.entities[faces[2] - 1]));
    refused("a face with its normal turned around", turned_face, LOOPS_REVERSED);
    // Within what files may be off by, a gap is no reason to refuse, and it is reported.
    let gap = block_with(&|step, _| {
        let at = find(step, "PLANE", 1);
        let axes = step.axes([0.0, 0.0, 2.00005], Z, X);
        step.entities[at] = format!("PLANE('',#{})", axes);
    })
    .expect("a small gap");
    let gaps: Vec<f64> = gap.model.topology().faces.ids().map(|face| gap.model.gap_of_face(face).0).collect();
    assert!((gaps[1] - 5e-5).abs() < 1e-12 && gaps[0] < 1e-12, "{:?}", gaps);
    let volume = gap.model.volume(Id::new(0));
    assert!(volume.error > 5e-5 * 14.0 / 3.0 && volume.error < 1e-2 && (volume.value - 24.0 + 2.0 * PI).abs() < volume.error, "{:?}", volume);
    // An edge that says that its line runs the other way
    let sense = block_with(&|step, _| {
        let at = find(step, "EDGE_CURVE", 0);
        step.entities[at] = flipped(&step.entities[at]);
    })
    .expect("an edge against its line");
    assert_eq!(sense.notes.iter().map(|note| note.reason).collect::<Vec<Reason>>(), [SENSE_IGNORED]);
    is_close("with a turned line", self::volume("with a turned line", &sense, 0), 24.0 - 2.0 * PI);

    let content = geom_source::CONTENT;
    let missing = block_with(&|step, _| {
        let at = find(step, "PLANE", 0);
        step.entities[at] = String::from("PLANE('',#99999)");
    });
    refused("a missing entity", missing, content);
    let negative = block_with(&|step, _| {
        let at = find(step, "CYLINDRICAL_SURFACE", 0);
        replace(step, at, ",1.0)", ",-1.0)");
    });
    refused("a negative radius", negative, content);
    let flat_axes = block_with(&|step, _| {
        let at = find(step, "PLANE", 0);
        let axes = step.axes([0.0; 3], [0.0; 3], X);
        step.entities[at] = format!("PLANE('',#{})", axes);
    });
    refused("an axis without direction", flat_axes, content);
    let unknown = block_with(&|step, _| {
        let at = find(step, "PLANE", 0);
        step.entities[at] = String::from("OFFSET_SURFACE('',#1,1.,.F.)");
    });
    refused("an unknown surface", unknown, fault::NOT_SUPPORTED);
    let no_units = {
        let mut step = Step::new(seed, false);
        let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
        let solid = step.solid(&faces, "");
        let context = step.add(String::from("(GEOMETRIC_REPRESENTATION_CONTEXT(3) REPRESENTATION_CONTEXT('',''))"));
        step.representation(&[solid], context);
        read(step.text().as_bytes())
    };
    refused("no units", no_units, content);
    let empty = Step::new(seed, false).read(&[]);
    refused("nothing", empty, NO_BODIES);
}

fn main() {
    let first: u64 = std::env::args().nth(1).and_then(|seed| seed.parse().ok()).unwrap_or(1);
    solids(first, false);
    for seed in first..first + 6 {
        solids(seed, true);
        prism(seed);
        domes(seed);
        files(seed);
    }
    refusals(first);
    println!("step_import_test: ok");
}
