# Shells and beams that end on other bodies, and points that hold faces

A shell's or beam's node turns, and a solid's doesn't. So a beam that shares a node with a solid swings there, and most solvers don't say so. Here each has nodes of its own, and a **link**
makes the nodes of the other body near the end follow the end's node, as a stiff plate would. The same is done for a beam that ends on a shell, and for the edge of a shell that stands on another
one. Crates `assembly` (`ends.rs`) and `mesh_mixed` (`links.rs`).

## 1. What ends where

**Ends** are the edges of sheets that only one face has, and the vertices of wires that only one edge has. An end rests on a body if it is on some of its faces, up to a distance:

- As far as the model is exact, for the faces of a solid. `idealise` lets walls and members end where the solid ended, so this is 0 for good files.
- Half of the wall more, for a sheet. What stood on the wall ends at its outside, and the sheet is in the middle of it.
- What the user says, if anything.

**A pipe may stand around a hole**, as a tube does at a tube sheet and a branch at its opening. Then its middle is on nothing. It counts as an end if all of its outline, 5% inside, is on faces. If
only a part is, it is no end: a tube that just fits into the hole passes through.

An edge is looked at in 9 places, and each has to be on the faces within their outlines. If only some are, that is `touch-unclear`, since one can't know what is meant.

**All faces under it** are found by looking again, once in each length of the wall's thickness, but at 3,000 places at most. A solid that was cut has many faces, and those between two of the 9 places were missed
at first. The shell wasn't held there: at a tube sheet it hung free on 40 mm in four places. Near a link the elements are as long as the wall is thick, so the nodes of a face that is narrower than that are on its edges, and those belong to the faces beside it too.

**A wall stands on a face** if their normals are at least 30 degrees apart. If not, it goes on along the face or lies on it, as two courses of a shell do that were made into sheets one by one.
What it covers there is too narrow to hold it, so `link` refuses that with `not-supported`. Two walls that go on into each other become one shell if `unite` comes before `idealise`.

An end that rests on something and that no link names is refused as `touching-bodies`, like solids that touch.

## 2. The footprint

What the link holds is what the end covers.

- **A shell's edge** covers a band as wide as its wall. A node X of the other body has a nearest point P on the CAD edge. The shell's normal there is n, its thickness t, and its offset o
  thicknesses. X is in the band if `(X - P) · n` is between `-(o + 1/2) t` and `-(o - 1/2) t`, or at most half of an element beside it.
- **A beam's end** covers the outline of its profile: a circle or a rectangle around the middle of the section, with the beam's offset. The inside of a pipe or a box counts, as if it had a lid.

Each node in a footprint follows the nearest node of the end, and only one.

**Few nodes.** If the other body's elements are larger than the footprint, there may be none in it, or a single row. Along a row the joint would be a hinge. So if the nodes that follow a
side of a shell element, or a beam's end, don't spread over at least half of the footprint, those of the facet under its middle follow too, and then those of the facets under its border.
That makes the joint stiffer than it is, by up to an element, and goes away with smaller ones. The report says how far a held node is from its holder at most.

A single node can turn around what holds it, so it goes to a neighbour that has others, or gets one from the nearest that has more than two.

**Rows across a wall.** A shell doesn't resist turning around its own normal: its elements have no stiffness for that, or next to none. So a node of the edge can go around whatever follows it, if all of
that is at one place beside the node, seen along the normal. This happens where a wall goes on from hexahedra. The solid's nodes are in straight rows through the wall, and unless the shell's nodes are
at the rows, each has one row a bit beside itself. All nodes can go around their rows at once, and the wall slides along itself. We found it with a column whose lowest course is of hexahedra: the shell
above it parted from the solid by 57 mm, and stresses were 5% off.

With tetrahedra the followers of a node are at different places along the edge, and that holds. So, let `m` be how far the followers of a node are from it on the average, with the directions counted, and `s`
how far apart they are at most, both seen along the normal. A node is **steady** if it has at least two followers and `m ≤ 1.5 s`, or if `m` is nothing, since a node at its row can't go around it. The
forces on the followers are then no more than about 1.5 times what the node carries. The nodes of an edge are visited in their order. One that isn't steady takes the nearest follower that makes it steady from a
node up to two further on. That one has to stay steady, or not be steady yet and come later. So each holds parts of two rows. At the end of an edge nothing may be left to take, and the node gives all of its
followers to a neighbour, unless one beside it is steady already, or a node would be left without any follower on its own sides. The end of a shell that stands on another shell isn't changed, since the nodes there turn with it.

**Nodes in one place.** A node of the solid that is exactly where a node of the end is follows that one and is never given to another. Otherwise two nodes would be in one place with nothing that joins them
directly, and the checker refuses that as `coincident-nodes`. It is common where a shell ends on hexahedra of second order, whose middle nodes are in the middle of the wall.

If something is still loose after that, it is `link-too-coarse`: a node of the end without any follower on its own sides, a side where all that follow it and the next sides are within half
of the footprint, or a side where neither its own nodes nor those of the next sides are steady.

**Sizes.** Near a link the mesh gets elements of one wall thickness, or a third of a beam's smaller width. That isn't needed where the footprint reaches from one edge of the faces to another, as
where a wall goes on, since there are nodes on those edges anyway.

## 3. Points

A point with a name is a node in no element. It can hold faces, stiffly or by spreading its loads over them, have a mass, and have springs to the ground or to another point.

## How good it is

`tests/outside/solve_joined.py` compares posts and a plate on a block with the same parts as solids, in CalculiX, two thirds of the way up. On 2026-12-24 the beams moved within 1.4% of the
solids, pushed along both axes and pulled.

A plate 15 times as high as thick, pushed across, with 6 meshes for each choice (how much it moves, of what solids do):

| Elements under the wall, in thicknesses | followers up to 0.25 of an element beside it | 0.35 | 0.5 |
|---|---|---|---|
| 1 | 1.00 to 1.06 | 0.98 to 1.05 | **0.96 to 1.02** |
| 3/4 | 1.01 to 1.13 | 0.99 to 1.06 | 0.98 to 1.04 |
| 1/2 | 0.99 to 1.02 | 0.98 to 1.01 | 0.97 to 1.00 |

So half of an element and one thickness are within 5%, and smaller elements get nearer. A bar that goes on as a beam or shell into a solid is 0.3% to 1.7% off in bending ([PLAN-5.md](../PLAN-5.md)).
Within about one wall thickness of the joint, stresses are wrong in any case: a solid's section doesn't stay plane under pressure or shear, and a stiff one does.

## What it can't do

- A sheet that lies flat on a body, as a pad does, or a beam along a wall.
- An end that overlaps the other body by more than the distances above.

## Sources

- The band and the nearest node are what solvers do for the same purpose, as Abaqus's shell-to-solid coupling. We know that from its documentation only by name, and the rules above are ours.
