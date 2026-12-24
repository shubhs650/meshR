# Gates of earlier phases

What was measured when each phase ended, as it was then. `STATUS.md` has the state of today.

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

## Gate of phase 3

The gate asks for a vessel with heads, nozzles and skirt as shells, and a steel frame as beams, each connected throughout, with the right
thickness and sections. `python3 tests/outside/thin_files.py --held-out` makes both from STEP files, of quadrilaterals and of triangles, in both
orders. 112 runs, 0 failed, in 16 s.

A run passes if the checker accepts the file, vessel and frame are one connected part each, and exactly the walls and profiles that went into the
STEP file come out, with members as long as they should be.

| File | What it is | Elements | Time |
|---|---|---|---|
| `t01_column` | heads, 2 nozzles, skirt and base ring; walls 5, 6, 8, 10, 20 | 2,014 | 2.0 s |
| `t02_drum` | lying, on saddles, heads thinner than the shell; walls 5 to 22 | 2,149 | 2.4 s |
| `t03_stepped_column` | two diameters; walls 4, 7, 9, 10 | 1,723 | 0.9 s |
| `f01_portal` | 3 I members | 75 | 0.0 s |
| `f02_support` | 10 members, I and pipe | 252 | 0.1 s |
| `f03_truss` | 10 box members | 132 | 0.2 s |
| `f04_platform` | 10 members: I, channels and angles | 288 | 0.1 s |
| `f05_rack` | 22 members, I and pipe | 340 | 0.2 s |
| `f06_pipe_frame` | 12 pipes | 192 | 0.7 s |
| `g01_vessel_on_frame` | the column on a frame of 10 members, I and pipe | 1,848 | 2.3 s |
| 19 of the 20 vessel parts | nozzles of all kinds, pads, heads, cones, saddle | 172 to 4,424 | 0.9 s at most |
| `bowl_01` of step-conformance | an open sheet, with a thickness from the job | 5,594 | 0.8 s |

- The table is for mostly quadrilaterals of second order (`quad8 line3`), with a size of 1/40 of the diagonal, and four runs at once on four processors.
- `v14_flange_weld_neck` is refused as `tapered`, rightly: its hub narrows from 25 to 8.
- **Four files were held back** until the engine was done: `t02`, `t03`, `f05` and `f06`. Three passed at the first try. `t02_drum` was refused
  wrongly as `no-joint`, since its heads are thinner than its shell and the engine used the mean thickness of a wall that varies. That is mended and has a
  test, but `t02` no longer counts as unseen. `v08`, `v12`, `v16` and `v17` passed as shells at the first try too, but had been seen as solids.

**From the STEP file to CalculiX**, by `python3 tests/outside/solve_files.py --held-out`. 7 solved, 0 failed.

| Part | Compared with | Mean difference | Worst place |
|---|---|---|---|
| Closed vessel under pressure: cylinder | membrane forces | 0.08% | 0.21% |
| the same: heads | membrane forces of an ellipsoid | 0.21% | 0.68% |
| Column with skirt and nozzles: cylinder | the same | 0.23% | 0.68% |
| the same: lower head, away from the skirt | the same | 0.51% | 1.14% |
| Five frames under load | our own stiffness method, with CalculiX's user element U1 | | 0.09% to 0.76% of the largest displacement |

The allowance is 1% on average, 3% at the worst place and 1% for frames.

**Published benchmarks** of MacNeal and Harder 1985, by `tests/outside/solve_thin.py`: the Scordelis-Lo roof within 0.6%, the half sphere within 0.3% with S8R,
patch tests to 2.5e-7. `docs/algorithms/writers.md` has the table.

**Solids still mesh as before**: `mesh_files.py --held-out` meshes the 194 files of phase 2 with 388 runs. In the whole run three failed, and none after that:
`bowl_01` is refused with a better reason now, `no-section`, since shells exist and the job gave no thickness. And `nist_stc_07_asme1_ap242-e3.stp`
(4 million elements) ran out of its two minutes in second order while other tests ran beside it. Alone it takes 86 s. `try_files.py`: 190 files, 0 failed.

`tools/rt gate 31` passes in 3 min 3 s: proofs of all crates, 33 test programs, 400,000 sign cases with 0 wrong, and CalculiX and VTK on our files.

**Planted bugs**: about 105 in the code of this phase, and a test noticed each of them but one.

## Gate of phase 2

