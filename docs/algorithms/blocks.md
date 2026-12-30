# A block at each corner

Fills a solid that has no direction to be swept in, such as a tetrahedron, an eighth of a ball or the piece where the roundings of two edges meet. Each corner of the solid gets one block with six sides, and each block
is swept. Code: `crates/partition/src/blocks.rs`. Tests: `tests/blocks_test.rs`, and `tetrahedron`, `octahedron`, `chamfered_corner`, `mitred_corner`,
`two_cylinders_common`, `eighth_of_ball`, `quarter_of_ball`, `round_edges_two` and `block_drilled_across` in the corpus.

**Input** a solid of a draft without inner corners, at whose corners three or four sides meet. **Output** the draft with its blocks. They share the new faces, and a solid beside it that shares one of its sides gets the lines on it.

## Method

This is midpoint subdivision [Li, McKeag, Armstrong 1995].

1. **Sides, ridges, corners.** Faces that go on into each other without a bend are one side of the solid. Edges that bend are its ridges, and a ridge goes on past a vertex where only two sides meet. A corner is where three or more
   meet. A side may have lines on it from before, if they lead from one vertex to the middles of all its ridges, which is what a neighbour in blocks leaves there.
2. **Cuts before that.** A side with only two ridges, like that of an orange's slice, is parted by a plane through the middles of both, square to them. A corner with four sides is parted by a plane through two of its four edges that
   have no side in common. Of the two planes that do so the one is taken whose blocks have the best shape. An octahedron needs two cuts one after the other, and becomes four tetrahedra. What two equal round bars that cross have in common is cut
   through the middle, and then each half further, since its corner on top has four sides.
3. **Places.** The middle of a ridge is where half of its length is behind it. The centre of a side is the mean of the middles of its ridges, on the side's surface. The centre of the solid is the mean of those of its sides.
4. **Shape.** Each block has a corner of the solid, the middles of its three ridges, the centres of its three sides and the centre of the solid. The least scaled Jacobian at its eight corners, with straight edges, has
   to be above 0. Otherwise nothing is done, and the solid stays as it was. Whether the elements will be good is for the search to judge, as for every other cut.
5. **Faces.** For each ridge there is a new face between two blocks. It leads from the centre of the solid to that of one side, on to the middle of the ridge, and back over the other side. If these four lines are in one plane, the face
   is flat. Otherwise it is the surface that has the four lines as its border and bends no more than they do [Coons 1967]. The lines are written as cubic curves in pieces that touch, which have
   the direction of the line at each end of a piece, so the surface is a B-spline of degree 3 in both directions. It goes on past its border by a twentieth of its width.
6. **Parting.** The new lines part the sides, and the new faces part the solid. There have to be as many pieces as there are corners.

The number of corners, sides and ridges has to agree with that of a solid without a hole through it: corners plus sides is ridges plus two.

## In the search for cuts

`cut corners` and the planner try blocks where no cut helped any more. What is beside a solid in blocks gets lines on the side that both share. It then needs lines or vertices across from them, a cut along a line that leads from
one ridge to another, or blocks of its own, whichever comes first in this order. All of it is kept only if less of the model is left that can't be swept.

Where a chamfer or a rounding meets others at a corner, planes at the three edges of the small face there cut everything in the model first. The piece at the corner is then a tetrahedron or an eighth of a ball, and those along the
edges can be swept. Where two roundings meet in an edge, above a sharp edge of the solid, there is no small face, and the planes go along the lines where these roundings begin. The piece at the corner is then half of what crossing bars
have in common. If such a small face is round, this end of the search is meshed also where everything can be swept without it, and the better of the two meshes is taken. A layer around a round corner leans in a way that the strain
doesn't see: a block with three rounded edges had a worst corner of 0.24 in first order and 0.01 in second, and has 0.74 in both with blocks.

## What is refused

A solid with an inner corner, with a corner where five or more sides meet, with a side that has more than 6 ridges or a hole, or with more than 16 corners stays as it is. The search goes on without blocks, and its reason
is `no-cuts-found` as before.

## What can go wrong

- **Long and thin solids.** The blocks are as long and as thin as the solid. A tetrahedron with a sharp corner has a block with the same sharp corner.
- **Lines go on through the model.** A block at a corner parts all three of its sides, so its neighbours need lines as well, up to the surface of the model. A solid whose sides are parted in three directions at once can't be swept, and it
  only gets blocks itself if the lines on it come from the middles of its ridges.

## Sources

- T. S. Li, R. M. McKeag, C. G. Armstrong, "Hexahedral meshing using midpoint subdivision and integer programming", Computer Methods in Applied Mechanics and Engineering 124(1-2), from page 171, 1995. Only the division into one block
  for each corner is from there. The search and the order of the steps are ours.
- S. A. Coons, "Surfaces for Computer-Aided Design of Space Forms", MIT Project MAC TR-41, 1967, for a surface between four curves.

The records were looked up on 2026-12-30, in the list of references of a later paper at Crossref (doi:10.1007/978-3-319-02335-9_12) and at MIT's DSpace (MIT-LCS-TR-041). The papers weren't read again. The first is doi:10.1016/0045-7825(94)00758-F.
