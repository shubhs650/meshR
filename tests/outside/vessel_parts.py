#!/usr/bin/env python3
"""Makes the pressure-vessel parts of docs/BENCHMARKS.md as STEP files, with the CAD kernel of Gmsh as a separate program.

usage: vessel_parts.py FOLDER [NAME...]. The folder can't be in the repository. For each part it writes NAME.step, and it writes list.txt
with a line for each: the name, its volume as the kernel sees it, its true volume where this script knows it, and `held-out` for those
that nobody may tune the code to. Lengths are in millimetres.
"""

import math
import pathlib
import subprocess
import sys

TAU = 2 * math.pi


class Part:
    """The text of a Gmsh script, with numbers for what it makes"""

    def __init__(self):
        self.lines = ['SetFactory("OpenCASCADE");', 'Geometry.OCCTargetUnit = "MM";', "Geometry.OCCAutoFix = 0;"]
        self.last = 0

    def number(self):
        self.last += 1
        return self.last

    def solid(self, text):
        number = self.number()
        self.lines.append(text.format(number))
        return number

    def cylinder(self, start, axis, radius):
        return self.solid("Cylinder({{}})={{{{{}}}}};".format(",".join(map(repr, (*start, *axis, radius)))))

    def box(self, low, size):
        return self.solid("Box({{}})={{{{{}}}}};".format(",".join(map(repr, (*low, *size)))))

    def ball(self, centre, radius):
        return self.solid("Sphere({{}})={{{{{}}}}};".format(",".join(map(repr, (*centre, radius)))))

    def combine(self, kind, first, others):
        number = self.number()
        others = ",".join(map(str, others))
        self.lines.append(f"{kind}({number})={{Volume{{{first}}};Delete;}}{{Volume{{{others}}};Delete;}};")
        return number

    def join(self, first, *others):
        return self.combine("BooleanUnion", first, others)

    def cut(self, first, *others):
        return self.combine("BooleanDifference", first, others)

    def common(self, first, *others):
        return self.combine("BooleanIntersection", first, others)

    def turned(self, profile):
        """Turns a profile in the plane of x and z around the z axis. It is a list of corners, where one may be ("arc", centre) or
        ("ellipse", centre, a point on the longer axis) to say how to get to the next corner."""
        # Gmsh numbers what it makes itself from the largest number on, for each dimension, so a profile keeps well above that.
        self.last = (self.last // 1000 + 1) * 1000
        points, ways = [], {}
        for item in profile:
            if isinstance(item[0], str):
                ways[len(points) - 1] = item
            else:
                points.append(item)
        numbers = [self.point(at) for at in points]
        curves = []
        for k in range(len(points)):
            a, b = numbers[k], numbers[(k + 1) % len(points)]
            way = ways.get(k)
            curve = self.number()
            if way is None:
                self.lines.append(f"Line({curve})={{{a},{b}}};")
            elif way[0] == "arc":
                self.lines.append(f"Circle({curve})={{{a},{self.point(way[1])},{b}}};")
            else:
                self.lines.append(f"Ellipse({curve})={{{a},{self.point(way[1])},{self.point(way[2])},{b}}};")
            curves.append(curve)
        ring, plane, whole = self.number(), self.number(), self.number()
        self.lines.append(f"Curve Loop({ring})={{{','.join(map(str, curves))}}};Plane Surface({plane})={{{ring}}};")
        self.lines.append(f"t{whole}[]=Extrude{{{{0,0,1}},{{0,0,0}},2*Pi}}{{Surface{{{plane}}};}};")
        self.lines.append(f"v{whole}=t{whole}[1];Recursive Delete{{Surface{{{plane}}};}}")
        return f"v{whole}"

    def point(self, at):
        number = self.number()
        self.lines.append(f"Point({number})={{{at[0]!r},0,{at[1]!r}}};")
        return number

    def moved(self, solid, by):
        self.lines.append(f"Translate{{{','.join(map(repr, by))}}}{{Volume{{{solid}}};}}")
        return solid


def tube_volume(inner, wall, length):
    return math.pi * ((inner + wall) ** 2 - inner ** 2) * length


def shell(radius, wall, length):
    part = Part()
    part.cut(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, 0), (0, 0, length), radius))
    return part, tube_volume(radius, wall, length)


