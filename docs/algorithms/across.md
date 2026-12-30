# Vertices and lines across from others

Gives a solid the vertices and the lines that keep it from being swept because nothing is across from the ones that it has. Code: `missing` in `crates/mesh_hex/src/sweep.rs` with `turn.rs` and `opposite.rs`, and `matched` in
`crates/partition/src/decompose.rs` with `opposite.rs`. Tests: `tests/across_test.rs`, and `bracket_on_shell` and `ribs_on_shell` in the corpus.

A sweep needs as many edges below each side of a solid as above it, since rows of nodes lead from one to the other ([sweep.md](sweep.md)). Cuts that end at a face break that: the rib of a bracket cut off its
shell leaves two corners on the edge where the course above meets the one below, and the lower course has no such corners at its other end. Another cut through the lower course would mend it, and pass on the same trouble. A vertex on its lower edge is enough,
and changes no shape.

The same holds for lines. What is welded on a wall is cut off along the wall's surface, and leaves its outline there. The wall can be swept from one side to the other only if its other side has the same outline. Cuts through the wall along each side of that outline
do it too, but each one runs on until it meets something, and a rib on a base plate on a shell ends in 14 pieces with thin wedges between them. With the outline drawn on the far side of the shell there are three: the shell, the plate and the rib.

**Input** a solid that can't be swept. **Output** places on its edges, or edges of one end to be drawn on the other.

## Which vertices are missing

Each way to sweep the solid is followed as in [sweep.md](sweep.md), and where two sides that should be across from each other have different numbers of edges, their vertices are compared:

1. **Sides between two corners.** For each vertex, the place across is the nearest one on the other side, or that at the same part of the length if the nearest is an end.
2. **Loops.** Both loops of a side that goes all around are turned against each other as they are for the mesh, and the place across follows from that.
3. **Ends.** Edges of the source and the target with bands between them are known pairs. What lies between two such pairs is compared like a side.
4. Two vertices are a pair if each is the nearest one to the other and they are off by no more than 0.35 of the way between both sides, which is what a sweep allows. Every other vertex is missing on the other side.
5. If the side turns by more than 30 degrees at a vertex that is missing across, that is a corner of the solid, as at a step. A vertex wouldn't help, and this way to sweep is left out.
6. **One vertex for two faces.** Both faces beside an edge may lack a vertex on it, at places that differ by rounding. The second one isn't set if there is a vertex within twice the tolerance of its place.

All sides of one level are compared before that way ends, so a solid usually gets all of its vertices in one or two rounds. The ways that came furthest are tried first.

## Which lines are missing

Two groups of faces may be the ends of a sweep and have different numbers of faces, or as many that don't fit. If the faces between them lead from one to the other all around, only lines inside the ends are missing.

1. For a place of one end it is said below where it belongs at the other one. An edge is inside an end if it is between two of its faces. It is there at the other end too if five places on it belong within 0.35 of the way there of some edge inside that end.
2. The edges of one end that aren't there at the other one are missing. Each two groups are looked at in both orders, so if both ends have such edges, those of one are drawn first, and the others in the next round.
3. If the walls between the ends, or those below a missing line, would lean by more than 63 degrees, the elements would be useless, and this way to sweep is left out.

If the vertices on the outlines don't fit yet, those are missing first, and the lines are looked at once they are there.

## Where a place belongs

Between parallel planes, cylinders around one axis and balls around one middle, a place belongs at the nearest place of the other end. Where a wall between the ends leans, as at the side of a trapezoid or in the bore of a nozzle that isn't square to its shell, its edge is elsewhere. A line beside that wall has to follow, or it comes too near on
one side. The straight bore of a nozzle does the same to a round shell, whose nearest places lean by up to the angle that the bore takes up.

So each edge around the ends, and each line that both ends have, says by how much it is off the nearest places. For any other place,

1. the affine move that fits these best is taken, and
2. what is left of them is shared out by the integral of 1/r² along the edges, where r is the distance to the place. One more share, of π / h with h the way to the other end, counts for no move at all.

The share of a straight edge at a distance r is π / r as well, so a line that is nearer to an edge than h follows it for more than half, and one that is far from all edges doesn't. With whole moves at any distance, elements between a stub and its shell leaned more than they had to: 0.53 in place of 0.66 for a nozzle that leans by 30 degrees,
and without any the outline touched its bore.

How far to go along a line that both ends have is known only from its ends. If one edge at the other end has both of them, equal parts of the two edges belong together. If the line is divided there in another way, its places belong at the nearest ones on it.

