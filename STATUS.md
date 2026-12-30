# Status

**All phases are done, 0 to 6.** The last set of the gate of phase 6, 1,000 models of ABC, has run: each ends with a mesh or a named reason, but 6 of the 800 that may be looked at take longer than five minutes, and 16 if every choice is left to the planner. [docs/GATES.md](docs/GATES.md)
has what was measured at the gate of each phase.

## CAD files that nobody chose

`python3 tests/outside/abc_files.py` meshes 1,000 STEP files that were drawn by chance from the first 30,000 of the [ABC dataset](docs/BENCHMARKS.md): what people drew in a free CAD program, faults and all. The 200 that were
held back ran once, and those that failed again with lines for overlaps. Gmsh's CAD kernel says what their volumes are, and neither judge of the meshes shares anything with meshR.

| | The 800 to learn from, at first | The same 800, mended | With a line for overlaps | The 200 held back, without it | The same 200 with it |
|---|---|---|---|---|---|
| Tetrahedra, C3D4 | 597, 75% | 636, 80% | 762, 95% | 167, 84% | 196, 98% |
| Tetrahedra, C3D10 | not run at first | 631, 79% | 757, 95% | 167, 84% | 194, 97% |
| Hexahedra alone, C3D8, cut without help | not run at first | 413 or more, 52% | not run | 88, 44% | not run |
| Every choice left to the planner, second order | not run at first | 639, 80%, of which 144 have hexahedra | 747, 93%, of which 212 or more have hexahedra | 166, 83%, of which 32 have hexahedra | not run |

- For the column with overlaps, the 185 models that had failed for any reason ran again, and 147 mesh: 42 with `overlap cut`, 22 with `overlap keep`, 52 with `overlap keep touching` and 31 without such a line. The other 615 ran with the code before
  that. 38 are refused: 9 `segments-too-long`, 8 `loops-cross`, 4 `too-many-elements`, 4 `no-section`, 4 `edge-off-curve`, 3 `skin-crosses` and 6 others. Gmsh's CAD kernel finds no volume in 12 of these.
  In second order 142 of the 185 mesh, 42 are refused, and `00006038` takes more than 300 s. `00003495`, `00025680` and `00029851` mesh in 210 to 240 s if nothing else runs beside them.
- With every choice left to the planner, 15 of the 800 take more than 300 s on one thread, two of them (`00005935` and `00012328`) were refused as `solid-pierced` or `inside-solid` before. As C3D10 alone 8 of the other 14, counting `00016712`, mesh in 80 to 270 s, 5 are refused
  and `00006038` takes too long as well. The planner tries hexahedra first, and that time is lost where it takes tetrahedra in the end. They ran again after PR 21, and `00016712` meshes in 257 s now. Samples of the program show no single slow step: sizes, surfaces, hexahedra and the last check each take their part.
- After the planner's last change, which cuts solids before others become shells and beams, the 102 models with several bodies that it had meshed at first ran again, and the 10 that were refused as `solid-pierced` or `inside-solid`. All 102 mesh, and 49
  of them have hexahedra, where 29 had. Of the 10, 7 mesh. `00009814` takes 296 s, close to the limit.
- With cores and a planner that measures its hexahedra, 96 of these 102 ran again: all mesh, and 53 of them have hexahedra (51 before, 29 at first). `00018534`, which was refused as `wrong-area` since outlines are carried into sides, meshes again in tetrahedra.
  `00029744` and `00016824` take 229 and 249 s, since the planner looks for cuts of many solids before it takes tetrahedra. Beside other work they run out of their 300 s. `00013839` keeps its tetrahedra: all of it can be swept, but that would take 300,000 elements.
- Since sides may have steps, 77 of the 800 ran again with the planner in second order: 76 mesh, 28 of them with hexahedra, and `00022226` is refused as `skin-crosses` as before. The 20 with several bodies among them give no other shapes and take as long as they did.
- Of the 200 held back, the 40 that had failed or had another volume than Gmsh ran again in the same way. Four are refused in both orders: `00007962` as `segments-too-long`, `00010617` as `skin-crosses`, `00028650` as `step-content` and
  `00029362` as `edge-off-curve`. In second order `00005698` and `00016016` take more than 300 s. Gmsh meshes 188 of the 200.
