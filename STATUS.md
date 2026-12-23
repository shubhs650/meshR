# Status

**Phase 1, lines, surfaces and tetrahedra: gate passed on 2026-12-23.** Next is phase 2: real CAD. Phase 0 passed on the same day.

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

`tools/rt gate 11` passes: proofs of all crates, 20 test programs, 400,000 sign cases with 0 wrong, and CalculiX and VTK on our files.
It takes 2 min 11 s.

## Gate of phase 0

Sign tests proved with no axioms, 1,200,000 fuzz cases with 0 wrong, 72 good meshes accepted and 54 kinds of broken ones refused, each for
the expected reason. It is 57 kinds now.

## What works

| Part | State |
|---|---|
| Exact signs, storage, named errors | done |
| Geometry interface, simple shapes, nozzles straight and hillside, flanges | done |
| Sizes from curvature, walls, gaps and wishes, with growth, and an estimate of the elements | done; 0.40 to 1.64 of the real count, over 48 meshes |
| Graded edges, triangles on trimmed faces, tetrahedra, optimisation | done |
| C3D10 with middle nodes on the true surface | done; 141 of 144 accepted down to very coarse ones, 3 refused as `curved-element-folds` |
| Checker | tetrahedra of both orders, bodies that share faces, and whether an Abaqus file holds the same mesh |
| Files | native, Abaqus and VTK, for solid shapes |
| Groups, materials, job file, command line | none yet |
| STEP, repair, shells, beams, hex, mixed, planner | none yet |

17 crates of the engine and the checker are proved memory-safe, and 2 more functionally: `docs/PROOF-STATUS.md`.

## Numbers

**Against Gmsh 4.12.1** at the same size on one thread, by `tests/outside/compare_gmsh.py`. Gmsh's time is its own for meshing alone, and
ours has everything but writing. The goal was to be within twice its time.

| Shape, size | Gmsh | meshR | Smallest angle | Below 20 degrees |
|---|---|---|---|---|
| Hollow sphere, 0.1 | 8,476 in 0.34 s | 8,678 in 0.09 s | 8.5 and 15.4 | 1.24% and 0.05% |
| Nozzle, 0.1 | 20,320 in 0.90 s | 21,804 in 0.25 s | 6.2 and 15.2 | 0.52% and 0.05% |
| Flange, 0.1 | 20,663 in 0.47 s | 41,484 in 0.20 s | 12.2 and 30.0 | 1.59% and 0% |
| Thin cylinder, 0.01 | 1,314,743 in 177 s | 1,346,644 in 26 s | 1.1 and 15.0 | 0.02% and 0.18% |

This is four shapes with Gmsh's default methods, and no more than that.

**In CalculiX 2.21**: a constant stress is met to 2e-12 with straight elements, and the error for a cylinder and a sphere under pressure falls as
theory says. Second-order elements, one through a wall of a tenth of the radius, are 0.2% to 0.4% off. First-order ones are 8% to 11% off, so
don't use them for vessel walls. `docs/algorithms/writers.md` has the table.

**Checker**: 4.2 s for 1.35 million C3D4 and 14.8 s for as many C3D10, with the comparison of the Abaqus file.

## Known gaps

- The argument that the checker's rules exclude overlaps is on paper, for straight and for curved elements.
- Thin skins that others made can leave flat tetrahedra, down to 1.4 degrees in `mesh_tet_test`. Our own surface meshes don't: 15 degrees above.
- Everything runs on one thread.
- `docs/BENCHMARKS.md` has no cases for quads, shells, beams and mixed meshes yet.
- Nothing has been read by Abaqus or Ansys, since neither is here. The file follows Abaqus's manual, and CalculiX reads it.

## Next three actions

1. `docs/PLAN-2.md`, and scripts that fetch the STEP sets and MAMBO, which are used locally and never committed.
2. `geom_source`: our own reader of STEP files, first the syntax and the topology, then planes, cylinders, cones, spheres and tori.
3. B-spline curves and surfaces, with evaluation and projection behind `geom_api::Geometry`.
