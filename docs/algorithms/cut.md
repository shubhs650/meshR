# Cutting solids

Parts a solid along a surface, so that each piece can be swept. Used by `cut` and `cut-corners` in a job. Crate `partition`.

**Input** a solid and a surface: a plane, a cylinder, or the surface of one of the solid's faces, which goes on into the material. Faces of straight lines between edges are put in without following a surface ([cut-from.md](cut-from.md)). **Output** two or
more solids that share the new faces. All other faces and edges keep their surfaces and curves. They are only divided.

## Method

1. **Places on edges.** The distance to the surface changes along a curve by at most the way along it. So a piece of an edge between two places can't
   meet the surface if the distances at both ends add up to more than its length. Other pieces are halved until that holds or the sign changes.
   Bisection then finds the place. If the sign changes although both distances are more than the length, the piece passes the end of a surface or the tip of a cone, and there is no place. An edge whose places are all on the surface lies in it.
2. **Lines on faces.** Where a face crosses the surface, a line starts at each such place and follows both surfaces: a step along the cross
   product of the normals, and then Newton's method back onto both in the plane across the step. Steps get shorter where the line bends, and near
   places where it may end. It ends at another place on the face's loops.
3. **Lines that close within a face** meet no edge. The face's parameters are divided in four as long as the distance at the middle of a part is less
   than its radius. Where the sign changes in a small part and no known line is near, a new one starts. On a face that closes on itself, the parts begin at
   an odd place of the period: a plane through the middle of a ring meets it exactly where its parameters are round, and there no sign would change.
4. **Parts of the surface.** The lines on it and the edges that lie in it bound its parts (`virtual_topo::cells`). A part is a new face if there is material
   on its side of each line around it. If its lines don't agree on that, one is missing, and the cut is refused.
5. **Only from an edge.** The surface of a face often meets the solid elsewhere too, like the far side of a shell. Then only the parts that touch
   the chosen edges are used, and only their lines divide faces.
6. **Pieces.** Around each edge, faces are sorted by angle. Two neighbours with material between them belong to the same piece, by the sides that they
   turn to each other. A new face has a side in each of two pieces. A hollow that no new face touches belongs to the piece around it.

Lines become true lines, circles or splines within 1e-9 of the solid's size where they fit, so later steps are fast. An edge that is farther from the surface
than it is long is looked at once.

## What is refused

| Reason | When |
|---|---|
| `nothing-to-cut` | the surface doesn't go through the solid, or only touches it |
| `not-parted` | the new face has the same piece on both sides, like one cut through a ring |
| `cut-unclear` | the surface touches an edge or a face without crossing it, an edge jumps over it, lines leave a corner in the same direction, or a line can't be followed to its end |

## Cutting at inner corners

A solid whose faces meet nowhere with more than 180 degrees of material is mostly simple. So the cuts to try are those that start at an edge with an inner
corner and go on along one of its two faces, or square to a flat one [1]. The surfaces to try from such an edge are

- those of its two faces,
- the plane, cylinder or cone that is square to one of them there, like the one around a nozzle's pipe,
- the plane in which the edge lies, if it bends, as where a pipe meets another one at 90 degrees,
- the cone to a circle around the same axis, so that a cut can end at the edge of a pad,
- the surface of straight lines from an edge that isn't plain to the one across the wall, or from such an edge straight down through the wall ([cut-from.md](cut-from.md)),

and, for a ring that has no end to start a sweep from, planes through its axis. A circle on the outside of a wall that was an inner corner before a cut is
still a place to cut from, because the inside of the wall needs an edge across from it.

First, vertices at which edges go straight on are taken out, since nothing is across from them. Two edges may turn by 1 degree there, and by 5 if neither is a
straight line: the arcs of one hole in a file are often curves that are only near its circle.

The sides of a pipe, a boss or a pocket that isn't round are one more thing to try, all of them in one cut ([cut-around.md](cut-around.md)). Where no cut helps, a piece may only lack a vertex across from one that it has, and gets it ([across.md](across.md)), or a round end
may need an edge around it ([wrap.md](wrap.md)).

`partition::decompose` judges a solid by its strain ([sweep.md](sweep.md)): none if it can't be swept, and up to 1 if it is good enough. It takes the first
solid that isn't, tries all surfaces, and keeps the cut that leaves the least: first the volume of what can't be swept or only badly, then the number of
inner corners. For the first cut the three best are gone on from.

