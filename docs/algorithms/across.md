# Vertices across from others

Gives a solid the vertices that keep it from being swept because nothing is across from the ones that it has. Code: `missing` in `crates/mesh_hex/src/sweep.rs` with `turn.rs`, and `matched` in
`crates/partition/src/decompose.rs`. Tests: `tests/across_test.rs`, and `bracket_on_shell` in the corpus.

A sweep needs as many edges below each side of a solid as above it, since rows of nodes lead from one to the other ([sweep.md](sweep.md)). Cuts that end at a face break that: the rib of a bracket cut off its
shell leaves two corners on the edge where the course above meets the one below, and the lower course has no such corners at its other end. Another cut through the lower course would mend it, and pass on the same trouble. A vertex on its lower edge is enough,
and changes no shape.

**Input** a solid that can't be swept. **Output** places on its edges.

## What is missing

Each way to sweep the solid is followed as in [sweep.md](sweep.md), and where two sides that should be across from each other have different numbers of edges, their vertices are compared:

1. **Sides between two corners.** For each vertex, the place across is the nearest one on the other side, or that at the same part of the length if the nearest is an end.
2. **Loops.** Both loops of a side that goes all around are turned against each other as they are for the mesh, and the place across follows from that.
3. **Ends.** Edges of the source and the target with bands between them are known pairs. What lies between two such pairs is compared like a side.
4. Two vertices are a pair if each is the nearest one to the other and they are off by no more than 0.35 of the way between both sides, which is what a sweep allows. Every other vertex is missing on the other side.
5. If the side turns by more than 30 degrees at a vertex that is missing across, that is a corner of the solid, as at a step. A vertex wouldn't help, and this way to sweep is left out.

All sides of one level are compared before that way ends, so a solid usually gets all of its vertices in one or two rounds. The ways that came furthest are tried first.

## Who gets them

A new vertex is on an edge that other solids share, and one of these may lack a vertex itself afterwards. Of up to three ways that do for the solid itself, the first one that spoils none of these is taken, and otherwise the one that leaves the least that can't be swept. The spoilt ones are looked at next, and so on, up to 60 of them. It ends at solids that the vertex runs around in a circle, or that are swept along the edge. If
the volume that can't be swept is less in the end, all of these vertices stay, and otherwise none does.

The search in `cut corners` ([cut.md](cut.md)) does this before any cut, if that is enough, and each time no cut helps any more. The names of these vertices begin with "across from a vertex", and later searches leave them where they are, although the edges beside them are smooth.

## What it can't do

- **Lines.** Where the edge of a neighbour runs across a whole side, the side has two faces in place of one, and vertices don't help. That needs a cut.
- **Where it goes.** Which of several ways is taken may depend on the order of the faces in the file. Each is checked like any other sweep.
- **Close vertices.** Two that are nearly across from each other, but more than 0.35 of the wall's thickness off, get one each, and the elements between them are narrow.

## Sources

None for the method. That opposite sides need equal numbers, and that this runs on through neighbours, is the interval assignment of Mitchell (2000), who works with numbers of segments and not with vertices.
