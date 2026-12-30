# Algorithms

One page for each, with the method, how it fails and its sources. All code is our own.

| Algorithm | Note | Code | Sources |
|---|---|---|---|
| Signs of `orient` and `in_sphere` in integers | below | `crates/exact/src/{orientation,sphere,wide}.rt` | textbook determinants |
| Filter for `in_sphere` | [filter.md](algorithms/filter.md) | `crates/exact/src/filter.rt` | Shewchuk 1997; Devillers and Pion 2003; Fortune and Van Wyk 1993 |
| Ties | below | `crates/exact/src/sphere.rt` | Devillers and Teillaud 2011 |
| Holes and nozzles in simple shapes | [analytic-cuts.md](algorithms/analytic-cuts.md) | `crates/geom_analytic/src/{cuts,curve}.rs` | our own formulas; Trefethen and Weideman 2014 |
| The text of STEP files | [step-file.md](algorithms/step-file.md) | `crates/step_file` | ISO 10303-21 |
| Curves, surfaces and their nearest points | [shapes.md](algorithms/shapes.md) | `crates/geom_shape` | de Boor 1972; Ma and Hewitt 2003; ISO 10303-42 |
| Bodies from STEP entities, their volumes and areas | [step-import.md](algorithms/step-import.md) | `crates/{geom_source,geom_model}` | ISO 10303-41 to -43; Gunderman, Weiss and Evans 2021 |
| Merging and splitting faces and edges | [virtual-topology.md](algorithms/virtual-topology.md) | `crates/{geom_model,virtual_topo}` | Sheffer, Bercovier, Blacker and Clements 2000 |
| Diagnosis, repair and removal of features | [preparation.md](algorithms/preparation.md) | `crates/prep` | our own; Zhu and Menq 2002 |
| Check of tetrahedral meshes | [tet-check.md](algorithms/tet-check.md) | `crates/meshcheck`, `crates/tet_rules` | our own argument |
| Sizes that a model needs | [sizes.md](algorithms/sizes.md) | `crates/{survey,size_field,mesh_line}` | see the note |
| Triangles on trimmed faces | [surface-mesh.md](algorithms/surface-mesh.md) | `crates/mesh_surface` | see the note |
| Triangles on sheets, whose edges join any number of faces | [sheet-mesh.md](algorithms/sheet-mesh.md) | `crates/pipeline/src/sheets.rs` | our own |
| Quadrilaterals on trimmed faces | [quad-mesh.md](algorithms/quad-mesh.md) | `crates/mesh_surface` | Gordon and Hall 1973; Remacle et al. 2013; Carrier Baudouin et al. 2014 |
| Mid-surfaces of thin solids | [mid-surface.md](algorithms/mid-surface.md) | `crates/idealise` | Rezayat 1996 |
| Centrelines and sections of members | [centreline.md](algorithms/centreline.md) | `crates/idealise` | our own; Gottschalk, Lin and Manocha 1996 |
| Check of shells, 2D elements and beams | [shell-check.md](algorithms/shell-check.md) | `crates/meshcheck/src/thin.rs` | Farin's book; Johnen, Remacle and Geuzaine 2013 |
| Which bodies can be swept, counts that fit, and hexahedra in layers | [sweep.md](algorithms/sweep.md) | `crates/mesh_hex`, `crates/mesh_surface/src/{mapped,way,even}.rs` | White and Tautges 2000; Mitchell 2000; Roca and Sarrate 2010; Tutte 1963; Floater 1997; Garanzha et al. 2021; Fu, Liu and Guo 2015; Ruiz-Gironés, Roca and Sarrate 2016 |
| Sides with steps at any height as one net, and how good its elements will be | [walls.md](algorithms/walls.md) | `crates/mesh_hex/src/{wall,counts,columns,rough}.rs` | Tamassia 1987; Ruiz-Gironés and Sarrate 2010; White et al. 2004; Mitchell 2021 |
| Cutting solids, and where to cut them | [cut.md](algorithms/cut.md) | `crates/partition`, `crates/virtual_topo/src/cells.rs` | Barnhill and Kersey 1990; Lu, Gadh and Tautges 2001 |
| Cutting solids into layers | [layers.md](algorithms/layers.md) | `crates/partition/src/layers.rs`, `crates/assembly/src/overlay.rs` | Blacker 1996; White, Saigal and Owen 2004 |
| What that makes of vessel parts, and in which ranges | [recipes.md](algorithms/recipes.md) | `tests/recipes_test.rs` | our own |
| Check of hexahedra and wedges | [hex-check.md](algorithms/hex-check.md) | `crates/meshcheck/src/{bricks,whole,apart}.rs` | Johnen, Weill and Remacle 2017 |
| Check of mixed solids, pyramids, ties, links, springs and masses | [joined-check.md](algorithms/joined-check.md) | `crates/meshcheck/src/{joined,ties,around}.rs` | our own argument |
| Bodies that touch: common faces, ties, one solid of several | [touching.md](algorithms/touching.md) | `crates/assembly/src/{contact,overlay,steps}.rs`, `crates/pipeline/src/clash.rs` | our own; de Berg et al. 2000; Jacobson, Kavan and Sorkine-Hornung 2013; Van Oosterom and Strackee 1983 |
| Cuts around walls that aren't round | [cut-around.md](algorithms/cut-around.md) | `crates/partition/src/around.rs` | our own |
| Cuts along straight lines across a wall | [cut-from.md](algorithms/cut-from.md) | `crates/partition/src/{ruled,strip}.rs` | our own; Sun, Tierney, Armstrong and Robinson 2018; Wallner's notes on ruled surfaces |
| Vertices and lines that a solid lacks across from others | [across.md](algorithms/across.md) | `crates/mesh_hex/src/{sweep,turn,opposite}.rs`, `crates/partition/src/{decompose,opposite}.rs` | our own; White, Saigal and Owen 2004; Ruiz-Gironés, Roca and Sarrate 2009; Mitchell 2000 |
| Outlines within a side, such as that of a round boss | [graft.md](algorithms/graft.md) | `crates/mesh_hex/src/graft.rs` | Shepherd, Mitchell and others 1999; Mitchell and Tautges 1995 |
| Cores along the axes of what is turned | [core.md](algorithms/core.md) | `crates/partition/src/core.rs` | Guide of Abaqus; ECCOMAS 2018, abstract |
| A layer around round ends and round edges | [wrap.md](algorithms/wrap.md) | `crates/mesh_hex/src/wrap.rs`, `crates/partition/src/rims.rs` | Mitchell and Tautges 1995; Merkley, Ernst, Shepherd and Borden 2008 |
| A block at each corner of a solid that has no direction to be swept in | [blocks.md](algorithms/blocks.md) | `crates/partition/src/blocks.rs` | Li, McKeag and Armstrong 1995; Coons 1967 |
| Solids in the same place: one loses the common part, or each has its own mesh | [overlap.md](algorithms/overlap.md) | `crates/partition/src/overlap.rs`, `crates/mesh_mixed/src/overlaps.rs` | Laidlaw, Trumbore and Hughes 1986 |
| Checking meshes with solids in the same place | [overlap-check.md](algorithms/overlap-check.md) | `crates/meshcheck/src/overlaps.rs` | our own |
| Hexahedra in rows, and other elements between them | [combine.md](algorithms/combine.md) | `crates/combine` | Carrier Baudouin et al. 2014; Pellerin et al. 2018; Meshkat and Talmor 2000 |
| Pyramids between hexahedra and tetrahedra | [mixed.md](algorithms/mixed.md) | `crates/mesh_mixed` | Owen, Canann and Saigal 1997 |
| Links from shells and beams to what they end on | [links.md](algorithms/links.md) | `crates/assembly/src/meet.rs`, `crates/mesh_mixed` | our own |
| Choosing a method for each body | [planner.md](algorithms/planner.md) | `crates/planner` | the guides of Abaqus |
| What flat elements make of volumes and areas | [measures.md](algorithms/measures.md) | `crates/skin/src/middles.rs` | Richardson 1910 |
| Curved tetrahedra, for the checker and the engine | [curved-tets.md](algorithms/curved-tets.md) | `crates/meshcheck/src/{curved,apart}.rs`, `crates/high_order`, `crates/checked` | George and Borouchaki 2012; Johnen, Remacle and Geuzaine 2013; Gilbert, Johnson and Keerthi 1988 |
| Tetrahedra inside a skin | [tet-mesh.md](algorithms/tet-mesh.md) | `crates/mesh_tet` | Bowyer 1981; Watson 1981; George, Hecht and Saltel 1991; Lawson 1977; Ruppert 1995; Sloan 1993; Shewchuk 1998; Diazzi et al. 2023 |
| Better tetrahedra | [optimise.md](algorithms/optimise.md) | `crates/optimise` | Freitag and Ollivier-Gooch 1997; Shewchuk 2002; Klingner and Shewchuk 2007 |
| Files for solvers and viewers | [writers.md](algorithms/writers.md) | `crates/io`, `crates/meshcheck/src/abaqus.rs` | the manuals of Abaqus, CalculiX and VTK |
| Six tetrahedra in each cube, for test meshes | the comments in the code | `crates/samples/src/lib.rs` | Kuhn 1960 |

