//! Which tetrahedra belong to which body.

use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::Geometry;
use skin::Skin;

use crate::recover::BOX;
use crate::tets::{NONE, Tets};

/// Two triangles of the skin say different things about the space between them.
pub const SIDES_DISAGREE: Reason = Reason("sides-disagree");
/// The skin has a hole, or a body is on the outside of it.
pub const OPEN_SKIN: Reason = Reason("open-skin");

/// The tag of tetrahedra that are in no body
const OUTSIDE: u32 = NONE - 1;

/// Tags each tetrahedron with its body and takes away all others, along with the box. `numbers` gives the
/// node of each node of the skin. After this, the skin's nodes come first and have the skin's numbers.
pub(crate) fn keep_material(geometry: &dyn Geometry, skin: &Skin, tets: &mut Tets, numbers: &[u32]) -> Result<(), Fault> {
    let topology = geometry.topology();
    let sides: Vec<[u32; 2]> = topology
        .faces
        .ids()
        .map(|face| topology.sides(face).map(|body| body.map_or(OUTSIDE, |body| body.number())))
        .collect();
    tets.tags.fill(NONE);

    // What the walls say. In front of a triangle is the body that the face's normal points into.
    let mut open = Vec::new();
    let mut list = Vec::new();
    for (number, triangle) in skin.triangles.iter().enumerate() {
        let nodes = triangle.nodes.map(|node| numbers[node as usize]);
        let [behind, before] = sides[triangle.face.index()];
        tets.around_node(nodes[0], &mut list);
        let mut found = 0;
        for &tet in &list {
            let corners = tets.corners(tet);
            if !nodes.iter().all(|node| corners.contains(node)) {
                continue;
            }
            found += 1;
            let corner = corners.iter().position(|node| !nodes.contains(node)).expect("four corners");
            let face = tets.face(tet, corner);
            let start = face.iter().position(|&node| node == nodes[0]).expect("the face has it");
            let body = if face[(start + 1) % 3] == nodes[1] { before } else { behind };
            say(skin, tets, &mut open, tet, body)?;
        }
        if found != 2 {
            let detail = format!("triangle {} of the skin has {} tetrahedra", number, found);
            return Err(Fault::new(INTERNAL, Subject::Face(triangle.face.number()), detail));
        }
    }
    for node in 0..BOX {
        say(skin, tets, &mut open, tets.home[node as usize], OUTSIDE)?;
    }

    // All that connects is the same.
    while let Some(tet) = open.pop() {
        for corner in 0..4 {
            let near = tets.near(tet, corner);
            if near != NONE && !tets.is_wall(tet, corner) {
                say(skin, tets, &mut open, near / 4, tets.tag(tet))?;
            }
        }
    }
    if let Some(tet) = tets.all().find(|&tet| tets.tag(tet) == NONE) {
        return Err(Fault::new(INTERNAL, Subject::Element(tet), String::from("nothing says what is here")));
    }
    tets.keep(OUTSIDE, numbers);
    if tets.count() == 0 {
        return Err(Fault::new(OPEN_SKIN, Subject::Request, String::from("the skin holds no material")));
    }
    Ok(())
}

fn say(skin: &Skin, tets: &mut Tets, open: &mut Vec<u32>, tet: u32, body: u32) -> Result<(), Fault> {
    let known = tets.tag(tet);
    if known == body {
        return Ok(());
    }
    if known == NONE {
        tets.tags[tet as usize] = body;
        open.push(tet);
        return Ok(());
    }
    let name = |body: u32| if body == OUTSIDE { String::from("outside") } else { format!("in body {}", body) };
    let reason = if known == OUTSIDE || body == OUTSIDE { OPEN_SKIN } else { SIDES_DISAGREE };
    let detail = format!("the same space is {} and {}", name(known), name(body));
    let node = tets.corners(tet).into_iter().find(|&node| node >= BOX).unwrap_or(0);
    Err(Fault::new(reason, Subject::Body(if body == OUTSIDE { known } else { body }), detail).at(skin.frame.position(tets.node(node))))
}
