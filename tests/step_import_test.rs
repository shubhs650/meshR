//! crates: arena fault geom_api geom_shape step_file geom_model geom_source step_samples virtual_topo prep model_samples
//! build: release
//! Small STEP files written here, in all the ways in which a file may say the same: solids whose volumes, areas and edges are known,
//! and files with one flaw, each of which has its reason. A seed may be given.

use std::f64::consts::{PI, TAU};

use arena::Id;
use fault::Reason;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale};
use geom_api::{Body, BodyKind, Face, Geometry, OPEN_SHELL, Where};
use geom_shape::{Place, kept};
use geom_source::{EDGE_OFF_CURVE, EDGE_OFF_SURFACE, Import, LEFT_OUT, LOOPS_REVERSED, NO_BODIES, OPEN_FACE, SENSE_IGNORED, read, read_open};
use step_samples::{Arc, Entity, Step, X, Y, Z, flag, list, opposite};

/// Closes the file around some solids or sheets, and reads it.
fn read_step(mut step: Step, items: &[Entity]) -> Result<Import, fault::Fault> {
    if step.varies && step.coin() {
        raise(&mut step);
    }
    // Some programs write that their files are exact.
    if step.varies && step.uncertainty == 1e-6 && step.coin() {
        step.uncertainty = 1e-20;
    }
    let context = step.metric();
    step.representation(items, context);
    read(step.text().as_bytes())
}

/// Writes each surface that has a radius, and each plane, as another one that is moved along its normal.
fn raise(step: &mut Step) {
    for at in 0..step.entities.len() {
        let text = step.entities[at].clone();
        let by = 0.4 * step.random.next();
        let kind = text.split('(').next().unwrap_or("");
        let base = if kind == "PLANE" {
            // Its axes are "('',#point,#z,#x)", and the point moves against z.
            let axes: usize = text.trim_end_matches(')').rsplit('#').next().unwrap().parse().expect("a plane has axes");
            let parts: Vec<usize> = step.entities[axes - 1].split('#').skip(1).map(|part| part.trim_end_matches([')', ',']).parse().unwrap()).collect();
            let numbers = |entity: usize| -> Vec<f64> {
                step.entities[entity - 1].rsplit('(').next().unwrap().trim_end_matches(')').split(',').map(|part| part.parse().unwrap()).collect()
            };
            let (origin, z) = (numbers(parts[0]), numbers(parts[1]));
            let size = z.iter().map(|part| part * part).sum::<f64>().sqrt();
            let moved: Vec<String> = (0..3).map(|k| format!("{:?}", origin[k] - by * z[k] / size)).collect();
            let point = step.add(format!("CARTESIAN_POINT('',({}))", moved.join(",")));
            let axes = step.add(format!("AXIS2_PLACEMENT_3D('',#{},#{},#{})", point, parts[1], parts[2]));
            format!("PLANE('',#{})", axes)
        } else if ["CYLINDRICAL_SURFACE", "SPHERICAL_SURFACE", "TOROIDAL_SURFACE"].contains(&kind) {
            let (start, radius) = text.trim_end_matches(')').rsplit_once(',').unwrap();
            let radius: f64 = radius.parse().expect("a radius");
            // A torus that crosses itself isn't what its offset is.
            if kind == "TOROIDAL_SURFACE" && start.rsplit(',').next().unwrap().parse::<f64>().unwrap() <= 1.5 * radius {
                continue;
            }
            format!("{},{:?})", start, radius - radius * by)
        } else {
            continue;
        };
        let by = if kind == "PLANE" { by } else { text.trim_end_matches(')').rsplit_once(',').unwrap().1.parse::<f64>().unwrap() * by };
        let base = step.add(base);
        step.entities[at] = format!("OFFSET_SURFACE('',#{},{:?},.F.)", base, by);
    }
}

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

fn volume_of(import: &Import) -> f64 {
    import.model.volume(Id::new(0)).value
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
    model_samples::fits(what, model);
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
    let import = read_step(step, &[solid]).expect("a block with a hole");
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
    let import = read_step(step, &[solid]).expect("a block of turned faces");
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
        let import = read_step(step, &[solid]).expect("a hollow ball");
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
    let import = read_step(step, &[solid]).expect("a cone");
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
    let import = read_step(step, &[solid]).expect("a ring");
    is_close(&name, volume(&name, &import, 0), 6.0 * PI * PI);
    check(&name, &import, [1, 0, 0]);

    // A side that is swept, and one that is turned, between the same ellipses or circles
    for (kind, radii) in [("swept", [2.0, 1.0]), ("swept", [1.0, 1.0]), ("turned", [1.0, 1.0]), ("turned and raised", [1.0, 1.0])] {
        let name = what(&format!("{} {:?}", kind, radii));
        let mut step = Step::new(seed, varies);
        let centres = [[0.0; 3], [0.0, 0.0, 3.0]];
        let starts = centres.map(|centre| add(centre, [radii[0], 0.0, 0.0]));
        let ends = starts.map(|start| step.vertex(start));
        let rings = [0, 1].map(|k| step.circle([ends[k]; 2], centres[k], Z, X, radii));
        let seam = step.line(ends, starts);
        let (is_up, is_against) = (!step.coin(), step.coin());
        let way = step.vector(if is_up { Z } else { opposite(Z) }, 1.0);
        let surface = if kind == "swept" {
            // The curve runs around z, so that the normal points out, or the other way.
            let axes = step.axes([0.0, 0.0, 1.0], Z, X);
            let curve = step.add(if radii[0] == radii[1] {
                format!("CIRCLE('',#{},{:?})", axes, radii[0])
            } else {
                format!("ELLIPSE('',#{},{:?},{:?})", axes, radii[0], radii[1])
            });
            let curve = if is_against { step.cut(curve, [step.turn, 0.0], false) } else { curve };
            step.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{},#{})", curve, way))
        } else {
            let by = if kind == "turned" { 0.0 } else { 0.3 };
            let start = step.point([1.0 - by, 0.0, -1.0]);
            let curve = step.add(format!("LINE('',#{},#{})", start, way));
            let (origin, z) = (step.point([0.0, 0.0, 7.0]), step.way(if is_against { opposite(Z) } else { Z }));
            let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
            let surface = step.add(format!("SURFACE_OF_REVOLUTION('',#{},#{})", curve, axis));
            // Up along the line and counterclockwise around the axis, the normal points out.
            let by = if is_up == is_against { -by } else { by };
            if by == 0.0 { surface } else { step.add(format!("OFFSET_SURFACE('',#{},{:?},.F.)", surface, by)) }
        };
        let around = step.ring(&[(rings[0], true), (seam, true), (rings[1], false), (seam, false)]);
        let around = step.face(&[around], surface, is_up != is_against);
        let (floor, lid) = (step.ring(&[(rings[0], false)]), step.ring(&[(rings[1], true)]));
        let faces = [around, step.flat(&[floor], centres[0], opposite(Z), X), step.flat(&[lid], centres[1], Z, X)];
        let solid = step.solid(&faces, "");
        let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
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
    let import = read_step(step, &[solid]).expect("a block with a spline");
    is_close(&name, volume(&name, &import, 0), 24.0 - 2.0 * PI);
    check(&name, &import, [7, 14, 8]);
}

/// Twice the area between the line from `a` to `b` and a curve of degree 2 with one inner point, to the right of the line
fn bow(a: [f64; 2], c: [f64; 2], b: [f64; 2]) -> f64 {
    2.0 / 3.0 * ((c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0]))
}

