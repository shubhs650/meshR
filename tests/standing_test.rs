//! crates: section arena fault geom_api geom_shape geom_model virtual_topo prep model_samples
//! Steps after which other entities stand for those before: what groups, sections and the record of changes make of them, and what is refused.

use std::collections::BTreeMap;

use fault::Subject;
use geom_api::{BodyKind, Geometry};
use model_samples::{Maker, X, Y, volume, work};
use prep::{Change, Standing, Work};
use section::Section;

/// A plate of 2 by 1 by 0.1, whose faces are below, above, and four around it
fn plate() -> Work {
    let mut maker = Maker::default();
    maker.block([2.0, 1.0, 0.1], [Vec::new(), Vec::new()]);
    maker.body("plate", BodyKind::Solid, &[]);
    work(maker)
}

/// Two sheets in its middle that share a line, each half of it
fn halves(is_turned: bool, kind: BodyKind) -> Standing {
    let mut maker = Maker::default();
    let half = |x: f64| [[x, 0.0, 0.05], [x + 1.0, 0.0, 0.05], [x + 1.0, 1.0, 0.05], [x, 1.0, 0.05]];
    maker.flat("left", &half(0.0), Vec::new());
    maker.flat("right", &half(1.0), Vec::new());
    maker.body("sheet", kind, if is_turned { &[1] } else { &[] });
    let mut draft = maker.draft.clone();
    // The numbers that `pairs` has. In the model they are others, since nothing needs the last vertex.
    draft.vertices.insert(0, draft.vertices[0].clone());
    draft.edges.iter_mut().for_each(|edge| edge.ends = edge.ends.map(|end| end + 1));
    draft.bodies.iter_mut().enumerate().for_each(|(own, body)| body.from = vec![own]);
    draft.faces.iter_mut().enumerate().for_each(|(own, face)| face.from = vec![own]);
    draft.edges.iter_mut().enumerate().for_each(|(own, edge)| edge.from = vec![own]);
    draft.vertices.iter_mut().enumerate().for_each(|(own, vertex)| vertex.from = vec![own]);
    let mut pairs = vec![(Subject::Body(0), Subject::Body(0))];
    for new in [0, 1] {
        pairs.extend([(Subject::Face(1), Subject::Face(new)), (Subject::Face(0), Subject::Back(new))]);
    }
    let shell = |thickness: f64| Section::Shell { thickness, offset: 0.0 };
    Standing { draft, pairs, faces: BTreeMap::from([(0, shell(0.1)), (1, shell(0.2))]), edges: BTreeMap::new(), deviation: Default::default() }
}

fn grouped(members: &[Subject]) -> Work {
    let mut work = plate();
    work.add_to_group("G", members).unwrap_or_else(|fault| panic!("{}", fault));
    work
}

fn refused(what: &str, work: &mut Work, standing: Standing) -> (&'static str, Subject) {
    let before = (model_samples::counts(work.model()), work.groups().to_vec(), work.changes().len());
    let Err(fault) = work.stand_in("halves", standing) else { panic!("{} was accepted", what) };
    assert_eq!((model_samples::counts(work.model()), work.groups().to_vec(), work.changes().len()), before, "{}: it changes nothing", what);
    (fault.reason.0, fault.subject)
}

fn main() {
    let good = || halves(false, BodyKind::Sheet);
    // One face is now two, and each has its side.
    let mut work = grouped(&[Subject::Face(1), Subject::Body(0)]);
    let Change { volume: volumes, joined, removed, added, .. } = work.stand_in("halves", good()).unwrap_or_else(|fault| panic!("{}", fault)).clone();
    assert!((volumes[0] - 0.2).abs() < 1e-12 && (volumes[1] - 0.3).abs() < 1e-12, "{:?}", volumes);
    assert_eq!(work.groups()[0].members, [Subject::Face(0), Subject::Face(1), Subject::Body(0)]);
    assert_eq!(volume(work.model()), 0.0);
    // Two faces stand for two each. The sides, all edges and all vertices of the plate are gone, and those of the sheets are new.
    let count = |list: &[prep::Named], is_it: fn(&Subject) -> bool| list.iter().filter(|named| is_it(&named.subject)).count();
    let is_face = |subject: &Subject| matches!(subject, Subject::Face(_));
    assert_eq!((joined.len(), removed.len(), count(&removed, is_face), added.len(), count(&added, is_face)), (2, 4 + 12 + 8, 4, 7 + 6, 0));
    assert!(joined.iter().all(|(new, from)| is_face(&new.subject) && from.len() == 2), "{:?}", joined);
    let thickness = |work: &Work, face: usize| match work.section_of_face(face) {
        Some(Section::Shell { thickness, .. }) => *thickness,
        _ => 0.0,
    };
    assert_eq!([0, 1, 2].map(|face| thickness(&work, face)), [0.1, 0.2, 0.0]);
    // Sections go back with the model, too.
    assert!(work.undo() && work.section_of_face(0).is_none());
    // The lower side is the back of both.
    let mut work = grouped(&[Subject::Face(0)]);
    work.stand_in("halves", good()).unwrap_or_else(|fault| panic!("{}", fault));
    assert_eq!(work.groups()[0].members, [Subject::Back(0), Subject::Back(1)]);

    // Nothing stands for a side.
    assert_eq!(refused("a lost side", &mut grouped(&[Subject::Face(2)]), good()), ("group-lost", Subject::Face(2)));
    // A side becomes a part of what a grouped face becomes.
    let mut mixed = good();
    mixed.pairs.push((Subject::Face(3), Subject::Face(1)));
    assert_eq!(refused("a face that grows", &mut grouped(&[Subject::Face(1)]), mixed), ("group-mixed", Subject::Face(1)));
    // The same with an edge is fine: it stands for the end of a wall.
    let mut ends = good();
    ends.pairs.extend([(Subject::Face(2), Subject::Edge(0)), (Subject::Edge(0), Subject::Edge(0)), (Subject::Edge(1), Subject::Edge(0))]);
    let mut work = grouped(&[Subject::Face(2), Subject::Edge(0)]);
    work.stand_in("halves", ends).unwrap_or_else(|fault| panic!("{}", fault));
    assert_eq!(work.groups()[0].members, [Subject::Edge(0)], "once, though it stands for both");
    // Pairs that lead to nothing in the model keep nothing.
    let mut nothing = good();
    nothing.pairs.push((Subject::Vertex(0), Subject::Vertex(0)));
    assert_eq!(refused("a point that nothing needs", &mut grouped(&[Subject::Vertex(0)]), nothing).0, "group-lost");

    assert_eq!(refused("sheets that disagree", &mut plate(), halves(true, BodyKind::Sheet)).0, "normals-disagree");
    assert_eq!(refused("an open solid", &mut plate(), halves(false, BodyKind::Solid)).0, "open-shell");
    let mut maker = Maker::default();
    maker.flat("low", &[[0.0; 3], X, [1.0, 1.0, 0.0], Y], Vec::new());
    maker.body("open", BodyKind::Solid, &[]);
    assert_eq!(refused("a model that is open", &mut model_samples::work(maker), good()).0, "open-shell");
    println!("standing: ok");
}
