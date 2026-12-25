#!/usr/bin/env python3
"""Meshes every STEP file of all test sets with several threads and with one, and asks for the same bytes. Which thread is faster must never show.

usage: thread_files.py [--only TEXT] [--threads N...] [--sets NAME...] [--against PROGRAM]. The files of the sets nist, step-conformance, mambo, vessels, thin and whole aren't in the
repository, and those of corpus are. Each file gets one job with elements of second order, and one that leaves every choice to the planner.

A job passes if the solver file, or the refusal, and all that the program says but its times are the same for each number of threads. Whether the mesh is right, the
other scripts say. With --against, the first of the runs is by another build of the program, which should give the same too.
"""

import argparse
import concurrent.futures
import hashlib
import pathlib
import re
import subprocess
import sys
import tempfile

from mesh_files import DATA, HERE, files

JOBS = {
    "tet10": 'geometry "{}"\nunit mm\nsize 1/20\nsmallest 1/400\nturn 30\nelements tet10 quad8 line3\noutput mesh.inp\n',
    "auto": 'geometry "{}"\nunit mm\nsize 1/20\nsmallest 1/400\nauto\nelements auto\noutput mesh.inp\n',
}
# Many cores work at once on one file then, so only so many files are open.
AT_ONCE = 2


def listed(sets):
    found = [file for file in files(True, False) if file.relative_to(DATA).parts[0] in sets]
    found += [file for name in ("thin", "whole") if name in sets for file in sorted((DATA / name).glob("*.step"))]
    return found + (sorted((HERE / "tests/corpus/parts").rglob("*.step")) if "corpus" in sets else [])


def run(program, file, job, threads):
    """What a user gets, without the times"""
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "job").write_text("meshr-job 1\n" + JOBS[job].format(file))
        try:
            count = ["--threads", str(threads)] if threads else []
            done = subprocess.run([program, *count, "mesh", "job"], cwd=folder, capture_output=True, text=True, timeout=600)
        except subprocess.TimeoutExpired:
            return "it takes more than ten minutes"
        if done.returncode not in (0, 1):
            return f"exit {done.returncode}: {done.stderr[-300:]}"
        made = folder / "mesh.inp"
        said = [line for line in (done.stdout + done.stderr).splitlines() if not re.search(r"\d s$", line)]
        return done.returncode, "\n".join(said), hashlib.sha256(made.read_bytes()).hexdigest() if made.exists() else "no file"


def compare(program, against, file, job, counts):
    runs = [run(against, file, job, None)] if against else []
    runs += [run(program, file, job, threads) for threads in counts]
    for one in runs:
        if isinstance(one, str):
            return one
    first = runs[0]
    for threads, one in zip(counts, runs[-len(counts):]):
        if one != first:
            lines = [(a, b) for a, b in zip(first[1].splitlines(), one[1].splitlines()) if a != b]
            return f"{threads} threads give something else: {lines[0] if lines else 'only the file differs'}"
    return None


def main():
    options = argparse.ArgumentParser()
    options.add_argument("--only", default="")
    options.add_argument("--threads", type=int, nargs="+", default=[1, 4])
    options.add_argument("--sets", nargs="+", default=["nist", "step-conformance", "mambo", "vessels", "thin", "whole"])
    options.add_argument("--jobs", nargs="+", default=list(JOBS), choices=list(JOBS))
    options.add_argument("--against")
    options = options.parse_args()
    subprocess.run([HERE / "tools/rt", "build", "meshr"], check=True)
    todo = [(file, job) for file in listed(options.sets) if options.only in str(file) for job in options.jobs]
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(AT_ONCE) as pool:
        wrongs = pool.map(lambda one: compare(HERE / "build/meshr", options.against, *one, options.threads), todo)
        for done, ((file, job), wrong) in enumerate(zip(todo, wrongs), 1):
            if wrong:
                failed += 1
                print(f"FAIL {file.name} [{job}]: {wrong}", flush=True)
            if done % 50 == 0:
                print(f"{done} of {len(todo)}", file=sys.stderr, flush=True)
    print(f"{len(todo)} jobs with {' and '.join(map(str, options.threads))} threads, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
