# Bodies that touch

A STEP file of an assembly has a body for each part, and where two parts touch, each has a face of its own there. A mesh of it falls apart unless something joins them. Used by
`share`, `unite` and `tie` in a job. Crate `assembly`.

**Input** solids and a tolerance. **Output** either solids that share faces, or solids that stay apart, with pairs of faces for ties. All surfaces and curves stay. They are only
divided, and where two lie on each other within the tolerance, one stands for both.

| | `share` | `tie` |
|---|---|---|
| Nodes | the same on both sides | each side has its own |
| Elements | have to fit together on the common face | may differ in shape and size |
| Stress beside it | right | wrong by up to half in the first row, whatever their size |
| Loads and materials | each body keeps its own | the same |

## Which faces lie on each other

Two faces of different bodies do if all places of one that are within reach of the other's surface are on it, up to the tolerance, and if a trial of the steps below leaves them a part in
common. Faces that only touch along a line or at a point have none. Nor do two faces in one plane side by side.

The material has to be on different sides. If it is on the same side, the bodies are in the same place there, and that is `bodies-overlap`, unless the job says what is to become of them ([overlap.md](overlap.md)).

## One line for both

All edges of the faces in question go through these steps together, so that three bodies that meet at a corner get one vertex there.

1. **Vertices** closer than the tolerance become one. An edge with a vertex that near is cut there. The start of a circle means nothing, so it moves.
2. **Crossings.** The distance of an edge from another one changes along it by at most the way along it. So a piece between two places holds no crossing if the distances there add up to more
   than its length, and other pieces are halved until that holds or the sign changes, as in [cut.md](cut.md). The sign says on which side of the other edge the place is, as seen along the
   surface's normal. Bisection then finds the place, and both edges are cut there by one vertex. Where they come within the tolerance without a change of sign, they touch, and are cut at the
   closest place.
3. **Pairs.** Two pieces with the same ends that are within the tolerance of each other all along become one edge.
4. **Faces** are divided along the other's edges that are within them (`virtual_topo::divide_face`).

Then the common parts have the same loops. A closed surface has two parts at the same loop, like the halves of a ball, and the direction of the loop tells them apart.

Some places have to be looked at with care, since the lines of two parts seldom agree to the last digit:

- A place on a face is within the common part only if it is within reach of the other's surface, which is twice the tolerance.
- Whether a line is within a face is asked at the nearest place of the face's edges. If that is a corner, both edges there have to say it, since each alone is right only in front of itself.
- Where the ends of two edges don't quite meet, a short step joins them. Such steps say nothing about the direction of a loop, so no search starts on one, unless it goes along a side that is a
  single point.
- A line that joins two loops of a face is taken where it is clear on which side of the others it runs. Only if there is no such place does an unclear one count.

## Sharing

One face stands for both, with one body in front of it and one behind. A third body can't have it too: that is `bodies-overlap`.

## Uniting

After sharing, a face with two of the chosen bodies beside it is within the material of both together, so it goes, and the bodies become one. Each edge around it then lies between the two faces
that were beside it, one of each body, so the solid is closed. The faces that stay are put together to closed surfaces by their edges. The largest one is the outside, and the others are cavities.
The volume is the sum of the volumes, and the area that of all bodies less twice the common part.

A group with some of the bodies would grow onto the others, and one with a face that goes would lose it. Both are refused.

## Tying

Each body, or each group of bodies that share faces, gets its own copy of all edges and vertices that it had in common with others. So the two faces are alike and lie on each other, and no node
belongs to both. Every node of one side is on the other one, up to the chords of curved faces. That is what a tie needs, and it holds in both directions. Which side follows the other is
decided after meshing: the one with more nodes, since a coarse side that follows a fine one was up to 4% off where the other way was within 0.03% ([joined-check.md](joined-check.md)).

A face that two bodies share already can be tied too. Then the two get a copy each.

