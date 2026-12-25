# Plan of phase 6: scale and assurance

| Step | Crate | Method |
|---|---|---|
| Measure first | `tests/outside/compare_gmsh.py`, `meshr mesh` | Where the time goes on the ten slowest files, on one thread |
| Threads | new `crew` in layer 0 | `map(count, work)`: a fixed list of tasks, taken in turn by the threads, and put together in the order of the list. The first error in that order wins. So nothing depends on who was faster |
| Faces, bodies and edges at once | `mesh_line`, `mesh_surface`, `mesh_tet`, `survey` | Each face knows its edges' nodes before it starts, and each body its faces. New nodes are numbered afterwards, in the order of faces and bodies |
| One large body | `optimise`, `high_order`, `meshcheck` | What only reads runs at once: nearest points, measures, pairs of facets. What changes the mesh stays in one thread unless the profile says that it has to go |
| Limits | `job`, `pipeline` | `limit elements`, `limit memory` and `limit time` with the reasons `too-many-elements`, `too-much-memory` and `out-of-time`, each with the stage. The first two are decided by counts, so they give the same answer everywhere |
| Proofs | `tet_rules`, or a sister for other shapes | Faces of hexahedra, wedges and pyramids fit together, as for tetrahedra. Then positive coefficients give a positive determinant |
| Large sets | `tests/outside` | Thingi10K as triangles straight to the tetrahedra, HexMe, 1,000 parts of ABC by a fixed list with a fifth held back |
| `docs/MAINTAINING.md` | | How to change what, how to read a refusal, how to move to another compiler |