- Most refusals are of faulty files. Of the 33 of 200 at first, 16 have bodies that run into each other, 8 have outlines that nearly touch, and 4 have parts that come too close to each other without touching.
- No crash and no wrong mesh came of the 200. Four take longer than the two minutes that hexahedra get here.
- In 35 of the 1,000 meshR and Gmsh find volumes that differ by more than a thousandth. Triangles that Gmsh itself puts on the faces agree with meshR in 27 of them. Of `00019187` Gmsh makes two solids, and it leaves out bodies or faces of
  `00006038`, `00007713`, `00013558`, `00017377` and `00017485`. In the last two meshR is right as well. Of `00016712` one threaded face differs: the edges of that face
  alone give an area of 8,815.56 mm², meshR has 8,815.55 and Gmsh 8,166.69. Of `00008768` 24 faces differ by 0.1 to 0.2%, and Gmsh's own triangles on them, made finer, come within 0.003% of meshR's areas.
- With `hex8 tet4`, 200 of the 800 ran, drawn by chance: 183 mesh, and hexahedra and wedges have at least half of the volume in 137 of these, three quarters in 70 and nine tenths in 45. The least is a third. 9 are refused, 7 take over two minutes,
  and `00011632` got 4.2 times the elements that the planner expected, and now gets 1.5 times.
- Of the 288 models for which no cuts had been found at first, 85 mesh as C3D8 now. All of them ran with the final code by `--kind hex`, on one thread each with four at a time: 83 mesh within the two minutes, `00021200` and `00029169` need 114 and 128 s of processor time by themselves,
  133 are refused and 70 run out of their two minutes. The other 512 ran before there were cores, and 328 of them mesh, which is where the 413 of the table come from. Without a line for overlaps, as here, 636 of the 800 mesh in tetrahedra.
- Six of the 85 came with the last step and are refused without it: `00004219`, `00010554`, `00013531`, `00013921`, `00017397` and `00023356`.
- Of the 133 refusals 125 are `no-cuts-found`. The best try ended 83 times at a face at the side that doesn't lead from one end to the other or whose edges can't be paired, 21 times at a face at the side with more than one outline, and 21 times at a corner: a sharp one that goes all
  around, a turn, a tip, or ends that touch. The other 8 are `facets-not-shown-apart` (`00005770`, `00026925`), `corners-disagree` (`00017965`, `00024628`), `counts-disagree` (`00013182`), `loops-cross` (`00007408`), `too-many-elements` (`00021360`) and `too-much-memory` with the
  3.5 GB that the script allows (`00022226`).
- 29 of the 288 took over two minutes before there were cores, and now it is 72. The search goes further than it did: it tries cores, cuts that lean and blocks, and looks at the next solid where it gave up at the first. With the planner 96 models with several bodies take a third longer than before the last step. NIST's `nist_ctc_04`, one body that can't be cut, takes six minutes with the planner, as it did before that step, and `nist_ctc_02` nine.
  What it finds hangs on small things in parts with many edges: `00003895` was cut by a version that also counted narrow corners of the part itself as strain, and `00029169` wasn't.
  The script counts `00029169` and `00008229` among other volumes. Gmsh's own is slightly off there: its triangles on `00008229` give 26,875 mm³ where it says 26,942 and meshR 26,887.
- A person who looks at a part does better than the search for cuts: of 24 that it gave up on, 7 mesh as hexahedra with cuts chosen by eye. 5 of the others are faulty, and 8 have no way that anyone sees.

## The synthetic corpus

`python3 tests/corpus/run.py` meshes 564 STEP files of our own by 1,612 jobs, and most files again turned, moved and shuffled. Each result is judged by
what is known of the shape, from the Abaqus file and without the engine or meshcheck.

