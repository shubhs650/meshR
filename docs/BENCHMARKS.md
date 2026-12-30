# STEP and meshing benchmarks for the Rattle geometry and mesher project

Compiled 23 December 2026. No single benchmark covers STEP import through to the finished mesh, so each set below tests one stage.

**Start with:** step-conformance and NIST for STEP; MAMBO and Thingi10K for meshing.

## 1. STEP import and geometry

| Benchmark | What it tests | Licence / caution |
|---|---|---|
| [step-conformance](https://github.com/dan335/step-conformance) | 27 parts at four tolerances, scored against known shapes | Code MIT/Apache-2.0; solidcore's fetch script lists the parts as CC0 |
| [NIST MBE PMI](https://www.nist.gov/el/systems-integration-division-73400/mbe-pmi-validation-and-conformance-testing/download-free-cad) | 33 AP203 and AP242 files of realistic machined parts | US government work; public domain per solidcore's script |
| [CAx-IF STEP library](https://www.mbx-if.org/cax/cax_stepLib.php) | Interoperability files; some state their own expected validation properties | Check terms per file |
| [ssi-corpus](https://github.com/jyviko/ssi-corpus) | Surface-to-surface intersections with exact answers | MIT or Apache-2.0 |
| [ABC dataset](https://deep-geometry.github.io/abc-dataset) | One million CAD models, with STEP among the formats | Marked MIT, but creators keep copyright in the models |
| [STEP Tools samples](https://www.steptools.com/docs/stpfiles/ap214/index.html) | AP203 and AP214 files | **All rights reserved. Test locally, never commit** |

### Existing fetch scripts in solidcore

Reuse these; they pin downloads by commit or SHA-256.

| Script | Fetches |
|---|---|
| `crates/solidcore-step/bench/fetch.sh` | Combined STEP corpus, including the sets below |
| `scripts/fetch-nist-pmi-corpus.sh` | NIST files |
| `scripts/fetch-steptools-corpus.sh` | STEP Tools samples |
| `scripts/fetch-ssi-corpus.sh` | ssi-corpus, commit `b04c8a6093a8b3505d865d1dd874ec3879ccb1f9` |

`bench/fetch.sh` pins step-conformance at `96f30bb`. ABC and the CAx-IF library need their own scripts.

## 2. Meshing

| Benchmark | What it tests | Use it for |
|---|---|---|
| MAMBO | 114 CAD models, graded Basic, Simple and Medium | First CAD-to-mesh target |
| [HexMe](https://hexme.algohex.eu) | 63 CAD models (simple, nasty, industrial) and 189 tet meshes | Keeping sharp edges and corners; later hex work |
| [Thingi10K](https://huggingface.co/papers/1605.04797) | 10,000 3D-printing models, triangles only | Stressing the tet mesher without STEP |
| ABC sample | Real CAD variety | Bulk robustness: fix a random 1,000 |

### Published results to compare against

| Test | Result | Source |
|---|---|---|
| Constrained Delaunay tet meshing | Succeeds on all 4,408 valid Thingi10K models | [Diazzi et al. 2023](https://arxiv.org/abs/2309.09805) |
| TetGen, CGAL, TetWild and fTetWild | All four succeed on a shared subset of 4,540 Thingi10K models | [fTetWild paper](https://arxiv.org/abs/1908.03581) |
| Gmsh quasi-structured quad surface meshing | 114 of 114 MAMBO models; 988 of 1,000 ABC models | [Reberol et al. 2021](https://arxiv.org/abs/2103.04652) |

Many Thingi10K models outside the valid set are broken. Test those for a clean refusal, not a mesh.

## 3. Custom pressure-vessel set

No open set was found for this geometry. Build about 30 to 50 parametric parts:

- [x] Thin cylindrical shells, R/t up to about 500
- [x] 2:1 ellipsoidal heads
- [x] Torispherical heads
- [x] Radial, hillside and tangential nozzles, with and without reinforcing pads
- [x] Cone-to-cylinder joints
- [x] Skirts
- [x] Flanges with bolt holes

`tests/outside/vessel_parts.py` makes 99 parts, `v01` to `v99`. 16 were added for phase 4: stiffening rings, a tapered shell, a reducer, a tube sheet, an exchanger's
channel, a welded and a forged nozzle, a head with two nozzles, an elbow with a flange, a flat end, a jacket, a bracket, two close nozzles, a slip-on flange, a trunnion and a thick cylinder.
Ten more for phase 6: a half ball on a thicker shell, a dished cover in a bolted ring, a flange with a ring groove, a flared expansion joint, a mitred bend, a lifting lug, a hand hole, a baffle, a
forged ring for a skirt and a nozzle that stands square on a head.
Another 36 came after the last gate, to see how far cuts without help get on parts that they weren't made for: anchor chairs, a half pipe, an air cooler's header, legs, a lug on a pad, a davit's socket, a saddle, a
branch at 45 degrees, a pad for studs, trunnions, a cone between shells whose axes don't meet, a valve's body and others. The last 17 are for branches that lean and for walls that others stand on: a vortex breaker, a nozzle through a jacket, a Y strainer, a lap joint, vents in a skirt, jackets with
branches at 45 and 60 degrees and others. Each fault that they showed was mended, so they aren't unseen any more.
**Held back** until a gate: `v08`, `v12`, `v16` and `v17` in phase 2, `v23`, `v26`, `v29`, `v32` and `v35` in phase 4, and `v37` to `v46` in phase 6. A later gate needs new ones.

**Checks:** use exact volumes for simple parts. For the rest, solve internal pressure and compare membrane stress away from joints with hand calculations. This tests the mesh and the solver together.

## 4. What to measure

| Measure | Detail |
|---|---|
| Outcome | Valid mesh, clean refusal, wrong result, crash or timeout. A silent wrong result is the worst |
| Validity | The exact mesh checker passes |
| Accuracy | Volume, area and distance to the true surface |
| Quality | Minimum dihedral angle and C3D10 Jacobian |
| Cost | Time, peak memory and element count |

## 5. Comparison tools

Run Gmsh, TetGen and fTetWild as separate programs. Do not treat any of them, or OpenCascade, as the truth: in step-conformance's results of 22 November 2026, OpenCascade passes only 1 of 4 runs on the freeform panel.

`tests/outside/compare_files.py` compares with Gmsh on the 283 STEP files of the sets above, and `STATUS.md` has the result. TetGen and fTetWild
start from triangles and don't read STEP files, so they aren't compared yet.

## 6. When to run what

| When | Sets |
|---|---|
| Every commit | step-conformance, about 20 vessel parts, every past failure |
| Nightly | NIST, MAMBO, HexMe, 500 Thingi10K models |
| Before a release | All valid Thingi10K models, the 1,000 ABC models |

## 7. Rules

- Pin every dataset by commit or SHA-256. Record the exact model list for each random sample.
- Do not commit downloaded datasets. Fetch them by script.
- Turn every failure into a permanent, reduced regression case.
- Keep about 20% of the ABC and vessel cases hidden from the coding agent, so it cannot tune the code to the tests.
- Never remove a failing model from a set to improve the score.

## 8. Still to confirm

- [ ] Licences for MAMBO, HexMe and individual Thingi10K models, before redistributing any files
- [ ] Official MAMBO download location and version to pin
- [ ] Terms for individual CAx-IF files

## 9. Quads, shells, beams and mixed meshes

Added in phase 3, since the sets above end at solids. Everything but the first row and the published problems starts with a STEP file.

| Set | What it tests | Run by |
|---|---|---|
| 17 sheets and frames of our own (`crates/model_samples`) | mapped faces, rows and pairs, quadrilaterals alone, joints | `tools/rt test sheets_test` |
| `bowl_01` of step-conformance with a stated thickness | shells on an open sheet | `tests/outside/thin_files.py` |
| The 20 vessel parts of section 3 as shells | walls, offsets, joints | the same |
| `t01_column`, `t02_drum`, `t03_stepped_column` | whole vessels: heads, nozzles, pads, skirt, rings, saddles, walls of several thicknesses | the same |
| `f01` to `f06`: portal, support, truss, platform, rack, pipe frame | profiles, their directions, joints of members whose middles don't cross | the same |
| `g01_vessel_on_frame` | both in one file | the same |
| Closed vessel and column under pressure, five frames under load | forces against membrane theory and beam theory | `tests/outside/solve_files.py` |
| MacNeal and Harder 1985 | S3, S4, S8R, pipes and boxes in CalculiX | `tests/outside/solve_thin.py` |

`tests/outside/thin_parts.py` makes the vessels and frames with Gmsh's CAD kernel and lists the walls and profiles that it put into each. That list is what a run is
compared with.

**Held back** from the work on the engine until a gate: `t02`, `t03`, `f05` and `f06` in phase 3, and in phase 6 `t04_silo`, `t05_ringed_vessel`, `f07_ladder` and `f08_flush_floor`.
A later gate needs new ones.

**Hexahedra**, added in phase 4:

| Set | What it tests | Run by |
|---|---|---|
| Blocks, rings, balls and elbows bent from lattices, with 104 kinds of damage | the checker | `tools/rt test bricks_test` |
| Patch tests, cylinder and sphere under pressure | C3D8, C3D20R, C3D6, C3D15 in CalculiX | `tools/rt outside` |
| 23 bodies made by code | what can be swept, in several sizes, places and orders | `tools/rt test sweep_test` |
| Solids whose sides have steps, holes or terraces, most with elements worked out by hand | walls of many faces as one net | `tools/rt test walls_test`, `tests/corpus/run.py --only walls/` |
| Random shells, heads, nozzles, flanges and skirts within and outside of the ranges of `recipes.md` | recipes | `tools/rt test recipes_test` |
| Shapes of the corpus that each showed a fault, 22 to mesh and 15 to refuse, and a curve whose parameter runs unevenly, at six sizes | that it doesn't come back | `tools/rt test parts_test` |
| The 99 vessel parts, cut and filled | the way from a file to a checked mesh | `tests/outside/mesh_files.py --hex --held-out` |
| A closed vessel and a tapered shell as hexahedra under pressure | forces against membrane theory | `tests/outside/solve_files.py` |
| 222 solids of the corpus | shapes of all kinds | `tests/corpus/run.py --hex` |
| Shapes made by code, and all solids of the corpus, with hexahedra in rows | that they fit with the wedges, pyramids and tetrahedra between them | `tools/rt test combine_test`, `tests/corpus/run.py --mostly` |

**Mixed models and assemblies**, added in phase 5:

| Set | What it tests | Run by |
|---|---|---|
| Files with bodies that share faces, ties, links, springs and pyramids, and 209 ways to break them | the checker | `tools/rt test joined_test` |
| Patch tests of pyramids; bars of two shapes; tied blocks and pipes; beams and shells that go on from a solid; posts and plates on a block | each kind of joint in CalculiX | `tests/outside/solve_joined.py`, by `tools/rt outside` |
| Blocks, rings, pads, balls and tubes that touch in whole, in part, at an edge, nearly and not at all | `share`, `tie`, `unite` | `tools/rt test assembly_test` |
| Boxes at random places, pieces of pipes, and bulges, each meshed by itself | that every overlap is found and named, and that the checker excuses nothing else | `tools/rt test overlap_test` |
| 156 sets of boxes with known shares, 400 pairs whose sides nearly coincide, and solids with a side missing | that one solid loses just the common part, or the step refuses | `tools/rt test overlap_cut_test` |
| 11 assemblies of the corpus with overlaps: press fit, sleeve, crossed bars, a bar through a ball | `overlap cut`, `unite` and `keep`, against volumes and areas worked out by hand | `tests/corpus/run.py --only overlaps/ assemblies/` |
| Every one of those with hexahedra in some bodies and tetrahedra in the others | pyramids, and faces with common nodes | `tools/rt test mixed_test` |
| Sheets and wires that end on blocks, plates and each other | `link` | `tools/rt test links_test` |
| Bodies just above and below each limit of the planner | `auto` | `tools/rt test planner_test` |
| `w01_on_legs`: two courses, heads, a lap skirt, base ring, pipe legs, nozzle, flange, cover, 13 solids. `w02_on_saddles`: a drum with wear plates, webs, ribs and base plates, 22 solids | from a STEP file with nothing but `auto` to CalculiX: the supports hold the weight, and the wall the pressure | `tests/outside/whole_files.py` |
| `w03_with_zone`: a vessel in one piece, cut into a zone of tetrahedra around the nozzle and the rest, which is linked shells, or hexahedra with pyramids or ties | the same, with lines written by hand | the same |
| 19 assemblies of the corpus, and all its solids with every choice left to the planner | shapes that nobody planned | `tests/corpus/run.py`, `run.py --auto` |

`tests/outside/whole_parts.py` draws the whole vessels with Gmsh's CAD kernel, piece by piece as a workshop builds them.

**Held back** until a gate: `w04_on_lugs`, `w05_exchanger` and `w06_leaning_legs` in phase 5, of which the first one passed at once and the others didn't, as `docs/GATES.md` says, and in phase 6
`w07_tall_column`, `w08_ball_on_legs` and `w09_on_table`.

**Large sets**, added in phase 6:

| Set | What it tests | Run by |
|---|---|---|
| Thingi10K at a fixed version. 5,113 models are closed and don't cross themselves, by the measures that come with the set, and 500 more are picked by chance from all | triangles that others made, as the surface that tetrahedra have to keep: needles, sheets a ten-thousandth as thick as they are wide, and broken ones that have to be refused | `tests/outside/fetch_thingi10k.py`, then `tests/outside/facet_files.py` |
| HexMe's 63 CAD models | from a file to a checked mesh, in both orders | `tools/fetch-benchmarks.sh`, then `tests/outside/mesh_files.py` |
| All STEP files on one and on four threads, and with an older build | the same bytes | `tests/outside/thread_files.py` |
| Our corpus's files, jobs and meshes with random damage: a number, a reference, a word or a line changed, lost or doubled | no crash, no run without an end, and a reason for each refusal | `tests/outside/damage_files.py`, with another `--seed` each time |
| 52 gears of very thin layers, and shapes from files with facets | surfaces like the worst of Thingi10K | `tools/rt test facets_test` |

`facet_files.py` asks for one mesh of C3D4 for each surface and keeps the surface's shape: a triangle may be divided, and nothing else. So a triangle too flat for a valid element is refused, and with it the model.
A fifth of the 5,113 models, 1,022, is **held back** until the gate of phase 6 (`lists/held.txt`).

**ABC**, added after the gate of phase 6. `tests/outside/fetch_abc.py` draws 1,000 STEP files by chance, with a fixed seed, from the first 30,000 models. 800 may be looked at (`lists/seen.txt`), and 200 are held back (`lists/held.txt`) for
one run at the end. The authors' server, archive.nyu.edu, was down for maintenance from 24 December 2026 on, so the script takes the same archives from the copy `Mask2X/abc_dataset` on ModelScope and compares them with the MD5 sums that the authors
publish. The mirror on Hugging Face, `TimSchneider42/abc-dataset`, has simplified triangles only and no STEP files. The authors of each model keep their rights, so nothing of them is in this repository.

| Run | What for |
|---|---|
| `abc_files.py` | tetrahedra in both orders |
| `abc_files.py --kind hex` | hexahedra alone, with automatic cuts |
| `abc_files.py --kind auto` | every choice left to the planner |
| `abc_files.py --held-out` with each kind | the 200, once |
| `compare_files.py --abc held` | the same models in Gmsh |

Nobody chose these files, so there is no list of what has to come out. A mesh is judged by programs that share nothing with meshR, and its volume is compared with what Gmsh's CAD kernel finds. A refusal needs a name and a place.
**The 200 have been run now.** Whoever changes the engine for them has to draw new ones for a later gate: the script's archives have 29,000 more.

## 10. The synthetic corpus

`tests/corpus` holds 554 STEP files of our own with 1,592 jobs: shapes whose volume, area and connections are known by calculation, features to
remove, ways to write a file, and broken files. Unlike the sets above it is committed. `python3 tests/corpus/run.py` judges each result by what is known of
the shape, and each file also turned, moved and with its entities in another order. `tests/corpus/README.md` has the families and what a mesh is judged by.

It is for finding what fails, so it isn't part of `tools/rt gate`. `tests/corpus/open.json` lists the failures that are known, by the bug behind each. 222 of
its solids say how hexahedra could fill them, and `run.py --hex` asks for that.
