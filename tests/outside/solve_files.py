#!/usr/bin/env python3
"""Solves vessels and frames, which `meshr` made of STEP files, with CalculiX, and compares them with calculations by hand.

usage: solve_files.py [--only TEXT] [--held-out] [--keep FOLDER]. The files are those of `vessel_parts.py` and `thin_parts.py`. This goes the whole
way of a user: from a solid in a STEP file through mid-surfaces or centrelines to stresses.

A vessel gets pressure on the inner side of all its walls, which are second-order quadrilaterals, and at the end of each open nozzle the pull of
the lid that would close it. Away from nozzles, heads and supports its membrane stresses follow from equilibrium alone, as in D. Roylance,
Pressure Vessels, MIT 2001: what pressure pushes apart is what the wall holds together. With the inner radius r and the wall t, the pressure p
gives the forces per width p r around a cylinder, and p r^2 / (2 r + t) along it and in a sphere. What is known of the force along a cylinder with
nozzles is only its mean around the whole ring. An ellipse is as in D. Wright, Design and Analysis notes, University of Western Australia 2005,
"Thin shells of revolution - Heads". Forces are compared and not stresses, because a head between two ellipses has a wall that varies, and its
shells have the mean of it.

Two vessels are solved as solids too, cut and filled with second-order hexahedra. The same forces hold there, as the mean stress through the wall times its
thickness.

A frame gets a push at its joints. Its displacements are compared with our own stiffness method, with one straight beam for each part of a
member between two joints (A. Kassimali, Matrix Analysis of Structures). It knows only what went into the file and nothing of the mesh.
CalculiX has no I section among its beams. But its user element U1 takes any area and second moments, so it takes the place of B31, with the
values of the sections that `meshr` wrote. Its stiffness in torsion is the sum of both second moments, which is right for pipes only, so the
calculation by hand has that too. solve_thin.py tests CalculiX's own beams.
"""

import argparse
import collections
import concurrent.futures
import itertools
import json
import math
import os
import pathlib
import subprocess
import sys
import tempfile

import numpy

from solve import held
from solve_thin import read

HERE = pathlib.Path(__file__).resolve().parents[2]
DATA = pathlib.Path(os.environ.get("MESHR_DATA", "/opt/meshr-data"))
STEEL = (210000.0, 0.3)


def meshed(folder, source, steps, solver="calculix"):
    """The nodes of a job's mesh, and the elements of each of its regions and faces"""
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "job").write_text("\n".join(["meshr-job 1", f'geometry "{source}"', "unit mm", *steps, f"output part.inp {solver}", "output part.vtk", ""]))
    done = subprocess.run([HERE / "build" / "meshr", "mesh", "job"], cwd=folder, capture_output=True, text=True, timeout=120)
    (folder / "log").write_text(done.stdout)
    assert done.returncode == 0, f"meshr says\n{done.stdout[-600:]}"
    nodes, sets = read(folder, "part")
    faces = {}
    for line in (folder / "part.inp").read_text().splitlines():
        if line.startswith("*"):
            name = line.split("ELSET=")[-1] if line.startswith("*ELSET, ELSET=E_FACE_") else None
        elif name:
            faces.setdefault(name, []).extend(sets[line])
    return nodes, {**sets, **faces}