| Run | Result |
|---|---|
| `run.py` | 4,515 results on 555 files, all right: 4,117 meshes and 398 refusals. That was before the blocks at corners; the 27 solids that these can change, 9 of them new, ran again with the final code: 361 results, all right. 20 minutes: 8 for most families on four processes, and 12 for `rounded`, `pierced` and `vessels` on two |
| `run.py --auto --as drawn`: every choice left to the planner | 1,700 results on 428 files, all right: 1,668 meshes and 32 refusals. 16 minutes, with the processes as above |
| `run.py --hex --as drawn`: as hexahedra | 735 results on 245 files: 722 meshes, 12 refusals of 4 solids that the engine can't cut (`roof_in_one_face`, `wye_equal`, `rod_wide_hole`, and `rounded_box_fine`, which would need 1.7e8 elements), and 1 mesh that is judged wrong: `rounded_box_full` in second order with wedges is 0.17% off in volume and 0.131% in area, where 0.13% is allowed. 8 minutes |
| `run.py --mostly --as drawn`: hexahedra in rows, and other elements between them | 428 results: 419 meshes and 8 refusals that are right. The other one, `rounded_box_fine`, would need 1.7e8 elements, since its roundings are a four hundredth of its size. 2.5 minutes |

It found 14 bugs in phases 2 to 4, and all are fixed. `tests/corpus/open.json` is empty. New in this phase are 19 files of bodies that touch, by a face, a part of one, an edge or nearly.

`python3 tests/corpus/planted.py`: 73 planted faults, 0 missed.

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

