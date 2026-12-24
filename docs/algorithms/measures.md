# What flat elements make of volumes and areas

Code: `crates/skin/src/middles.rs`. The checker compares the mesh with what the geometry says, and flat triangles on a curved
face enclose less, or more, than the true surface. In a thin wall that is a large part: triangles that turn by 30 degrees on a
tube with a 1% wall miss 0.9% of the radius, which is nearly the wall. So an allowance alone would have to be as large as the
wall, and would hide any error. Instead, the file says by how much the mesh should differ, with its sign.

## Method

Cut each triangle in four, with the middles of its sides on the true curve or surface. Let X1 be the volume or area of the flat
triangles, and X4 that of the four times as many. Halving the sides leaves a quarter of the error, so the truth is about
`X4 + (X4 - X1) / 3` (Richardson 1910), and the mesh has `4/3 (X4 - X1)` too little.

- **Middles.** On an edge, the point of the curve as far from one end as from the other, by bisection, whatever the curve's
  speed. On a face, the point of the surface nearest to the side's middle. Both triangles at a side get the same.
- **Volumes** are summed triangle by triangle, as what lies between a triangle, its four parts and a flap at each side. Two
  triangles share a flap from its two sides, so flaps cancel. What faces the body adds, and what faces away takes.
- **Areas** are summed for each face.

## How sure that is

The allowance of each triangle is a part of what it adds, summed without signs: `0.01 + 0.1 a^2 + 0.05 a^4` for a side that turns by
`a` radians. Theory gives an error of the square of the turn over 80 for a circle.

Where the surface isn't smooth, as at a cone's tip, the middles of the sides promise too little. So the program also measures how far
the centre of the curved triangle is from the true surface, and allows half of that times the triangle's area, and the same part of the
area that is missing. Rounding to the grid adds its distance times the area or the length around.

A middle also promises too little where an edge waves within one side, since it only knows the parabola through three points. So each edge is looked at halfway
along both halves of a side too, and what it is off the parabola there times the side's length is allowed on top. Quadrilaterals have no side through their
middle, and look at two quarter points instead. For ordinary shapes that adds 0 to 4 % to what is allowed.

Middles inside of a face follow the edges beside them. Where a layer of quadrilaterals is thinner than the arch of a curved edge is high, a side a layer away
has to bend like that edge, or the layer folds. So the middle of each side inside a strip of quadrilaterals is as far off the straight side as those at the
two ends of the strip are, evenly from one to the other, and then goes to the surface.

`programs/measure_doubt.rs` compares the difference with what the checker finds, for the 12 sample shapes. The worst error of any
volume or area, as a part of what is allowed, on 2026-12-23:

| Turn along a side | Balls | The cone with its tip | The other nine |
|---|---|---|---|
| 10 degrees | 0.12 | 0.40 | 0.03 |
| 30 degrees | 0.28 | 0.19 | 0.11 |
| 60 degrees | 0.28 | 0.20 | 0.16 |

Second-order elements follow the true surface, up to less than all of the above. Their file says 0 for the difference, and has the
same allowance. Where a middle node gave way ([curved-tets.md](curved-tets.md)), the file says what that leaves out: the difference
between the curved triangles with their true middles and with those that are used.

The tube with walls of 0.1 for a radius of 1 may be off by 0.6% of its volume, where the first version of the checker's file
allowed 187% for a wall of 1%.

## What it doesn't show

That a mesh has the right volume says little about where its nodes are. It is one more check, beside those that are exact.

## Sources

L. F. Richardson, "The approximate arithmetical solution by finite differences of physical problems involving differential
equations, with an application to the stresses in a masonry dam", Proceedings of the Royal Society of London A, 1910,
[doi:10.1098/rspa.1910.0020](https://doi.org/10.1098/rspa.1910.0020), for the extrapolation. The record was looked up on
2026-12-23, and the paper wasn't read.