## Bounds of the integer tests

Coordinates are at most 2^40 in size.

- Differences are at most 2^41, products of two 2^82, and 2x2 determinants 2^83.
- `orient` is three products of a difference and such a determinant: at most 3 · 2^124 < 2^127. It fits in `i128`.
- In `in_sphere`, a squared length is at most 3 · 2^82 and a 3x3 determinant 3 · 2^124. Four products of the two give at
  most 36 · 2^206 < 2^212, so about 212 bits with the sign. The mission said about 211. `Wide` has 256.

The proofs in `crates/exact` establish these bounds, and not only this text.

## Ties in `in_sphere_moved`

Lift each point off the paraboloid by its own positive amount, where the amount of a higher rank dwarfs all lower ones. If
the five points are on one sphere, the sign is then that of the change caused by the point with the highest rank whose
coefficient isn't 0. Each coefficient is an `orient` of the other four points, so no new arithmetic is needed. If a, b, c, d
aren't flat, the coefficient of e isn't 0, so there is always an answer. The points themselves don't move, so the mesh has
no artificial slivers beyond those that the tie itself leaves, and those are for optimisation to remove.

Devillers and Teillaud describe perturbations of this family. Their rule ranks points by their coordinates, and ours by a
rank that the caller gives.

## Sources

- J. R. Shewchuk, "Adaptive Precision Floating-Point Arithmetic and Fast Robust Geometric Predicates", Discrete &
  Computational Geometry 18, 305-363, 1997. [doi:10.1007/PL00009321](https://www.doi.org/10.1007/PL00009321)
- O. Devillers and S. Pion, "Efficient Exact Geometric Predicates for Delaunay Triangulations", ALENEX 2003.
  [HAL inria-00344517](https://hal-univ-tlse3.archives-ouvertes.fr/INRIA/inria-00344517)
- S. Fortune and C. J. Van Wyk, "Efficient Exact Arithmetic for Computational Geometry", Symposium on Computational
  Geometry 1993, 163-172. [researchr](https://researchr.org/publication/FortuneW93)
- O. Devillers and M. Teillaud, "Perturbations for Delaunay and weighted Delaunay 3D triangulations", Computational
  Geometry 44(3), 160-168, 2011. [HAL inria-00560388](https://hal.archives-ouvertes.fr/inria-00560388)
- H. W. Kuhn, "Some Combinatorial Lemmas in Topology", IBM Journal of Research and Development 4(5), 1960.
  [researchr](https://researchr.org/publication/Kuhn60/bibtex)

The records were looked up on 2026-12-23. The papers' claims were used from general knowledge and not read again, except
that every bound we rely on is proved here.