Bodies that stay joined through others can't be tied to each other. Their common line would belong to both sides, and that is refused as `still-joined`.

## Bodies that touch and aren't joined

Before meshing, the solids are looked at once more. If two touch in a face, and neither is it shared nor is there a tie, the job is refused as `touching-bodies` with both ways out. Nobody would see it
in the mesh, and each part would be solved for itself.

Once solids are shells or beams, their walls no longer touch: the sheets are half of each wall apart. So the pairs that touch are remembered before `idealise`, also those that overlap or where the
contact isn't clear, since frames are often drawn that way. After all steps, both bodies of each pair have to hang together through common points, ties, links or other bodies. If they don't,
that is `touching-bodies` too. If they only do so through others, the output says how many such pairs there are, as a weld may be missing.

## Skins that cross

Two bodies that touch or overlap without a common face are found when their skins are filled with tetrahedra. Then the nodes near the place, up to 400 of each body, are asked whether they are inside the other
one: the solid angle of its whole skin, as seen from the node, is a full turn inside and nothing outside. The angle of one triangle has a formula, and the sum of them is right for closed skins. If a
node is deeper inside than the skin is off the true surface there, the bodies overlap, and the message names both and says how deep. If none is, they touch, or the gap is too narrow for the elements beside it. All this
only chooses between two refusals, so rounding may decide it.

## What is refused

| Reason | When |
|---|---|
| `nothing-touches` | none of the chosen bodies touch in a face. The nearest gap is given if it is small |
| `bodies-overlap` | two bodies have material in the same place beside a common face, or their skins cross and a node of one is within the other |
| `too-close` | the skins of two bodies meet, but none is within the other: they touch in a point or a line, or nearly, or in a face that nothing says is shared |
| `touch-unclear` | edges run beside each other up to 10 tolerances apart, an edge jumps, or lines on a face don't divide it |
| `still-joined` | a tie between bodies that also hang together through others, or a common face that would join both sides of a tie |
| `touching-bodies` | bodies touch and nothing says whether they are joined |

## What can go wrong

- **Bodies that overlap without a common face** aren't seen before there are skins. `share` accepts them. The refusal comes then, and names the ways out: `overlap cut`, `overlap unite` and `overlap keep`.
- **A line or a point as the only contact**, like a tube that lies on a plate: nothing to share. If skins cross there, it is `too-close`. If only a node meets a facet, the checker refuses the mesh.
- **A small overlap below the elements' chords** may be hidden: both skins are inside their own round surfaces. The mesh is then valid, and two bodies that overlap by less than its own error are apart.
- **Free-form surfaces that agree only in part of their overlap** count as different.
- **A round part whose edge just touches the edge of a square one** leaves corners of 0 degrees. Straight elements can fill them and curved ones can't.

## Sources

- A. Jacobson, L. Kavan and O. Sorkine-Hornung, "Robust Inside-Outside Segmentation using Generalized Winding Numbers", ACM Transactions on Graphics 32(4), 2013.
  [page](https://users.cs.utah.edu/~ladislav/jacobson13robust/jacobson13robust.html). For the solid angle of a whole skin.
- A. Van Oosterom and J. Strackee, "The Solid Angle of a Plane Triangle", IEEE Transactions on Biomedical Engineering, 1983. [record](https://scilit.com/publications/de480c073ea976b9c17d7b59e8991b23).
  Both were looked up on 2026-12-26, and the formula was used from general knowledge.

For the rest, our own argument, from the distances used in [cut.md](cut.md). That all lines are cut together before any face is divided is the usual order for regions in a plane: M. de Berg, M. van Kreveld,
M. Overmars, O. Schwarzkopf, *Computational Geometry*, 2nd edition, 2000, chapter 2 "Line Segment Intersection", [doi:10.1007/978-3-662-04245-8_2](https://doi.org/10.1007/978-3-662-04245-8_2),
looked up on 2026-12-24. We know of the overlay of two subdivisions in it from general knowledge and didn't read it again.
