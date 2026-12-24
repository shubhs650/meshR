#!/usr/bin/env python3
"""Solves our meshes with CalculiX, and compares stresses with exact solutions.

usage: solve.py DIRECTORY, which has files that `tools/rt outside` writes. CalculiX is only used here, and no part of the engine.
docs/algorithms/writers.md says why, and has the results. The exact solutions are in A. F. Bower, Applied Mechanics of Solids, sections 4.1.4
(sphere) and 4.1.9 (cylinder), https://solidmechanics.org/Text/Chapter4_1/Chapter4_1.php
"""

import math
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

E, NU = 200000.0, 0.3


def mesh(folder, name):
    """The nodes, the elements by region, and the sets of faces, from an input file"""
    nodes, regions, on_face, part = {}, {}, {}, None
    for line in open(f"{folder}/{name}.inp"):
        line = line.strip()
        if line.startswith("**"):
            continue
        if line.startswith("*"):
            words = [word.strip() for word in line.split(",")]
            part = (words[0], next((word.split("=")[1] for word in words if word.startswith(("ELSET=", "NSET=", "NAME="))), None))
            continue
        items = [item for item in line.split(",") if item]
        if part[0] == "*NODE":
            nodes[int(items[0])] = tuple(float(item) for item in items[1:])
        elif part[0] == "*ELEMENT":
            regions.setdefault(part[1], []).extend(int(item) for item in items)
        elif part[0] == "*NSET":
            on_face.setdefault(int(part[1].split("_")[-1]), []).extend(int(item) for item in items)
    return nodes, regions, on_face


def solve(folder, name, supports, pressures, output):
    """Runs CalculiX and returns the tables that it prints, each a list of rows"""
    text = f"*MATERIAL, NAME=MATERIAL\n*ELASTIC\n{E}, {NU}\n*INCLUDE, INPUT={name}.inp\n"
    text += "*BOUNDARY\n" + "".join(f"{node}, {first}, {last}\n" for node, first, last in supports)
    text += "*STEP\n*STATIC\n*DSLOAD\n" + "".join(f"S_FACE_{face}, P, {pressure}\n" for face, pressure in pressures)
    text += output + "*END STEP\n"
    job = f"{name}_{len(pressures)}_job"
    with open(f"{folder}/{job}.inp", "w") as file:
        file.write(text)
    run = subprocess.run(["ccx", job], cwd=folder, capture_output=True, text=True, timeout=600, env={**os.environ, "OMP_NUM_THREADS": "1"})
    assert run.returncode == 0 and "*ERROR" not in run.stdout, f"{name}: CalculiX says\n{run.stdout[-1500:]}"
    tables, rows, surface = {}, [], None
    for line in open(f"{folder}/{job}.dat"):
        words = line.split()
        if not words:
            continue
        try:
            rows.append([float(word) for word in words])
        except ValueError:
            if "for surface set" in line:
                surface = words[4]
            # A surface's results have a heading for each kind.
            rows = tables.setdefault((surface, words[0]) if surface else words[0], [])
    return tables


def held(nodes, candidates):
    """Three nodes that only stop the body from moving as a whole: far apart, and never held against each other"""
    a = min(candidates, key=lambda n: nodes[n])
    b = max(candidates, key=lambda n: math.dist(nodes[n], nodes[a]))
    ab = [q - p for p, q in zip(nodes[a], nodes[b])]

    def cross(n):
        ac = [q - p for p, q in zip(nodes[a], nodes[n])]
        return [ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]]

    c = max(candidates, key=lambda n: math.hypot(*cross(n)))
    axis = max(range(3), key=lambda k: abs(ab[k]))
    normal = cross(c)
    out = max((k for k in range(3) if k != axis), key=lambda k: abs(normal[k]))
    side = 3 - axis - out
    return [(a, 1, 3), (b, side + 1, side + 1), (b, out + 1, out + 1), (c, out + 1, out + 1)]


def printed(regions, what):
    return "".join(f"*EL PRINT, ELSET={region}\n{what}\n" for region in regions)