/// A prism over an outline with one edge of each kind of curve, and its sides swept from the same curves. It may lean over. With its
/// faces comes its volume.
fn prism(step: &mut Step, lean: [f64; 2]) -> (Vec<Entity>, f64) {
    let height = 1.5;
    let over = |[x, y]: [f64; 2], z: f64| [x + lean[0] * z, y + lean[1] * z, z];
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
    // The last one is what a side is swept from, which may be far below it.
    let deep = if step.coin() { 0.0 } else { -5.0 };
    let mut curves: Vec<[(Entity, bool); 3]> = Vec::new();
    for k in 0..count {
        curves.push([0.0, height, deep].map(|z| {
            let at = |x: f64, y: f64| over([x, y], z);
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
                    let points = points(step, &[[4.0, 4.0], [4.0, 5.0], [3.0, 5.0]]);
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
                            // Whole turns more at one end change nothing.
                            let more = if step.coin() { [2.0, 0.0] } else { [0.0, 1.0] };
                            let ends = [0.7 / TAU + more[0], 0.7 / TAU + 0.5 + more[1]].map(|part| part * step.turn);
                            (step.add(format!("CIRCLE('',#{},0.5)", axes)), ends)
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
                    // Two pieces that share a point, and are halves of one bow
                    let points = points(step, &[corners[4], [-0.5, 4.5], [-1.0, 4.25], [-1.5, 4.0], corners[5]]);
                    (step.add(format!("BEZIER_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                5 => {
                    let points = points(step, &[corners[5], [-3.0, 2.5], [-3.0, 1.5], corners[6]]);
                    (step.add(format!("QUASI_UNIFORM_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                6 => {
                    let points = points(step, &[[-2.0, 2.0], [-2.0, 0.0], [0.0, 0.0]]);
                    (step.add(format!("UNIFORM_CURVE('',2,{},.UNSPECIFIED.,.F.,.F.)", points)), true)
                }
                _ => {
                    let points = points(step, &[corners[7], [-0.7, -0.3], [-0.3, -0.3], [0.0, 0.0]]);
                    (step.add(format!("POLYLINE('',{})", points)), true)
                }
            }
        }));
    }
    let places = |z: f64| corners.map(|corner| over(corner, z));
    let (feet, heads) = (places(0.0), places(height));
    let (low, high) = (feet.map(|at| step.vertex(at)), heads.map(|at| step.vertex(at)));
    let mut rims = Vec::new();
    for k in 0..count {
        let next = (k + 1) % count;
        let [below, above, _] = curves[k];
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
        let (curve, is_along) = curves[k][2];
        // Turned around once more by a sweep down
        let is_up = !step.coin();
        let up = over([0.0; 2], 1.0);
        let way = step.vector(if is_up { up } else { opposite(up) }, height);
        let surface = step.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{},#{})", curve, way));
        faces.push(step.face(&[ring], surface, is_along == is_up));
    }
    (faces, area * height)
}

fn prisms(seed: u64) {
    for lean in [[0.0; 2], [0.4, -0.7]] {
        let name = format!("prism that leans by {:?} with seed {}", lean, seed);
        let mut step = Step::new(seed, true);
        let (faces, truth) = prism(&mut step, lean);
        let solid = step.solid(&faces, "");
        let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        is_close(&name, volume(&name, &import, 0), truth);
        check(&name, &import, [10, 24, 16]);
    }
    // In inches and degrees, in a file whose first unit is a millimetre
    let mut step = Step::new(seed, true);
    let metric = step.metric();
    let own = block(&mut step, [0.0; 3], [1.0, 1.0, 1.0], 0.0);
    let own = step.solid(&own, "own");
    step.representation(&[own], metric);
    step.turn = 360.0;
    let (faces, truth) = prism(&mut step, [0.0; 2]);
    let solid = step.solid(&faces, "");
    let imperial = step.imperial();
    step.representation(&[solid], imperial);
    let import = read(step.text().as_bytes()).unwrap_or_else(|fault| panic!("a prism in inches with seed {}: {}", seed, fault));
    let found = import.model.volume(Id::new(1)).value;
    assert!((found / truth / 25.4f64.powi(3) - 1.0).abs() < 1e-9, "a prism in inches has a volume of {} in place of {}", found, truth);
}

/// How the round side of a quarter of a disc is written
#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    /// Swept from the curve, or from a smaller one and then moved out
    Swept,
    Raised,
    /// A spline in both directions, or a smaller one that is moved out
    Spline,
    RaisedSpline,
}

/// Knots of a quarter of a circle, with the control points that go with them: 0 to 4 are those of its two halves, and the others are far away.
struct Knots {
    what: &'static str,
    counts: &'static [usize],
    points: &'static [usize],
}

const KNOTS: [Knots; 6] = [
    Knots { what: "no knot too many", counts: &[3, 2, 3], points: &[0, 1, 2, 3, 4] },
    Knots { what: "a point twice in the middle", counts: &[3, 3, 3], points: &[0, 1, 2, 2, 3, 4] },
    Knots { what: "a point for nothing in the middle", counts: &[3, 4, 3], points: &[0, 1, 2, 9, 2, 3, 4] },
    Knots { what: "a point for nothing at the start", counts: &[4, 2, 3], points: &[9, 0, 1, 2, 3, 4] },
    Knots { what: "two points for nothing at the end", counts: &[3, 2, 5], points: &[0, 1, 2, 3, 4, 9, 9] },
    Knots { what: "a point too many everywhere", counts: &[4, 4, 4], points: &[9, 0, 1, 2, 9, 2, 3, 4, 9] },
];

/// The quarter of a disc of radius 2 and height 1.5. The second half of its arcs starts `gap` beside the first one.
fn quarter(seed: u64, knots: &Knots, side: Side, gap: f64) -> Result<Import, fault::Fault> {
    let mut step = Step::new(seed, true);
    let (radius, height) = (2.0, 1.5);
    let half = (PI / 8.0).cos();
    let is_twice = knots.points.iter().filter(|&&k| k == 2).count() == 2;
    // The points and weights of the arc of some radius at some height
    let arc = |radius: f64, z: f64| -> Vec<(Vector, f64)> {
        let mut has_passed = false;
        knots.points.iter().map(|&k| {
            if k == 9 {
                return ([70.0, -30.0, 20.0], 1.0);
            }
            let (angle, far) = (k as f64 * PI / 8.0, if k % 2 == 1 { radius / half } else { radius });
            let beside = if k == 2 && has_passed && is_twice { gap } else { 0.0 };
            has_passed |= k == 2;
            ([far * angle.cos() + beside, far * angle.sin(), z], if k % 2 == 1 { half } else { 1.0 })
        }).collect()
    };
    let numbers = |values: &[f64]| values.iter().map(|value| format!("{:?}", value)).collect::<Vec<_>>().join(",");
    let counts = knots.counts.iter().map(|count| count.to_string()).collect::<Vec<_>>().join(",");
    let curve = |step: &mut Step, radius: f64, z: f64| {
        let all = arc(radius, z);
        let points: Vec<Entity> = all.iter().map(|&(at, _)| step.point(at)).collect();
        let weights: Vec<f64> = all.iter().map(|&(_, weight)| weight).collect();
        step.add(format!(
            "(BOUNDED_CURVE() B_SPLINE_CURVE(2,{},.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS(({}),(0.,1.,3.),.UNSPECIFIED.) CURVE() \
             GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({})) REPRESENTATION_ITEM(''))",
            list(&points), counts, numbers(&weights),
        ))
    };
    let feet = [[0.0; 3], [radius, 0.0, 0.0], [0.0, radius, 0.0]];
    let heads = feet.map(|foot| add(foot, [0.0, 0.0, height]));
    let (low, high) = (feet.map(|at| step.vertex(at)), heads.map(|at| step.vertex(at)));
    let mut rims = [([feet, heads][0], low), (heads, high)].map(|(at, ends)| {
        let round = curve(&mut step, radius, at[0][2]);
        [step.line([ends[0], ends[1]], [at[0], at[1]]), step.edge([ends[1], ends[2]], round, true), step.line([ends[2], ends[0]], [at[2], at[0]])]
    });
    let [below, above] = &mut rims;
    let posts = [0, 1, 2].map(|k| step.line([low[k], high[k]], [feet[k], heads[k]]));
    let floor = step.ring(&[(below[2], false), (below[1], false), (below[0], false)]);
    let lid = step.ring(&[(above[0], true), (above[1], true), (above[2], true)]);
    let walls = [0, 1, 2].map(|k| step.ring(&[(below[k], true), (posts[(k + 1) % 3], true), (above[k], false), (posts[k], false)]));
    let by = if matches!(side, Side::Raised | Side::RaisedSpline) { 0.7 } else { 0.0 };
    // A spline whose control points are some arcs, with the knots of the other direction after those of the arc
    let patch = |step: &mut Step, rows: &[Vec<(Vector, f64)>], knots: &str| {
        let mut lines = Vec::new();
        let mut weights = Vec::new();
        for k in 0..rows[0].len() {
            let points: Vec<Entity> = rows.iter().map(|row| step.point(row[k].0)).collect();
            lines.push(list(&points));
            weights.push(format!("({})", numbers(&rows.iter().map(|row| row[k].1).collect::<Vec<_>>())));
        }
        step.add(format!(
            "(BOUNDED_SURFACE() B_SPLINE_SURFACE(2,1,({}),.UNSPECIFIED.,.F.,.F.,.F.) \
             B_SPLINE_SURFACE_WITH_KNOTS(({}),{},.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() \
             RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE())",
            lines.join(","), counts, knots, weights.join(","),
        ))
    };
    // Swept down, its normal points in.
    let is_out = !matches!(side, Side::Swept | Side::Raised) || !step.coin();
    let surface = if matches!(side, Side::Swept | Side::Raised) {
        let base = curve(&mut step, radius - by, 0.5);
        let way = step.vector(if is_out { Z } else { opposite(Z) }, 1.0);
        step.add(format!("SURFACE_OF_LINEAR_EXTRUSION('',#{},#{})", base, way))
    } else {
        // Along the axis, the first line of points counts for nothing, and one in the middle is there twice.
        let rows = [arc(1.0, 40.0), arc(radius - by, 0.0), arc(radius - by, 0.3), arc(radius - by, 0.4), arc(radius - by, 0.4), arc(radius - by, height)];
        patch(&mut step, &rows, "(3,1,2,2),(0.,1.,3.),(0.,0.5,1.,2.)")
    };
    let surface = if by > 0.0 { step.add(format!("OFFSET_SURFACE('',#{},{:?},.F.)", surface, if is_out { by } else { -by })) } else { surface };
    let lid = if side == Side::Spline {
        // A flat one, one of whose sides is a single point. This is written the other way around, so that the arc runs along v.
        let tip: Vec<(Vector, f64)> = arc(radius, height).into_iter().map(|(_, weight)| (heads[0], weight)).collect();
        let rows = [arc(radius, height), tip];
        let mut lines = Vec::new();
        let mut weights = Vec::new();
        for row in &rows {
            let points: Vec<Entity> = row.iter().map(|&(at, _)| step.point(at)).collect();
            lines.push(list(&points));
            weights.push(format!("({})", numbers(&row.iter().map(|&(_, weight)| weight).collect::<Vec<_>>())));
        }
        let surface = step.add(format!(
            "(BOUNDED_SURFACE() B_SPLINE_SURFACE(1,2,({}),.UNSPECIFIED.,.F.,.F.,.F.) \
             B_SPLINE_SURFACE_WITH_KNOTS((2,2),({}),(0.,1.),(0.,1.,3.),.UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() \
             RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE())",
            lines.join(","), counts, weights.join(","),
        ));
        step.face(&[lid], surface, false)
    } else {
        step.flat(&[lid], heads[0], Z, X)
    };
    let faces = [
        step.flat(&[floor], feet[0], opposite(Z), X),
        lid,
        step.flat(&[walls[0]], feet[0], opposite(Y), X),
        step.face(&[walls[1]], surface, is_out),
        step.flat(&[walls[2]], feet[0], opposite(X), Y),
    ];
    let solid = step.solid(&faces, "");
    read_step(step, &[solid])
}

/// A flat lid whose spline has knots that go down by a little at one end
fn falling_knots(by: f64) -> Result<Import, fault::Fault> {
    let mut step = Step::new(0, false);
    let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
    let points = [[-1.0, -1.0], [-1.0, 5.0], [6.0, -1.0], [6.0, 5.0]].map(|[x, y]| step.point([x, y, 2.0]));
    let surface = step.add(format!(
        "B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#{0},#{1}),(#{0},#{1}),(#{2},#{3})),.UNSPECIFIED.,.F.,.F.,.F.,(2,1,2),(2,2),(0.,{4:?},0.001),(0.,1.),.UNSPECIFIED.)",
        points[0], points[1], points[2], points[3], -by,
    ));
    let lid = step.entities[faces[1] - 1].clone();
    let end = lid.rfind(",#").expect("it has a surface");
    step.entities[faces[1] - 1] = format!("{},#{},.T.)", &lid[..end], surface);
    let solid = step.solid(&faces, "");
    read_step(step, &[solid])
}

/// Splines with more equal knots than they can use, and surfaces that are offset from others
fn knotted(seed: u64) {
    // A piece whose knots are all equal is as good as one from 0 to 1, but there can't be several.
    let all = kept(2, &[7.0; 6], 3).expect("a single piece");
    assert!(all.knots == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0] && all.places == [0, 1, 2] && all.jumps.is_empty());
    assert!(kept(2, &[7.0; 7], 4).is_none() && kept(2, &[0.0, 0.0, 0.0, 1.0, 1.0], 3).is_none() && kept(1, &[0.0, 1.0, 0.5, 2.0], 2).is_none());
    let content = geom_source::CONTENT;
    is_close("a lid", volume_of(&falling_knots(3.9e-18).expect("knots that go down by rounding")), 24.0 - 2.0 * PI);
    assert_eq!(falling_knots(1e-5).err().expect("knots that go down").reason, content);
    // Each of them has its turn with some seed.
    let sides = [Side::Swept, Side::Raised, Side::Spline, Side::RaisedSpline];
    let side = sides[seed as usize % sides.len()];
    for knots in &KNOTS {
        let name = format!("a quarter with {}, {:?}, with seed {}", knots.what, side, seed);
        let import = quarter(seed, knots, side, 0.0).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        // What the rule says of its own error is careful, most of all for a surface that is moved out.
        let found = import.model.volume(Id::new(0));
        assert!(found.error < 1e-6, "{}: the error of a volume is {:e}", name, found.error);
        is_close(&name, found.value, 1.5 * PI);
        check(&name, &import, [5, 9, 6]);
        // A jump is a fault, unless it is nothing but rounding.
        if knots.points.iter().filter(|&&k| k == 2).count() == 2 {
            quarter(seed, knots, side, 1e-7).unwrap_or_else(|fault| panic!("{} and a jump of 1e-7: {}", name, fault));
            match quarter(seed, knots, side, 0.01) {
                Ok(_) => panic!("{} and a jump of 0.01 is accepted", name),
                Err(fault) => assert!(fault.reason == content && fault.detail.contains("jumps"), "{} and a jump of 0.01: {}", name, fault),
            }
        }
    }
}

/// The volume between a floor and a spheroid that turns around z, with half axes `a` and `c`, whose surface is moved out by a distance
fn raised_dome(a: f64, c: f64, by: f64) -> f64 {
    let count = 4000;
    let step = PI / 2.0 / count as f64;
    // Along an angle t, the point is (a cos t, c sin t) and its normal (c cos t, a sin t) / s.
    let part = |k: usize| {
        let (sin, cos) = (k as f64 * step).sin_cos();
        let size = (c * cos).hypot(a * sin);
        let radius = a * cos + by * c * cos / size;
        let turns = (c * c - a * a) * sin * cos / size.powi(3);
        let rises = c * cos + by * (a * cos / size + a * sin * turns);
        let weight = if k == 0 || k == count { 1.0 } else if k % 2 == 1 { 4.0 } else { 2.0 };
        weight * PI * radius * radius * rises
    };
    (0..=count).map(part).sum::<f64>() * step / 3.0
}

/// Domes whose surface is a distance away from a spheroid. Its seam is no ellipse, and the file has it as a spline.
fn raised_domes(seed: u64) {
    for (a, c, by) in [(2.0, 1.0, 0.5), (1.0, 1.5, 0.25), (3.0, 2.0, -0.4)] {
        let name = format!("a dome {} away from half axes {} and {} with seed {}", by, a, c, seed);
        let mut step = Step::new(seed, true);
        let place = |t: f64| -> [Vector; 2] {
            let (sin, cos) = t.sin_cos();
            let size = (c * cos).hypot(a * sin);
            let turns = (c * c - a * a) * sin * cos / size.powi(3);
            let point = [a * cos + by * c * cos / size, 0.0, c * sin + by * a * sin / size];
            [point, [-a * sin + by * (-c * sin / size + c * cos * turns), 0.0, c * cos + by * (a * cos / size + a * sin * turns)]]
        };
        let count = 400;
        let width = PI / 2.0 / count as f64;
        let mut points = Vec::new();
        for k in 0..count {
            let ([p, along], [q, on]) = (place(k as f64 * width), place((k + 1) as f64 * width));
            points.extend([p, add(p, scale(along, width / 3.0)), add(q, scale(on, -width / 3.0))]);
        }
        points.push([0.0, 0.0, c + by]);
        let points: Vec<Entity> = points.into_iter().map(|at| step.point(at)).collect();
        let inner = |text: &dyn Fn(usize) -> String| (1..count).map(text).collect::<Vec<_>>().join(",");
        let seam = step.add(format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',3,{},.UNSPECIFIED.,.F.,.F.,(4,{},4),(0.,{},{:?}),.UNSPECIFIED.)",
            list(&points), inner(&|_| String::from("3")), inner(&|k| format!("{:?}", k as f64)), count as f64,
        ));
        let (rim, top) = (step.vertex([a + by, 0.0, 0.0]), step.vertex([0.0, 0.0, c + by]));
        let around = step.circle([rim; 2], [0.0; 3], Z, X, [a + by; 2]);
        let seam = step.edge([rim, top], seam, true);
        let (base, is_outward) = dome(&mut step, "cut", a, c);
        let surface = step.add(format!("OFFSET_SURFACE('',#{},{:?},.F.)", base, if is_outward { by } else { -by }));
        let ring = step.ring(&[(around, true), (seam, true), (seam, false)]);
        let above = step.face(&[ring], surface, is_outward);
        let floor = step.ring(&[(around, false)]);
        let faces = [above, step.flat(&[floor], [0.0; 3], opposite(Z), X)];
        let solid = step.solid(&faces, "");
        let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        is_close(&name, volume(&name, &import, 0), raised_dome(a, c, by));
        check(&name, &import, [2, 1, 0]);
    }
}

/// A cylinder whose lower edge is a spline that ends `gap` beside its start, read with a tolerance
fn unclosed(seed: u64, gap: f64, tolerance: f64) -> Result<Import, fault::Fault> {
    let mut step = Step::new(seed, false);
    let height = 2.0;
    let starts = [[1.0, 0.0, 0.0], [1.0, 0.0, height]];
    let ends = starts.map(|start| step.vertex(start));
    let half = 0.5f64.sqrt();
    let points: Vec<Entity> = (0..9).map(|k| {
        let (sin, cos) = (k as f64 * PI / 4.0).sin_cos();
        let far = if k % 2 == 1 { 1.0 / half } else { 1.0 };
        step.point([far * cos, far * sin - if k == 8 { gap } else { 0.0 }, 0.0])
    }).collect();
    let weights = (0..9).map(|k| if k % 2 == 1 { format!("{:?}", half) } else { String::from("1.") }).collect::<Vec<_>>().join(",");
    let low = step.add(format!(
        "(BOUNDED_CURVE() B_SPLINE_CURVE(2,{},.UNSPECIFIED.,.F.,.F.) B_SPLINE_CURVE_WITH_KNOTS((3,2,2,2,3),(0.,1.,2.,3.,4.),.UNSPECIFIED.) CURVE() \
         GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE(({})) REPRESENTATION_ITEM(''))",
        list(&points), weights,
    ));
    let rings = [step.edge([ends[0]; 2], low, true), step.circle([ends[1]; 2], [0.0, 0.0, height], Z, X, [1.0; 2])];
    let seam = step.line(ends, starts);
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("CYLINDRICAL_SURFACE('',#{},1.)", axes));
    let around = self::side(&mut step, surface, rings, seam, true);
    let (floor, lid) = (step.ring(&[(rings[0], false)]), step.ring(&[(rings[1], true)]));
    let faces = [around, step.flat(&[floor], [0.0; 3], opposite(Z), X), step.flat(&[lid], [0.0, 0.0, height], Z, X)];
    let solid = step.solid(&faces, "");
    let context = step.metric();
    step.representation(&[solid], context);
    read_open(step.text().as_bytes(), None, tolerance)
}

