#!/usr/bin/env python3
"""Solves published tests for shells and beams with CalculiX, and compares.

usage: solve_thin.py DIRECTORY, which has files that `build/write_benchmark` wrote. CalculiX is only used here, and no part of the engine.
The tests and their results are from R. H. MacNeal and R. L. Harder, A proposed standard set of problems to test finite element accuracy,
Finite Elements in Analysis and Design 1 (1985), pages 3 to 20. docs/algorithms/writers.md has what came out.
"""

import math
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor


def read(folder, name):
    """The nodes, and what each set of nodes and elements has"""
    nodes, sets, part, goes_on = {}, {}, None, False
    for line in open(f"{folder}/{name}.inp"):
        line = line.strip()
        if line.startswith("**"):
            continue
        if line.startswith("*"):
            words = [word.strip() for word in line.split(",")]
            part = (words[0], next((word.split("=")[1] for word in words if word.startswith(("ELSET=", "NSET="))), None))
            continue
        items = [item for item in line.split(",") if item]
        if part[0] == "*NODE":
            nodes[int(items[0])] = tuple(float(item) for item in items[1:])
        elif part[0] == "*NSET":
            sets.setdefault(part[1], []).extend(int(item) for item in items)
        elif part[0] == "*ELEMENT":
            numbers = [int(item) for item in items]
            if goes_on:
                sets[part[1]][-1] += numbers
            else:
                sets.setdefault(part[1], []).append(numbers)
            goes_on = line.endswith(",")
    return nodes, sets


def solve(folder, name, case, young, poisson, supports, loads, output, density=None):
    """Displacements by node and stresses by integration point"""
    text = f"*MATERIAL, NAME=MATERIAL\n*ELASTIC\n{young}, {poisson}\n" + (f"*DENSITY\n{density}\n" if density else "")
    text += f"*INCLUDE, INPUT={name}.inp\n*NSET, NSET=EVERY, GENERATE\n1, {len(read(folder, name)[0])}\n*BOUNDARY\n"
    text += "".join(f"{node}, {first}, {last}, {value:.10e}\n" for node, first, last, value in supports)
    text += f"*STEP\n*STATIC\n{loads}*NODE PRINT, NSET=EVERY\nU\n{output}*END STEP\n"
    job = f"{name}_{case}_job"
    with open(f"{folder}/{job}.inp", "w") as file:
        file.write(text)
    run = subprocess.run(["ccx", job], cwd=folder, capture_output=True, text=True, timeout=600, env={**os.environ, "OMP_NUM_THREADS": "1"})
    assert run.returncode == 0 and "*ERROR" not in run.stdout, f"{job}: CalculiX says\n{run.stdout[-1500:]}"
    moved, stress, rows = {}, [], None
    for line in open(f"{folder}/{job}.dat"):
        words = line.split()
        if not words:
            continue
        if words[0] == "displacements":
            rows = "u"
        elif words[0] == "stresses":
            rows = "s"
        elif rows == "u":
            moved[int(words[0])] = [float(word) for word in words[1:4]]
        elif rows == "s":
            stress.append([float(word) for word in words[2:8]])
    return moved, stress


STRESS = "*EL PRINT, ELSET=E_BODY_0\nS\n"


def stretched(folder, shape, allowed):
    """The membrane patch test: displacements on the border that are linear give the same stress everywhere."""
    name = f"patch_{shape}"
    nodes, sets = read(folder, name)
    border = sorted({node for edge in range(4) for node in sets[f"N_EDGE_{edge}"]})
    supports = []
    for node in border:
        x, y, _ = nodes[node]
        supports += [(node, 1, 1, 1e-3 * (x + y / 2)), (node, 2, 2, 1e-3 * (y + x / 2)), (node, 3, 3, 0.0)]
    # The plate is free to turn about its own normal in no other way.
    moved, stress = solve(folder, name, "stretched", 1e6, 0.25, supports, "", STRESS)
    worst = max(abs(row[k] - should) for row in stress for k, should in enumerate([4000 / 3, 4000 / 3, 0.0, 400.0, 0.0, 0.0])) / (4000 / 3)
    assert stress and worst < allowed, f"{name}: a stress is {worst:.2%} off, and {allowed:.2%} is allowed"
    return f"{name} stretched: stress within {worst:.1e}"


