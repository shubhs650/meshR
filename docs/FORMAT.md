# Files

## The native mesh file, version 6

Text in ASCII, except that names may be any UTF-8. It is what `meshcheck` reads, so it holds all that a check needs:
the mesh, its tags, its surface, and what the geometry says of volumes and areas.

Items are separated by spaces and line ends. Only a name's line matters as a line. Everything is numbered from 0, in
the order of the file, and elements count through all their sections. Files have to be the same for the same mesh, so
a writer has no choice in how it writes a number: integers have no leading zero or plus sign, and floats are the
shortest text that reads back as the same `f64`, with an exponent, as in `1.5e0`.

```
meshr-mesh 6
frame OX OY OZ STEP             node (i, j, k) is at (OX, OY, OZ) + STEP * (i, j, k); STEP is a power of two
nodes COUNT
I J K                           integers from -2^40 to 2^40
materials COUNT
NAME                            on a line of its own
sections COUNT
solid | shell THICKNESS OFFSET | plane-stress THICKNESS | plane-strain THICKNESS | axisymmetric | truss AREA
      | beam DX DY DZ O1 O2 PROFILE COUNT SIZE...
regions COUNT
BODY KIND ENTITY MATERIAL SECTION      KIND is body for solids, face for shells and 2D elements, edge for beams
elements SHAPE COUNT            once for each shape that the mesh has: tetrahedra first, then other solids, then shells, 2D elements and beams
REGION NODE...                  in the order that crates/mesh_core/src/shape.rs defines
facets COUNT
FACE FRONT BACK CORNERS NODE... FRONT and BACK are bodies or `-`; the nodes turn counterclockwise seen from the front
segments COUNT
EDGE A B                        a side of facets or shells, or a beam, that lies on a CAD edge, each once; for shells and beams from A
                                to B is along the edge
points COUNT
VERTEX NODE                     the node at a CAD vertex
joints COUNT                    for shells, 2D elements and beams: what the geometry has at each edge that has segments
EDGE COUNT (FACE +|-)...        the faces that meet there, and whether their elements run along the edge; a face that goes on behind
                                the edge is there twice
ties COUNT
TOLERANCE COUNT FACE... COUNT FACE...      nodes on the first faces follow the second ones, from which they are no further than the tolerance
overlaps COUNT
BODY BODY                       solids that may be in the same place and have no nodes in common, the lesser number first
links COUNT
rigid|distributing NODE nodes|faces COUNT ID...     the node holds these, or all nodes on these faces. If it is in no element, it is a point for loads
springs COUNT
NODE NODE|- KX KY KZ            to another node or the ground, with a stiffness in each direction, or 0 for none
masses COUNT
NODE MASS
parts N|-                       how many parts there should be that nothing joins, if the geometry says so
measures COUNT
KIND ENTITY VALUE DIFFERENCE ALLOWANCE     a volume, area or length by the geometry, what the mesh should have more
                                because its elements are flat, and how far it may be from the sum of both
groups COUNT
NAME                            on a line of its own
COUNT KIND ENTITY...            KIND may also be `back`: a face of shells from the side that its normal points away from
end
```

The parts come in this order, and each is there even if it is empty, except for `elements`.

A second-order mesh has facets and segments with corners only. Their middle nodes are those of the elements. Its elements follow the true surface,
so its DIFFERENCE is 0.

**A shell's** OFFSET is how far the surface of its nodes lies from the middle of the wall, along the normal, in thicknesses: 0.5 if the nodes are
on the side that the normal points to.

**A beam's** section has the axis 1 in the direction D, made square to the beam, and the axis 2 is the beam's direction times axis 1. O1 and O2
are how far the middle of the section lies from the nodes, along these axes. Sizes by PROFILE:

| Profile | Sizes |
|---|---|
| circle | radius |
| pipe | outer radius, wall |
| rectangle | width along axis 1, height along axis 2 |
| box | width, height, wall |
| i | height along axis 2, widths of the lower and the upper flange, their thicknesses, web |
| path | an open strip such as an angle or a channel: the first point, and then for each wall its end and its thickness |

All elements are of one order. `pyramid5` goes with the first one only. Shells and beams have no nodes, faces or bodies in common with solids; links join
them. [joined-check.md](algorithms/joined-check.md) has the rules.

Version 1 had no DIFFERENCE, version 2 no segments and points, version 3 no materials, joints and sizes of beams, version 4 no ties, links, springs, masses and
parts, and version 5 no overlaps. Nothing reads them any more.

