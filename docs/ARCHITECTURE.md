# Architecture

meshR turns geometry into a solver-ready mesh. It returns a mesh that the checker accepted, or a named reason why not.

## Layers

Many small crates in strict layers. A crate names only crates above it in this table, and `crates/crates.txt` holds the
actual graph.

| Layer | Crates | Role | State |
|---|---|---|---|
| 0 | `exact`, `arena`, `fault`, `section` | Exact sign tests, storage by index, named errors, and sections of shells and beams | built |
| 0 | `crew` | Shares a list of tasks among threads and puts the results together in the order of the list; and ends a run that takes too much time or memory | built |
| 1 | `geom_api` | The only way to reach geometry: topology, evaluation, projection, classification | built |
| 1 | `geom_analytic` | Backend for simple shapes | built |
| 1 | `geom_shape` | Curves and surfaces with derivatives and nearest points | built |
| 1 | `geom_model` | Backend for real parts: models that can be edited as drafts, measured by integrals along their loops | built |
| 1 | `step_file`, `geom_source` | The text of a STEP file, and the reader that makes a `geom_model` of it | built |
| 2 | `virtual_topo`, `prep` | Merge and split faces and edges; diagnosis, repair, removal of features, and groups, in steps that can be undone | built |
| 2 | `idealise` | Thin solids become sheets by the middles of their walls, and members become lines, with their sections | built |
| 2 | `partition` | Cuts solids along planes, cylinders and faces, and looks for cuts after which each piece can be swept | built |
| 2 | `assembly` | Finds bodies that touch, lets them share faces, ties them or makes one solid of them, and finds what ends of shells and beams rest on | built |
| 3 | `size_field`, `survey` | The size at any point; and which sizes a model needs, from its curvature, walls and gaps | built, without directions |
| 4 | `mesh_core`, `skin` | Mixed mesh, adjacency, tags, node order; and the triangles that surface meshing hands to volume meshing | built |
| 5 | `mesh_line`, `mesh_surface`, `mesh_tet` | Generators of edges, triangles, quadrilaterals and tetrahedra | built |
| 5 | `mesh_hex` | Finds the way in which a body can be swept, and fills it with hexahedra and wedges in layers | built |
| 5 | `mesh_mixed` | Joins the meshes of several bodies, opens pyramids between hexahedra and tetrahedra, and links shells and beams to what they rest on | built |
| 6 | `optimise`, `high_order` | Quality and curved elements | built for tetrahedra, shells and beams |
| 6 | `combine` | Puts nodes in rows into tetrahedra, and makes hexahedra, wedges and pyramids of them where they fit | built, first order only |
| 6 | `fit` | How far nodes are from the geometry | built |
| 7 | `pipeline` | One call from a model to a mesh, with an estimate before any meshing | all families, alone or together |
| 7 | `planner` | Chooses what stands for each body, what joins it and what fills it, and says why | built |
| 8 | `io` | Writers | the native, Abaqus and VTK formats |
| apart | `meshcheck`, with its proved parts `tet_rules` and `brick_rules` | Reads the written files and judges them | all shapes of both orders, pyramids of first order, and what ties, links and springs hold together |
| 8 | `checked` | Mesh, write, check, and mend what the checker names. The only crate that hands the engine's files to the checker | built |
| 8 | `job` | Reads a job file and does what it says, up to the text of the outputs | built |
| 8 | `cli` | The commands of `meshr`: it reads and writes the files, sets the limits and prints. `programs/meshr.rs` only calls it | built |
| tests | `samples`, `step_samples`, `model_samples`, `facets` | Meshes from a bent lattice, and drafts that a test can damage; a writer of STEP files; models built face by face, with or without gaps; and triangles from STL files, which stand in for a surface mesh | built |

Three rules keep the layers honest:

- Generators reach geometry through the trait `geom_api::Geometry` and never name a backend.
- `meshcheck`, `tet_rules` and `brick_rules` use `exact` and no other crate of the engine, not even its tables of faces. The engine
  never uses them either. Only `checked`, above both, brings a written file from one to the other.
- A crate that isn't there yet is a missing feature, and asking for it gives `not-supported`.

## The path of a job

geometry → groups and steps of preparation, as the job lists them, with `idealise` last → plan → sizes → edges → surfaces → volumes → optimisation →
second order → written file → `meshcheck` reads that file → report.

`job` does all of it from one file (`docs/FORMAT.md`), and the commands of `meshr` stop at different places: `inspect` after the import, with a
diagnosis, `prepare` after the steps, `plan` after the sizes, and `mesh` at the end. Nothing is written unless the checker accepted it.

The check runs on the bytes that were written, so a mistake in a writer counts as much as one in a mesher. For a solver's file it says
whether that holds exactly the mesh of the native one (`docs/algorithms/writers.md`).

