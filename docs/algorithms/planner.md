# Choosing a method for each body

`planner` answers two questions, each only if the job asks: what stands for a solid (`auto`), and what fills the solids that are left (`elements auto`). It does nothing
of its own. Its answer is a list of lines that a user could have written, with a reason for each body, and `job` carries out those lines. `meshr` prints both, so a
choice that is wrong for the purpose can be copied into the job and changed.

## What stands for a solid

| Choice | When |
|---|---|
| beam | it is a straight member (`centreline.md`), and at least 10 times as long as its section is wide, or 5 times if it touches a beam |
| shell | it is made of walls (`mid-surface.md`), and at least half of its volume is in walls no thicker than a tenth of their span, or a fifth if it touches a shell |
| solid | neither, and the reason is what is in the way |

The span of a wall is the smaller one of its radius of curvature and its width, which is the diameter of the largest circle in it or in a wall into which it goes on. A tenth is where the theory of beams with
shear ends by the Abaqus guide "Getting Started", 6.2, which also holds for the shells that we write: 5.2 there calls them thick from a fifteenth on, and they
take shear into account up to that.

**Up to a fifth for what touches a shell.** The rib of a saddle is 5 to 10 times as wide as thick and carries loads in its plane, where the thickness doesn't matter. A solid rib on a
shell can't be joined to it, so the vessel would have to be solid as well. This limit is our own judgement.

Half of the volume, since vessels have thick parts that nobody would leave out of a shell: necks, pads and the knuckles of heads. Of the 36 vessel parts in our set, all that are made of
walls have 63% or more in thin ones, or none, so the choice doesn't hang on this number there.

**A long thin tube or strip is a shell if its end goes on into the end of another shell's wall.** A beam would meet that wall at one
point at most, and a tube is part of a vessel then, of whose pressure a beam would know nothing.

This says nothing about what the analysis is for. Near a nozzle or a weld a shell doesn't show the stresses in the wall's thickness, and the planner can't know that somebody
wants them.

## How they are joined

`auto` takes everything that touches for joined. If that is wrong, the lines have to be written by hand.

1. Solids that stay solids and touch get common faces (`share`). What can't share them can't be tied either, since both begin with the same division of the faces.
2. Shells that touch become one solid before they become sheets (`unite`), with `merge-faces` if walls don't meet without it. If no sheet comes of them together,
   as many as go together do: pairs that touch are joined one after the other, as long as one sheet still comes of all that hang on them. The others stay by themselves.
3. All beams come in one step, since only then they meet.
4. Ends of shells and beams on other bodies are linked (`link`).

Then the same questions are asked as for any other job: does anything touch that nothing joins, and does an end rest on something in part only? If so, or if a step was refused,
one body of those concerned goes down from beam to shell or solid, or from shell to solid, with the fault as its reason, and all starts again. If a shell of several solids touches something,
only the one that touches it is concerned. A beam goes before a shell.
All that can't be joined go down in the same round, each with its own reason, since planning again for every one of a hundred tubes takes minutes. Only what concerns a body that has just
gone down waits for the next round, as it may work then.

Each round takes a step down, so it ends: at the latest when all are solids. A fault that names no body that could go down is passed on.

## What fills a solid

Hexahedra where it can be swept (`sweep.md`), with wedges beside them. Where not, hexahedra in rows and other elements between them in first order (`combine.md`), and tetrahedra in second. Then the choice is planned,
and a body that is refused gets the next best: rows after a sweep, and tetrahedra last. A job that asks for `hex8 tet4` itself never gets tetrahedra alone.

**Where a sweep leans a lot, its elements are measured.** The strain of a sweep ([sweep.md](sweep.md)) says before meshing how bad its elements may get, by the worst place that it finds. Up to 1 nobody doubts them. Above that they
may still be good, and often are. So they are made, and stay if no corner of a hexahedron or a wedge has a scaled Jacobian below 0.2. If one has, the body gets the next best, and the reason names the number. This costs little, as a sweep has few
elements: most of these parts take less than 2 s.

Before that, any strain above 1 meant tetrahedra. These parts of the collection under pressure from inside, held at one end and solved in CalculiX, got second-order tetrahedra of the same size then:

| Part | Hexahedra and wedges, worst scaled Jacobian | Tetrahedra | Largest displacement, against tetrahedra |
|---|---|---|---|
| `tee_one_bore` | 826, 0.29 | 21,676 | 0.9% less |
| `tee_one_outside_leaning` | 1,416, 0.25 | 26,613 | 0.9% less |
| `wye_equal_long` | 307, 0.32 | 25,298 | 4.1% less |
| `nozzle_0_9` | 366, 0.52 | 25,897 | 2.6% less |
| `nozzle_aside_wide` | 385, 0.49 | 25,641 | 1.6% less |
| `nozzle_leaning_55` | 1,020, 0.39 | 31,664 | 0.3% more |

A solid that isn't cut only because its pieces would need more than twice the elements of its sweep ("It cuts solids by itself" below) gets another try if the sweep turns out poor. Its pieces are then compared with what it has now, mostly tetrahedra, and
the choice is final. `center_drilled`, a shaft drilled at its centres, would need 1,579 elements as a whole, but one corner has 0.13. With a cut from bore to bore it gets 9,004 with 0.45 at worst, where tetrahedra were 14,851 with 0.19.

**In second order** hexahedra and tetrahedra can't share a face, as solvers have no pyramid for that. So bodies that share faces all get tetrahedra if one of them can't
be swept. Tied ones don't have to agree.

If meshing or the checker refuses hexahedra that looked fine, the body gets the next best and all is meshed again. The outcome says so.