## The job file, version 1

It says what to mesh and how. Each line is a statement, words are separated by spaces, `"` starts and ends a word with spaces in it, and a
word that starts with `#` begins a comment. Lines are done in their order where that matters: groups and steps. Everything else may stand anywhere,
once.

```
meshr-job 1
geometry vessel.stp             # a STEP file, beside the job file or with a whole path
unit mm                         # of all lengths here and in the outputs: m, cm, mm, um, in or ft. The file's own if there is no such line

group SUPPORT faces on plane 0 0 0  0 0 1
group INSIDE faces on cylinder 0 0 0  0 0 1  490
remove-fillets 3
remove-holes 6

size 25
size 5 edges in group INSIDE
elements tet10
output vessel.inp
output vessel.vtk
```

**Settings**

| Statement | Meaning | Without it |
|---|---|---|
| `geometry PATH` | what to mesh | refused |
| `unit NAME` | the unit of the job and of its outputs | that of the geometry |
| `size S` | how long the elements' edges are where nothing asks for less. It is a goal: since a whole number of them has to fit on a CAD edge, one may be up to a third longer. `1/20` is a part of the model's diagonal | `mesh` refuses |
| `size S SELECTION` | the size of some faces, edges or vertices of the model after all steps, which the rules then leave alone. It may come several times, and the last one counts | |
| `smallest S` | the rules ask for less only where nothing else would be valid | 0 |
| `growth G` | how much the size may grow for each unit of distance | 0.3 |
| `turn DEGREES` | how far a surface may turn along an edge, up to 60 | 30 |
| `through N` | elements through a wall, or 0 to leave walls alone | 1 |
| `across N` | elements across a gap between two loops of a face, or 0 | 1 |
| `elements SHAPE...` | up to one shape for each kind of body, all with middle nodes or all without: `tet4`, `tet10`, `hex8` or `hex20` for solids, `tri3`, `tri6`, `quad4` or `quad8` for sheets, `line2` or `line3` for wires. A body whose kind has no shape in the line is refused. Quadrilaterals leave some triangles where none fit; `quad8 only` refuses instead. Hexahedra fill only solids that can be swept, and all others are refused with a reason. `wedge6` or `wedge15` beside them allows wedges where a net of the ends has triangles. `hex8 tet4` together also fill solids that can't be swept: hexahedra in rows, and wedges, pyramids and tetrahedra where they don't fit. The report says how much of the volume each has. `hex20 tet10` is refused, since no solver has the pyramids between them. `pyramid5` can't be asked for: pyramids come where hexahedra and tetrahedra share a face | `tet10 quad8 line3` |
| `elements SHAPE bodies ...` | other shapes for some solids, as often as needed. All lines have middle nodes, or none has. A solid of hexahedra may share faces with one of tetrahedra only without middle nodes, since no solver has a pyramid with them. Otherwise it has to be tied | |
| `elements auto [first-order]` | each solid gets hexahedra, with wedges beside them, if it can be swept. If not, it gets tetrahedra, or with `first-order` what `hex8 tet4` gives. Sheets get quadrilaterals and wires lines. The output says what each solid got and why. In second order, solids that share faces all get tetrahedra if one of them needs them. `elements SHAPE bodies ...` still counts for its bodies. If hexahedra turn out not to work, the solid gets the next best, and the output says that too | |
| `material NAME` | the name of the material of all that no other line names one for | `MATERIAL` |
| `limit N` | the most elements. With `hex8 tet4` it is also for the tetrahedra out of which the hexahedra are made, which are more than the mesh has in the end | 5000000 |
| `output PATH [SOLVER]` | a file to write, as often as there are files. The ending says what: `.inp`, `.vtk` or `.mesh`, the native one. For `.inp`, SOLVER is `abaqus` or `calculix`, which differ in some shells and beams | nothing is written, and for Abaqus |

**Sections** say what the faces of sheets and the edges of wires stand for. Each has to have one, from here or from `idealise`; what comes later
counts. A body in a selection means its faces or edges.