What the checker can't know, since no file holds the geometry, `fit` checks before writing: that surface nodes are on their CAD faces.

For hexahedra the steps may end with `cut`, and the plan says of each body from which faces to which it is swept, or what is in the way. `partition` doesn't know
what a sweep is: whoever calls it gives a judge that says how good a piece is, and `pipeline::strain` is that judge. So a layer below never asks one above.
Where hexahedra are refused, `job` tries on copies what else would work and prints it as a hint. It never changes over by itself.

## Several bodies

Two solids that touch are two bodies with a face each at one place, and a mesh of that has a crack that nobody sees in a picture. So a job is refused until something says how
they are joined: `share` makes one face of both, `unite` one solid, `tie` keeps both faces and states a constraint, and `link` holds ends of shells and beams. The
geometry says how many parts all of that leaves, and the checker counts them in the mesh.

Bodies that share faces are meshed in one go, hexahedra first, since a sweep can't take over any given net and tetrahedra can. What is only tied or linked is meshed by itself and
joined afterwards. `auto` in a job lets `planner` choose. It gives lines of a job and nothing else, so nothing happens that a user couldn't have asked for.

## Coordinates

`mesh_core::Frame` maps the model onto integers from -2^40 to 2^40. Its step is a power of two and its origin a multiple
of the step, so that grid → `f64` is exact, and what the checker proves on integers holds for the decimal numbers in the
file. The model takes up at most half of the grid, which leaves room around it for helper points, and an eighth if its elements will be
curved. Rounding a point moves
it by half a step on each axis at most, which is about 1e-12 of the model's size. `Frame::snap_distance` gives the actual
distance, for the report.

Every topological decision goes through `exact`. Floating point suggests where points go.

- `orient(a, b, c, d) > 0`: d is on the side from which a, b, c turn counterclockwise. Then (a, b, c, d) is a valid
  tetrahedron in the solvers' order. Fits in `i128`, below 3 · 2^124.
- `in_sphere(a, b, c, d, e) > 0`: e is inside the sphere through a positive a, b, c, d. Needs 212 bits with its sign, so
  it uses a 256-bit integer, after a filter in `f64` whose bound is proved.
- `in_sphere_moved`: the same with one fixed rule for ties, which never answers 0 if a, b, c, d aren't flat. Many nodes on
  one sphere or cylinder are the normal case in vessels.

## Geometry

`Topology` holds bodies, shells, faces, loops, edges and vertices in arenas, by typed index. A shell's use of a face says
which side has material, so a cavity is a shell like any other and nothing is ever flood-filled. Loops keep the face on
their left. There are no seams: a cylinder's side is a face with two loops, and a sphere one without any. Backends handle
periods inside `on_face` and `project_to_face`, so no mesher can leave a mark along a seam.

Preparation works on `geom_model` and not through the trait, since it changes surfaces and curves and doesn't only ask them. A `Model` never
changes. `draft()` gives a copy in which everything may, and `finish()` measures and checks what changed and makes a model of it
(`docs/algorithms/virtual-topology.md`). The reader of STEP files fills a draft as well, so that an import and a repair pass the same checks.

## The mesh

`Mesh` has nodes on the grid, one `Block` for each shape, `Region`s (body, CAD entity, material, section) that elements
point to, and `Facet`s: faces of elements that lie on a CAD face, with the body in front and the one behind. Shapes, not
solver types, are stored. `shape.rs` fixes the node order, which is Abaqus's, and each writer maps it.

`Segment`s and `Corner`s say which CAD edge and vertex the nodes of the surface belong to, so that groups of edges and vertices reach the solver,
and the checker can tell a broken edge.

`Measure`s carry the geometry's volumes and areas into the file, so that the checker can compare without knowing the
geometry. `docs/FORMAT.md` defines the file.

A shell has free edges, so a gap in it looks like one more of them. That is why the file also has `Joint`s: for each CAD edge, the faces that
meet there, taken from the topology before anything was meshed. The checker compares the elements with them (`docs/algorithms/shell-check.md`).

Sections travel with the geometry. `idealise` gives each face a thickness and an offset and each line a profile with its direction, lines of
the job may replace them, and each region of the mesh has one. A face or a line without a section is refused, never given a default.

## Errors

`Fault { reason, subject, place, detail }` in the engine and `Refusal` in the checker. A reason is a fixed short name such
as `flat-element` that tests and users match on. Crates that can fail return `Result`. A panic means a bug, and it aborts
the process without writing a mesh.

## Extension points

A new backend implements `Geometry`. A new format is a function from `&Mesh` in `io`. A new element family needs a row in
`shape.rs`, rules in `meshcheck`, which refuses it as `not-supported` until then, and a mapping in each writer.
Solvers, a graphical interface, boundary layers and adaptation are out of scope.
