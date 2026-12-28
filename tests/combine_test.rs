//! crates: arena exact fault geom_api geom_shape geom_model prep assembly size_field mesh_core skin mesh_line mesh_surface mesh_tet mesh_mixed optimise combine pipeline io meshcheck checked model_samples
//! build: release
//! Bodies filled mostly with hexahedra: how much of them that is, what is beside them, and what the checker says.

use std::collections::BTreeMap;

use arena::Id;
use assembly::{share, tolerance_of};
use checked::{Checked, Trouble, mesh_checked};
use combine::combine;
use fault::{NOT_SUPPORTED, TOO_MANY};
use geom_api::vector::{cross, distance, dot, length, sub};
use geom_api::{Body, BodyKind, Geometry};
use geom_model::Model;
use geom_shape::Place;
use mesh_core::{Entity, Frame, Mesh, Shape};
use mesh_line::mesh_edges_in_rows;
use mesh_surface::mesh_faces_with_quads;
use mesh_tet::Volume;
use meshcheck::Solid;
use model_samples::{Side, alone, bar, boxed, changed, holed, hollowed, place, together, touching, whole_ball};
use optimise::{Goals, optimise};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use size_field::{Sizes, Uniform};
use skin::{Quad, Skin, Triangle};

const SHAPES: [Shape; 4] = [Shape::Tet4, Shape::Pyramid5, Shape::Wedge6, Shape::Hex8];

fn body(number: usize) -> Id<Body> {
    Id::new(number)
}

fn shared(models: &[Model]) -> Model {
    let model = together(models);
    let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
    let tolerance = tolerance_of(&model);
    let mut work = Work::new(model, Vec::new());
    share(&mut work, &bodies, tolerance).expect("they touch");
    work.model().clone()
}

fn accepted(what: &str, model: &Model, request: &Request) -> Checked {
    match mesh_checked(model, request) {
        Ok(checked) => checked,
        Err(Trouble::Fault(fault)) => panic!("{}: {}", what, fault),
        Err(Trouble::Refused(found)) => panic!("{}: {} found by the checker, first {}", what, found.count, found.first[0]),
    }
}

fn mostly(size: f64) -> Request {
    Request { filling: Filling::Mostly, ..Request::new(size) }
}

fn solid(checked: &Checked) -> &Solid {
    checked.accepted.solid.as_ref().expect("it is solid")
}

/// The smallest angle between two faces of a tetrahedron, in degrees
fn smallest_of_tets(mesh: &Mesh) -> f64 {
    let mut least = f64::INFINITY;
    for block in mesh.blocks().iter().filter(|block| block.shape() == Shape::Tet4) {
        for element in 0..block.len() {
            let corners: Vec<[f64; 3]> = block.nodes(element).iter().map(|&node| mesh.nodes()[node as usize]).map(|at| [at.x() as f64, at.y() as f64, at.z() as f64]).collect();
            for [a, b, c, d] in [[0, 1, 2, 3], [0, 2, 3, 1], [0, 3, 1, 2], [1, 2, 0, 3], [1, 3, 2, 0], [2, 3, 0, 1]] {
                let [along, one, other] = [b, c, d].map(|k| sub(corners[k], corners[a]));
                let [one, other] = [cross(along, one), cross(along, other)];
                least = least.min((dot(one, other) / (length(one) * length(other))).clamp(-1.0, 1.0).acos().to_degrees());
            }
        }
    }
    least
}

/// Which part of the volume tetrahedra, pyramids, wedges and hexahedra have
fn parts(checked: &Checked) -> [f64; 4] {
    let shapes = &solid(checked).shapes;
    let whole: f64 = shapes.iter().map(|shape| shape.1).sum();
    shapes.map(|shape| shape.1 / whole)
}

fn count(mesh: &Mesh, body: Option<u32>, shape: Shape) -> usize {
    let is_own = |region: u32| body.is_none_or(|body| mesh.regions[region as usize].entity == Entity::Body(body));
    mesh.blocks().iter().filter(|block| block.shape() == shape).map(|block| (0..block.len()).filter(|&element| is_own(block.region(element))).count()).sum()
}

