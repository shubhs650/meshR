# Plan of phase 1: lines, surfaces, tetrahedra

Done on 2026-12-23. `STATUS.md` has the results.

```
geometry ─ size_field ─ mesh_line ─ mesh_surface ─ mesh_tet ─ optimise ─ high_order ─ io ─ meshcheck
                            └────────── skin ─────────┘
```

| Step | Crate | Method |
|---|---|---|
| Sizes | `size_field` | Sources, each a point with a size that grows with distance at a fixed rate. The size at a point is the least over all, found through a tree of boxes. Sources come from curvature, wall thickness and overrides for entities |
| Edges | `mesh_line` | Equal steps of the integral of 1 / size along the curve |
| First triangles of a face | `mesh_surface` | Constrained Delaunay triangulation in the face's parameters, in exact integers. A periodic face is triangulated with copies of its boundary on both sides, and the middle copy is glued to itself, so no seam is left. Around a pole or a tip, a fan closes the last ring |
| Good triangles | `mesh_surface` | Split, collapse, flip and smooth on the true surface. Nodes on edges stay |
| Volume | `mesh_tet` | Delaunay insertion of the skin's nodes with `in_sphere_moved`. Missing edges and triangles come back by flips, or are split at a point of the true curve or surface, up to a limit. The sides of the triangles say which tetrahedra are material. Then points where elements are too large, and never through the skin |
| Quality | `optimise` | Flips and smoothing that raise the worst element |
| Second order | `high_order` | Middle nodes on the true curve or surface. Where a whole element isn't provably good, its neighbours move, or it is refused |
| Files | `io` | Abaqus and VTK, beside our own format |

`skin::Skin` is what surface meshing hands to volume meshing. Gate: hollow sphere, thin cylinder, nozzle on a cylinder and
a flange with bolt holes, all accepted by `meshcheck`, and solved in CalculiX.
