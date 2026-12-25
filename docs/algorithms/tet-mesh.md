# Tetrahedra inside a skin

Code: `crates/mesh_tet`. Input: a `skin::Skin` that is closed around each body, the geometry and a size field. Output: a
`Volume`, whose tetrahedra all have positive volume and have every triangle of the skin among their faces.

## Method

1. **Box.** The grid's cube, whose eight corners are nodes of the kernel, is cut into five tetrahedra. The model takes up at
   most half of the grid, so all other nodes are inside.
2. **Delaunay.** The skin's nodes are inserted one at a time (Bowyer 1981, Watson 1981). A walk through the neighbours finds
   the tetrahedron that holds the node (Devillers, Pion, Teillaud 2002). All tetrahedra whose sphere holds it, found by
   going on from there, are replaced by new ones between the node and the hole's border. The order is a biased random one
   with a space-filling curve in each round (Amenta, Choi, Rote 2003), which only makes it fast.
3. **Ties.** `in_sphere_moved` decides, so there are none, and the result doesn't depend on the order of insertion. A node's
   rank is a one-to-one scramble of its number. With the number itself, a lattice numbered in rows gets the same diagonal in
   all squares of a wall. If the skin has the other one, all of them are missing (2,281 edges instead of 1,211 for a cube of
   20 by 20 by 20), and what recovery made of that had flat elements that `optimise` couldn't mend. The box's corners keep
   the lowest ranks in their order, as its first five tetrahedra are Delaunay only for that.
4. **Edges.** Each edge of a skin triangle has to be an edge of the tetrahedra. A missing one is crossed by faces and edges
   of tetrahedra. Those on curves of the geometry come first, since they can't give way, as Diazzi, Panozzo, Vaxman and Attene (2023) do it. Then the longest one is next, also after new nodes on the
   surface. In the order of their numbers, the halves of an edge came right after it, while all around was still missing, and were halved again down to the grid. Of 89 models of
   Thingi10K that the engine failed on, 47 mesh with the longest first and 42 with the shortest first. For each edge in this order, until it is there:
   - Flips: a face goes by turning two tetrahedra into three, and an edge by filling the ring of tetrahedra around it anew
     without it (George, Hecht, Saltel 1991). A flip counts if fewer faces cross afterwards, and up to 20 may only keep
     the number.
   - In a flat place the skin gives way. Four nodes of one plane are off it by rounding, so between nodes on a circle or a lattice there are flat tetrahedra on top of
     each other. No flip has room there. But which triangles a flat face has was only somebody's choice, so the skin takes the ones below which the elements of the body
     begin. From an end of the missing edge, the edge of those that crosses it first is brought into the skin by turning diagonals (Sloan 1993). An edge gives way 12 times
     at most. Skins that something else shares keep their triangles.
   - A node on either side of the edge, 0.6, 0.3 or 0.15 of its length away, where a good mesh would have one anyway. This
     takes away the long elements that lie flat on the skin. Once for each edge.
   - Where a single edge is in the way, both sides are filled anew, each with a node inside if there is no other way. That node goes where it is deepest below all faces
     that it has to see, which a linear program finds. The dual simplex steps are written out in `inside.rs`.
   - Delaunay's rule: diagonals in the flat place around the edge are turned until it holds there (Lawson 1977). A fan of 200 needles over a disc has edges that no mesh
     would have by itself.
   - A split: a new node on the true curve or surface in the middle of the edge, whose halves are looked for instead. All
     skin triangles and segments at the edge are split along. If one of our own nodes is in that very place, it becomes the
     skin's. Is the middle inside the circle around an edge of the geometry beside it, that one is split instead (Ruppert 1995), as the new triangles there would be
     flatter each time. Around the new node Delaunay's rule is brought back.
