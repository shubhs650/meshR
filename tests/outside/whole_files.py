#!/usr/bin/env python3
"""Meshes whole vessels with nothing but `auto` in the job, and solves them with CalculiX.

usage: whole_files.py [--only TEXT] [--held-out] [--keep FOLDER]. The files are those of `whole_parts.py`. Each is meshed in both orders, and then

- the planner has to take as many bodies for shells, beams and solid elements as was drawn, but for one vessel in a single piece, whose job says where the solid part between shells begins,
- all has to hang together, and the volume of what was meshed may differ by 2% from the file's, since walls overlap where they meet,
- and the mesh in second order is solved twice, held where it is the lowest. First it carries its weight: the supports have to hold what the solids in the file weigh, up to the same 2%, and nothing may
  move by more than a thousandth of its size, as it would if some part could turn or slide. Then a vessel gets a pressure of 1 on all that is inside: walls, the bore of a flange and its cover. That is in
  balance, so the supports have to hold nothing, or the push of an open nozzle. And in a zone away from heads, supports and nozzles the wall has to hold p r around and p r^2 / (2 r + t) along the axis, as `solve_files.py` explains.

Each of the lowest nodes stands on a short stiff beam, whose other end is on springs, and how far those give way tells the forces. The reactions that CalculiX prints are wrong at beams: for one
fixed bar that is pulled by 1000 and pushed aside by 100, it says 932 to 1038, and 111 to 599 in the third direction, where nothing acts. They also leave out what acts on the held nodes themselves.
The same bars on springs are right to six digits. Springs right at a shell's nodes give 27% too much for the weight of a plate, and through short beams they are right as well.
"""

import argparse
import concurrent.futures
import json
import math
import os
import pathlib
import re
import sys
import tempfile
import time

import numpy

from solve_files import AROUND, DATA, STEEL, UP, area_of, compared, meshed, middle_of, on_walls, solved, walls_of

SIZE = "1/30"
# Tonnes per cubic millimetre, and millimetres per square second
DENSITY, GRAVITY = 7.85e-9, 9810.0
# Newtons per millimetre, and the length of the short beams
SPRING, STUB = 1e7, 10.0
# Walls that meet have the joint twice.
OVERLAP = 0.02
KINDS = {"shell": "shells", "beam": "beams", "solid": "solid elements"}


def number_after(words, log):
    found = re.search(rf"^{words} ([^\s,]+)", log, re.MULTILINE)
    assert found, f"meshr doesn't say `{words}`"
    return float(found[1])


def check_log(log, known):
    """What `meshr` says of the mesh, and the volume that it covered"""
    assert number_after("connected parts", log) == 1, "not all parts hang together"
    volume = number_after("volume of the geometry", log)
    assert abs(volume / known["volume"] - 1) < OVERLAP, f"a volume of {volume} in place of {known['volume']}"
    if "job" in known:
        return "shells beside a solid part"
    chosen = {kind: len(re.findall(rf"^line \d+: body \d+ .*?: {word}, since", log, re.MULTILINE)) for kind, word in KINDS.items()}
    assert sum(chosen.values()) == known["solids"], f"{chosen} aren't all bodies"
    assert all(chosen[kind] == known.get(kind, chosen[kind]) for kind in KINDS), f"the planner chose {chosen}, and drawn were {({kind: known[kind] for kind in KINDS if kind in known})}"
    return ", ".join(f"{count} {KINDS[kind]}" for kind, count in chosen.items() if count)


def inside_of(pressure):
    """Whether a place is in a vessel around z with 2:1 heads or in one of its nozzles, or on their walls if `room` is above 0"""
    radius, long = pressure["radius"], pressure["long"]

    def inside(at, room=0.0):
        x, y, z = at
        beyond = max(0.0, -z, z - long)
        return math.hypot(x, y, 2 * beyond) < radius + room or any(math.hypot(y, z - high) < bore + room and 0 < x < end + room for high, bore, end in pressure["nozzles"])

    return inside


