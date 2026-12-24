# Status

**Phase 4, hexahedra: gate passed on 2026-12-24.** Next is phase 5: mixed models and assemblies. Phases 0 to 3 passed on 2026-12-23 and 24, and
[docs/GATES.md](docs/GATES.md) has what was measured then.

## Gate of phase 4

The gate asks that every recipe works across its stated range, that anything outside is refused, and that second-order hexahedra pass the check of the
whole element. "Refused" is read as: outside of a range a part gives a mesh that passes the checker, or a refusal with a place, and never a wrong mesh.

| What | Command | Result |
|---|---|---|
| Recipes: shell, head, nozzle on a shell and on a head, weld neck and flat flange, skirt | `tools/rt test recipes_test` | 42 parts drawn from the ranges, 84 of 84 meshes valid in both orders, scaled Jacobians from 0.37 |
| the same with other numbers | `build/recipes_test NAME 12 SEED` | 156 parts, 312 of 312 valid, from 0.33 |
| Parts outside of the ranges | both of them | about 110 parts: a valid mesh or a refusal each. In a few very thick skirts and one head it is the checker that refuses |
| 36 vessel parts from STEP files | `mesh_files.py --hex --held-out` | 33 meshed in both orders, up to 46,728 elements, 3 s usually and 25 s at most; **3 refused** |
| 147 solids of the corpus, as `hex8`, `hex20` and `hex20 wedge15` | `run.py --hex --as drawn` | 123 meshed in all three ways, 24 refused, none wrong |
| Beside the hexahedra | `mesh_files.py --held-out` | 420 runs on 210 files, 0 failed |
| | `thin_files.py --held-out` | 112 runs, 0 failed |
| | `try_files.py` | 201 files, 0 failed |

**Five vessel parts were held back** until the engine was done: `v23`, `v26`, `v29`, `v32` and `v35`. Four of them meshed at the first try. `v32_support_bracket`, a
plate with two ribs on a shell, is refused, and `mesh_files.py --hex` counts it as failed, so it ends with "2 failed". No recipe covers it, but a person could cut it into blocks. One
more way to choose cuts was tried and didn't help, so it isn't in the code. All five have been seen now.

**Refused**, each with a place and a hint what would work:

- `v09_nozzle_tangential`: the wall between nozzle and shell gets as sharp as a knife. `v20_saddle`: webs, ribs and wear plate meet at angles for which no cuts are found.
- In the corpus: balls, capsules, an egg, a bottle, boxes with all edges round, an equal wye, rods with cross holes, nozzles at 0.9 of the pipe or beside its axis, bellows, a cone, a pyramid, a tetrahedron and an
  octahedron, a sponge, a maze, and a roof in one face.

**From the STEP file to CalculiX**, by `python3 tests/outside/solve_files.py`: a closed vessel cut and filled with `hex20` under pressure has wall forces within
0.24% of theory on average and 1.3% at the worst element. A shell that tapers has them within 0.01% and 1.1%.

**Planted bugs**: 41 in the code for hexahedra. Four showed code that changed no result, which is out, and a test notices each of the others.

`tools/rt gate 41`: proofs of all crates, 39 test programs, and 400,000 sign cases with 0 wrong passed. Its last part, `tools/rt outside`, stopped at a case from
phase 3 that expected `elements hex8` to be `not-supported`. That case now asks for `pyramid5`, a new one meshes and checks `hex8` and `hex20`, and `tools/rt outside` passes.

## The synthetic corpus

`python3 tests/corpus/run.py` meshes 438 STEP files of our own by 1,176 jobs, and most files again turned, moved and shuffled. Each result is judged by
what is known of the shape, from the Abaqus file and without the engine or meshcheck. All 3,261 results are right, 3,034 meshes and 227 refusals, with no
crash and no run above 300 s. It takes 26 min on four processors.

It found 14 bugs since it was made, and all are fixed, so `tests/corpus/open.json` is empty. The last five:

| What was wrong | What happens now |
|---|---|
| Walls all around a ring weren't built as shells | they are |
| Middle nodes at the inner knuckle of a flat head stayed 2.2 mm off the surface, because triangles went from one rim to the other | a face with such triangles is meshed again without them |
| `elements quad8` for a solid gave tetrahedra without a word | `bad-request`, with the shapes that would do. The same goes for sheets and wires |
| An axisymmetric face behind the axis ended with exit code 3, which stands for a bug here | `behind-axis` with exit code 1, and `off-plane` and `wrong-section` likewise |
| A solid that hangs together at one point, or along an edge that both parts share, was meshed | `not-supported` with the place |

Bends whose round faces are narrower than the wall is thick are `not-supported` before `remove-fillets`.

`python3 tests/corpus/planted.py`: 42 planted faults, 0 missed.

`tools/rt gate 61`, with these fixes: passed whole, from the proofs to `tools/rt outside`.

## What works

| Part | State |
|---|---|
| Exact signs, storage, named errors | done |
| STEP files of AP203, AP214 and AP242 into bodies: planes, cylinders, cones, spheres, tori, B-splines, swept and turned surfaces, assemblies | done |
| Simple shapes of our own, nozzles straight and hillside, flanges | done |
| Diagnosis: units, open shells, gaps, short edges, slivers, duplicates, folds, faces that cross | done |
| Repair: sewing, short edges, slivers | done. Duplicate faces are found and not repaired |
| Simplification: holes, bosses, engraved marks, fillets, chamfers | done |
| Virtual topology | merging by job file; cutting faces and edges only from code |
| Groups that survive every step and reach the solver | done |
| Job file and `meshr inspect`, `prepare`, `plan`, `mesh`, `check` | done. `convert` is `not-supported` |
| Sizes from curvature, walls, gaps and wishes for single entities, with growth, and an estimate of the elements | done; 0.40 to 1.64 of the real count, over 48 meshes |
| Graded edges, triangles on trimmed faces, tetrahedra, optimisation | done |
| C3D10 with middle nodes on the true surface | done. In 37 of 210 files some stay beside it, and the report says how many and how far |
| Checker | tetrahedra, hexahedra, wedges, shells, 2D elements and beams of both orders, joints, bodies that share faces, CAD edges and vertices, and whether an Abaqus file holds the same mesh |
| Hexahedra and wedges of both orders: swept, mapped and revolved bodies, layers through walls, one count of segments over the whole model | done, for bodies that are or can be cut into stacks of layers |
| Cuts by planes, cylinders and existing faces, and automatic cuts for shells, heads, nozzles, pads, skirts and flanges | done, with the ranges in [recipes.md](docs/algorithms/recipes.md) |
| Quadrilaterals: mapped, mostly quadrilaterals, or those alone | done |
| Mid-surfaces of thin solids with thickness, offset and joints | done, with the limits below |
| Centrelines and sections of straight members, joined to frames | done, with the limits below |
| Sections, materials, shell sides and beam axes, from a step or the job file | done |
| 2D elements: plane stress, plane strain, axisymmetric | on flat sheets, by job file |
| Files | native, Abaqus, CalculiX and VTK, for tetrahedra, hexahedra, wedges, shells, 2D elements and beams |
| Assemblies, tie pairs, couplings, pyramids, mixed models, choice of method per body | none yet |

29 crates of the engine and the checker are proved memory-safe, and 2 more functionally: `docs/PROOF-STATUS.md`.

## Numbers

**Against Gmsh 4.12.1** at the same size on one thread, by `tests/outside/compare_gmsh.py`. Gmsh's time is its own for meshing alone, and
ours has everything but writing. The goal was to be within twice its time.