def squeezed(folder, name, allowed):
    """The same pressure on all faces has to give that stress everywhere, whatever the mesh."""
    nodes, regions, on_face = mesh(folder, name)
    supports = []
    if name == "each":
        first = 1
        for count in [4, 6, 8, 10, 15, 20]:
            supports += held(nodes, range(first, first + count))
            first += count
    else:
        supports = held(nodes, on_face[0] if len(on_face[0]) > 8 else sorted(nodes))
    tables = solve(folder, name, supports, [(face, 10.0) for face in on_face], printed(regions, "S, EVOL"))
    worst = max(abs(value - should) for row in tables["stresses"] for value, should in zip(row[2:], [-10.0] * 3 + [0.0] * 3)) / 10.0
    volume = sum(row[1] for row in tables["volume"])
    assert worst < allowed, f"{name}: a stress is {worst:.2e} of the pressure off, and {allowed:.0e} is allowed"
    return f"{name} squeezed: stress within {worst:.1e} of the pressure at {len(tables['stresses'])} points, volume {volume:.6f}"


def sides(folder, name):
    """CalculiX has to find each named surface where the nodes of its CAD face are, and facing away from its element."""
    nodes, regions, on_face = mesh(folder, name)
    first, supports, element_of = 1, [], {}
    for number, (count, faces) in enumerate([(4, 4), (6, 5), (8, 6), (10, 4), (15, 5), (20, 6)]):
        own = range(first, first + count)
        supports += held(nodes, own)
        for face in range(len(element_of), len(element_of) + faces):
            element_of[face] = own
        first += count
    assert sorted(on_face) == sorted(element_of)
    output = "".join(f"*SECTION PRINT, SURFACE=S_FACE_{face}, NAME=P{face}\nSOF, SOM\n" for face in on_face)
    tables = solve(folder, name, supports, [(0, 10.0)], output)

    def middle(numbers):
        return [sum(nodes[number][k] for number in numbers) / len(numbers) for k in range(3)]

    for face, numbers in on_face.items():
        (row,) = tables[f"S_FACE_{face}", "center"]
        should, outward = middle(numbers), [a - b for a, b in zip(middle(numbers), middle(element_of[face]))]
        assert math.dist(row[:3], should) < 1e-5, f"S_FACE_{face} is at {row[:3]}, and its nodes are around {should}"
        assert sum(a * b for a, b in zip(row[3:], outward)) > 0, f"S_FACE_{face} looks into its element"
    return f"{name}: {len(on_face)} named surfaces are where they should be"


def pressurized(folder, name, inner_face, inner, outer, power):
    """The stress errors of a thick cylinder with open ends (power 2) or a sphere (power 3) with pressure inside, at all integration
    points: on average (root of the mean square) and at worst, as parts of the largest stress"""
    nodes, regions, _ = mesh(folder, name)
    pressure = 10.0
    tables = solve(folder, name, held(nodes, sorted(nodes)), [(inner_face, pressure)], printed(regions, "S") + printed(regions, "COORD"))
    a, b = inner**power, outer**power
    scale = pressure * a / (b - a)
    largest = scale * (1 + b / a / (power - 1))
    points = {(row[0], row[1]): row[2:] for row in tables["global"]}
    worst, squares = 0.0, 0.0
    for row in tables["stresses"]:
        x, y, z = points[row[0], row[1]]
        sxx, syy, szz, sxy, sxz, syz = row[2:]
        across = (x, y, 0.0) if power == 2 else (x, y, z)
        r = math.hypot(*across)
        n = [at / r for at in across]
        radial = n[0] ** 2 * sxx + n[1] ** 2 * syy + n[2] ** 2 * szz + 2 * (n[0] * n[1] * sxy + n[0] * n[2] * sxz + n[1] * n[2] * syz)
        # The cylinder has no stress along its axis, and the sphere has two equal ones around.
        hoop = (sxx + syy + szz - radial) / (power - 1)
        error = max(abs(radial - scale * (1 - b / r**power)), abs(hoop - scale * (1 + b / r**power / (power - 1))))
        worst = max(worst, error)
        squares += error * error
    return math.sqrt(squares / len(tables["stresses"])) / largest, worst / largest