def ellipse_head(radius, wall, skirt):
    """The profile of a 2:1 head with a straight part below it"""
    a, b = radius, radius / 2
    return [(a, -skirt), (a + wall, -skirt), (a + wall, 0), ("ellipse", (0, 0), (a + wall, 0)), (0, b + wall), (0, b),
            ("ellipse", (0, 0), (a, 0)), (a, 0)]


def head_volume(radius, wall, skirt):
    def half(a, b):
        return TAU / 3 * a * a * b
    return half(radius + wall, radius / 2 + wall) - half(radius, radius / 2) + tube_volume(radius, wall, skirt)


def ellipsoidal_head(radius, wall, skirt):
    part = Part()
    part.turned(ellipse_head(radius, wall, skirt))
    return part, head_volume(radius, wall, skirt)


def torispherical_head(diameter, wall, skirt, crown, knuckle):
    """A crown of a sphere with a knuckle of a torus, as in DIN 28011: crown = diameter and knuckle = diameter / 10"""
    # The centre of the knuckle's circle, and the height of the crown's
    x = diameter / 2 - wall - knuckle
    inner = crown - knuckle
    z = -math.sqrt(inner ** 2 - x ** 2)
    way = (x / inner, -z / inner)
    at = lambda radius: (radius * way[0], z + radius * way[1])
    part = Part()
    part.turned([(x + knuckle, -skirt), (x + knuckle + wall, -skirt), (x + knuckle + wall, 0), ("arc", (x, 0)), at(crown + wall),
                 ("arc", (0, z)), (0, z + crown + wall), (0, z + crown), ("arc", (0, z)), at(crown), ("arc", (x, 0)), (x + knuckle, 0)])
    return part, None


def closed_vessel(radius, wall, head_wall, length):
    """Two half balls thinner than the shell between them, all closed: its inside is a cavity"""
    part = Part()
    outer = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall),
                      part.ball((0, 0, 0), radius + head_wall), part.ball((0, 0, length), radius + head_wall))
    inner = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius), part.ball((0, 0, 0), radius), part.ball((0, 0, length), radius))
    part.cut(outer, inner)
    balls = 4 / 3 * math.pi * ((radius + head_wall) ** 3 - radius ** 3)
    return part, balls + tube_volume(radius, wall, length)


def nozzle(radius, wall, length, bore, neck, out, angle=0.0, aside=0.0, pad=None, turn=0.0):
    """A nozzle on a shell: `angle` leans it along the shell's axis, `turn` is its direction around that, `aside` moves it sideways, and `pad`
    is a width and a thickness"""
    part = Part()
    way = (math.cos(angle) * math.cos(turn), math.cos(angle) * math.sin(turn), math.sin(angle))
    start = (-aside * math.sin(turn), aside * math.cos(turn), length / 2)
    far = lambda reach: tuple(reach * w for w in way)
    outside = [part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder(start, far(out), bore + neck)]
    if pad:
        width, thick = pad
        plate = part.common(part.cylinder((0, 0, 0), (0, 0, length), radius + wall + thick), part.cylinder(start, far(out), bore + neck + width))
        outside.append(plate)
    whole = part.join(*outside)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder(start, far(out), bore))
    return part, None if angle or pad else nozzle_volume(radius, wall, length, bore, neck, out, aside)


def nozzle_volume(radius, wall, length, bore, neck, out, aside, layers=200_000):
    """Of a straight nozzle, by layers across both axes, in which everything is a rectangle. That is good to a part in 10^7."""
    half = lambda r, y: math.sqrt(max(r * r - y * y, 0.0))
    total, step = 0.0, 2 * (radius + wall) / layers
    for k in range(layers):
        y = (k + 0.5) * step - radius - wall
        outer, inner = half(radius + wall, y), half(radius, y)
        total += 2 * (outer - inner) * length + 2 * half(bore + neck, y - aside) * (out - outer) - 2 * half(bore, y - aside) * (out - inner)
    return total * step


