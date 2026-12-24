# Hexahedra by sweeping

Code: `crates/mesh_hex`. Input: a model of solids and the wanted sizes. Output: hexahedra, and wedges if they are allowed, in every body; or the
body that can't be swept, with the face or edge in the way.

A body is swept if it looks like a stack of equal layers: a **source** and a **target** that look alike, and **bands** all around that lead from one
to the other. A block, a cylinder wall, a dished head, the ring of a nozzle, a flange with bolt holes and an elbow are all of that kind.
Mapped and revolved bodies are cases of it. White and Tautges (2000) recognise such bodies by the angles at their edges and by faces with four corners,
and this follows their idea.

No method is known that fills every solid with hexahedra. A body that isn't of this kind has to be cut first, or gets tetrahedra.

## 1. Which bodies can be swept

1. **Angles.** At each edge, the angle of material between its two faces, at 9 places. 180 degrees is smooth, less is an outer corner and more
   an inner one.
2. **Ends.** Faces that meet at a smooth edge belong together, as crown and knuckle of a head do. What counts as smooth is tried at 25, 50 and 75
   degrees off a straight way, and each two groups with the same number of faces are tried as source and target. In a body with a cavity, its two
   shells are tried as well.
3. **Bands.** All other faces have to be bands. Those around the source are the first ones, and others follow until the target is reached.
   Each has either two rings, or one loop that runs along what is below, up, along something else, and down again. Holes may
   need other numbers of steps than the outside, as where only one of them has a bevel.
4. **Both ends look alike.** Beginning at the bands, faces and edges of the source and the target are paired until none is left on either side. Loops
   that no band touches, as the circle between crown and knuckle, are paired by their distance.
5. **Corners** between bands and the two ends need 20 to 160 degrees, since an element there has the same angle. Where one band follows another,
   the way may turn by 70 degrees.

Of several ways through a body, one whose source maps to rectangles and rings comes first, then the one with the most even numbers of steps, with
corners closest to 90 degrees, and with the largest source.

## 2. How many segments

Paired edges and opposite sides of bands need the same number of segments, over the whole model at once. They form classes. All edges of a
class are cut at the same parts of their lengths, so that opposite nodes face each other also in walls that are far thinner than their elements are wide.
At each part, the edge with the smallest size counts.

- Closed edges with no vertex are turned against each other so that the ways between them on the band are the shortest.
- Bands of different height around one body need the same sum. The one that is furthest below its wish gets more.
- A source that isn't mapped needs an even number on each of its edges, for hexahedra alone.
- Between source and target there are at least as many layers as the job says.

This is the problem that Mitchell (2000) solves with integer programs. Here every count only ever grows, and stops at the first one that fits. If none
does, as when a side would need more segments than itself, the model is refused.

## 3. Faces

Each face is meshed once, whatever the bodies on its sides use it for.

1. Bands get a net of rows and columns between their sides, as in [quad-mesh.md](quad-mesh.md).
2. A source with four corners or two rings gets a net as well, if its cells are good. Any other is meshed with quadrilaterals of twice the size,
   which are then cut in four, or in three where a triangle is left. If wedges are allowed, triangles stay.
3. The target gets the same cells. A node goes to the nearest point of the target's surface, or, if that fits the boundary less well, first
   through the affine map that fits the boundary best (Roca and Sarrate 2010). What is still missing at the boundary, where nodes are known, is
   spread over the inside.

**Spreading** takes values at some nodes to all others: the affine function of the place that fits best, and what it leaves by making each other
node the mean of its neighbours. Where the known nodes are in one plane, the smallest affine function is used, by the pseudoinverse.

## 4. Layers

Bands give the nodes around each layer. A node inside is on the line between its source and its target node, at the part that is spread from the
nodes around, and moved by what those are off their own lines, spread too. This is exact for prisms, for parts of rings and elbows, and for
walls between two surfaces with one centre.

Middle nodes of second-order elements come the same way, from the true middles on the surfaces. So the layers inside of a thin curved wall
bend as much as its faces.

## What is not guaranteed

- That an element is valid. The checker decides that, and a mesh it refuses isn't given out.
- That a body which could be cut into hexahedra is swept. Inner corners need cuts first.
- Quality in a source that isn't mapped.

## Sources

- D. R. White, T. J. Tautges, *Automatic scheme selection for toolkit hex meshing*, International Journal for Numerical Methods in Engineering 49 (2000), 127-144.
  [doi](https://doi.org/10.1002/1097-0207%2820000910/20%2949%3A1/2%3C127%3A%3AAID-NME926%3E3.0.CO%3B2-V)
- X. Roca, J. Sarrate, *An automatic and general least-squares projection procedure for sweep meshing*, Engineering with Computers 26 (2010).
  [doi:10.1007/s00366-009-0172-z](https://doi.org/10.1007/s00366-009-0172-z)
- S. A. Mitchell, *High fidelity interval assignment*, International Journal of Computational Geometry and Applications 10 (2000).
  [doi:10.1142/S0218195900000231](https://doi.org/10.1142/S0218195900000231)
- W. J. Gordon, C. A. Hall 1973, as in [quad-mesh.md](quad-mesh.md)
