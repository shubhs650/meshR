# A layer around round ends and round edges

Fills solids with hexahedra whose surface goes on smoothly from an end of the sweep to its sides: balls, capsules, bars with round edges, cones, boxes that are rounded everywhere. Code: `crates/mesh_hex/src/wrap.rs`, `crates/partition/src/rims.rs`
and `inwards` in `crates/mesh_hex/src/faces.rs`. Tests: `tests/wrap_test.rs`, and the families `turned` and `rounded` of the corpus.

A sweep puts elements into the corner between an end and a side ([sweep.md](sweep.md)). Where that corner is a straight way, as at the edge between a cylinder and half a ball, each element there has two of its sides on one smooth surface, with 180 degrees between them, and is
flat along the edge. Moving nodes doesn't help, since these are on the surface. Mitchell and Tautges (1995) saw the same in meshes where two faces share two edges, and put a layer of elements around the place. We do that around the whole solid.

**Input** a solid with its elements in layers. **Output** the same with one more layer all around it, just inside of its surface.

## The layer

1. The cells that only one element of the solid has are its surface. The nodes on them stay, and so do these cells, so whatever is beside the solid doesn't notice.
2. Each node there gets one under it, in the direction of the mean normal of its cells, at 0.4 of the shortest side that ends at the node.
3. The elements move to these new nodes. Between each cell of the surface and the same one under it goes a new element: a hexahedron, or a wedge if the cell is a triangle.
4. In second order, sides under the layer bend by half as much as those above them, and the sides further in are straight. If the ones under the layer bent as much as the surface, the elements there would have no angle at a smooth edge either. In a box with roundings of a fortieth of its
   length, the least determinant was 0.002 of the mean one that way, 0.13 with straight sides, and 0.14 with half of the bend, which is better than straight sides on balls as well.
5. The relaxation of [sweep.md](sweep.md) moves the nodes inside out of the way of the layer, and opens the corners that were flat. Three elements meet at such a node now where one was, with about 120 degrees each.

A corner between an end and a side counts as smooth above 160 degrees, and up to 200 are possible. A way that needs a layer is taken only if no other one is as good, so the solids that could be swept before are swept as they were.

## Which ends

Faces that meet smoothly used to be one end together. Now each face alone may be an end too, as the flat top of a bar with a round edge.

**Flat faces with the roundings around them.** From each flat face, an end grows across smooth edges to faces that look the same way, down to those that stand upright. So a box that is rounded everywhere is one sweep between two flat faces, each with four quarters of cylinders and four corners of
a ball, and it needs no cuts. Both ends need the same number of faces, so a plate whose top alone is rounded isn't one, except where its roundings can be bands.

**Edges around round ends.** A ball has no edge at all, and half a ball only one, so nothing is between the source and the target. A new edge on the round face makes a side of its lower part and an end of its upper part. It changes no shape, and nothing is cut. A solid may need such an edge at both of its ends, so all pairs of round faces are tried, up to as many as the search may cut solids (`WORK`). A solid with many round faces has thousands of pairs.

- A face with one loop gets an edge in the plane square to the way from the middle of the loop to the top, halfway up. The top is where the common direction of the ways into the face leads, or the tip of a cone.
- A face without a loop gets two, at a quarter and three quarters of its longest extent.
- One face alone is tried, and then each two of a solid. The search for cuts ([cut.md](cut.md)) does so if that is enough for the whole model, and otherwise when no cut helps any more.

**Ends that bulge to opposite sides**, as those of a capsule. The cells of the source go to the target by the affine map that fits their edges best, and a flat loop doesn't tell that map on which side of it the other face is. So the common direction of the ways into the target tells,
and the map turns what is off the plane to that side, stretched by how much deeper or flatter the target is.

**Tips.** A face with the tip of a cone is meshed first, and the one across from it gets its cells, since only they are sure to have a node at the tip. Its net is that of a disc ([sweep.md](sweep.md)) with the tip as the node in the middle, so the loop has a multiple of 8
segments. The sizes that curvature asks for go to nothing at a tip, but only the sides around it have to be short: they may turn by 50 degrees, and those towards the tip are as long as at the loop. A tip has no normal,
so the corner of a cell there is judged with those at the ends of its two sides. With any one normal instead, cells of a double cone were taken for turned over and moved until they nearly were (scaled Jacobian 0.001, and 0.3 now).

**Domes.** Where the normal turns by more than 45 degrees between the middle of a disc and its loop, the rings are close enough for sides at most 1.2 times as long as wanted. Rounded to the nearest number of rings, one of 46 degrees was left on a coarse capsule, and its volume in second order
was off by 0.19%.

## What it can't do

- **More elements.** A small body gets up to twice as many. The layer is thin, so sides in it are shorter than the size that was asked for.
- **Very sharp tips.** Cones with 50 degrees across the tip or more mesh in all sizes that were tried, from a half to a twelfth of the radius. With 45 degrees the finest one is refused by the checker in second order, and with 40 or less elements often turn over at the tip. So a tip with less than 45 degrees isn't swept.
- **Very flat cones.** With 160 degrees across the tip no edge parts the end from the side, since the corner at the rim has less than 20 degrees.
- **Coarse tips.** Four cells go around a tip, so each spans a quarter of the turn, and one with eight nodes doesn't follow the cone inside. In coarse meshes of second order that shows: with 16 segments around it, the corpus's double cone loses 0.12% of its volume and 0.14% of its area, where the
  corpus allows 0.13%. It isn't among the solids that have to pass as hexahedra for that reason. Finer meshes have smaller cells there.
- **Edges that are sharp stay sharp.** The layer divides their angle in two, so a corner of 40 degrees has elements with 20.
- **Pits.** Half a ball taken out of a block is a round end seen from the other side. That needs a cut around it, which isn't built.
- **Thin bores through round ends.** Such a solid is swept from the ball to the bore, and all cells around the ball have to fit around the bore. If the bore is less than about a tenth as wide as the ball, elements beside it are very crooked, with scaled Jacobians down to 0.01, or turn over, and the checker refuses them. Halving the solid first is no
  better. The report has the worst element.
- **Folds.** Where the surface folds so sharply that no way leads from a node of it into the body, there is no layer. The refusal names the place.
- **Good shapes on cuts.** The layer leaves the cells of the surface as they are. Where a cut runs along a smooth edge, cells on it have two sides on one smooth curve, and scaled Jacobians there go down to 0.13. A layer in the faces, like the one here in the solid, would mend that.

## Sources

- S. A. Mitchell, T. J. Tautges, *Pillowing doublets: refining a mesh to ensure that faces share at most one edge*, 4th International Meshing Roundtable, Sandia National Laboratories 1995, SAND95-2356C. [OSTI 125090](https://www.osti.gov/biblio/125090)
- K. Merkley, C. Ernst, J. F. Shepherd, M. J. Borden, *Methods and applications of generalized sheet insertion for hexahedral meshing*, Proceedings of the 16th International Meshing Roundtable, 2008. [doi:10.1007/978-3-540-75103-8_14](https://doi.org/10.1007/978-3-540-75103-8_14)

The abstracts were looked up on 2026-12-28. How a layer is laid around a whole solid, and the edges around round ends, are our own.