/// Each quadrilateral of a hexahedron, a wedge or a pyramid is on the skin or belongs to two elements, and each pyramid stands on one of the first two.
fn sides(what: &str, mesh: &Mesh) {
    let mut owners: BTreeMap<[u32; 4], Vec<Shape>> = BTreeMap::new();
    for block in mesh.blocks() {
        let sides: &[[usize; 4]] = match block.shape() {
            Shape::Hex8 => &[[0, 1, 2, 3], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]],
            Shape::Wedge6 => &[[0, 1, 4, 3], [1, 2, 5, 4], [2, 0, 3, 5]],
            Shape::Pyramid5 => &[[0, 1, 2, 3]],
            _ => &[],
        };
        for element in 0..block.len() {
            for side in sides {
                let mut nodes = side.map(|k| block.nodes(element)[k]);
                nodes.sort_unstable();
                owners.entry(nodes).or_default().push(block.shape());
            }
        }
    }
    let mut outside = 0;
    for (nodes, shapes) in &owners {
        assert!(shapes.len() <= 2, "{}: {:?} is a side of {:?}", what, nodes, shapes);
        outside += usize::from(shapes.len() == 1);
        assert!(*shapes != [Shape::Pyramid5; 2] && *shapes != [Shape::Pyramid5], "{}: a pyramid on {:?} has nothing behind it", what, nodes);
    }
    let on_skin = mesh.facets.iter().filter(|facet| facet.corners().len() == 4 && (facet.front.is_none() || facet.back.is_none())).count();
    assert_eq!(outside, on_skin, "{}: quadrilaterals that one element has, and those of the skin", what);
}

/// Two slabs that overlap at their ends. The top of the lower one and the bottom of the upper one are the largest flat faces along y, and they are a few
/// steps of the grid of 2^40 apart. The spacing of the rows comes from such a pair.
fn slabs() -> Model {
    let low = 1.0 - 2e-10;
    let outline = [[0.0, -1.0], [10.0, -1.5], [10.0, low], [20.0, low], [20.0, 2.5], [9.0, 3.0], [9.0, 1.0], [0.0, 1.0]];
    alone("slabs", &|maker| {
        maker.prism(&outline.map(|[x, y]: [f64; 2]| Side::Straight([x, y, 0.0])), 3.0);
        maker.body("slabs", BodyKind::Solid, &[]);
    })
}

/// What to fill: a name, the model, a size, and the least part of the volume in hexahedra, and in those and wedges
fn samples() -> Vec<(&'static str, Model, f64, [f64; 2])> {
    vec![
        ("cube", boxed("cube", &[[[0.0; 3], [1.0; 3]]]), 0.125, [0.999, 0.999]),
        ("long box", boxed("box", &[[[0.0; 3], [3.0, 1.0, 0.7]]]), 0.1, [0.999, 0.999]),
        ("plate", boxed("plate", &[[[0.0; 3], [3.0, 2.0, 0.1]]]), 0.12, [0.999, 0.999]),
        // Two and a half elements thick, so the rows from both sides have to agree on two or three
        ("thicker plate", boxed("plate", &[[[0.0; 3], [2.0, 1.5, 0.25]]]), 0.1, [0.999, 0.999]),
        ("plate with a hole", holed("plate", [2.0, 1.5, 0.4], [0.9, 0.7], 0.3), 0.1, [0.88, 0.9]),
        ("bar", bar("bar", [0.0; 3], 0.5, 2.0), 0.1, [0.8, 0.9]),
        ("ball", whole_ball("ball", [0.1, 0.2, 0.3], 1.0), 0.15, [0.45, 0.55]),
        ("two slabs", slabs(), 0.3, [0.95, 0.97]),
        ("block with a hollow", hollowed("block", [2.0; 3], [1.0; 3], 0.6), 0.13, [0.72, 0.75]),
    ]
}

#[derive(Default)]
struct Tally {
    meshes: usize,
    hexahedra: usize,
    pyramids: usize,
    angle: f64,
    of_tets: f64,
    jacobian: f64,
}

