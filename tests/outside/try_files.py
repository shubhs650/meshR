#!/usr/bin/env python3
"""Does every step of `prep` with every STEP file of the test sets, and says how often each one worked. The files aren't in the repository.

usage: try_files.py [--only TEXT] [--report FILE]. `tools/fetch-benchmarks.sh` and `vessel_parts.py` get the files.

What a step should make of a file, nobody has written down, so this only finds what is wrong for certain: a crash, a run of more than a
minute (or of a tenth of a second for each face, which only a tire with 2,731 faces needs), a volume that changes where only faces or edges are merged, a model that doesn't know how far its edges are from its faces and
vertices, which `try_steps` checks after each step, and faces that seem to cross. All of these solids are good, so no faces do.
"""

import argparse
import collections
import concurrent.futures
import os
import pathlib
import re
import subprocess
import sys

from mesh_files import DATA, HERE, files

KEEPS = ("sew", "same faces", "smooth edges")


def run(file):
    seconds = max(60, file.read_bytes().count(b"ADVANCED_FACE") // 10)
    try:
        done = subprocess.run([HERE / "build/try_steps", file], capture_output=True, text=True, timeout=seconds)
    except subprocess.TimeoutExpired:
        return f"it takes more than {seconds} seconds", ""
    if done.returncode != 0:
        return f"exit {done.returncode}: {done.stderr.strip()[:200]}", done.stdout
    if "faces-cross" in done.stdout:
        return "faces seem to cross", done.stdout
    for step, before, after in re.findall(r"^  ([a-z ]+): .*: volume (\S+) to (\S+) ", done.stdout, re.M):
        if step in KEEPS and abs(float(after) - float(before)) > 1e-5 * float(before):
            return f"{step} change the volume from {before} to {after}", done.stdout
    return None, done.stdout


def main():
    options = argparse.ArgumentParser()
    options.add_argument("--only", default="")
    options.add_argument("--report")
    options = options.parse_args()
    subprocess.run([HERE / "tools/rt", "build", "try_steps"], check=True)
    todo = sorted((file for file in files(False, False) if options.only in str(file)), key=lambda file: -file.stat().st_size)
    table, report, failed = collections.defaultdict(collections.Counter), [], 0
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        for file, (wrong, text) in zip(todo, pool.map(run, todo)):
            report.append(text)
            if wrong:
                failed += 1
                print(f"FAIL {file.relative_to(DATA)}: {wrong}", flush=True)
            for step, bad, what in re.findall(r"^  ([a-z ]+): [\d.]+ s, (\d+) failed; (.*)", text, re.M):
                table[step]["changed"] += what != "nothing to do"
                table[step]["refused items"] += int(bad)
    for step, counts in table.items():
        print(f"{step}: {counts['changed']} files changed, {counts['refused items']} items refused")
    if options.report:
        pathlib.Path(options.report).write_text("\n".join(report))
    print(f"{len(todo)} files, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
