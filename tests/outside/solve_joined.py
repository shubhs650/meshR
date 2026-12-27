#!/usr/bin/env python3
"""Solves meshes of several shapes, and parts that ties and links hold together, with CalculiX, and compares with theory.

usage: solve_joined.py DIRECTORY, which has files that `build/write_joined` wrote. CalculiX is only used here, and no part of the engine.
docs/algorithms/writers.md has what came out.
"""

import math
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

YOUNG, POISSON = 1e5, 0.3


def read(folder, name):
    """The nodes, and the names of the surfaces with the nodes on them"""
    nodes, sets, part = {}, {}, None
    for line in open(f"{folder}/{name}.inp"):
        line = line.strip()
        if line.startswith("*"):
            words = [word.strip() for word in line.split(",")]
            part = (words[0], next((word.split("=")[1] for word in words if word.startswith("NSET=")), None))
        elif part[0] == "*NODE":
            number, *place = line.split(",")
            nodes[int(number)] = tuple(float(x) for x in place)
        elif part[0] == "*NSET":
            sets.setdefault(part[1], []).extend(int(item) for item in line.split(",") if item)
    return nodes, sets


# The nodes of an element's sides as Abaqus counts them. A normal by the order of the nodes points inwards.
SIDES = {
    4: ["123", "142", "243", "341"], 6: ["123", "465", "1452", "2563", "3641"], 8: ["1234", "5876", "1562", "2673", "3784", "4851"],
}


