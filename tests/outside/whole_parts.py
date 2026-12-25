#!/usr/bin/env python3
"""Makes whole vessels on their supports as STEP files, drawn piece by piece as a workshop builds them, with the CAD kernel of Gmsh as a separate program.

usage: whole_parts.py FOLDER [NAME...]. The folder can't be in the repository. For each vessel it writes NAME.step, and list.json with what is known: how many solids
there are and their volume as the kernel sees it, how many of them the planner has to take for shells, beams and solid elements, and whether nobody may tune the
code to it. `down` is the way of the weight if that isn't -z. `pressure` has the inside of a standing vessel from 0 up to `long` with 2:1 heads on both ends, the
`nozzles` with their height, bore and end, and a `zone` of heights where nothing disturbs the wall. If it `is_open`, there are neither heads nor covers. `jobs` has the lines for a
vessel that the planner can't divide, in several ways. Lengths are in millimetres.

All pieces are solids of their own that touch where they are welded or bolted, and nothing in the file says so.
"""

import json
import math
import pathlib
import subprocess
import sys

from thin_parts import Frame, box_section


class Whole(Frame):
    """Pieces side by side"""

    def tube(self, start, way, radius, wall):
        """`radius` is the inner one."""
        return self.cut(self.cylinder(start, way, radius + wall), self.cylinder(start, way, radius))

    def head(self, radius, wall, z, side):
        """A 2:1 head without a straight part, whose rim is at z. It is above that for a side of 1 and below for -1."""
        curve = lambda a: ("ellipse", (0, z), (a, z))
        a, b = radius, radius / 2
        self.turned([(a, z), (a + wall, z), curve(a + wall), (0, z + side * (b + wall)), (0, z + side * b), curve(a)])

    def below(self, radius, wall):
        """All that is within the outside of such a head under a rim at 0"""
        a = radius + wall
        return self.turned([(0, 0), (0, -radius / 2 - wall), ("ellipse", (0, 0), (a, 0)), (a, 0)])

    def flange(self, start, thick, bore, plate, bolts, circle, hole):
        """A ring with bolt holes, that begins at a place and goes on along x. Without a bore it is a cover."""
        x, y, z = start
        holes = [self.cylinder((x - 1, y, z), (thick + 2, 0, 0), bore)] if bore else []
        for k in range(bolts):
            turn = 2 * math.pi * (k + 0.5) / bolts
            holes.append(self.cylinder((x - 1, y + circle * math.cos(turn), z + circle * math.sin(turn)), (thick + 2, 0, 0), hole))
        self.cut(self.cylinder(start, (thick, 0, 0), plate), *holes)


def nozzle_neck(part, radius, wall, z, bore, neck, out):
    """A pipe along x that is set on the outside of the shell"""
    pipe = part.cylinder((0, 0, z), (out, 0, 0), bore + neck)
    return part.cut(pipe, part.cylinder((0, 0, z), (out + 1, 0, 0), bore), part.cylinder((0, 0, z - 3 * bore), (0, 0, 6 * bore), radius + wall))


def on_legs():
    """A standing vessel in two courses with 2:1 heads, a lap skirt on a thick base ring, four pipes under that, and a nozzle with a flange and a blind cover"""
    part = Whole()
    r, t = 500.0, 10.0
    part.tube((0, 0, 0), (0, 0, 1000), r, t)
    upper = part.tube((0, 0, 1000), (0, 0, 1000), r, t)
    part.cut(upper, part.cylinder((0, 0, 1450), (900, 0, 0), 100))
    part.head(r, t, 0, -1)
    part.head(r, t, 2000, 1)
    part.tube((0, 0, -700), (0, 0, 760), r + t, 8)
    part.tube((0, 0, -730), (0, 0, 30), 450, 140)
    for x, y in ((520, 0), (0, 520), (-520, 0), (0, -520)):
        part.tube((x, y, -2230), (0, 0, 1500), 50.0, 7.15)
    nozzle_neck(part, r, t, 1450, 100, 8, 700)
    part.flange((700, 0, 1450), 40, 100, 200, 8, 160, 11)
    part.flange((740, 0, 1450), 45, 0, 200, 8, 160, 11)
    return part, {"solids": 13, "shell": 6, "beam": 4, "solid": 3, "pressure": {"radius": r, "wall": t, "long": 2000, "zone": [300, 700], "nozzles": [[1450, 100, 740]]}}


