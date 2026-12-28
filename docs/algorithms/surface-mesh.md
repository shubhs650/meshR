# Triangles on a trimmed face

Code: `crates/mesh_surface`. Input: a skin with nodes on all edges. Output: triangles on each face that use exactly those
segments. Each face is on its own, so faces can't disagree about a shared edge, and the order of faces doesn't matter.

The nodes on edges come from `crates/mesh_line`. A closed edge gets three segments at least. Of several edges between the same two vertices, only the shortest
may be a single segment, and each other one gets two: a crescent whose two arcs are one segment each would be a line, with nothing in it.

The nodes stand at equal steps of the integral of 1 / size along the edge. It is summed in pieces, a sixth of a segment each, by Gauss's rule with two points. That fails across a knot of a spline where the parameter suddenly
runs faster: the speed before the knot counts for what is behind it, and segments came out from a fiftieth to twice as long as wanted. So a piece is halved while the rate at which it wants segments changes by more than a factor
of 2 within it, until it has less than a thousandth of a segment. The rate at the end of one piece is the one at the start of the next, so this costs about nothing where the rate is even.

Such pieces also find each hook of a curve, however short. Free curves in files begin with some that turn by a right angle within a millionth of a millimetre, and the rule for curvature asks for three segments there, whose nodes would be at one place.
So a small size counts only if it holds for more than about a hundredth of the size beside it: going along the edge from a place with size S, sizes fall by no more than 100 times the way, from both sides, and the lower of both bounds holds. Beyond its ends
an edge goes on as its mirror image. A segment that goes past a hook is off by less than a hundredth of its length, where a turn of 30 degrees leaves it off by 6%. Sizes of the field fall by 0.3 of the way, so this never touches them.

## 1. A triangulation in parameters

The face's u and v become integers of up to 2^36, scaled so that a step has about the same length in both. `exact` decides
everything here.

A periodic parameter closes on itself: each triangle keeps the places of its three corners in its own copy of the plane,
and at each side one knows by how many periods the neighbour's copy is shifted. So there is no seam, no copy of the
boundary and nothing to glue. It starts from a grid of helper nodes around the whole range: 8 columns in a periodic
direction, where the last is next to the first, and one otherwise. The grid is shifted so that its lines stay as far as possible from
the nodes of loops, which like to be where an angle is a round one.

- **Nodes** of the loops go in one by one, each with Lawson's flips to a Delaunay triangulation (Lawson 1977). For four
  points in a plane, `in_sphere` with a fifth point above it says whether one is in the circle of the others.
- **Segments** that are missing come back by flips (Sloan 1993). A segment knows how many steps it goes in u and v, so in a
  periodic face it can't come back around the wrong side.
- **Inside** is what lies left of the loops' segments, and all that connects to it without crossing one. If something is on
  the left of one and the right of another, the loops are wrong, and it is refused. Helper nodes go with the outside.

**Poles.** At a sphere's pole or a cone's tip, one end of the range of v is a single point. The grid stops before it, and
if the face reaches there, a fan of triangles closes the last row. A sphere's pole is a node like any other afterwards.

**Bent triangles.** Triangles between a few nodes on the loops can span a third of a cylinder. The longest side of each
triangle that looks more than 50 degrees away from the surface at a corner is split at its middle in u and v, until there
is none. Triangles with sides more than 3 times as long as wanted have to look along within 12 degrees, because step 2 finds
its way from one to the next, and that works only if they hardly bend. From then on, parameters aren't needed.

**Shortcuts.** A triangle from one rim of a fillet to the other looks away by 45 degrees, which is allowed here. Step 2 may then find no room for a
node in it, since each new triangle with a side from rim to rim would look away by more than 60. So if step 2 leaves an inner side that turns by
more than 60 degrees and is longer than wanted, the face starts again, and such sides are split here too. The result with fewer of them is taken.

**Other maps.** Parameters can be far from the surface's own shape, and then long segments leave no triangle that looks along it. If that happens, the
face is laid flat in other ways, one after another, and the first that works is taken:

- **As seen from a pole**, for a face around or beside one: the way from the pole is the distance and the other parameter the direction. A straight line past
  the pole stays about straight there.
- **On Mercator's map**, for a face around an axis: the parameter along the axis is replaced by one that grows as fast as the other does on the surface.
  So a triangle keeps nearly its shape, also on a ring that is far narrower at its inside than at its outside. This is the known map of a surface of
  revolution that keeps angles (Cardy 2026), summed up at 4096 steps, on average over 8 directions.

**Narrow holes that lean.** Where a thin hole isn't square to its plate, the nodes around its rim lie on a flat wave in u and v, nearly in a row. Delaunay's rule joins
three of them wherever the wave bulges outwards, and such a triangle looks along the hole and not along its surface. Splitting its longest side puts the next node as near to the
rim, and that never ends. If no map above has worked, the face starts again in its parameters, and a triangle lower than a quarter of its longest side gets a node behind that
side, half as far from it as it is long. That node is inside the large circle around the three, so they part. Of 54 holes with 5 to 9 segments around, drawn at 0 to 60 degrees,
23 at 1 to 20 degrees were refused before, and none is now.