def cone_joint(large, small, wall, half_angle, ends):
    """Two shells and a cone between them, with sharp joints"""
    height = (large - small) / math.tan(half_angle)
    flat = wall / math.cos(half_angle)
    # The outside is the inside moved out by the wall, across the cone
    low, high = wall * math.tan(half_angle / 2), wall * math.tan(half_angle / 2)
    part = Part()
    part.turned([(large, -ends), (large + wall, -ends), (large + wall, low), (small + wall, height + high), (small + wall, height + ends),
                 (small, height + ends), (small, height), (large, 0)])
    def frustum(a, b, h):
        return math.pi / 3 * h * (a * a + a * b + b * b)
    outside = math.pi * (large + wall) ** 2 * (ends + low) + frustum(large + wall, small + wall, height + high - low) \
        + math.pi * (small + wall) ** 2 * (ends - high)
    inside = math.pi * large ** 2 * ends + frustum(large, small, height) + math.pi * small ** 2 * ends
    assert flat > wall
    return part, outside - inside


def toriconical(large, small, wall, half_angle, knuckle, ends):
    """A cone with a knuckle at its large end"""
    x = large - knuckle
    way = (math.cos(half_angle), math.sin(half_angle))
    at = lambda radius: (x + radius * way[0], radius * way[1])
    down = lambda start, radius: start[1] + (start[0] - radius) / math.tan(half_angle)
    outer, inner = at(knuckle + wall), at(knuckle)
    tip = down(inner, small)
    outer_radius = outer[0] - (tip - outer[1]) * math.tan(half_angle)
    part = Part()
    part.turned([(large, -ends), (large + wall, -ends), (large + wall, 0), ("arc", (x, 0)), outer, (outer_radius, tip), (small, tip), inner,
                 ("arc", (x, 0)), (large, 0)])
    return part, None


def skirted(radius, wall, length, skirt_wall, skirt_length, ring):
    """The lower end of a column: a shell, its head, and a skirt with a base ring around it"""
    part = Part()
    body = part.turned([(radius, length)] + [(radius + wall, length)] + [(radius + wall, 0), ("ellipse", (0, 0), (radius + wall, 0)),
                       (0, -radius / 2 - wall), (0, -radius / 2), ("ellipse", (0, 0), (radius, 0)), (radius, 0)])
    outer = radius + wall
    skirt = part.cut(part.cylinder((0, 0, -skirt_length), (0, 0, skirt_length), outer),
                     part.cylinder((0, 0, -skirt_length), (0, 0, skirt_length), outer - skirt_wall))
    base = part.cut(part.cylinder((0, 0, -skirt_length), (0, 0, ring[1]), outer + ring[0]),
                    part.cylinder((0, 0, -skirt_length), (0, 0, ring[1]), outer - ring[0]))
    part.join(body, skirt, base)
    return part, None


def bolts(part, count, circle, bore, low, high):
    return [part.cylinder((circle * math.cos(a), circle * math.sin(a), low), (0, 0, high - low), bore)
            for a in ((k + 0.5) * TAU / count for k in range(count))]


def weld_neck(bore, wall, hub, plate, thick, face, height, count, circle, hole):
    """A flange with a raised face at the bottom and a conical hub that ends as wide as a pipe"""
    part = Part()
    body = part.turned([(bore, -face[1]), (face[0], -face[1]), (face[0], 0), (plate, 0), (plate, thick), (hub, thick), (bore + wall, height - 15),
                        (bore + wall, height), (bore, height)])
    part.cut(body, *bolts(part, count, circle, hole, -1, thick + 1))
    solid = math.pi * (face[0] ** 2 * face[1] + plate ** 2 * thick + (height - 15 - thick) / 3 * (hub ** 2 + hub * (bore + wall) + (bore + wall) ** 2)
                       + (bore + wall) ** 2 * 15 - bore ** 2 * (height + face[1]) - count * hole ** 2 * thick)
    return part, solid