With `--seed 1231`, 8,000 more on the code of the mixed fill: no crash and no wrong mesh. `inspect` of one STEP file, in which a point of a spline is 2^31 away, takes 66 s, and the script allows 60 s. With `--seed 1227` before that, the checker crashed on
a native file whose coordinates are too large for its cuts, and one STEP file kept meshing for over 3 minutes. Both are mended.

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
| Sizes from curvature, walls, gaps and wishes for single entities, with growth, and an estimate of the elements | done; shapes of the tests get 0.46 to 1.64 times the estimated elements, and 92 ABC models drawn by chance 0.82 to 1.84 times |
| Graded edges, triangles on trimmed faces, tetrahedra, optimisation | done |
| C3D10 with middle nodes on the true surface | done. In 37 of 210 files some stay beside it, and the report says how many and how far |
| Checker | tetrahedra, hexahedra, wedges, pyramids, shells, 2D elements and beams, alone and in one file, ties, links, springs and masses, joints, bodies that share faces, CAD edges and vertices, and whether an Abaqus file holds the same mesh |
| Hexahedra and wedges of both orders: swept, mapped and revolved bodies, layers through walls, one count of segments over the whole model | done, for bodies that are or can be cut into stacks of layers |
| Hexahedra in balls, capsules, cones and solids with round edges, by a layer all around them ([wrap.md](docs/algorithms/wrap.md)) | done, for tips from 45 to 140 degrees across |
| Hexahedra in solids whose sides have steps, terraces or windows that go around them, as one net of rows and columns ([walls.md](docs/algorithms/walls.md)) | done, for faces without inner corners |
| Cuts from the edge outside to the one inside, where a nozzle is nearly as wide as its pipe ([cut-from.md](docs/algorithms/cut-from.md)) | done, also with one bore or one outside if the walls don't differ much: 6 and 4 on a radius of 50 are fine, and 6 and 3 aren't. Also halves of such parts, and of necks with round and straight sides |
| Outlines on one side of a wall carried through it to its other side, so that pads, base plates, ribs and rows of nozzles don't need cuts along all their edges ([across.md](docs/algorithms/across.md)) | done, for ends that face each other |
| Nodes that move where elements of a sweep are bad: inside, and on faces and edges along these ([sweep.md](docs/algorithms/sweep.md)) | done. Those at vertices stay, so a corner that the solid itself has stays as sharp as it is |
| Outlines on the sides of a sweep, where a boss, a pipe or a lug stands on them, also one within the other ([graft.md](docs/algorithms/graft.md)) | done, for closed outlines with one face within, or rings and one face. The outline may have narrow corners if the solid beside it makes them |
| A core along the axis of what is turned and has material there, and halves around it: shafts with grooves, bars and plates with round pits, thermowells, nuts and bolts ([core.md](docs/algorithms/core.md)) | done, if nothing else crosses the axis. O-rings are halved also where their edges are in arcs. A cross hole, or a slot in a screw's head, is in the way. What stands beside a blind bore, like the wings of a socket, is parted from it by planes |
| Small cuts where the best first ones lead nowhere, as at the flanges of a valve's body, and a check that all pieces fit each other ([cut.md](docs/algorithms/cut.md)) | done, with 32 cuts at a time on all threads and the same choice on one. It doesn't try other corners for pieces that don't fit |
| A block at each corner of a solid that has no direction to be swept in, such as a tetrahedron, or where the roundings of three edges meet ([blocks.md](docs/algorithms/blocks.md)) | done, for solids without inner corners where three or four sides meet at each corner |
| Cuts square to a wall, from the foot of a branch that leans or stands beside the axis ([cut-from.md](docs/algorithms/cut-from.md)) | done, for branches that lean by 30 to 75 degrees and are up to as wide as their pipe |
| Cuts beside holes across round bars ([cut.md](docs/algorithms/cut.md)) | done, for holes that lean by up to 45 degrees and leave enough of the bar beside them |
| Cuts by planes, cylinders and existing faces, and automatic cuts for shells, heads, nozzles, pads, skirts and flanges | done, with the ranges in [recipes.md](docs/algorithms/recipes.md) |
| Quadrilaterals: mapped, mostly quadrilaterals, or those alone, with rows from four starts for a sweep ([quad-mesh.md](docs/algorithms/quad-mesh.md)) | done |
| Mid-surfaces of thin solids with thickness, offset and joints | done, with the limits below |
| Centrelines and sections of straight members, joined to frames | done, with the limits below |
| Sections, materials, shell sides and beam axes, from a step or the job file | done |
| 2D elements: plane stress, plane strain, axisymmetric | on flat sheets, by job file |
| Bodies that touch: found, imprinted and shared, tied, or united to one solid ([touching.md](docs/algorithms/touching.md)) | done |
| Bodies in the same place, if the job asks for it: one loses the common part, or both become one, or each is meshed by itself and the overlap is reported ([overlap.md](docs/algorithms/overlap.md)) | done |
| Ends of shells and beams on solids or on shells, as rigid links ([links.md](docs/algorithms/links.md)) | done. Sheets that lie flat on a body and beams along a wall are `not-supported` |
| Hexahedra beside tetrahedra: pyramids in first order, ties in both ([mixed.md](docs/algorithms/mixed.md)) | done |
| Hexahedra in rows inside one body, with wedges, pyramids and tetrahedra where they don't fit ([combine.md](docs/algorithms/combine.md)), and cuts by the planner that make more of the body fit | done, in first order |
| Rigid and distributing couplings, springs and point masses, from the job file | done |
| Choice of beam, shell, hexahedra or tetrahedra for each body, with the reason ([planner.md](docs/algorithms/planner.md)) | done, by the word `auto`. It is a rule of thumb about shape, not a judgement of the engineering |
| Files | native, Abaqus, CalculiX and VTK, for all of these |

34 crates of the engine and the checker are proved memory-safe, the command line among them, and 3 more functionally: `docs/PROOF-STATUS.md`.

## Numbers

**Against Gmsh 4.12.1** on all 283 STEP files of the test sets, by `python3 tests/outside/compare_files.py`. Both have one thread and the same wishes, and Gmsh's sizes are
changed until it makes as many elements as meshR, to 15%. Its judge belongs to neither program. "Better" is Gmsh with HXT for first order, and with its optimiser for second order.

