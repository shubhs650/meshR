# Bodies of several families in one mesh

A vessel has parts that can be swept and parts that can't, walls that are shells, and frames that are beams. Each kind has its own generator, and none knows of the others. This page says how
one mesh comes of them. Crates `mesh_mixed` and `pipeline` (`pieces.rs`).

**Input** a model, and for each solid whether it is filled with hexahedra or tetrahedra. **Output** one mesh, in which bodies that share a face share its nodes, and bodies that are tied don't.

## Groups

Bodies of one family are meshed at one go if they can be. Two sides of a tie have nodes in one place that aren't the same, and the generator of tetrahedra takes that for a fault of the skin. So
the bodies of a family are put into groups: those that share a face, an edge or a vertex stay together, and those that are tied get different groups. Others share a group, since then the
generator sees it if they run into each other.

A group is a `geom_api::View`, a model that has only some bodies of another one. Generators see no difference. The sizes come from a survey of the whole model, so that narrow gaps between
bodies of different groups count. All groups have one grid.

## Order

1. **Hexahedra and wedges**, since a sweep has the least choice.
2. **Hexahedra in rows, and then tetrahedra.** Their skin starts with the nodes, segments and facets that hexahedra have on common vertices, edges and faces. A quadrilateral becomes two triangles, along its shorter diagonal.
   What the skin has is left as it is, but the recovery of the boundary may take the other diagonal of such a pair once, because the pyramid takes either. That happens often: the corners of
   regular hexahedra lie on common spheres, so chance picks the diagonal that the tetrahedra have. If recovery has to divide a triangle that hexahedra have too, that is `face-not-kept`.
3. **Shells and beams.**

Facets that two groups share are there once in the whole mesh, with a body on each side.

## Pyramids

A tetrahedron can't have a quadrilateral. So between a quadrilateral `p q r s` and the tetrahedra on its two triangles comes a pyramid, by the *pyramid open* of Owen, Canann and Saigal (1997):

1. The tetrahedra around the diagonal `p r` form a ring from one triangle to the other. A node `m` in the middle of the diagonal cuts each into two.
2. `m` is lifted off the quadrilateral into the body. The space that opens is the pyramid.

**It can always be done.** All faces of the ring but the two triangles belong to tetrahedra that have the diagonal, so each point inside the diagonal is strictly in front of all of them. Being in
front is an open condition. So `m` can be lifted by some way, and the grid decides if that is far enough to be seen. If not, that is `no-pyramid`. The ring has tetrahedra alone, even when other
quadrilaterals had their turn before, since a pyramid has no edge that is a diagonal of another one. A body with rows of hexahedra ([combine.md](combine.md)) has pyramids of its own already, and they keep off these diagonals.

The original goes on to transform tetrahedra until the pyramids are good. Here `m` starts at the best of some heights and then moves to where the worst of the elements at it is best.
Afterwards the same is done for all nodes inside that are at a bad element. A tetrahedron counts by its volume over the cube of its root mean square edge, and a pyramid by the worst of the
tetrahedra at its base's corners. A pyramid's sign is known all over its base, by the nine coefficients in [joined-check.md](joined-check.md).

**A flat tetrahedron** whose four corners are those of a quadrilateral can exist if the quadrilateral isn't plane. It is taken out, and the other diagonal opened.

**Volume.** A quadrilateral has less or more behind it than its two triangles, by half the volume of the tetrahedron on its corners, because the volume under a bilinear patch is the mean of those
under its two pairs of triangles. The volume that the body's mesh should have is moved by that.

**In second order** no solver knows a pyramid. There a face can't be shared by hexahedra and tetrahedra, and that is `not-supported` with the advice to tie the bodies.

## Ties

Every node of one side of a tie follows the other side. The side with more nodes is the one that follows, because then no element of the other one is left without a neighbour, and because the
results are much better that way ([writers.md](writers.md)). A side whose nodes follow something already has to be the other one.

The tolerance of a tie in the mesh is what is measured: how far the nodes of each side are from the facets of the other one. On a pin in a hole, those of the pin are in front of the hole's
flat facets, and those of the hole behind the pin's. Facets of second order are covered with flat pieces between corners,
middles and the centre, and the room between a piece and its parabola is added.

## Parts

The mesh says how many parts hang together, and the checker counts them again. The number comes from the geometry alone: solids are wholes, faces of sheets and edges of wires hang together by common
edges and vertices, and ties and links join them.

## What it can't do

- Bodies of different groups that run into each other are only noticed by the checker.
- Hexahedra are as large on a common face as their sweep needs, and the tetrahedra beside it have to follow.

## Tests

`tests/mixed_test.rs`

## Sources

- S. J. Owen, S. A. Canann, S. Saigal, *Pyramid elements for maintaining tetrahedra to hexahedra conformability*, Trends in Unstructured Mesh Generation, ASME AMD 220, 1997, pages 123 to 129,
  [record](https://researchwith.njit.edu/en/publications/pyramid-elements-for-maintaining-tetrahedra-to-hexahedra-conforma/), looked up on 2026-12-24.
  The operation and its name are from there. The choice of the place and the argument above are ours.