def solved(folder, nodes, fixed, loads, elements=(), materials="", more=""):
    """Each node's displacements, and for each of the elements the six stresses and the place of all its integration points. `materials` adds to steel's lines, and `more` to the
    model."""
    sets = lambda name, kind, numbers: f"*{kind}, {kind}={name}\n" + "".join(f"{number}\n" for number in numbers)
    text = f"*MATERIAL, NAME=MATERIAL\n*ELASTIC\n{STEEL[0]}, {STEEL[1]}\n{materials}*INCLUDE, INPUT=part.inp\n" + more + sets("EVERY", "NSET", nodes)
    text += (sets("ASKED", "ELSET", elements) if elements else "") + "*BOUNDARY\n" + "".join(f"{node}, {first}, {last}\n" for node, first, last in fixed)
    text += f"*STEP\n*STATIC\n{loads}*NODE PRINT, NSET=EVERY\nU\n" + ("*EL PRINT, ELSET=ASKED, GLOBAL=YES\nS, COORD\n" if elements else "") + "*END STEP\n"
    (folder / "solve.inp").write_text(text)
    run = subprocess.run(["ccx", "solve"], cwd=folder, capture_output=True, text=True, timeout=600, env={**os.environ, "OMP_NUM_THREADS": "1"})
    assert run.returncode == 0 and "*ERROR" not in run.stdout, f"CalculiX says\n{run.stdout[-1500:]}"
    moved, stress, places, rows = {}, collections.defaultdict(list), collections.defaultdict(list), None
    for line in open(folder / "solve.dat"):
        words = line.split()
        if words and words[0] in ("displacements", "stresses", "global"):
            rows = words[0]
        elif words[:4] == list("STEP") or not rows:
            continue
        elif words and rows == "displacements":
            moved[int(words[0])] = numpy.array([float(word) for word in words[1:4]])
        elif words and rows == "stresses":
            stress[int(words[0])].append([float(word) for word in words[2:8]])
        elif words:
            places[int(words[0])].append([float(word) for word in words[2:5]])
    assert all(len(places[number]) == len(points) for number, points in stress.items()), "each integration point has a stress and a place"
    return moved, {number: list(zip(points, places[number])) for number, points in stress.items()}


# Vessels


def ring_of(element):
    """The corners of a second-order shell, and the middle of each of its sides"""
    count = (len(element) - 1) // 2
    return element[1 : 1 + count], element[1 + count :]


def middle_of(nodes, element):
    """The point in the middle of a second-order shell, by its shape functions"""
    corners, sides = ring_of(element)
    a, b = (-1 / 4, 1 / 2) if len(corners) == 4 else (-1 / 9, 4 / 9)
    return a * sum(nodes[n] for n in corners) + b * sum(nodes[n] for n in sides)


def on_walls(nodes, faces, walls, inside, beyond=0.05):
    """The sides of shells that have the inside next to them, which is this many thicknesses beyond the wall. `walls` has the wall and the offset of each element."""
    wet = []
    for name, elements in faces.items():
        sides = set()
        for element in elements:
            corners, _ = ring_of(element)
            at = [nodes[n] for n in corners]
            normal = numpy.cross(at[1] - at[0], at[2] - at[0])
            normal /= numpy.linalg.norm(normal)
            # A little beyond both sides of the wall
            middle, (thick, offset) = middle_of(nodes, element), walls[element[0]]
            sides.add(tuple(inside(middle + sign * (0.5 + beyond - sign * offset) * thick * normal) for sign in (1, -1)))
        assert len(sides) == 1 and sides != {(True, True)}, f"{name}: which side is inside? {sides}"
        wet += [side + name[7:] for is_wet, side in zip(sides.pop(), ("S_FACE_", "S_BACK_")) if is_wet]
    assert wet, "no wall is wet"
    return wet


def pressed(folder, nodes, sets, walls, inside, fixed, bores, asked):
    """Puts a pressure of 1 on the inner side of all walls, and the pull of its lid on each open end."""
    faces = {name: found for name, found in sets.items() if name.startswith("E_FACE_")}
    loads = "*DSLOAD\n" + "".join(f"{side}, P, 1.\n" for side in on_walls(nodes, faces, walls, inside))
    # Sides of one element only are open ends. Those at a bore's end get what presses on its lid, as Simpson's rule has it for each side.
    seen = collections.defaultdict(list)
    for element in itertools.chain(*faces.values()):
        corners, sides = ring_of(element)
        for a, b, m in zip(corners, corners[1:] + corners[:1], sides):
            seen[min(a, b), max(a, b)].append((a, b, m))
    free = [found[0] for found in seen.values() if len(found) == 1]
    loads += "*CLOAD\n"
    for end, way, bore in bores:
        end, way = numpy.array(end, float), numpy.array(way, float) / numpy.linalg.norm(way)
        ring = [side for side in free if all(math.dist(nodes[n], end) < 1.5 * bore for n in side)]
        lengths = [math.dist(nodes[a], nodes[b]) for a, b, _ in ring]
        assert ring and abs(sum(lengths) / (2 * math.pi * bore) - 1) < 0.2, f"the end of the nozzle at {end} has {len(ring)} sides"
        for (a, b, m), length in zip(ring, lengths):
            for node, part in ((a, 1 / 6), (b, 1 / 6), (m, 2 / 3)):
                force = math.pi * bore**2 * part * length / sum(lengths) * way
                loads += "".join(f"{node}, {k + 1}, {force[k]:.10e}\n" for k in range(3))
    _, stress = solved(folder, nodes, fixed, loads, asked)
    return stress