| Order 1 | meshR | Gmsh | Gmsh, better |
|---|---|---|---|
| Meshed, and right | 279 | 272 | 271 |
| No mesh | 4 | 9 | 9, and 1 over 300 s |
| A mesh with a wrong volume, without a word | 0 | 1 | 1 |
| Time for the 257 files with as many elements, 26 to 28 million | 316 s | 1,380 s | 1,040 s |
| Smallest angle, usually | 23.6 | 10.9 | 14.0 |
| Elements below 20 degrees | 0.16% | 2.14% | 1.36% |
| Volume, usually off by | 0.129% | 0.093% | 0.093% |

| Order 2 | meshR | Gmsh | Gmsh, better |
|---|---|---|---|
| Meshed, and right | 279 | 219 | 254 |
| Folded elements, with a warning | 0 | 51 | 13 |
| No mesh | 4 | 11, and 1 over 300 s | 11, and 4 over 300 s |
| Time for the 264 files with as many elements, 25 million | 523 s | 2,197 s | 2,534 s |
| Smallest angle, usually | 23.5 | 10.7 | 10.5 |
| Volume, usually off by | 0.0004% | 0.0001% | 0.0001% |

One of the 283 holds only triangles, which meshR refuses, and Gmsh wasn't asked about it. meshR never takes more than twice Gmsh's time on a file, which was the goal, and usually 0.25 of it in first order and 0.35 in second. What to keep in mind:
- meshR was developed on these files, and Gmsh wasn't. The tables below have files that neither has seen.
- Gmsh follows curved faces more closely with as many elements.
- Gmsh meshes one file that meshR refuses without a step of preparation: `i16o_s9`, with two edges 4e-7 mm long.
- 6 of Gmsh's refusals are vessels with a whole dished head, "The 1D mesh seems not to be forming a closed loop". Other sizes and algorithms don't help, and version 5.0.0 says the
  same on the 4 of them that were tried.
- Nothing here says anything about several threads, or about what only Gmsh does: boundary layers, orders above two, a window, and bindings to other languages.

**On the 200 ABC models that were held back**, by `compare_files.py --abc held`, in the same way. meshR shares the faces of bodies that touch. Gmsh got no such step, so it meshes each body by itself.
A run may take 300 s of processor time. Runs of Gmsh that crashed or ran out of time were repeated once.

| Order 1 | meshR | Gmsh | Gmsh, better |
|---|---|---|---|
| Meshed | 161 | 186 | 184 |
| Meshed, and the volume is more than 10% from the reference | 2 | 2 | 2 |
| Refused, or no mesh | 37 | 4 | 4 |
| Crashed / over 300 s | 0 / 0 | 0 / 2 | 2 / 2 |
| Not asked | 0 | 6 | 6 |
| Time for the 151 files with as many elements, 21 million | 302 s | 1,241 s | 867 s |
| Smallest angle, usually, and in the worst file | 22.1, 2.8 | 8.2, 0.0 | 10.8, 0.0 |
| Elements below 20 degrees | 0.12% | 2.50% | 1.76% |
| Volume, usually off by | 0.107% | 0.063% | 0.063% |

| Order 2 | meshR | Gmsh | Gmsh, better |
|---|---|---|---|
| Meshed | 160 | 133 | 161 |
| Meshed with a warning of folded elements | 0 | 52 | 19 |
| Meshed, and the volume is more than 2% from the reference | 3 | 1 | 1 |
| Refused, or no mesh | 37 | 3 | 3 |
| Over 300 s | 0 | 5 | 10 |
| Not asked | 0 | 6 | 6 |
| Time for the 157 files with as many elements, 18 million | 437 s | 1,911 s | 2,146 s |
| Smallest angle, usually, and in the worst file | 20.2, 2.0 | 7.8, 0.0 | 7.5, 0.0 |
| Volume, usually off by | 0.0003% | 0.0001% | 0.0001% |