**Few pieces.** Once a solid can be swept, though some of its elements would be bad, more cuts can make things worse. Two rules hold them back. A cut of such a solid counts only if it leaves less volume with bad elements, and the worst new piece has at least 5% less strain (`LESS`) than the solid had. Between two ways to cut everything into pieces that can be
swept, the one with more pieces has to leave less than half (`GAIN`) of the other one's volume with bad elements. Without them, a branch that leans by 60 degrees and is 0.8 times as wide as its pipe came out in 9 thin pieces with a least scaled Jacobian of 0.12. Now there are 2, and it is 0.36.
The one with fewer pieces is also taken if the other one leads to more than twice as many elements (`MANY`), by the estimate that a plan gives: a branch at 45 degrees, 0.7 times as wide as its pipe, had 5 pieces with 5,209 elements and 0.36, where 2 pieces have 691 and 0.55.

**Small cuts first.** The cut that leaves the least may be a large one that leads nowhere. On a valve body, a hollow ball with three flanged pipes, it goes along the outside of the ball, and what it leaves between that and the bores can't be swept, whatever follows. If none of the
three best first cuts leads to an end, the search takes small ones: of all cuts that free something, so that it can be swept, the one with the least new area for the volume that it frees to the power of 2/3, which has no unit. It does so again until no cut frees anything, and then goes on as always.
The three flanges come off where the pipes end, and the rest can be swept from the ball's outside to its inside. The area alone would be a worse measure: it takes slices off the pipes too, and leaves slivers of a smaller valve that can't be swept.

**Pieces that fit each other.** Two pieces that are swept past the face between them have to agree on its four corners, and each may be fine alone while they don't. So a search that has cut everything asks once more whether all solids of the model fit each other. If not, small cuts don't count, and
sides with uneven steps get their turn. If that finds nothing else, the pieces stay, and the refusal names both of them and the face.

**Measured, not guessed.** The strain says nothing of what sliding nodes ([sweep.md](sweep.md)) can still mend. Of two wide branches, one has a strain of 1.24 when it is cut from edge to edge and 1.13 when it is cut straight through the wall, and scaled Jacobians of 0.46 and 0.37. So if elements may be bad in the
end that the search chose, it is meshed, and so are up to three others at which the search ended with pieces that can all be swept, those with the least volume with bad elements first. The checker measures them, and another end is taken if its worst corner is better by 0.05, or if the mesher refuses the chosen one. That
isn't done for more than 10,000 elements, and not with ends that lead to twice as many as the chosen one. The solids are meshed alone for this, with hexahedra and wedges of first order.

**Layers.** What single cuts can't solve is cut into layers with the same lines on both ends ([layers.md](layers.md)): the whole solid, and also the pieces
that are left over. The better of the two is gone on from. Layers come before the search if its first cut alone would take a twentieth of all the work.

**Planes between features.** A plate with holes from one side and others through its edge has no inner corner that helps, but a plane between the two kinds
makes a piece for each. For each direction of a flat face, the faces that aren't flat are put in order along it. Between two neighbours that don't have the
same axis, the plane halfway is one to try. These come after the layers, and the pieces are then cut like a whole solid is.

**Which end of the search counts.** A cut that leaves the smallest volume that can't be swept or only badly is gone on from. In the end another thing comes first: if hexahedra have to fill everything, an end where every piece can be swept, though some badly, is better than one
where a small piece can't. With `hex8 tet4` the small piece gets tetrahedra, and the smallest volume counts to the end.
If everything else ends with something left, the search goes on once more, from layers of the whole solid. They had left more than the best cuts did, but those may be a dead end. A test has stairs of three steps where that is so, and on `00008601` of ABC nothing else helps.

**Holes across round bars.** A pin with a hole across it has no flat side where layers along the hole could end. Four planes make one: two along the bar and two square to it, each halfway between the hole and the bar's side, but from 0.5 to 0.87 of its radius from its axis. The block
between them is swept along the hole, from one part of the round side to the other, with corners of 120 to 150 degrees there. What is left is a bar again, or the part of one beside a plane, and is swept along the bar. The hole may lean by up to 45 degrees. One that comes closer than those planes, or one of
two holes whose blocks overlap, stays as it is or ends in elements that the checker refuses.

