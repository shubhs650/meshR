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

Hexahedra where it can be swept (`sweep.md`), with wedges beside them, and tetrahedra where not. Then the choice is planned, and a body that is refused gets tetrahedra.

**In second order** hexahedra and tetrahedra can't share a face, as solvers have no pyramid for that. So bodies that share faces all get tetrahedra if one of them can't
be swept. Tied ones don't have to agree.

If meshing or the checker refuses hexahedra that looked fine, the body gets tetrahedra and all is meshed again. The outcome says so.

## What it doesn't do

- It cuts nothing. If `cut corners` would make a sweep possible, `plan` offers it.
- It doesn't weigh time or accuracy beyond the rules above.
- A solid that lies on a shell's side, such as a thick lug on a vessel, can't be linked, so the vessel stays solid. If its wall is thin, there may be too many elements.
  Then the refusal names it.

## Tests

`planner_test`: members and walls just above and below each limit; tubes that go on into a head and tubes that stand on a floor; every touching sample, also moved; each kind of
step down. `job_test`: the lines that are printed give the same mesh as `auto` when they are written into the job. `tests/corpus/run.py --auto`: every solid of the synthetic corpus.

## Sources

- Dassault Systèmes, *Getting Started with Abaqus: Interactive Edition*, 2016, sections 5.2 "Shell formulation – thick or thin" and 6.2 "Formulation and integration":
  https://ceae-server.colorado.edu/v2016/books/gsa/ch05s02.html, https://ceae-server.colorado.edu/v2016/books/gsa/ch06s02.html, read on 2026-12-24.
