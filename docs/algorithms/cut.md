# Cutting solids

Parts a solid along a surface, so that each piece can be swept. Used by `cut` and `cut-corners` in a job. Crate `partition`.

**Input** a solid and a surface: a plane, a cylinder, or the surface of one of the solid's faces, which goes on into the material. **Output** two or
more solids that share the new faces. All other faces and edges keep their surfaces and curves. They are only divided.

## Method

1. **Places on edges.** The distance to the surface changes along a curve by at most the way along it. So a piece of an edge between two places can't
   meet the surface if the distances at both ends add up to more than its length. Other pieces are halved until that holds or the sign changes.
   Bisection then finds the place. An edge whose places are all on the surface lies in it.
2. **Lines on faces.** Where a face crosses the surface, a line starts at each such place and follows both surfaces: a step along the cross
   product of the normals, and then Newton's method back onto both in the plane across the step. Steps get shorter where the line bends, and near
   places where it may end. It ends at another place on the face's loops.
3. **Lines that close within a face** meet no edge. The face's parameters are divided in four as long as the distance at the middle of a part is less
   than its radius. Where the sign changes in a small part and no known line is near, a new one starts.
4. **Parts of the surface.** The lines on it and the edges that lie in it bound its parts (`virtual_topo::cells`). A part is a new face if there is material
   on its side of each line around it. If its lines don't agree on that, one is missing, and the cut is refused.
5. **Only from an edge.** The surface of a face often meets the solid elsewhere too, like the far side of a shell. Then only the parts that touch
   the chosen edges are used, and only their lines divide faces.
6. **Pieces.** Around each edge, faces are sorted by angle. Two neighbours with material between them belong to the same piece, by the sides that they
   turn to each other. A new face has a side in each of two pieces. A hollow that no new face touches belongs to the piece around it.

Lines become true lines, circles or splines within 1e-9 of the solid's size where they fit, so later steps are fast.

## What is refused

| Reason | When |
|---|---|
| `nothing-to-cut` | the surface doesn't go through the solid, or only touches it |
| `not-parted` | the new face has the same piece on both sides, like one cut through a ring |
| `cut-unclear` | the surface touches an edge or a face without crossing it, lines leave a corner in the same direction, or a line can't be followed to its end |

## Cutting at inner corners

A solid whose faces meet nowhere with more than 180 degrees of material is mostly simple. So the cuts to try are those that start at an edge with an inner
corner and go on along one of its two faces, or square to a flat one [1]. `partition::decompose` tries them on one solid after the other, as long as one
can't be swept, and keeps the cut after which most of the solid can be. A circle on the outside of a wall that was an inner corner before a cut is still
a place to cut from, because the inside of the wall needs an edge across from it.

The result is refused as a whole, with the edge that is left, if a piece can't be swept.

## What can go wrong

- A closed line smaller than a 64th of the face can be missed. The new face then runs through a hollow. The checker finds elements that cross there.
- Two surfaces that touch along a line, like a tube on a flat plate, have no safe crossing. That is refused.
- Pieces beside a cut get new vertices on their edges and may no longer be sweepable. That shows in the plan.

## Sources

1. Lu, Gadh, Tautges, *Feature based hex meshing methodology: feature recognition and volume decomposition*, Computer-Aided Design 33 (2001) 221-232.
2. Barnhill, Kersey, *A marching method for parametric surface/surface intersection*, Computer Aided Geometric Design 7 (1990) 257-280.
3. Patrikalakis, Maekawa, Cho, *Shape Interrogation for Computer Aided Design and Manufacturing*, chapter 5 on marching.
