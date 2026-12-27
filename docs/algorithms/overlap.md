# Bodies in the same place

Code: `crates/partition/src/overlap.rs`, `crates/assembly/src/{contact,meet}.rs`, `crates/mesh_mixed/src/{groups,overlaps}.rs`. Tests: `tests/overlap_cut_test.rs`, `tests/overlap_test.rs`, `tests/job_test.rs`, and the family `overlaps` of the corpus.

Assemblies often have solids that run into each other: a bolt drawn with its full thickness in a hole as narrow as the thread's core, a weld that goes into the plate, a press fit. Two bodies can't be in one place, so a mesh that
says nothing about it would be wrong, and the refusal is `bodies-overlap`. Which of them should have the common part, only the user knows. So nothing is done unless the job asks for it, and there are three ways:

| Step | What becomes of the common part | Nodes |
|---|---|---|
| `overlap cut [A by B]` | one solid loses it: the larger one of each pair, or those before `by` | shared at the faces between them |
| `overlap unite` | the same, and both become one solid afterwards | one solid |
| `overlap keep` | both have it | each solid has its own, and nothing joins them there |

Solids that only touch still need a word on whether they are joined after `overlap keep`, such as `share`. With `overlap keep touching` nothing joins them either. That also helps where they touch in a way that `share` can't
work out.

`keep` is what other programs do when they mesh each part for itself: the solver then treats the overlap as contact, or as an interference fit. The mesh names each pair, about how much both have, and where.

## Cutting

First every two solids whose boxes meet are asked whether they have anything in common, on all threads. Most don't, and what is left of a solid later has nothing in common with those either. The others take their turn one after the
other, the largest solid first. Volumes that agree in nine digits count as the same, and then the later solid in the file loses. All cuts together are one step, so either every pair is done or nothing has changed.

For each such pair:

1. Faces of both on one surface with a common area become one face there, as in [touching.md](touching.md).
2. Each face of one that meets a face of the other gets the line in which they meet, from [cut.md](cut.md)'s cutter: the surface of the second face cuts the first one. The parts of the line that are near the second
   face are drawn on both, with one edge for both. So after this step both solids have the same edges where their skins cross, and no face crosses another one.
3. Parts of a skin that hang together without crossing those edges are on one side of the other solid. Up to five places clear of it, which means ten tolerances away, are asked on which side they are. All have to agree.
   The nearest place of the other skin decides: the side of its normal there, or of the sum of both normals on an edge. At a vertex that isn't known, and another place is taken.
   Boxes around faces and edges say which of them can't be the nearest. Without those around edges, a place beside a face with many curved edges asked every one of them.
4. What is left of the solid that loses is made of its parts outside of the other one, and of that one's parts inside of it, turned around. Faces that both have stay if the solids are on different sides of them. They may have had one before
   their turn, on the same side: when a third solid has lost a part to each of them.
5. **The result has to close**: at each of its edges as many faces run along it one way as the other way. If a line is missing, it doesn't, and the step is refused with the place. This is what makes the rest safe: a wrong
   line or a wrong side can't give a closed skin with a face for each part of it, but for whole skins that don't cross, and those are step 3's.
6. The closed skins are sorted into solids and their hollows. A solid may fall into pieces, `name/1`, `name/2` and so on, or have nothing left.

If this fails, it is tried with a tenth and a hundredth of the tolerance. Round faces that touch almost along a line have edges that are one with a large tolerance and two with a small one, and either is right if the solids close.

## Edges that are one for a while

Two edges that run beside each other within the tolerance and then part, as at a tangent, are cut where they part. The place is where the distance passes 0.9 of the tolerance, so what is merged is within it.
Below a length of ten tolerances edges at an angle always run beside each other, and that isn't a reason to refuse.

## Meshing by themselves

1. The step says which solids may be in the same place, and which pairs surely are: a place 20 tolerances behind a face of one is clearly inside of both, or both have faces with a common area and the material on the same side.
   All later steps leave those pairs alone: `share` and `tie` don't join them, and the search for forgotten joints doesn't ask for them.
2. When volumes are filled with tetrahedra, solids that touch or share faces go together, since their skins must not cross. Solids of `overlap keep` that don't hang together are filled apart, each in a triangulation of its own.
3. Afterwards the meshes say which pairs are in the same place, also small ones that step 1 missed. Lines along each axis, 96 by 96, go through the box that both have in common, and what is in both on each line is summed up. The
   median of the three sums is the volume that is reported, and the middle of the longest stretch is the place. Curved sides of elements are divided into four parts each way for this. If no line finds anything, the facets of both are compared: pairs count as touching if they are closer than
   four steps of the grid and what their curved sides may be off the flat pieces.
4. Each pair goes into the native file, and the checker judges each solid as if the others weren't there ([overlap-check.md](overlap-check.md)). It refuses what step 3 misses.

The volume is a report and not a proof. It has the errors of flat elements, and those of 96 lines: up to 4% for boxes and 2% for pieces of pipes in the tests, and more for parts that are thin against the common box.

## What is refused

| Reason | When |
|---|---|
| `nothing-overlaps` | `cut` or `unite`, and no two of the solids are in the same place |
| `overlap-unclear` | a line where two faces meet can't be drawn, a part isn't clearly on one side, or what is left doesn't close. The place is given. `overlap keep` doesn't need any of this |

## What the tests say

156 sets of up to five boxes, with sides in common planes, have the volumes that a sum over cells gives. Of 400 pairs whose sides are up to 7 tolerances from each other, or at angles as small, 305 come out closed and with the right
volume, and 95 are refused as `overlap-unclear`. What isn't covered by a test of its own is an assembly in which many round parts meet in one place.

## What can go wrong

- **`cut` changes the part.** The report has the volume before and after, and the names of each pair. A press fit loses its interference.
- **Surfaces that agree nearly.** A thread drawn onto its bolt, or two copies of a spline with different knots, are within the tolerance of each other in some places and not in others. Those are refused.
- **`keep` doesn't connect anything.** Solids that only overlap fall apart in the solver unless the user adds contact or ties.
- **A pair that hangs together through a third solid** with `share` is filled together with it. If both overlap, their skins cross and the refusal is `bodies-overlap`.

## Sources

- D. H. Laidlaw, W. B. Trumbore and J. F. Hughes, "Constructive Solid Geometry for Polyhedral Objects", Computer Graphics 20(4), 1986, pages 161-170 ([record](https://cs.brown.edu/~jhughes/papers/Laidlaw-CSG-1986/main.htm), looked up on 2026-12-27; only the abstract was read, and the order is from general knowledge): divide the faces of both where they meet, sort the parts by inside and outside, and turn those of
  the solid that is taken away.
- What other programs do: Abaqus cuts or merges instances only on request, and the user picks the part that is cut
  ([page](https://abaqus-docs.mit.edu/2017/English/SIMACAECAERefMap/simacae-c-asmconcmergehybrid.htm)), and its general contact moves the nodes of small overclosures without strain
  ([page](https://docs.software.vt.edu/abaqusv2024/English/SIMACAEITNRefMap/simaitn-c-genlcontinitializationstd.htm)). Both were read on 2026-12-27.