def bent(folder, shape, allowed):
    """The bending patch test: a constant curvature, by its displacements and rotations at the border"""
    name = f"patch_{shape}"
    nodes, sets = read(folder, name)
    border = sorted({node for edge in range(4) for node in sets[f"N_EDGE_{edge}"]})
    supports = []
    for node in border:
        x, y, _ = nodes[node]
        supports += [(node, 1, 2, 0.0), (node, 3, 3, 1e-3 * (x * x + x * y + y * y) / 2)]
        supports += [(node, 4, 4, 1e-3 * (y + x / 2)), (node, 5, 5, 1e-3 * (-x - y / 2))]
    moved, _ = solve(folder, name, "bent", 1e6, 0.25, supports, "", "")
    inner = [node for node in nodes if node not in border]
    worst = max(abs(moved[node][2] - 1e-3 * (x * x + x * y + y * y) / 2) for node in inner for x, y, _ in [nodes[node]]) / 1e-5
    assert worst < allowed, f"{name}: a deflection is {worst:.2%} off, and {allowed:.2%} is allowed"
    return f"{name} bent: deflection within {worst:.1%} at the {len(inner)} inner nodes"


def flat(folder, shape, allowed):
    """2D elements: a pull at the named edge of a plate and of a slice of a long bar, and pressure inside a ring that can't grow longer, against
    Hooke's law and Lame's solution (section 4.1.9 of A. F. Bower, Applied Mechanics of Solids)"""
    worst = 0.0
    for kind, across in [("plate", 0.0), ("slice", 0.3)]:
        name = f"{kind}_{shape}"
        nodes, sets = read(folder, name)
        supports = [(node, 1, 1, 0.0) for node in sets["N_EDGE_3"]] + [(node, 2, 2, 0.0) for node in sets["N_EDGE_0"]]
        _, stress = solve(folder, name, "pulled", 1e6, 0.3, supports, "*DSLOAD\nS_EDGE_1, P, -10.\n", STRESS)
        assert stress
        worst = max([worst] + [abs(value - should) / 10 for row in stress for value, should in zip(row, [10, 0, 10 * across, 0, 0, 0])])
    assert worst < 1e-5, f"2D elements {shape}: a stress is {worst:.1e} off"
    name = f"ring_{shape}"
    nodes, sets = read(folder, name)
    supports = [(node, 2, 2, 0.0) for edge in [0, 2] for node in sets[f"N_EDGE_{edge}"]]
    moved, _ = solve(folder, name, "pressed", 1e6, 0.3, supports, "*DSLOAD\nS_EDGE_3, P, 10.\n", "")
    # Displacement in plane strain at r = 1 and 2, for p = 10 between the radii 1 and 2
    part = max(abs(moved[node][0] / (1.3 / 1e6 * 10 / 3 * ((1 - 0.6) * r + 4 / r)) - 1) for node in sets["N_FACE_0"] for r in [nodes[node][0]])
    assert part < allowed, f"ring of {shape}: a displacement is {part:.2%} off"
    return f"2D elements {shape}: stress within {worst:.1e} if pulled, and a ring under pressure within {part:.2%}"