SHAPES = {"tube": (0, 1.0, 1.1, 2), "hollow_ball": (1, 0.9, 1.0, 3), "thick_tube": (0, 1.0, 2.0, 2), "thick_ball": (1, 1.0, 2.0, 3)}


def thin(folder, shape):
    """Second-order elements, one through the wall"""
    mean, worst = pressurized(folder, f"{shape}_2", *SHAPES[shape])
    assert mean < 0.01 and worst < 0.1, f"{shape}: errors {mean:.2%} on average and {worst:.2%} at worst"
    return f"{shape} under pressure: stress {mean:.2%} off on average, {worst:.2%} at worst"


def inner_face(folder, name, radius):
    """The CAD face of a pipe whose nodes all have this distance from the axis"""
    nodes, _, on_face = mesh(folder, name)
    (face,) = (face for face, own in on_face.items() if all(abs(math.hypot(*nodes[node][:2]) - radius) < 1e-6 for node in own))
    return face


def bricks(folder, shape, inner, order, sizes, allowed):
    """Hexahedra, and wedges in some, in pipes: how far the stress is off on average with each size, and by how much it gets better"""
    errors = [pressurized(folder, name, inner_face(folder, name, inner), inner, 1.0, 2)[0] for name in (f"{shape}_{order}_{size}" for size in sizes)]
    assert errors[-1] < allowed, f"{shape}, order {order}: {errors[-1]:.2%} off, and {allowed:.2%} is allowed"
    least = [1.7, 3.0][order - 1]
    assert len(sizes) < 2 or errors[0] / errors[1] > least, f"{shape}, order {order}: half the size leaves {errors[1]:.2%} of {errors[0]:.2%}"
    return f"{shape} under pressure, order {order}: stress {', '.join(f'{error:.3%}' for error in errors)} off"


def converging(folder, shape, order):
    """Half the size has to leave about a half of the error with first-order elements, and a quarter with second-order ones."""
    coarse, fine = (pressurized(folder, f"{shape}_{order}_{size}", *SHAPES[shape])[0] for size in ("coarse", "fine"))
    least = [1.7, 3.0][order - 1]
    assert coarse / fine > least, f"{shape}, order {order}: half the size leaves {fine:.2%} of {coarse:.2%}"
    return f"{shape} under pressure, order {order}: stress {coarse:.2%} off, and {fine:.2%} with half the size"


def cases():
    exact, curved = 1e-6, 1e-2
    yield sides, ("each",)
    for name in ["each", "block_1", "block_2", "flange_1", "nozzle_1"]:
        yield squeezed, (name, exact)
    for name in ["hexes_1_3", "hexes_2_3", "bricks_2_3"]:
        yield squeezed, (name, exact)
    # CalculiX has two integration points in a C3D6, which isn't enough for one whose sides aren't flat.
    yield squeezed, ("bricks_1_3", 0.03)
    yield bricks, ("brick_pipe", 0.5, 1, [4, 8], 0.07)
    yield bricks, ("brick_pipe", 0.5, 2, [4, 8], 0.0015)
    yield bricks, ("brick_tube", 10 / 11, 1, [2], 0.05)
    yield bricks, ("brick_tube", 10 / 11, 2, [1], 0.0002)
    for name in ["flange_2", "nozzle_2"]:
        yield squeezed, (name, curved)
    for shape in ["tube", "hollow_ball"]:
        yield thin, (shape,)
    for shape in ["thick_tube", "thick_ball"]:
        for order in [1, 2]:
            yield converging, (shape, order)


def main():
    folder, failed = sys.argv[1], 0
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for run in [pool.submit(case, folder, *rest) for case, rest in cases()]:
            try:
                print(run.result(), flush=True)
            except AssertionError as error:
                failed += 1
                print("FAILED:", error, flush=True)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