/// The surface of a dome of an ellipse that turns, and whether its normal points out
fn dome(step: &mut Step, kind: &str, radius: f64, height: f64) -> (Entity, bool) {
    let axes = step.axes([0.0; 3], opposite(Y), X);
    let whole = step.add(format!("ELLIPSE('',#{},{:?},{:?})", axes, radius, height));
    let is_along = kind != "cut against";
    let curve = match kind {
        "whole" => whole,
        "half" => step.cut(whole, [-0.25 * step.turn, 0.25 * step.turn], true),
        "cut" => step.cut(whole, [0.0, 0.25 * step.turn], true),
        _ => step.cut(whole, [0.25 * step.turn, 0.0], false),
    };
    let is_up = !step.coin();
    let (origin, z) = (step.point([0.0, 0.0, 7.0]), step.way(if is_up { Z } else { opposite(Z) }));
    let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
    // Up along the ellipse and counterclockwise around the axis, the normal points out.
    (step.add(format!("SURFACE_OF_REVOLUTION('',#{},#{})", curve, axis)), is_up == is_along)
}

/// Domes that the file writes whole or cut
fn domes(seed: u64) {
    for kind in ["whole", "half", "cut", "cut against"] {
        let (radius, height) = (2.0, 1.0);
        let truth = 2.0 / 3.0 * PI * radius * radius * height;
        let name = format!("{} dome with seed {}", kind, seed);
        let mut step = Step::new(seed, true);
        let (rim, top) = (step.vertex([radius, 0.0, 0.0]), step.vertex([0.0, 0.0, height]));
        let around = step.circle([rim; 2], [0.0; 3], Z, X, [radius; 2]);
        let seam = step.circle([rim, top], [0.0; 3], opposite(Y), X, [radius, height]);
        let (surface, is_outward) = dome(&mut step, kind, radius, height);
        let ring = step.ring(&[(around, true), (seam, true), (seam, false)]);
        let above = step.face(&[ring], surface, is_outward);
        let floor = step.ring(&[(around, false)]);
        let faces = [above, step.flat(&[floor], [0.0; 3], opposite(Z), X)];
        let solid = step.solid(&faces, "");
        let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        is_close(&name, volume(&name, &import, 0), truth);
        check(&name, &import, [2, 1, 0]);

        // A piece of it, so that its loop passes through the pole
        for part in [0.3, 0.7] {
            let name = format!("{} of a {}", part, name);
            let mut step = Step::new(seed, true);
            let (surface, is_outward) = dome(&mut step, kind, radius, height);
            let ends = [[radius, 0.0, 0.0], [0.0, 0.0, height]];
            let faces = piece(&mut step, surface, is_outward, part, ends, [radius, height]);
            let solid = step.solid(&faces, "");
            let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            is_close(&name, volume(&name, &import, 0), part * truth);
            check(&name, &import, [4, 6, 4]);
        }
    }
}