def eccentric(folder, shape, allowed):
    """A strip whose right half has its nodes on its upper side, so its middle lies t / 2 lower. A pull along that middle bends the left half
    upwards, by F (t / 2) x^2 / (2 E I), and the right half goes on straight. And pressure on the front pushes the strip down."""
    name = f"strip_{shape}"
    nodes, sets = read(folder, name)
    young, force, half, thick = 1e7, 10.0, 5.0, 0.1
    fixed = [(node, 1, 6, 0.0) for node in sets["N_EDGE_3"]]
    end = sorted(sets["N_EDGE_5"], key=lambda node: nodes[node][1])
    # What each node gets of an even pull: by its share of the edge, or by Simpson's rule
    weights = [1, 2, 1] if len(end) == 3 else [1, 4, 2, 4, 1]
    loads = "*CLOAD\n" + "".join(f"{node}, 1, {force * weight / sum(weights):.10f}\n" for node, weight in zip(end, weights))
    moved, _ = solve(folder, name, "pulled", young, 0.0, fixed, loads, "")
    should = force * (thick / 2) * (half**2 / 2 + half * half) / (young * thick**3 / 12)
    tip = sum(moved[node][2] for node in end) / len(end)
    assert abs(tip / should - 1) < allowed, f"{name} pulled: the end moves by {tip}, and should by {should}"
    down, _ = solve(folder, name, "pressed", young, 0.0, fixed, "*DSLOAD\nS_FACE_0, P, 0.001\nS_BACK_1, P, 0.001\n", "")
    # The left half is pressed down over its length, and the right half up.
    bending = young * thick**3 / 12
    sag = 0.001 * ((2 * half) ** 4 / 8 - 2 * (half**4 / 8 + half**3 / 6 * half)) / bending
    tip_down = sum(down[node][2] for node in end) / len(end)
    assert abs(tip_down / sag - 1) < allowed, f"{name} pressed: the end moves by {tip_down}, and should by {sag}"
    return f"{name}: the end moves by {tip / should:.3f} of theory if pulled, and by {tip_down / sag:.3f} if pressed from both sides"


def roof(folder, shape, n):
    """The Scordelis-Lo roof under its own weight. The middle of the free edge should come down by 0.3024."""
    name = f"roof_{shape}_{n}"
    nodes, sets = read(folder, name)
    supports = [(node, k, k, 0.0) for edge in [0, 2] for node in sets[f"N_EDGE_{edge}"] for k in [1, 3]]
    supports.append((min(sets["N_EDGE_0"]), 2, 2, 0.0))
    moved, _ = solve(folder, name, "weight", 4.32e8, 0.0, supports, "*DLOAD\nE_BODY_0, GRAV, 360., 0., 0., -1.\n", "", density=1.0)
    middle = min(sets["N_EDGE_1"], key=lambda node: abs(nodes[node][1] - 25.0))
    return -moved[middle][2] / 0.3024


def ball(folder, shape, n):
    """A half sphere with a hole, pulled and pushed at its rim. Under each load it should move by 0.094."""
    name = f"ball_{shape}_{n}"
    nodes, sets = read(folder, name)
    at = [min(sets["N_EDGE_0"], key=lambda node: math.dist(nodes[node], place)) for place in [(10, 0, 0), (0, 10, 0), (-10, 0, 0), (0, -10, 0)]]
    # Only against moving as a whole, where symmetry holds it still anyway
    supports = [(at[0], 2, 3, 0.0), (at[2], 2, 2, 0.0), (at[1], 1, 1, 0.0)]
    loads = f"*CLOAD\n{at[0]}, 1, 2.\n{at[1]}, 2, -2.\n{at[2]}, 1, -2.\n{at[3]}, 2, 2.\n"
    moved, _ = solve(folder, name, "pulled", 6.825e7, 0.3, supports, loads, "")
    return (moved[at[0]][0] - moved[at[2]][0] - moved[at[1]][1] + moved[at[3]][1]) / 4 / 0.0940


def cantilever(folder, name, loads, young, poisson):
    """How far the end furthest from the first node moves in the direction of each load of 1"""
    nodes, _ = read(folder, name)
    end = max(nodes, key=lambda node: math.dist(nodes[node], nodes[1]))
    out = []
    for axis in loads:
        moved, _ = solve(folder, name, f"axis{axis}", young, poisson, [(1, 1, 6, 0.0)], f"*CLOAD\n{end}, {axis}, 1.\n", "")
        out.append(abs(moved[end][axis - 1]))
    return out


