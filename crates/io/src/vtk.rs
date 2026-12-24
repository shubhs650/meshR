//! VTK's legacy text format, for looking at a mesh.

use std::fmt::Write;

use mesh_core::{Entity, Mesh, Region, Shape};

use crate::groups::nodes_of;
use crate::put::digits;

fn cell_type(shape: Shape) -> u8 {
    match shape {
        Shape::Line2 => 3,
        Shape::Tri3 => 5,
        Shape::Quad4 => 9,
        Shape::Tet4 => 10,
        Shape::Hex8 => 12,
        Shape::Wedge6 => 13,
        Shape::Pyramid5 => 14,
        Shape::Line3 => 21,
        Shape::Tri6 => 22,
        Shape::Quad8 => 23,
        Shape::Tet10 => 24,
        Shape::Hex20 => 25,
        Shape::Wedge15 => 26,
    }
}

/// The whole file. The same mesh gives the same bytes.
pub fn vtk(mesh: &Mesh) -> String {
    let mut out = String::with_capacity(64 * mesh.nodes().len() + 80 * mesh.element_count());
    let (text, count) = ("a String takes all text", mesh.element_count());
    out.push_str("# vtk DataFile Version 3.0\nmeshR\nASCII\nDATASET UNSTRUCTURED_GRID\n");
    writeln!(out, "POINTS {} double", mesh.nodes().len()).expect(text);
    for node in 0..mesh.nodes().len() as u32 {
        let [x, y, z] = mesh.position(node);
        writeln!(out, "{:?} {:?} {:?}", x, y, z).expect(text);
    }
    let size: usize = mesh.blocks().iter().map(|block| block.len() * (1 + block.shape().nodes())).sum();
    writeln!(out, "CELLS {} {}", count, size).expect(text);
    for block in mesh.blocks() {
        for element in 0..block.len() {
            digits(&mut out, block.shape().nodes() as i64);
            for &node in block.nodes(element) {
                out.push(' ');
                digits(&mut out, node as i64);
            }
            out.push('\n');
        }
    }
    writeln!(out, "CELL_TYPES {}", count).expect(text);
    for block in mesh.blocks() {
        for _ in 0..block.len() {
            digits(&mut out, cell_type(block.shape()) as i64);
            out.push('\n');
        }
    }
    writeln!(out, "CELL_DATA {}", count).expect(text);
    let tags: [(&str, fn(u32, &Region) -> u32); 4] = [
        ("body", |_, region| region.body),
        ("region", |number, _| number),
        ("material", |_, region| region.material),
        ("section", |_, region| region.section),
    ];
    for (name, tag) in tags {
        writeln!(out, "SCALARS {} int 1\nLOOKUP_TABLE default", name).expect(text);
        for block in mesh.blocks() {
            for element in 0..block.len() {
                let region = block.region(element);
                digits(&mut out, tag(region, &mesh.regions[region as usize]) as i64);
                out.push('\n');
            }
        }
    }
    if !mesh.groups.is_empty() {
        writeln!(out, "POINT_DATA {}", mesh.nodes().len()).expect(text);
    }
    for group in &mesh.groups {
        // The nodes of a body's elements, too
        let mut is_in = vec![false; mesh.nodes().len()];
        for node in nodes_of(mesh, group) {
            is_in[node as usize] = true;
        }
        for block in mesh.blocks() {
            for element in 0..block.len() {
                if group.members.contains(&Entity::Body(mesh.regions[block.region(element) as usize].body)) {
                    for &node in block.nodes(element) {
                        is_in[node as usize] = true;
                    }
                }
            }
        }
        // VTK takes no space in a name.
        let name: String = group.name.chars().map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect();
        writeln!(out, "SCALARS {} int 1\nLOOKUP_TABLE default", name).expect(text);
        for is_in in is_in {
            out.push_str(if is_in { "1\n" } else { "0\n" });
        }
    }
    out
}