def on_saddles():
    """A lying drum on two saddles, with each plate drawn by itself. It lies along z, and down is -x."""
    part = Whole()
    r, t, long = 500.0, 12.0, 2400.0
    outer, plate, wide, high = r + t, 10.0, 800.0, 750.0
    drum = part.tube((0, 0, 0), (0, 0, long), r, t)
    part.cut(drum, part.cylinder((0, 0, 1200), (900, 0, 0), 100))
    part.head(r, t, 0, -1)
    part.head(r, t, long, 1)
    nozzle_neck(part, r, t, 1200, 100, 8, 700)
    for z in (450.0, long - 450):
        part.common(part.tube((0, 0, z - 75), (0, 0, 150), outer, plate), part.box((-2 * r, -wide / 2, z - 75), (2 * r, wide, 150)))
        under = lambda: part.cylinder((0, 0, z - 200), (0, 0, 400), outer + plate)
        part.cut(part.box((-high, -wide / 2, z - plate / 2), (high, wide, plate)), under())
        for y in (-275.0, 0.0, 275.0):
            for low, deep in ((z - 60, 60 - plate / 2), (z + plate / 2, 60 - plate / 2)):
                part.cut(part.box((-high, y - plate / 2, low), (high, plate, deep)), under())
        part.box((-high - 15, -wide / 2 - 30, z - 90), (15, wide + 60, 180))
    return part, {"solids": 22, "shell": 22, "beam": 0, "solid": 0, "down": [-1, 0, 0]}


def with_zone():
    """A vessel in one piece with a nozzle, whose middle is to stay solid while the rest becomes shells"""
    part = Whole()
    r, t = 300.0, 12.0
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, 1500), r + t), part.cylinder((0, 0, 750), (480, 0, 0), 90))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, 1500), r), part.cylinder((0, 0, 750), (481, 0, 0), 80))
    cuts = ["cut plane 0 0 450  0 0 1", "cut plane 0 0 1050  0 0 1"]
    # Hexahedra of first order need to be smaller for the same accuracy.
    jobs = {
        "shells": [*cuts, "idealise shells bodies 1-2", "link", "elements auto"],
        "shells, first order": [*cuts, "idealise shells bodies 1-2", "link", "elements auto first-order"],
        "pyramids": ["size 1/60", *cuts, "elements hex8 bodies 1-2", "elements tet4 bodies 0"],
        "ties": [*cuts, "tie bodies 1-2 to bodies 0", "elements hex20 bodies 1-2", "elements tet10 bodies 0"],
    }
    return part, {"solids": 1, "jobs": jobs, "pressure": {"radius": r, "wall": t, "long": 1500, "zone": [300, 420], "nozzles": [[750, 80, 480]], "is_open": True}}


def on_lugs():
    """A vessel with four thick lugs on its lower course, which stand on square tubes"""
    part = Whole()
    r, t = 400.0, 10.0
    outer = r + t
    part.head(r, t, 0, -1)
    part.tube((0, 0, 0), (0, 0, 400), r, t)
    part.tube((0, 0, 400), (0, 0, 1000), r, t)
    part.head(r, t, 1400, 1)
    for x, y in ((1, 0), (0, 1), (-1, 0), (0, -1)):
        # A plate of 120 by 40 that ends 560 from the axis
        corners = [sorted((0, 560 * x)) if x else [-60, 60], sorted((0, 560 * y)) if y else [-60, 60], [180, 220]]
        part.cut(part.block(*zip(*corners)), part.cylinder((0, 0, 100), (0, 0, 200), r + t))
        part.bar(box_section(80, 80, 6, 0), (500 * x, 500 * y, -1200), (500 * x, 500 * y, 180), (y, x, 0))
    return part, {"solids": 12, "beam": 4, "pressure": {"radius": r, "wall": t, "long": 1400, "zone": [750, 1050], "nozzles": []}}