/// A part of what is below a dome or beside a cone, cut out by two planes through the axis. Its edges on the surface run from the
/// first of two points, which is turned around z, to the second one on the axis. They are quarters of an ellipse, or straight if that
/// has no size. The foot is on the axis at the height of the first point.
fn piece(step: &mut Step, surface: Entity, is_outward: bool, part: f64, [rim, tip]: [Vector; 2], radii: [f64; 2]) -> Vec<Entity> {
    let (s, c) = (TAU * part).sin_cos();
    let foot = [0.0, 0.0, rim[2]];
    let turned = [[1.0, 0.0, 0.0], [c, s, 0.0]];
    let rims = turned.map(|x| add(foot, scale(x, rim[0])));
    let ends = [step.vertex(rims[0]), step.vertex(rims[1])];
    let (below, top) = (step.vertex(foot), step.vertex(tip));
    let around = step.circle(ends, foot, Z, X, [rim[0]; 2]);
    let slopes = [0, 1].map(|k| {
        if radii[0] > 0.0 {
            step.circle([ends[k], top], foot, cross(turned[k], Z), turned[k], radii)
        } else {
            step.line([ends[k], top], [rims[k], tip])
        }
    });
    let spokes = [0, 1].map(|k| step.line([below, ends[k]], [foot, rims[k]]));
    let axis = step.line([below, top], [foot, tip]);
    // Whether the tip is above. If not, all is seen in a mirror.
    let is_above = tip[2] > rim[2];
    let ring = |step: &mut Step, mut steps: Vec<(Arc, bool)>| {
        if !is_above {
            steps.reverse();
            steps.iter_mut().for_each(|step| step.1 = !step.1);
        }
        step.ring(&steps)
    };
    let side = ring(step, vec![(around, true), (slopes[1], true), (slopes[0], false)]);
    let base = ring(step, vec![(spokes[1], true), (around, false), (spokes[0], false)]);
    let first = ring(step, vec![(spokes[0], true), (slopes[0], true), (axis, false)]);
    let last = ring(step, vec![(axis, true), (slopes[1], false), (spokes[1], false)]);
    vec![
        step.face(&[side], surface, is_outward),
        step.flat(&[base], foot, if is_above { opposite(Z) } else { Z }, X),
        step.flat(&[first], foot, opposite(Y), X),
        step.flat(&[last], foot, cross(Z, turned[1]), turned[1]),
    ]
}

