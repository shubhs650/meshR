# Files

## The native mesh file, version 3

Text in ASCII, except that names may be any UTF-8. It is what `meshcheck` reads, so it holds all that a check needs:
the mesh, its tags, its surface, and what the geometry says of volumes and areas.

Items are separated by spaces and line ends. Only a name's line matters as a line. Everything is numbered from 0, in
the order of the file, and elements count through all their sections. Files have to be the same for the same mesh, so
a writer has no choice in how it writes a number: integers have no leading zero or plus sign, and floats are the
shortest text that reads back as the same `f64`, with an exponent, as in `1.5e0`.

```
meshr-mesh 3
frame OX OY OZ STEP             node (i, j, k) is at (OX, OY, OZ) + STEP * (i, j, k); STEP is a power of two
nodes COUNT
I J K                           integers from -2^40 to 2^40
sections COUNT
solid | shell THICKNESS OFFSET | plane-stress THICKNESS | plane-strain THICKNESS | axisymmetric
      | beam DX DY DZ OY OZ PROFILE
regions COUNT
BODY KIND ENTITY MATERIAL SECTION      KIND is body, face, edge or vertex
elements SHAPE COUNT            once for each shape that the mesh has
REGION NODE...                  in the order that crates/mesh_core/src/shape.rs defines
facets COUNT
FACE FRONT BACK CORNERS NODE... FRONT and BACK are bodies or `-`; the nodes turn counterclockwise seen from the front
segments COUNT
EDGE A B                        a side of facets that lies on a CAD edge, each once
points COUNT
VERTEX NODE                     the node at a CAD vertex
measures COUNT
KIND ENTITY VALUE DIFFERENCE ALLOWANCE     a volume, area or length by the geometry, what the mesh should have more
                                because its elements are flat, and how far it may be from the sum of both
groups COUNT
NAME                            on a line of its own
COUNT KIND ENTITY...
end
```

The parts come in this order, and each is there even if it is empty, except for `elements`.

A second-order mesh has facets and segments with corners only. Their middle nodes are those of the elements. Its elements follow the true surface,
so its DIFFERENCE is 0.

Version 1 had no DIFFERENCE, and version 2 had no segments and points. Nothing reads them any more.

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
| `elements SHAPE` | `tet4` or `tet10`. The other shapes are `not-supported` until their phase | `tet10` |
| `limit N` | the most elements | 5000000 |
| `output PATH` | a file to write, as often as there are files. The ending says what: `.inp`, `.vtk` or `.mesh`, the native one | nothing is written |

**Steps** change the model, in their order. Each does all it says or as much as it reports, and never harms a group.

| Statement | Meaning |
|---|---|
| `sew TOLERANCE` | join faces whose edges lie on each other up to the tolerance, and close solids |
| `remove-short-edges LENGTH` | make one vertex of edges up to this length |
| `remove-slivers WIDTH` | take out faces that are nowhere wider |
| `merge-edges DEGREES` | make one edge of those that follow each other with up to this corner |
| `merge-faces TOLERANCE` | make one face of neighbours that lie on one surface up to the tolerance |
| `remove-holes DIAMETER` | holes, pockets and engraved marks with outlines up to this wide |
| `remove-bosses DIAMETER` | bosses and raised marks |
| `remove-fillets RADIUS` | |
| `remove-chamfers WIDTH` | |
| `remove-feature SELECTION` | the holes or bosses to which these faces belong, however large |
| `remove-strips SELECTION` | these fillets or chamfers, all in one |

**Groups** give a name to entities, under which they are in the outputs. `group NAME SELECTION` adds to a group that is there already. A name
starts with a letter and has up to 50 letters, digits, `_` and `-`. Capitals make no difference to a solver, so they can't tell two names apart.

**Selections** start with `bodies`, `faces`, `edges` or `vertices`, and then:

| Selection | What it picks |
|---|---|
| `all` | all of them |
| `3 5 8-12` | by number, as `inspect` and `prepare` list them. Steps change the numbers, and groups keep up with them. So name groups first |
| `named TEXT` | those with this name in the STEP file |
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
