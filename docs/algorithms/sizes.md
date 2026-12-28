# Where elements have to be small

Code: `crates/survey`, which gives a `Sizes` for all generators, and `crates/size_field` for how sizes spread.

## What is asked for

| Wish | Meaning | Default |
|---|---|---|
| `size` | the edges' length where no rule asks for less | none, it has to be given |
| `turn` | how far a curve or surface may turn along an edge, in degrees, up to 60 | 30 |
| `through` | elements across a wall, by its thickness; 0 to leave walls alone | 1 |
| `across` | elements between two loops, or two far sides of one, on a face | 1 |
| `growth` | how much the size may grow for each unit of distance | 0.3 |
| `smallest` | sizes from the rules above stop here, unless the mesh would not be valid | 0 |
| own sizes | of single faces, edges and vertices. The rules leave these alone | none |

## Rules, each at a point

- **Curvature k:** `turn / k`, on edges and on faces, where k is the larger principal curvature. This is asked anew for each
  point, so it needs no samples. `smallest` stops it, but never above a turn of 60 degrees: triangles of a fillet that turn more
  than that don't look along the surface.
- **Quadrilaterals for hexahedra in rows** span more of a bent face than triangles with the same sides, since the diagonal is longer. Where both principal curvatures are alike, the middle of a square lies twice as deep below the surface
  as the middle of its sides. So on faces of such solids k is the root of the sum of both squares. A cylinder keeps its size, and a ball gets 0.71 of it. Without this, 27 small balls lost 15% of their volume, and 9% with it. Tetrahedra lose 8%.
- **Bends that end soon.** Patches of B-splines may bend without end towards a corner, over ever shorter ways, and hardly turn. So
  where curvature asks for less than a hundredth of a face's own size (the root of its area), steps in eight directions show over which
  distance the surface really turns by `turn`, and that counts. Hooks in edges are left out where the nodes are placed ([surface-mesh.md](surface-mesh.md)).
- **Tips.** Towards the tip of a cone, k grows without end, but smaller triangles don't fit it any better: there are as many
  around the tip at any size. The same goes for the thickness there. So on a face with a tip, both rules stop at a fifth of the
  largest size that curvature asks for on it. Of the parts tried from 0.15 to 0.5, that gave curved elements the most room.
- **Edges beside a bent face.** The long side of a fillet is straight, and still takes the size of the fillet. So each edge looks at
  the curvature of both faces beside it.
- **Wall of thickness t:** `t / through`. The other side of a wall is turned by less than 45 degrees. Otherwise it is the next
  face at a corner, where the thickness goes to zero without a wall.
- **Wedges.** Two faces that meet at a sharp edge are a wall as thin as one likes near it. Elements needn't follow: at a distance d from
  a common edge, a wall asks for no less than d / 2. Closer to the edge than the triangles of the rough skin are long, it asks for no
  less than half of that length.
- **Gap of width d on a face:** `d / across`. A gap is between two edges without a common vertex that see each other: the face
  lies between them, and each is within 45 degrees of straight ahead.
- **Gap of width d between bodies**, or between two sides of one: triangles of both sides have to stay on their own side, so chords as below, with d in place of the
  wall and the larger k of both sides. No elements are asked for in it, as there is no material. Only where triangles of the wanted size could reach through the gap is there a look for one.
  If the size would be below a 64th of the largest one, the two sides count as touching, and the rule says nothing: around a ball that
  lies on a plate, elements would become smaller without end. Then skins may cross, and [touching.md](touching.md) says what comes of that.
- **Chords.** An edge of length h leaves a curve by about k h² / 8. If that is more than the wall or the gap, the skin runs
  through itself. So `h <= sqrt(1.6 t / k)`, which keeps it below a fifth of t, even if `through` and `across` are 0.
- **Short edges:** their own length at both ends and in the middle, so that neighbours aren't much larger.

Each of these but the first becomes a source of the size field: a size within some radius, which grows from there. The radius
is that of the triangle or segment that the source stands for. Samples of the first rule are sources too, so that a flat face
around a small hole is fine there as well.

## Finding walls