/// How a file tells on which half of a turned ellipse an edge is drawn
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sketch {
    /// The rim as a straight line, along the turn
    Rim,
    /// An edge up to the pole as a straight line, along the ellipse
    Slope,
    /// The same as a spline from one end to the other, over a seam of the angles
    Spline,
}

/// A piece of a dome that touches its drawn ellipse nowhere. Only curves that are drawn on the surface say which half of it counts, and with it the side of the surface that is
/// outside. `sketches` has the edges that have one, and whether it is on the half beyond the axis.
fn drawn_piece(seed: u64, degrees: bool, sketches: &[(Sketch, bool)]) -> Result<Import, fault::Fault> {
    let (radius, height, part) = (2.0, 1.0, 0.3);
    let mut step = Step::new(seed, true);
    step.turn = if degrees { 360.0 } else { TAU };
    // The ellipse is in the plane at 0.4 and 0.9 turns, and the piece goes from 0 to 0.3.
    let start = 0.4;
    let (sin, cos) = (TAU * start).sin_cos();
    let axes = step.axes([0.0; 3], [sin, -cos, 0.0], [cos, sin, 0.0]);
    let ellipse = step.add(format!("ELLIPSE('',#{},{:?},{:?})", axes, radius, height));
    let is_up = !step.coin();
    let (origin, z) = (step.point([0.0; 3]), step.way(if is_up { Z } else { opposite(Z) }));
    let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
    let surface = step.add(format!("SURFACE_OF_REVOLUTION('',#{},#{})", ellipse, axis));
    // On the half beyond the axis, the normal points the other way.
    let is_beyond = sketches.first().is_some_and(|sketch| sketch.1);
    let faces = piece(&mut step, surface, is_up != is_beyond, part, [[radius, 0.0, 0.0], [0.0, 0.0, height]], [radius, height]);
    for &(sketch, is_beyond) in sketches {
        // In turns: how far the ellipse has turned to get to a place, and where on it that is
        let place = |around: f64, up: f64| {
            let (around, up) = if is_beyond { (around - start + 0.5, 0.5 - up) } else { (around - start, up) };
            [if is_up { around } else { -around } * step.turn, up * step.turn]
        };
        let (edge, ends) = match sketch {
            Sketch::Rim => (0, [place(0.0, 0.0), place(part, 0.0)]),
            Sketch::Slope => (1, [place(0.0, 0.0), place(0.0, 0.25)]),
            Sketch::Spline => (2, [place(part + 1.0, 0.0), place(part + 1.0, 0.25)]),
        };
        let at = find(&step, "EDGE_CURVE", edge);
        let [from, to] = ends.map(|[u, v]| step.add(format!("CARTESIAN_POINT('',({:?},{:?}))", u, v)));
        let curve = if sketch == Sketch::Spline {
            step.add(format!("B_SPLINE_CURVE_WITH_KNOTS('',1,(#{},#{}),.UNSPECIFIED.,.F.,.F.,(2,2),(0.,1.),.UNSPECIFIED.)", from, to))
        } else {
            let way = step.add(format!("DIRECTION('',({:?},{:?}))", ends[1][0] - ends[0][0], ends[1][1] - ends[0][1]));
            let way = step.add(format!("VECTOR('',#{},1.)", way));
            step.add(format!("LINE('',#{},#{})", from, way))
        };
        let space = step.add(String::from("(GEOMETRIC_REPRESENTATION_CONTEXT(2)PARAMETRIC_REPRESENTATION_CONTEXT()REPRESENTATION_CONTEXT('',''))"));
        let shape = step.add(format!("DEFINITIONAL_REPRESENTATION('',(#{}),#{})", curve, space));
        let on = step.add(format!("PCURVE('',#{},#{})", surface, shape));
        let text = step.entities[at].clone();
        let words: Vec<&str> = text.split(',').collect();
        let both = step.add(format!("SURFACE_CURVE('',{},(#{}),.CURVE_3D.)", words[3], on));
        step.entities[at] = format!("{},{},{},#{},{}", words[0], words[1], words[2], both, words[4]);
    }
    let solid = step.solid(&faces, "");
    let context = if degrees { step.imperial() } else { step.metric() };
    step.representation(&[solid], context);
    read(step.text().as_bytes())
}

