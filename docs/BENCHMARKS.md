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
- [ ] Radial, hillside and tangential nozzles, with and without reinforcing pads
- [x] Cone-to-cylinder joints
- [x] Skirts
- [x] Flanges with bolt holes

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

**Held back** from the work on the engine until the gate: `t02`, `t03`, `f05` and `f06`. All have been seen now, so a later gate needs new ones.

**Mixed meshes**, for phases 4 and 5:

- [ ] A cylinder of hexahedra with a nozzle zone of tetrahedra, joined by pyramids, and by ties in second order
- [ ] A shell that goes on into a solid nozzle, and a beam that ends in a solid block, under tension and bending
- [ ] The vessel on its frame, tied, with its weight as the sum of the reactions

## 10. The synthetic corpus

`tests/corpus` holds 437 STEP files of our own with 1,175 jobs: shapes whose volume, area and connections are known by calculation, features to
remove, ways to write a file, and broken files. Unlike the sets above it is committed. `python3 tests/corpus/run.py` judges each result by what is known of
the shape, and each file also turned, moved and with its entities in another order. `tests/corpus/README.md` has the families and what a mesh is judged by.

It is for finding what fails, so it isn't part of `tools/rt gate`. `tests/corpus/open.json` lists the failures that are known, by the bug behind each. For phases
4 and 5, 147 of its solids say how hexahedra could fill them, and `run.py --hex` asks for that.
