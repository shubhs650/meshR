# Hexahedra by sweeping

Code: `crates/mesh_hex`. Input: a model of solids and the wanted sizes. Output: hexahedra, and wedges if they are allowed, in every body; or the
body that can't be swept, with the face or edge in the way.

A body is swept if it looks like a stack of equal layers: a **source** and a **target** that look alike, and **bands** all around that lead from one
to the other. A block, a cylinder wall, a dished head, the ring of a nozzle, a flange with bolt holes and an elbow are all of that kind.
Mapped and revolved bodies are cases of it. White and Tautges (2000) recognise such bodies by the angles at their edges and by faces with four corners,
and this follows their idea.

Where edges end at different heights around the sides, there are no such bands. [walls.md](walls.md) has what is done then. Outlines within a side, as of a round boss that stands on it, are left out at first, and [graft.md](graft.md) says how the mesh gets them.

No method is known that fills every solid with hexahedra. A body that isn't of this kind has to be cut first, or gets tetrahedra.

## 1. Which bodies can be swept

1. **Angles.** At each edge, the angle of material between its two faces, at 9 places. 180 degrees is smooth, less is an outer corner and more
   an inner one.
2. **Ends.** Faces that meet at a smooth edge belong together, as crown and knuckle of a head do. What counts as smooth is tried at 25, 50 and 75
   degrees off a straight way, and each two groups with the same number of faces are tried as source and target. So is each face alone, and each flat face with those around it that look at most 70 degrees away from it, whatever the
   edges between them are: the end of a bar with a chamfer around it is one end. In a body with a cavity, its two
   shells are tried as well.
3. **Bands.** All other faces have to be bands. Those around the source are the first ones, and others follow until the target is reached.
   Each has either two rings, or one loop that runs along what is below, up, along something else, and down again. Holes may
   need other numbers of steps than the outside, as where only one of them has a bevel.
4. **Both ends look alike.** Beginning at the bands, faces and edges of the source and the target are paired until none is left on either side. Loops
   that no band touches, as the circle between crown and knuckle, are paired by their distance.
   Outlines that match don't say that what is within them does: a small disk on a ring and all the rest of the ring's surface have the same outline. So both ends need the same Euler characteristic, faces less edges plus vertices, a band with two rings 0 and one
   with a single loop 1. A face that goes all around its surface both ways, with nothing but holes in it, counts two less than its loops say. `torus_fat` of the corpus, a ring with almost no hole, was "swept" from one disk to another before that was asked, and the checker refused the mesh.
5. **Corners** between bands and the two ends need 20 to 160 degrees, since an element there has the same angle. Up to 200 are possible with a layer all around the
   body ([wrap.md](wrap.md)), which halves the angle. Where one band follows another, the way may turn by 70 degrees.
   A band has four corners of its own, two at each end. If one has more than 175 degrees, an element there would be flat. That is measured between the ways to the next nodes and not between the edges themselves, since a
   straight side and an arc that goes on smoothly from it still make an element of 171 degrees if that is large enough. A way goes only so far along an edge that it bends by 30 degrees at most, as elements do: with a larger size, the chord of half a circle has another direction altogether. Whether a corner has more or less than 180 degrees is asked with the normal a little way inside the face:
   a surface that ends and begins again at a corner may have the other one there.

6. **Not through the outside.** The straight way between paired edges inside the two ends has to lead into the material. If it is 90 degrees or more off the
   way in, the layers would leave the body, as in a dome whose outer edge is far down its side while its inner one is near the top.

Before each pair of groups is followed, a quick look at the faces around them tells most hopeless ones apart: a face with one loop and a corner in it
that no band can have, or a loop with nothing to climb to.

Of several ways through a body that are as good, one without a layer around it comes first, then one whose source maps to rectangles and rings, then the one with the most even numbers of steps, with
corners closest to 90 degrees, and with the largest source.

## 2. How many segments

Paired edges and opposite sides of bands need the same number of segments, over the whole model at once. They form classes. All edges of a
class are cut at the same parts of their lengths, so that opposite nodes face each other also in walls that are far thinner than their elements are wide.
At each part, the edge with the smallest size counts. Lengths come from Gauss's rule with 5 points in each of 64 pieces of an edge. A piece is halved, up to 24 times, while the speed of the parameter changes by more than a tenth
within it. Across a knot where a spline's parameter suddenly runs faster, the rule is wrong by so much that two nodes had the same place.

