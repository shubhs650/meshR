# Plan of phase 2: real CAD

```
STEP file ─ step_file ─ geom_source ─ prep, virtual_topo ─ (phase 1) ─ meshcheck
                            │
                        geom_shape ─ geom_analytic
```

| Step | Crate | Method |
|---|---|---|
| Syntax | `step_file` | A reader of ISO 10303-21: header, entities, parts of complex entities, strings. It knows no entity by name. Wrong text is refused with its line |
| Shapes | `geom_shape` | Points, derivatives and nearest points of planes, cylinders, cones, spheres, tori, B-splines with weights, swept and turned curves, conics and lines. `geom_analytic` uses the same planes and cylinders |
| Model | `geom_source` | Units, placements, assemblies, solids, sheets. It takes seams out of loops, so the topology is that of `geom_api`. Volumes and areas come from integrals along the edges (Green's theorem) |
| Diagnosis | `prep` | Units, open shells, gaps, short edges, sliver and duplicate faces, edges off their surfaces, wrong normals, thin places. Numbers and places, no changes |
| Repair | `prep` | Sew within a stated tolerance, merge duplicates, take out slivers and short edges |
| Simplification | `prep` | Take out small holes, fillets and chamfers by rule or by selection |
| Virtual topology | `virtual_topo` | Merge and split faces and edges for meshing, on the surfaces that are there |
| Groups | all | Named entities that every step carries on |

| Job file and commands | `job`, `programs/meshr.rs` | One file with the geometry, the steps, groups, sizes and outputs (`FORMAT.md`) |

Every step says what it changed: volume, area, largest deviation, and which entities were merged or removed.

**Order.** First everything that is needed to mesh a clean file, then a run over all test sets. What fails most decides what comes next.

## Test sets

`tools/fetch-benchmarks.sh` puts them in `/opt/meshr-data`, pinned by commit or checksum. Nothing of them is ever committed here.

| Set | Files | Licence |
|---|---|---|
| step-conformance | 27 parts, 19 of them with an exact truth | MIT or Apache-2.0; `corpus/LICENSE` for the parts |
| NIST PMI STEP files | 33 | "can be used without any restrictions" |
| MAMBO: 113 basic, simple and medium ones, and the one STEP file beside them | 114 | CC BY 4.0 |
| Pressure-vessel parts | 20, 4 of them held back until the gate | ours, made by a script |

## Gate

Each file is meshed validly, or refused with a correct reason. Then stop and report success rates and every refusal.
