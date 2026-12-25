# Status

**Phase 6, scale and assurance: everything in its gate has passed but 1,000 models of ABC**, whose server has been down for maintenance since 2026-12-25. [docs/GATES.md](docs/GATES.md) has what was measured at the gate
of each phase.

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

## Triangles from 3D printing

`python3 tests/outside/facet_files.py` fills closed surfaces of triangles from Thingi10K with C3D4 and keeps their shape. These triangles weren't made for elements, and a triangle may be divided, but nothing else.

| Models that are closed and don't cross themselves | Result |
|---|---|
| 3,339 of up to 30,000 triangles | 3,096 mesh, 92.7%. 243 are refused, each with a name and a place: 200 because a triangle or an element is flatter than the checker allows (`flat-triangle`, `flat-element`), 23 because four triangles meet at an edge (`not-closed`), 7 `skin-crosses`, 6 `boundary-not-recovered`, 6 `skin-too-coarse`, and 1 for a bug that is mended. 1.4 s is usual and 203 s the most, on one thread |
| 748 of 30,000 to 1.1 million triangles | 648 mesh, 86.6%. 100 are refused: 56 `flat-triangle`, 23 `flat-element`, 12 `not-closed`, 7 `skin-too-coarse` and 2 `boundary-not-recovered`. 11 minutes is the most, on one thread. The largest gets 11.6 million tetrahedra in 4 minutes |
| 1,022 of up to 2.5 million triangles, held back until the last gate and run once | 927 mesh, 90.7%. 95 are refused: 49 `flat-triangle`, 23 `flat-element`, 9 `not-closed`, 9 `skin-too-coarse`, 3 `boundary-not-recovered`, 1 `skin-crosses` and 1 `coincident-nodes`. The largest gets 30.9 million tetrahedra in 18 minutes |

Diazzi et al. (2023) fill all 4,408 of a similar set, so on such surfaces meshR is behind the best published method. No vessel, part or frame has shown one of these refusals.

## Damaged files

`python3 tests/outside/damage_files.py --seed 31` changed 4,000 STEP files, 1,500 jobs, 1,000 meshes and 500 more STEP files with their jobs at random: no crash, no run without an end, and a named reason for each refusal.
With `--seed 77`, 8,000 more on the code of the last gate: no crash and no wrong mesh. 4 of them took longer than the 60 s that the script allows, and end with a named reason after 135 to 225 s, so the script counts them as failed.
In each, one point of a spline was moved far away, and the spike that it makes asks for up to 300,000 nodes on one face. `meshr --time` stops such a run earlier.
About 17,000 before that found two faults, which are mended.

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
| Job file and `meshr inspect`, `prepare`, `plan`, `mesh`, `check`, `convert` | done |
| Several threads with the same bytes ([threads.md](docs/algorithms/threads.md)), and limits for time, memory and the number of elements | done |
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

34 crates of the engine and the checker are proved memory-safe, the command line among them, and 3 more functionally: `docs/PROOF-STATUS.md`.

## Numbers

**Against Gmsh 4.12.1** at the same size on one thread, by `tests/outside/compare_gmsh.py`. Gmsh's time is its own for meshing alone, and
ours has everything but writing. The goal was to be within twice its time.

| Shape, size | Gmsh | meshR | Smallest angle | Below 20 degrees |
|---|---|---|---|---|
| Hollow sphere, 0.1 | 8,476 in 0.37 s | 8,776 in 0.09 s | 8.5 and 16.5 | 1.24% and 0.02% |
| Nozzle, 0.1 | 20,320 in 0.88 s | 21,804 in 0.23 s | 6.2 and 16.0 | 0.52% and 0.04% |
| Flange, 0.1 | 20,663 in 0.46 s | 41,357 in 0.21 s | 12.2 and 30.0 | 1.59% and 0% |
| Thin cylinder, 0.01 | 1,314,743 in 163 s | 1,347,550 in 17 s | 1.1 and 15.0 | 0.02% and 0.17% |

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
- A disc with a V groove and a hole off its centre is refused. So are a lifting lug on a pad (`v42`) and a hand hole with straight sides (`v43`): a cut follows one surface, and the wall of such a pipe has four.

**Whole models**
- Two walls that go on into each other, like the courses of a shell, need `unite` before `idealise`. The planner does that by itself.
- A sheet that lies flat on a body, and a beam along a wall, can't be linked. A lug, a rib or a skirt on the side of a vessel makes the course that it touches solid too, unless one shell can stand for both. The other
  courses and the heads stay shells.
- CalculiX needs 10 GB for `w09_on_table`, with 228,000 elements. The mesh of the column `w07` has 918,000 nodes, which is too many for it here, so its test solves a coarser one.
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
- One large body is filled and optimised on one thread. Its faces, its sizes and its check are shared out.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## Next three actions

1. 1,000 parts of ABC by a fixed list, a fifth of them held back, once `archive.nyu.edu` is up again.
2. Cuts along the wall of a pipe that isn't round, for hand holes, and cuts for lugs and brackets, which are the vessel parts that can't be hexahedra yet.
3. Nearest points of splines, which make MAMBO's `M8` the one timed model that misses twice Gmsh's time.
