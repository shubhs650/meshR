# Maintaining meshR

For whoever changes meshR after a break, or for the first time. `docs/ARCHITECTURE.md` says how it is built, and this page how to change it without breaking what it promises.

## Before anything else

1. Read `STATUS.md`: what works, the numbers of the last gate, and the known gaps.
2. `tools/setup.sh --proofs --outside` on a new machine. It takes about 10 minutes, almost all of it for the proofs of Rattle's library, which are kept in `/opt/rattle-toolchain/bazel-cache`.
3. `tools/rt test`. If all pass, the machine is ready.

## The loop

| When | Command | Time |
|---|---|---|
| After each edit | `tools/rt test NAME` with the tests of the crate, or `tools/rt build meshr` and a job of your own | under a minute |
| After a change to a `.rt` file | `tools/rt dev CRATE` | seconds |
| After changing how geometry is read, prepared or meshed | the scripts in `tests/outside` and `tests/corpus/run.py` that `CLAUDE.md` lists | 2 to 60 minutes each |
| Before a merge | `tools/rt gate SEED` with a seed that wasn't used yet | about 10 minutes |

Nothing runs in GitHub's CI, so a pull request has to say what was run and what came out.

## Where to change what

| To change | Look at | Its note | Its tests |
|---|---|---|---|
| Which STEP entities are read | `crates/geom_source` | `step-import.md` | `step_import_test` |
| A curve or a surface | `crates/geom_shape` | `shapes.md` | `shapes_test` |
| A step of preparation | `crates/prep`, then `crates/job/src/parse.rs` | `preparation.md` | `prep_test`, `try_files.py` |
| Which walls become shells, and which members beams | `crates/idealise` | `mid-surface.md`, `centreline.md` | `thin_files.py` |
| What touches, and how it is joined | `crates/assembly` | `touching.md`, `links.md` | `links_test`, `whole_files.py` |
| How large elements are | `crates/survey`, `crates/size_field` | `sizes.md` | `survey_test` |
| Triangles and quadrilaterals | `crates/mesh_surface` | `surface-mesh.md`, `quad-mesh.md` | `mesh_files.py` |
| Tetrahedra | `crates/mesh_tet`, `crates/optimise` | `tet-mesh.md`, `optimise.md` | `mesh_tet_test`, `facets_test`, `mesh_files.py`, `facet_files.py`, `compare_gmsh.py`, `compare_files.py` |
| Hexahedra, and where to cut for them | `crates/mesh_hex`, `crates/partition` | `sweep.md`, `cut.md`, `recipes.md` | `recipes_test`, `mesh_files.py --hex` |
| Curved elements | `crates/high_order` | `curved-tets.md` | `high_order_test` |
| Which method a body gets | `crates/planner` | `planner.md` | `planner_test`, `run.py --auto` |
| What counts as a valid mesh | `crates/meshcheck` | `tet-check.md`, `hex-check.md`, `shell-check.md`, `joined-check.md` | the tests with planted damage |
| What several threads do, and when a run is ended | `crates/crew` | `threads.md` | `crew_test`, `watch_test`, `thread_files.py` |
| What bad files lead to | `crates/step_file`, `crates/geom_source`, `crates/job` | `step-file.md`, `step-import.md` | `step_file_test`, `step_import_test`, `job_test`, `damage_files.py` |
| A file for a solver | `crates/io`, and its reader in `crates/meshcheck/src/abaqus*.rs` | `writers.md` | `tools/rt outside` |

## Five rules that hold the rest up

**The checker knows nothing of the engine.** `meshcheck` has its own tables of faces, its own reader and its own way to share work out. If you find yourself moving something from there into a common crate
to save lines, don't: a mistake in the common part would then be on both sides, and nobody would see it.

**Signs are exact.** A decision on what is connected to what goes through `exact`. Floating point may suggest a point, and then the point is rounded to the grid and judged there.

