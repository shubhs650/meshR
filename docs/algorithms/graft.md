# Outlines within a side

Sweeps a solid although something stands on its side: a round boss on the rim of a flange, a pipe support on a block, a lug on the edge of a plate. Code: `crates/mesh_hex/src/graft.rs`. Tests: `tests/graft_test.rs`, and
bosses, pipes and lugs in the family `combined` of the corpus.

[sweep.md](sweep.md) needs sides made of rows and columns. Where a neighbour stands in the middle of a side, its outline is a loop in there, and no row or column can follow a circle. If the solid could be swept along the neighbour, the outline would only need to be on the other side too ([across.md](across.md)). With
bolt holes across that way, it can't.

Shepherd and Mitchell (1999) graft a branch onto a trunk: the trunk is swept as if nothing were there, then its mesh is fitted to the outline, and the branch gets the cells within. The same is done here.

**Input** a solid, with some faces as its source and its target, and closed outlines within its sides. **Output** its elements, with cells on both sides of each outline that end there.

## 1. Which outlines

A loop of a side is an outline if one other face is within it, which goes straight on from the side: along each edge the angle between both is within 1 degree of 180, and points within the loop are on the surface of the side, up to a ten-thousandth of the outline's length. That face has no other loop, or the same holds at its
other loop: a pipe has two outlines, one within the other, with a ring between them. The last face within has one loop.

Two outlines within each other need vertices across from each other, by the shortest ways over the ring between them, as the two rings of a side do. If one lacks some, as a circle in a square does, the search for cuts puts them there. A corner may be across from a point where the other outline goes on smoothly.
Faces are followed to the last one before anything is said to be missing: from the ring of a pipe the wall around it goes on in the same way, but that isn't an outline, and vertices put in for it only cost time. Rings around a torus lead back to the first one, which ends the way.

If the side or a face within is an end of the sweep, the outline isn't within a side, and other rules hold. With the outlines left out, ways to sweep are looked for as always, with rings first and then with steps ([walls.md](walls.md)). That is only done if there is no way without it, so solids that could be swept before are swept
as they were.

## 2. A block of cells for each outline

The side gets its net of rows and columns as if there were no outline. For each outline, a block of `k` by `m` cells of this net is chosen whose boundary has as many sides as the outline has segments: `2 (k + m)`. Its nodes go to those of the outline, and all others follow.

- **Which block.** For all numbers `k`, the four nearest places and all turns: the ones whose boundary is the nearest to the outline, by the sum of the squared distances. How far the middles are apart counts as it is, the shape after the block was made as large as the outline, and the difference in size a quarter as much. An
  outline may have half the size of its block, but not less. The six best are tried one after the other, until all cells have a scaled Jacobian of 0.3 or nine tenths of what they had. If none does, the best one stays.
- **Room.** At least one row or column stays between two blocks, and between a block and the edges of the side.
- **Numbers.** A round outline gets a multiple of 8 segments, so that the corners of its block can be halfway between its lowest and its rightmost node, and 8 at least. Any other one gets an even number. Rows and columns are as close as the outline's segments there, and further apart by 0.3 for each length away from it. If no block
  fits, they get closer by a quarter. If all blocks have cells that are turned over, the outline gets half as many segments again. Then everything is counted anew, eight times at most, and after that the reason is `outline-without-room`.
- **Close to an edge.** Between an outline and an edge of the side that is close to it, cells are far wider than high, so they lean a lot if the nodes of the edge aren't across from those of the outline. One with a gap of 0.03 and segments of 0.47 had flat elements for that. So nodes of an edge that an outline is closer to than half a segment move across from its own, the closest ones first, and those between them follow in proportion. The same is done for the later one of two outlines that are close to each other.
- **An outline with four corners**, as that of a lug, keeps its corners: opposite sides get the same numbers, and the block has its corners there.
- **Bodies across.** Where a bar leads from one solid to another, the outline at its other end gets a block with its corners at the nodes across from the first one.