def blind(plate, thick, face, count, circle, hole):
    part = Part()
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, thick), plate), part.cylinder((0, 0, -face[1]), (0, 0, face[1]), face[0]))
    part.cut(whole, *bolts(part, count, circle, hole, -1, thick + 1))
    return part, math.pi * (plate ** 2 * thick + face[0] ** 2 * face[1] - count * hole ** 2 * thick)


def head_nozzle(radius, wall, skirt, bore, neck, out, aside):
    """A nozzle along the axis of a head, but beside it"""
    part = Part()
    head = part.turned(ellipse_head(radius, wall, skirt))
    start = (aside, 0, radius / 4)
    pipe = part.cylinder(start, (0, 0, out), bore + neck)
    # What the pipe has inside of the head goes
    inside = part.turned([(0, -skirt), (radius, -skirt), (radius, 0), ("ellipse", (0, 0), (radius, 0)), (0, radius / 2)])
    whole = part.join(head, part.cut(pipe, inside))
    part.cut(whole, part.cylinder(start, (0, 0, out), bore))
    return part, None


def manway(radius, wall, length, bore, neck, out, plate, thick, count, circle, hole):
    """A nozzle with a flange and its bolt holes"""
    part = Part()
    z = length / 2
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, z), (out, 0, 0), bore + neck),
                      part.cylinder((out - thick, 0, z), (thick, 0, 0), plate))
    holes = [part.cylinder((out - thick - 1, circle * math.cos(a), z + circle * math.sin(a)), (thick + 2, 0, 0), hole)
             for a in ((k + 0.5) * TAU / count for k in range(count))]
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((0, 0, z), (out + 1, 0, 0), bore), *holes)
    return part, None


def vessel(radius, wall, length, nozzles):
    """A whole vessel: a shell, two 2:1 heads and nozzles, each with its bore, neck, reach, height and direction around the axis"""
    part = Part()

    def around(a, b, z0, z1):
        return part.turned([(0, z0 - b), ("ellipse", (0, z0), (a, z0)), (a, z0), (a, z1), ("ellipse", (0, z1), (a, z1)), (0, z1 + b)])
    pipes, bores = [], []
    for bore, neck, out, z, turn in nozzles:
        way = (out * math.cos(turn), out * math.sin(turn), 0)
        pipes.append(part.cylinder((0, 0, z), way, bore + neck))
        bores.append(part.cylinder((0, 0, z), way, bore))
    whole = part.join(around(radius + wall, radius / 2 + wall, 0, length), *pipes)
    part.cut(whole, around(radius, radius / 2, 0, length), *bores)
    return part, None


def ball_with_stubs(radius, wall, bore, neck, out):
    part = Part()
    ways = [(0, 0, 1), (1, 0, 0), (0, -1, 0)]
    pipes = [part.cylinder((0, 0, 0), tuple(out * w for w in way), bore + neck) for way in ways]
    bores = [part.cylinder((0, 0, 0), tuple(out * w for w in way), bore) for way in ways]
    part.cut(part.join(part.ball((0, 0, 0), radius + wall), *pipes), part.ball((0, 0, 0), radius), *bores)
    return part, None


def saddle(radius, wall, length, height, plate):
    """A lying shell on one saddle: a wear plate, a web, two ribs and a base plate"""
    part = Part()
    outer, middle = radius + wall, length / 2
    # The shell lies along x here, and the saddle is below it.
    pipe = part.cylinder((0, 0, 0), (length, 0, 0), outer)
    wide = 1.7 * radius
    wear = part.common(part.cylinder((middle - 60, 0, 0), (120, 0, 0), outer + plate), part.box((middle - 60, -wide / 2, -2 * radius), (120, wide, 2 * radius)))
    web = part.box((middle - plate / 2, -wide / 2, -height), (plate, wide, height))
    ribs = [part.box((middle - 50, y - plate / 2, -height), (100, plate, height)) for y in (-0.3 * radius, 0.3 * radius)]
    base = part.box((middle - 80, -wide / 2 - 20, -height - plate), (160, wide + 40, plate))
    whole = part.join(pipe, wear, web, *ribs, base)
    part.cut(whole, part.cylinder((0, 0, 0), (length, 0, 0), radius))
    return part, None