**Rows of hexahedra can cost more than they are worth.** They keep the width that they have at the surface, and tetrahedra soon grow. A box of 40 by 30 by 20 whose edges are rounded with a radius of 1 needs 66,175 nodes
with rows and 18,070 without, and with a radius of 0.5 it needs 268,703 and 41,913, for a quarter of the volume in hexahedra. So rows that the planner chose give way to tetrahedra if

- `limit` would leave no room for the tetrahedra of which they are made, about 3.5 for each element that is expected, or
- one and a half times as many are really needed while meshing, and more than 50,000.

A job that asks for `hex8 tet4` gets its rows at any cost up to `limit`.

**Sweeps can, too.** Narrow rows run all the way through a solid that is swept, and so tiny roundings on a large one ask for many more hexahedra than its size does. A hexahedron fills as much as five or six tetrahedra, so where more of them are expected than of tetrahedra, and more than 50,000,
or where only tetrahedra are expected to stay below `limit`, tetrahedra fill what we had chosen hexahedra for. The reason names the number. The box with a radius of 1 would get 176,484 hexahedra or 83,861 tetrahedra. In thin walls tetrahedra take more, so nothing changes there.

**It cuts solids by itself**, as `cut corners` would, if that lets it use hexahedra: in second order only a solid whose pieces can all be swept, and in first order also others, since rows of hexahedra can fill the rest there
(`cut corners partly`). Vertices and lines across from others ([across.md](across.md)) count as well if they are all that a solid lacks. They may lie on faces that it shares with a solid beside it, which then can't be swept without
them any more. So a search that leaves such a neighbour starts again with both, and that goes on until none is left. The solid stays whole, with the reason in the output, if

- no cut would help: at least a twentieth of the volume that can't be swept has to become free, and in second order it has to be possible to sweep each piece, since tetrahedra in one mean tetrahedra in all,
- a solid beside it could no longer be swept, and is one that has to stay as it is,
- the search takes more than a tenth of the work that `cut corners` may do, shared by all solids that need cuts,
- the pieces don't fit together, or would need more than twice the elements. Where a cut meets a face at a small angle it leaves slivers, and one part of ABC would have got 20 times as many,
- a line of the job names what a cut could divide: a face, edge or vertex by its number or place, or this solid. What names all, a group, or all that lies on a plane, cylinder or sphere means the same afterwards.
  Nor does it cut anything if a line names a shell or a beam by its number, since those come after all solids and would get another one.

If other solids become shells or beams, the cuts come before that, as nothing can be cut afterwards. How many elements there would be is counted on the model as it is after all steps. If lines of the job make the shells and beams, nothing is cut, and the output says so.

## Another try

Some choices show only in the mesh whether they work. Then `job::another` gives a job without that choice, and `cli` prepares and meshes again. The output says so and why.

- Pieces of a cut can't be meshed as planned and would end with tetrahedra alone, and together they have more than a third of the volume of their solid: it stays whole. If they have less, the hexahedra in the other pieces are worth the cut, unless none of the pieces keeps its sweep. `nozzle_leaning_0_95` in first order had 45,841 elements in that way, with 38% of its volume in hexahedra, and as a whole it has 40,127 with 55%.
- The narrowest element of the mesh is in a piece of a cut and has an angle below 3 degrees between two sides: its solid stays whole. A cut near a slanted face can leave a tip that no element fits well. If the solid
  itself has such a tip, its hexahedra are lost for nothing. Then `cut corners` in the job makes the cuts all the same.
- The pieces of a solid lack more of its volume than sides explain that turn by as much as `turn` allows: t²/2 in first order and t⁴/40 in second, as on a ball. Its solid stays whole. A piece that is swept around a thin
  hole has as many sides at its outside as at the hole. A drilled ball lost 16.6% in this way, and loses 4.3% as a whole.
- The end of a shell or a beam stands on something that has too few nodes there to hold it (`link-too-coarse`): that body goes down a step, as above.
- A shell or a beam goes through a solid or is inside of one (`solid-pierced`, `inside-solid`). That happens to bodies that run into each other and are kept apart with `overlap keep`, and where a coarse shell and a round solid beside it are closer
  than their sides bend. The checker says where, and the nearest shell or beam of the planner goes down a step. This isn't known before meshing, as a long bar through a block looks like any other bar.

- A sweep that was measured is poor, and only the number of elements had spoken against cuts: they are weighed again, as said above. This happens once for each solid.

Each try takes a choice back that no later one makes again, so this ends.

## What it doesn't do

- It doesn't weigh time or accuracy beyond the rules above.
- A solid that lies on a shell's side, such as a thick lug on a vessel, can't be linked, so the vessel stays solid. If its wall is thin, there may be too many elements.
  Then the refusal names it.

## Tests

`planner_test`: members and walls just above and below each limit; tubes that go on into a head and tubes that stand on a floor; every touching sample, also moved; each kind of
step down. `job_test`: the lines that are printed give the same mesh as `auto` when they are written into the job; cuts that it makes, those that it doesn't for each of the reasons above, and other tries without them or without shells and beams. `tests/corpus/run.py --auto`: every solid of the synthetic corpus.

## Sources

- Dassault Systèmes, *Getting Started with Abaqus: Interactive Edition*, 2016, sections 5.2 "Shell formulation – thick or thin" and 6.2 "Formulation and integration":
  https://ceae-server.colorado.edu/v2016/books/gsa/ch05s02.html, https://ceae-server.colorado.edu/v2016/books/gsa/ch06s02.html, read on 2026-12-24.