5. **Triangles.** With its three edges there, a triangle is missing only if edges pass through it. These go in the same
   way, and if that fails, the triangle's longest edge is split.
   - A pair of triangles that stands for a quadrilateral of hexahedra may have either diagonal. If the one that it has is missing, or one of the two triangles can't be freed, it gets the
     other one, once.
   - If one of our own nodes lies in the triangle, exactly in its plane, nothing passes through and it still isn't free. The node is pushed off the plane by 1, 2, 4 and
     more steps of the grid, and if it is too close to another edge for that, from the place that is deepest inside the tetrahedra around it. It may have to stay in two
     planes at once, and then there is no such place. So the triangle's longest edge is split. If the node there is the skin's, the skin touches itself, which is `skin-crosses`.
   - At the end, a flat tetrahedron that has two sides on one flat face is left outside: the skin turns the diagonal, so that the other two sides are the skin. Otherwise
     it would stay, since `optimise` changes no triangle of the skin.
6. **Material.** Skin triangles are walls. Each side of a wall says which body is there, from `Topology::sides`. All that
   connects without passing a wall gets the same answer from all of its walls, and what holds a corner of the box is
   outside. Anything else is a fault. A cavity needs no special treatment. All that isn't material goes.
7. **Points inside.** A tetrahedron waits for a node if its sphere's radius is above 0.78 of the wanted size, or above 1.6
   of its shortest edge (Shewchuk 1998). The worst comes first. The node goes to the first of these places that has room:
   the centre of the sphere, half-way there, the middle, over the smallest face, over the shortest edge on the skin. Room
   means 0.7 of the wanted size (or of the radius, if that is smaller) from other nodes and 0.4 of it from walls. Next to a
   skin that is finer than the wanted size, but not below 0.4 of it, the skin's edge counts instead, though never between
   two nodes inside. Where the skin isn't that fine, these always stay 0.45 of the wanted size apart. Nodes that recovery added keep others only 0.2 away, and don't count as a reason for more. Over a triangle
   of the skin that is lower than 0.3 of its longest side, a node also keeps 0.2 of that side away. At a needle's tip, closer ones gave
   thousands of flat elements.
8. **Holes are whole.** They stop at walls and nowhere else. The first node between two rows of fine nodes rightly takes the place of
   thousands of tetrahedra. An earlier version left out those without a corner near the new node. In a box with four strips 0.02 wide
   between large roundings, some long ones then stayed for good, with angles down to 0.002 degrees. Now the smallest is 25.6 degrees, in
   a third of the time.

A hole in tetrahedra that aren't Delaunay, after flips and within walls, may not be star-shaped as found. It shrinks
until all new tetrahedra have positive volume. No node gets lost that way: a node loses its last tetrahedron only if the
spheres of all around it hold the new point. The comment at `find_border` has the argument, and a test checks it over 12,600
random flips and 7,200 insertions.

`optimise` comes after that, see [optimise.md](optimise.md).

## Thin walls

A triangle on the outside of a wall has an empty sphere through its corners whose centre is far outside, as long as the
triangles are Delaunay on the surface. The sphere's cap below the triangle is flat, so nodes on the other side of the wall
don't matter. The same holds on the inside with a centre in the void. So a good skin needs few flips even with one element
through a wall of 1%. Splits come where triangles are long and thin against the wall's thickness or the skin isn't Delaunay.

## Refusals

A solid may hang together at one point or along one edge alone, as two cones do that meet with their tips. Its mesh would pass the checker, since it has the right
shape, but both parts could turn there, and a solver finds no answer. So before anything is meshed, with tetrahedra or hexahedra, `pipeline` joins the faces of
each shell over all edges that have two of them. If faces that aren't joined share a vertex or an edge, that is where the parts hang together, and the solid is
`not-supported` there. A shell that also hangs together elsewhere is fine, as is a cavity in a shell of its own.

| Reason | When |
|---|---|
| `open-skin` | an edge of the skin has only one triangle. This is looked for first |
| `coincident-nodes` | two nodes are in one place |
| `skin-crosses` | an edge of the skin passes through a triangle, or a node lies on one. If recovery fails for another reason, an exact search over the given skin still looks for this one, so the reason doesn't depend on the numbering |
| `skin-too-coarse` | a split on the true surface would fold the triangles beside it |
| `boundary-not-recovered` | more splits than 5,000 and three for each of the skin's nodes, or on a skin of more than 5,000 nodes, than 20,000 or a tenth of them. After the first 1,000 and a tenth an exact search looks whether the skin crosses itself, and if so there is no point in going on. With 1,000 and a tenth for all, 38 of 2,610 models of Thingi10K ended here, and 31 of those needed no more than this |
| `sides-disagree` | two triangles say different things about the space between them |
| `skin-folds` | a triangle looks away from its surface (from `into_mesh`) |
| `bad-size` | the wanted size somewhere isn't a positive number |
| `short-edge` | an edge is shorter than two millionths of the wanted size there. An element beside it would be flat for the checker. `remove-short-edges` makes a vertex of it |
| `too-many-elements` | more than the caller's limit |