This takes a rough skin: edges and faces meshed with the rules for curvature, chords and short edges alone, and at least 20
steps along the model's diagonal, however fine the mesh will be. From the true surface
above each of its triangles, a ray goes into the material, and one out of it where a gap could matter. Where neighbours find thicknesses that differ much, the triangle is cut
further, up to a depth that keeps this fast. Rough triangles tell what it may hit, and Newton steps on the true
surface tell where, so a wall much thinner than the skin is rough still has its true thickness. Because the skin of a thin wall
may cross itself here, hits a little behind the start count too, and the true surface decides. The start's own triangle leads back to the start
and doesn't count. A triangle much larger than the wall is thick is cut into up to 16 for this, and a segment longer
than 1.5 times the size at a gap is halved again and again, up to 14 times, since other parts may see something else. Each half answers for its own part, so elements are
small only along the gap and not all around it.

The nearest other edge on a face is found among boxes around the edges, nearest box first, until no other box can be nearer. On a face with 2,000 edges that is most of the time.

## Estimate

A volume V of elements with size h has about `9.5 V / h^3` tetrahedra, and a single layer in a wall of thickness t, which there
is if t < 1.2 h, about `6.9 V / (t h^2)`. All three constants are measured on our own meshes: plates of 1.15 h have 1.16 times as many as this says, and with a limit of 1.5 h those of 1.3 h had 1.5 times as many. The rays carry this integral: each stands for its triangle's
area, goes to the middle of the wall, and is weighted by how the wall narrows with depth, `(1 - s k1) (1 - s k2)`. The sum of
weights is scaled to the exact volume. It is an estimate, for a plan and for a warning before a mesh takes hours. It ends early where it is
twice above what the caller could use, and before it begins if the volume at the largest size gives that many already: the rays take steps of
that size, and with a billionth of a millimetre they would never end.
**Short edges.** This leaves out one thing: where edges are shorter than the size, each is a segment all the same, and `smallest` can hold the size above them. So each face has at least the triangles of a polygon with the segments of
its edges as sides, `B - 2` for B segments, and 2 more for each hole. Those above what its area asks for lead to more tetrahedra beside them, for which there has to be room: in a needle there are 0.5 for each, and three models of ABC with
many small faces have 8 to 12. The estimate goes from 0.5 to 8 with the room, which is the thickness in sizes, up to 1, on average over the solid's surface. A comb with fine teeth has half of the room, and 5 for each.
Two ABC models had 3.3 and 2.7 times the tetrahedra of an estimate without this, and have 1.4 times those of the one with it.

For hexahedra in rows ([combine.md](combine.md)) the constants are others, and the estimate is rougher, since nobody knows beforehand how many fit. On 270 shapes of the corpus, half of the meshes had 0.99 to 1.38 times the
estimate, nine of ten had 0.57 to 2.06 times, and the extremes were 0.2 and 5.2, both in meshes of less than 500 elements.

Elements that follow a narrow face are the usual reason for a number out of reach. Sizes grow by 0.3 from it, so each step along a gap has about 50
tetrahedra around it. If 20 for each step, or 2 triangles on a sheet, are above the limit already, the model is refused with `too-many-elements`
at the narrowest gap before anything is counted. If the edges there are closer than a ten-billionth of the model's diagonal, they touch, and the reason is `loops-cross`. An edge shorter than two millionths of the size at its middle is refused with
`short-edge`, because every element on it would be flat.

A surface that bends wildly all over is the other reason, and only a damaged file has one. Then even the rough skin would take minutes. So each face is looked at in 24 by 24 places first, and the triangles are counted
that its bends ask for there: `4 / sqrt(3)` for each square of the size. Places that aren't surely between the edges don't count, and neither do the four that ask for the most. A face that needs more than five times what
the caller could use is refused with `too-many-elements`. Faces with a period aren't looked at.

## What it can't do

- Walls are seen from 1 to 16 points of each rough triangle, so a thin spot between those can be missed. The mesh is then coarse there, and the volume mesher refuses it if the skin crosses itself.
- Gaps between an edge and itself, as in a hairpin, are found between its rough segments only.

## Sources

The rules are elementary geometry. Sizes that grow linearly from sources, as a way to limit the ratio of neighbours: see
P.-O. Persson, "Mesh size functions for implicit geometries and PDE-based gradient limiting", Engineering with Computers 22, 2006.
[paper](https://persson.berkeley.edu/pub/persson06sizing.pdf)
