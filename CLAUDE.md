# meshR

A geometry pre-processing and finite-element meshing engine in Rattle, from first principles, for pressure vessels and
static equipment. Read `STATUS.md` for where we are, `docs/ARCHITECTURE.md` for how it fits together.

## Commands

```
tools/setup.sh            install the toolchain in /opt/rattle-toolchain (once per machine; --proofs also checks the library's proofs, 10 min)
tools/rt test [NAME...]   build and run the tests, all at once
tools/rt run PROGRAM ...  build and run programs/PROGRAM.rs; RELEASE=1 optimizes
tools/rt prove [CRATE...] check proofs
tools/rt dev CRATE        check proofs while writing them
tools/rt outside          let CalculiX and VTK read our files (tools/setup.sh --outside installs them)
tools/rt gate [SEED]      proofs, tests, the sign fuzz and outside; has to pass before every merge
build/meshr COMMAND       after tools/rt build meshr: inspect, prepare, plan, mesh, check and convert, for job files (docs/FORMAT.md)
```

After changing how geometry is read, prepared or meshed, also run all test files. `tools/fetch-benchmarks.sh`,
`python3 tests/outside/vessel_parts.py /opt/meshr-data/vessels`, `python3 tests/outside/thin_parts.py /opt/meshr-data/thin` and
`python3 tests/outside/whole_parts.py /opt/meshr-data/whole` put them in `/opt/meshr-data`:

```
python3 tests/outside/mesh_files.py --held-out   mesh each file in both orders, 8 min; --only TEXT takes some of them
python3 tests/outside/mesh_files.py --hex --held-out   cut the vessel parts and fill them with hexahedra, 8 min
python3 tests/outside/try_files.py               every step of preparation on each file, 1 min
python3 tests/outside/thin_files.py --held-out   vessels as shells and frames as beams, 2 min
python3 tests/outside/solve_files.py --held-out  the same in CalculiX, against calculations by hand, 2 min
python3 tests/outside/whole_files.py --held-out  whole vessels on supports, meshed by the planner and solved in CalculiX, 15 min and up to 11 GB
python3 tests/outside/thread_files.py            the same bytes on one thread and on four, an hour with nothing beside it, since the planner takes up to 9 min for one of NIST's parts, and 10 are allowed; --against PROGRAM compares with an older build
python3 tests/outside/damage_files.py            files damaged at random, which have to end with a result or a reason; --count and --seed, --kind step|mesh|job|native
python3 tests/outside/abc_files.py               800 CAD files of ABC that nobody chose, after tests/outside/fetch_abc.py /opt/meshr-data/abc (needs 7zip), 1.5 h; --kind tet|hex|auto, --only ID...
python3 tests/outside/facet_files.py ...         closed surfaces of triangles from Thingi10K, after tests/outside/fetch_thingi10k.py; its docstring has the options
python3 tests/outside/compare_files.py --report FILE   Gmsh and meshR on the same STEP files, 3 h; --again FILE takes Gmsh's half from an earlier report, 16 min; --abc seen|held takes models of ABC
python3 tests/corpus/run.py --hex --as drawn     its solids as hexahedra, 8 min; the 4 solids that it refuses can't be cut, and rounded_box_full with wedges is 0.17% off in volume
python3 tests/corpus/run.py --mostly --as drawn  its solids with hexahedra in rows and other elements between them, 4 min; rounded_box_fine is refused, as it needs 1.7e8 elements
python3 tests/corpus/run.py --auto --as drawn    its solids with every choice left to the planner, 16 min to an hour
python3 tests/corpus/run.py                      our own synthetic shapes, which need no fetching, 30 min; --only NAME... takes some of them
```

There is no CI for Rattle. Run the gate locally, put its result in the pull request, and merge it yourself.

## Rules

- Never return a wrong mesh silently: the checker accepts it, or there is a named reason with a place.
- All code is ours, from published theory. Don't read, copy, translate or link other meshers. Cite papers in
  `docs/ALGORITHMS.md`, after looking them up.
- Never delete, skip or weaken a test, loosen a tolerance or drop a model to get a pass.
- What isn't built returns `not-supported`. No silent fallback.
- No axiom, `unproved` or weaker contract without an entry in `docs/PROOF-STATUS.md`.
- No `unsafe`, no C, C++ or Rust in the engine. Other programs only in tests.
- Never commit benchmark files or downloaded models. Scripts fetch them, and they are used locally. Only `tests/corpus` is committed: we made it.
- Every topological decision goes through `exact`. Floating point only suggests where points go.
- `meshcheck`, `tet_rules` and `brick_rules` use `exact` and nothing else of ours.
- For each algorithm: a page in `docs/algorithms`, then tests, then code. Simplest correct version first, and speed only
  from a measured profile.
- Report only what you ran, with the command and the result.

## Writing code

- New crate: `crates/NAME/src/lib.rs`, a line in `crates/crates.txt` after what it uses, and a `BUILD.bazel` like
  `crates/io`'s. Crate names use `_`.
- `.rs` for ordinary code, since it checks indices and overflow. `.rt` only for code with contracts.
- A program or test starts with `//! crates: NAMES`, and optionally `//! build: release` on the next line.
- Errors are `fault::Fault` with a `Reason` that never changes its meaning. A panic means a bug.
- Results must not depend on threads or on the order of a `HashMap`.
- A new test needs a planted bug that it notices.

## Pitfalls

- Rattle isn't quite Rust: see `docs/RATTLE-SUPPORT.md`. Don't guess an API. The library's source is in
  `/opt/rattle-toolchain/rattle/rattle/library`, and its guides in `rattle/docs` and `skills/rattle` beside it.
- `orient(a, b, c, d) > 0` is a valid element. Many texts have the opposite sign.
- Facets and faces turn counterclockwise seen from the front, which is outside.
- `tools/rt build` checks no proof.
- A `hex20` file says C3D20R. In thin walls full integration locks, and C3D8 is stiff in bending.
- Round numbers are where things meet: a plane through the middle of a ring crosses it exactly at 0 and at half a period. Start grids and samples elsewhere.
- A shell's offset is in thicknesses and a beam's in lengths. Axis 2 of a beam is its direction times axis 1.
- CalculiX reads 20 characters of a number and drops the rest without a word.
- `tests/corpus/run.py` needs up to 2.2 GB in each process to judge its largest meshes, of 2.4 million elements, and meshR 1.4 GB. With 16 GB, give `rounded/ pierced/ vessels/` two processes of their own at most, and run nothing large beside them.
- A test that plants a bug can leave a program that never ends. Kill its whole process group.