| Statement | Meaning |
|---|---|
| `shell T [offset X] SELECTION` | shells with the thickness T. The faces lie X thicknesses from the middle of the wall, along their normal: 0.5 if they are its outside, -0.5 if they are its inside |
| `plane-stress T SELECTION` | elements in the plane z = 0 with the thickness T |
| `plane-strain T SELECTION` | the same |
| `axisymmetric SELECTION` | elements in the plane z = 0 that turn around the axis of y, with x as the radius |
| `beam PROFILE SIZE... along X Y Z [offset A B] SELECTION` | beams whose first axis is the direction after `along`. The middle of the section is A and B from the edges along both axes. The profiles are `circle`, `pipe`, `rectangle`, `box` and `i`, with the sizes that the native file has below them. |
| `truss AREA SELECTION` | bars that take no bending |
| `material NAME SELECTION` | what the bodies, faces or edges are made of, by a name. Its values belong in the solver's input |

**Steps** change the model, in their order. Each does all it says or as much as it reports, and never harms a group.

| Statement | Meaning |
|---|---|
| `sew TOLERANCE` | join faces whose edges lie on each other up to the tolerance, and close solids. Vertices may be as far from their edges, and edges from their faces, when the file is read |
| `remove-short-edges LENGTH` | make one vertex of edges up to this length |
| `remove-slivers WIDTH` | take out faces that are nowhere wider |
| `merge-edges DEGREES` | make one edge of those that follow each other with up to this corner |
| `merge-faces TOLERANCE` | make one face of neighbours that lie on one surface up to the tolerance |
| `remove-holes DIAMETER` | holes, pockets and engraved marks with outlines up to this wide, as the diameter of a round one or the side of a square one |
| `remove-bosses DIAMETER` | bosses and raised marks |
| `remove-fillets RADIUS` | |
| `remove-chamfers WIDTH` | |
| `remove-feature SELECTION` | the holes or bosses to which these faces belong, however large |
| `remove-strips SELECTION` | these fillets or chamfers, all in one |
| `cut plane X Y Z  NX NY NZ [SELECTION]` | divide solids along the plane through a point with a normal, so that the pieces share the new faces. Without a selection it means all solids that the plane goes through |
| `cut cylinder X Y Z  AX AY AZ  R [SELECTION]` | the same along a cylinder around an axis |
| `cut along SELECTION` | the same along the surfaces of these faces, which go on into their solids from the faces' own edges |
| `cut around SELECTION` | the same along all sides of a pipe, a boss or a pocket that isn't round, such as a long neck or a square duct. The selection names one of its sides, or two if these close around it in more than one direction |
| `cut from SELECTION to SELECTION` | the same along straight lines across a wall, from the edges of the first selection to those of the second. Edges that follow one another are one row, and each row goes with the nearest one that is across from it. For a nozzle that is nearly as wide as its pipe: from the edge outside, where both meet, to the one inside |
| `cut layers NX NY NZ [SELECTION]` | divide solids at each flat face that is square to a direction, and draw the outline of every pocket, hole and boss on all layers, so that each layer can be swept. For plates, covers and machined blocks |
| `cut corners [SELECTION]` | find cuts at inner corners, or layers, for each solid until all pieces can be swept with elements of the job's `size`, or refuse |
| `cut corners partly [SELECTION]` | the same as far as it goes: some pieces may be left that can't be swept, and the report names their number and part of the volume. For `hex8 tet4`, which fills those with hexahedra in rows and other elements |
| `idealise shells [taper T] [SELECTION]` | make sheets of thin solids, with thickness and offset. Walls may be thinner at one end by a part T of their thickness, or 0.1. Without a selection it means all solids |
| `idealise beams [SELECTION]` | make wires of straight members, with profile, direction and offset, that share a point where they meet. All members of a frame have to come in one such step |
| `overlap cut [within T] [SELECTION] [by SELECTION]` | of each two solids that are in the same place somewhere, the larger one loses what both have, and they share the faces between them. With `by`, the first ones lose what the others have. Lines and corners up to T apart are one, or as `share` takes them |
| `overlap unite [within T] [SELECTION]` | the same, and both become one solid |
| `overlap keep [within T] [SELECTION]` | solids that are in the same place are meshed by themselves, and nothing joins them there. The report and the native file name each pair, and the report says about how much both have and where. Contact between them is up to the solver |
| `overlap keep touching [within T] [SELECTION]` | the same, also for solids that only touch, or for which nobody can say how they meet. So nothing joins any two of them |
| `share [within T] [SELECTION]` | solids that touch get common faces where they do, so that their elements share nodes there. Faces count as touching if they are up to T apart, or as far as the file is exact. Without a selection it means all solids |
| `unite [within T] [SELECTION]` | solids that touch or share faces become one solid, as if they were welded all over their common faces. It has the names of all, and one material. `merge-faces` afterwards takes away the lines between them, which `idealise shells` needs where walls meet |
| `tie [within T] SELECTION to SELECTION` | solids that touch, or some of their faces, keep nodes of their own, and the outputs say that those of one side follow the other. Beside a tie, stresses are wrong by up to a half, and `share` is better where they matter |
| `auto [within T] [SELECTION]` | the planner chooses beams, shells or solid elements for each solid, and joins all that touch, by `share`, `unite`, `idealise` and `link`. The output says why, and shows the lines that would do the same, so that they can be written here instead and changed. How it chooses is in `algorithms/planner.md`. Bodies that touch without being joined need lines of their own. Without a selection it means all solids |