def exchanger():
    """Two tube sheets with nineteen tubes between them, in a shell, with a flat cover on a channel at one end and a head at the other. Along z"""
    part = Whole()
    r, t, long, thick = 200.0, 8.0, 1800.0, 50.0
    places = [(48.0 * (a + b / 2), 48.0 * b * math.sqrt(3) / 2) for a in range(-2, 3) for b in range(-2, 3) if abs(a + b) < 3]
    for z in (-thick, long):
        plate = part.cylinder((0, 0, z), (0, 0, thick), 270)
        part.cut(plate, *[part.cylinder((x, y, z - 1), (0, 0, thick + 2), 10) for x, y in places])
    part.tube((0, 0, 0), (0, 0, long), r, t)
    for x, y in places:
        part.tube((x, y, 0), (0, 0, long), 10, 2.5)
    part.tube((0, 0, -thick - 300), (0, 0, 300), r, t)
    part.cylinder((0, 0, -thick - 340), (0, 0, 40), 270)
    part.head(r, t, long + thick, 1)
    # As it comes, the mesh around the 38 holes takes more memory in CalculiX than 16 GB.
    return part, {"solids": 5 + len(places) + 1, "beam": len(places), "to_solve": ["turn 45"]}


def on_leaning_legs():
    """A small vessel of a shell and two heads on four pipes that lean and end on its lower head, tied by a ring of pipes"""
    part = Whole()
    r, t = 300.0, 8.0
    part.head(r, t, 0, -1)
    part.tube((0, 0, 0), (0, 0, 700), r, t)
    part.head(r, t, 700, 1)
    ways = [(1, 1), (-1, 1), (-1, -1), (1, -1)]
    leg = lambda x, y, radius: part.cylinder((260 * x, 260 * y, -900), (-120 * x, -120 * y, 900), radius)
    for x, y in ways:
        part.cut(leg(x, y, 30.15), leg(x, y, 26.15), part.below(r, t), part.box((-400, -400, 0), (800, 800, 200)))
    at = [(260 * x - 120 * x / 3, 260 * y - 120 * y / 3, -600) for x, y in ways]
    for k in range(4):
        a, b = at[k], at[(k + 1) % 4]
        way = tuple(q - p for p, q in zip(a, b))
        pipe = part.cut(part.cylinder(a, way, 21.2), part.cylinder(a, way, 18.2))
        part.cut(pipe, leg(*ways[k], 30.15), leg(*ways[(k + 1) % 4], 30.15))
    return part, {"solids": 11, "beam": 8, "shell": 3, "solid": 0, "pressure": {"radius": r, "wall": t, "long": 700, "zone": [250, 450], "nozzles": []}}


def tall_column():
    """Three courses that get thinner upwards, on a skirt that widens to its base ring, with two nozzles that have flanges"""
    part = Whole()
    r, walls, long = 450.0, (14.0, 12.0, 10.0), 900.0
    for k, t in enumerate(walls):
        course = part.tube((0, 0, k * long), (0, 0, long), r, t)
        for z, bore in ((450, 75), (2250, 50)):
            if k * long < z < (k + 1) * long:
                part.cut(course, part.cylinder((0, 0, z), (900, 0, 0), bore))
    part.head(r, walls[0], 0, -1)
    part.head(r, walls[-1], 3 * long, 1)
    outer, wide, low, t = r + walls[0], 600.0, -900.0, 10.0
    # Around the lower end of the first course, and from there down as a cone
    lean = math.atan2(wide - outer, 0.0 - low)
    by = t * math.tan(lean / 2)
    part.turned([(outer, 60), (outer + t, 60), (outer + t, by), (wide + t / math.cos(lean), low), (wide, low), (outer, 0)])
    part.tube((0, 0, low - 30), (0, 0, 30), wide - 70, 150)
    for z, bore, neck, t in ((450, 75, 8, walls[0]), (2250, 50, 6, walls[2])):
        nozzle_neck(part, r, t, z, bore, neck, 620)
        part.flange((620, 0, z), 30, bore, bore + 75, 8, bore + 48, 9)
        part.flange((650, 0, z), 32, 0, bore + 75, 8, bore + 48, 9)
    known = {"radius": r, "wall": walls[1], "long": 3 * long, "zone": [1250, 1450], "nozzles": [[450, 75, 650], [2250, 50, 650]]}
    # One element through each wall takes 900,000 nodes, and CalculiX runs out of 16 GB with 270,000.
    return part, {"solids": 13, "pressure": known, "to_solve": ["turn 60", "through 0", "growth 1"]}


