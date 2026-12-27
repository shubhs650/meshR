# Curved tetrahedra with ten nodes

Code: `crates/meshcheck/src/{curved,apart}.rs` for the checker and `crates/high_order` for the engine. They share no code.

An element has a corner node at each corner and a middle node on each edge, and maps the tetrahedron onto a curved one by

`F(l) = sum over i, j of l_i l_j C_ij`, with `C_ii = x_i` and `C_ij = 2 m_ij - (x_i + x_j) / 2`

where `l` are the four barycentric coordinates and the control points `C_ij` are symmetric. The same holds for a facet, with
three corners. Our code uses `D = 2 C`, which is an integer: `D_ii = 2 x_i` and `D_ij = 4 m_ij - x_i - x_j`.

## The checker

A second-order file passes if all of this holds:

1. **Straight version.** With straight edges, the corners make a valid mesh by all steps of [tet-check.md](tet-check.md).
2. **Middles.** All elements at an edge have the same middle node there, and a middle node belongs to one edge and is no corner.
   So the curved faces of neighbours are the same surface.
3. **Whole elements.** The determinant of F's derivative is positive everywhere in each element.
4. **Boundary.** The curved outer facets meet only in the nodes and edges that they share, and so they do on the whole way
   from straight to curved.

### Whole elements

The derivative of F along coordinate k is `sum over j of l_j E_kj`, with `E_kj = D_kj - D_0j`. So the determinant is a cubic
polynomial in `l`, and

`J(l) = sum over j, k, m of l_j l_k l_m det(E_1j, E_2k, E_3m)`

Collect equal products of `l`: 20 sums, one for each way to pick three of four corners with repetition. Each product is positive
inside the element, so if all 20 sums are positive, so is J everywhere. This is the bound of George and Borouchaki, and of Johnen,
Remacle and Geuzaine, who write it with Bernstein polynomials. It is a sufficient test and no sampling: an element that fails it may
still be good, and is refused as `element-not-shown-valid`. At a corner, the sum is the determinant itself, so there a failure is an
`inverted-element`.

Every component of `D` has to be at most 2^39, which is half of the grid, or the file is refused as `curve-off-grid`. The engine takes a
grid with enough room. Then `E` is at most 2^40, a determinant at most 6 · 2^120, and a sum of six of them at most 2^125.2, which fits
in `i128`.

The volume is the integral of J: `sum of (a! S_a) / 720` over the 20 sums S_a, where a! is 6, 2 or 1 for three, two or no equal corners.

### Boundary

Let P and Q be two curved facets. A number t moves the middles from straight (0) to curved (1), and every control point moves on a
line. Three tests show that P and Q are apart for all t at once. Each looks for a direction n in floating point, and then checks it
in exact integers. The search goes to the point nearest to 0 in the hull of all vectors that n has to face, as Gilbert, Johnson and
Keerthi do for distances.

| Shared | Shown |
|---|---|
| nothing | n separates the control points: `n · (p - q) > 0` for all pairs, for t = 0 and t = 1. A facet lies in the hull of its control points |
| a corner v | `n · (p - v) > 0` and `n · (v - q) > 0` for all other control points. All of P but v is in front of a plane through v, and all of Q behind |
| the edge vw | the union of both is one to one, see below |

