# Better tetrahedra

Code: `crates/optimise`. It changes a `mesh_tet::Volume` and never the triangles or nodes of its skin.

## Method

The quality of a tetrahedron is the smallest sine of its six dihedral angles, which is 0 if it is flat, whether it is a
needle, a cap or a sliver. A regular one has 0.94. The checker has another measure for flat elements: the least height over the longest edge, which has to be a
millionth. The two differ where a triangle of the skin is a needle itself. With a height of 1e-5 in the triangle, an angle of 3 degrees isn't enough. So the quality is also at most 1e-5 times
the square of what this part is in millionths. That is no concern from 3e-4 on. First, each inner node moves to the middle of its neighbours where that
helps the worst element there. Then come rounds over the elements below a goal of 30 degrees, from the worst up. Each gets,
until something helps:

1. **Edge removal.** The tetrahedra around one of its edges are replaced by the best triangulation of the ring around it,
   found by dynamic programming (Klincsek's method for polygons, used so by Shewchuk 2002). Three tetrahedra become two,
   four become other four, and so on up to a ring of ten.
2. **Face removal.** Two tetrahedra at one of its faces become three.
3. **Smoothing.** A node inside moves uphill for as long as the worst element around it gets better (Freitag and
   Ollivier-Gooch 1997). The way uphill for several elements at once is the point nearest to the origin in the convex hull of
   their gradients, found exactly in the manner of Gilbert, Johnson and Keerthi 1988.

After 4 rounds, up to 12 more take only what is near an element below 15 degrees, try again also where nothing has changed,
accept smaller gains and may do more:

4. **Take a node away** by moving it onto a neighbour.
5. **Fill a space anew without the node.** The space is what is around an inner node, and then the same with its neighbours
   (small polyhedron reconnection). A search with backtracking puts tetrahedra on the nodes of the border alone. It always
   goes on at the triangle with the fewest ways to do so, and after a success asks for a better one. When no triangle is
   left open, the filling is right: all tetrahedra are positive and their faces add up to the border, so each point inside
   is covered once.
6. **Add a node** inside the ring of an edge, already smoothed. As this makes more elements, it has to be twice as good or 3
   degrees better.
7. **Fill the space around the element anew**, in the same way as in 5.
8. **Dig.** A node goes into the element, or into the middle of what is around it. The space that will be filled from the node starts as that one
   element. Again and again the neighbour behind the face that looks worst from the node joins it, and the node climbs to where it sees all
   faces best (Klingner and Shewchuk insert nodes in a similar way). The best of these spaces counts if it is a quarter as good as the goal.
   In place of an element that the checker would call flat, below 1e-5, anything ten times as good as that counts, and if nothing is, ten times as good as the element, but at least 2e-6.
   In thin places nothing is that good, and more nodes there gain little. This helps where all corners of a flat element are on the skin. In a cylinder
   of 6 by 6 by 6 squares it takes the smallest angle from 2.6 to 9.2 degrees.

The search in 5 and 7 is slow, up to 0.5 microseconds for each tetrahedron looked at, so it gets a fixed number of these:
500,000 and 50 for each element. Step 8 may look at 100,000 faces and 5 for each element. The worst elements come first. Elements that the checker would call flat have steps of their own, ten times as many or more,
since the merely bad ones would take them all in the first of the last rounds.

The last rounds may try as many elements as there were at the start and 500,000 more. After that they take only what is near an element below 0.002. Where a body is thinner than its
triangles are wide, most elements are bad and stay so, however many nodes come: in a model of Thingi10K with 134,000 triangles each further round took 40 s, and about 330,000 elements stayed below 15 degrees.

A step counts only if the worst quality among the elements that it replaces rises, so the worst of all never falls and the
work ends. It has to rise by a fixed amount, 0.001 for a flip and 0.003 or 0.01 for the others, or else small gains would go on for long. Where nothing brings that much to an
element below 0.002, all is tried once more, and a tenth of what was there and 1e-6 are enough. In a layer of a ten-thousandth of the width nothing is better than 1e-4. Without
this, 13 of 52 gears with such a layer kept an element that is really flat, and none does with it. Small gains come last, since after one of them what helps more may not go any
longer: taken at once, they left a flat element in a model of Thingi10K that meshes without them. Exact `orient` has to be positive for every new element. Nodes stay on the grid.

## How it fails

- **Thin places** with one element through the wall have all nodes on the skin, which can't move. There the result is partly
  luck. In a wedge of 1 degree, where 1.00 is possible, 23 of 24 numberings reach 0.93 or more, and one ends at 0.50.
  Without steps 5 and 7, 9 of 24 end at 0.50. In a tube with a 1% wall and 24 elements around, 8 of 24 end at 0.44 and the
  others between 1.21 and 1.47.
- **A sharp edge of the model** sets an upper limit on the angle there, and so does a long thin triangle of the skin.

- **Triangles just above the limit** of 2e-6 that the skin has for them. In a model of Thingi10K one with 1.8e-5 is left with an element of half the height that is needed. Of 55 columns of our own with
  such needles, 16 kept a flat element with angles as the only measure, and none does now.

The outcome says how good the worst is. Nothing here decides whether a mesh is valid.

## Sources

- L. A. Freitag, C. Ollivier-Gooch, "Tetrahedral mesh improvement using swapping and smoothing", International Journal for
  Numerical Methods in Engineering 40, 1997. [report version](https://www.osti.gov/biblio/414383)
- J. R. Shewchuk, "Two Discrete Optimization Algorithms for the Topological Improvement of Tetrahedral Meshes", 2002,
  unpublished. It is cited and described by Klingner and Shewchuk.
- B. M. Klingner, J. R. Shewchuk, "Aggressive Tetrahedral Mesh Improvement", 16th International Meshing Roundtable, 2007.
  [researchr](https://researchr.org/publication/KlingnerS07)

- "Small Polyhedron Reconnection: A New Way to Eliminate Poorly-Shaped Tetrahedra", 15th International Meshing Roundtable.
  [DOI](https://doi.org/10.1007/978-3-540-34958-7_14). Only the title and the idea were used. The search here is our own.
- E. G. Gilbert, D. W. Johnson, S. S. Keerthi, "A fast procedure for computing the distance between complex objects in
  three-dimensional space", 1988. [record](https://deepblue.lib.umich.edu/handle/2027.42/5059)
- G. T. Klincsek's method for polygons. The search found no record page of the paper.
  [Wikipedia](https://en.wikipedia.org/wiki/Minimum-weight_triangulation) describes it.

The records were looked up on 2026-12-23. The methods are used from general knowledge, and no code was read.