**Large triangles** are flipped by what their corners know, so the surface has to be near their sides too. If it is further from the middle of a side
than an arc that turns by 12 degrees at both ends, the side is split. Without that, a triangle in a long tube that leans can cut across the hollow with
three corners that all look right.

Around a narrow cylinder two triangles can share two sides, and a triangle can have the same node twice, in two copies of the
plane. The code must not tell neighbours apart by their number alone.

## 2. Triangles of the right size

On the surface itself, two triangles at a side are flipped if the angles opposite of it add up to more than 180 degrees,
which gives the intrinsic Delaunay triangulation (Bobenko and Springborn 2007). A flip counts only if both new triangles
still look along the surface's normal. If a new one is large, both have to look along it at least as well as the old ones.

Nodes are added from the boundary inwards. A triangle is done if the radius of its circle fits the wanted size. The largest
one that isn't done but has a done one, or the boundary, on one side gets a node over that side, where a triangle of the wanted
size has its tip, or at the centre of its circle if that is closer (Rebay 1993; Chew 1993 for circles on curved surfaces).
The node goes to the nearest point of the true surface. A place within 0.6 of the wanted size of another node, or within 0.3
of the boundary, is no good. If neither place will do, the middle of the longest side is tried. Without the distance to the
boundary, those middles would creep towards a long segment until rounding turns a triangle over.

A sphere has no boundary to start from. So once nothing can go on, each large triangle that is left gets a node at the wanted
distance from one of its corners, and it goes on from there.

**Tips.** Triangles of even shape go around a sharp cone's tip in threes, with sides that turn by 120 degrees however small they are.
Second-order elements can't follow that. So a tip starts with a ring of 8 nodes around it, as far away as makes them the wanted size
apart, and no node goes inside of it or moves in it.

## 3. Better triangles

A few rounds of: move each node towards the centre of the triangles around it, weighted by the density of nodes that the
sizes ask for (Du, Faber, Gunzburger 1999), and back to the surface; flip; take away nodes with three or four neighbours and
those that are too close to another, if the worst triangle around gets better. Nodes on edges never move.

## Refusals

| Reason | When |
|---|---|
| `loops-cross` | two segments cross in parameters, or a node lies on another segment |
| `open-face` | the loops leave the face open, or contradict each other about which side it is on |
| `segments-too-long` | a segment turns so far that no triangle at it looks along the surface |
| `creased-surface` | the surface bends without end somewhere, as where it folds back over itself. Jobs also give this reason if a face could not be meshed and has a ridge of more than 40 degrees inside, that is an edge nobody drew |
| `not-supported` | a loop passes through a pole |

## What it can't do

- Triangles are as good as the segments let them be: a corner of 10 degrees has a triangle of 10 degrees.
- Two faces may cross each other if triangles are large against the distance between them. The volume mesher finds that, and
  the sizes have to prevent it.
- The parameters should not be extremely uneven. The first triangulation stands it, but takes longer.

## Sources

- C. L. Lawson, "Software for C1 Surface Interpolation", in Mathematical Software III, 1977.
- S. W. Sloan, "A fast algorithm for generating constrained Delaunay triangulations", Computers & Structures 47, 1993.
  [record](https://scilit.com/publications/05ce7718e48fd83f3e353db964b80866)
- A. I. Bobenko, B. A. Springborn, "A discrete Laplace-Beltrami operator for simplicial surfaces", 2007.
  [arXiv math/0503219](https://arxiv.org/abs/math/0503219)
- L. P. Chew, "Guaranteed-quality mesh generation for curved surfaces", Symposium on Computational Geometry 1993.
  [paper](https://kogs-www.informatik.uni-hamburg.de/~tchernia/SR_papers/chew93.pdf)
- S. Rebay, "Efficient Unstructured Mesh Generation by Means of Delaunay Triangulation and Bowyer-Watson Algorithm", Journal
  of Computational Physics 106, 1993. [OSTI](https://www.osti.gov/biblio/5152158)
- Q. Du, V. Faber, M. Gunzburger, "Centroidal Voronoi Tessellations: Applications and Algorithms", SIAM Review 41, 1999.
  [paper](https://people.sc.fsu.edu/~mgunzburger/files_papers/gunzburger-cvt-siamreview.pdf)

- J. Cardy, "Conformality in Hawksmoor's Ceiling, Mercator's Projection and the Roman Pantheon", 2026, equation 9 for any surface of revolution.
  [arXiv:2512.22327](https://arxiv.org/abs/2512.22327)

The records were looked up on 2026-12-23, except Lawson's, which is cited from memory. The methods are used from general
knowledge, and no code was read.
