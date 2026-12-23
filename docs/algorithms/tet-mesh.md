# Tetrahedra inside a skin

Code: `crates/mesh_tet`. Input: a `skin::Skin` that is closed around each body, the geometry and a size field. Output: a
`Volume`, whose tetrahedra all have positive volume and have every triangle of the skin among their faces.

## Method

1. **Box.** The grid's cube, whose eight corners are nodes of the kernel, is cut into five tetrahedra. The model takes up at
   most half of the grid, so all other nodes are inside.
2. **Delaunay.** The skin's nodes are inserted one at a time (Bowyer 1981, Watson 1981). A walk through the neighbours finds
   the tetrahedron that holds the node (Devillers, Pion, Teillaud 2002). All tetrahedra whose sphere holds it, found by
   going on from there, are replaced by new ones between the node and the hole's border. `in_sphere_moved` decides, with
   the node's number as its rank, so there are no ties, the hole is always star-shaped, and the result doesn't depend on
   the order of insertion. The order is a biased random one with a space-filling curve in each round (Amenta, Choi, Rote
   2003), which only makes it fast.
3. **Edges.** Each edge of a skin triangle has to be an edge of the tetrahedra. A missing one is crossed by faces and edges
   of tetrahedra. Flips take these away: a face goes by turning two tetrahedra into three, and an edge by filling the ring
   of tetrahedra around it anew without it (George, Hecht, Saltel 1991). A flip counts only if fewer faces cross
   afterwards. If none helps, the skin gets a new node on the true curve or surface in the middle of the edge, and its
   two halves are looked for instead.
4. **Triangles.** With its three edges there, a triangle is missing only if edges pass through it. These go in the same
   way, and if that fails, the triangle's longest edge is split.
5. **Limit.** After more splits than a tenth of the skin's nodes and 1000, it is `boundary-not-recovered`, with the place.
6. **Material.** Skin triangles are walls. Each side of a wall says which body is there, from `Topology::sides`. All that
   connects without passing a wall gets the same answer from all of its walls, and what holds a corner of the box is
   outside. Anything else is a fault: `sides-disagree` or `open-skin`. A cavity needs no special treatment. All that isn't
   material goes.
7. **Points inside.** The tetrahedron that is largest against the wanted size gets a node at the centre of its sphere, if
   this centre can be seen from it without a wall between, and isn't closer to any node of the hole than 0.7 of the
   wanted size, or to any wall than half of that. Holes stop at walls.

`optimise` comes after that, see [optimise.md](optimise.md).

## Thin walls

A triangle on the outside of a wall has an empty sphere through its corners whose centre is far outside, as long as the
triangles are Delaunay on the surface. The sphere's cap below the triangle is flat, so nodes on the other side of the wall
don't matter. The same holds on the inside with a centre in the void. So a good skin needs few flips even with one element
through a wall of 1%. Splits come where triangles are long and thin against the wall's thickness or the skin isn't Delaunay.

## How it fails

- **Skin that crosses itself or almost does.** Its edges can't all be there, so splits go on until the limit.
- **Small angles between faces.** Splitting one face's edge can take away an edge of the other, and so on. Flips avoid most
  of this. Below some angle the limit is reached.
- **New nodes on a curved surface** move the skin by the height of the triangle's arch. If something else is closer than that,
  the skin crosses itself. The limit catches it, and the checker would.
- **Two nodes at one place** or a node on another skin triangle: `coincident-nodes` right away, or the limit.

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

The records were looked up on 2026-12-23. The methods are used from general knowledge, and no code was read.
