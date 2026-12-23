#!/usr/bin/env python3
"""Checks the engine's sign tests against Python's integers, which have any size.

    tests/exact_fuzz.py [COUNT] [SEED]

The formulas here are written afresh from the definitions, as general determinants, and share nothing with the engine.
"""

import collections
import itertools
import multiprocessing
import subprocess
import sys
from pathlib import Path

import numpy

ROOT = Path(__file__).resolve().parent.parent
WORKERS = 4
NAMES = ("orient", "turn x", "turn y", "turn z", "in_sphere", "moved")


def determinant(rows):
    """Of a matrix whose entries are arrays of Python integers, one place for each case. It goes by minors, from the last row."""
    size = len(rows)
    minors = {(k,): rows[-1][k] for k in range(size)}
    for row in reversed(rows[:-1]):
        width = len(next(iter(minors))) + 1
        minors = {
            columns: sum(
                (-1) ** i * row[column] * minors[columns[:i] + columns[i + 1 :]] for i, column in enumerate(columns)
            )
            for columns in itertools.combinations(range(size), width)
        }
    return minors[tuple(range(size))]


def orient(a, b, c, d):
    """Positive if a, b, c turn counterclockwise as seen from d."""
    one = a[0] * 0 + 1
    return -determinant([[*p, one] for p in (a, b, c, d)])


def in_sphere(points, heights):
    """Positive if the last point is inside the sphere through the others, and those have a positive orient."""
    one = heights[0] * 0 + 1
    return -determinant([[*p, h, one] for p, h in zip(points, heights)])


def check_signs():
    """The two signs above, on a case that can be seen: the corner of a cube, and a point within it."""
    points = [[numpy.array([v], object) for v in p] for p in ((0, 0, 0), (4, 0, 0), (0, 4, 0), (0, 0, 4), (1, 1, 1))]
    assert orient(*points[:4])[0] == 64
    assert in_sphere(points, [x * x + y * y + z * z for x, y, z in points])[0] > 0


def check(arguments):
    seed, count = arguments
    run = subprocess.run([ROOT / "build/exact_fuzz", str(seed), str(count)], capture_output=True, text=True, check=True)
    lines = run.stdout.splitlines()
    assert len(lines) == count
    table = numpy.array([[int(word) for word in line.split()] for line in lines], object)
    points = [[table[:, 3 * k + i] for i in range(3)] for k in range(5)]

    a, b, c = points[:3]
    u, v = [q - p for p, q in zip(a, b)], [q - p for p, q in zip(a, c)]
    normal = (u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
    squares = [x * x + y * y + z * z for x, y, z in points]
    # Each rank's move outweighs all lower ones, and all of them together are nothing beside a step of the squares.
    step = 1 << 140
    moved = [s * step**10 + numpy.array([step**r for r in table[:, 15 + k]], object) for k, s in enumerate(squares)]

    values = [orient(*points[:4]), *normal, in_sphere(points, squares), in_sphere(points, moved)]
    expected = numpy.stack([(value > 0).astype(int) - (value < 0).astype(int) for value in values], axis=1)
    answers = table[:, 20:].astype(int)
    seen = collections.Counter()
    for k, name in enumerate(NAMES):
        for value in (-1, 0, 1):
            seen[name, value] = int((expected[:, k] == value).sum())
    wrong = numpy.nonzero((expected != answers).any(axis=1))[0]
    return seen, len(wrong), [(lines[i], expected[i].tolist()) for i in wrong[:3]]


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 400_000
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    check_signs()
    subprocess.run([ROOT / "tools/rt", "build", "exact_fuzz"], check=True)
    with multiprocessing.Pool(WORKERS) as pool:
        results = pool.map(check, [(seed * 1000 + k, count // WORKERS) for k in range(WORKERS)])
    seen = sum((result[0] for result in results), collections.Counter())
    wrong = sum(result[1] for result in results)
    for name in NAMES:
        print(f"{name:10} -1: {seen[name, -1]:8}   0: {seen[name, 0]:8}   1: {seen[name, 1]:8}")
    for result in results:
        for line, expected in result[2]:
            print("WRONG", line, "expected", expected)
    print(f"{count} cases, {wrong} wrong")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
