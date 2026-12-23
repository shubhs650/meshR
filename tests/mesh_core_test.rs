//! crates: exact fault mesh_core
use exact::Point;
use mesh_core::{Entity, Frame, Mesh, Neighbours, Region, SHAPES, Section, Shape, Side};

/// Corners of an element whose first solid face lies at z = 0.
fn reference(shape: Shape) -> Vec<[f64; 3]> {
    let square = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    let mut corners: Vec<[f64; 3]> = match shape.corners() {
        2 => square[..2].to_vec(),
        3 => square[..3].to_vec(),
        4 if shape.dimension() == 2 => square.to_vec(),
        4 => vec![square[0], square[1], square[3], [0.0, 0.0, 1.0]],
        5 => { let mut all = square.to_vec(); all.push([0.5, 0.5, 1.0]); all }
        6 => vec![square[0], square[1], square[3]],
        _ => square.to_vec(),
    };
    if corners.len() * 2 == shape.corners() {
        for k in 0..corners.len() { let [x, y, _] = corners[k]; corners.push([x, y, 1.0]); }
    }
    corners
}

fn faces_point_outward_and_close() {
    for shape in SHAPES {
        let corners = reference(shape);
        assert_eq!(corners.len(), shape.corners());
        let count = shape.corners() as f64;
        let mut middle = [0.0; 3];
        for c in corners.iter() { for k in 0..3 { middle[k] += c[k] / count; } }
        let mut directed: Vec<[usize; 2]> = Vec::new();
        for face in shape.faces() {
            let (a, b, c) = (corners[face[0]], corners[face[1]], corners[face[2]]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let out = (0..3).map(|k| n[k] * (a[k] - middle[k])).sum::<f64>();
            assert!(out > 0.0, "{} has a face that points inward", shape.name());
            for k in 0..face.len() { directed.push([face[k], face[(k + 1) % face.len()]]); }
        }
        // Each edge is in two faces, which pass it in opposite directions, and `edges` lists it once.
        for [a, b] in directed.iter() {
            assert_eq!(directed.iter().filter(|e| **e == [*b, *a]).count(), 1);
            assert_eq!(shape.edges().iter().filter(|e| **e == [*a, *b] || **e == [*b, *a]).count(), 1);
        }
        if shape.dimension() == 3 { assert_eq!(directed.len(), 2 * shape.edges().len()); }
        // Euler's formula
        if shape.dimension() == 3 { assert_eq!(shape.corners() + shape.faces().len(), shape.edges().len() + 2); }
        assert_eq!(shape.nodes(), if shape.is_second_order() { shape.corners() + shape.edges().len() } else { shape.corners() });
    }
}

fn frames_are_exact() {
    for (low, high) in [([0.0; 3], [1.0; 3]), ([-1500.0, -1500.0, 0.0], [1500.0, 1500.0, 9000.0]), ([1e6, 1e6, 0.0], [1e6 + 1.0, 1e6 + 1.0, 0.1]), ([0.0; 3], [1e-9, 1e-9, 1e-7])] {
        let frame = Frame::around(low, high).unwrap();
        assert!(frame.step().to_bits() & 0x000F_FFFF_FFFF_FFFF == 0, "the step is a power of two");
        for corner in 0..8 {
            let mut at = [0.0; 3];
            for k in 0..3 { at[k] = if corner >> k & 1 == 0 { low[k] } else { high[k] }; }
            let point = frame.snap(at).unwrap();
            assert!(frame.snap_distance(at, point) <= frame.step() * 0.8661);
            // A position goes to text and back, and to the same grid point.
            let again = frame.position(point).map(|c| format!("{}", c).parse::<f64>().unwrap());
            assert_eq!(again, frame.position(point));
            let back = frame.snap(again).unwrap();
            assert_eq!((back.x(), back.y(), back.z()), (point.x(), point.y(), point.z()));
            // So do its neighbours, which are other positions.
            let next = Point::new(point.x() + 1, point.y() - 1, point.z() + 1).unwrap();
            let back = frame.snap(frame.position(next)).unwrap();
            assert_eq!((back.x(), back.y(), back.z()), (next.x(), next.y(), next.z()));
        }
        let reach = frame.step() * exact::LIMIT as f64;
        assert!(reach >= high[0] - low[0] && reach >= high[1] - low[1] && reach >= high[2] - low[2]);
        let far = [frame.origin()[0], frame.origin()[1] - 1.001 * reach, frame.origin()[2]];
        assert_eq!(frame.snap(far).map(|_| ()).unwrap_err().reason.0, "off-grid");
    }
    assert!(Frame::around([0.0; 3], [f64::NAN; 3]).is_err() && Frame::around([1.0; 3], [1.0; 3]).is_err());
    assert!(Frame::around([0.0; 3], [f64::INFINITY; 3]).is_err() && Frame::around([2.0; 3], [1.0; 3]).is_err());
    assert!(Frame::around([0.0; 3], [1.0; 3]).unwrap().snap([f64::NAN, 0.0, 0.0]).is_err());
}

fn neighbours_pair_up() {
    let mut mesh = Mesh::new(Frame::around([0.0; 3], [2.0; 3]).unwrap());
    for at in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]] {
        let point = mesh.frame.snap(at).unwrap();
        mesh.add_node(point);
    }
    let section = mesh.add_section(Section::Solid);
    let region = mesh.add_region(Region { body: 0, entity: Entity::Body(0), material: 0, section });
    assert_eq!(region, mesh.add_region(Region { body: 0, entity: Entity::Body(0), material: 0, section }));
    mesh.add_element(Shape::Tet4, &[0, 1, 2, 3], region);
    mesh.add_element(Shape::Tet4, &[1, 2, 3, 4], region);
    let near = Neighbours::of(&mesh);
    assert_eq!(near.across(Side { element: 0, face: 2 }), Some(Side { element: 1, face: 0 }));
    assert_eq!(near.across(Side { element: 1, face: 0 }), Some(Side { element: 0, face: 2 }));
    assert_eq!((0..4).filter(|&f| near.across(Side { element: 0, face: f }).is_none()).count(), 3);
    mesh.add_element(Shape::Tet4, &[1, 2, 3, 0], region);
    assert_eq!(Neighbours::of(&mesh).crowded().len(), 1);
}

fn main() {
    faces_point_outward_and_close();
    frames_are_exact();
    neighbours_pair_up();
    println!("mesh_core: ok");
}