def pushed(folder, name, by):
    """Nodal forces of a pressure on all of the geometry's faces. CalculiX itself takes one from the bent side of a wedge with an error"""
    nodes, _ = read(folder, name)
    elements, numbers, sides, part = {}, [], [], None
    for line in open(f"{folder}/{name}.inp"):
        if line.startswith("*"):
            part = line.split(",")[0].strip() if not line.startswith("*SURFACE") or "S_FACE_" in line else None
        elif part == "*ELEMENT":
            numbers.extend(int(word) for word in line.split(",") if word.strip())
            # A line that ends with a comma goes on.
            if not line.rstrip().endswith(","):
                elements[numbers[0]] = numbers[1:]
                numbers = []
        elif part == "*SURFACE":
            number, side = line.split(",")
            own = elements[int(number)]
            around = [own[int(k) - 1] for k in SIDES[len(own)][int(side.strip()[1:]) - 1]]
            sides.append([node for k, node in enumerate(around) if node != around[k - 1]])
    cross = lambda a, b: [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    mix = lambda weights, side: [sum(weight * nodes[node][k] for weight, node in zip(weights, side)) for k in range(3)]
    forces = {}
    for side in sides:
        if len(side) == 3:
            points = [([1 / 3] * 3, [-1, 1, 0], [-1, 0, 1], 0.5)]
        else:
            half = 1 / math.sqrt(3)
            points = [([(1 - r) * (1 - s) / 4, (1 + r) * (1 - s) / 4, (1 + r) * (1 + s) / 4, (1 - r) * (1 + s) / 4],
                       [(s - 1) / 4, (1 - s) / 4, (1 + s) / 4, (-1 - s) / 4], [(r - 1) / 4, (-1 - r) / 4, (1 + r) / 4, (1 - r) / 4], 1.0)
                      for r in (-half, half) for s in (-half, half)]
        for shapes, along, across, weight in points:
            normal = cross(mix(along, side), mix(across, side))
            for shape, node in zip(shapes, side):
                force = forces.setdefault(node, [0.0] * 3)
                for k in range(3):
                    force[k] += by * weight * shape * normal[k]
    return "*CLOAD\n" + "".join(f"{node}, {k + 1}, {force[k]:.12e}\n" for node, force in sorted(forces.items()) for k in range(3))


def solve(folder, name, case, supports, loads):
    """Displacements by node, stresses by element and integration point, and the sum of the reactions"""
    materials = f"*MATERIAL, NAME=MATERIAL\n*ELASTIC\n{YOUNG}, {POISSON}\n*DENSITY\n1.0\n"
    materials += f"*MATERIAL, NAME=MESHR_LINK\n*ELASTIC\n{1000 * YOUNG}, 0.0\n*DENSITY\n1e-9\n"
    text = materials + f"*INCLUDE, INPUT={name}.inp\n*NSET, NSET=EVERY, GENERATE\n1, {len(read(folder, name)[0])}\n*BOUNDARY\n"
    text += "".join(f"{node}, {direction}, {direction}, {value:.10e}\n" for node, direction, value in supports)
    held = sorted({node for node, _, _ in supports})
    text += "*NSET, NSET=HELD\n" + "".join(f"{node},\n" for node in held)
    text += f"*STEP\n*STATIC\n{loads}*NODE PRINT, NSET=EVERY\nU\n*NODE PRINT, NSET=HELD, TOTALS=ONLY\nRF\n"
    solids = [line.split("ELSET=")[1].strip() for line in open(f"{folder}/{name}.inp") if line.startswith("*ELSET") and "E_BODY_" in line]
    text += "".join(f"*EL PRINT, ELSET={body}\nS\n" for body in solids) + "*END STEP\n"
    job = f"{name}_{case}_job"
    with open(f"{folder}/{job}.inp", "w") as file:
        file.write(text)
    run = subprocess.run(["ccx", job], cwd=folder, capture_output=True, text=True, timeout=600, env={**os.environ, "OMP_NUM_THREADS": "1"})
    assert run.returncode == 0 and "*ERROR" not in run.stdout, f"{job}: CalculiX says\n{run.stdout[-1500:]}"
    missed = [line for line in run.stdout.splitlines() if "no tied MPC" in line]
    assert not missed, f"{job}: {missed[0]}"
    moved, stress, force, rows = {}, {}, None, None
    for line in open(f"{folder}/{job}.dat"):
        words = line.split()
        if not words:
            continue
        if words[0] in ("displacements", "stresses", "total"):
            rows = words[0]
        elif rows == "displacements":
            moved[int(words[0])] = [float(word) for word in words[1:4]]
        elif rows == "stresses":
            stress[int(words[0]), int(words[1])] = [float(word) for word in words[2:8]]
        elif rows == "total":
            force = [float(word) for word in words]
    return moved, stress, force


def patch(folder, name):
    """The displacements on the border are linear, or the pressure is the same all over it: one stress everywhere"""
    nodes, sets = read(folder, name)
    border = sorted({node for key, on in sets.items() if re.match(r"N_FACE_\d+$", key) for node in on})
    slope = [[1e-3, 5e-4, 2e-4], [5e-4, -4e-4, 3e-4], [2e-4, 3e-4, 7e-4]]
    want = {node: [sum(a * x for a, x in zip(row, place)) for row in slope] for node, place in nodes.items()}
    moved, stress, _ = solve(folder, name, "stretched", [(node, k + 1, want[node][k]) for node in border for k in range(3)], "")
    shear, bulk = YOUNG / (2 * (1 + POISSON)), YOUNG * POISSON / ((1 + POISSON) * (1 - 2 * POISSON)) * sum(slope[k][k] for k in range(3))
    should = [2 * shear * slope[k][k] + bulk for k in range(3)] + [2 * shear * slope[0][1], 2 * shear * slope[0][2], 2 * shear * slope[1][2]]
    top = max(map(abs, should))
    one = max(abs(a - b) for row in stress.values() for a, b in zip(row, should)) / top
    inner = max((abs(a - b) for node in nodes for a, b in zip(moved[node], want[node])), default=0.0) / 1e-3
    assert stress and one < 1e-5 and inner < 1e-5, f"{name}: a stress is {one:.2e} off, a displacement {inner:.2e}"

    # Three nodes keep it in its place.
    a = min(nodes, key=lambda node: nodes[node])
    far = lambda axis: max(nodes, key=lambda node: nodes[node][axis])
    supports = [(a, 1, 0.0), (a, 2, 0.0), (a, 3, 0.0), (far(0), 2, 0.0), (far(0), 3, 0.0), (far(1), 3, 0.0)]
    surfaces = [key.replace("N_", "S_") for key in sets if re.match(r"N_FACE_\d+$", key)]
    loads = "*DSLOAD\n" + "".join(f"{key}, P, 100.0\n" for key in surfaces)
    if "TYPE=C3D6" in open(f"{folder}/{name}.inp").read():
        loads = pushed(folder, name, 100.0)
    _, stress, _ = solve(folder, name, "pressed", supports, loads)
    two = max(abs(a - b) for row in stress.values() for a, b in zip(row, [-100, -100, -100, 0, 0, 0])) / 100
    assert two < 1e-5, f"{name}: pressed, a stress is {two:.2e} off"
    return 0, f"{name}: a linear field within {one:.1e}, pressure on all sides within {two:.1e}"


def bar(folder, name):
    """A bar of 10 by 2 by 2 that is half of one shape and half of another, bent by a force"""
    nodes, _ = read(folder, name)
    ends = [[node for node, place in nodes.items() if abs(place[0] - x) < 1e-6] for x in (0.0, 10.0)]
    # Each end node takes a share by how many cells it is in.
    share = [(1 if nodes[node][1] in (0.0, 2.0) else 2) * (1 if nodes[node][2] in (0.0, 2.0) else 2) for node in ends[1]]
    loads = "*CLOAD\n" + "".join(f"{node}, 3, {100 * part / sum(share)}\n" for node, part in zip(ends[1], share))
    moved, _, force = solve(folder, name, "bent", [(node, k, 0.0) for node in ends[0] for k in (1, 2, 3)], loads)
    inertia, area = 2**4 / 12, 4
    should = 100 * 1000 / (3 * YOUNG * inertia) + 100 * 10 * 6 / 5 / (YOUNG / 2.6 * area)
    found = sum(moved[node][2] for node in ends[1]) / len(ends[1]) / should
    return abs(found - 1), f"{name}: bends by {found:.3f} of theory"


def stacked(folder, name):
    """A block tied onto another one as wide, pulled: one stress in both, but for what is near the tie"""
    nodes, sets = read(folder, name)
    supports = [(node, 3, 0.0) for node, place in nodes.items() if place[2] == 0.0]
    find = lambda x, y: next(node for node, place in nodes.items() if place == (x, y, 0.0))
    supports += [(find(-1.0, -1.0), 1, 0.0), (find(-1.0, -1.0), 2, 0.0), (find(1.0, -1.0), 2, 0.0)]
    top = next(key for key, on in sets.items() if key.startswith("N_FACE_") and all(abs(nodes[node][2] - 2) < 1e-6 for node in on))
    moved, stress, force = solve(folder, name, "pulled", supports, f"*DSLOAD\n{top.replace('N_', 'S_')}, P, -100.0\n")
    height = sum(moved[node][2] for node in sets[top]) / len(sets[top]) / (100 / YOUNG * 2)
    worst = max(abs(row[2] - 100) for row in stress.values()) / 100
    assert abs(height - 1) < 0.03 and abs(force[2] + 400) < 1e-3, f"{name}: it grows by {height:.4f} of theory, and holds {force}"
    return abs(height - 1), f"{name}: grows by {height:.4f} of theory, a stress is up to {worst:.1%} off"


def pressed(folder, name):
    """A quarter of a pipe of two layers that are tied, under pressure inside and unable to grow longer, against Lame's solution"""
    nodes, sets = read(folder, name)
    faces = {key: on for key, on in sets.items() if key.startswith("N_FACE_")}
    radius = lambda node: math.hypot(*nodes[node][:2])
    # CalculiX holds the nodes of the first side of a tie by the others, and takes no support there.
    tied = first_sides(folder, name)
    supports = []
    for node, (x, y, z) in nodes.items():
        if node in tied and abs(radius(node) - 1.4) < 1e-2:
            continue
        supports += [(node, k, 0.0) for k, is_held in ((1, abs(x) < 1e-9), (2, abs(y) < 1e-9), (3, z in (0.0, 0.5))) if is_held]
    inside = next(key for key, on in faces.items() if all(abs(radius(node) - 1) < 1e-3 for node in on))
    moved, stress, _ = solve(folder, name, "pressed", supports, f"*DSLOAD\n{inside.replace('N_', 'S_')}, P, 100.0\n")
    grown = lambda r: (1 + POISSON) / YOUNG * 100 / 3 * ((1 - 2 * POISSON) * r + 4 / r)
    ends = {r: [moved[node][0] * nodes[node][0] / r + moved[node][1] * nodes[node][1] / r for node in nodes if abs(radius(node) - r) < 1e-3] for r in (1.0, 2.0)}
    parts = [sum(all_) / len(all_) / grown(r) for r, all_ in ends.items()]
    spread = [(max(all_) - min(all_)) / grown(r) for r, all_ in ends.items()]
    return max(abs(part - 1) for part in parts), f"{name}: grows inside by {parts[0]:.4f} and outside by {parts[1]:.4f} of theory, by {max(spread):.4f} more in one place than in another"


def first_sides(folder, name):
    """The nodes of the elements in the surface of the first side"""
    elements, surface, part, goes_on = {}, [], None, False
    for line in open(f"{folder}/{name}.inp"):
        line = line.strip()
        if line.startswith("*"):
            part = line
            continue
        items = [item for item in line.split(",") if item]
        if part.startswith("*ELEMENT"):
            if goes_on:
                elements[last] += map(int, items)
            else:
                last = int(items[0])
                elements[last] = [int(item) for item in items[1:]]
            goes_on = line.endswith(",")
        elif part.startswith("*SURFACE, NAME=S_TIE_0_FIRST"):
            surface.append(int(items[0]))
    return {node for element in surface for node in elements[element]}


def joined(folder, name):
    """A solid bar of 1 by 0.2 by 5 that goes on as a beam or shell of the same length, pulled, bent both ways and twisted"""
    nodes, _ = read(folder, name)
    is_pipe, is_shell = name.startswith("pipe_beam"), name.startswith("shell")
    start = 0.1 if name.endswith("before") else 0.0
    supports = [(node, k, 0.0) for node, place in nodes.items() if abs(place[0] + 5) < 1e-6 for k in (1, 2, 3)]
    tip = [node for node, place in nodes.items() if abs(place[0] - 5 - start) < 1e-6]
    # The share of each node of a quadratic edge of two elements
    weights = {-0.5: 1, -0.25: 4, 0.0: 2, 0.25: 4, 0.5: 1} if is_shell else {0.0: 12}
    area, across, along = 0.2, 0.2**3 / 12, 0.2 / 12
    if is_pipe:
        inner, outer = 0.045, 0.05
        other = [math.pi * (outer**2 - inner**2)] + [math.pi / 4 * (outer**4 - inner**4)] * 2
    else:
        other = [area, across, along]
    # The load is at the last nodes, and moves those more than the whole section. So another place is compared.
    at = min({round(place[0], 6) for place in nodes.values() if place[0] > 3}, key=lambda x: abs(x - 3.6))
    row = [node for node, place in nodes.items() if abs(place[0] - at) < 1e-6 and round(place[1], 6) in weights]
    row = [node for node in row if len(row) in (1, 5)] or row
    found = []
    for case, direction, stiff in [("pulled", 1, 0), ("bent", 3, 1), ("sideways", 2, 2)]:
        load = 0.01 if is_pipe else 1.0
        moved, _, _ = solve(folder, name, case, supports, "*CLOAD\n" + "".join(f"{node}, {direction}, {load * weights[round(nodes[node][1], 6)] / 12}\n" for node in tip))
        own, steps = [area, across, along][stiff], 20000
        should = 0.0
        for k in range(steps):
            x = -5 + (at + 5) * (k + 0.5) / steps
            # In front of the solid, the way to the thin part is stiff.
            part = 1 / own if x < 0 else 0.0 if x < start else 1 / other[stiff]
            should += part * (1 if stiff == 0 else (5 + start - x) * (at - x)) * (at + 5) / steps
        has = sum(moved[node][direction - 1] for node in row) / len(row)
        found.append(has / (should * load / YOUNG))
    assert all(abs(one - 1) < 0.02 for one in found), f"{name}: moves by {found} of theory"
    return 0, f"{name}: moves by {found[0]:.4f} pulled, {found[1]:.4f} bent, {found[2]:.4f} bent sideways, of theory"


def node_above(folder, name):
    """A block with a stiff link to a node above it, which has a mass of 12.5 and a spring of 1000 upwards"""
    nodes, _ = read(folder, name)
    supports = [(node, k, 0.0) for node, place in nodes.items() if place[2] == 0.0 for k in (1, 2, 3)]
    top = max(nodes, key=lambda node: nodes[node][2])
    moved, _, force = solve(folder, name, "weight", supports, "*DLOAD\nE_MASS_0, GRAV, 10.0, 0.0, 0.0, -1.0\n")
    spring = -1000 * moved[top][2]
    assert abs(force[2] + spring - 125) < 1e-3, f"{name}: the block holds {force}, the spring {spring}"
    return 0, f"{name}: block and spring hold {force[2] + spring:.4f} of 125"


def made(folder, name):
    """A post or plate on a block or on a floor that is held around, linked by the engine, against the same as solids that share nodes: how a section two thirds of the way up moves"""
    if name.endswith("_whole"):
        return 0, f"{name}: solved with its linked one"
    found, top, at = {}, 1.5, 1.0
    is_held = (lambda place: max(abs(place[0]), abs(place[1])) == 1) if "floor" in name else (lambda place: place[2] == -1)
    for kind in ("linked", "whole"):
        own = name.replace("linked", kind)
        nodes, _ = read(folder, own)
        # A shell's nodes turn too.
        ways = range(1, 7) if "floor" in own and kind == "linked" else range(1, 4)
        supports = [(node, k, 0.0) for node, place in nodes.items() if is_held(place) for k in ways]
        tip = [node for node, place in nodes.items() if abs(place[2] - top) < 1e-9]
        near = [node for node, place in nodes.items() if abs(place[2] - at) < 0.15]
        for direction in (1, 2, 3) if "plate" not in name else (1,):
            load = "*CLOAD\n" + "".join(f"{node}, {direction}, {1 / len(tip):.8g}\n" for node in tip)
            moved, _, force = solve(folder, own, f"load_{direction}", supports, load)
            assert abs(force[direction - 1] + 1) < 1e-4, f"{own}: the block holds {force}"
            # A line through all nodes near that height
            heights, values = [nodes[node][2] - at for node in near], [moved[node][direction - 1] for node in near]
            sums = len(near), sum(heights), sum(z * z for z in heights), sum(values), sum(z * u for z, u in zip(heights, values))
            found[kind, direction] = (sums[3] * sums[2] - sums[1] * sums[4]) / (sums[0] * sums[2] - sums[1] ** 2)
    parts = [found["linked", direction] / of for (kind, direction), of in found.items() if kind == "whole"]
    assert all(abs(part - 1) < 0.05 for part in parts), f"{name}: moves by {parts} of what the solids do"
    return 0, f"{name}: moves by {', '.join(f'{part:.4f}' for part in parts)} of what the solids do"


def main():
    folder = sys.argv[1]
    names = sorted(name[:-4] for name in os.listdir(folder) if name.endswith(".inp") and not name.endswith("_job.inp"))
    kinds = [("patch_", patch), ("bar_", bar), ("stack_", stacked), ("pipe_beam", joined), ("pipe_", pressed), ("beam_", joined), ("shell_", joined), ("node_", node_above), ("made_", made)]
    work = [(next(run for start, run in kinds if name.startswith(start)), name) for name in names]
    failed, off = 0, {}
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for name, job in [(name, pool.submit(run, folder, name)) for run, name in work]:
            try:
                off[name], text = job.result()
                print("  " + text)
            except Exception as trouble:
                failed += 1
                print(f"FAILED: {type(trouble).__name__}: {trouble}")
    # With elements of half the size it has to be a good deal nearer.
    for name in [name for name, by in off.items() if by > 0 and name.endswith("_1")]:
        less = off.get(name[:-1] + "2", math.inf)
        if less > 0.7 * off[name] and less > 5e-4:
            failed += 1
            print(f"FAILED: {name} is {off[name]:.2%} off, and with smaller elements {less:.2%}")
    if failed:
        sys.exit(f"{failed} of {len(work)} failed")
    print(f"joined: {len(work)} meshes agree")


main()