def along(stress, way):
    xx, yy, zz, xy, xz, yz = stress
    x, y, z = numpy.array(way) / numpy.linalg.norm(way)
    return xx * x * x + yy * y * y + zz * z * z + 2 * (xy * x * y + xz * x * z + yz * y * z)


# On the axis itself, where an element's middle can be, each direction across it is one around it.
AROUND, UP = lambda x, y, z: (-y, x, 0.0) if x or y else (0.0, 1.0, 0.0), lambda x, y, z: (0.0, 0.0, 1.0)


def walls_of(sets, folder):
    """The wall of each element and its offset, from the sections of the Abaqus file"""
    walls, lines = {}, (folder / "part.inp").read_text().splitlines()
    for line, following in zip(lines, lines[1:]):
        if line.startswith("*SHELL SECTION"):
            name = line.split("ELSET=")[1].split(",")[0]
            offset = float(line.split("OFFSET=")[1].split(",")[0]) if "OFFSET=" in line else 0.0
            walls.update({element[0]: (float(following.split(",")[0]), offset) for element in sets[name]})
    return walls


def vessel(folder, source, size, inside, base, bores, zones):
    """Compares the forces per width in some zones: a name, which places are in it, and for one or two directions the way there, the force there
    for a pressure of 1, and whether each element has to have it or only the mean of all by their area. The vessel stands on the nodes at the
    height `base`, or floats if there is none."""
    nodes, sets = meshed(folder, source, ["merge-faces 0.001", "idealise shells", f"size {size}", "elements quad8"])
    nodes = {number: numpy.array(at) for number, at in nodes.items()}
    elements = {element[0]: element for name, found in sets.items() if name.startswith("E_FACE_") for element in found}
    middles = {number: middle_of(nodes, element) for number, element in elements.items()}
    chosen = [[number for number, at in middles.items() if is_there(*at)] for _, is_there, *_ in zones]
    fixed = [(number, 1, 6) for number, at in nodes.items() if base is not None and abs(at[2] - base) < 1e-3]
    assert fixed or base is None, f"no node at the height {base}"
    fixed = fixed or held({number: tuple(at) for number, at in nodes.items()}, nodes)
    walls = walls_of(sets, folder)
    stress = pressed(folder, nodes, sets, walls, inside, fixed, bores, sorted(set(itertools.chain(*chosen))))
    area = {number: area_of(nodes, elements[number]) for number in itertools.chain(*chosen)}
    return compared(f"{len(elements)} shells", zones, chosen, middles, stress, {number: wall[0] for number, wall in walls.items()}, area)


def compared(what, zones, chosen, middles, stress, walls, areas):
    """What to say of the forces per width in all zones, or an error if one is too far off. For each element there is its middle, the stresses at its integration points, its wall
    and its area. Each point has a direction of its own: an element that spans 20 degrees of a cylinder would lose 1% of the stress around if its mean were seen along
    the direction in the middle."""
    said, wrong = [what], []
    for (name, _, *wanted), asked in zip(zones, chosen):
        assert len(asked) > 5, f"{name}: only {len(asked)} elements"
        area = [areas[number] for number in asked]
        for what, way, should, is_even in wanted:
            means = {number: numpy.mean([along(own, way(*place)) for own, place in stress[number]]) for number in asked}
            parts = [float(means[number]) * walls[number] / should(*middles[number]) - 1 for number in asked]
            mean, worst = sum(map(float.__mul__, parts, area)) / sum(area), max(parts, key=abs)
            said.append(f"{name}, {what}: {mean:+.2%} on average" + (f" and {worst:+.2%} at worst" if is_even else "") + f" in {len(asked)} elements")
            # A value that is no number is wrong too, and `max` can pass over it.
            is_right = all(map(math.isfinite, parts)) and abs(mean) <= MEAN and (not is_even or abs(worst) <= WORST)
            wrong += [] if is_right else [said[-1]]
    assert not wrong, "; ".join(wrong)
    return said


