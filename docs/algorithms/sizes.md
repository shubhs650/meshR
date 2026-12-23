# Where elements have to be small

Code: `crates/survey`, which gives a `Sizes` for all generators, and `crates/size_field` for how sizes spread.

## What is asked for

| Wish | Meaning | Default |
|---|---|---|
| `size` | the largest edge | none, it has to be given |
| `turn` | how far a curve or surface may turn along an edge, in degrees, up to 60 | 30 |
| `through` | elements across a wall, by its thickness; 0 to leave walls alone | 1 |
| `across` | elements between two loops, or two far sides of one, on a face | 1 |
| `growth` | how much the size may grow for each unit of distance | 0.3 |
| `smallest` | sizes from the rules above stop here | 0 |
| own sizes | of single faces, edges and vertices. The rules leave these alone | none |

## Rules, each at a point

- **Curvature k:** `turn / k`, on edges and on faces, where k is the larger principal curvature. This is asked anew for each
  point, so it needs no samples.
- **Tips.** Towards the tip of a cone, k grows without end, but smaller triangles don't fit it any better: there are as many
  around the tip at any size. The same goes for the thickness there. So on a face with a tip, both rules stop at a quarter of the
  largest size that curvature asks for on it.
- **Wall of thickness t:** `t / through`. The other side of a wall is turned by less than 45 degrees. Otherwise it is the next
  face at a corner, where the thickness goes to zero without a wall.
- **Gap of width d on a face:** `d / across`. A gap is between two edges without a common vertex that see each other: the face
  lies between them, and each is within 45 degrees of straight ahead.
- **Chords.** An edge of length h leaves a curve by about k h² / 8. If that is more than the wall or the gap, the skin runs
  through itself. So `h <= sqrt(1.6 t / k)`, which keeps it below a fifth of t, even if `through` and `across` are 0.
- **Short edges:** their own length at both ends and in the middle, so that neighbours aren't much larger.

Each of these but the first becomes a source of the size field: a size within some radius, which grows from there. The radius
is that of the triangle or segment that the source stands for. Samples of the first rule are sources too, so that a flat face
around a small hole is fine there as well.

## Finding walls

This takes a rough skin: edges and faces meshed with the rules for curvature, chords and short edges alone, and at least 20
steps along the model's diagonal, however fine the mesh will be. From the true surface
above each of its triangles, a ray goes into the material. Rough triangles tell what it may hit, and Newton steps on the true
surface tell where, so a wall much thinner than the skin is rough still has its true thickness. Because the skin of a thin wall
may cross itself here, hits a little behind the start count too, and the true surface decides. The start's own triangle leads back to the start
and doesn't count. A triangle much larger than the wall is thick is cut into up to 16 for this, and a segment much
longer than a gap is wide into up to 8, since other parts may see something else.

## Estimate

A volume V of elements with size h has about `9.5 V / h^3` tetrahedra, and a single layer in a wall of thickness t, which there
is if t < 1.5 h, about `6.9 V / (t h^2)`. Both constants are measured on our own meshes. The rays carry this integral: each stands for its triangle's
area, goes to the middle of the wall, and is weighted by how the wall narrows with depth, `(1 - s k1) (1 - s k2)`. The sum of
weights is scaled to the exact volume. It is an estimate, for a plan and for a warning before a mesh takes hours.

## What it can't do

- Walls are seen from 1 to 16 points of each rough triangle, so a thin spot between those can be missed. The mesh is then coarse there, and the volume mesher refuses it if the skin crosses itself.
- Wedges: at an edge sharper than 45 degrees, both faces see each other as walls, and the thickness goes to zero. Only the
  samples count, so this ends.
- Gaps between an edge and itself, as in a hairpin, are found between its rough segments only.

## Sources

The rules are elementary geometry. Sizes that grow linearly from sources, as a way to limit the ratio of neighbours: see
P.-O. Persson, "Mesh size functions for implicit geometries and PDE-based gradient limiting", Engineering with Computers 22, 2006.
[paper](https://persson.berkeley.edu/pub/persson06sizing.pdf)
