# Status

**Phase 0, foundation: gate passed on 2026-12-23.** Next is phase 1: lines, surfaces and tets.

## Gate of phase 0

| Asked | Result | Command |
|---|---|---|
| Sign tests proved | `orient`, `turn`, `in_sphere`, `in_sphere_moved`, with no axioms | `tools/rt prove exact` |
| Fuzzed against big integers | 1,200,000 cases of six signs each, 0 wrong | `tools/rt gate SEED` (seeds 5, 77 and 2026) |
| Good meshes accepted | 72 of 72: 9 shapes, renumbered, moved and turned | `tools/rt test meshcheck_test` |
| At least 20 kinds of broken mesh rejected | 54 of 54, each for the expected reason | the same |

Beyond the gate: the checker agrees with a slow second method on 6,000 random meshes and 155,000 pairs of triangles. Its
rules on positive elements and matching faces are proved. Of 18 bugs planted in it, the tests notice 16, and the other 2
can't change an answer.

## What works

| Part | State |
|---|---|
| Exact signs, storage, named errors | done |
| Geometry interface, block, cylinder, cone, tube, ball, ring, cavities | done; holes across a wall and flanges are phase 1 |
| Mesh for 13 shapes, with neighbours | done |
| Native file | written and read |
| Checker | first-order tetrahedra, one or more bodies that share faces |
| Mesh generation | none yet; test meshes come from a bent lattice |
| STEP, shells, beams, hex, mixed, planner, Abaqus, VTK, command line | none yet |

9 crates of the engine and checker are proved memory-safe or more, `docs/PROOF-STATUS.md` has the details.
8 test programs and one fuzz script.

## Numbers

- The gate takes 17 s if no proof changed. One crate's proof takes 4 to 11 s, a development build 0.1 s.
- `meshcheck` takes 0.88 s and 203 MB for 1.3 million tetrahedra, on one thread.
- `in_sphere` takes 21 to 30 ns, `orient` 8 to 14 ns.

## Known gaps

- The argument that the checker's rules exclude overlaps is on paper, not proved.
- For thin walls, the allowances on volume are too generous to mean much. The engine has to state signed differences.
- `docs/BENCHMARKS.md` has no cases for quads, shells, beams and mixed meshes yet.

## Next three actions

1. `size_field` and `mesh_line`: sizes from curvature and growth, graded edges on CAD curves.
2. `mesh_surface`: triangles on trimmed faces, with one shared set of nodes for each edge.
3. `mesh_tet`: Delaunay insertion with `in_sphere_moved`, then recovery of the boundary.