- Closed edges with no vertex are turned against each other so that the ways between them on the band are the shortest, and the rings between them keep
  their shape. The second counts a hundred times as much, both squared, since a loop with ridges fits another in several turns and only one of them
  leads along the ridges. If vertices are there and are off by more than 0.35 of the way between them, they aren't across from each other.
  Ways are straight in the surface's parameters if it closes, and else in space and then on the surface. A bent face with a side that turns by more than 120 degrees between two corners, like a strip around half a pipe, counts as one that closes: in space, the middle between its two ends is as near to one as to the
  other (`Way::goes_back`). On a ball a pole may lie between the two loops, since the reader puts the poles away from all edges, and such ways would bend around it. If no parameter runs along both loops, the ball
  is seen from the axis through their middles instead (`Ball` in `crates/mesh_surface/src/way.rs`). So is a part of a ball whose only loop consists of parts of circles around one axis and of ways along it, as when the bottom of a
  round pit is halved. Before that was so, such a face with a pole inside got four times as many cells as it needed, and a scaled Jacobian of 0.23 in place of 0.70.
- A face that gets a net is asked in its inside too, at three rows in each direction, since a hill may be there that no edge knows of. A row counts only as
  much as it bends itself: a round hole needs no more segments along its axis.
- Bands of different height around one body need the same sum. The one that is furthest below its wish gets more.
- A source that isn't mapped needs an even number on each of its edges, for hexahedra alone.
- Between source and target there are at least as many layers as the job says.
- If all edges that lead up the sides are parts of circles around one axis, the layers go around that axis. A narrow groove needs small elements across it but not around, so they may be four times as long there as the sizes around them say, if the rule for the
  edge itself and its bend allow it.
  Where such an edge bounds a strip of an end of another body, the lengths on both sides may differ by half of how wide the strip is there. Before that was so, a circle around the bore of a
  socket got 11 segments and the wall 1 mm outside it 26, and the elements between had a scaled Jacobian of 0.10.
- All sides of a body have the same number of layers, but each edge that leads up wants its own heights. The first side with the most steps decides, and those with one step follow it. So a hole has its layers where the outside has them.
  When each kept its own heights, elements leaned in the thin wall between a hole and the outside: near its ends the hole wanted short layers, as the wall is narrow there, and the corners of the block didn't. `hole_at_edge_1000` had a scaled Jacobian of 0.14 and has 0.71 now, with as many elements.

This is the problem that Mitchell (2000) solves with integer programs. Here every count only ever grows, and stops at the first one that fits. If none
does, as when a side would need more segments than itself, the model is refused.

A face between two bodies that are both swept past it needs the same four sides for both, whichever of these each one starts from. If one has a corner where the other goes straight on, their rows don't fit, and the model is refused as
`corners-disagree` with both names. Each of them can be swept alone, so the search for cuts doesn't see this.

## 3. Faces

Each face is meshed once, whatever the bodies on its sides use it for.

1. Bands get a net of rows and columns between their sides, as in [quad-mesh.md](quad-mesh.md).
2. A source with four corners or two rings gets a net as well, if its cells are good. Any other is meshed with quadrilaterals of twice the size,
   which are then cut in four, or in three where a triangle is left. If wedges are allowed, triangles stay. The tip of a cone has a node in both, though no edge leads to it.
   One loop without corners, which bends one way everywhere up to a small dent, is a disc: a square in the middle and four nets around it. If that
   would take more than five times the cells that the size asks for, the face is meshed freely, as a thin head with a fine rim.
   If the segments along half of the way around such a face are three times shorter than wanted there, as at the end of a core that has as many around it as a groove far outside, sizes begin with those of the segments and grow inwards, by 0.3 for each unit of
   distance. Cells of the wanted size at once would have been flat there, down to a scaled Jacobian of 0.02.
   The largest face of those that get the same cells is the one that is meshed. If it is meshed freely, its corners decide how many cells meet there: one for each 90 degrees. Where another of these faces has a wider corner at the same place,
   as where two pipes of the same width have different bores, one cell could get 180 degrees there. If any would get more than 150, the largest face for which that isn't so is meshed first.
3. The target gets the same cells. A node goes to the nearest point of the target's surface, or, if that fits the boundary less well, first
   through the affine map that fits the boundary best (Roca and Sarrate 2010), mirrored if the two ends bulge to opposite sides ([wrap.md](wrap.md)). What is still missing at the boundary, where nodes are known, is
   spread over the inside. If the boundary is nearly in a plane, as with the two round sides of a long bar with flat ones between them, no map tells how far the inside goes, and nodes may be put on the wrong side of
   the bar's axis. So if a cell is flat or turned over in the end, all are laid out anew: each node inside goes to the middle of those beside it, over and over, up to 300 times. On a flat convex face no cell folds then (Tutte 1963; Floater 1997).
   On others there is no such theorem, and what comes out is kept only if the worst cell is better.