/// Pieces of domes with edges that are drawn on the surface, or not
fn drawn(seed: u64) {
    let truth = 0.3 * 2.0 / 3.0 * PI * 4.0;
    for sketch in [Sketch::Rim, Sketch::Slope, Sketch::Spline] {
        for (is_beyond, degrees) in [(false, false), (true, true), (false, true), (true, false)] {
            let name = format!("a piece with {:?} drawn, beyond {}, degrees {}, seed {}", sketch, is_beyond, degrees, seed);
            let import = drawn_piece(seed, degrees, &[(sketch, is_beyond)]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            is_close(&name, volume(&name, &import, 0), truth);
            check(&name, &import, [4, 6, 4]);
        }
    }
    let all = [Sketch::Rim, Sketch::Slope, Sketch::Spline].map(|sketch| (sketch, true));
    is_close("a piece with all edges drawn", volume("a piece", &drawn_piece(seed, false, &all).expect("all drawn"), 0), truth);
    // Nothing tells the side, or the file contradicts itself.
    for sketches in [&[][..], &[(Sketch::Rim, false), (Sketch::Slope, true)][..]] {
        let result = drawn_piece(seed, false, sketches);
        assert!(matches!(&result, Err(fault) if fault.reason == fault::NOT_SUPPORTED), "{:?} with seed {}: {:?}", sketches, seed, result.err());
    }
}

/// Faces whose loops pass through a tip, go around a tube, or bound most of a closed surface
fn pieces(seed: u64) {
    let read = |name: &str, step: Step, faces: Vec<Entity>| {
        let mut step = step;
        let solid = step.solid(&faces, "");
        read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault))
    };
    let on_cone = |step: &mut Step, part: f64, radius: f64, height: f64| {
        let axes = step.axes([0.0; 3], Z, X);
        let surface = step.add(format!("CONICAL_SURFACE('',#{},{:?},{:?})", axes, radius / 2.0, (radius / height).atan()));
        // The surface has half of the radius at its origin.
        piece(step, surface, true, part, [[radius, 0.0, height / 2.0], [0.0, 0.0, -height / 2.0]], [0.0; 2])
    };
    for part in [0.2, 0.7] {
        let name = format!("{} of a cone with seed {}", part, seed);
        let mut step = Step::new(seed, true);
        let faces = on_cone(&mut step, part, 1.0, 2.0);
        let import = read(&name, step, faces);
        is_close(&name, volume(&name, &import, 0), part * 2.0 * PI / 3.0);
        is_close(&name, area(&import), part * PI * (1.0 + 5f64.sqrt()) + 2.0);
        check(&name, &import, [4, 6, 4]);
    }
    // A small one in a file that promises little. All of it is as close to the tip as such files' gaps may be wide.
    let name = "a small part of a cone";
    let mut step = Step::new(seed, true);
    step.uncertainty = 5e-3;
    let faces = on_cone(&mut step, 0.7, 0.3, 0.4);
    let import = read(name, step, faces);
    is_close(name, volume(name, &import, 0), 0.7 * 12e-3 * PI);
    check(name, &import, [4, 6, 4]);
    // The vertex at the tip is beside it, by little and by more. It moves only if that is little.
    for (away, is_moved) in [(2e-5, true), (5e-4, false)] {
        let mut step = Step::new(seed, false);
        let faces = on_cone(&mut step, 0.7, 1.0, 2.0);
        // After the two ends of the arc and the foot
        let at = find(&step, "VERTEX_POINT", 3);
        let point = step.point([away, 0.0, -1.0]);
        step.entities[at] = format!("VERTEX_POINT('',#{})", point);
        let import = read("a tip beside its vertex", step, faces);
        let off = import.model.topology().vertices.items().iter().map(|vertex| distance(vertex.point, [0.0, 0.0, -1.0]));
        let off = off.fold(f64::INFINITY, f64::min);
        assert!((off - if is_moved { 0.0 } else { away }).abs() < 1e-15, "a vertex {} beside the tip is {} beside it", away, off);
        let (volume, truth) = (import.model.volume(Id::new(0)), 1.4 / 3.0 * PI);
        assert!((volume.value - truth).abs() < volume.error && volume.error > 0.1 * away && volume.error < 50.0 * away, "{:?}", volume);
    }

    // All curves end beside the tip, so they don't end where the vertex goes.
    let mut step = Step::new(seed, true);
    step.uncertainty = 1e-5;
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("CONICAL_SURFACE('',#{},0.5,{:?})", axes, 0.5f64.atan()));
    let faces = piece(&mut step, surface, true, 0.7, [[1.0, 0.0, 1.0], [2e-6, 0.0, -1.0]], [0.0; 2]);
    let import = read("curves beside a tip", step, faces);
    model_samples::fits("curves beside a tip", &import.model);
    let mut gaps = import.model.topology().edges.ids().map(|edge| import.model.gap_of_edge(edge));
    assert!(gaps.any(|gap| (gap / 2e-6 - 1.0).abs() < 0.5), "the vertex went to the tip, and the curves didn't");

    let name = format!("an eighth of a ball with seed {}", seed);
    let mut step = Step::new(seed, true);
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("SPHERICAL_SURFACE('',#{},2.)", axes));
    let ways = [X, Y, Z];
    let middle = step.vertex([0.0; 3]);
    let ends = ways.map(|way| step.vertex(scale(way, 2.0)));
    let arcs = [0, 1, 2].map(|k| step.circle([ends[k], ends[(k + 1) % 3]], [0.0; 3], ways[(k + 2) % 3], ways[k], [2.0; 2]));
    let spokes = [0, 1, 2].map(|k| step.line([middle, ends[k]], [[0.0; 3], scale(ways[k], 2.0)]));
    let ring = step.ring(&arcs.map(|arc| (arc, true)));
    let mut faces = vec![step.face(&[ring], surface, true)];
    for k in 0..3 {
        let next = (k + 1) % 3;
        let ring = step.ring(&[(spokes[next], true), (arcs[k], false), (spokes[k], false)]);
        faces.push(step.flat(&[ring], [0.0; 3], opposite(ways[(k + 2) % 3]), ways[k]));
    }
    let import = read(&name, step, faces);
    is_close(&name, volume(&name, &import, 0), 4.0 / 3.0 * PI);
    is_close(&name, area(&import), 5.0 * PI);
    check(&name, &import, [4, 6, 4]);

    // Below a plane, more or less than half of a ball whose axis goes anywhere
    let name = format!("a cut ball with seed {}", seed);
    let mut step = Step::new(seed, true);
    let height = 1.5 * step.random.next();
    let turned = step.random.place();
    let axes = step.axes([0.0; 3], turned.z, turned.x);
    let surface = step.add(format!("SPHERICAL_SURFACE('',#{},2.)", axes));
    let radius = (4.0 - height * height).sqrt();
    let start = step.vertex([radius, 0.0, height]);
    let around = step.circle([start; 2], [0.0, 0.0, height], Z, X, [radius; 2]);
    let (side, lid) = (step.ring(&[(around, false)]), step.ring(&[(around, true)]));
    let faces = vec![step.face(&[side], surface, true), step.flat(&[lid], [0.0, 0.0, height], Z, X)];
    let import = read(&name, step, faces);
    let deep = 2.0 + height;
    is_close(&name, volume(&name, &import, 0), PI * deep * deep * (6.0 - deep) / 3.0);
    is_close(&name, area(&import), 4.0 * PI * deep + PI * radius * radius);
    check(&name, &import, [2, 1, 0]);

    // A bent pipe without a hole
    for part in [0.25, 0.8] {
        let name = format!("{} of a ring with seed {}", part, seed);
        let mut step = Step::new(seed, true);
        let (s, c) = (TAU * part).sin_cos();
        let ways = [X, [c, s, 0.0]];
        let axes = step.axes([0.0; 3], Z, X);
        let surface = step.add(format!("TOROIDAL_SURFACE('',#{},3.,1.)", axes));
        let ends = ways.map(|way| step.vertex(scale(way, 4.0)));
        let rings = [0, 1].map(|k| step.circle([ends[k]; 2], scale(ways[k], 3.0), cross(ways[k], Z), ways[k], [1.0; 2]));
        let seam = step.circle(ends, [0.0; 3], Z, X, [4.0; 2]);
        let ring = step.ring(&[(seam, true), (rings[1], true), (seam, false), (rings[0], false)]);
        let (first, last) = (step.ring(&[(rings[0], true)]), step.ring(&[(rings[1], false)]));
        let faces = vec![
            step.face(&[ring], surface, true),
            step.flat(&[first], scale(ways[0], 3.0), cross(ways[0], Z), Z),
            step.flat(&[last], scale(ways[1], 3.0), cross(Z, ways[1]), Z),
        ];
        let import = read(&name, step, faces);
        is_close(&name, volume(&name, &import, 0), part * 6.0 * PI * PI);
        is_close(&name, area(&import), part * 12.0 * PI * PI + 2.0 * PI);
        check(&name, &import, [3, 2, 0]);
    }
}