**Rings as a last resort.** If a piece still can't be swept in the end, and all its edges close or go around one axis in arcs, it is halved by a plane through its axis. Its halves are
swept around, whatever their section looks like, as with the foot of a forged skirt ring. That comes last because a section that is meshed freely is less
regular than layers through a wall. The ends of the halves then lie on the faces of the solids beside it, so one of these that can't be swept any more is tried
with the same plane first. For this last part the search gets its work once more.

**Blocks after that.** A piece that has no direction to be swept in, such as a tetrahedron where three chamfers meet, isn't helped by one more cut. It gets a block at each of its corners ([blocks.md](blocks.md)), and planes at the edges of small faces at a corner
of the solid make such pieces out of a block whose edges are all rounded or chamfered.

**Work.** Tries are measured roughly, by areas and volumes to a few digits, and only the result exactly. The search stops after 200 cuts, or when the
solids that it tried to cut had 20,000 faces together. It gets as much again for each of the parts after the first: layers, planes between features, and the last
resort. Solids that share no face don't matter to each other, so each group of joined ones has a search of its own, with as much work as if it were alone. The count is the same on every machine, so a result never depends on the time. With plain faces that is several minutes at most. A cut through a
B-spline surface with thousands of points takes seconds, so a model full of these can take much longer, and `meshr --time` puts an end to it.

**What is kept.** After a cut most pieces are the same as before it, and the same surfaces are tried on them again. So the search keeps where each surface meets each piece, and what each piece lacks across from its
vertices and lines. A piece is known by the cuts that led to it. Its faces, edges and vertices have other numbers in each draft, so what is kept speaks of the first face of the piece, or the third, and it is used only if the piece has the same edges on the same faces in the same order, with ends, middles and ranges that
are the same to the last bit. Otherwise it is worked out again, so nothing but time depends on it. `parts_test` works everything out a second time, and compares. Two planes meet in one line at most, and that is not looked for: the line runs between places where the plane crosses the face's edges, and if two of these in a row have no line between them, the cut is refused.

**Several tries at once.** Which starts cut a solid is asked for 32 of them at a time (`LOT`), and threads share four lists: which edges each start cuts from, the cuts themselves with what comes out measured, the pieces that nobody has judged yet, and in the end the meshes of the best ends. What is kept only changes between these
lists, on one thread and in the order of the starts, and a piece that several tries lead to is judged as the first of them has it. So the cuts are the same for any number of threads, and the same as one thread found by trying one start after the other. What pieces lack across from their vertices is still asked one after the other.

**Two judges.** All pieces should be swept with flat layers. If some can't be in the end, sides with steps at any height count too ([walls.md](walls.md)): the search goes on from where it ended, and if that isn't enough, it starts all over with this judge and the better end counts. Cuts, layers and edges
around round ends don't depend on the judge, so what came out of them is kept for the second search. A cut that failed isn't tried on the same solid again.

The result is refused as a whole, with the edge that is left, if a piece can't be swept. If the search ran out of work, the refusal says so.

**Partly.** `cut corners partly` keeps the best result that the search found even if some pieces can't be swept, for elements that need no sweep ([combine.md](combine.md)). An end where everything can be swept is still better than one that leaves a small piece, unless its layers lean by more than 1.5 times what is good without a doubt (`DOUBTFUL`). If that frees less than a twentieth of the
volume that couldn't be swept before, nothing is cut. The planner uses it too, with a tenth of the work ([planner.md](planner.md)).

## What can go wrong

- A closed line smaller than a 64th of the face can be missed. The new face then runs through a hollow. The checker finds elements that cross there.
- Two surfaces that touch along a line, like a tube on a flat plate, have no safe crossing. That is refused.
- Pieces beside a cut get new vertices on their edges and may no longer be sweepable. That shows in the plan.

## Sources

1. Lu, Gadh, Tautges, *Feature based hex meshing methodology: feature recognition and volume decomposition*, Computer-Aided Design 33 (2001) 221-232.
2. Barnhill, Kersey, *A marching method for parametric surface/surface intersection*, Computer Aided Geometric Design 7 (1990) 257-280.
3. Patrikalakis, Maekawa, Cho, *Shape Interrogation for Computer Aided Design and Manufacturing*, chapter 5 on marching.
