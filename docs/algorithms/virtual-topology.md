# Merging and splitting faces and edges

Code: `crates/virtual_topo`, on drafts of `crates/geom_model`. The idea, that editing changes only which
faces and edges there are and leaves the surfaces alone, is that of A. Sheffer, M. Bercovier, T. Blacker and J. Clements, "Virtual Topology
Operators for Meshing", International Journal of Computational Geometry and Applications 10(3), 309-331, 2000
([record](https://cris.huji.ac.il/en/publications/virtual-topology-operators-for-meshing/)). The rules below are our own.

## Drafts

A `Model` never changes. `Model::draft` gives a `Draft` in which everything may, and `Draft::finish` makes a model of it again:

1. Faces that no body uses, edges that no such face uses and vertices that nothing uses are dropped. A closed edge keeps a vertex only
   if something else needs it.
2. Faces and edges that changed are measured again, with the same checks as after an import (`step-import.md`). The others keep what was
   measured.
3. Each entity of the new model knows which ones of the old model it stands for (`Origins`). Groups and reports follow that.
4. Solids that aren't closed come back as faults, and nothing may mesh them.

`Draft::settle` does only step 2, so that a single change can be checked at once.

## Operations

Each refuses before it changes anything, with `not-joinable` and the place.

**Two edges become one** at a vertex where nothing else ends, if they turn there by no more than a given angle. The new curve is a chain
of both, or a single line or circle again if both are parts of one. The curves stay as they are, so the shape doesn't change.

**An edge is cut** at a parameter, by a new vertex or by one that is near. A closed edge first gets a start there.

**Two faces become one** if they have an edge in common, the same bodies on their sides, and one's surface holds the other one: the
furthest of the other's edges and of 144 places within it is no more than a tolerance away. The surface of the larger face stays, and the
distance is reported. At the common edges the normals have to look the same way, or else one part folds back over the other. The
common edges are taken out of the loops, as a seam is on import. A tip that was a vertex at such an edge stays as an inner point.

**A face is cut** along the line between two vertices that is straight in the parameters of its surface. Of the ways around a closed surface
the shortest counts, or one that goes around some more turns. The way has to be inside the face, away from all edges, which 63 places on it
tell. If both vertices are on one loop, two faces come of it, and other loops and inner points go to the side on which they are. If they
are on two loops, these become one, with the cut on both sides, and a second cut parts the face.

## Curves that surfaces define

`geom_shape::Crossing` is the curve in which two surfaces meet, and `Straight` a line that is straight in the parameters of one. A
crossing has a guide, a curve that runs beside it. Its point at t is where both surfaces meet the plane across the guide at t, found by
Newton's method from the guide's point. The derivative follows from the same three planes, and the second one from differences.
`Crossing::holds` looks whether the surfaces meet all along it.

## What can go wrong

- A crossing between the places at which a face's distance from a surface is taken isn't seen. The mesher's own check, that every node is on
  its surface, still is.
- A cut is straight in parameters, which on a B-spline surface may be far from the shortest way.
