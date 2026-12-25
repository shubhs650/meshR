# Status

**Phase 5, mixed models and assemblies: gate passed on 2026-12-25.** Next is phase 6: scale and assurance. Phases 0 to 4 passed on 2026-12-23 and 24, and
[docs/GATES.md](docs/GATES.md) has what was measured then.

## Gate of phase 5

The gate asks for a complete vessel on supports with at least three families of elements, which passes the checker and solves without disconnected parts.

`python3 tests/outside/whole_files.py --held-out` meshes whole vessels from STEP files in both orders and solves them in CalculiX 2.21. For `w01`, `w02` and `w04` to `w06` the job says only
`auto`, and the planner chooses for each body. Each vessel first carries its weight on its lowest nodes, and then a pressure inside.

| Vessel | Bodies | Elements, second and first order | Weight held | Wall under pressure, around and along |
|---|---|---|---|---|
| `w01_on_legs` | 6 shells, 4 beams, 1 of hexahedra and wedges, 2 of tetrahedra | 68,462 and 45,577 | 100.08% of 10,982 N | 0.86% too little on average, 2.51% at worst; 0.11% too much |
| `w02_on_saddles` | 22 plates as one shell | 1,494 and 1,486 | 100.76% of 10,156 N | no pressure in this test |
| `w03_with_zone`, links | shells and a zone of tetrahedra | 65,503 and 65,634 | 100.00% of 2,718 N | 0.21% too little, 2.12% at worst; the vessel grows by 100.21% of theory |
| the same, ties | hexahedra and tetrahedra | 67,170 | 100.00% | grows by 99.97% |
| the same, pyramids | hexahedra, pyramids and tetrahedra, first order | 70,285 | 99.99% | grows by 99.93% |
| `w04_on_lugs` | 2 shells, 4 beams, 6 of tetrahedra | 135,628 and 78,622 | 100.06% of 4,787 N | 0.66% too little, 1.28% at worst; 0.12% too much |
| `w05_exchanger` | 3 shells, 19 beams, 1 of hexahedra and wedges, 2 of tetrahedra | 137,066 and 103,236 | 100.34% of 4,655 N, by a mesh of 92,783 | no pressure in this test |
| `w06_leaning_legs` | 3 shells, 8 beams | 1,050 and 1,053 | 100.56% of 1,523 N | 0.16% too little, 0.19% at worst; 0.15% too much |

14 runs, 0 failed. Under pressure, which is in balance, the supports are pulled by up to 0.26% of what presses on a head. No vessel moves by more than 0.06 mm under its weight, so nothing is loose.

The vessel on legs, `w01_on_legs`, has 13 solids: 6 become shells (`quad8`, `tri6`), 4 legs become beams (`line3`), the base ring is swept into hexahedra and wedges, and the flange and its cover get
tetrahedra. All of it is one connected part.

**Three vessels were held back** until the engine was done: `w04_on_lugs`, `w05_exchanger` and `w06_leaning_legs`. **One of them passed at the first try**, `w04_on_lugs`.
- `w06_leaning_legs` was refused with `not-supported`. Small pieces of its heads touch the ellipse that they turn from nowhere, and the reader couldn't tell which side is outside. The file's own drawing of
  their edges says it. Then its legs ended beside the head that they stand on, since a pipe's end on a curved face has nothing in its middle.
- `w05_exchanger` wasn't meshed within two minutes. A tube that stands around a hole didn't count as standing on the tube sheet, so the planner gave up 19 beams one after the other and filled them with
  2.3 million tetrahedra. The checker was slow as well.

All of it is mended (decisions 77 to 81), with tests that notice planted bugs. Both vessels pass now, in both orders. They have been seen, so phase 6 needs new ones.

| Beside the gate | Command | Result |
|---|---|---|
| Solids from STEP files | `mesh_files.py --held-out` | 420 runs on 210 files, 0 failed |
| Hexahedra | `mesh_files.py --hex --held-out` | 72 runs, 2 failed: `v32_support_bracket` in both orders, as in phase 4. 33 parts meshed, 2 refused rightly |
| Shells and frames | `thin_files.py --held-out` | 112 runs, 0 failed |
| the same in CalculiX | `solve_files.py --held-out` | 9 solved, 0 failed |
| Every step of preparation | `try_files.py` | 201 files, 0 failed |
| Two bodies of different elements in CalculiX, pulled, bent and twisted | `solve_joined.py` | 49 meshes, all within 5% of the same body in one piece |

**Planted bugs**: in every crate that is new or that changed. A test notices each of them, but for a few that changed no result. Where such a line did nothing, it is out.

`tools/rt gate 72` ends with `gate passed`: the proofs of all crates, all 44 test programs, 400,000 random signs against big integers with 0 wrong, and every solver file in CalculiX and VTK.

## The synthetic corpus

`python3 tests/corpus/run.py` meshes 457 STEP files of our own by 1,300 jobs, and most files again turned, moved and shuffled. Each result is judged by
what is known of the shape, from the Abaqus file and without the engine or meshcheck.