- Gmsh meshes more of these files. meshR is faster, and has better angles, on those that both mesh: it usually takes 0.27 of Gmsh's time in first order and 0.34 in second, and never more than 1.75.
- 28 of meshR's 37 refusals are bodies that run into each other or nearly touch (`bodies-overlap`, `touch-unclear`, `too-close`). In first order Gmsh meshes 24 of these 28, each body by itself.
- Gmsh wasn't asked about 6 files, because meshR refused them while reading and the script takes the size of the elements from meshR. Four of them mesh with `sew`, which this comparison doesn't give.
- The reference for a volume is the CAD kernel that Gmsh uses, and it isn't always right. For `00015000`, whose solid is inside out, and `00027188` Gmsh's own mesh has the volume of meshR's. For `00023442`, a finger ring, the kernel
  reads the band as a flat bar, as a picture of both shows, and Gmsh makes no mesh of it. In `00007559` Gmsh's mesh is 15% off, and meshR refuses the file.

On the four shapes of `compare_gmsh.py`, where only meshing is timed, a thin cylinder of 1.3 million elements takes meshR 17 s and Gmsh 163 s.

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
- Not every solid can be cut. Pipes with one bore or one outside and very different walls, a wye that ends right at the end of its pipe, nozzles that touch the shell at a tangent, sharp cones, rods with a cross hole nearly as wide as they are, and most free-form parts are refused. The hint
  names `hex8 tet4` and tetrahedra, and nothing changes over by itself.
- `hex8 tet4` puts hexahedra in rows into those, but only in first order, since no solver has a pyramid with nodes on its sides. Where rows from different sides meet there are tetrahedra. One hexahedron gives way beside each that comes out nearly
  flat, so the smallest angle is now 7.0 degrees on the vessel parts, 6.2 on MAMBO, 5.0 on NIST and 3.8 on HexMe. In meshes of more than a million tetrahedra this is done once and not six times.
  `nist_ftc_07_asme1_ap242-e2` still has two elements with 0.3 degrees: three nodes of its surface are nearly in a line there, and no hexahedron can give way for that. NIST's largest parts, with 1.6 million elements, take up to 140 s.
- Rows keep the width that they have at the surface. Near tiny roundings they need several times the nodes of tetrahedra, up to 6 times on a box with a radius of an eightieth. The planner takes tetrahedra there, and a job that asks for
  `hex8 tet4` gets rows at any cost.
- A body is swept past the prints of others on its sides if they are closed and have one face within the last outline ([graft.md](docs/algorithms/graft.md)). Half a circle at an edge, or a boss with two holes through its foot, needs cuts.
- If a pipe stands on one side of a thin wall and a bar on the other, there have to be three elements through the wall. With fewer, the reason is `outline-without-room`.
- A sweep that leans by up to 50 degrees counts as good enough, also where a cut or a line would do better: a plate between two blocks whose outlines are 46 degrees apart gets 84 elements with a scaled Jacobian of 0.24, where outlines on both sides would give 153 with 0.52.
- Skirts so thick that they reach the crown give folded `hex8` elements. The checker alone notices it, so the refusal comes late.
- C3D8 is stiff in bending. Use `hex20`, which is written as C3D20R.
- An expansion bellows takes 13 s of processor time with the planner, where giving up on hexahedra and making 2.8 million tetrahedra took 174 s and 2.2 GB.
- A disc with a V groove and a hole off its centre is refused.
- Pipes, bosses and pockets that aren't round are cut around if their walls are planes and cylinders in one direction. Walls with a slope or on splines aren't.
- Layers (`cut layers`) need faces square to one direction. Fillets around horizontal edges, threads and freeform faces are in the way, and `remove-fillets` has to come before.

**Whole models**
- Two walls that go on into each other, like the courses of a shell, need `unite` before `idealise`. The planner does that by itself.
- A sheet that lies flat on a body, and a beam along a wall, can't be linked. A lug, a rib or a skirt on the side of a vessel makes the course that it touches solid too, unless one shell can stand for both. The other
  courses and the heads stay shells.
- Since outlines are carried through walls, the planner fills the thick parts of whole vessels with hexahedra. In second order the exchanger `w05` has 29,627 elements, where it had 137,407, the column `w07` 26,487, where it had
  112,691, and the vessel on lugs `w04` 2,855, where it had 9,084. The test of `w07` still solves the coarser mesh that was chosen when the column had 918,000 nodes.
