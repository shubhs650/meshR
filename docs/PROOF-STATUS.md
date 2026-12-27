# Proof status

`tools/rt prove` checks all of this. There are no axioms, no `unproved` and no contracts weakened to pass.

| Crate | Label | What is proved |
|---|---|---|
| `exact` | functionally proved | Each test returns the sign of the integer expression in `specs/Tests.antt`, for all points on the grid, always ends, and never overflows. The filter never changes an answer. With distinct ranks, `in_sphere_moved` isn't 0 unless a, b, c, d are flat. |
| `tet_rules` | functionally proved | `all_positive` says yes exactly if every element has four nodes in the list and positive volume. If `fit_together` says yes, no two element faces are the same oriented triangle, each one has its reverse in another element or is an outer facet, and each outer facet is listed once and has an element behind it and none in front (`specs/Mesh.antt`). `fit_triangles` says the same about a list of faces. |
| `brick_rules` | functionally proved | If `fit_together` says yes, the same holds for the faces of a mesh of tetrahedra, pyramids, wedges and hexahedra: for those with three corners and for those with four (`specs/Cells.antt`, `specs/Mesh.antt`). If `is_whole_hex`, `is_whole_wedge` or `is_whole_pyramid` says yes, the determinant of the element's map is positive at every place with rational coordinates, but for a pyramid's tip (`specs/Whole.antt`). |
| `fault`, `arena`, `section`, `crew`, `step_file`, `geom_api`, `geom_shape`, `geom_analytic`, `geom_model`, `geom_source`, `virtual_topo`, `prep`, `idealise`, `partition`, `assembly`, `size_field`, `mesh_core`, `skin`, `mesh_line`, `mesh_surface`, `survey`, `mesh_hex`, `mesh_mixed`, `mesh_tet`, `optimise`, `combine`, `high_order`, `fit`, `pipeline`, `planner`, `io`, `meshcheck`, `checked`, `job`, `cli` | memory-safe | No access out of bounds, no use of freed memory. Nothing about results. |
| `step_samples`, `facets` | memory-safe | Only tests use it. |
| `samples`, `model_samples`, programs and tests | unproved | Only tests use the crates. `programs/meshr.rs` is a single call of `cli`. |

A label says what `tools/rt prove` establishes about the source. `tools/rt build` compiles the same source without checking
the proofs, and trusts that they were checked.

## Not proved

- **The step from the checker's rules to "no two elements overlap".** `docs/algorithms/tet-check.md` argues it on paper.
- **Parsing, body tags, interfaces, segments and points, crossing triangles, the cover test and measures** in `meshcheck`. Tests cover them:
  83 kinds of damage, 6,000 random meshes and 155,000 pairs of triangles against a second method, and 18 planted bugs.
- **Curved elements.** `docs/algorithms/curved-tets.md` argues on paper that its four steps exclude overlaps. Tests compare each step with
  dense sampling, on 6,000 random elements and 9,000 random pairs of facets, and 11 kinds of damage.
- **Shells, 2D elements and beams.** `docs/algorithms/shell-check.md` argues on paper what the rules establish. Its bounds for bent elements are
  sums in `f64` with a margin for rounding. Tests damage files and compare with dense sampling.
- **Hexahedra and wedges.** `docs/algorithms/hex-check.md` argues on paper that elements which aren't folded, matching faces and a boundary that doesn't cross itself exclude overlaps. The faces are proved, and so is the inside of first-order elements, by `brick_rules`.
  Not proved are elements of second order and those that have to be cut in eight, which are judged by sums in `f64` with a margin for rounding.
  Tests: 128 good meshes, 106 kinds of damage, and 4,000 random elements against dense sampling.
- **Mixed solids, ties, links, springs and masses.** `docs/algorithms/joined-check.md` argues on paper what the rules establish. Tests: 49 mixtures, 464 ties and 24 links that are good, 208 kinds
  of damage, and 2,000 random pyramids against dense sampling.
- **`fit_together` and the `is_whole` rules saying no.** A wrong no would show up as `internal-disagreement`, which refuses a good mesh and never
  accepts a bad one.
- **The compiler, the assembler, AnTT and the processor.** Rattle is a research preview with known miscompilations, and
  this binary was built by a third party. `docs/RATTLE-SUPPORT.md` has the details.

## Effort

| Part | Code | Specs | Proofs | Runs of the prover | Time |
|---|---|---|---|---|---|
| `orient`, `turn`, `in_sphere`, ties | 250 lines | 85 | 14, all automatic | few | minutes |
| The filter and what the signs mean | 99 | 47 | 897 | about 27 | about 15 min |
| `tet_rules` | 181 | 110 | 514 | about 19 | about 10 min |
| `brick_rules`, faces | 235 | 150 | 558 | about 12 | about 20 min |
| `brick_rules`, inside of elements | 185 | 135 | 307 | not counted | not measured |

Planted bugs show that the contracts have teeth: 2 in the exact tests, 9 in the filter and its lemmas, 14 in `tet_rules` and 19 in `brick_rules`
were all refused by the build. In about five of the 14 in `tet_rules` and two of the first 6 in `brick_rules`, the build stopped at a goal whose name had changed, not at a
false one, which shows less.