The nearest place is looked for on the faces of the other end. The surface of a head goes on into its shell, and the plane of a flat bottom goes on everywhere, so a place on a surface counts only within the loops of its face.

## How a line is drawn

If the places where it belongs are the nearest ones, the line is made of the points of the other surface that are nearest to the edge, so it is a straight line or an arc again. Otherwise it is made of those that are nearest to a cubic spline through 25 places, which is an arc or straight if that fits.

All new lines of a surface then divide its faces, by the same steps that carry lines through layers ([layers.md](layers.md)): lines that cross others get a vertex there, and what lies on an edge or at a vertex within the tolerance becomes that. Where the outline
of a boss goes over the edge between a shell and its head, that edge is missing on the other side too, so it is drawn first and the outline in the next round. A line that still goes over to another surface isn't drawn, and that way to sweep is left out. So is one where
a face gets a corner of less than 30 degrees at a new line, since elements there would be flat. Where the line that it comes from already makes such a corner, as
the outline of a neighbour that ends at a flat angle, the new one may have it too: no other way does without it. Such a sweep has a strain of 30 degrees over that corner, so the search still looks for cuts that leave better elements. A narrow corner at a line that nobody drew doesn't count, since no cut takes it away.

## Who gets them

A new vertex is on an edge that other solids share, and one of these may lack a vertex itself afterwards. Of up to three ways that do for the solid itself, the first one that spoils none of these is taken, and otherwise the one that leaves the least that can't be swept. The spoilt ones are looked at next, and so on, up to 60 of them. It ends at solids that the vertex runs around in a circle, or that are swept along the edge. If
the volume that can't be swept is less in the end, all of these vertices stay, and otherwise none does.

A line is on a face that another solid may have too, and then goes on through that one in the same way. It ends at a face that nothing else touches.

The search in `cut corners` ([cut.md](cut.md)) does this before any cut, if that is enough, and each time no cut helps any more. It also does it after each cut that it tries, for the pieces of that cut, so a cut along the outside of a shell counts as what it is worth with the lines on the inside.
Vertices are tried before lines, up to three ways of each. Both are also tried on solids that could be swept only with elements that are too skewed.

Lines aren't always better than cuts. A line across a wall that leans gives a piece that leans, where a cut would have been square. So a piece with such lines counts as good only if its strain is 0.6 at most, where 1 is allowed otherwise ([cut.md](cut.md)), and above that half of its volume
counts as left over. If something is left over when a search with lines ends, it is done again with lines only at its end, and the better one of the two stays. A solid that can't be swept with any vertices or lines is remembered, and asked only once.

The names of these vertices and lines begin with "across from". A later search, for this solid or another one, starts by merging edges and faces that go straight on, and leaves these as they are.

## What it can't do

- **Lines at a side.** Where the edge of a neighbour runs across a side between the ends, the side has two faces in place of one there. That needs a cut, or steps ([walls.md](walls.md)).
- **Lines from one surface to another.** Where a line crosses the edge between two surfaces on the other side, and that edge itself can't be drawn on this side, it isn't drawn.
- **Ends that turn.** The nearest place is across from another one only where both ends face each other. The two ends of an elbow don't.
- **Where it goes.** Which of several ways is taken may depend on the order of the faces in the file. Each is checked like any other sweep.
- **Close vertices.** Two that are nearly across from each other, but more than 0.35 of the wall's thickness off, get one each, and the elements between them are narrow.

## Sources

White, Saigal and Owen, *CCSweep: automatic decomposition of multi-sweep volumes*, Engineering with Computers 20 (2004) 222-236, and Ruiz-Gironés, Roca and Sarrate, *A new procedure to compute imprints in multi-sweeping algorithms*, Proceedings of the 18th International Meshing
Roundtable (2009) 281-299, project the faces of one end through a volume onto the other end too, and divide the faces there. They do it to split one volume with several ends at different heights into sweeps. Here cuts do that, and the lines only make both ends of a piece alike. Both fit
an affine map to the outlines, as sweeps do ([sweep.md](sweep.md)). To share out by distance what such a map leaves is Shepard's method (*A two-dimensional interpolation function for irregularly-spaced data*, Proceedings of the 23rd ACM National Conference (1968) 517-524, [doi](https://doi.org/10.1145/800186.810616)), taken over lines in place of points. The share for no
move, the rules for what is there already and those for when a line is refused are our own.

There is no source for the method with vertices. That opposite sides need equal numbers, and that this runs on through neighbours, is the interval assignment of Mitchell (2000), who works with numbers of segments and not with vertices.