/// What is above a plane through the middle of a torus that crosses itself: below its outer part, or within its inner one
fn crossed_cap(step: &mut Step, [major, minor]: [f64; 2], is_inner: bool) -> Vec<Entity> {
    let axes = step.axes([0.0; 3], Z, X);
    let surface = step.add(format!("TOROIDAL_SURFACE('',#{},{:?},{:?})", axes, major, minor));
    let (centre, height) = (if is_inner { -major } else { major }, (minor * minor - major * major).sqrt());
    let radius = centre + minor;
    let (rim, top) = (step.vertex([radius, 0.0, 0.0]), step.vertex([0.0, 0.0, height]));
    let around = step.circle([rim; 2], [0.0; 3], Z, X, [radius; 2]);
    let seam = step.circle([rim, top], [centre, 0.0, 0.0], opposite(Y), X, [minor; 2]);
    let ring = step.ring(&[(around, true), (seam, true), (seam, false)]);
    let above = step.face(&[ring], surface, true);
    let floor = step.ring(&[(around, false)]);
    vec![above, step.flat(&[floor], [0.0; 3], opposite(Z), X)]
}

/// Tori whose tube is as wide as the ring or wider
fn crossed_tori(seed: u64) {
    for [major, minor] in [[1.0, 1.7], [0.2, 2.0], [3.0, 3.1]] {
        let height = (minor * minor - major * major as f64).sqrt();
        // Both by integrals over the profile, by hand
        let below = major * (minor * minor * (PI / 2.0 + (major / minor).asin()) + major * height) + 2.0 / 3.0 * height.powi(3);
        let within = minor * minor * height - height.powi(3) / 3.0 - major * minor * minor * (height / minor).asin();
        for (is_inner, truth) in [(false, PI * below), (true, PI * within)] {
            let name = format!("a torus of {} and {}, inner {}, with seed {}", major, minor, is_inner, seed);
            let mut step = Step::new(seed, true);
            let faces = crossed_cap(&mut step, [major, minor], is_inner);
            let solid = step.solid(&faces, "");
            let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
            is_close(&name, volume(&name, &import, 0), truth);
            // The surface has a tip where it meets the axis.
            check(&name, &import, [2, 1, 1]);
        }
    }

    // A band around the outside, between two planes, which touches no pole. With equal radii the inner part is a point.
    for [major, minor] in [[1.0, 1.7], [1.0, 1.0], [0.5, 0.75]] {
        let name = format!("a band on a torus of {} and {} with seed {}", major, minor, seed);
        let mut step = Step::new(seed, true);
        let axes = step.axes([0.0; 3], Z, X);
        let surface = step.add(format!("TOROIDAL_SURFACE('',#{},{:?},{:?})", axes, major, minor));
        let angles: [f64; 2] = [-0.4, 1.1];
        let places = angles.map(|angle| [major + minor * angle.cos(), minor * angle.sin()]);
        let ends = places.map(|[r, z]| step.vertex([r, 0.0, z]));
        let rings = [0, 1].map(|k| step.circle([ends[k]; 2], [0.0, 0.0, places[k][1]], Z, X, [places[k][0]; 2]));
        let seam = step.circle(ends, [major, 0.0, 0.0], opposite(Y), X, [minor; 2]);
        let ring = step.ring(&[(rings[0], true), (seam, true), (rings[1], false), (seam, false)]);
        let (bottom, top) = (step.ring(&[(rings[0], false)]), step.ring(&[(rings[1], true)]));
        let faces = vec![
            step.face(&[ring], surface, true),
            step.flat(&[bottom], [0.0, 0.0, places[0][1]], opposite(Z), X),
            step.flat(&[top], [0.0, 0.0, places[1][1]], Z, X),
        ];
        let solid = step.solid(&faces, "");
        let import = read_step(step, &[solid]).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        // The integral of the square of the radius over the height
        let up_to = |a: f64| {
            let (s, c) = a.sin_cos();
            major * major * minor * s + major * minor * minor * (a + s * c) + minor.powi(3) * (s - s.powi(3) / 3.0)
        };
        is_close(&name, volume(&name, &import, 0), PI * (up_to(angles[1]) - up_to(angles[0])));
        check(&name, &import, [3, 2, 0]);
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
    let bodies = &import.model.topology().bodies;
    assert!(bodies.len() == 1 && bodies[Id::<Body>::new(0)].name == "tied", "{:?}", bodies);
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
        read_step(step, &[solid])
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
    let missing_face = block_with(&|_, faces| drop(faces.pop()));
    assert!(matches!(&missing_face, Err(fault) if fault.detail.contains("has only face") && fault.place.is_some()), "{:?}", missing_face.err());
    refused("a missing face", missing_face, OPEN_SHELL);
    let turned_side = block_with(&|step, faces| faces[3] = step.add(format!("ORIENTED_FACE('',*,#{},.F.)", faces[3])));
    assert!(matches!(&turned_side, Err(fault) if fault.detail.contains("don't agree") && fault.place.is_some()), "{:?}", turned_side.err());
    refused("a face that the shell turns around", turned_side, OPEN_SHELL);
    let moved_vertex = block_with(&|step, _| {
        let at = find(step, "VERTEX_POINT", 0);
        let point = step.point([0.1, -0.1, 0.0]);
        step.entities[at] = format!("VERTEX_POINT('',#{})", point);
    });
    assert!(matches!(&moved_vertex, Err(fault) if fault.detail.contains("`sew`")), "{:?}", moved_vertex.err());
    refused("a vertex off its edges", moved_vertex, EDGE_OFF_CURVE);
    // It is 0.1 away from one edge, which goes on for as much beyond it on the other one.
    let with_vertex = |off: f64, tolerance: f64| {
        let mut step = Step::new(seed, false);
        let faces = block(&mut step, [0.0; 3], [4.0, 3.0, 2.0], 1.0);
        let at = find(&step, "VERTEX_POINT", 0);
        let point = step.point([off, -off, 0.0]);
        step.entities[at] = format!("VERTEX_POINT('',#{})", point);
        let solid = step.solid(&faces, "");
        let context = step.metric();
        step.representation(&[solid], context);
        read_open(step.text().as_bytes(), None, tolerance)
    };
    refused("a vertex off its edges by more than the tolerance", with_vertex(0.1, 0.05), EDGE_OFF_CURVE);
    let import = with_vertex(0.1, 0.2).expect("a vertex off its edges by less than the tolerance");
    assert!((volume_of(&import) - (24.0 - 2.0 * PI)).abs() < 0.2 && import.open.is_empty(), "a volume of {}", volume_of(&import));
    refused("an edge that doesn't close", unclosed(seed, 0.01, 0.0), EDGE_OFF_CURVE);
    refused("an edge that doesn't close by more than the tolerance", unclosed(seed, 0.01, 0.005), EDGE_OFF_CURVE);
    for (gap, tolerance) in [(1e-8, 0.0), (0.01, 0.02)] {
        let import = unclosed(seed, gap, tolerance).unwrap_or_else(|fault| panic!("an edge with a gap of {}: {}", gap, fault));
        assert!((volume_of(&import) - 2.0 * PI).abs() < 2.0 * gap && import.open.is_empty(), "a volume of {} with a gap of {}", volume_of(&import), gap);
    }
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
    // An arc around the origin that turns around an axis through its middle
    let crossing = block_with(&|step, _| {
        let axes = step.axes([0.5, 0.0, 0.0], Y, X);
        let circle = step.add(format!("CIRCLE('',#{},1.)", axes));
        let arc = step.cut(circle, [2.0, 4.0], true);
        let (origin, z) = (step.point([-0.4, 0.0, 0.0]), step.way(X));
        let axis = step.add(format!("AXIS1_PLACEMENT('',#{},#{})", origin, z));
        let at = find(step, "PLANE", 0);
        step.entities[at] = format!("SURFACE_OF_REVOLUTION('',#{},#{})", arc, axis);
    });
    refused("a curve that crosses its axis", crossing, fault::NOT_SUPPORTED);
    // One edge on the outer part of a torus that crosses itself, and one on the inner part
    let on_both = {
        let mut step = Step::new(seed, false);
        let axes = step.axes([0.0; 3], Z, X);
        let surface = step.add(format!("TOROIDAL_SURFACE('',#{},1.,2.)", axes));
        let rings = [3.0, 1.0].map(|radius| {
            let end = step.vertex([radius, 0.0, 0.0]);
            let around = step.circle([end; 2], [0.0; 3], Z, X, [radius; 2]);
            [step.ring(&[(around, true)]), step.ring(&[(around, false)])]
        });
        let faces = [step.face(&[rings[0][0], rings[1][1]], surface, true), step.flat(&[rings[1][0], rings[0][1]], [0.0; 3], opposite(Z), X)];
        let solid = step.solid(&faces, "");
        read_step(step, &[solid])
    };
    refused("a face on both parts of a torus", on_both, fault::NOT_SUPPORTED);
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
    // A corner beside the ends of its edges, on planes whose origins are far away
    let far = block_with(&|step, _| {
        for k in 0..step.entities.len() {
            if step.entities[k].starts_with("PLANE(") {
                let axes: usize = step.entities[k][10..step.entities[k].len() - 1].parse().unwrap();
                let parts: Vec<usize> = step.entities[axes - 1].split(&['#', ',', ')'][..]).filter_map(|part| part.parse().ok()).collect();
                let numbers = |of: usize| -> Vec<f64> {
                    let text = &step.entities[of - 1];
                    text[text.find(",(").unwrap() + 2..text.len() - 2].split(',').map(|part| part.parse().unwrap()).collect()
                };
                let (at, way) = (numbers(parts[0]), numbers(parts[2]));
                let far = step.point([0, 1, 2].map(|k| at[k] + 1000.0 * way[k]));
                step.entities[axes - 1] = format!("AXIS2_PLACEMENT_3D('',#{},#{},#{})", far, parts[1], parts[2]);
            }
        }
        let at = find(step, "VERTEX_POINT", 0);
        let point = step.point([2e-5, -1e-5, 0.0]);
        step.entities[at] = format!("VERTEX_POINT('',#{})", point);
    })
    .expect("a corner that is a little off");
    let volume = far.model.volume(Id::new(0));
    assert!(volume.error < 1e-3 && (volume.value - 24.0 + 2.0 * PI).abs() < volume.error, "{:?}", volume);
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
    // The squares of such lengths run over. Everything is close enough to everything else then, and nothing is found to be off.
    let endless = block_with(&|step, _| {
        let at = find(step, "LINE", 0);
        let points = [[0.0; 3], [2.0, 1e300, 0.0], [4.0, 0.0, 0.0]].map(|point| step.point(point));
        step.entities[at] =
            format!("B_SPLINE_CURVE_WITH_KNOTS('',2,(#{},#{},#{}),.UNSPECIFIED.,.F.,.F.,(3,3),(0.,1.),.UNSPECIFIED.)", points[0], points[1], points[2]);
    });
    refused("a coordinate of 1e300", endless, content);
    let wide = block_with(&|step, _| {
        let at = find(step, "CYLINDRICAL_SURFACE", 0);
        replace(step, at, ",1.0)", ",1.E300)");
    });
    refused("a radius of 1e300", wide, content);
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
    let empty = read_step(Step::new(seed, false), &[]);
    refused("nothing", empty, NO_BODIES);
}

fn main() {
    let first: u64 = std::env::args().nth(1).and_then(|seed| seed.parse().ok()).unwrap_or(1);
    let parts: [fn(u64); 9] = [|seed| solids(seed, true), prisms, domes, files, pieces, drawn, crossed_tori, knotted, raised_domes];
    let threads: Vec<_> = (0..4u64).map(|k| std::thread::spawn(move || {
        for number in (0..54).filter(|number| number % 4 == k) {
            parts[number as usize % 9](first + number / 9);
        }
    })).collect();
    solids(first, false);
    for thread in threads {
        thread.join().unwrap();
    }
    refusals(first);
    println!("step_import_test: ok");
}
