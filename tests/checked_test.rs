//! crates: arena exact fault geom_api geom_shape geom_model geom_source step_file step_samples size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline io tet_rules meshcheck checked
//! build: release
//! The engine and the checker together: what the checker can't accept is made again, and what comes out was read and accepted.

use std::collections::BTreeSet;

use arena::Id;
use checked::{Checked, Trouble, mesh_checked};
use geom_api::vector::{Vector, add, cross};
use geom_api::{Face, Geometry};
use geom_source::Import;
use high_order::WOULD_FOLD;
use mesh_surface::LOOPS_CROSS;
use pipeline::{Order, Request};
use step_samples::{Step, X, Y, Z, opposite};
use survey::Wishes;

/// A prism whose outline runs from the origin to (2, 0), to a point of the circle around (0, 1), and back along that circle. So two
/// sides touch along the edge at the origin, with no angle between them.
fn knife(seed: u64, turn: f64, height: f64) -> (Import, f64) {
    let mut step = Step::new(seed, seed > 0);
    let (s, c) = turn.sin_cos();
    let corners = [[0.0; 3], [2.0, 0.0, 0.0], [s, 1.0 - c, 0.0]];
    let up = [0.0, 0.0, height];
    let floors = [corners, corners.map(|at| add(at, up))];
    let ends = floors.map(|floor| floor.map(|at| step.vertex(at)));
    let rims = [0, 1].map(|k| {
        let ([a, b, c], [p, q, r]) = (floors[k], ends[k]);
        let arc = step.circle([p, r], add(Y, a), Z, X, [1.0; 2]);
        [step.line([p, q], [a, b]), step.line([q, r], [b, c]), arc]
    });
    let posts = [0, 1, 2].map(|k| step.line([ends[0][k], ends[1][k]], [floors[0][k], floors[1][k]]));
    let floor = step.ring(&[(rims[0][2], true), (rims[0][1], false), (rims[0][0], false)]);
    let lid = step.ring(&[(rims[1][0], true), (rims[1][1], true), (rims[1][2], false)]);
    let mut faces = vec![step.flat(&[floor], [0.0; 3], opposite(Z), X), step.flat(&[lid], up, Z, X)];
    for k in 0..2 {
        let way: Vector = add(corners[k + 1], opposite(corners[k]));
        let ring = step.ring(&[(rims[0][k], true), (posts[k + 1], true), (rims[1][k], false), (posts[k], false)]);
        faces.push(step.flat(&[ring], corners[k], cross(way, Z), way));
    }
    let axes = step.axes(Y, Z, X);
    let surface = step.add(format!("CYLINDRICAL_SURFACE('',#{},1.)", axes));
    let ring = step.ring(&[(rims[0][2], false), (posts[0], true), (rims[1][2], true), (posts[2], false)]);
    faces.push(step.face(&[ring], surface, false));
    let solid = step.solid(&faces, "knife");
    let context = step.metric();
    step.representation(&[solid], context);
    let import = geom_source::read(step.text().as_bytes()).unwrap_or_else(|fault| panic!("a knife: {}", fault));
    (import, (1.0 - c - (turn - s) / 2.0) * height)
}

/// Everything about a mesh that the checker accepted: volumes, and the nodes that gave way
fn look(what: &str, import: &Import, request: &Request, truth: f64, found: &Checked) {
    let [body, ..] = &found.accepted.measures[..] else { panic!("{}: no measures", what) };
    assert!((body.of_geometry - truth).abs() < 1e-9 * truth, "{}: {} in place of {}", what, body.of_geometry, truth);
    // The file says what the nodes that gave way leave out.
    let off = (body.of_mesh - body.of_geometry - body.difference).abs();
    assert!(off <= 1e-3 * truth, "{}: the volume is {} off, and {} was expected", what, body.of_mesh - body.of_geometry, body.difference);
    assert_eq!(found.text, io::native(&found.made.mesh), "{}", what);
    let Some(curved) = &found.made.curved else { return };
    let faces: Vec<Id<Face>> = import.model.topology().faces.ids().collect();
    for given in &curved.given {
        assert_eq!(found.made.mesh.position(given.node), given.at, "{}", what);
        // It is off one of its faces, or of the edge between two.
        let near = faces.iter().map(|&face| import.model.project_to_face(face, given.at).distance).fold(f64::INFINITY, f64::min);
        assert!(given.distance > 0.0 && near <= given.distance * (1.0 + 1e-9), "{}: {:?} is {} off", what, given, near);
    }
    let furthest = found.made.furthest.unwrap().distance;
    let most = curved.given.iter().map(|given| given.distance).fold(0.0, f64::max);
    let long = request.wishes.size * request.give * 2.0;
    assert!(furthest <= most.max(1e-9) * (1.0 + 1e-6) && most <= long, "{}: {} off, and nodes gave way by {}", what, furthest, most);
}