**Spreading** takes values at some nodes to all others: the affine function of the place that fits best, and what it leaves by making each other
node the mean of its neighbours, weighted as finite volumes have it. Where the known nodes are in one plane, the smallest affine function is used, by the
pseudoinverse. A mean lets the values change steeply near the boundary, and where they change by more than 0.3 for each step along the surface, nodes may
change places. There the fourth power of the steepness is made least in place of its square, so that it evens out. That is a sum of squares again if
each neighbour's weight follows its steepness, and eight rounds are enough. Taking the full step to the new weights would swing, which is why the power
is damped (Adil, Peng and Sachdeva 2019 study such rounds).

## 4. Layers

Bands give the nodes around each layer. A node inside is on the line between its source and its target node, at the part that is spread from the
nodes around, and moved by what those are off their own lines, spread too. This is exact for prisms, for parts of rings and elbows, and for
walls between two surfaces with one centre.

Middle nodes of second-order elements come the same way, from the true middles on the surfaces. So the layers inside of a thin curved wall
bend as much as its faces.

**Moving nodes inside.** Where layers run into a side at a small angle, or around a groove, elements may fold or be bad. Around each corner whose scaled
Jacobian is below 0.3, the nodes inside of the body move, up to four elements further. Nodes on faces stay at first.

They move together, by the method of Garanzha, Kaporin, Kudryavtseva, Protais, Ray and Sokolov (2021). Moving one after another, which was our first version, gets stuck:
in a groove a whole row has to give way before anything gets better. Each corner of an element has a map from the shape that it should have, with matrix J, and the
sum over all corners of `|J|^2 / det(J)^(2/3)` is made least. It is 3 for the right shape and has no end where the corner gets flat, so no node goes there. As elements are
folded at first, the determinant D is replaced by `(D + sqrt(D^2 + e^2)) / 2`, which stays above 0. The softness e shrinks by their rule from round to round, until
all determinants are positive and nothing gets better. Their rule takes the progress of a round from two sums with the same softness, that before the round and that after it. Once nothing is turned over, e shrinks to a half at least and not to nine tenths: that takes
two thirds of the time and gave the same shapes on 180 copies of blocks. There are up to 40 rounds, and up to 200 as long as something is turned over, since e falls slowly then.

That sum can be least with one bad corner among many good ones. So in the end what each corner counts is taken to the powers 2, 4 and 8, one after the other, and the sum of these is made least, where a corner of the right shape still pulls as before. The worst corners count more and more in it. Places
from which the worst corner comes out no better are dropped. Fu, Liu and Guo (2015) changed the energy of maps to the same end.

- **The shape that a corner should have** is square. For the triangles of wedges that is as good as 60 degrees: the sum over the three
  corners is least for equal sides either way. Its sides are as long as
  they are now, so layers in a thin wall stay thin. One without any length, as between two nodes at the same place, gets a hundredth of the longest one beside it. (Making them as long as those across from them changed nothing in 32 random parts, and the pulley got a bit worse.)
- **Second order:** sides bend towards their middle nodes, and it is the directions at their ends that count.
- Each round goes downhill by the method of Broyden, Fletcher, Goldfarb and Shanno with a memory of 8 steps (Nocedal 1980), up to 40 steps.
- If the worst corner isn't better afterwards, nothing is moved.
- **Places that are far from each other**, so that no node moves for both, are taken one by one. One that can't get better doesn't keep the others from it.
- Where nothing is turned over at first, there is no softness at all. That takes two fifths of the time, and the shapes are as good.
- **Between corners.** An element can be turned over in its middle or halfway along an edge while its corners are all right. So the determinant of the elements that moved is looked at in 5 places in each direction, with bent sides if there are any. Where it isn't positive, that place counts like a corner from then
  on: its three sides are the sums of the element's sides with what each counts there. In a wedge it counts once from each corner of the triangle. This is done up to 5 times, since an element may give way to the next place.

**Moving nodes on faces and edges.** Where a branch leans, or something stands close to the edge of a side, nodes on one edge aren't across from those on the next one, and no place of the nodes inside mends that. So afterwards, around corners that are still
below 0.5, nodes on faces and edges move as well, together with those inside and of all bodies that meet there. Those at vertices stay. Ruiz-Gironés, Roca and Sarrate (2016) let nodes slide on the CAD model in this way, in the parameters of its curves and surfaces and one node after the other.