- Meshes made before PR 21 in which a shell ends on hexahedra may slide there: `docs/algorithms/links.md` says why. `meshr check` refuses them now.
- Bodies that run into each other without a common face are noticed once their skins are filled, not before. So the refusal comes late.
- `overlap cut` refuses pairs whose faces nearly coincide, like a thread drawn onto its bolt, and `overlap keep` doesn't join anything: contact or ties are up to the user.
- A link holds the nodes of the solid under it stiffly, so stresses there aren't real. Beside a tie they are wrong by up to 54%. `docs/algorithms/writers.md` has the numbers.
- Where walls meet, their shells overlap by half a thickness. That makes `w02_on_saddles` 0.76% too heavy. The volume in the report is thickness times area on the side from which a shell is offset, 0.7% too much for `w01`.
- CalculiX prints wrong reactions at beams and shells. `docs/algorithms/writers.md` has the way around it.
- Nothing may follow `idealise` but `link`: remove holes before.

**All**
- The argument that the checker's rules exclude overlaps is on paper, for straight and for curved elements.
- The checker can't tell that a file was misread. It compares with the geometry that the reader made. The volumes above are the evidence for that.
- MAMBO's `S9` has a second-order element with an angle of 0.1 degrees, where two faces touch without an angle. It is valid, and the report
  names it.
- Thin skins that others made can leave flat tetrahedra, down to 1.4 degrees in `mesh_tet_test`. Our own surface meshes don't: 15 degrees above.
- CalculiX runs out of 16 GB with the 273,000 nodes that the exchanger gets by itself, and its iterative solver doesn't converge with links. With `turn 45` there are 189,000, and it takes 5 minutes.
- A crossing of faces or a fold that is smaller than the grid with which `inspect` looks isn't found. The mesher then refuses with another reason.
- Bodies that run into each other are refused as `bodies-overlap` unless the job has an `overlap` line, since only its author knows which body should lose the common part.
- Of the ABC models, `00021911` and `00023437` as hexahedra are refused only by the checker, as `inverted-element`, and `00002116`, `00011052` and `00014183` as `facets-not-shown-apart`. For `00008958` the planner expects five times
  the elements that it gets. It refuses `00021820` as `link-too-coarse`, although tetrahedra alone mesh.
- The 200 held-back models ran with the commit `008abce`. After it came one change of the engine: layers also where lines can't be led on to a sloped side.
- One large body is filled and optimised on one thread. Its faces, its sizes and its check are shared out.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## If the work goes on

Shubham ended the work on hexahedra on 2026-12-30, with what is described here. Nothing is half done. These would help most, in this order:

1. Moving nodes faster (`crates/mesh_hex/src/relax.rs`). Where corners are poor, a sweep is filled from four starts, which takes up to four times the processor time: 48 s in place of 13 for `00007549` of ABC, for a worst corner of 0.40 in place of 0.14.
   More than half of that is the energy of corners, in which `powf` is rounded with more care than is needed here.
2. Sides that straight lines divide into frames and L shapes, arcs that reach the edge of a side, and several faces within an outline: what most often keeps pieces from being swept. The best try ended at such a face in 104 of the 133 refusals of ABC models above.
3. Blocks with all edges rounded and one corner or edge cut off at an angle (`00017965` and `00024628` of ABC, refused as `corners-disagree`): pieces on both sides of a face need corners at other vertices.
4. Cuts that leave slivers. `00008229` has a scaled Jacobian of 0.09 at worst, and in `00029744` one of 0.36 degrees makes the planner take tetrahedra for the whole model. The planner takes all or nothing also elsewhere: `00013839` could have
   hexahedra in half of its volume with fewer elements than the tetrahedra that it gets.

Also open: tubes that meet at a tangent, a wye that ends at the end of its pipe, a strainer whose pocket is wider than the pipe that it hangs from, and more real vessel files that weren't made by our own scripts. `plan` with `hex8 tet4` takes as long as a small mesh on parts with millions of elements (55 s for `00024516` on four threads).
