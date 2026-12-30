# Cuts along straight lines across a wall

Cuts a wall from edges with an inner corner to the edges across from them. Used by `cut from EDGES to EDGES` in a job, and tried by `cut corners` ([cut.md](cut.md)). Code: `crates/partition/src/ruled.rs` for the surface between two edges, and `crates/partition/src/strip.rs` for
rows of edges and the cut. Tests: `tests/ruled_test.rs`, `tests/strip_test.rs`, and the wide nozzles and tees of the corpus.

Where a nozzle is much narrower than its pipe, the nozzle's own cylinder goes on through the pipe's wall and parts them well. Where it is nearly as wide, that cylinder runs along in the wall beside the bore, and leaves slivers or never comes out. Where both are equally wide, the
two planes in which the edges lie do it. Between 84 and 99% of the pipe's width there was no cut at all. What a person draws there is the joint that a welder would cut: from the edge outside, where both pipes meet, straight through the wall to the edge inside.

Programs in which a person cuts have a tool for this. Cubit cuts along a body that is lofted between two surfaces [1], and Sun et al. fill the space between edges of thin parts to get faces to cut along [2]. We need a surface with a formula, since later steps
follow it, so it is a ruled one [3], as a spline.

**Input** a solid and two rows of its edges, each either closed or with two ends. **Output** the pieces on both sides of new faces between the rows, or a reason why there are none.

## The lines between two edges

1. **A line for each place of the first edge.** It goes to the place `s` on the second edge where it leans equally to both: with the point `a` and the direction `t` on the first edge, and `b` and `u` on the second one, `(b - a) · (t + u) = 0`. Newton's method finds `s`, starting from the place nearest to `a`.
   Between a curve and one at a constant distance from it these are the shortest ways. The rule is the same from both edges, and it depends on the curves only and not on their parameters.
2. **Ends.** Two edges that don't close, as in half a model, have to give lines from end to end. Those lean as they do, so the right side isn't 0 but goes evenly from what it is at one end to what it is at the other, by the distances to both ends. A line there may lean by 70 degrees at most, since elements need corners of 20.
3. **They have to go the same way.** From one line to the next, both ends move in the same direction, and neither one more than 20 times as far as the other. Otherwise the edges aren't across from each other.

## The surface

It has the degree 5 along the edges and 1 across. Each piece takes over the place, the direction and the bend of both edges at its two ends. It is halved until three places between them are on the edges as well, to 1e-7 of the solid's size, which a cut takes for the same. It starts from eight pieces and not from the knots of the edges,
which in files come every few degrees and mean nothing. The nozzles that we tried end up with about 40 pieces where the files have 124, and each later step takes less time.

How fast the second end moves changes with the bends of both curves, and these jump a little in files. That change is taken from lines a 64th of the edge away on both sides, so that the surface is smooth where the file isn't. Neighbouring pieces use the same value, so it only moves lines along the edges a little.

The surface goes on past both edges by a twentieth of its width, and at open ends by a twentieth of the first edge, so that places on the edges aren't at its very end. More would make lines cross out there that don't between the edges, and short sides between corners would be refused.

The surface is refused if its normals on both sides of the wall point in opposite directions somewhere, since its lines cross then.

## Rows of edges

Two pipes of the same bore and different walls meet inside in two halves of ellipses with a corner where they touch, and outside in one curve without any. So one edge isn't always across from one edge, and the lines at which faces meet are found first.

1. **A line at each corner** of both rows, the sharpest ones first. A row has no direction there, and the mean of the two on both sides takes its place in the rule above. The place across is found by steps along the other row, from the nearest place to where the lean changes its sign, and
   then by halving. If the sign changes at a corner of the other row, that corner is the place. Those that find a corner in this way go before all others, since the other corner may find a place beside them by itself.
2. **A line at each other vertex**, where a row turns by less than 20 degrees. It goes where the surface between the two lines beside it has one anyway, by rule 2 above, so such a vertex changes nothing about the shape of the cut.
3. **Few vertices.** If a vertex without a line is within a tenth of the line's length of the place, the line ends there. Else the edge is parted at the place.
4. **They must not cross.** Along both rows the lines have to come in the same order.
5. **A face between each line and the next one**, on the surface of straight lines between the two edges there. Two closed edges without vertices have one face all around.

## The cut

The new faces are put between the edges as they are, and what is on both sides of them becomes a piece by the angles around each edge, like in [cut.md](cut.md). A first version followed the surface through the solid, as is done for planes and cylinders, to find the same edges once more. That took 2 to 10 times as long,
and couldn't end at a corner that only one side has.

What following would have found out is looked for at six places along each face:

- the line there leads into the material at both ends, at 10 degrees or more from the faces beside it,
- it goes through no face of the solid: along the line, the side of each face changes nowhere within that face.

A hole that is so narrow that it is between two of these places isn't seen. If it leads from the outside of one piece to that of the other one, both are still one piece, and the cut is refused as `not-parted`. If it ends within the wall, the pieces are in each other there, and no mesh of them is given out: `bodies-overlap`.

Where the rows have ends, as in half a model, the lines there have to lie on a face, which they divide, or on an edge that is there already.

## Where it is tried

From each row of edges with inner corners, as long as it gets, and from each single edge of rows with ends. Closed rows are compared with all loops of faces, and others with what is between the vertices nearest to their ends on the faces there. The nearest one for which all of the above holds is taken, if its lines are no longer than a quarter of
the first row. If all edges of both rows are straight lines or circles, the surfaces in [cut.md](cut.md) do. Whoever asks for it by `cut from` may cut between those as well, and across walls of any width.

## Straight down through the wall of one of the two

Where a branch leans, the lines from the edge outside to the one inside lean with it. At the sharp side they run along in the wall of the pipe, and at the blunt side both ends are close together. A welder would cut straight through the wall of the pipe there, wherever the branch ends inside. So a second kind of cut takes only one row
of edges, and one of the two faces that meet at it. The other row doesn't exist before: it is drawn on the other side of the wall. Code: `crates/partition/src/square.rs`.

1. **Which face.** Each surface that goes along at one side of the whole row, as the pipe's outside or the branch's. If the material has 270 degrees all along the row, within 20, there is nothing to gain: the other surface goes on through the wall at a right angle, and [cut.md](cut.md) cuts along that.
2. **Where it comes out.** From 25 places on each edge, against the normal of that surface to the nearest face there. The way has to be the shortest one to that face too, to 5 degrees, so both sides of the wall are parallel or nearly so, and no longer than a strip may be.
3. **Away from what is there.** The bore of the branch cuts the inside of the pipe too, and beside it the place below an edge may lie over the hole, or on its rim. Each place is moved away from the rim until it is half of the wall's width inside, by `(d + r + sqrt((d - r)^2 + (r / 2)^2)) / 2` for a place that was `d` inside, with `r` for the
   half of the width. So whatever is farther in hardly moves, and the row has no kink where that begins.
4. **The row over there** is the curve through these places on the face. Then the lines, the surfaces between both rows and the cut are those from above.

## Which side is meshed first

Both sides of a wall get the same cells ([sweep.md](sweep.md)). Where one side has a right corner and the other goes straight on, a cell that fits the corner has 180 degrees on the other side. So the side that is meshed first matters: with the same outside and walls of 5 and 6, the least scaled Jacobian was 0.09 from the outside
and is 0.29 from the inside. The rule for that is in [sweep.md](sweep.md), part 3.

## What it can't do

- **Walls that differ much where one side is even.** Of two pipes with a radius of 50 outside, the lines at the corner are longer than the wall is thick, since the other edge is farther up there. With the same bore, walls of 6 and 4 work and 6 and 3 don't. With the same outside, 5 and 7 work and 4 and 6 don't. In thin
  walls it is less: the tangent of the angle between the line and the wall is t / sqrt(2 r d), with the thinner wall t, the radius r and the difference d. For 20 degrees in a wall of a hundredth of the radius, the walls may differ by 4%.
- **A wide nozzle with a much thinner wall than the pipe's.** The strip then lies flat in the nozzle's wall at its sides, with less than the 20 degrees that a sweep needs: 17 at a bore of 0.985 of the pipe's and 0.63 of its wall.
- **A nozzle whose end inside lies half in the wall.** It is refused as before. Nozzles that protrude farther work.
- **Pads.** The edge of a pad is across from no edge. The cuts of [cut.md](cut.md) serve there, for nozzles that aren't as wide.
- **Leaning branches keep a sharp corner.** Where a branch leans by 45 degrees, the material has 45 degrees at one place. Both pieces share it, and the least scaled Jacobian is 0.24 to 0.3.
- **Ends on bent faces.** A line at the end of a row has to be straight on its face, so it isn't cut where an earlier cut along a cylinder parted the wall.

## Sources

1. Sandia National Laboratories, *Cubit 15.9 User Documentation*, "Example 4. Using the Loft command".
2. Sun, Tierney, Armstrong, Robinson, *An enhanced approach to automatic decomposition of thin-walled components for hexahedral-dominant meshing*, Engineering with Computers 34 (2018) 431-447.
3. Wallner, *Ruled surfaces and developable surfaces*, lecture notes, TU Graz.

The rule for the lines is our own.
