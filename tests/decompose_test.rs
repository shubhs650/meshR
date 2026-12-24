//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_hex mesh_core survey pipeline checked meshcheck model_samples
//! build: release
//! How badly shaped the elements of a sweep would be, by hand, and cuts for solids with inner corners, whose pieces are meshed.

use arena::Id;
use checked::mesh_checked;
use fault::Fault;
use geom_api::{Body, BodyKind, Geometry};
use geom_api::vector::scale;
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};
use model_samples::{Maker, X, Z, head_solid, reversed, volume};
use partition::decompose;
use pipeline::{Filling, Order, Request};
use prep::Work;
use survey::Wishes;

fn solid(name: &str, build: &dyn Fn(&mut Maker)) -> Model {
    let mut maker = Maker::default();
    build(&mut maker);
    maker.finished(name)
}

/// A plate of 4 by 2 by 1 with two holes 1 apart, whose radii grow on the way up
fn countersunk(low: f64, high: f64) -> Model {
    solid("countersunk", &|maker| {
        let centres = [[1.5, 1.0], [2.5, 1.0]];
        let rings = centres.map(|[x, y]| [([x, y, 0.0], low), ([x, y, 1.0], high)].map(|(at, radius)| maker.circle_from(at, Z, X, radius)));
        let below = rings.iter().map(|ring| vec![ring[0]]).collect();
        let above = rings.iter().map(|ring| reversed(&[ring[1]])).collect();
        maker.block([4.0, 2.0, 1.0], [below, above]);
        let mut inwards = Vec::new();
        for ([x, y], [bottom, top]) in centres.into_iter().zip(rings) {
            inwards.push(maker.draft.faces.len());
            let cone = Surface::Basic(Basic { place: Place::at([x, y, 0.0]), kind: Kind::Cone { radius: low, slope: high - low } });
            maker.face("hole", cone, vec![vec![bottom], reversed(&[top])]);
        }
        maker.body("plate", BodyKind::Solid, &inwards);
    })
}

/// Strains that can be worked out by hand: each shape has one thing that is bad about its best sweep.
fn strains() {
    let of = |name: &str, model: &Model, size: f64, should: f64| {
        let strain = pipeline::strain(model, Id::new(0), size).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        assert!((strain - should).abs() < 0.02 * should.max(0.05), "{}: a strain of {} and not {}", name, strain, should);
    };
    of("block", &countersunk(0.2, 0.2), 0.3, 0.0);
    // The holes are 0.8 apart below and 0.2 above, four times less, where 2.2 times is a strain of 1.
    of("countersunk", &countersunk(0.1, 0.4), 0.3, 3.0 / 1.2);
    let ring = solid("ring", &|maker| maker.hoop("ring", &[[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 0.1]]));
    // Ten times as thick outside, where 5 times is a strain of 1. From the inside to the outside it would be pinched far more.
    of("ring", &ring, 0.3, 9.0 / 4.0);
    let steps = solid("steps", &|maker| maker.hoop("steps", &[[1.0, 0.0], [1.2, 0.0], [1.2, 1.6], [1.2, 2.0], [1.0, 2.0], [1.0, 0.4]]));
    // An edge around the outside is 1.2 above the one around the inside, and the wall is 0.2 thick. Through the wall the elements lean by the angle of that,
    // where 50 degrees are a strain of 1. Along the axis, layers of a size of 1 would lean by 2 for each 1, which is a strain of 5.6.
    of("steps", &steps, 1.0, (1.2f64 / 0.2).atan().to_degrees() / 50.0);
}

struct Case {
    name: &'static str,
    model: Model,
    size: f64,
    pieces: usize,
    elements: usize,
    worst: f64,
}

fn main() {
    strains();
    let mut cases: Vec<Case> = Vec::new();
    let mut add = |name: &'static str, model: Model, size: f64, pieces: usize, elements: usize, worst: f64| cases.push(Case { name, model, size, pieces, elements, worst });
    add("collar", solid("collar", &|maker| {
        maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 1.0], [1.2, 1.0], [1.2, 1.2], [1.0, 1.2], [1.0, 2.0], [0.9, 2.0]]);
    }), 0.1, 2, 1800, 0.99);
    add("lug", solid("lug", &|maker| maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]])), 0.1, 7, 224, 0.99);
    add("groove", solid("groove", &|maker| {
        maker.hoop("tube", &[[0.8, 0.0], [1.0, 0.0], [1.0, 1.0], [0.9, 1.0], [0.9, 1.2], [1.0, 1.2], [1.0, 2.0], [0.8, 2.0]]);
    }), 0.1, 3, 2394, 0.99);
    // A net of rings on its crown would have many times the cells that the crown needs.
    add("thin head", head_solid(1.0, 0.004, 1.8, 0.2, 0.1), 0.2, 1, 2292, 0.7);
    let (mut elements, mut wrong) = (0, 0);
    for Case { name, model, size, pieces, elements: should, worst } in &cases {
        let judge = |model: &Model, body: Id<Body>| -> Result<f64, Fault> { pipeline::strain(model, body, *size) };
        let mut work = Work::new(model.clone(), Vec::new());
        let cuts = decompose(&mut work, &[0], &judge).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        let found = work.model().topology().bodies.len();
        assert!((volume(work.model()) - volume(model)).abs() < 1e-7 * volume(model), "{}: the pieces have another volume", name);
        assert!(found == *pieces && cuts.is_empty() == (found == 1), "{}: {} pieces by {:?}", name, found, cuts);
        for order in [Order::First, Order::Second] {
            let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(*size)) };
            let checked = mesh_checked(work.model(), &request).unwrap_or_else(|trouble| panic!("{}: {}", name, trouble));
            let count = checked.made.mesh.element_count();
            let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
            if count.abs_diff(*should) * 10 > *should || least < *worst {
                println!("{} {:?}: {} elements, scaled Jacobians from {:.3}", name, order, count, least);
                wrong += 1;
            }
            elements += count;
        }
    }
    assert!(wrong == 0, "{} meshes have changed", wrong);
    let (name, plug, _) = model_samples::no_sweeps().into_iter().find(|sample| sample.0 == "tapered plug").expect("a sample");
    let before = volume(&plug);
    let mut work = Work::new(plug, Vec::new());
    let fault = decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, 0.1)).err().unwrap_or_else(|| panic!("{} was cut", name));
    assert!(fault.reason == partition::NO_CUTS && fault.place.is_some() && fault.detail.contains("the source and the target touch"), "{}", fault);
    assert!(work.model().topology().bodies.len() == 1 && volume(work.model()) == before, "a refusal leaves the model as it was");
    println!("decompose: ok, {} solids are cut into {} pieces with {} elements", cases.len(), cases.iter().map(|case| case.pieces).sum::<usize>(), elements);
}
