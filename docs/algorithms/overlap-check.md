# Checking solids that overlap

Code: `crates/meshcheck/src/overlaps.rs`. Tests: `tests/overlap_test.rs`.

The checker shows that no two elements overlap ([tet-check.md](tet-check.md), [hex-check.md](hex-check.md)). With `overlap keep` some do, on purpose, so the file has a list of pairs of bodies that may be in the same place.
Nothing else is excused.

## What is established

For a file with pairs:

1. Each pair is there once and has two bodies of solid elements, and those have no node in common (`bad-overlap`). With a common node they would hold on to each other there and nowhere else.
2. All elements are judged by themselves, as without pairs.
3. Two nodes may be in one place only if all bodies of one are named with all bodies of the other (`coincident-nodes`). So a crack in a body, or between bodies that nobody named, is still found.
4. **For every set of bodies without a pair among them, the mesh of these bodies alone is valid**, with all rules: faces, skins that don't cross, nothing inside something else, ties, volumes. Not all such sets are tried. It is enough
   that every body is in one of those that are, and every two bodies that no pair names are in one together. Then no two elements of one body overlap, nor do any of two bodies that aren't named, since each of these is a statement
   about at most two bodies, and it is shown in the set that has both.
5. The number of parts, links, springs and masses are judged for the whole file ([joined-check.md](joined-check.md)).

The sets are chosen one after the other: each begins with two bodies that weren't together yet and takes in all others that no pair forbids. An assembly in which few pairs overlap needs two or three.

## What it doesn't cover

- That the named pairs do overlap. A pair that is named without need is accepted, so the report of the engine is where to look. The engine names only pairs whose meshes meet.
- How much both have in common. The engine reports it, by a sum over lines, and nobody proves it.
- Whether contact, an interference fit or a cut is right for the part.