def solve(folder, known, nodes, sets):
    nodes = {number: numpy.array(at) for number, at in nodes.items()}
    down = numpy.array(known.get("down", [0, 0, -1]), float)
    lowest = max(float(at @ down) for at in nodes.values())
    base = [number for number, at in nodes.items() if at @ down > lowest - 1e-3]
    materials = f"*DENSITY\n{DENSITY}\n*MATERIAL, NAME=MESHR_LINK\n*ELASTIC\n{1000 * STEEL[0]}, 0.\n*DENSITY\n{1e-6 * DENSITY}\n"
    regions = [name for name in sets if name.startswith("E_REGION_")]
    # The feet of the short beams
    feet = {number: max(nodes) + 1 + place for place, number in enumerate(base)}
    fixed = [(foot, 4, 6) for foot in feet.values()]
    held_by = lambda moved: -SPRING * sum(moved[foot] for foot in feet.values())
    free = 1 + max(element[0] for name, found in sets.items() if name.startswith(("E_REGION_", "E_LINK_")) for element in found)
    aside = numpy.roll(down, 1)
    supports = "*NODE\n" + "".join(f"{foot}, " + ", ".join(f"{x:.9e}" for x in nodes[number] + STUB * down) + "\n" for number, foot in feet.items())
    supports += "*ELEMENT, TYPE=B31, ELSET=STUBS\n" + "".join(f"{free + 4 * place + 3}, {number}, {foot}\n" for place, (number, foot) in enumerate(feet.items()))
    supports += f"*BEAM SECTION, ELSET=STUBS, MATERIAL=MESHR_LINK, SECTION=RECT\n{STUB / 2}, {STUB / 2}\n{aside[0]}, {aside[1]}, {aside[2]}\n"
    for k in range(3):
        supports += f"*ELEMENT, TYPE=SPRING1, ELSET=SPRING_{k}\n" + "".join(f"{free + 4 * place + k}, {foot}\n" for place, foot in enumerate(feet.values()))
        supports += f"*SPRING, ELSET=SPRING_{k}\n{k + 1}\n{SPRING}\n"
    everything = [*nodes, *feet.values()]

    loads = "*DLOAD\n" + "".join(f"{name}, GRAV, {GRAVITY}, {down[0]}, {down[1]}, {down[2]}\n" for name in regions)
    moved, _ = solved(folder, everything, fixed, loads, materials=materials, more=supports)
    weight = known["volume"] * DENSITY * GRAVITY
    held = held_by(moved)
    part = float(-held @ down) / weight
    assert abs(part - 1) < OVERLAP and numpy.linalg.norm(held + part * weight * down) < 1e-3 * weight, f"the supports hold {held}, and it weighs {weight:.1f}"
    size = math.dist(*(numpy.array([pick(at[k] for at in nodes.values()) for k in range(3)]) for pick in (min, max)))
    furthest = max(float(numpy.linalg.norm(way)) for way in moved.values())
    assert furthest < 1e-3 * size, f"something moves by {furthest:.3g} mm under its weight"
    said = [f"held at {len(base)} nodes, its weight of {weight:.0f} N moves it by {furthest:.3g} mm at most, and the supports hold {part:.2%} of it"]
    if "pressure" not in known:
        return said

    pressure = known["pressure"]
    radius, wall, (low, high) = pressure["radius"], pressure["wall"], pressure["zone"]
    inside = inside_of(pressure)
    faces = {name: found for name, found in sets.items() if name.startswith("E_FACE_")}
    walls = walls_of(sets, folder)
    wet = on_walls(nodes, faces, walls, inside, 0.5)
    solid = [name[7:] for name in sets if name.startswith("N_FACE_") and "E" + name[1:] not in faces]
    wet += [f"S_FACE_{number}" for number in solid if all(inside(nodes[node], 1e-3) for node in sets[f"N_FACE_{number}"])]
    elements = {element[0]: element for found in faces.values() for element in found}
    middles = {number: middle_of(nodes, element) for number, element in elements.items()}
    zone = [number for number, at in middles.items() if low < at[2] < high and radius < math.hypot(at[0], at[1]) < radius + 1.5 * wall]
    moved, stress = solved(folder, everything, fixed, "*DSLOAD\n" + "".join(f"{side}, P, 1.\n" for side in wet), zone, materials, supports)
    is_open = pressure.get("is_open", False)
    push = sum(math.pi * bore**2 for _, bore, _ in pressure["nozzles"]) if is_open else 0.0
    off = numpy.linalg.norm(held_by(moved) - numpy.array([push, 0.0, 0.0])) / (math.pi * radius**2)
    assert off < 0.01, f"under pressure the supports hold {held_by(moved)} in place of {push:.0f} along x"
    said.append(f"pressure on {len(wet)} faces pulls at the supports with {push:.0f} N as it should, up to {off:.2%} of what presses on a head")
    wanted = [("around", AROUND, lambda *at: radius, True), ("along", UP, lambda *at: radius**2 / (2 * radius + wall), False)][: 1 if is_open else 2]
    thick = {number: own[0] for number, own in walls.items()}
    return said + compared(f"{len(zone)} shells away from all", [("the shell", None, *wanted)], [zone], middles, stress, thick, {number: area_of(nodes, elements[number]) for number in zone})


def run(folder, name, known, order):
    start = time.time()
    first = " first-order" if order == 1 else ""
    # CalculiX has no pipes of first order.
    nodes, sets = meshed(folder, DATA / "whole" / f"{name}.step", [f"size {SIZE}", *(line + (first if line.startswith("elements") else "") for line in known.get("job", ["auto", "elements auto"]))], "abaqus" if first else "calculix")
    log = (folder / "log").read_text()
    chosen = check_log(log, known)
    said = [f"{chosen}; {number_after('elements', log):.0f} elements in {time.time() - start:.0f} s"]
    start = time.time()
    if not first:
        said += solve(folder, known, nodes, sets)
        said.append(f"solved in {time.time() - start:.0f} s")
    return said


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default="")
    parser.add_argument("--held-out", action="store_true")
    parser.add_argument("--keep", type=pathlib.Path, help="a folder for the files")
    given = parser.parse_args()
    listed, failed = json.loads((DATA / "whole" / "list.json").read_text()), 0
    with tempfile.TemporaryDirectory() as scratch, concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        base = (given.keep or pathlib.Path(scratch)).resolve()
        names = [name for name, known in listed.items() if given.only in name and (given.held_out or not known["held_out"])]
        runs = {(name, order): pool.submit(run, base / f"{name}_{order}", name, listed[name], order) for name in names for order in (1, 2)}
        for (name, order), done in runs.items():
            try:
                print(f"ok {name}, order {order}: " + "; ".join(done.result()), flush=True)
            except AssertionError as error:
                failed += 1
                print(f"FAILED {name}, order {order}: {error}", flush=True)
    print(f"{len(runs)} runs, {failed} failed")
    sys.exit(1 if failed or not runs else 0)


if __name__ == "__main__":
    main()
