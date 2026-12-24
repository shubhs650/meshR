# What Rattle supports, as probed

Prebuilt compiler from commit 3237c1496bb7566637d2bacf51c67d8c984d4e56, archive SHA-256 `90d6f508…fb03c`, checked on
2026-12-23 on 4 x86-64 cores with 15 GB. `tests/support_test.rs` holds the probes as a permanent test, so a new compiler
can be tried with `tools/rt test support_test`.

## Works

| Feature | Notes |
|---|---|
| Checks at run time in `.rs` files | Bad index, integer overflow and `unwrap` panic with file and line, also with `-O3` and without proofs |
| `HashMap`, `BTreeMap`, `HashSet`, `BinaryHeap`, `VecDeque`, sorting | Never let the order of a `HashMap` reach a result |
| Traits, `dyn`, closures, generics, iterators, `const` generics, pattern matching | |
| `i128` and `u128` | Including `checked_mul` and printing |
| `f64` printing and reading | 20,000 random numbers come back bit for bit, with `{}` and `{:e}` |
| `sin`, `cos`, `atan2`, `sqrt`, `mul_add` | Within an ulp or so where tried |
| Files, buffered input and output, arguments, exit codes, time | |
| `thread::scope`, `thread::spawn`, `Mutex`, atomics, `mpsc` | |
| Proofs of memory safety for `.rs` crates | Automatic for all of ours so far |

## Differs from Rust, or doesn't work

| What | What to do |
|---|---|
| A panic ends the process with an illegal instruction, exit code 132 | Expected failures are `Result`s. `catch_unwind` never returns. |
| `thread.join()` returns `Result<_, Infallible>` | `let Ok(x) = handle.join() else { unreachable!() };` |
| A crate that only has `core` can't derive `Debug` | `exact::Point` has none, so neither do types that hold one |
| Two crates in a build can't share a name | `tools/rt` calls a program's own crate `NAME_main` |
| A proved crate with constant tables of slices fails without `const_eval = True` in its `BUILD.bazel` | Add it, as in `mesh_core` |
| `std::ptr::eq` on references compares raw pointers, and the automatic proof of memory safety stops there | Give things numbers and compare those |
| A field can't be moved out of a struct with private fields | Clone it |
| The sum of an empty list of `f64` is -0.0, as in Rust | Add 0.0 before printing |
| No procedural macros, build scripts or package manager | |
| Plain `.rt` code checks nothing at run time when built without proofs | Keep `.rt` for code with contracts |
| No access to other targets than x86-64 Linux with AVX2 | |

## For proofs

- `use auto as default_tactic` closed every goal of the exact integer tests. Identities between products need
  `simp casts (ring (reify atom) unfold alike in tt)` through the rationals, as in `crates/exact/proofs/Casts.antt`,
  since `omega` is linear.
- `omega` proves lexicographic order and rotations of triples by itself.
- "There is" in a clause is written `(i : ℕ) × (x : A) × P`.
- Goals and facts are named after the code, with its operators, as in `if-orient-le0`. Changing `<=` to `<` renames them.
- `proofs/Lib.antt` can't import from `Invariants`, so what both need goes into `specs/`.
- For a loop over a slice, say in the invariant that what is left completes the result (`now.x-iterator`). It needs no list
  of what is done.
- A `.rs` crate calls a `.rt` crate directly if the function has no `requires`.

## Times

On 4 cores:

| Step | Time |
|---|---|
| `tools/setup.sh` on a new machine, without proofs | under half a minute |
| Proofs of the standard library, once | 9 min 47 s |
| Proof of one of our crates after a change | 4 to 7 s, and 11 s for `meshcheck` |
| `.dev` run while proving | 2 to 7 s |
| All proofs, nothing changed | under 1 s |
| Build of a program for development | 0.04 to 0.12 s |
| Build of a program with `-O3` | 0.2 to 1.1 s |

## No miscompilation found so far

None has shown up in these tests. The sign tests, where one would hurt most, give the same answers as Python's integers in
1,200,000 cases from an optimized build. The compiler's authors list known ones, so a result that makes no sense may be the
compiler's: first compare `tools/rt run X` with `RELEASE=1 tools/rt run X`.