**The same job gives the same bytes.** So no result may depend on the order of a `HashMap`, on the time, or on which thread was faster (`docs/algorithms/threads.md`). `thread_files.py` compares.

**A refusal has a name and a place.** The name of a reason never changes its meaning, since tests and users match on it. For something new, make a new name.

**A test has to notice its bug.** After writing one, break the code in the way that it is meant to notice, see it fail, and put the code back.

## When a file is refused

1. `meshr inspect JOB` lists what is wrong with the geometry itself, each with a place.
2. `meshr plan JOB` says which method each body gets and how many elements that takes, without meshing.
3. The refusal names a face, an edge or a body by its number and by its name in the STEP file, and a point.
4. If the reason is in the engine, look for it with `grep -rn '"the-reason"' crates`. The comment above the constant says what it means.
5. If the checker refuses what the engine made, the program ends with 3. That is always a bug of ours. Write the smallest file that shows it, in `tests/corpus/make`, before you repair it.

If it takes too long or too much memory, `meshr --time S mesh JOB` ends it and says what it was at. The times of all steps go to the standard error. `docs/algorithms/tet-mesh.md` has what is slow by nature.

Never answer a refusal with a looser tolerance. Either the file is wrong, and the refusal is right, or the method needs another idea.

## Adding things

**A shape of element.** A row in `crates/mesh_core/src/shape.rs` with its node order. Its rules in `meshcheck`, which refuses it until then. A mapping in each writer, with a test of the order against CalculiX and
VTK, since orders of second order differ. A generator comes last.

**A writer.** A function in `crates/io` from `&Mesh` to text. Then something independent has to read it: for Abaqus files `meshcheck` does, and for VTK the library itself in `tools/rt outside`.

**A statement of the job file.** `parse.rs`, `docs/FORMAT.md`, and a test with a job that has it wrong. Old jobs have to go on meaning the same. If they can't, the number after `meshr-job` goes up.

**A synthetic shape.** `tests/corpus/README.md`. Work the volume and the area out by hand, not with meshR.

## Proofs

`docs/PROOF-STATUS.md` says what is proved, and just as clearly what isn't. Three crates have contracts: `exact`, `tet_rules` and `brick_rules`. For all others the compiler proves that they never touch memory
that isn't theirs, and that takes no work of yours: `tools/rt prove` says so in a few seconds.

- A crate that can't be proved memory-safe usually uses something listed in `docs/RATTLE-SUPPORT.md`. Write it another way. There is no `unsafe` here, and no entry for one.
- Goals are named after the code. Changing `<=` to `<` renames them, and then a proof seems lost that only needs its new name.
- Put the mathematics into lemmas that don't mention the code, as in `crates/tet_rules/proofs/Meaning.antt`. They survive changes.
- Bazel keeps each proof under `/opt/rattle-toolchain/bazel-cache`, and nothing takes old ones away. After some days of work they fill a disk. Files there that haven't been read for a day can go: what is
  needed again is proved again, and only the library's proofs take 10 minutes.
- If a contract is too strong to prove, don't weaken it quietly. Say so in `docs/PROOF-STATUS.md`.

## Files that were kept aside

A method that was tuned on some files will do well on them. So each gate also had files that nobody had looked at, and its report says how many passed at the first try. Once a file has been looked at, it counts
as seen for ever. The next gate needs new ones: `vessel_parts.py`, `thin_parts.py` and `whole_parts.py` make them, and mark them `held-out`.

## The compiler

Rattle is a research preview that nobody maintains, and the binary here was built by a third party. `tools/setup.sh` checks its SHA-256.

To move to another build: change `url` and `sum` in `tools/setup.sh`, and the commit in `docs/RATTLE-SUPPORT.md`. Then `tools/rt test support_test`, which tries every feature that meshR relies on, then
`tools/rt gate`, then all files.

If a result makes no sense, compare `tools/rt run X` with `RELEASE=1 tools/rt run X`. If they differ, the compiler is at fault, and a small program that shows it belongs in `support_test`.