D = math.radians
PARTS = {
    "v01_shell": lambda: shell(500, 10, 1500),
    "v02_shell_thin": lambda: shell(500, 1, 60),
    "v03_head_ellipsoidal": lambda: ellipsoidal_head(500, 12, 40),
    "v04_head_torispherical": lambda: torispherical_head(1000, 12, 40, 1000, 100),
    "v05_closed_vessel": lambda: closed_vessel(400, 16, 9, 900),
    "v06_nozzle": lambda: nozzle(300, 12, 800, 80, 10, 480),
    "v07_nozzle_pad": lambda: nozzle(300, 10, 800, 80, 10, 480, pad=(70, 10), turn=0.4),
    "v08_nozzle_hillside": lambda: nozzle(300, 12, 800, 60, 8, 480, aside=150),
    "v09_nozzle_tangential": lambda: nozzle(300, 12, 800, 50, 8, 480, aside=248),
    "v10_nozzle_oblique": lambda: nozzle(300, 12, 1100, 70, 10, 700, angle=D(40)),
    "v11_cone_joint": lambda: cone_joint(500, 250, 12, D(30), 150),
    "v12_cone_knuckle": lambda: toriconical(500, 250, 12, D(30), 60, 150),
    "v13_skirt": lambda: skirted(500, 12, 200, 10, 600, (60, 25)),
    "v14_flange_weld_neck": lambda: weld_neck(100, 8, 125, 170, 24, (138, 3), 80, 12, 150, 11),
    "v15_flange_blind": lambda: blind(170, 26, (138, 3), 12, 150, 11),
    "v16_head_nozzle": lambda: head_nozzle(500, 12, 40, 60, 8, 260, 230),
    "v17_manway": lambda: manway(500, 12, 1000, 250, 14, 700, 350, 40, 20, 320, 14),
    "v18_vessel": lambda: vessel(400, 10, 1200, [(100, 10, 550, 300, 0.0), (50, 6, 520, 700, 2.0), (40, 5, 500, 1000, 4.0)]),
    "v19_ball_stubs": lambda: ball_with_stubs(500, 14, 60, 9, 620),
    "v20_saddle": lambda: saddle(400, 10, 900, 600, 12),
}
# Nobody may tune the code to these. They are run at a phase's gate and not in between.
HELD_OUT = {"v08_nozzle_hillside", "v12_cone_knuckle", "v16_head_nozzle", "v17_manway"}


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    if pathlib.Path(__file__).resolve().parents[2] in [folder, *folder.parents]:
        sys.exit("the folder can't be in the repository")
    folder.mkdir(parents=True, exist_ok=True)
    lines, failed = [], 0
    for name in sys.argv[2:] or PARTS:
        part, volume = PARTS[name]()
        script = folder / f"{name}.geo"
        script.write_text("\n".join(part.lines + ["all[]=Volume{:};", 'Printf("solids %g", #all[]);', "m=0;",
                                                 'For k In {0:#all[]-1}', 'm+=Mass Volume{all[k]};', 'EndFor', 'Printf("volume %.12g", m);', f'Save "{folder / name}.step";', "Exit;"]))
        found = subprocess.run(["gmsh", "-", str(script), "-v", "5"], capture_output=True, text=True, cwd=folder)
        words = {line.split(":", 1)[-1].split()[0]: line.split()[-1] for line in found.stdout.splitlines() if "solids " in line or "volume " in line}
        mass = float(words.get("volume", "nan"))
        good = "Error" not in found.stdout and words.get("solids") == "1" and (folder / f"{name}.step").exists() and (volume is None or abs(mass / volume - 1) < 3e-4)
        failed += not good
        print(("made" if good else "FAILED"), name, words, volume if volume else "", "" if good else found.stdout[-1500:] + found.stderr[-500:])
        lines.append(f"{name} {mass!r} {volume!r} {'held-out' if name in HELD_OUT else 'open'}")
    if len(sys.argv) == 2:
        (folder / "list.txt").write_text("\n".join(lines) + "\n")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