def ball_on_legs():
    """A ball for storage in two halves on six pipes, with a pipe on its top"""
    part = Whole()
    r, t = 1000.0, 12.0
    for side in (-1, 1):
        half = part.cut(part.ball((0, 0, 0), r + t), part.ball((0, 0, 0), r), part.box((-2 * r, -2 * r, 0 if side < 0 else -2 * r), (4 * r, 4 * r, 2 * r)))
        if side > 0:
            part.cut(half, part.cylinder((0, 0, 0), (0, 0, 2 * r), 60))
    part.cut(part.cylinder((0, 0, 0), (0, 0, r + 200), 68), part.cylinder((0, 0, 0), (0, 0, r + 201), 60), part.ball((0, 0, 0), r + t))
    for k in range(6):
        x, y = (0.75 * r * wave(math.pi / 3 * k + 0.2) for wave in (math.cos, math.sin))
        part.cut(part.cylinder((x, y, -1700), (0, 0, 1700), 70), part.cylinder((x, y, -1701), (0, 0, 1702), 62), part.ball((0, 0, 0), r + t))
    # The legs are 7.9 times as long as wide, and a beam that touches no other one is at least 10 times.
    return part, {"solids": 9, "beam": 0, "shell": 9, "solid": 0}


def on_table():
    """A vessel with four thick lugs, which stand on the columns of a frame of square tubes"""
    part = Whole()
    r, t = 350.0, 10.0
    part.head(r, t, 0, -1)
    part.tube((0, 0, 0), (0, 0, 1100), r, t)
    part.head(r, t, 1100, 1)
    ways = [(1, 0), (0, 1), (-1, 0), (0, -1)]
    tube = box_section(100, 100, 6, 0)
    for x, y in ways:
        corners = [sorted((0, 530 * x)) if x else [-70, 70], sorted((0, 530 * y)) if y else [-70, 70], [300, 350]]
        part.cut(part.block(*zip(*corners)), part.cylinder((0, 0, 200), (0, 0, 250), r + t))
        part.bar(tube, (470 * x, 470 * y, -1300), (470 * x, 470 * y, 300), (x, y, 0))
    # Rails from column to column, each cut to the sides that it meets
    for k in range(4):
        (a, b), (c, d) = ways[k], ways[(k + 1) % 4]
        rail = part.bar(box_section(50, 50, 4, 0), (470 * a, 470 * b, -700), (470 * c, 470 * d, -700), (0, 0, 1))
        part.cut(rail, *(part.block((470 * x - 50, 470 * y - 50, -800), (470 * x + 50, 470 * y + 50, -600)) for x, y in ways))
    return part, {"solids": 15, "beam": 8, "pressure": {"radius": r, "wall": t, "long": 1100, "zone": [650, 850], "nozzles": []}}


PARTS = {"w01_on_legs": on_legs, "w02_on_saddles": on_saddles, "w03_with_zone": with_zone, "w04_on_lugs": on_lugs, "w05_exchanger": exchanger, "w06_leaning_legs": on_leaning_legs,
         "w07_tall_column": tall_column, "w08_ball_on_legs": ball_on_legs, "w09_on_table": on_table}
# Nobody may tune the code to these. They are run at a phase's gate and not in between.
HELD_OUT = {"w04_on_lugs", "w05_exchanger", "w06_leaning_legs", "w07_tall_column", "w08_ball_on_legs", "w09_on_table"}


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    if pathlib.Path(__file__).resolve().parents[2] in [folder, *folder.parents]:
        sys.exit("the folder can't be in the repository")
    folder.mkdir(parents=True, exist_ok=True)
    listed, failed = {}, 0
    for name in sys.argv[2:] or PARTS:
        part, known = PARTS[name]()
        script = folder / f"{name}.geo"
        script.write_text("\n".join(part.lines + ["all[]=Volume{:};", 'Printf("solids %g", #all[]);', "m=0;", "For k In {0:#all[]-1}", "m+=Mass Volume{all[k]};", "EndFor",
                                                 'Printf("volume %.12g", m);', f'Save "{folder / name}.step";', "Exit;"]))
        found = subprocess.run(["gmsh", "-", str(script), "-v", "5"], capture_output=True, text=True, cwd=folder)
        words = {line.split(":", 1)[-1].split()[0]: float(line.split()[-1]) for line in found.stdout.splitlines() if "solids " in line or "volume " in line}
        good = "Error" not in found.stdout and words.get("solids") == known["solids"] and (folder / f"{name}.step").exists()
        failed += not good
        print("made" if good else "FAILED", name, words, "" if good else found.stdout[-1500:] + found.stderr[-500:])
        listed[name] = {"held_out": name in HELD_OUT, "volume": words.get("volume"), **known}
    if len(sys.argv) == 2:
        (folder / "list.json").write_text(json.dumps(listed, indent=1) + "\n")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