- **Where they may go.** For one round, a node on a face moves in the plane that touches the face there, and one on an edge along the line that touches the edge. So the same method serves, with the part of each change that is left in that plane or line. Then all go back to the nearest places on their faces and
  edges, the planes are taken anew, and the next round begins, up to 8 times. It ends when a round is worth less than 0.01.
- **What counts** is the corner that is worst after the nodes went back. If it isn't better, the round is dropped. If it is as good as before, which is so where the solid itself has a sharp corner, the sum with the power 8 decides.
- **How close the mesh stays to the surface.** A straight side lies off a face or an edge that bends, by an amount that grows with the square of its length. Uneven sides around an arc lie off it by more in the mean than equal ones: a double cone lacked twice as much of its volume, and an egg
  0.136% for 0.107%. So the areas between sides and the surface are summed up for each solid, with all its pieces if it was cut but without the faces between these, and may grow by a twentieth in all. Between an arc of the angle a and its chord there is about a/12 of the
  square of the chord, and a³/960 between the arc and a parabola through its middle. A side whose middle gave way ([curved-tets.md](curved-tets.md)) by a part of its bend counts with the same part of the first area as well. Up to 8e-5 of the sum of all squares doesn't matter, which is what equal arcs of 25 degrees have in second order: a tube sheet with narrow walls between its holes is far below, and needs that room. A round that goes too far is
  halved, up to three times. Where an element is turned over at first, there is no such limit. And if the worst corner isn't better by 0.01 in the end, as with the sharp tips of that cone, all nodes of the place stay: those on the surface are where the sizes
  want them.
- **Second order:** a corner counts twice here, with the directions at the ends of its sides and with straight sides, since what reads the mesh judges by either. Neither the worst of the first nor the worst of the second may get worse. With the first alone, a plate with dimples had 0.44 by these and 0.34 by
  the straight ones, where it had 0.31 and 0.47 before. In a thin curved layer elements with straight sides can't be right, so a corner that is turned over with straight sides counts only with bent ones.
- The middles on the surface are chosen anew afterwards. If the worse one of the two worst corners has got worse by that, or an element would fold, all nodes go back. They do so too if the least determinant within an element has got worse by much more than the worst corner has got better:
  the third power of the corner times the determinant has to keep 95% of what it was. Without that a pulley's determinant fell from 0.59 to 0.47 for a corner of 0.44 in place of 0.42.
- Corners say nothing of the middle of a bent side that comes close to the side across from it. So in second order a round, also one that only moves nodes inside, is halved as well where the least determinant within an element falls below a tenth of the element's mean one and gets worse. In a
  tube sheet with arcs of 60 degrees around its holes it had fallen from 0.11 to 0.03, while the worst corner stayed the same.

**Several patterns.** Where a source gets its cells in rows ([quad-mesh.md](quad-mesh.md), 2), these depend on where the rows begin, by chance as it seems: of 86 solids of our own whose worst corner is below 0.7, another start gives 26 a better one by 0.01 to 0.16. What the cells are like on the source says too little of it, since
the target has other angles, the layers lean, and nodes slide afterwards. So the bodies are filled as a whole, up to four times, and their worst corners decide:

1. All sources get the first start. If no corner of the bodies behind such a source is below 0.7, that is the mesh.
2. The sources of other bodies get the second start, which begins 3/5 further along the boundary and goes the other way around. If the worst corner of all these bodies stays the same, their shape makes it, and the first mesh is kept. That is so for half of them.
3. The third and fourth start are the first one backwards and the second one forwards. Each source gets the start with the best worst corner in the bodies that it leads to, if that is better by 0.01, no determinant within an element is worse where it matters, and there aren't more than a tenth more elements: their size was asked for. If that differs between sources, the bodies are filled once more.

Meshes with more than 50,000 elements are made once.

In the pulley of the collection, whose round groove takes half of the height, the least determinant of a quadratic element rose from below 0 to 0.60 of the mean.

## 5. How good it will be, before meshing

The search for cuts asks for one number, the **strain**, where up to 1 is good enough. It is the largest of

| What | Is 1 at |
|---|---|
| how much a layer leans | 20 degrees |
| how far the ends, or the layers between two steps, are off a right angle with the sides | 50 degrees |
| how many times as thick the body is at one place as at another | 5 |
| how many times as far apart two of its sides are at one end as at the other | 2.2 |
| the same for an edge inside its ends and a side, or two such edges | 5 |

It is measured at places along edges, not in elements, so it is a guide for the search and no promise.