fn main() {
    let (mut elements, mut rounds, mut given) = (0, 0, 0);
    for seed in 0..3 {
        // At 2.2, the circle comes back to the last side, almost along it.
        for angle in [1.4, 2.2] {
            for (size, turn, height) in [(0.5, 30.0, 0.3), (0.2, 30.0, 1.0), (10.0, 45.0, 1.0), (0.2, 15.0, 0.05)] {
                let what = format!("knife of {} rad, size {}, turn {}, height {}, seed {}", angle, size, turn, height, seed);
                let (import, truth) = knife(seed, angle, height);
                let mut request = Request { order: Order::Second, ..Request::with(Wishes { turn, ..Wishes::new(size) }) };
                let found = mesh_checked(&import.model, &request).unwrap_or_else(|why| panic!("{}: {}", what, why));
                look(&what, &import, &request, truth, &found);
                elements += found.accepted.elements;
                rounds += found.rounds;
                given += found.made.curved.as_ref().unwrap().given.len();
                // Without leave to give way, there is no such mesh.
                request.give = 0.0;
                match mesh_checked(&import.model, &request) {
                    Ok(_) => panic!("{}: no refusal", what),
                    Err(Trouble::Fault(fault)) => assert!(fault.reason == WOULD_FOLD && fault.place.is_some(), "{}: {}", what, fault),
                    Err(Trouble::Refused(found)) => {
                        assert!(found.first[0].reason == "facets-not-shown-apart" && !found.facets.is_empty(), "{}: {}", what, found.first[0]);
                    }
                }
                request.order = Order::First;
                let found = mesh_checked(&import.model, &request).unwrap_or_else(|why| panic!("{}: {}", what, why));
                assert!(found.rounds == 0 && found.made.curved.is_none());
                look(&what, &import, &request, truth, &found);
            }
        }
    }
    // Along an edge of 30 there are hundreds of such facets. The checker describes a few and names all, so that all give way at once.
    let (import, truth) = knife(0, 2.2, 30.0);
    let mut request = Request { order: Order::Second, ..Request::with(Wishes::new(0.5)) };
    let found = mesh_checked(&import.model, &request).unwrap_or_else(|why| panic!("long knife: {}", why));
    look("long knife", &import, &request, truth, &found);
    assert!(found.rounds == 1, "long knife: {} rounds", found.rounds);
    request.give = 0.0;
    let Err(Trouble::Refused(found)) = mesh_checked(&import.model, &request) else { panic!("long knife: no refusal by the checker") };
    let named: BTreeSet<[u32; 3]> = found.facets.iter().copied().collect();
    assert!(found.count > 200 && named.len() > found.count && found.first.len() == 20, "long knife: {} found, and {} facets named", found.count, named.len());
    assert!(rounds > 6 && given > 200, "{} rounds, and {} nodes gave way", rounds, given);
    // Now the circle crosses the last side.
    let (import, _) = knife(0, 2.4, 1.0);
    let Err(Trouble::Fault(fault)) = mesh_checked(&import.model, &Request::new(0.5)) else { panic!("no refusal") };
    assert!(fault.reason == LOOPS_CROSS && fault.place.is_some(), "{}", fault);
    println!("checked: ok, {} second-order elements, {} made again, {} nodes gave way", elements, rounds, given);
}