def straight(folder, kind, line, allowed):
    """A bar of 6 against P L^3 / 3 E I + P L / (k G A). Turned the wrong way, it would be off by a factor of up to 4."""
    pi, e, length = math.pi, 1e7, 6.0

    def block(b, h):
        return b * h**3 / 12

    area, along_y, along_z = {
        "along": (0.02, block(0.1, 0.2), block(0.2, 0.1)),
        "across": (0.02, block(0.1, 0.2), block(0.2, 0.1)),
        "box": (0.02 - 0.18 * 0.08, block(0.1, 0.2) - block(0.08, 0.18), block(0.2, 0.1) - block(0.18, 0.08)),
        "pipe": (pi * (0.01 - 0.0081), pi / 4 * (1e-4 - 0.09**4), pi / 4 * (1e-4 - 0.09**4)),
        "circle": (pi * 0.01, pi / 4 * 1e-4, pi / 4 * 1e-4),
    }[kind]
    moved = cantilever(folder, f"straight_{kind}_{line}", [2, 3], e, 0.3)
    parts = [m / (length**3 / (3 * e * i) + length / (0.85 * e / 2.6 * area)) for m, i in zip(moved, [along_y, along_z])]
    assert all(abs(part - 1) < allowed for part in parts), f"straight {kind} of {line}: {parts} of theory"
    return f"straight {kind} of {line}: {parts[0]:.4f} and {parts[1]:.4f} of theory"


def stepped(folder, line, allowed):
    """A bar whose right half is 0.05 further along its axis 2 than its nodes, so a pull bends the left half that way. Axis 1 is y and the bar runs
    along x, so axis 2 is z."""
    name, young, force, half = f"step_{line}", 1e7, 10.0, 5.0
    nodes, _ = read(folder, name)
    end = max(nodes, key=lambda node: nodes[node])
    moved, _ = solve(folder, name, "pulled", young, 0.0, [(1, 1, 6, 0.0)], f"*CLOAD\n{end}, 1, {force}\n", "")
    # The pull is above the middle of the left half, which turns its end down.
    should = -force * 0.05 * (half**2 / 2 + half * half) / (young * 0.3 * 0.1**3 / 12)
    part = moved[end][2] / should
    assert abs(part - 1) < allowed, f"{name}: the end moves by {part:.3f} of theory"
    return f"{name} pulled: the end moves by {part:.3f} of theory"


def published(folder, name, loads, material, should, allowed):
    """The curved and the twisted beam of the paper, with a load of 1 in each direction"""
    moved = cantilever(folder, name, loads, *material)
    parts = [m / s for m, s in zip(moved, should)]
    assert all(abs(part - 1) < allowed for part in parts), f"{name}: {parts} of the paper's results"
    return f"{name}: {parts[0]:.4f} and {parts[1]:.4f} of the paper's results"


def frame(folder, allowed):
    """A portal frame with an arch and a brace, all of pipes, against our own stiffness method with straight beams, which are short enough for
    the arch. A. Kassimali, Matrix Analysis of Structures, has the stiffness of a beam in space."""
    import numpy

    nodes, sets = read(folder, "portal")
    e, nu = 2.1e11, 0.3
    outer, inner = 0.05, 0.045
    area, bending = math.pi * (outer**2 - inner**2), math.pi / 4 * (outer**4 - inner**4)
    places, bars = [], []

    def place(at):
        for number, other in enumerate(places):
            if math.dist(at, other) < 1e-9:
                return number
        places.append(at)
        return len(places) - 1

    lines = {
        0: (12, lambda t: (0, 0, t)), 1: (12, lambda t: (2, 0, 1 - t)), 2: (20, lambda t: (2 * t, 0, 1)), 4: (12, lambda t: (2 * t, 0, t)),
        3: (200, lambda t: (1 - math.cos(math.pi * t), 0, 1 + (math.sin(math.pi * t) if 0 < t < 1 else 0))),
    }
    for count, line in lines.values():
        points = [place(line(k / count)) for k in range(count + 1)]
        bars += zip(points, points[1:])
    stiff = numpy.zeros((6 * len(places), 6 * len(places)))
    for a, b in bars:
        p, q = numpy.array(places[a], float), numpy.array(places[b], float)
        long = numpy.linalg.norm(q - p)
        x = (q - p) / long
        y = numpy.array([0.0, 1.0, 0.0])
        turn = numpy.kron(numpy.eye(4), numpy.array([x, y, numpy.cross(x, y)]))
        own = numpy.zeros((12, 12))
        for i, j, value in [(0, 6, e * area / long), (3, 9, e / (2 + 2 * nu) * 2 * bending / long)]:
            own[numpy.ix_([i, j], [i, j])] = value * numpy.array([[1, -1], [-1, 1]])
        for places_of, sign in [([1, 5, 7, 11], 1), ([2, 4, 8, 10], -1)]:
            s = sign * long
            own[numpy.ix_(places_of, places_of)] = e * bending / long**3 * numpy.array([
                [12, 6 * s, -12, 6 * s], [6 * s, 4 * long**2, -6 * s, 2 * long**2], [-12, -6 * s, 12, -6 * s], [6 * s, 2 * long**2, -6 * s, 4 * long**2]])
        at = [6 * a + k for k in range(6)] + [6 * b + k for k in range(6)]
        stiff[numpy.ix_(at, at)] += turn.T @ own @ turn
    feet = [(0, 0, 0), (2, 0, 0)]
    loaded, force = (0, 0, 1), (1000.0, 500.0, 0.0)
    load = numpy.zeros(6 * len(places))
    for k in range(3):
        load[6 * place(loaded) + k] = force[k]
    free = [6 * number + k for number, at in enumerate(places) if at not in feet for k in range(6)]
    should = numpy.zeros(len(load))
    should[free] = numpy.linalg.solve(stiff[numpy.ix_(free, free)], load[free])

    near = lambda at: min(nodes, key=lambda node: math.dist(nodes[node], at))
    supports = [(near(at), 1, 6, 0.0) for at in feet]
    loads = "*CLOAD\n" + "".join(f"{near(loaded)}, {k + 1}, {force[k]}\n" for k in range(3))
    moved, _ = solve(folder, "portal", "pushed", e, nu, supports, loads, "")
    largest = max(abs(should[k]) for k in range(len(should)) if k % 6 < 3)
    worst = 0.0
    for at in [(0, 0, 1), (2, 0, 1), (1, 0, 2), (1, 0, 1)]:
        here = place(at)
        worst = max(worst, max(abs(moved[near(at)][k] - should[6 * here + k]) for k in range(3)) / largest)
    assert worst < allowed, f"portal: a displacement is {worst:.2%} of the largest one off"
    return f"portal of pipes with an arch: displacements within {worst:.2%} of the largest one of our own stiffness method"


