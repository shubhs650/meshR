# Several threads, and the same mesh

The same job has to give the same bytes on one thread and on forty. Crate `crew`.

## Method

Work is a list of tasks with numbers. `map(count, work)` lets the threads take the next number each time they are done, so a long task doesn't hold up the others, and puts the results together
in the order of the numbers. A task reads what was there before and changes nothing that another one sees. So its result can't depend on when it ran.

What has an order of its own comes afterwards, on one thread: nodes get their numbers face by face, in the order of the faces.

`try_map` is for work that may fail. The failure with the least number counts, since that is the one that a single thread would have met first. A task after a known failure isn't begun, and those
before it always run.

A task may share out work of its own. There is one number of free threads for the whole program, and a list takes as many of them as are free when it begins, or none. So there are never more
threads at work than allowed. Which list gets how many depends on time, and nothing but time depends on it.

## What runs at once

| Work | Task | Afterwards, in order |
|---|---|---|
| Gaps between the edges of a face, and sizes along edges (`survey`) | a face or an edge | the list of sources |
| How thick the material is behind the surface (`survey`) | 64 triangles of the rough skin | the list of samples, and their sums |
| Triangles and quadrilaterals on faces (`mesh_surface`) | a face | numbers of its new nodes |
| Whole fillings with rows that begin elsewhere (`mesh_hex`) | a start | which one is kept for each source |
| Cuts of a solid, and what each of them leaves (`partition`) | a start, and then a piece that is new | what is kept, and which cut is the best |
| Determinants, quality, and pairs of facets that may touch (`meshcheck`) | 1,024 elements or facets | volumes, the least and the largest values, and refusals |

`meshcheck` uses nothing of the engine but `exact`, so it has its own few lines for this.

## Limits

`watched(limits, work)` does the work on a thread of its own. The calling one looks every 20 ms at the clock and at how much memory the program has, and gives up when either is over. The work can't be
stopped, so the caller then has to end the program. `begin(stage)` says what comes now, and `finish()` that the run may no longer be ended, which comes before the first output is written. If the run is
over at that moment, `finish()` never returns, so nothing is half written.

## Where it fails

- A panic in a task ends the whole program, as everywhere in Rattle.
- A sum of floating-point numbers depends on its order. So parts are added up in the order of the tasks, and the tasks are the same whatever the number of threads: they are cut by counts, and
  never by how many threads there are.
- A task isn't split while it runs, so a single large one takes as long as it takes.

## Tests

`watch_test`: which runs are ended, and that one that is over writes nothing. `crew_test`: results, failures and nested work on 1 to 40 threads. `tests/outside/thread_files.py`: the files that come from all STEP files are the same with one and with four threads.

## Sources

Taking the next number from a shared counter is self-scheduling: Z. Fang, P. Tang, P.-C. Yew and C.-Q. Zhu, "Dynamic processor self-scheduling for general parallel nested loops", ICPP 1987, pages 1 to
10, and IEEE Transactions on Computers 39(7).
