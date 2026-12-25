# Checking shells, beams and 2D meshes

Code: `crates/meshcheck/src/{thin,bend}.rs`. This page is about files whose elements are triangles, quadrilaterals and lines. Files of
tetrahedra go through [tet-check.md](tet-check.md). A file with both goes through [joined-check.md](joined-check.md) as well.

## Why the file states joints

A tetrahedral mesh has a closed boundary, so a missing element shows. A shell has free edges, so a hole looks like one more free edge, and a
nozzle that merely stands near its hole looks like two of them. The mesh alone can't say which was meant. So the geometry does: for each
CAD edge the file lists the faces that meet there, taken from the topology before anything was meshed. The checker compares.

```
joints 2
0 1 0 +                 edge 0 is a free edge: only face 0 is there, and its elements run along the edge's direction
1 3 0 + 0 - 1 +         edge 1 is a junction: face 0 on both sides, and face 1 stands on it
```

## What is established

Take a file that passes. Then, in the coordinates that the file states:

1. **No element is flat or folded.** Seen along the normal of its corners, each triangle and quadrilateral turns counterclockwise
   everywhere, not only at its corners. Lines don't turn back.
2. **Elements conform.** Each side is either between two elements of one face, or on a CAD edge, where exactly those faces meet that the
   geometry says, as often and in the direction that it says. In a second-order mesh all elements at a side have the same middle node.
3. **Normals are consistent.** Two elements that share a side pass it in opposite directions, within a face and where two faces meet. Only
   at a junction of three or more does each face have its own.
4. **Free edges and junctions** are those of the geometry, and the report counts them.
5. **Nothing meets by accident.** Two elements touch only in nodes and sides that they share. So a nozzle through a shell without a
   junction is refused.
6. **Neighbours within a face turn by less than 90 degrees.**
7. **Beams** have a length, follow their CAD edge from end to end without a gap, run in its direction, and have a first axis that isn't
   along them. Their ends share a node wherever the geometry has them meet.
8. **Sections** fit the shape and have sizes that can exist: positive, with walls that fit into the outline.
9. **2D elements** lie in one plane with constant z and turn counterclockwise seen from +z. If they are axisymmetric, none is at x < 0.

Areas and lengths are then compared with those of the geometry, face by face and beam by beam.

## Method

**Elements.** The normal of a bilinear quadrilateral is `X_u x X_v`, where each factor is linear in the other variable. So it is a mean of
the normals at the four corners with weights that are never negative, and if those four have a positive product with some direction `d`, the
normal has it everywhere. `d` is the product of the diagonals. A quadratic triangle has 6 such coefficients (its Bernstein form, of
degree 2), and a quadrilateral with 8 nodes has 16 (degree 3 in each direction, after its 8 nodes are written as 9 control points). All must have
a positive product with `d`. That is sufficient and not necessary, so a strongly bent element can be refused although it is fine.

The coefficients are exact integers in `i128`. Their product with `d` would need 170 bits, so it is taken in `f64` and must exceed
`1e-12` times the sum of the absolute terms, a hundred times what rounding can do.

**Sides.** Sorting puts all elements at a side together, with the segment that lies there.

**Crossing.** Each element is replaced by flat triangles through all its nodes: 1, 2, 4 or 6 of them. The exact test of tet-check.md says
whether two meet in more than they share. Lines are tested against triangles and against each other in the same way. For first-order triangles and lines
that is the mesh itself. A warped quadrilateral or a curved element lies next to its triangles, so for those the statement is about the
triangles.

## What it doesn't cover

- Whether the shell lies where the middle of the wall is, and whether thickness, offset, section and material are the right ones. The file
  states them, and `idealise` reports where they come from.
- How far nodes are from the CAD surface. `fit` measures that when the mesh is made. The checker only has the areas and lengths.
- Whether beams that pass each other at a small distance should be joined. The report counts the parts that hang together and the free
  ends, so a frame in two parts shows.
- Whether shells are thin enough for shell theory.

## Failure cases

| Reason | What is wrong |
|---|---|
| `flat-element`, `folded-element` | no area, or the normal turns too far within the element |
| `free-side` | a side with one element that is on no CAD edge: a hole in the mesh |
| `crowded-side`, `side-without-segment` | elements of several faces, or more than two, at a side that is on no CAD edge |
| `normals-disagree` | two neighbours face different ways |
| `joint-differs` | other faces meet at a CAD edge than the geometry says |
| `edge-without-joint`, `missing-edge` | an edge in one list and not in the other |
| `segment-without-element` | a segment that is no side and no beam |
| `folded-surface` | neighbours turn by 90 degrees or more |
| `surface-crosses` | elements that meet where they share nothing |
| `beam-without-segment`, `beam-gap`, `beam-reversed` | a beam that leaves its edge, misses a part of it or runs against it |
| `bad-direction` | a beam's first axis is within 1 degree of the beam |
| `wrong-section`, `bad-section`, `wrong-entity` | a section for another shape, sizes that can't be, a region on the wrong kind of entity |
| `off-plane`, `behind-axis` | a 2D element that isn't in the plane, or axisymmetric at negative radius |

## Sources

- Bernstein forms and their sign: G. Farin, *Curves and Surfaces for CAGD*. The use for whole-element validity: A. Johnen, J.-F. Remacle,
  C. Geuzaine, *Geometrical validity of curvilinear finite elements*, J. Comput. Phys. 233 (2013), as in [curved-tets.md](curved-tets.md).
- Which sides of elements and which sections solvers know: see [writers.md](writers.md).