def curved(folder, what, shape, allowed):
    """How a benchmark comes closer to the published result with smaller elements"""
    parts = [what(folder, shape, n) for n in [8, 16, 32]]
    assert abs(parts[2] - 1) < allowed and abs(parts[2] - 1) <= abs(parts[1] - 1) + 0.005, f"{what.__name__} {shape}: {parts} of the published result"
    return f"{what.__name__} of {shape}: {', '.join(f'{part:.3f}' for part in parts)} of the published result with 8, 16 and 32 elements"


def main():
    folder = sys.argv[1]
    failed = 0
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for run in [pool.submit(case, folder, *rest) for case, *rest in CASES]:
            try:
                print(run.result(), flush=True)
            except AssertionError as error:
                failed += 1
                print("FAILED:", error, flush=True)
    sys.exit(1 if failed else 0)


# CalculiX makes solids of shells. Its S3 is a wedge with linear edges, which is far too stiff in bending, and its S4 a brick that passes no patch
# test unless it is a parallelogram. So the first is only stretched here, and the second only used in regular meshes.
CASES = [(stretched, shape, 1e-5) for shape in ["s3", "s6", "s8"]]
CASES += [(flat, shape, allowed) for shape, allowed in [("s3", 0.01), ("s4", 0.01), ("s6", 1e-3), ("s8", 1e-3)]]
CASES += [(eccentric, shape, 0.01) for shape in ["s4", "s6", "s8"]]
CASES += [(curved, roof, "s4", 0.01), (curved, roof, "s6", 0.01), (curved, roof, "s8", 0.01), (curved, ball, "s8", 0.01)]
CASES += [(straight, kind, "b31", 0.02) for kind in ["along", "across"]]
CASES += [(straight, kind, "b32", 0.04) for kind in ["along", "across", "circle", "box", "pipe"]]
for line in ["b31", "b32"]:
    CASES += [(published, f"curved_{line}", [1, 3], (1e7, 0.25), (0.08734, 0.5022), 0.06)]
    CASES += [(published, f"twisted_{line}", [3, 2], (29e6, 0.22), (0.005424, 0.001754), 0.02)]
CASES += [(stepped, line, 0.03) for line in ["b31", "b32"]]
CASES += [(frame, 0.02)]

if __name__ == "__main__":
    main()
