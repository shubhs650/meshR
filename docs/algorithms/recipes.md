# Recipes for vessel parts

What `elements hex8` or `hex20` with `cut corners` makes of the usual parts of a vessel, and for which dimensions that is tested. There is no code for a
"nozzle" or a "flange": the search for cuts ([cut.md](cut.md)) and the sweep ([sweep.md](sweep.md)) find these ways by themselves, also in parts that
nobody named. This page says what comes out, so that you know what to expect.

All dimensions are for an inner radius of 1, or an outer radius of 1 for flanges. Elements are 0.1 to 0.35 wide, with one through each wall if the job asks
for no more.

| Part | How it is cut | Tested range |
|---|---|---|
| Shell | not at all: swept through the wall | wall 0.002 to 0.5, length 0.1 to 10 |
| Dished head with straight flange | not at all: swept through the wall | wall 0.002 to 0.1, crown radius 1.1 to 2, knuckle 0.12 to 0.9, flange 0.02 to 0.5 |
| Nozzle on a shell | around the pipe, square to the shell, or on a cone where a pad or an inner pipe ends elsewhere; the pipe is swept through its own wall | wall 0.005 to 0.1, bore 0.03 to 0.6, pipe wall 0.5 to 2 times the shell's |
| … beside the middle | the same | up to 0.75 from the axis to the pipe's outside |
| … leaning | the same | up to 45 degrees |
| … reaching inwards, or with a pad | the same | 0.03 to 0.3 inwards; pad 0.05 to 0.4 wide, 0.5 to 1.5 walls thick |
| … nearly as wide as the shell | along straight lines from the edge outside to the one inside ([cut-from.md](cut-from.md)) | wall 0.005 to 0.1, bore up to 0.985 and pipe wall 0.8 to 1.5 times the shell's, as far as the outside stays within 0.985 of the shell's; leaning up to 45 degrees, or beside the axis by up to 0.2 of the reach |
| Nozzle on a head, along the head's axis or square to its crown | the same | wall 0.005 to 0.1, bore 0.03 up to 0.6 of the crown, the pipe's outside within 0.9 of the crown |
| Weld neck flange with bolt holes | the plate from the hub; the plate is swept along the holes | bore 0.2 to 0.75, 4 to 24 holes, plate 0.06 to 0.3 thick, hub 0.05 to 0.4 high, raised face 0.01 to 0.04 |
| Flat or blind flange | at the raised face, if it has one | the same, without a hub |
| Ring that turns around an axis, of any other section | through its axis, and swept around | one forged ring and one flange with a groove, no range |
| Solid that turns around an axis on which it has material: a thermowell, a shaft with grooves, a pin with round ends, a round pit in a plate | a core around the axis, swept along it, and halves of the rest, swept around it ([core.md](core.md)) | twelve solids of the corpus, no range |
| Several things on one shell: base plates with ribs, blocks on both sides, nozzles near each other | each from the shell, which stays one piece with their outlines on both sides ([across.md](across.md)) | `ribs_on_shell`, `blocks_across`, `nozzles_near`, `nozzles_in_a_row` and `post_on_dome` of the corpus, no range |
| Something on the side of a part that is swept another way: a boss on the rim of a flange with bolt holes, a pipe support or a lug on a block, a pipe between two blocks | from the part, which is swept past its outline ([graft.md](graft.md)) | no range; `boss_on_rim`, `ring_with_lugs`, `lug_on_block`, `pipe_on_block`, `blocks_with_pipe` and five more of the corpus |
| Skirt on a head's knuckle | the skirt from the head, on a cone square to the head | head as above with wall 0.005 to 0.05, skirt 0.5 to 1.2 walls thick, base ring 0.05 to 0.2 wide |

`tests/recipes_test.rs` draws parts from these ranges, often right at their ends, cuts them, and meshes them in both orders. Each mesh has to pass the
checker, which for `hex20` includes a positive Jacobian in the whole of every element. `build/recipes_test NAME COUNT SEED` draws others. On 2026-12-24:

| Run | Parts | Meshes valid | Worst scaled Jacobian |
|---|---|---|---|
| 12 of each kind, seed 13 | 84 | 168 of 168 | 0.33 |
| 12 of each kind but one, seed 2 | 72 | 144 of 144 | 0.33 |
| wide necks on a shell, 40 each with seeds 2 and 3, on 2026-12-28 | 80 | 160 of 160 | 0.18 |

## Outside of the ranges

What is outside isn't refused for being outside, because most of it works. It is judged like any other solid: it gives a mesh that the checker accepts, or a
refusal with a place. The test draws such parts as well: walls up to 5, lengths from 0.005 to 100, knuckles down to 0.01, pipes up to 0.98 beside the
axis or leaning by 70 degrees, holes that nearly touch, and skirts so thick that they reach the crown.

- **Wide pipes with a much thinner wall than the shell's** can be refused. At a bore of 0.985 and 0.63 of the shell's wall, the strip from the edge outside to the one inside meets the pipe's sides with 17 degrees, and a sweep needs 20.
- **Nearly tangential pipes** are refused, since the wall between pipe and shell gets as sharp as a knife.
- **Skirts that reach the crown** and a few very thick heads give folded elements with `hex8`. Only the checker notices that, so the refusal comes late, but
  it comes.
- **Pipes with one bore or one outside and very different walls** aren't cut ([cut-from.md](cut-from.md)), and neither is a wye that ends right at the end of its pipe. Saddles are since their sides may have steps ([walls.md](walls.md)), and so are brackets with ribs, with vertices across from others ([across.md](across.md)). An equal tee, an equal cross and an equal wye are (scaled Jacobians 0.48, 0.50 and 0.26 in the corpus).
- **Necks whose sides slope** and that aren't round aren't cut from their shell. Those with straight sides are ([cut-around.md](cut-around.md)). Lifting lugs on a pad are cut into layers.
- **A disc with a V-shaped groove around it and a hole beside its middle** is refused. If a job drills the hole itself, by `cut cylinder`, it works with
  `cut corners` before that statement and not after it.

Where a refusal comes, `meshr plan` and `meshr mesh` try what else would work, and name it as a hint: `cut corners` if the job had none, or tetrahedra,
with the number of elements. They never change over by themselves.

## What it doesn't show

That a mesh is fine enough for your stresses. One quadratic element through a wall gives its membrane and bending stresses well, and not the peak at a weld's
toe. `tests/outside/solve.py` compares simple cases with formulas.