- **In a body that is longer than it is wide**, how far the ends are off a right angle doesn't count, as its layers have room to turn on the way. That ends where a face within an end stands the way the elements go: from 80 degrees on, the angle counts as in short bodies, and so the search looks for a cut. Shafts of
  radius 18 with a conical hole in each end had scaled Jacobians of 0.49 with walls of 60 degrees, 0.33 with 70 and 0.29 with 75. The holes that a centre drill leaves have a small cylinder in them. All of such an end was taken for one, and the corners had 0.12, or elements were
  turned over, depending on the size.

- **The closest places** are looked for between the samples too. On an edge of 480 beside a hole, 8 samples are 60 apart, and the hole seemed 25 away from it where the two were 5 apart.
- **A layer between two steps** counts by how much it rises on the whole way to the nearest side. From a long side, most of the way to a hole may go along the side, which is no fault of the layer.
- **Only what is in front of a side counts.** From the far side of a hole, the nearest side may be another hole behind it, and no layer goes through the hole.
- **An outline that nearly touches a hole at one end** needs small elements, and good ones fit there. A circle around a hole of radius 0.2 in a plate 1 thick, 0.4 from the hole below and closer above, was swept with quadratic
  hexahedra in turns of 30 and 60 degrees. With 4 times less room above, the worst scaled Jacobians were 0.28 and 0.54, with 8 times less 0.46 and 0.53, with 10 times less 0.26 and 0.40, and from 11 times on some fold.
  Where the circle nearly touched the outside below as well, 7 times was too much.

**The estimate** of the number of elements is the number of layers times the cells of the source: exact for nets, 0.14 of the squared number of segments around
a disc, and half the triangles that the size asks for elsewhere. A net of quadrilaterals has at least N + 4·L - 8 cells with N segments on L loops, and that
counts where the size asks for less.

## What is not guaranteed

- That an element is valid. The checker decides that, and a mesh it refuses isn't given out.
- That a body which could be cut into hexahedra is swept. Inner corners need cuts first.
- Quality in a source that isn't mapped.

## Sources

- D. R. White, T. J. Tautges, *Automatic scheme selection for toolkit hex meshing*, International Journal for Numerical Methods in Engineering 49 (2000), 127-144.
  [doi](https://doi.org/10.1002/1097-0207%2820000910/20%2949%3A1/2%3C127%3A%3AAID-NME926%3E3.0.CO%3B2-V)
- X. Roca, J. Sarrate, *An automatic and general least-squares projection procedure for sweep meshing*, Engineering with Computers 26 (2010).
  [doi:10.1007/s00366-009-0172-z](https://doi.org/10.1007/s00366-009-0172-z)
- D. Adil, R. Peng, S. Sachdeva, *Fast, provably convergent IRLS algorithm for p-norm linear regression*, 2019, [arXiv:1907.07167](https://arxiv.org/abs/1907.07167)
- W. T. Tutte, *How to draw a graph*, Proceedings of the London Mathematical Society 13 (1963), 743-767. [doi:10.1112/plms/s3-13.1.743](https://doi.org/10.1112/plms/s3-13.1.743)
- M. S. Floater, *Parametrization and smooth approximation of surface triangulations*, Computer Aided Geometric Design 14 (1997), 231-250.
  [doi:10.1016/S0167-8396(96)00031-3](https://doi.org/10.1016/S0167-8396%2896%2900031-3)
- X.-M. Fu, Y. Liu, B. Guo, *Computing Locally Injective Mappings by Advanced MIPS*, ACM Transactions on Graphics 34 (2015): an energy that "penalizes the maximal distortion significantly". Only the abstract was read.
- E. Ruiz-Gironés, X. Roca, J. Sarrate, *High-order mesh curving by distortion minimization with boundary nodes free to slide on a 3D CAD representation*, Computer-Aided Design 72 (2016), 52-64, [UPC](https://upcommons.upc.edu/handle/2117/86072). Only the abstract was read.
- V. Garanzha, I. Kaporin, L. Kudryavtseva, F. Protais, N. Ray, D. Sokolov, *Foldover-free maps in 50 lines of code*, ACM Transactions on Graphics 40 (2021),
  [arXiv:2102.03069](https://arxiv.org/abs/2102.03069). The formulas were read, and the code wasn't.
- J. Nocedal, *Updating quasi-Newton matrices with limited storage*, Mathematics of Computation 35 (1980), 773-782,
  [AMS](https://www.ams.org/mcom/1980-35-151/S0025-5718-1980-0572855-7/)
- S. A. Mitchell, *High fidelity interval assignment*, International Journal of Computational Geometry and Applications 10 (2000).
  [doi:10.1142/S0218195900000231](https://doi.org/10.1142/S0218195900000231)
- W. J. Gordon, C. A. Hall 1973, as in [quad-mesh.md](quad-mesh.md)
