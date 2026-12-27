# Cutting around walls that aren't round

Parts a solid along the sides of a pipe, a boss or a pocket whose section isn't a circle, such as the neck of a hand hole with two straight and two round sides, or a square duct on a shell. Code: `crates/partition/src/around.rs`,
and the second half of `overlap.rs`. Tests: `tests/around_test.rs`, and `hand_hole`, `duct_on_pipe` and `slot_in_rod` in the corpus.

[cut.md](cut.md) cuts along one surface, which goes on from an edge into the material. A round neck has one such surface. The sides of a long neck have four, and each alone would go on past the others and through the whole shell.

**Input** a solid and a ring: faces that all run in one direction and close around it. **Output** the part of the solid within the ring as it goes on in both directions, and the rest. Both share the new faces.

## Method

1. **Rings.** From each face with a straight edge, the walk goes to the face across from that edge if it runs along the edge too, and so on until it is back. A plane runs along a direction in it, and a cylinder along its axis. Each
   face needs exactly two places across the direction where such edges are. Rings whose faces are all on one cylinder are left to `cut along`. All faces need the material on the same side: inside the ring for a boss and a pipe,
   outside of it for a pocket. Faces that lie on the same walls elsewhere, as on the other side of a plate, belong to it too.
2. **How far.** Beside places on the walls, a thousandth of the ring's length into the material, straight lines run both ways along the direction. Where they leave the solid and where they come into it again is known from the
   crossings with all faces. The part to cut out ends between the last of the first places and the first of the second ones, in the free room there: inside of a vessel, and above a flange. If there is no such room, the cut is refused.
3. **The part.** The ring's line and these two heights make a prism with one side on each wall's surface.
4. **Parting.** What the prism and the solid have in common, and what the solid has without it, come from the steps of [overlap.md](overlap.md): lines where faces meet, parts inside and outside, and closed skins. The sides of the prism
   lie on the walls, and faces on one surface become one there. So nothing new is needed for walls that touch the surface of the solid.

`cut corners` and the planner try each ring along with all other cuts on solids that have a part of each of its walls, and keep it only if it leaves less to do. `cut around` in a job takes the faces that name the ring.

## What is refused

| Reason | When |
|---|---|
| `nothing-to-cut` | no ring has all chosen faces of a solid, the ring is round, or the walls don't go on into the material, as with a hole all through |
| `cut-unclear` | the chosen faces belong to rings in two directions, or there is no free room beyond one end |
| `overlap-unclear` | the parts don't close ([overlap.md](overlap.md)) |

## What can go wrong

- **Walls with a slope, and walls on splines** aren't in any ring. A neck with a draft angle has to be cut in another way.
- **Fillets at the foot** part the walls from the shell. The ring is still there, and the cut leaves the fillet on the outer piece, which then has a sharp end there and mostly can't be swept.
- The lines are samples. If the solid comes into the prism's end between them, that end parts it there as well. The pieces are still right, and the search judges them like all others.

## Sources

None. The method follows from the steps that were there already, and everything here is ours.
