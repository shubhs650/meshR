# Sides with steps

Reads the sides of a solid as one net of rows and columns, also if its edges make steps at different heights around it. Code: `crates/mesh_hex/src/wall.rs`, with `counts.rs`, `columns.rs` and `rough.rs`. Tests:
`tests/walls_test.rs`, and the family `walls` in the corpus.

[sweep.md](sweep.md) follows the sides of a solid in rings: every face between the source and the target belongs to one step, all faces of a step are side by side, and each has as many edges below as above. A plain block fails that as soon as
the edges of its neighbours divide its sides. Every cut that ends at a face does this, so it is what keeps most of the pieces from being swept that a search for cuts leaves over. The mesh doesn't need any of it: the elements around a sweep are rows and
columns, and an edge has to run along a row or a column, wherever it begins and ends.

**Input** a solid, with some faces as its source and some as its target. **Output** its other faces with four sides each, which numbers of segments have to be equal, and the edges that lead from one end to the other; or that there is no such net.

## 1. Corners

In a net, each corner of a face takes one, two or three quarters of the way around its vertex: one where the face has a corner, two where it goes straight on, and three at an inner corner. It is a net if

- the quarters at each vertex add up to four, or to two if the vertex is at the source or the target, whose edges run along a row;
- each face with one loop turns once around: with n corners they have 2n - 4 quarters together;
- each loop of a face with two loops goes straight on: it has 2n.

The angles of the faces say which corner has how many, but only roughly: a side that leans has 60 degrees at one corner and 120 at the next. So all of them are chosen at once, as the numbers that fit the three rules and differ the least from the
angles, by the sum of the squares. That is a flow of least cost from the vertices to the loops: each corner starts with the number nearest to its angle, and then one quarter after the other goes the cheapest way from where there are too many to where one is missing. Tamassia (1987) draws graphs on a grid by the
same flow, where faces and vertices trade the same quarters. A quarter gets between 20 and 160 degrees.

If no numbers fit the rules, the solid has no net between these two ends. That is so for a side with three corners, and for an edge from the source to the target that a face has on both sides. It also counts as none if more than eight corners would need another number than the nearest one, besides those whose angles are
more than 30 degrees from any right one. Their elements would be bad, and in large solids the flow takes long to find that nothing fits.

## 2. Rows and columns

From an edge of the source on, each corner tells whether the next edge of the face goes on along the row or turns up or down. All faces are walked like this, from neighbour to neighbour. It is what the solid needs if

- the edges at the target run along a row, with the side below them,
- each part of the side has the source on one end and the target on the other, once,
- layers turn by no more than 70 degrees where they pass an edge along a row, as for all sweeps.

A face without inner corners has four sides then, each of one or more edges. One with inner corners is refused for now.

## 3. Numbers

Opposite sides of a face need the same number of segments. Two single edges across from each other are in one class and have their nodes at the same parts, as for all sweeps. If one of the sides has more edges than the other, the sums have to be equal.
The smaller sum grows, one segment after the other, on the edge whose segments are the longest for what is wanted. An edge across from several puts its nodes where these have theirs.

If both sides have as many edges, and the vertices between them are about across from each other, the edges belong to each other one by one. That gives the best rows, but it can be wrong: three steps around a tube, each at a height of its own, would all have to be at one height,
and no numbers fit. If none fit, or the layers would lean too much, a second try leaves these pairs out, and only the sums have to be equal.

The number of layers is the sum along any way up from the source to the target. The rules above make it the same for all ways of one part of the side. Different parts, like the outside and a hole, are made equal as in [sweep.md](sweep.md). A part without a step on its way up has its rows
where the part with the most steps has them, so that no layer leans between a plain hole and a stepped outside.

A source with four corners gets a net too if its opposite sides have different numbers of edges.

## 4. Nodes

Each face gets a net between its four sides. Then every node at the source is followed up from cell to cell, across all faces, to the target. That gives the columns, and with them which node of the target is across from which one of the source.
The rest goes as for all sweeps.

## 5. How good it will be

The strain of such a sweep comes from a rough mesh of its sides, with elements of the size that is asked for: the numbers as above, the nodes at equal parts of each edge, and flat cells between them. It is the largest of

| What | Is 1 at |
|---|---|
| how far a corner of a cell is off a right angle, and how far the ends are | 50 degrees |
| how much a layer leans between two columns, on whatever part of the side they are | 20 degrees |
| how many times as long one column is as another | 5 |
| how many times as far apart two parts of the side are at one end as at the other | 2.2 |

## Where it is used

Only where nothing else works. A solid that can be swept in rings is, and the search for cuts first tries to find pieces that all can. If it fails, it goes on from where it ended with sides like these, and then from the beginning. The last search takes many steps that the first one took,
so what came out of each is kept, up to 100,000 faces.

Before any of that, faces that lie on one surface are merged, as for all cuts. A step between two of them is gone then, and with it the many elements that it would cost.

Most solids have many pairs of faces that could be the ends. The quarters of all vertices of the sides have to be as many as their loops need together. Both sums follow from those of the whole solid less those of its ends, so a pair is ruled out without a look at the sides. In an ABC model with 371 faces and 62,489 pairs
that took one look from 3.5 s to less than 0.1 s.

## What it can't do

- **Ends of several faces** whose edges reach the sides, unless each edge at the source has one edge above it all the way up.
- **Edges that lie within a side**, unless they are closed outlines of something that stands there, like a round boss: [graft.md](graft.md) has those. A line that ends within a side, or half a circle at its edge, needs a cut.
- **Leaning rows.** Where edges end at different heights on opposite sides of the solid, layers lean. The strain tells of it, and the search then looks for more cuts.

## Sources

- R. Tamassia, *On embedding a graph in the grid with the minimum number of bends*, SIAM Journal on Computing 16 (1987), 421-444, [doi:10.1137/0216030](https://doi.org/10.1137/0216030).
- E. Ruiz-Gironés, J. Sarrate, *Generation of structured meshes in multiply connected surfaces using submapping*, Advances in Engineering Software 41 (2010), 379-387,
  [doi:10.1016/j.advengsoft.2009.06.009](https://doi.org/10.1016/j.advengsoft.2009.06.009). They sort the edges of one surface by its angles and make sums equal.
- D. R. White, S. Saigal, S. J. Owen, *CCSweep: automatic decomposition of multi-sweep volumes*, Engineering with Computers 20 (2004), 222-236, [doi:10.1007/s00366-004-0290-6](https://doi.org/10.1007/s00366-004-0290-6). Their sweeps have such sides too.
- S. A. Mitchell, *Incremental interval assignment by integer linear algebra*, 2021, [paper](https://internationalmeshingroundtable.com/assets/papers/2021/20-Mitchell.pdf). Solves the same equations exactly, where ours only ever grows the numbers.

The abstracts of the second and third were read, and the constraints in the fourth. The first was known from general knowledge, and its record was looked up. The rules above follow from counting angles and are ours.