| Run | Result |
|---|---|
| `run.py` | 3,633 results on 457 files, all right: 3,289 meshes and 344 refusals. An hour on two processes |
| `run.py --auto --as drawn`: every choice left to the planner | 1,254 results on 316 files, all right: 1,220 meshes and 34 refusals. An hour, since the largest meshes have to come one at a time |
| `run.py --hex --as drawn`: as hexahedra | 441 results: 369 meshes and 6 refusals that are right, and 66 refusals of 22 solids that the engine can't cut yet. None wrong |

It found 14 bugs in phases 2 to 4, and all are fixed. `tests/corpus/open.json` is empty. New in this phase are 19 files of bodies that touch, by a face, a part of one, an edge or nearly.

`python3 tests/corpus/planted.py`: 61 planted faults, 0 missed.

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
| Checker | tetrahedra, hexahedra, wedges, pyramids, shells, 2D elements and beams, alone and in one file, ties, links, springs and masses, joints, bodies that share faces, CAD edges and vertices, and whether an Abaqus file holds the same mesh |
| Hexahedra and wedges of both orders: swept, mapped and revolved bodies, layers through walls, one count of segments over the whole model | done, for bodies that are or can be cut into stacks of layers |
| Cuts by planes, cylinders and existing faces, and automatic cuts for shells, heads, nozzles, pads, skirts and flanges | done, with the ranges in [recipes.md](docs/algorithms/recipes.md) |
| Quadrilaterals: mapped, mostly quadrilaterals, or those alone | done |
| Mid-surfaces of thin solids with thickness, offset and joints | done, with the limits below |
| Centrelines and sections of straight members, joined to frames | done, with the limits below |
| Sections, materials, shell sides and beam axes, from a step or the job file | done |
| 2D elements: plane stress, plane strain, axisymmetric | on flat sheets, by job file |
| Bodies that touch: found, imprinted and shared, tied, or united to one solid ([touching.md](docs/algorithms/touching.md)) | done |
| Ends of shells and beams on solids or on shells, as rigid links ([links.md](docs/algorithms/links.md)) | done. Sheets that lie flat on a body and beams along a wall are `not-supported` |
| Hexahedra beside tetrahedra: pyramids in first order, ties in both ([mixed.md](docs/algorithms/mixed.md)) | done |
| Rigid and distributing couplings, springs and point masses, from the job file | done |
| Choice of beam, shell, hexahedra or tetrahedra for each body, with the reason ([planner.md](docs/algorithms/planner.md)) | done, by the word `auto`. It is a rule of thumb about shape, not a judgement of the engineering |
| Files | native, Abaqus, CalculiX and VTK, for all of these |

32 crates of the engine and the checker are proved memory-safe, and 2 more functionally: `docs/PROOF-STATUS.md`.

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
- A body whose end carries the print of another body isn't swept, and gets tetrahedra.
- Skirts so thick that they reach the crown give folded `hex8` elements. The checker alone notices it, so the refusal comes late.
- C3D8 is stiff in bending. Use `hex20`, which is written as C3D20R.
- An expansion bellows takes 174 s with the planner, and 2.2 GB.
- A disc with a V groove and a hole off its centre is refused.

**Whole models**
- Two walls that go on into each other, like the courses of a shell, need `unite` before `idealise`. The planner does that by itself.
- A sheet that lies flat on a body, and a beam along a wall, can't be linked. A lug or a rib on the side of a vessel makes the vessel solid too, unless it is thin itself.
- Bodies that run into each other are noticed by the checker, not before. So the refusal comes late.
- A link holds the nodes of the solid under it stiffly, so stresses there aren't real. Beside a tie they are wrong by up to 54%. `docs/algorithms/writers.md` has the numbers.
- Where walls meet, their shells overlap by half a thickness. That makes `w02_on_saddles` 0.76% too heavy. The volume in the report is thickness times area on the side from which a shell is offset, 0.7% too much for `w01`.
- CalculiX prints wrong reactions at beams and shells. `docs/algorithms/writers.md` has the way around it.
- Nothing may follow `idealise` but `link`: remove holes before.

**All**
- The argument that the checker's rules exclude overlaps is on paper, for straight and for curved elements.
- The checker can't tell that a file was misread. It compares with the geometry that the reader made. The volumes above are the evidence for that.
- MAMBO's `S9` has a second-order element with an angle of 0.1 degrees, where two faces touch without an angle. It is valid, and the report
  names it.
- MAMBO's `M8`, with 31 free-form faces, takes 14 s alone, and Gmsh takes 5 s for as many elements. Most of it goes into nearest points of
  splines. The goal was twice Gmsh's time.
- Thin skins that others made can leave flat tetrahedra, down to 1.4 degrees in `mesh_tet_test`. Our own surface meshes don't: 15 degrees above.
- CalculiX runs out of 16 GB with the 273,000 nodes that the exchanger gets by itself, and its iterative solver doesn't converge with links. With `turn 45` there are 189,000, and it takes 5 minutes.
- A crossing of faces or a fold that is smaller than the grid with which `inspect` looks isn't found. The mesher then refuses with another reason.
- Everything runs on one thread.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## Next three actions

1. `docs/PLAN-6.md`: what can run on several threads with the same bytes out, limits for memory and time, and which rules of the checker to prove next.
2. Mesh faces and bodies in parallel, and compare the files with those from one thread, byte by byte.
3. The full schedule in `docs/BENCHMARKS.md`, and `docs/MAINTAINING.md`.
