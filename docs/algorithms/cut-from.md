# Cuts along straight lines across a wall

Cuts a wall from an edge with an inner corner to the edge across from it. Used by `cut from EDGES to EDGES` in a job, and tried by `cut corners` ([cut.md](cut.md)). Code: `crates/partition/src/ruled.rs`. Tests: `tests/ruled_test.rs`, and the wide nozzles of the corpus.

Where a nozzle is much narrower than its pipe, the nozzle's own cylinder goes on through the pipe's wall and parts them well. Where it is nearly as wide, that cylinder runs along in the wall beside the bore, and leaves slivers or never comes out. Where both are equally wide, the
two planes in which the edges lie do it. Between 84 and 99% of the pipe's width there was no cut at all. What a person draws there is the joint that a welder would cut: from the edge outside, where both pipes meet, straight through the wall to the edge inside.

Programs in which a person cuts have a tool for this. Cubit cuts along a body that is lofted between two surfaces [1], and Sun et al. fill the space between edges of thin parts to get faces to cut along [2]. We need a surface with a formula, since later steps
follow it, so it is a ruled one [3], as a spline.

**Input** two edges of a solid. **Output** a surface that goes through both, or none. The cut itself is that of [cut.md](cut.md).

## The lines

1. **A line for each place of the first edge.** It goes to the place `s` on the second edge where it leans equally to both: with the point `a` and the direction `t` on the first edge, and `b` and `u` on the second one, `(b - a) · (t + u) = 0`. Newton's method finds `s`, starting from the place nearest to `a`.
   Between a curve and one at a constant distance from it these are the shortest ways. The rule is the same from both edges, and it depends on the curves only and not on their parameters.
2. **Ends.** Two edges that don't close, as in half a model, have to give lines from end to end. Those lean as they do, so the right side isn't 0 but goes evenly from what it is at one end to what it is at the other, by the distances to both ends.
3. **They have to go the same way.** From one line to the next, both ends move in the same direction, and neither one more than 20 times as far as the other. Otherwise the edges aren't across from each other.

## The surface

It has the degree 5 along the edges and 1 across. Each piece takes over the place, the direction and the bend of both edges at its two ends. It is halved until three places between them are on the edges as well, to 1e-7 of the solid's size, which a cut takes for the same. It starts from eight pieces and not from the knots of the edges,
which in files come every few degrees and mean nothing. The nozzles that we tried end up with about 40 pieces where the files have 124, and each later step takes less time.

How fast the second end moves changes with the bends of both curves, and these jump a little in files. That change is taken from lines a 64th of the edge away on both sides, so that the surface is smooth where the file isn't. Neighbouring pieces use the same value, so it only moves lines along the edges a little.

The surface goes on past both edges by a quarter of its width, and at open ends along the edges too, so that it surely leaves the material. There it ends, as every spline surface does, and unlike the planes, cylinders and cones that are cut along otherwise. A cut finds the places on edges by the side of the surface on which they are, and
beside its end the side changes without a way through. The distances tell: a way that goes through the surface is at least as long as the distances of both of its ends together ([cut.md](cut.md), step 1). Before that rule, lines were looked for on the far side of a pipe as well, and in a row of three nozzles each cut took 5 to 9 s, where it takes 0.2 s now.

The surface is refused if its normals on both sides of the wall point in opposite directions somewhere, since its lines cross then.

## Where it is tried

At each edge with an inner corner that is neither a straight line nor a circle. For those the surfaces in [cut.md](cut.md) do. The edge across from it is the nearest one for which, at six places, the line runs through the material and is at least 10 degrees away from the faces at both of its ends, and is no longer than a quarter of
the first edge.

## What it can't do

- **Equal bores with different walls, and equal outsides.** Of a pipe and a nozzle with the same bore, the inner edge has two corners, and the outer one, around a thicker or thinner wall, has none. One line would have to become two edges there. With equal bores the solid is refused, as before. With equal outsides it is cut otherwise, and some elements are thin (0.011 as the least scaled Jacobian).
- **A wide nozzle with a much thinner wall than the pipe's.** The strip then lies flat in the nozzle's wall at its sides, with less than the 20 degrees that a sweep needs: 17 at a bore of 0.985 of the pipe's and 0.63 of its wall.
- **A nozzle whose end inside lies half in the wall.** It is refused as before. Nozzles that protrude farther work.
- **Pads.** The edge of a pad is across from no edge. The cuts of [cut.md](cut.md) serve there, for nozzles that aren't as wide.
- **Leaning branches keep a sharp corner.** Where a branch leans by 45 degrees, the material has 45 degrees at one place. Both pieces share it, and the least scaled Jacobian is 0.24 to 0.3.

## Sources

1. Sandia National Laboratories, *Cubit 15.9 User Documentation*, "Example 4. Using the Loft command" and "Web Cutting".
2. Sun, Tierney, Armstrong, Robinson, *An enhanced approach to automatic decomposition of thin-walled components for hexahedral-dominant meshing*, Engineering with Computers 34 (2018) 431-447.
3. Wallner, *Ruled surfaces and developable surfaces*, lecture notes, TU Graz.

The rule for the lines is our own.
