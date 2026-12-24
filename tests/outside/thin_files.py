#!/usr/bin/env python3
"""Meshes the vessels and frames of `thin_parts.py` as shells and beams. This is the gate of phase 3, on files that aren't in the repository.

usage: thin_files.py [--only TEXT] [--held-out] [--keep FOLDER]. Each file gets a job that turns its vessel into sheets and its members into
lines, with a size of 1/40 of the model's diagonal, and asks for an Abaqus file. It is meshed with mostly quadrilaterals and with triangles alone, in
both orders.

A file passes if the checker accepts all of its meshes, if the vessel and the frame are one connected part each, if every wall and every
profile that went into the file came out of it and no others did, and if the lines of all members with one profile are together as long as
they should be where that is known.
"""

import argparse
import collections
import concurrent.futures
import json
import math
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parents[2]
DATA = pathlib.Path(os.environ.get("MESHR_DATA", "/opt/meshr-data")) / "thin"
SHAPES = ["quad8 line3", "quad4 line2", "tri6 line3", "tri3 line2"]
# Walls between ellipses are a little thinner half way than at their ends.
WALL = 0.04


def job(name, known, shapes):
    count = len(known["members"])
    lines = ["meshr-job 1", f'geometry "{DATA / name}.step"', "unit mm"]
    if count:
        lines.append(f"group FRAME bodies 0-{count - 1}")
    if "walls" in known:
        lines += [f"group VESSEL bodies {count}", "merge-faces 0.001"]
    if count:
        lines.append("idealise beams bodies in group FRAME")
    if "walls" in known:
        lines.append("idealise shells bodies in group VESSEL")
    shapes = [shape for shape, is_there in zip(shapes.split(), ("walls" in known, count)) if is_there]
    return "\n".join(lines + ["size 1/40", "elements " + " ".join(shapes), f"output {name}.inp", f"output {name}.vtk", ""])


def sizes_of(words):
    """The sizes of a section as `thin_parts.py` has them. Of a path that is only how thick its walls are."""
    values = [float(word) for word in words[1:]]
    return (words[0], tuple(sorted(values[4::3]) if words[0] == "path" else values))


def problems(text, known):
    found = []
    for line in re.findall(r"^section (.*)$", text, re.M):
        section, rest = line.split(": ")
        found.append((section.split(" offset ")[0].split(), float(re.search(r"(?:area|length) (\S+)", rest)[1])))
    wrong = []
    walls = {float(words[1]) for words, _ in found if words[0] == "shell"}
    wanted = known.get("walls", [])
    is_near = lambda a, b: abs(a / b - 1) < WALL
    wrong += [f"a wall of {wall} came from nowhere" for wall in sorted(walls) if not any(is_near(wall, other) for other in wanted)]
    wrong += [f"the wall of {wall} is missing" for wall in wanted if not any(is_near(other, wall) for other in walls)]

    lengths = collections.defaultdict(float)
    for words, length in found:
        if words[0] == "beam":
            lengths[sizes_of(words[1:])] += length
    goals = collections.defaultdict(list)
    for member in known["members"]:
        sizes = sorted(member["sizes"]) if member["profile"] == "path" else member["sizes"]
        goals[(member["profile"], tuple(map(float, sizes)))].append(member["line"])

    def same(profiles):
        name, sizes = profiles
        return lambda other: name == other[0] and len(sizes) == len(other[1]) and all(abs(a - b) < 1e-4 for a, b in zip(sizes, other[1]))
    wrong += [f"the profile {own} came from nowhere" for own in lengths if not any(map(same(own), goals))]
    for own, lines in goals.items():
        length = sum(lengths[other] for other in list(lengths) if same(own)(other))
        if not length:
            wrong.append(f"the profile {own} is missing")
        elif all(lines):
            goal = sum(math.dist(*line) for line in lines)
            if abs(length / goal - 1) > 1e-6:
                wrong.append(f"the lines of {own} are {length} long in place of {goal}")
    parts = re.search(r"^connected parts (\d+)$", text, re.M)
    if not parts or int(parts[1]) != ("walls" in known) + bool(known["members"]):
        wrong.append(f"{parts and parts[1]} connected parts")
    return wrong


def run(name, known, shapes, folder):
    own = folder / f"{name}-{shapes.split()[0]}"
    own.mkdir(parents=True, exist_ok=True)
    (own / "job").write_text(job(name, known, shapes))
    start = time.time()
    try:
        done = subprocess.run([HERE / "build" / "meshr", "mesh", "job"], cwd=own, capture_output=True, text=True, timeout=120)
        text, code = done.stdout, done.returncode
    except subprocess.TimeoutExpired:
        text, code = "", "none after two minutes"
    (own / "log").write_text(text)
    if code != 0:
        refused = re.findall(r"^(?:refused|panicked).*$", text, re.M)
        wrong = [f"exit {code}: " + (refused[-1] if refused else text[-300:])]
    else:
        wrong = problems(text, known)
    numbers = [re.search(rf"^{what} (\d+)", text, re.M) for what in ("elements", "free edges")]
    return name, shapes, wrong, [int(number[1]) if number else 0 for number in numbers], time.time() - start


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default="")
    parser.add_argument("--held-out", action="store_true")
    parser.add_argument("--keep", type=pathlib.Path, help="a folder for the meshes")
    given = parser.parse_args()
    listed = json.loads((DATA / "list.json").read_text())
    todo = [(name, known, shapes) for name, known in listed.items() for shapes in SHAPES
            if given.only in name and (given.held_out or not known["held_out"]) and ("walls" in known or shapes.startswith("quad"))]
    failed = 0
    with tempfile.TemporaryDirectory() as folder, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        folder = given.keep.resolve() if given.keep else pathlib.Path(folder)
        for name, shapes, wrong, (elements, free), seconds in pool.map(lambda one: run(*one, folder), todo):
            failed += bool(wrong)
            print("FAILED" if wrong else "ok", f"{name}, {shapes}: {elements} elements, {free} free edges, {seconds:.1f} s", "; ".join(wrong))
    print(f"{len(todo)} runs, {failed} failed")
    sys.exit(1 if failed or not todo else 0)


if __name__ == "__main__":
    main()