**Joints** hold shells, beams and points to what is beside them in the model after all steps. The nodes on one side then follow a node of the other one.

| Statement | Meaning |
|---|---|
| `link [within T]` | each free edge of a shell and each free end of a beam that rests on faces of another body holds what it stands on, as a stiff plate would. An end rests on a solid if it is on it as far as the file is exact, and on a shell if it is up to half of the wall away, or up to T in both cases |
| `link [within T] SELECTION to SELECTION` | the same for ends of these bodies, or for these edges and vertices, on these bodies or faces |
| `point NAME X Y Z` | a node in no element, which needs a `couple` or a `spring`. It is a group of its name |
| `couple rigid NAME to SELECTION` | the point holds these faces so that they can't change their shape |
| `couple distributing NAME to SELECTION` | the point's loads spread over these faces, which stay free to change their shape. For CalculiX such a point can't have a mass or springs |
| `mass M NAME` | a mass at a point, in the unit of the solver's input |
| `spring KX KY KZ NAME [to NAME]` | a spring from a point to the ground or to another point, with its stiffness along the three axes |

Bodies that touch in a face and aren't united, shared, tied or linked are refused as `touching-bodies`, so that no gap or free face goes unnoticed. That also holds for solids that
touched before they became shells or beams. If they are meant to be apart, the geometry has to
say so.

After `idealise` no step but another `idealise` can follow, since changes would lose what it found.

**Groups** give a name to entities, under which they are in the outputs. `group NAME SELECTION` adds to a group that is there already. A name
starts with a letter and has up to 50 letters, digits, `_` and `-`. Capitals make no difference to a solver, so they can't tell two names apart.

**Selections** start with `bodies`, `faces`, `edges` or `vertices`, and then:

| Selection | What it picks |
|---|---|
| `all` | all of them |
| `3 5 8-12` | by number, as `inspect` and `prepare` list them. Steps change the numbers, and groups keep up with them. So name groups first |
| `named TEXT` | those with this name in the STEP file. If several have it, `inspect` lists them as `TEXT`, `TEXT:2` and so on, and each of these picks one |
| `at X Y Z` | the nearest one. It is refused if that is further away than a thousandth of the model's diagonal, or if another one is less than twice as far |
| `in box X Y Z X Y Z` | those that are wholly between two corners |
| `on plane X Y Z NX NY NZ` | those that lie on the plane through a point with this normal |
| `on cylinder X Y Z DX DY DZ R` | those that lie on the cylinder with this axis and radius |
| `on sphere X Y Z R` | |
| `in group NAME` | those in the group, and the edges and vertices of its faces |

A selection that picks nothing is refused, so a wrong number can't go unnoticed. "On" and "between" are meant up to a millionth of the model's
diagonal, or the gap that the geometry has there if that is more.

`meshr prepare JOB` does the steps and says what each did. `meshr mesh JOB` meshes as well, and writes the outputs only if `meshcheck`
accepts the mesh and finds the same one in the Abaqus file. The same job, geometry and version of meshR give the same bytes.

## Running it

`meshr COMMAND ...`, where the commands are `inspect`, `prepare`, `plan`, `mesh`, `check` and `convert`. Without one, it prints how each is used. It ends with 0 if all went well, 1 if something is
refused, 2 if a command or a file can't be used, and 3 if the checker refuses what the engine made, which is a bug.

These stand before the command. They belong to the machine and not to the model, so a job can't have them. None changes what a run makes.

| Option | Meaning | Without it |
|---|---|---|
| `--threads N` | how many threads may work | as many as there are processors |
| `--time S` | a run that isn't done after S seconds is refused as `out-of-time`, with what it was at | no limit |
| `--memory MB` | a run that needs more is refused as `too-much-memory`, with what it was at | what the machine has free at the start, less a twentieth |

A run that is ended writes no output at all. Once the first output is begun, the limits count no more.
