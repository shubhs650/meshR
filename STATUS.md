# Status

**Phase 3, shells and beams: gate passed on 2026-12-24.** Next is phase 4: hex. Phase 2 passed on 2026-12-24, and phases 0 and 1 on 2026-12-23.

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

## The synthetic corpus

`python3 tests/corpus/run.py` meshes 437 STEP files of our own by 1,175 jobs, and most files again turned, moved and shuffled. Each result is judged by
what is known of the shape, from the Abaqus file and without the engine or meshcheck. Of 3,260 results, 3,193 are right (97.9%) and 67 aren't, with no
crash and no run above 300 s. It takes 25 min on four processors.

The failures come from 11 causes. `tests/corpus/open.json` has them with their jobs, and what is known of each:

| Bug | What happens |
|---|---|
| `narrow-gap` | slits and strips far narrower than long take many times the elements they need, or are refused as too large. With `across 0` they mesh |
| `estimate-too-high` | two holes 0.01 apart are refused for 10 million elements, and take 213,036 |
| `leaning-tube` | the skin of a round spline surface that leans sideways has folds, and is refused |
| `ring-nearly-closed` | a ring whose hole is 0.5% of its tube is refused |
| `ring-as-shell` | walls all around a ring aren't built as shells, and are refused as that |
| `fold-in-face` | a fold within a face is refused with a reason that doesn't say so |
| `middle-nodes-off` | middle nodes at the inner knuckle of a flat head stay 2.2 mm off the surface, as the log says |
| `flat-elements` | a needle-shaped cone gets elements without any height, which the checker accepts |
| `tets-for-quads` | `elements quad8` for a solid gives tetrahedra without a word |
| `job-fault-as-bug` | an axisymmetric face behind the axis ends with exit code 3, which stands for a bug here |
| `held-by-a-point` | a solid that hangs together at one point is meshed, and one along an edge is refused |

Three more are mended: how wide a hole is depended on how the part lies, the wide part of a counterbore stayed, and plates bent by less than 10 degrees
were refused as shells. Bends whose round faces are narrower than the wall is thick are `not-supported` before `remove-fillets`.

`python3 tests/corpus/planted.py`: 42 planted faults, 0 missed.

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
| C3D10 with middle nodes on the true surface | done, but for the places above |
| Checker | tetrahedra, shells, 2D elements and beams of both orders, joints, bodies that share faces, CAD edges and vertices, and whether an Abaqus file holds the same mesh |
| Quadrilaterals: mapped, mostly quadrilaterals, or those alone | done |
| Mid-surfaces of thin solids with thickness, offset and joints | done, with the limits below |
| Centrelines and sections of straight members, joined to frames | done, with the limits below |
| Sections, materials, shell sides and beam axes, from a step or the job file | done |
| 2D elements: plane stress, plane strain, axisymmetric | on flat sheets, by job file |
| Files | native, Abaqus, CalculiX and VTK, for tetrahedra, shells, 2D elements and beams |
| Assemblies, tie pairs, couplings, hex, mixed models, choice of method | none yet |

27 crates of the engine and the checker are proved memory-safe, and 2 more functionally: `docs/PROOF-STATUS.md`.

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

**Both**
- A vessel and its frame are two parts in one file. Nothing ties them before phase 5. The report says how many parts there are.
- Nothing may follow `idealise`: remove holes before.

**All**
- The argument that the checker's rules exclude overlaps is on paper, for straight and for curved elements.
- The checker can't tell that a file was misread. It compares with the geometry that the reader made. The volumes above are the evidence for that.
- MAMBO's `S9` has a second-order element with an angle of 0.6 degrees, where two faces touch without an angle. It is valid, and the report
  names it.
- MAMBO's `M8`, with 31 free-form faces, takes 14 s alone, and Gmsh takes 5 s for as many elements. Most of it goes into nearest points of
  splines. The goal was twice Gmsh's time.
- Thin skins that others made can leave flat tetrahedra, down to 1.4 degrees in `mesh_tet_test`. Our own surface meshes don't: 15 degrees above.
- A crossing of faces or a fold that is smaller than the grid with which `inspect` looks isn't found. The mesher then refuses with another reason.
- Everything runs on one thread.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## Next three actions

1. `docs/PLAN-4.md`, with recipes, their parameter ranges, and cases for hex meshes in `docs/BENCHMARKS.md`. New parts to hold back.
2. Hex and wedge in the checker: matching quadrilateral faces, and a positive Jacobian in the whole element by a bound.
3. Mapped and swept hex meshes, first for plain shells and flanges.