| Shape, size | Gmsh | meshR | Smallest angle | Below 20 degrees |
|---|---|---|---|---|
| Hollow sphere, 0.1 | 8,476 in 0.32 s | 8,678 in 0.09 s | 8.5 and 15.4 | 1.24% and 0.05% |
| Nozzle, 0.1 | 20,320 in 0.91 s | 21,804 in 0.26 s | 6.2 and 16.0 | 0.52% and 0.04% |
| Flange, 0.1 | 20,663 in 0.46 s | 41,357 in 0.20 s | 12.2 and 30.0 | 1.59% and 0% |
| Thin cylinder, 0.01 | 1,314,743 in 175 s | 1,347,550 in 22 s | 1.1 and 15.0 | 0.02% and 0.17% |

This is four shapes with Gmsh's default methods, and no more than that.

**In CalculiX 2.21**: a constant stress is met to 2e-12 with straight elements, and the error for a cylinder and a sphere under pressure falls as
theory says. Second-order elements, one through a wall of a tenth of the radius, are 0.2% to 0.4% off. First-order ones are 8% to 11% off, so
don't use them for vessel walls. `docs/algorithms/writers.md` has the table.

**Checker**: 4.2 s for 1.35 million C3D4 and 14.8 s for as many C3D10, with the comparison of the Abaqus file.

## Known gaps

**Shells**
- Walls that taper by more than 10 %, walls whose end consists of several faces, and thick parts such as weld neck hubs are refused.
- A wall that varies gets its mean thickness: 9.69 for a head of 10 between two ellipses.
- S3 is far too stiff in bending in CalculiX, and S4 is poor where it is distorted. Use `quad8`.
- Whether a shell is a good model of a thick nozzle or a pad is for the engineer to say. Nothing here judges it.

**Beams**
- Tees, bent and tapered members, haunches and end plates are refused. So are members beside two columns whose lines don't agree (`no-joint`).
- All joints are stiff.
- CalculiX has no I sections, so a frame with them can only be written for Abaqus.

**Hexahedra**
- Not every solid can be cut. Balls, capsules, equal wyes, nozzles that touch the shell at a tangent, saddles, brackets with ribs and most free-form parts are refused. The hint
  names tetrahedra, and nothing changes over by itself.
- A model is all hexahedra and wedges, or all tetrahedra. Both in one model is `not-supported` before phase 5.
- Skirts so thick that they reach the crown give folded `hex8` elements. The checker alone notices it, so the refusal comes late.
- C3D8 is stiff in bending. Use `hex20`, which is written as C3D20R.
- An expansion bellows takes 54 s before it is refused.

**Shells and beams**
- A vessel and its frame are two parts in one file. Nothing ties them before phase 5. The report says how many parts there are.
- Nothing may follow `idealise`: remove holes before.

**All**
- The argument that the checker's rules exclude overlaps is on paper, for straight and for curved elements.
- The checker can't tell that a file was misread. It compares with the geometry that the reader made. The volumes above are the evidence for that.
- MAMBO's `S9` has a second-order element with an angle of 0.1 degrees, where two faces touch without an angle. It is valid, and the report
  names it.
- MAMBO's `M8`, with 31 free-form faces, takes 14 s alone, and Gmsh takes 5 s for as many elements. Most of it goes into nearest points of
  splines. The goal was twice Gmsh's time.
- Thin skins that others made can leave flat tetrahedra, down to 1.4 degrees in `mesh_tet_test`. Our own surface meshes don't: 15 degrees above.
- A crossing of faces or a fold that is smaller than the grid with which `inspect` looks isn't found. The mesher then refuses with another reason.
- Everything runs on one thread.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## Next three actions

1. `docs/PLAN-5.md`: how bodies share faces or are tied, what the planner chooses from, and new parts to hold back. The five held back in this phase have been seen.
2. Touching solids: find faces that touch, then imprint and share them, or keep the bodies apart and write tie pairs. Two solids that touch are refused today.
3. Pyramids between hexahedra and tetrahedra in first order, and ties in second.