`python3 tests/outside/mesh_files.py --held-out` gives each STEP file a job for `meshr mesh`, with a size of 1/20 of the model's diagonal, not
below 1/400 of it, and sides that turn by up to 30 degrees. 388 runs, 0 failed.

| Set | Files | Meshed in both orders | Refused rightly | Elements, C3D4 | Time, C3D4 | Time, C3D10 | With middle nodes off the surface |
|---|---|---|---|---|---|---|---|
| NIST | 33 | 32 | 1 | 43,000 to 4.0 million | 8.5 s, 44 s at most | 16 s, 101 s at most | 15 |
| step-conformance | 27 | 25 | 2 | 1,100 to 1.8 million | 0.2 s, 31 s | 0.4 s, 55 s | 1 |
| MAMBO | 114 | 114 | 0 | 1,300 to 219,000 | 0.1 s, 12 s | 0.2 s, 16 s | 21 |
| Pressure-vessel parts | 20 | 20 | 0 | 56,000 to 419,000 | 2.9 s, 13 s | 4.7 s, 18 s | 0 |

- "Meshed" means that `meshcheck` accepted the written file, and that the volume of the import is right: against step-conformance's own values
  to a part in 10^9, against formulas for the vessels to one in 10^6, and else against Gmsh's CAD kernel to one in 10^4. Nobody else could
  read `nist_stc_07_asme1_ap242-e3.stp`, so its volume is unconfirmed.
- Times are the median and the most, with four runs at once on four processors.
- Four of the vessel parts were held back until the gate: `v08`, `v12`, `v16` and `v17`. All four meshed at the first try.

**Every refusal**, the same in both orders:

| File | Reason | Is it right? |
|---|---|---|
| `bowl_01.step` | `not-supported`: only solids can be meshed with tetrahedra | Yes. It holds a surface and no solid. Phase 3 has shells |
| `nist_ftc_08_asme1_ap242-e1-tg.stp` | `no-bodies`: triangles in place of surfaces | Yes. It holds no CAD surfaces |
| `freeform_panel.step` | `creased-surface`, with the place | Yes. Its surface folds back over itself at one point |

**Middle nodes off the surface.** In 37 files some second-order elements can't follow the surface without folding, mostly where two faces
touch without an angle. There the middle node stays beside the surface, and the report says how many and how far. It is no refusal, but a
user should look at it.

**Repair and simplification** on 190 files, by `python3 tests/outside/try_files.py`: no crash, no wrong volume, no model that doesn't fit
together. What a step couldn't do, it left alone and named.

| Step | Files that it changed | Entities it left alone |
|---|---|---|
| holes up to a limit | 88 | 0 |
| bosses | 42 | 0 |
| fillets | 48 | 268 |
| chamfers | 21 | 49 |
| faces on one surface | 87 | 2 |
| edges that go on smoothly | 30 | 0 |
| short edges | 29 | 91 |
| slivers | 27 | 702 |
| sewing | 1 | 0 |

`tools/rt gate 23` passes in 2 min 24 s: proofs of all 27 crates, 28 test programs, 400,000 sign cases with 0 wrong, and CalculiX and VTK on our
files. CalculiX loads a part made by a job file through its named groups, and finds 3000 N for 10 MPa on 300 mm².

## Gate of phase 1

Analytic shapes from their geometry to a file that the checker accepted, by `build/mesh_shape NAME SIZE 30 ORDER OUTPUT` and
`build/meshcheck OUTPUT.mesh OUTPUT.inp`. Times are for one thread of the cloud container.

| Shape | Elements | C3D4 | C3D10 | Smallest dihedral angle | Curved elements at least |
|---|---|---|---|---|---|
| Hollow sphere, radii 0.9 and 1, size 0.1 | 8,678 | 0.09 s | 0.11 s | 15.4 | 0.93 |
| Nozzle on a cylinder, wall 0.1, size 0.1 | 21,804 | 0.24 s | 0.32 s | 15.2 | 0.84 |
| Flange with 8 bolt holes, size 0.1 | 41,484 | 0.20 s | 0.30 s | 29.7 | 0.50 |
| Thin cylinder, radius 1, wall 0.01, length 3 | 1,347,406 | 27 s | 32 s | 15.0 | 0.99 |

The last column is the least determinant in any element over its mean one: 1 is a straight element, and above 0 it is valid all over.

## Gate of phase 0

Sign tests proved with no axioms, 1,200,000 fuzz cases with 0 wrong, 72 good meshes accepted and 54 kinds of broken ones refused, each for
the expected reason. It is 83 kinds now.