## What it can't do

- **Splits change the skin.** What others made of the old one, like a mesh of the neighbour, no longer fits. For good skins
  they are rare: 4 for 84,000 nodes over the 160 meshes of `mesh_tet_test`.
- **An edge that a surface arches away from.** A split moves the skin by the height of the arch. If something else is closer
  than that, the skin crosses itself. So chords have to stay well below the thickness of a wall.
- **Angles are only as good as the skin's.** The sample cylinder has four nearly flat triangles at its rim, and with them
  elements of 1.9 to 2.8 degrees at any size.

## Data

Flat arrays: four corners and four neighbours for each tetrahedron, where a neighbour is `4 * tetrahedron + face`. Corner 0,
1, 2, 3 of a positive tetrahedron: `orient > 0`. Edges of the skin are in one hash table of our own, whose order never
reaches a result.

## Sources

- A. Bowyer, "Computing Dirichlet Tessellations", The Computer Journal 24, 1981.
  [researchr](https://researchr.org/publication/Bowyer81)
- D. F. Watson, "Computing the n-Dimensional Delaunay Tessellation with Application to Voronoi Polytopes", The Computer
  Journal 24, 1981. [researchr](https://researchr.org/publication/Watson81-0)
- O. Devillers, S. Pion, M. Teillaud, "Walking in a Triangulation", International Journal of Foundations of Computer Science
  13, 2002. [HAL inria-00102194](https://hal-univ-tlse3.archives-ouvertes.fr/INRIA/inria-00102194)
- N. Amenta, S. Choi, G. Rote, "Incremental Constructions con BRIO", Symposium on Computational Geometry 2003.
  [page](https://page.mi.fu-berlin.de/rote/Papers/abstract/Incremental+constructions+con+BRIO.html)
- P. L. George, F. Hecht, E. Saltel, "Automatic mesh generator with specified boundary", Computer Methods in Applied
  Mechanics and Engineering 92, 1991. [record](https://portal.mardi4nfdi.de/wiki/Publication:1191976)

- C. L. Lawson, "Software for C1 Interpolation", Mathematical Software III, 1977. [NASA report](https://ntrs.nasa.gov/citations/19770025881)
- L. Diazzi, D. Panozzo, A. Vaxman, M. Attene, "Constrained Delaunay Tetrahedrization: A Robust and Practical Approach", 2023.
  [arXiv 2309.09805](https://arxiv.org/abs/2309.09805)
- J. Ruppert, "A Delaunay Refinement Algorithm for Quality 2-Dimensional Mesh Generation", Journal of Algorithms 18, 1995.
  [paper](https://www.wias-berlin.de/people/si/course/files/Ruppert95.pdf)
- S. W. Sloan, "A fast algorithm for generating constrained Delaunay triangulations", Computers & Structures 47, 1993.
  [record](https://scilit.com/publications/05ce7718e48fd83f3e353db964b80866)
- S. Rebay, "Efficient Unstructured Mesh Generation by Means of Delaunay Triangulation and Bowyer-Watson Algorithm", Journal
  of Computational Physics 106, 1993, for points placed by the size. [OSTI](https://www.osti.gov/biblio/5152158)
- J. R. Shewchuk, "Tetrahedral Mesh Generation by Delaunay Refinement", Symposium on Computational Geometry 1998, for the ratio
  of radius to shortest edge. [paper](https://www.cs.jhu.edu/~misha/Spring20/Shewchuk98.pdf)
- The space-filling curve is Hilbert's. [Wikipedia](https://en.wikipedia.org/wiki/Hilbert_curve) describes it. The code's
  way of undoing turns from the top bit down is known from J. Skilling, "Programming the Hilbert curve", 2004, for which the
  search found no record page.

The records were looked up on 2026-12-23 and 2026-12-25. The methods are used from general knowledge, and no code was read.
