# Files for solvers and viewers

Code: `crates/io/src/{abaqus,vtk}.rs` writes, and `crates/meshcheck/src/abaqus.rs` reads the Abaqus file back. They share no code.

`meshcheck` judges our native file, and a solver gets another one. A wrong node order there would spoil a good mesh silently. So
`meshcheck MESH INPUT` accepts the native file first, and then says whether the Abaqus file holds exactly the same mesh.

## Node order

Our order (`crates/mesh_core/src/shape.rs`) has the corners first, and then the middles in the order of the edges. For every solid shape
that is the order of Abaqus, CalculiX and VTK, so the writers don't reorder anything. Looked up on 2026-12-23:

- The figures of C3D10, C3D15 and C3D20, and the list of face numbers under "Facial distributed loading", in the
  [CalculiX manual](https://www.dhondt.de), version 2.11, as Debian's package `calculix-ccx-doc` has it.
- VTK 9.7.3, whose own classes say which nodes are on each edge of a cell. `tests/outside/vtk_read.py` asks them again in every run.

| Shape | Abaqus | VTK |
|---|---|---|
| tet4, tet10 | C3D4, C3D10 | 10, 24 |
| pyramid5 | C3D5; for CalculiX C3D8 with the top at all four upper corners | 14 |
| wedge6, wedge15 | C3D6, C3D15 | 13, 26 |
| hex8, hex20 | C3D8, C3D20R | 12, 25 |
| tri3, quad4, quad8 | shells S3, S4, S8R; 2D elements CPS3, CPS4, CPS8, and CPE and CAX alike | 5, 9, 23 |
| tri6 | STRI65, which CalculiX calls S6; CPS6, CPE6, CAX6 | 22 |
| line2 | B31, T3D2 | 3 |
| line3 | B32, T3D3, **with the middle node second**; B32R in CalculiX for pipes and boxes | 21 |

**hex20 is C3D20R**, with reduced integration, in both dialects. The CalculiX manual (section 6.2.5) calls it the one element to take if you may take
only one, and it was two times closer to the exact stress than C3D20 below. C3D8 is stiff in bending. C3D8I bends better, has the same nodes, and may be written
in its place by hand.

## Sections

Each region has its section in the file, with the name of its material. What the material is, the user says.

| Section | Keyword | Abaqus | CalculiX |
|---|---|---|---|
| shell | `*SHELL SECTION` | thickness, OFFSET in thicknesses from the middle to the nodes | the same |
| circle | `*BEAM SECTION`, CIRC | radius | two diameters, and quadratic elements only |
| pipe | PIPE | outer radius, wall | the same, B32R only |
| box | BOX | width, height, four walls | the same, B32R only |
| rectangle | RECT | width, height | the same |
| i | I | from the lower edge to the nodes, height, lower and upper width, their thicknesses, web | none |
| path | ARBITRARY | number of walls, first point, then the end and thickness of each | none |
| offset of a beam | | only in I and ARBITRARY | OFFSET1 and OFFSET2, from the middle to the nodes, in parts of the outline |
| truss, 2D elements, solids | `*SOLID SECTION` | area, thickness, nothing | the same |

What a solver doesn't have is `not-supported`, and so is a file for it. From the CalculiX manual, what version 2.21 said when it read our
files, and Abaqus's [`*BEAM SECTION`](https://ceae-server.colorado.edu/v2016/books/key/ch02abk06.html) and
[beam section library](https://ceae-server.colorado.edu/v2016/books/usb/pt06ch29s03abm01.html).

## Ties, links, springs and masses

| Ours | Abaqus | CalculiX |
|---|---|---|
| tie k | `*TIE, NAME=TIE_k` between the surfaces `S_TIE_k_FIRST` and `S_TIE_k_SECOND` | the same |
| rigid link k from a node in no element to faces of solids | `*COUPLING` and `*KINEMATIC` on `S_LINK_k` | the same |
| rigid link from a node of a beam or shell | the same, with directions 1 to 3 for nodes of solids and 1 to 6 for others | stiff beams B31 in the sets `E_LINK_j`, of the material `MESHR_LINK` |
| distributing link | `*DISTRIBUTING` | the same from a node in no element, else `not-supported` |
| spring k in direction d | SPRING1 to the ground or SPRING2 between nodes, `E_SPRING_k_d` | the same |
| mass k | MASS, `E_MASS_k` | the same |

**Why CalculiX gets beams for links.** Version 2.21 was tried on a solid bar that goes on as a beam or shell (100 by 20 by 10, and 200 more). `*COUPLING` with
`*KINEMATIC`, `*RIGID BODY` with the beam's node as its reference, and `*EQUATION` with the beam's rotations all solve without a warning, and the beam swings freely at the joint: the manual
says that rotations of a node are those of the elements that CalculiX makes of the beam, and these keywords hold something else. Beams from the beam's node to the solid's nodes do join them.
Each is half as thick as it is long, up to rounding to a power of two. A held node in the same place as the one that holds it, up to a thousandth of the longest beam, gets
`*EQUATION` for its three displacements.

Give `MESHR_LINK` 1000 times the modulus of the parts it joins and next to no density. It isn't written as a value, since the file has no materials.

**The tolerance of a tie** in the file is ours and twice what the middle nodes of the second side bulge. CalculiX measures from flat triangles through the nodes there, as we saw, and Abaqus' manual doesn't say from what. CalculiX
warns of a node that it finds too far away, and then solves with that node hanging free. The checker has seen that all nodes are near enough, so nothing is tied by mistake.

**Solvers move the tied nodes onto the second side** (`ADJUST`, on by default in both, as [Abaqus' page on `*TIE`](https://ceae-server.colorado.edu/v2016/books/key/ch19abk06.html) says). Without that a turning part would strain at every node that is a bit off, and small gaps come with every round
face. So the mesh that is solved differs there from the one that was checked, by up to the tolerance.

**What a file can't have**: a link with held nodes of solids and of shells at once; in CalculiX a mass or spring at a node with a distributing link, which it ignores without a word, and two turning nodes in
one place.

## The Abaqus file

It holds the mesh, its sections and names for its parts:

| Name | What |
|---|---|
| `E_REGION_r` | the elements of a region, which share body, CAD face or edge, material and section |
| `E_BODY_b`, `E_FACE_f`, `E_EDGE_e` | the elements of a body, the shells on a CAD face, the beams on a CAD edge |
| `N_FACE_f` | the nodes on a CAD face, with middles |
| `N_EDGE_e` | the nodes on a CAD edge, for shells, beams and 2D elements. Edges of solids have none |
| `S_FACE_f` | the element faces on a CAD face, for pressure and contact. Between two bodies they belong to the one behind the face. For a shell it is the side SPOS, which its normal points to |
| `S_BACK_f` | the other side of a shell, SNEG |
| `S_EDGE_e` | the sides of 2D elements on a CAD edge |
| `S_TIE_k_FIRST`, `S_TIE_k_SECOND`, `S_LINK_k`, `N_LINK_k`, `E_LINK_j`, `E_SPRING_k_d`, `E_MASS_k` | see above. The elements among them have numbers after all others |
| the name of a group | the elements of its bodies, shells and beams as a set, the nodes on its faces, edges and vertices as another, and the element faces on its faces as a surface |

Define the materials that the first lines name, include the file, and add supports and loads. CalculiX has to know a material before a section
names it. Node n and element e of the native file, counted from 0, are n + 1 and e + 1. The heading says for which solver the file is.

**Names of groups** have to be the same thing everywhere, so `bad-name` refuses what a solver would change or mix up: other characters than
letters, digits, `_` and `-`, more than 50 of them, two names that differ in capitals only, and names that start like the ones above.

**Limits.** Abaqus takes [256 characters in a line, 80 in a name and nine digits in an
integer](https://ceae-server.colorado.edu/v2016/books/usb/pt01ch01s02aus01.html), and up to
[16 integers and 80 characters in an element's line](https://abaqus-docs.mit.edu/2017/English/SIMACAEKEYRefMap/simakey-r-element.htm).
**CalculiX reads 20 characters of a number and drops the rest without a word**: version 2.21 took `0.1000000000000000000000001e1` for 0.1.
It also knows no keyword that goes on in the next line. So keywords stay in one line, numbers have at
most 20 characters, and lines at most 80, except for keywords and the sizes of a section, of which a box or an I has up to seven.

**Coordinates** are the shortest text that reads back as the same `f64`, if that has at most 20 characters. If not, they have as many digits
as fit. The rest has to be under a quarter of a grid step, so that every node can only be its own grid point. If it isn't, there is no file, but
`number-too-long`.

## The VTK file

Legacy text format, version 3.0, with body, region, material and section of each element, and for each group whether a node is in it. It is
for looking at, and `meshcheck` doesn't read it. [Format](https://docs.vtk.org/en/latest/vtk_file_formats/vtk_legacy_file_format.html).

## What is checked

`meshcheck` compares every coordinate, every element with its type and node order, and every set and surface. What it doesn't know is
refused, so nothing in the file goes unread. Its tables of faces and edges are its own.

## In other programs

`tools/rt outside` lets VTK 9.7.3 and CalculiX 2.21 read our files. It takes 37 s. On 2026-12-23:

- **VTK** finds the node counts, bodies and volumes that we state, and `vtkCellValidator` finds nothing wrong with any cell.
- **Named surfaces.** CalculiX's own centre and normal of all 30 faces of six shapes agree with the nodes of our CAD faces.
- **Patch test.** The same pressure on all faces has to give this stress everywhere. For elements with straight sides it does, to 2e-12, also in
  a mesh of 21,767 tetrahedra for the nozzle. Curved C3D10 are up to 0.7% off, since four integration points aren't exact for them.
- **Pressure inside**, against the exact solutions in sections 4.1.4 (sphere) and 4.1.9 (cylinder) of
  [A. F. Bower, Applied Mechanics of Solids](https://solidmechanics.org/Text/Chapter4_1/Chapter4_1.php). The errors are the root mean square of
  the stress at all integration points, over the largest stress:

| Body | Elements | Size | Error | Half the size | Factor | Theory |
|---|---|---|---|---|---|---|
| Cylinder, radii 1 and 2 | C3D4 | 0.3 | 12.3% | 6.6% | 1.9 | 2 |
| Sphere, radii 1 and 2 | C3D4 | 0.3 | 17.8% | 8.4% | 2.1 | 2 |
| Cylinder, radii 1 and 2 | C3D10 | 0.4 | 1.32% | 0.41% | 3.2 | 4 |
| Sphere, radii 1 and 2 | C3D10 | 0.6 | 4.46% | 1.39% | 3.2 | 4 |

The test wants a factor of at least 1.7 and 3. For the cylinder with C3D10 it rises with smaller elements, to 3.7 from 0.2 to 0.1.

| Body with a wall of a tenth | Elements | One through the wall | Error | Worst point |
|---|---|---|---|---|
| Cylinder, radii 1 and 1.1 | C3D10 | 9,300 | 0.23% | 0.65% |
| Sphere, radii 0.9 and 1 | C3D10 | 8,700 | 0.36% | 0.99% |
| Cylinder, radii 1 and 1.1 | C3D4 | 9,300 | 7.8% | 17% |
| Sphere, radii 0.9 and 1 | C3D4 | 8,700 | 11.3% | 23% |

**Hexahedra and wedges**, on 2026-12-24, from `samples::bricks`. The patch test is exact for C3D8, C3D20R and C3D15 in a crooked block, to 2e-10. C3D6 is 2% off there,
since CalculiX has two integration points in it, and exact if its sides are flat. Under pressure:

| Pipe | Elements | Through the wall | Error | Twice as many | Factor | Theory |
|---|---|---|---|---|---|---|
| Radii 0.5 and 1 | C3D8 and C3D6 | 4 | 11.7% | 6.3% | 1.9 | 2 |
| Radii 0.5 and 1 | C3D20R and C3D15 | 4 | 0.49% | 0.14% | 3.6 | 4 |
| Radii 1 and 1.1 | C3D8, 32 around | 1 | 4.3% | | | |
| Radii 1 and 1.1 | C3D20R, 16 around | 1 | 0.004% | | | |

The last row has 32 elements, where C3D10 above needs 9,300 for 0.23%.

**So first-order tetrahedra are a poor choice for vessel walls**: their flat sides bend a thin wall. The planner has to say so.

**Shells, beams and 2D elements**, on 2026-12-24 (`tests/outside/solve_thin.py`, meshes from `programs/write_benchmark.rs`). The paper is R. H.
MacNeal and R. L. Harder, *A proposed standard set of problems to test finite element accuracy*, Finite Elements in Analysis and Design 1
(1985), pages 3 to 20.

| Test | What it would show | Result |
|---|---|---|
| Patch of five uneven cells, stretched | node order of S3, S6, S8R | stress exact to 2.5e-7 |
| Strip that is half on its middle and half on its upper side, pulled | sign of OFFSET | S4, S6, S8R within 0.1% of theory |
| The same, pressed on `S_FACE_0` and `S_BACK_1` | which side is which | within 0.1% |
| Scordelis-Lo roof, 32 by 32 | curved shells | S4 0.994, S6 0.997, S8R 0.998 of the paper's 0.3024 |
| Half sphere with a hole, 64 by 16 | thin shells that only bend | S8R 0.997 of the paper's 0.0940 |
| Straight bars of five profiles, bent both ways | sizes and axes of sections | 0.97 to 0.99 of beam theory |
| Bar that is half beside its nodes, pulled | sign of OFFSET2 | exact |
| Curved and twisted beam | axes that change along the way | 0.95 to 1.01 of the paper's |
| Portal frame with an arch and a brace, of pipes | joints | within 0.72% of our own stiffness method |
| Plate, slice and ring of 2D elements | CPS, CPE, CAX and `S_EDGE_e` | stress exact, ring within 0.1% |

**Which shells to use in CalculiX.** It makes solids of shells, so S3 becomes a wedge that is several times too stiff in bending: 0.20 of the roof's
deflection with 2048 of them. S4 needs cells that are nearly parallelograms, since it fails the patch test of the paper by 38%, and S6 needs many.
S8R is right with few elements, unless they are more than about 100 times as wide as thick. The planner has to say so.

**Mixed and joined meshes**, on 2026-12-24 (`tests/outside/solve_joined.py`, meshes from `programs/write_joined.rs`).

| Test | What it would show | Result |
|---|---|---|
| Crooked block of pyramids, and of hexahedra, pyramids and tetrahedra, stretched | that a pyramid may be a folded C3D8 | stress exact to 3e-7, the digits of the output |
| The same under pressure on all sides | the names of a folded one's sides | exact |
| Bar of 10 by 2 by 2, half hexahedra and half tetrahedra, bent | interfaces with pyramids | 0.83 and 0.94 of theory with 2 and 4 elements across; hexahedra alone 0.86 and 0.95 |
| Pipe of radii 1 and 2 in two layers that are tied, the finer one first, pressed inside | ties on round faces | second order within 0.03%, first order within 3.7% and 0.9% |
| The same with the coarser one first | which side should follow | second order 3.9% and 1.6% off |
| Block on a block, tied, pulled | ties of other shapes | grows by 0.2% to 1.1% too much |
| Bar of 1 by 0.2 by 5 that goes on as a beam or shell, pulled and bent both ways | links | within 1.8% of theory, also 0.1 in front of the solid |
| Mass and spring at a node above a block | masses, springs, a link to faces | reactions are the weight |

**A stress right beside a tie is wrong**, by 18% for hexahedra on hexahedra and by up to 54% for others, and smaller elements don't help there: a tie moves the nodes of one side only and doesn't balance the
stress on each element. The displacements are fine. So bodies should share faces where one reads stresses, and a tie belongs a wall's thickness or two away from there.

**Whole vessels**, on 2026-12-24 (`tests/outside/whole_files.py`), from STEP files of 13, 22 and 1 solids. Each is held at its lowest nodes and carries its weight, and then a pressure inside.

| Vessel | Elements | The supports hold, of the weight in the file | Under pressure |
|---|---|---|---|
| `w01_on_legs`: S8R and S6, B32R, C3D20R, C3D15, C3D10 | 68,462 | 100.08% | the supports hold 0.26% of what presses on a head, where 0 is right. Force around the shell -0.86% on average and -2.5% at worst, along it +0.11% |
| `w02_on_saddles`: S8R and S6 | 1,494 | 100.76% | |
| `w03_with_zone`: C3D10 linked to S8R | 65,503 | 100.00% | grows by 100.21% of Lame's solution. Force around the shell -0.21% on average and -2.1% at worst |
| the same, C3D10 tied to C3D20R | 67,170 | 100.00% | grows by 99.97% |
| the same, C3D4 with pyramids to C3D8 | 70,285 | 99.99% | grows by 99.93%, and by 101.5% with elements twice as large |

Walls that meet have the joint twice, which makes the drum on saddles 0.76% too heavy.

**CalculiX's reactions can't be trusted at beams and shells.** For one fixed bar of B32R that is pulled by 1000 and pushed aside by 100, it prints 932 to 1038 for the pull by its section, and 111 to 599 in the third direction,
where nothing acts. The test lets each held node stand on a short stiff beam on springs instead, and reads how far those give way.