def solid(folder, source, size, is_wet, zones):
    """The same for a solid of hexahedra with one through the wall, without supports. `is_wet` says of a place whether pressure acts there, and each
    zone has the thickness of its wall as well."""
    nodes, sets = meshed(folder, source, ["cut corners", f"size {size}", "elements hex20"])
    nodes = {number: numpy.array(at) for number, at in nodes.items()}
    elements = {element[0]: element for name, found in sets.items() if name.startswith("E_REGION_") for element in found}
    wet = [name[7:] for name, found in sets.items() if name.startswith("N_FACE_") and all(is_wet(*nodes[number]) for number in found)]
    assert wet, "no face is wet"
    middles = {number: (3 * sum(nodes[n] for n in element[9:]) - 2 * sum(nodes[n] for n in element[1:9])) / 20 for number, element in elements.items()}
    chosen = [[number for number, at in middles.items() if is_there(*at)] for _, is_there, *_ in zones]
    asked = sorted(set(itertools.chain(*chosen)))
    fixed = held({number: tuple(at) for number, at in nodes.items()}, nodes)
    _, stress = solved(folder, nodes, fixed, "*DSLOAD\n" + "".join(f"S_FACE_{number}, P, 1.\n" for number in wet), asked)
    walls = {number: wall for (_, _, wall, *_), found in zip(zones, chosen) for number in found}
    area = {number: volume_of([nodes[n] for n in elements[number][1:9]]) / walls[number] for number in asked}
    return compared(f"{len(elements)} hexahedra", [(name, there, *wanted) for name, there, _, *wanted in zones], chosen, middles, stress, walls, area)


def volume_of(at):
    """Of a hexahedron, by its corners alone"""
    six = lambda a, b, c, d: float(numpy.dot(numpy.cross(at[b] - at[a], at[c] - at[a]), at[d] - at[a]))
    return sum(six(0, b, c, 6) for b, c in ((1, 2), (2, 3), (3, 7), (7, 4), (4, 5), (5, 1))) / 6


def area_of(nodes, element):
    at = [nodes[n] for n in ring_of(element)[0]]
    return sum(float(numpy.linalg.norm(numpy.cross(at[k] - at[0], at[k + 1] - at[0]))) / 2 for k in range(1, len(at) - 1))


def head(a, b, wall, z0):
    """The force around and along the inside of a head, whose middle surface is about the ellipse of a and b. The pressure acts on its inside,
    which is a little smaller than the middle surface."""
    def radii(x, y, z):
        u = math.sqrt(1 - (1 - (b / a) ** 2) * (x * x + y * y) / a**2)
        return a * a / b * u**3, a * a / b * u

    def upwards(x, y, z):
        _, across = radii(x, y, z)
        return (1 - wall / (2 * across)) ** 2 * across / 2

    def around(x, y, z):
        up, across = radii(x, y, z)
        return ((1 - wall / (2 * up)) * (1 - wall / (2 * across)) - upwards(x, y, z) / up) * across
    # The direction along is square to the one around and to the normal of the ellipse.
    return [("around", AROUND, around, True), ("along", lambda x, y, z: numpy.cross((x / a**2, y / a**2, (z - z0) / b**2), AROUND(x, y, z)), upwards, True)]