impl Tally {
    fn add(&mut self, what: &str, checked: &Checked) {
        sides(what, &checked.made.mesh);
        let quality = &solid(checked).quality;
        self.angle = self.angle.min(quality.smallest_angle.value);
        self.of_tets = self.of_tets.min(smallest_of_tets(&checked.made.mesh));
        self.jacobian = self.jacobian.min(quality.scaled_jacobian.value);
        self.meshes += 1;
        self.hexahedra += count(&checked.made.mesh, None, Shape::Hex8);
        self.pyramids += count(&checked.made.mesh, None, Shape::Pyramid5);
    }
}

fn alone_or_moved(tally: &mut Tally) {
    for (name, model, size, least) in samples() {
        let moves = [None, Some((place([3.0, -2.0, 5.0], [0.3, 0.5, 0.8], [1.0, 0.2, 0.0]), 1.0)), Some((place([0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), 250.0))];
        for (number, moved) in moves.into_iter().enumerate() {
            let what = format!("{}, move {}", name, number);
            let (model, by) = moved.map_or((model.clone(), 1.0), |(place, by): (Place, f64)| (changed(&model, &place, by, number as u64), by));
            let checked = accepted(&what, &model, &mostly(size * by));
            let [tets, pyramids, wedges, hexes] = parts(&checked);
            assert!(hexes >= least[0] && hexes + wedges >= least[1], "{}: {:.3} in hexahedra and {:.3} in wedges", what, hexes, wedges);
            tally.add(&what, &checked);
        }
    }
}

/// Two bodies that share a face, of which at least one has rows of hexahedra
fn beside(tally: &mut Tally) {
    let two = shared(&[hollowed("block", [2.0; 3], [1.0; 3], 0.6), boxed("lid", &[[[0.0, 0.0, 2.0], [2.0, 2.0, 2.6]]])]);
    use Filling::{HexesAndWedges, Mostly, Tets};
    for fillings in [[Mostly, HexesAndWedges], [Mostly, Mostly], [Mostly, Tets], [Tets, Mostly]] {
        let request = Request { fillings: fillings.into_iter().enumerate().map(|(number, own)| (body(number), own)).collect(), ..Request::new(0.17) };
        let what = format!("{:?}", fillings);
        let checked = accepted(&what, &two, &request);
        let mesh = &checked.made.mesh;
        let own = [0, 1].map(|body| SHAPES.map(|shape| count(mesh, Some(body as u32), shape)));
        for (filling, [tets, pyramids, _, hexes]) in fillings.into_iter().zip(own) {
            match filling {
                Tets => assert!(tets > 0 && pyramids > 0 && hexes == 0, "{}: {:?}", what, own),
                Mostly => assert!(hexes > 0, "{}: {:?}", what, own),
                _ => assert!(hexes > 0 && tets + pyramids == 0, "{}: {:?}", what, own),
            }
        }
        assert_eq!(mesh.parts, Some(1), "{}", what);
        tally.add(&what, &checked);
    }
}

/// Bodies that touch in many ways. Each in turn is swept, if that goes, and all others have rows of hexahedra.
fn mixed(tally: &mut Tally) {
    for sample in touching() {
        let model = shared(&[sample.model]);
        let bodies = model.topology().bodies.len();
        let [low, high] = model.bounds();
        let size = 0.07 * distance(low, high);
        for one in 0..bodies {
            let is_swept = pipeline::strain(&model, body(one), size, Steps::Even).is_ok_and(|strain| strain < 2.0);
            if !is_swept && one > 0 {
                continue;
            }
            let own = if is_swept { Filling::HexesAndWedges } else { Filling::Mostly };
            let what = format!("{}, body {} of {}, {:?}", sample.name, one, bodies, own);
            let checked = accepted(&what, &model, &Request { fillings: vec![(body(one), own)], ..mostly(size) });
            assert_eq!(checked.made.mesh.parts, Some(1), "{}", what);
            tally.add(&what, &checked);
        }
    }
}

/// Tetrahedra between quadrilaterals on all faces, and these
fn before(name: &str, model: &dyn Geometry, sizes: &dyn Sizes) -> (Volume, Vec<[u32; 4]>) {
    let [low, high] = model.bounds();
    let mut skin = Skin::new(Frame::around(low, high).expect("a frame"));
    mesh_edges_in_rows(model, sizes, &mut skin).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    mesh_faces_with_quads(model, sizes, &mut skin).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    let cells: Vec<[u32; 4]> = skin.quads.iter().map(|quad| quad.nodes).collect();
    for Quad { nodes: [a, b, c, d], face } in std::mem::take(&mut skin.quads) {
        skin.triangles.extend([[a, b, c], [a, c, d]].map(|nodes| Triangle { nodes, face }));
    }
    skin.pairs.clone_from(&cells);
    let mut volume = mesh_tet::fill_skin(model, skin).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    volume.skin.pairs.clear();
    (volume, cells)
}

/// Elements that have no room give way in rounds, and in a large mesh one after another in the end. Here they do that from the start.
fn one_after_another() {
    for (name, model, size, _) in samples().into_iter().skip(4) {
        let sizes = Uniform(size);
        let (mut volume, cells) = before(name, &model, &sizes);
        let made = combine(&mut volume, &cells, &[], &sizes, combine::Options { limit: 100_000, rounds: 0 }).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        assert!(made.hexahedra > 0 && made.pyramids > 0, "{}: {:?}", name, made);
        mesh_tet::refine(&mut volume, &sizes, mesh_tet::Options { limit: 100_000 }).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        optimise(&mut volume, Goals::default());
        let mesh = volume.into_mesh(&model).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        sides(name, &mesh);
        if let Err(found) = meshcheck::check(io::native(&mesh).as_bytes()) {
            panic!("{}, one after another: {} found by the checker, first {}", name, found.count, found.first[0]);
        }
    }
}

/// No solver has pyramids with nodes on their sides.
fn refusals() {
    let model = whole_ball("ball", [0.0; 3], 1.0);
    let request = Request { order: Order::Second, ..mostly(0.3) };
    match mesh_checked(&model, &request) {
        Err(Trouble::Fault(fault)) => assert_eq!(fault.reason, NOT_SUPPORTED, "{}", fault),
        _ => panic!("rows of hexahedra in second order should be refused"),
    }
    // All tetrahedra on the way count, also where they are there before the first row: nothing goes between the sides of this plate.
    let plate = boxed("plate", &[[[0.0; 3], [2.0, 2.0, 0.1]]]);
    let sizes = Uniform(0.1);
    let (mut volume, cells) = before("plate", &plate, &sizes);
    let most = combine::Options::up_to(volume.tets.count() - 1);
    let refused = combine(&mut volume, &cells, &[], &sizes, most).err().expect("too many tetrahedra should be refused");
    assert_eq!(refused.reason, TOO_MANY, "{}", refused);
    // And they are counted before the surfaces are meshed, if there are far too many.
    let Err(Trouble::Fault(fault)) = mesh_checked(&model, &Request { limit: 30_000, ..mostly(0.1) }) else { panic!("far too many tetrahedra should be refused") };
    assert!(fault.reason == TOO_MANY && fault.detail.contains(", made of "), "{}", fault);
}

fn main() {
    let mut tally = Tally { angle: 90.0, of_tets: 90.0, jacobian: 1.0, ..Tally::default() };
    alone_or_moved(&mut tally);
    beside(&mut tally);
    mixed(&mut tally);
    one_after_another();
    refusals();
    // Without elements that give way beside flat tetrahedra, those of the hollow block go down to 7.1.
    assert!(tally.of_tets > 9.0, "tetrahedra with angles from {}", tally.of_tets);
    // Pyramids are the worst of them.
    assert!(tally.angle > 5.0 && tally.jacobian > 0.025, "angles from {} and scaled Jacobians from {}", tally.angle, tally.jacobian);
    println!(
        "combine: ok, {} meshes with {} hexahedra and {} pyramids, angles from {:.1} and in tetrahedra from {:.1}, scaled Jacobians from {:.3}",
        tally.meshes, tally.hexahedra, tally.pyramids, tally.angle, tally.of_tets, tally.jacobian
    );
}
