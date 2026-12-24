# Shells and beams on sheets and wires

Code: `crates/pipeline/src/sheets.rs`, `crates/high_order/src/thin.rs`, `crates/skin/src/thin.rs`.

A model without solids is meshed with shells on the faces of its sheets and beams on the edges of its wires. Edges and faces are cut and
covered as for solids ([edge-mesh.md](edge-mesh.md), [surface-mesh.md](surface-mesh.md)). What differs is below.

## Method

1. **Which way a shell looks.** The body says of each face whether its normal points out. The elements turn around that direction, so a face
   that is used the other way has its triangles reversed. Where exactly two faces meet, both have to agree, which importing and
   `idealise` see to. If they don't, the checker refuses with `normals-disagree`.
2. **Joints come from the topology.** For each edge, the faces whose loops pass it are listed with their directions, before anyone looks at
   the mesh. A face that passes an edge twice goes on behind it, as a plate does under a stiffener.
3. **Slits.** Such an edge lies within the face, and triangles on both sides use its segments. `mesh_surface` treats it as boundary from both
   sides, so nothing is flipped or moved across it.
4. **Points.** A vertex within a face, at which a beam or a support stands, is a node.
5. **Sizes.** Curvature, gaps, growth and own sizes as for solids. There is no thickness rule, because a shell has no layers.
6. **Middle nodes** lie on the true curve or surface. Where an element would fold or come close to it, its middles go back towards the
   straight sides in steps of a half, and the report lists them, as for solids.
7. **Sections.** Each face needs a shell or 2D section and each edge of a wire one for beams or trusses. A missing one is `no-section`,
   never a default.
8. **Sizes in the file.** Areas are extrapolated as in [measures.md](measures.md), and lengths of beams in the same way.

## The estimate

A triangle with sides h has an area of `sqrt(3)/4 h^2`, so the estimate is the integral of `2.31 / h^2` over all faces, or `1.15 / h^2` for
quadrilaterals, and that of `1 / h` along all beams.

## Failure cases

| Reason | When |
|---|---|
| `no-section` | a face or beam without a section, or one for another kind of element |
| `not-supported` | solids and shells in one model, or a face that several bodies use |
| `wrong-section` | some faces are in space, in a plane or around an axis, and others aren't |
| `off-plane` | a face for 2D elements isn't flat, isn't square to z, or has another z than the first one |
| `behind-axis` | a face that turns around the axis goes to its other side, where x is below 0 |
| `curved-element-folds` | a second-order element that stays folded with straight sides, which means that its corners turn too far |
| those of the edge and surface meshers | loops that cross, sizes that aren't positive |

The checker knows the last three as well, under the same names. But what it refuses counts as a fault of meshR, and here the job or the drawing has it. So the
nodes are looked at before the mesh is written, and the worst one gives the place.

## Limits

- The elements lie where the faces do. That these are the middle of the wall is up to `idealise` or whoever drew them. A shell that is drawn on
  the outside needs `offset 0.5`.
- A beam's section has one direction for the whole edge. A curve in space that turns all around needs several edges.