def closed(folder):
    """Half spheres of 9 on a cylinder of 16, whose insides are flush"""
    r, long = 400.0, 900.0

    def inside(at):
        x, y, z = at
        return math.hypot(x, y, z - min(max(z, 0.0), long)) < r
    even = lambda value: lambda x, y, z: value
    zones = [("cylinder", lambda x, y, z: abs(z - long / 2) < 200, ("around", AROUND, even(r), True), ("along", UP, even(r * r / (2 * r + 16)), True)),
             ("lower head", lambda x, y, z: z < -250, *head(r + 4.5, r + 4.5, 9, 0.0)),
             ("upper head", lambda x, y, z: z > long + 250, *head(r + 4.5, r + 4.5, 9, long))]
    return vessel(folder, DATA / "vessels" / "v05_closed_vessel.step", 60, inside, None, [], zones)


def closed_solid(folder):
    """The same vessel, filled with hexahedra"""
    r, long = 400.0, 900.0
    is_wet = lambda x, y, z: abs(math.hypot(x, y, z - min(max(z, 0.0), long)) - r) < 1e-3
    even = lambda value: lambda x, y, z: value
    zones = [("cylinder", lambda x, y, z: abs(z - long / 2) < 200, 16, ("around", AROUND, even(r), True), ("along", UP, even(r * r / (2 * r + 16)), True)),
             ("lower head", lambda x, y, z: z < -250, 9, *head(r + 4.5, r + 4.5, 9, 0.0)),
             ("upper head", lambda x, y, z: z > long + 250, 9, *head(r + 4.5, r + 4.5, 9, long))]
    return solid(folder, DATA / "vessels" / "v05_closed_vessel.step", 60, is_wet, zones)


def tapered(folder):
    """A shell of 30 that gets as thin as 12, open at both ends, so nothing pulls along it"""
    r = 500.0
    zones = [("thin end", lambda x, y, z: 600 < z < 750, 12, ("around", AROUND, lambda x, y, z: r, True))]
    return solid(folder, DATA / "vessels" / "v22_shell_taper.step", 40, lambda x, y, z: abs(math.hypot(x, y) - r) < 1e-3, zones)


def standing(folder):
    """The vessel on a skirt of `thin_parts.py`, with four nozzles and 2:1 heads. The middle of the base ring, which is 20 high, is held."""
    r, low, high = 400.0, 450.0, 1950.0
    bores = [((0, 0, low + 500), (560 * math.cos(0.4), 560 * math.sin(0.4), 0), 100.0), ((0, 0, low + 1000), (0, 540, 0), 50.0),
             ((0, 0, low + 1200), (-380, -380, 0), 40.0), ((0, 0, high + 100), (0, 0, 260), 75.0)]

    def inside(at):
        x, y, z = at
        off = z - min(max(z, low), high)
        if math.hypot(x, y, 2 * off) < r:
            return True
        for start, way, bore in bores:
            from_start, way, long = at - numpy.array(start), numpy.array(way) / numpy.linalg.norm(way), numpy.linalg.norm(way)
            far = from_start @ way
            if 0 < far < long + bore and numpy.linalg.norm(from_start - far * way) < bore:
                return True
        return False
    ends = [(tuple(a + b for a, b in zip(start, way)), way, bore) for start, way, bore in bores]
    zones = [("cylinder away from nozzles", lambda x, y, z: low + 300 < z < high - 300 and -100 < math.degrees(math.atan2(y, x)) < -40,
              ("around", AROUND, lambda x, y, z: r, True)),
             ("ring between two nozzles", lambda x, y, z: low + 700 < z < low + 900, ("along", UP, lambda x, y, z: r * r / (2 * r + 10), False)),
             ("lower head", lambda x, y, z: low - 250 < z < low - 100 and math.hypot(x, y) < 200, *head(r + 5, r / 2 + 5, 10, low))]
    return vessel(folder, DATA / "thin" / "t01_column.step", 40, inside, 10.0, ends, zones)


# Frames


def section_of(profile, sizes):
    """The area, and the second moments of the width and of the height"""
    solid = lambda b, h: numpy.array([b * h, h * b**3 / 12, b * h**3 / 12])
    if profile == "pipe":
        outer, inner = sizes[0], sizes[0] - sizes[1]
        bending = math.pi / 4 * (outer**4 - inner**4)
        return numpy.array([math.pi * (outer**2 - inner**2), bending, bending])
    if profile == "box":
        b, h, t = sizes
        return solid(b, h) - solid(b - 2 * t, h - 2 * t)
    assert profile == "i", f"no way to solve a {profile}"
    high, low_flange, high_flange, low_thick, high_thick, web = sizes
    assert numpy.allclose([low_flange, low_thick], [high_flange, high_thick]), "no way to solve an I with two different flanges"
    return solid(low_flange, high) - solid(low_flange, high - 2 * low_thick) + solid(web, high - 2 * low_thick)