**The other nodes.** What the nodes of the outlines moved is spread over the side as for the target of a sweep, with none at its edges. Then cells that are crooked are evened out as on any face. If some are still bad, all cells of the side are laid anew by the energy of [relax.md](relax.md), which can turn cells back.

## 3. A ring within the outline, and a cap under it

At the corners of its block a round outline goes straight on, so the cell there would have 180 degrees and be flat. So a ring of cells is put between the outline and the block, which gets smaller. Three cells meet at such a node then, with about 60 degrees each, and two at the others. That is the usual net of a disc, a square with a ring
around it. The points of the block are laid by a Coons net between its four sides.

Inside the solid, the elements under the block get a cap in the same way: a layer of elements between them and those around them, below and on all sides. That is a layer as in [wrap.md](wrap.md), open where the block is on the surface. It closes within the solid, so nothing beyond these elements changes, and no element reaches the
ends of the sweep. With an outline within an outline, the ring between them gets rows of cells too, by its size or by the layers of the neighbour that has it as one of its sides, and the cap gets a layer for each row. If a cap has `n` layers, each is as thick as two thirds of what stays below them.

If the outlines on both sides of a wall have one element between them, both blocks are the ends of the same elements, and these get one cap all around. It has the same number of layers at both ends, so a pipe outside and a bar inside are refused as `outline-without-room` until there are three elements through the wall.

An outline with four corners needs no ring and no cap.

The number of elements is known before: the cells of the source for each layer, and for a cap with `n` layers `n (k m + 2 k + 2 m)`. That holds where two cells of the source meet at each node of the side. Where there are three, the one between them belongs to the block too.

The neighbour gets the cells within the outline as its source or target.

## 4. How good it will be

As in [sweep.md](sweep.md), a strain of 1 is as bad as elements may be if another way costs cuts. Three things count:

- **a gap** `g` to an edge or to another outline, with segments of the length `h`: `0.01 h / g`. Gaps cost little since nodes are across from each other there. This only keeps outlines away that touch an edge.
- **a sharp corner** of an outline with less than 150 degrees: 40 over its angle. A cell within the outline has that corner.
- **an inner corner** with more than 210 degrees: 0.27 times the root of the outline's length over its width at the corner. The block has no such corner, so its cells have to go around it.

These numbers come from 61 outlines on a block and on rings, each with three sizes and in both orders. Of the 366 meshes one had an element turned over, which the checker found: an L with legs of 1.5 and elements of 8. The least scaled Jacobian was 0.17 for the 40 outlines that aren't extreme, that of a triangle, and 0.26 for the round
ones. Of 22 pipes and bosses with outlines within each other, 20 meshed in all six ways with 0.26 or more. So did 30 round ones at 1 to 0.01 mm from an edge or from another one, with elements of 3 to 8 mm and 0.19 or more.

## What it can't do

- **Outlines that reach the edge of the side**, such as half a circle, and lines from one edge to another that aren't rows or columns.
- **Several faces within an outline**, as under a boss with two holes.
- **Holes.** A hole in the side isn't an outline, since nothing is within it.
- **Neighbours that are swept past the outline**, unless it has four corners for both, or two of them have a ring between them that is a side of the neighbour.

## Sources

- J. F. Shepherd, S. A. Mitchell and others, *The Graft Tool: an all-hexahedral transition algorithm for creating a multi-directional swept volume mesh*, 8th International Meshing Roundtable, 1999, SAND1999-2540C. [Sandia](https://www.sandia.gov/research/publications/details/the-graft-tool-an-all-hexahedral-transition-algorithm-for-creating-a-multi-1999-09-27/)
- Sandia's patent on it, [US 7,219,039](https://patents.google.com/patent/US7219039), was filed in 2001 and is listed as expired since 2022.
- S. A. Mitchell, T. J. Tautges 1995 on the layer, as in [wrap.md](wrap.md)

The abstract was read, and a summary of the patent's steps. They trace the boundary over the net and move the nearest nodes onto it. That a block is chosen as a whole by its number of sides, and the numbers that follow from that, are our own.
