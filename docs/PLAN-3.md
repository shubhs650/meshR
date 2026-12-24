# Plan of phase 3: shells and beams

```
solid ─ idealise ─ sheets and wires ─ mesh_line, mesh_surface, mesh_quad ─ mesh_core ─ io ─ meshcheck
STEP sheets ───────────┘
```

| Step | Crate | Method |
|---|---|---|
| Elements | `mesh_core`, `io`, `meshcheck` | Format 4: triangles, quadrilaterals and lines with sections, materials by name, and for each CAD edge the faces that meet there. The checker says whether all of that fits |
| Triangle shells | `pipeline` | The triangles of phase 1 on the faces of a sheet, whose edges may join any number of faces |
| Quads | `mesh_quad` | Mapped where a face has four sides with fitting counts, or is a band between two rings. Elsewhere nodes in rows along the edges, then triangles joined in pairs. All quads by halving every side |
| Mid-surfaces | `idealise`, `geom_shape` | Opposite faces at one distance become one face half way, with thickness and offset. Edges are where such faces meet, or where they end |
| Beams | `idealise`, `mesh_line` | A prism along a line becomes that line, with its section by name and size. Ends are led to where members meet |
| Job file | `job` | `idealise`, sections, materials, shapes for shells and beams |

**A junction is where three or more faces share a CAD edge.** They share its nodes too, so nothing has to be tied. The file states which faces
meet at each edge and in which direction they pass it, and the checker compares. A free edge is one with one face, and the report counts them.

**Order.** Elements, files and the checker first, since they judge all that follows. Then triangles on sheets, quads, beams, and mid-surfaces last.

## Test sets

| Set | What for |
|---|---|
| Sheets of our own and from step-conformance (`bowl_01`) | triangles and quads on trimmed faces |
| MacNeal and Harder 1985: patch tests, Scordelis-Lo roof, hemisphere, curved and twisted beams | elements, node order and sections in CalculiX |
| Vessel parts of phase 2 as shells, and new ones held back | mid-surfaces and junctions |
| Portal and braced frames of pipes, boxes and I sections | centrelines and joints |

## Gate

A vessel with heads, nozzles and skirt as shells, and a steel frame as beams, each connected throughout, with the right thickness and
sections. Everything else is refused with a reason.