If the test fails, both facets are cut in four, whose control points are again integers when multiplied by 4 (or by 8 for a facet of degree 3; numbers that would get too large for 64 bits aren't cut, and count as not shown), and each pair of parts
is tested, with the points and edges that they share. After six rounds or 4000 tests, the file is refused as `facets-not-shown-apart`.
Thin curved walls need some rounds: an element that turns by 30 degrees bulges by more than a wall of 1% of the radius.

**Two facets at an edge.** Put v at (0, 0) and w at (1, 0) of a plane, the third corner of P at (1/2, 1/2) and that of Q at
(1/2, -1/2). F maps this rhombus D onto P and Q together. Its derivative is linear in each half, so it is always a mean of the six
matrices A at the corners of the halves. Take a 2 by 3 matrix N, such that the symmetric part of `N A` is positive definite for all
six, for t = 0 and t = 1. For different points x and y of D and e = y - x, `e · N (F(y) - F(x))` is the integral of `e · N A e` along the
segment between them, which stays in D, as D is convex. So it is positive, and F(x) isn't F(y). N undoes the
mean of the six, after a projection along the direction between the two facets. Its row for the direction along the edge may count less, by
up to 10^-7: needles lean by many times their height, and need little of that row. Which N is tried is a guess, and exact numbers decide.

A facet that is alone is the same case with three matrices. If it has to be cut, its parts are tested in pairs too.

### Why this is enough

Let M be the straight mesh, valid by step 1, and F_t the map that moves its middles by t.

- By step 4, F_t is one to one on the boundary of M for every t. So the boundary moves without ever crossing itself, and the regions that
  it encloses, and how they are nested, stay the same. For M, step 1 showed that the winding number of the boundary is 0 or 1 around
  every point that isn't on it. So this also holds for F_1.
- Around a point p that is on no face of a curved element, the winding number of the boundary is the sum over all elements of the number
  of times that each covers p, since faces inside cancel by step 2, and each covering counts +1, as J is positive by step 3.
- So p is covered at most once. If two elements overlapped, or one covered a part of space twice, then by step 3 a whole small region
  would be covered twice, and some of its points are on no face.

So the elements are one to one, and their interiors are disjoint.

### What is not proved

All of this is tested, and the argument is on paper. `docs/PROOF-STATUS.md` says so. The proved rules of `tet_rules` still run, on the
straight version.

### What it doesn't cover

- **Middle nodes near the CAD entity.** The file doesn't hold the geometry. The engine checks it, see below. Volumes and areas of the
  curved elements are compared with the geometry as for straight ones.
- **Areas** are integrated numerically, with 64 points for each facet. That is accurate to a hundred-thousandth, unless a facet is nearly
  creased. Volumes are exact.
- Elements that are good and fail a sufficient test. They are refused, with their place.

## The engine

1. Mesh with straight elements, on a grid with steps four times as long (`Frame::for_curves`), so that the control points fit.
2. Put a node in the middle of each edge: for an edge of the skin on the true curve or surface (`skin::Middles`, as for
   [measures.md](measures.md)), and else halfway.
3. Where an element's least sum is below 0.4 of what a straight one has, move its middle nodes inside. The sums change evenly with
   the place of one node, so the best place for it is a small linear problem: go uphill, as [optimise.md](optimise.md) does. Nodes on
   the skin never move.
4. **Middles that give way.** If an element's least sum is still below 0.1, the middle node of one of its sides on the skin goes half
   of the way to the straight side, then three quarters, then all of it, and step 3 runs again. It is the side that helps most. If the
   element has none, those of the elements around it give way. A node may leave the true surface by `give` times the length of its side,
   0.21 by default. That is all of the way for a quarter of a circle. Sides turn that much only across a fillet that is smaller than
   `smallest`, and at 30 degrees all of the way is 0.07.
5. Compute the 20 sums in integers. If one isn't positive, refuse the mesh as `curved-element-folds`, with the place.
6. `fit::check` measures the distance of all nodes of the skin, corners and middles, from their CAD faces. More than rounding, what the
   file's own gaps are, and what a node gave way by, is refused as `node-off-surface`.
7. `checked::mesh_checked` lets the checker read the written file. If it can't show that some facets are apart, their sides give way as
   well, and it reads the next file. That ends after 20 rounds, or when nothing can give way any more.

The outcome lists each node that gave way, with its distance from where it should be, and the file's measures say what that leaves out.
It can't be avoided at an edge where two faces touch without an angle: there, an element that follows both is flat at the edge, however
small it is. An element that is allowed no such node is refused.

`programs/curve_shapes.rs` runs this and the checker on the 12 sample shapes. On 2026-12-23, for sides of 0.3, 0.5, 0.8 and 10:

| Turn along a side | Accepted | Refused |
|---|---|---|
| 30 degrees, the default | 48 of 48 | |
| 45 degrees | 48 of 48 | |
| 60 degrees | 45 of 48 | the ring, 3 times |

That was without step 4. Without step 3 as well, three meshes of the flange with bolt holes are refused as well, at 45 degrees. Moving corners inside, too, and splitting
faces or elements with two sides on a smooth surface were tried: they changed nothing or made it worse, so they are gone.

A cone's tip needs many triangles around it. With three, the middles of the sides leave the tip in directions so close to one plane
that an element there folds. [surface-mesh.md](surface-mesh.md) says how the tip gets eight.

## Sources

- P. L. George and H. Borouchaki, "Construction of tetrahedral meshes of degree two", International Journal for Numerical Methods in
  Engineering, 2012. [doi:10.1002/nme.3364](https://doi.org/10.1002/nme.3364)
- A. Johnen, J.-F. Remacle and C. Geuzaine, "Geometrical validity of curvilinear finite elements", Journal of Computational Physics 233,
  359-372, 2013. [doi:10.1016/j.jcp.2012.08.051](https://doi.org/10.1016/j.jcp.2012.08.051). Its preprint was read for the 20 sums.
- E. G. Gilbert, D. W. Johnson and S. S. Keerthi, "A fast procedure for computing the distance between complex objects in
  three-dimensional space", IEEE Journal of Robotics and Automation, 1988. [IEEE](https://ieeexplore.ieee.org/document/2083)

The records were looked up on 2026-12-23. The tests for two facets are our own.