def by_hand(members, is_foot, loads):
    """The joints, and how each moves"""
    joints = []

    def joint(at):
        for number, other in enumerate(joints):
            if math.dist(at, other) < 1e-3:
                return number
        joints.append(numpy.array(at, float))
        return len(joints) - 1
    for member in members:
        for at in member["line"]:
            joint(at)
    bars = []
    for member in members:
        a, b = (numpy.array(at, float) for at in member["line"])
        long = numpy.linalg.norm(b - a)
        way = (b - a) / long
        on = []
        for number, at in enumerate(joints):
            far = (at - a) @ way
            if -1e-3 < far < long + 1e-3 and numpy.linalg.norm(at - a - far * way) < 1e-3:
                on.append((far, number))
        on.sort()
        bars += [(member, p, q) for (_, p), (_, q) in zip(on, on[1:])]
    count = 6 * len(joints)
    stiff, (young, poisson) = numpy.zeros((count, count)), STEEL
    for member, p, q in bars:
        area, wide, high = section_of(member["profile"], member["sizes"])
        between = joints[q] - joints[p]
        long = numpy.linalg.norm(between)
        x = between / long
        y = numpy.array(member["up"], float)
        y -= (y @ x) * x
        y /= numpy.linalg.norm(y)
        turn = numpy.kron(numpy.eye(4), numpy.array([x, y, numpy.cross(x, y)]))
        own, rigid = numpy.zeros((12, 12)), young / (2 + 2 * poisson)
        for i, j, value in [(0, 6, young * area / long), (3, 9, rigid * (wide + high) / long)]:
            own[numpy.ix_([i, j], [i, j])] = value * numpy.array([[1, -1], [-1, 1]])
        for at, sign, bending in [([1, 5, 7, 11], 1, young * high), ([2, 4, 8, 10], -1, young * wide)]:
            s, f = sign * long, 12 * bending / (rigid * SHEAR * area * long**2)
            own[numpy.ix_(at, at)] = bending / (long**3 * (1 + f)) * numpy.array([
                [12, 6 * s, -12, 6 * s], [6 * s, (4 + f) * long**2, -6 * s, (2 - f) * long**2],
                [-12, -6 * s, 12, -6 * s], [6 * s, (2 - f) * long**2, -6 * s, (4 + f) * long**2]])
        at = [6 * p + k for k in range(6)] + [6 * q + k for k in range(6)]
        stiff[numpy.ix_(at, at)] += turn.T @ own @ turn
    load = numpy.zeros(count)
    for at, force in loads:
        load[6 * joint(at) : 6 * joint(at) + 3] = force
    assert count == 6 * len(joints), "a load is at no joint"
    free = [6 * number + k for number, at in enumerate(joints) if not is_foot(*at) for k in range(6)]
    moved = numpy.zeros(count)
    moved[free] = numpy.linalg.solve(stiff[numpy.ix_(free, free)], load[free])
    return joints, moved.reshape(-1, 6)[:, :3]


