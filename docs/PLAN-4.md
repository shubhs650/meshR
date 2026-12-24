# Plan of phase 4: hexahedra

Done on 2026-12-24. `STATUS.md` has the results.

```
solid ─ cut ─ blocks that can be swept ─ counts that fit ─ faces ─ sweeps ─ mesh_core ─ io ─ meshcheck
```

| Step | Crate | Method |
|---|---|---|
| Checker | `meshcheck` | Hexahedra and wedges of both orders: positive determinant in the whole element by Bernstein's form, faces of three and four corners, and a boundary that doesn't cross itself |
| Files | `io` | C3D8, C3D20, C3D6, C3D15 and their reduced kinds, with surfaces. Tried in CalculiX |
| Sweeps | `mesh_hex` | A body is swept if two opposite sets of faces look alike and all others are bands between them. Mapped and revolved bodies are cases of that |
| Counts | `mesh_hex` | Opposite sides of bands have as many segments, over the whole model at once |
| Cuts | `partition` | By planes, cylinders, and the surfaces of faces that go on into the material. Both sides share the new face |
| Automatic cuts | `partition` | At each edge where the body has an inner corner, one or both faces go on into the material |
| Recipes | `partition`, `job` | Shell, head, nozzle, skirt, pad, flange: no code of their own, but the automatic cuts, each with a range of sizes that is tested throughout |

**One mechanism.** A cylinder wall, a head, the ring where a nozzle passes a shell, a flange with bolt holes and an elbow are all sweeps: through the wall, or
along an axis. So there is one generator, and the recipes only say where to cut.

**What can't be done is said.** Each body gets its method in the plan, or the face or edge that is in the way, and what would help: a cut there, or
tetrahedra. No body is meshed in another way than the job asks for.

## Order

Checker and files first, then sweeps on models built by code, then cuts, then the recipes. Mixed models, pyramids and ties are phase 5: a model is all
hexahedra and wedges, or all tetrahedra.

## Test sets

| Set | What for |
|---|---|
| Lattices bent into blocks, rings, balls, elbows, and 30 or more ways to break them | the checker |
| Patch tests, cylinder and sphere under pressure, bent plates | elements in CalculiX |
| Blocks, plates with holes, pipes, elbows, domes, rings by code | sweeps |
| Shell, head, nozzle, skirt, pad, flange over a grid of their sizes, and beyond it | recipes |
| Vessel parts as STEP files: the 20 of phase 2, and new ones held back | the way from a file to a checked mesh |

## Gate

Every recipe works across its stated range, everything beyond is refused with a reason, and second-order hexahedra pass the check of the whole element.
