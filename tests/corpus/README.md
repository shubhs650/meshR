# The synthetic corpus

STEP files that `make.py` draws up, with what is known of each shape and what should come of each job. The files are ours, so they may be
committed, unlike the sets in `docs/BENCHMARKS.md`.

```
tools/rt build meshr
python3 tests/corpus/run.py                          everything, each file as drawn, turned and shuffled; 30 min on 4 cores
python3 tests/corpus/run.py --as drawn               the files as they are, 15 min
python3 tests/corpus/run.py --only vessels/ nozzle   families or cases by a part of their name
python3 tests/corpus/run.py --keep FOLDER            also keeps file, job and log of each failure
python3 tests/corpus/run.py --hex --as drawn         asks for hexahedra in every solid that says how they could fill it
python3 tests/corpus/run.py --mostly --as drawn      asks for hexahedra in rows, with other elements where they don't fit, in every solid
python3 tests/corpus/run.py --auto --as drawn        leaves the choice of elements and joints to the planner, for all solids that tetrahedra can fill
python3 tests/corpus/planted.py                      breaks good meshes in 61 ways, all of which the judge has to notice
python3 tests/corpus/make.py --check                 whether the files are what makers/ gives
```

`run.py` needs numpy and nothing else. It ends with 0 if every failure is one of those in `open.json`.

## What is in it

| Family | What is hard there |
|---|---|
| polyhedra | needles, blades, flat corners, narrow strips and slits, cavities, sponges, random hulls and blocks |
| prisms | round outlines, holes close to each other or to the rim, cusps, a gear, a spiral, a tube sheet |
| turned | spheres, cones with their tips, tori, thin balls, sectors from 1 to 359 degrees, surfaces without a seam, and shafts, pins, a thermowell and plates with material on an axis |
| freeform | B-spline and NURBS surfaces: waves, twists, a coil, a vase, a sphere with poles, a fold within one face |
| pierced | nozzles from 0.05 to 0.9 of the pipe, leaning, beside the axis and tangential, cross holes; edges that lie on no simple curve |
| rounded | boxes with all edges round, from a hair to nearly a ball |
| vessels | heads, knuckles, flanges, bellows, closed vessels |
| combined | tees, crosses, a manifold, lugs, bosses and pipes on the sides of blocks and rings, and random bodies added to and cut from a block. The CAD kernel of Gmsh combined them, so these show how another program writes STEP |
| thin | solids whose walls become shells: junctions, steps, pads, tubes, balls, cans with baffles |
| frames | members with all profiles, a portal, a ladder, a rack |
| sheets | 2D elements and shells on surfaces that belong to no solid, also a Moebius strip and one behind the axis |
| features | holes, pockets, bosses, fillets, chamfers and split faces to remove, and boxes to sew |
| assemblies | bodies within, beside and through each other, and instances |
| joined | solids that touch and share faces, are tied or become one, also hexahedra beside tetrahedra, and shells and beams that are linked to what they stand on |
| walls | prisms and tubes whose sides are divided into faces that end at different heights: steps, windmills, rectangles by chance |
| dialects | one part written in 24 ways: units, versions, swept and turned surfaces, comments, line ends, flags, order |
| scales | two parts from a micrometre to a kilometre, and up to 10^7 of their size away from the origin |
| settings | one part with every statement of the job file |
| broken | files that have to be refused, and the reasons that would be right |

`cases.json` has a line for each case. `truth` says what is known: volume and area by a formula or an integral, bodies, closed surfaces, vertices
less edges plus faces, walls and their middle area, lengths of members, length of free edges. `runs` has the jobs, each with `expect`: `meshed`,
or `refused` with the reasons that are right, or both where a mesh and a refusal are both honest, and then `why`. `hex` says how hexahedra could
fill a solid: `mapped`, `swept`, `turned`, `blocks`, in a `part` of it, or `no`.

## How a mesh is judged

`solver_file.py` reads the Abaqus file and shares nothing with the engine or meshcheck. A mesh is right if

- volume and area are what is known. Flat shapes have to match but for the grid of the nodes. Round ones may miss what chords that turn by the job's
  `turn` miss, t^2 / 3, and second-order elements t^4 / 60. With 30 degrees that is 9% and 0.13%.
- no element is turned inside out anywhere, folded, or flat to a millionth;
- the boundary is closed, and bodies, cavities and holes are as many as there should be;
- the surfaces of all faces together are the boundary, and groups have the area of what they name;
- walls, sections and members have the right thickness, area and length, and hang together;
- bodies that a job joins hang together through common nodes, ties and links;
- the log's count of elements is true and within 4 times the estimate.

Quality is in the summary and isn't judged, and neither is the time below 300 s for a job.

What it can't see: an edge or corner that was cut off by less than the limit for the volume, a node that lies off its surface by little, or loads
and supports, for which `tests/outside/solve_files.py` is there.

## When a job fails

Look first whether the case is right: work out by hand what it should give. If the engine is wrong, the job goes into `open.json` below its bug,
with the variants that fail. Never change what a case expects to get a pass. When a bug is fixed, `run.py` says which entries have to go.

## A new case

Add it in `makers/`, in the function of its family, and run `make.py`. `step.py` writes the files, `shapes.py` has prisms, turned bodies, polyhedra
and blocks, `splines.py` free forms, and `pierced.py` holes and nozzles. Each of them also gives exact volumes and areas. `make.py --kernel` makes the
family `combined` again, which takes Gmsh; `volumes.py` works out their volumes by itself, since the kernel's own aren't always right.
