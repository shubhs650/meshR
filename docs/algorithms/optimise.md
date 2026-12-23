# Better tetrahedra

Code: `crates/optimise`. It changes a `mesh_tet::Volume` and never the triangles or nodes of its skin.

## Method

The quality of a tetrahedron is the smallest sine of its six dihedral angles, which is 0 if it is flat, whether it is a
needle, a cap or a sliver. It is best, 0.94, for a regular one. Elements with quality below a goal are taken from the worst
up, and each gets, until something helps:

1. **Edge removal.** The tetrahedra around one of its edges are replaced by the best triangulation of the ring around it,
   found by dynamic programming (Klincsek's method for polygons, used so by Shewchuk 2002). Three tetrahedra become two,
   four become other four, and so on up to a ring of ten.
2. **Face removal.** Two tetrahedra at one of its faces become three.
3. **Smoothing.** A node inside moves uphill along the gradient of the worst elements around it, for as long as the worst
   gets better (Freitag and Ollivier-Gooch 1997).

A step counts only if the worst quality among the elements that it replaces rises, so the sorted list of qualities gets
better with each step and the work ends. Exact `orient` has to be positive for every new element. Nodes stay on the grid.

Before that, one round over all inner nodes moves each to the middle of its neighbours where that helps the worst element.

## How it fails

- **Elements with all four nodes on the skin** can't be smoothed. If no flip helps, they stay.
- **A sharp edge of the model** sets an upper limit on the angle there.
- **A long thin triangle of the skin** limits its element.

The result says how good the worst is. Nothing here decides whether a mesh is valid.

## Sources

- L. A. Freitag, C. Ollivier-Gooch, "Tetrahedral mesh improvement using swapping and smoothing", International Journal for
  Numerical Methods in Engineering 40, 1997. [report version](https://www.osti.gov/biblio/414383)
- J. R. Shewchuk, "Two Discrete Optimization Algorithms for the Topological Improvement of Tetrahedral Meshes", 2002,
  unpublished. It is cited and described by Klingner and Shewchuk.
- B. M. Klingner, J. R. Shewchuk, "Aggressive Tetrahedral Mesh Improvement", 16th International Meshing Roundtable, 2007.
  [researchr](https://researchr.org/publication/KlingnerS07)

The records were looked up on 2026-12-23. The methods are used from general knowledge, and no code was read.
