# Checking hexahedra and wedges

Code: `crates/meshcheck/src/{bricks,whole,apart}.rs`. This page is about files whose solid elements are hexahedra (8 or 20 nodes) and wedges (6 or
15). Tetrahedra go through [tet-check.md](tet-check.md). A file with several shapes, pyramids or ties goes through the rules here and those in [joined-check.md](joined-check.md).

The faces of these elements bend: four corners seldom lie in one plane. So even a first-order mesh is a curved one, and what follows is the
argument of [curved-tets.md](curved-tets.md) with other shapes.

## What is established

Take a file that passes. Then, in the coordinates that it states:

1. **Whole elements.** The determinant of each element's map is positive everywhere in it.
2. **Faces.** Two elements at a face have the same nodes there, in opposite order, with the same middles. Every other face is a facet of the file, and
   so is one between two bodies.
3. **Boundary.** The curved outer facets close, and meet only in the nodes and edges that they share.
4. So **no two elements overlap**, and none covers a place twice.
5. CAD edges and vertices are as in tet-check.md, and volumes and areas are those of the geometry within what the file allows.

## Method

**Whole elements.** The map of a hexahedron is a polynomial in three coordinates from 0 to 1, of degree 1 in each for 8 nodes and 2 for 20. Its
derivatives and their triple product are polynomials too, and Bernstein's form of the product has 27 or 216 coefficients. The product lies between the least and the greatest
of them. So if all are positive, it is positive everywhere. For a wedge the form is that of a triangle times a line, with 9 or 90 coefficients.

It is sufficient and not necessary. If a coefficient isn't positive, the element is cut in eight and each part looked at, up to three times. A
part's corner is a point of the element: if the determinant isn't positive there, the element is `inverted-element`, and if nothing is decided
after three rounds, it is `element-not-shown-valid`.

Coefficients are sums in `f64` of products of whole numbers below 2^53. Rounding is off by less than 1e-13 of the product of the largest derivatives in the
three directions, and a coefficient counts as positive only above 1e-12 of that.

The mean of all coefficients is the volume.

**The same once more, proved.** `brick_rules::{is_whole_hex, is_whole_wedge, is_whole_pyramid}` have to say yes as well about each first-order element that
was accepted without a cut, or the reason is `internal-disagreement`. They work in whole numbers. Their contract is about each place in the element with rational coordinates: these are given as weights
of opposite sides, so 3 and 1 stand for a quarter of the way. The determinant of the map's derivatives there, times the sums of the weights, is a sum of products of weights, each times one of the
coefficients. The proof expands the determinant into that sum. So positive coefficients make it positive. The determinant is continuous, so at the other places it is at least 0, and as
the coefficients are bounds, it isn't 0 either. This last sentence is argued here and not proved.

An element that has to be cut is judged in `f64` alone. That takes a badly bent one.

**Faces.** Each face is written from its least node on, towards the lesser neighbour. Faces with the same nodes in another order cross each other, and are refused.
In the end the proved `brick_rules::fit_together` has to say yes as well, or the reason is `internal-disagreement`. Its contract is that of `tet_rules`, which
`tet-check.md` explains, for faces with three corners and once more for those with four.

**Boundary.** Each facet with four corners is cut in two triangles. A bilinear facet with corners a, b, c, d is a polynomial of degree 2 on each of them, whose control point
between a and c is (b + d) / 2. A facet with 8 nodes is of degree 3 there: its control points, times 6, are whole combinations of the nodes. So all facets are curved triangles, as in
curved-tets.md. Then:

1. The triangles close: each edge is passed as often forward as back.
2. No triangle crosses itself, and no two meet but in what they share. A separating direction shows it, or a matrix that takes every way along the triangles forward, or
   both after cutting the triangles in four. The directions are sought in floating point and tested in whole numbers.
3. In front of each piece of the boundary there is nothing. From a node of the piece that no other piece has, a straight line to far away passes the other pieces as often into the
   material as out of it. This is counted exactly, with flat triangles between the corners. It holds for the curved ones if none of them passes the node on its way from flat to curved, which
   is shown with separating directions again.
4. The sign of a piece's volume says whether it is around material or around a cavity.

The boundary is never compared with its flat version, unlike that of tetrahedra. In a thin wall the flat triangles of both sides can cross although the curved ones don't.

## Why this is enough

Let W be how often the boundary turns around a point. Inner faces cancel and determinants are positive, so W is the number of elements that cover the point, wherever the point is on
no face. So W has to be 0 or 1 everywhere.

By step 2 the pieces don't cross. A piece is connected through edges with two facets, and it closes, so its own number of turns is 0 on one side and 1 on the other all along it, or -1 and 0 for a cavity.
The other pieces turn around all of the piece equally often, since they don't cross it. Step 3 finds that number at one node, and step 4 the piece's own. So W is 0 in front of
each piece and 1 behind it. Every place where W changes is on some piece.

## Failure cases

Those of tet-check.md, and:

- `element-not-shown-valid`: nothing was decided after three cuts, or an element is longer than half of the grid. No frame of ours is that tight.
- `flat-element`: the height of an element at one of its corners is less than a millionth of its longest side, as for tetrahedra.
- `faces-disagree`: the same nodes in another order.
- `facets-not-shown-apart`: two facets cross, or nearly do. There is no `boundary-crosses` here.
- `cover-not-shown`: every node of a piece belongs to other pieces as well, or lies between a flat facet and the curved one, or the piece doesn't close by itself. The last happens
  if blocks touch in edges alone and in all of them, which no generator of ours makes.

## What it doesn't cover

As in tet-check.md. The proved rules cover the faces, and the inside of first-order elements that need no cut. All other steps are argued on paper and tested, not proved. The figures of quality
decide nothing.

## Sources

- A. Johnen, J.-C. Weill, J.-F. Remacle, *Robust and efficient validation of the linear hexahedral element*, 2017. [arXiv:1706.01613](https://arxiv.org/abs/1706.01613)
- A. Johnen, J.-F. Remacle, C. Geuzaine, *Geometrical validity of curvilinear finite elements*, J. Comput. Phys. 233 (2013), as in curved-tets.md.
- The cut into triangles of degree 2 and 3, and the argument about the boundary, are ours.
