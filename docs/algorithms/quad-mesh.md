# Quadrilaterals on a trimmed face

Code: `crates/mesh_surface/src/{mapped,rows,pairs}.rs` and `crates/skin/src/halve.rs`. Input: a skin with nodes on all edges. Output:
quadrilaterals, and triangles where none fit. Each face uses exactly the segments on its edges, as in [surface-mesh.md](surface-mesh.md), so
faces can have different methods.

## 1. Faces that map to a rectangle or a ring

- **Four corners.** The face has one loop, in which exactly four vertices have an angle of 45 to 135 degrees by the tangents of their edges, and
  all others 150 to 210. Opposite sides need the same number of segments. The nodes inside come from a transfinite interpolation of the
  four sides (Gordon and Hall 1973), and go to the nearest point of the surface. On a surface that closes, the same is also done with its
  parameters, and that net is taken if its steps along each row are clearly more even. In space it can fail: at the two ends of a bent tube
  the sides bulge different ways, and halfway between them the interpolation is flat, far from the surface.
- **Rings.** The face has two loops with the same number of segments and no corners. Each node on one is joined with one on the other, turned
  so that the sum of the squared distances is the least. On a surface that closes in one parameter the way between them is straight in
  the parameters, and on others in space and then on the surface. The number of rows fits the sizes on the way.

**Counts.** Opposite sides that are one edge each, and both rings of a tube, get the same number of segments before edges are cut: such
edges form groups over the whole model, and a group gets the largest count that one of its edges asks for. Edges whose lengths differ by more than
a factor of 2 aren't put in one group, and neither are those of which one would get more than twice as many segments as it needs. So the pairs whose counts are the closest come first.
Without the second limit, the foot of a skirt that has small elements where it stands gave these to every shell above it, 7 times as high as wide.

A map is used only if all its cells are good: no corner's sine below 0.5, and no side more than 1.6 times the size that is wanted there.
So sizes that change within the face lead to the method below.

## 2. All other faces: nodes in rows

Quadrilaterals want nodes in a square pattern that follows the boundary. This is the idea of Remacle et al. 2013 and of Baudouin et al. 2014,
who place nodes so that each has neighbours in four directions, triangulate them, and then join triangles in pairs.

1. **Start** with the triangles that step 1 of surface-mesh.md gives. Each node on the boundary has the direction of the segments there.
   Where those turn, directions count the same after a quarter turn, so a right corner has one direction and not two.
2. **Rows.** Nodes wait in a queue, in the order in which they came. Each offers four places at the wanted size along its direction and across it, on the surface. A
   place is taken if no other node is within 0.7 of the size and no boundary within 0.35. The new node gets the direction of the old one, turned into
   its tangent plane, and joins the queue. So rows grow from the whole boundary at the same speed, and meet in the middle.
   Which node of the boundary comes first decides how they meet, and no start is best for all faces. `Begin` says where the queue begins and which way around it goes. Meshes of shells take the first one, and sweeps try four ([sweep.md](sweep.md)).
3. **Without a boundary**, as on a ball, or where rows left a hole, the largest triangle gets a node at the wanted distance from one of its
   corners, and rows go on from there.
4. **Pairs.** Each pair of triangles at a side makes a quadrilateral. The best ones are taken first, as long as both triangles are free.
   Its quality is the least sine of its angles, seen along the surface's normal, and it needs 0.5, or 30 to 150 degrees. No quadrilateral
   has two sides on one smooth stretch of the boundary, since those are nearly straight, and it folds in second order.
5. **More pairs.** A free triangle pairs with a neighbour that is taken, whose partner then finds another one, and so on until the last one
   is free too: an augmenting path. A few steps are enough. First only good quadrilaterals count (0.75, up to 12 steps), then 0.6 with 3
   steps and 0.5 with 6. The rest stay triangles.
6. **Better places.** Nodes inside move towards the mean of their neighbours if the worst element around them gets no worse. After 8
   rounds, those around an element below 0.7 try a few places around them and take the best.

## 3. Quadrilaterals alone

Three quadrilaterals fill any triangle, and four a quadrilateral, if each side is cut in two. So the model is meshed by 1 and 2 with twice the sizes, and then
every element is cut at the middles of its sides and at its centre, which go to the true curve or surface. Each side of the finer mesh
fits its neighbour whatever the faces are, so the parity of edge counts never matters: every edge has an even number. The price is
a node with three neighbours in each former triangle.

Turns are limited to 60 degrees for the coarse mesh, so 30 or less come out, and `turn` can't ask for more than 30.

## What is not guaranteed

- That no triangle is left with method 2. The report counts them.
- That rows are straight. Where they meet, elements are irregular.
- Quality. The checker measures it: angles, warp, skew and the scaled Jacobian.

## Sources

- W. J. Gordon, C. A. Hall, *Construction of curvilinear co-ordinate systems and applications to mesh generation*, International Journal for
  Numerical Methods in Engineering 7 (1973), 461-477. [doi:10.1002/nme.1620070405](https://doi.org/10.1002/nme.1620070405)
- J.-F. Remacle, F. Henrotte, T. Carrier-Baudouin, E. Béchet, E. Marchandise, C. Geuzaine, T. Mouton, *A frontal Delaunay quad mesh generator
  using the L∞ norm*, International Journal for Numerical Methods in Engineering 94 (2013). [doi:10.1002/nme.4458](https://doi.org/10.1002/nme.4458)
- T. Carrier Baudouin, J.-F. Remacle, E. Marchandise, F. Henrotte, C. Geuzaine, *A frontal approach to hex-dominant mesh generation*, Advanced
  Modeling and Simulation in Engineering Sciences 1:8 (2014). [doi:10.1186/2213-7467-1-8](https://doi.org/10.1186/2213-7467-1-8)