def frame(folder, name, size, is_foot, loads):
    members = json.loads((DATA / "thin" / "list.json").read_text())[name]["members"]
    nodes, _ = meshed(folder, DATA / "thin" / f"{name}.step", ["idealise beams", f"size {size}", "elements line2"], "abaqus")
    lines = (folder / "part.inp").read_text().replace("TYPE=B31,", "TYPE=U1,").splitlines()
    # The sizes that each section has in Abaqus's file, as ours
    ours = {"I": lambda _, *sizes: sizes, "PIPE": lambda *sizes: sizes, "BOX": lambda a, b, t, *_: (a, b, t)}
    for k, line in enumerate(lines):
        if line.startswith("*BEAM SECTION"):
            kind = line.split("SECTION=")[1]
            area, wide, high = section_of(kind.lower(), ours[kind](*map(float, lines[k + 1].split(","))))
            lines[k : k + 2] = [line.replace(f"SECTION={kind}", "SECTION=GENERAL"), f"{area:.10e}, {wide:.10e}, 0., {high:.10e}, {SHEAR}"]
    (folder / "part.inp").write_text("\n".join(["*USER ELEMENT, TYPE=U1, INTEGRATION POINTS=2, MAXDOF=6, NODES=2", *lines, ""]))
    joints, should = by_hand(members, is_foot, loads)
    at_joint = []
    for at in joints:
        near = min(nodes, key=lambda number: math.dist(nodes[number], at))
        assert math.dist(nodes[near], at) < 1.0, f"no node at the joint {at}, but one at {nodes[near]}"
        at_joint.append(near)
    fixed = [(near, 1, 6) for near, at in zip(at_joint, joints) if is_foot(*at)]
    forces = "*CLOAD\n"
    for at, force in loads:
        near = min(nodes, key=lambda number: math.dist(nodes[number], at))
        forces += "".join(f"{near}, {k + 1}, {value}\n" for k, value in enumerate(force))
    moved, _ = solved(folder, nodes, fixed, forces)
    largest = max(numpy.linalg.norm(way) for way in should)
    parts = [numpy.linalg.norm(moved[near] - way) / largest for near, way in zip(at_joint, should)]
    worst = max(range(len(parts)), key=lambda k: parts[k])
    said = f"{len(joints)} joints move within {parts[worst]:.2%} of the largest way, {largest:.3f} mm, of our own stiffness method"
    assert all(map(math.isfinite, parts)) and parts[worst] < FRAME, f"{said}: at {joints[worst]} it is {moved[at_joint[worst]]} and should be {should[worst]}"
    return [said]


# How far the mean force per width of a zone, that of any element there, and a joint's displacement may be from theory
MEAN, WORST, FRAME = 0.01, 0.03, 0.01
# Which part of a beam's area shears: the same value in both calculations
SHEAR = 0.5
ON_GROUND = lambda x, y, z: z < 1e-3
CASES = {
    "closed_vessel": (closed,),
    "closed_vessel_of_hexahedra": (closed_solid,),
    "tapered_shell_of_hexahedra": (tapered,),
    "standing_vessel": (standing,),
    "f01_portal": (frame, 100, ON_GROUND, [((0, 0, 3850), (1000, 500, -2000))]),
    "f02_support": (frame, 50, ON_GROUND, [((-600, -600, 2400), (1000, 700, 0))]),
    "f03_truss": (frame, 50, lambda x, y, z: z < 1e-3 and x in (0, 6000), [((3750, 0, 1000), (0, 300, -10000))]),
    "f05_rack": (frame, 100, ON_GROUND, [((0, 0, 4200), (2000, 1000, 0))]),
    "f06_pipe_frame": (frame, 50, ON_GROUND, [((500, 0, 2400), (1000, 500, 0))]),
}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default="")
    parser.add_argument("--held-out", action="store_true")
    parser.add_argument("--keep", type=pathlib.Path, help="a folder for the files")
    given = parser.parse_args()
    listed, failed = json.loads((DATA / "thin" / "list.json").read_text()), 0
    with tempfile.TemporaryDirectory() as scratch, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        base = (given.keep or pathlib.Path(scratch)).resolve()
        runs = {}
        for name, (case, *rest) in CASES.items():
            if given.only in name and (given.held_out or not listed.get(name, {}).get("held_out")):
                runs[name] = pool.submit(case, base / name, *([name] if case is frame else []), *rest)
        for name, run in runs.items():
            try:
                print(f"ok {name}: " + "; ".join(run.result()), flush=True)
            except AssertionError as error:
                failed += 1
                print(f"FAILED {name}: {error}", flush=True)
    print(f"{len(runs)} solved, {failed} failed")
    sys.exit(1 if failed or not runs else 0)


if __name__ == "__main__":
    main()
