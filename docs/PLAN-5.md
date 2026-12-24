# Plan of phase 5: mixed models and assemblies

```
bodies that touch ─ share faces, or tie ─ a method for each body ─ sweeps first ─ tetrahedra on their faces ─ pyramids ─ shells and beams ─ links ─ meshcheck
```

| Step | Crate | Method |
|---|---|---|
| Constraints | `mesh_core`, `io`, `meshcheck` | Version 5 of the native file has ties, couplings, links, springs and masses, and pyramids. Tried in CalculiX before anything makes them |
| Bodies that touch | `assembly` | Finds pairs of faces on one surface that overlap, cuts them along each other's edges (`imprint`), and makes one face of both (`share`). Or it leaves the bodies apart and ties them |
| One model of several families | `mesh_mixed`, `pipeline` | Sweeps are meshed first, tetrahedra take over the nodes on faces that they share, and shells and beams come last |
| Pyramids | `mesh_mixed` | A quadrilateral is two triangles for the tetrahedra beside it. Then a node in the middle of its diagonal is opened into the tetrahedra (Owen, Canann, Saigal 1997, "pyramid open") |
| Shells and beams on solids | `mesh_mixed` | Links: each node of the solid's face near the end of a shell or beam follows the nearest node there, as a stiff body does |
| Choice of a method | `planner` | Beam, shell, hexahedra or tetrahedra for each body, by what it is and what each would cost, with the reason |

**In second order** there is no pyramid that solvers know. There the two sides have nodes of their own and a tie between them.

## What solvers take

From the manual of CalculiX 2.22 and our own trials in 2.21, with a bar of 100 x 20 x 10 in C3D20R that goes on for 200 as a beam or shell, pulled and bent both ways:

| Way | Result |
|---|---|
| `*TIE` | for solid elements only, by the manual |
| `*COUPLING` with `*KINEMATIC`, `*RIGID BODY` with the beam's node as `REF NODE`, `*EQUATION` with rotations of a beam's or shell's node | CalculiX runs and says nothing, but the beam turns freely on the solid: displacements of 10^9 |
| Stiff beams (B31) from the beam's or shell's node to the solid's nodes | works, since beams and shells that share a node are joined stiffly: 0.6% to 1.7% off in bending for a beam, 0.3% to 1.1% for a shell, and the same with 10^3 and 10^5 times the stiffness |

So a link is written as stiff beams for CalculiX, and as `*COUPLING` with `*KINEMATIC` for Abaqus. **A file that says too little about this fails without a word**, so the
checker looks for parts that nothing joins, and a test loads each kind of joint both ways.

## The checker

- A pyramid's map shrinks to its top, so its determinant is that of its base and its height: positive if a polynomial of degree 2 in both directions of the base is.
- Pieces that share nodes are judged together, as before: tetrahedra alone by the proved rules, all else by those for hexahedra, to which tetrahedra and pyramids are added.
- Pieces that share none may meet only where a tie says so, up to its tolerance. Each node of a tie's first side has to be that close to the second side.
- All pieces hang together by nodes, ties and links, or the report says how many parts there are. The file says how many the geometry has, and another number is refused.

## Order

Constraints, checker and files first, then touching solids, then hexahedra beside tetrahedra, then shells and beams on solids, then the planner, then whole vessels.

## Test sets

| Set | What for |
|---|---|
| Files written by hand, and 25 or more ways to break them | the checker |
| Patch tests and bars of two families, pulled, bent and twisted, for each kind of joint | constraints in CalculiX |
| Two and three blocks, rings and pads that touch in whole, in part, at an edge, nearly and not at all | `assembly` |
| A cylinder of hexahedra with a nozzle zone of tetrahedra | pyramids, and ties in second order |
| New parts from STEP files with several bodies, some held back | the way from a file to a checked mesh |
| The assemblies of the corpus | shapes that nobody planned |

## Gate

A whole vessel on supports with at least three families of elements passes the checker, and CalculiX solves it without a part that is loose: the reactions add up to
its weight and load.
