#!/usr/bin/env python3
"""Makes vessels to mesh as shells and steel frames to mesh as beams, as STEP files, with the CAD kernel of Gmsh as a separate program.

usage: thin_parts.py FOLDER [NAME...]. The folder can't be in the repository. For each part it writes NAME.step, and it writes list.json with
what is known of each: the walls of its shells, the profiles and lines of its members, and whether nobody may tune the code to it. Lengths are
in millimetres. Members end where they meet others, as they do in a workshop drawing.
"""

import json
import math
import pathlib
import subprocess
import sys

from vessel_parts import Part, ellipse_head

TAU = 2 * math.pi


def minus(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    size = math.sqrt(dot(a, a))
    return tuple(x / size for x in a)


# Sections: loops of corners, each with the radius of its rounding, all counterclockwise, since Gmsh turns holes around itself. The first loop
# is the outside. Pipes are ("pipe", radius, wall).

def h_section(h, b, tf, tw, r):
    half = [((b / 2, -h / 2), 0), ((b / 2, tf - h / 2), 0), ((tw / 2, tf - h / 2), r), ((tw / 2, h / 2 - tf), r), ((b / 2, h / 2 - tf), 0), ((b / 2, h / 2), 0)]
    return {"loops": [half + [((-x, y), r) for (x, y), r in reversed(half)]], "name": "i", "sizes": [h, b, b, tf, tf, tw]}


def box_section(w, h, t, r):
    def ring(w, h, r):
        return [((-w / 2, -h / 2), r), ((w / 2, -h / 2), r), ((w / 2, h / 2), r), ((-w / 2, h / 2), r)]
    return {"loops": [ring(w, h, r), ring(w - 2 * t, h - 2 * t, max(r - t, 0))], "name": "box", "sizes": sorted([w, h]) + [t]}


def pipe_section(radius, wall):
    return {"pipe": (radius, wall), "name": "pipe", "sizes": [radius, wall]}


def channel_section(h, b, tf, tw, r):
    """The web's outside is at x = 0."""
    corners = [((0, 0), 0), ((b, 0), 0), ((b, tf), 0), ((tw, tf), r), ((tw, h - tf), r), ((b, h - tf), 0), ((b, h), 0), ((0, h), 0)]
    return {"loops": [[((x, y - h / 2), r) for (x, y), r in corners]], "name": "path", "sizes": [tf, tw, tf]}


def angle_section(a, b, t, r):
    corners = [((0, 0), 0), ((b, 0), 0), ((b, t), 0), ((t, t), r), ((t, a), 0), ((0, a), 0)]
    return {"loops": [corners], "name": "path", "sizes": [t, t]}


class Frame(Part):
    def __init__(self):
        super().__init__()
        self.members = []

    def space(self, at):
        number = self.number()
        self.lines.append("Point({})={{{!r},{!r},{!r}}};".format(number, *at))
        return number

    def bar(self, section, start, end, up):
        """A solid from one point to another, with the section's y towards `up`"""
        along = unit(minus(end, start))
        y = unit(minus(up, tuple(dot(up, along) * w for w in along)))
        x = cross(y, along)
        way = minus(end, start)
        if "pipe" in section:
            radius, wall = section["pipe"]
            solid = self.cut(self.cylinder(start, way, radius), self.cylinder(start, way, radius - wall))
            return solid
        if "rod" in section:
            return self.cylinder(start, way, section["rod"])
        self.last = (self.last // 1000 + 1) * 1000
        at = lambda p: tuple(s + p[0] * a + p[1] * b for s, a, b in zip(start, x, y))
        rings = []
        for corners in section["loops"]:
            count = len(corners)
            places = []
            for k, (corner, radius) in enumerate(corners):
                if not radius:
                    places.append((self.space(at(corner)),) * 2 + (None,))
                    continue
                a = unit((*minus(corners[k - 1][0], corner), 0))
                b = unit((*minus(corners[(k + 1) % count][0], corner), 0))
                # All corners are right ones.
                move = lambda *ways: at([c + radius * sum(w[i] for w in ways) for i, c in enumerate(corner)])
                places.append((self.space(move(a)), self.space(move(b)), self.space(move(a, b))))
            curves = []
            for k in range(count):
                a, b, centre = places[k]
                if centre:
                    curves.append(self.number())
                    self.lines.append(f"Circle({curves[-1]})={{{a},{centre},{b}}};")
                curves.append(self.number())
                self.lines.append(f"Line({curves[-1]})={{{b},{places[(k + 1) % count][0]}}};")
            rings.append(self.number())
            self.lines.append(f"Curve Loop({rings[-1]})={{{','.join(map(str, curves))}}};")
        plane, whole = self.number(), self.number()
        self.lines.append(f"Plane Surface({plane})={{{','.join(map(str, rings))}}};")
        self.lines.append("t{}[]=Extrude{{{!r},{!r},{!r}}}{{Surface{{{}}};}};".format(whole, *way, plane))
        self.lines.append(f"v{whole}=t{whole}[1];Recursive Delete{{Surface{{{plane}}};}}")
        return f"v{whole}"

    def member(self, section, start, end, up, line, less=()):
        """Adds a member, without the solids in `less`. Its line should go from one point of `line` to the other, and `up` is where its height goes."""
        solid = self.bar(section, start, end, up)
        if less:
            solid = self.cut(solid, *less)
        self.members.append({"profile": section["name"], "sizes": section["sizes"], "line": line, "up": up})
        return solid

    def block(self, low, high):
        return self.box(low, minus(high, low))


X, Y, Z = (1, 0, 0), (0, 1, 0), (0, 0, 1)
HEB200, HEB160 = h_section(200, 200, 15, 9, 18), h_section(160, 160, 13, 8, 15)
IPE300, IPE200, IPE160 = h_section(300, 150, 10.7, 7.1, 15), h_section(200, 100, 8.5, 5.6, 12), h_section(160, 82, 7.4, 5, 9)
UPE200, UPE120 = channel_section(200, 80, 11, 6, 13), channel_section(120, 60, 8, 5, 12)


def portal():
    """Two columns and a rafter, whose top is flush with theirs"""
    part = Frame()
    for x in (0, 6000):
        part.member(HEB200, (x, 0, 0), (x, 0, 4000), X, [(x, 0, 0), (x, 0, 3850)])
    part.member(IPE300, (100, 0, 3850), (5900, 0, 3850), Z, [(0, 0, 3850), (6000, 0, 3850)])
    return part


def support(part=None, half=600.0, high=2500.0, low=300.0):
    """Four legs, a ring of beams between their tops, and pipes across two opposite bays"""
    part = part or Frame()
    legs = [(-half, -half), (half, -half), (half, half), (-half, half)]
    level = high - 100
    for x, y in legs:
        part.member(HEB160, (x, y, 0), (x, y, high), X, [(x, y, 0), (x, y, level)])
    for sign in (-1, 1):
        # To the legs' flanges along x, and to their webs along y
        part.member(IPE200, (-half + 80, sign * half, level), (half - 80, sign * half, level), Z, [(-half, sign * half, level), (half, sign * half, level)])
        part.member(IPE160, (sign * half, -half + 4, level), (sign * half, half - 4, level), Z,
                    [(sign * half, -half, level), (sign * half, half, level)],
                    [part.block((sign * half - 81, y - 80, level - 101), (sign * half - 65, y + 80, level + 101)) for y in (-half, half)]
                    + [part.block((sign * half + 65, y - 80, level - 101), (sign * half + 81, y + 80, level + 101)) for y in (-half, half)])
    for sign in (-1, 1):
        a, b = (-half, sign * half, low), (half, sign * half, level - 200)
        part.member(pipe_section(30.15, 4), a, b, Z, [a, b],
                    [part.block((x - 80, sign * half - 81, 0), (x + 80, sign * half + 81, high)) for x in (-half, half)])
    return part


def truss():
    """Two chords of square tubes with posts and diagonals between them, whose lines all meet"""
    part = Frame()
    chord, web = box_section(100, 100, 5, 7.5), box_section(60, 60, 4, 6)
    long, high, bays = 6000, 1000, 4
    chords = lambda: [part.block((-100, -51, z - 50), (long + 100, 51, z + 50)) for z in (0, high)]
    for z in (0, high):
        part.member(chord, (0, 0, z), (long, 0, z), Z, [(0, 0, z), (long, 0, z)])
    step = long / bays
    for k in range(bays):
        x = k * step
        part.member(web, (x + step / 2, 0, 0), (x + step / 2, 0, high), X, [(x + step / 2, 0, 0), (x + step / 2, 0, high)], chords())
        a, b = (x + 200, 0, 0), (x + step / 2, 0, high)
        part.member(web, a, b, Y, [a, b], chords())
    return part


def platform():
    """Channels back to back with their beams, planks of angles on top of them, and one that ends beside its beam"""
    part = Frame()
    for y in (0, 1500):
        part.member(IPE200, (0, y, 0), (4000, y, 0), Z, [(0, y, 0), (4000, y, 0)])
    # Between the beams' webs, with the flanges notched. A channel's line is not in its web.
    for k in range(3):
        x = 500 + 1500 * k
        part.member(UPE120, (x, 2.8, 0), (x, 1497.2, 0), Z, None, [])
    for k in range(5):
        x = 300 + 800 * k
        # The angle stands on the beams with one leg.
        part.member(angle_section(80, 80, 8, 10), (x, -200, 100), (x, 1700, 100), Z, None)
    return part


def rack():
    """Three frames of two levels with beams along them, and pipes across the last bay"""
    part = Frame()
    wide, step, levels = 3000, 4000, (2500, 4200)
    top = 4350
    for k in range(3):
        for y in (0, wide):
            part.member(HEB200, (k * step, y, 0), (k * step, y, top), Y, [(k * step, y, 0), (k * step, y, levels[1])])
        for z in levels:
            part.member(IPE300, (k * step, 100, z), (k * step, wide - 100, z), Z, [(k * step, 0, z), (k * step, wide, z)])
    for k in range(2):
        for y in (0, wide):
            for z in levels:
                # Its flanges are cut away where those of the columns are.
                notches = [part.block((x - 100, y - 101, z - 121), (x + 100, y + 101, z - 60)) for x in (k * step, (k + 1) * step)] \
                    + [part.block((x - 100, y - 101, z + 60), (x + 100, y + 101, z + 121)) for x in (k * step, (k + 1) * step)]
                part.member(IPE160, (k * step + 4.5, y, z), ((k + 1) * step - 4.5, y, z), Z, [(k * step, y, z), ((k + 1) * step, y, z)], notches)
    for y in (0, wide):
        a, b = (step, y, 400), (2 * step, y, levels[0] - 300)
        part.member(pipe_section(44.45, 5), a, b, Z, [a, b], [part.block((x - 100, y - 100, 0), (x + 100, y + 100, top)) for x in (step, 2 * step)])
    return part


def pipe_frame():
    """Legs of pipe that lean outwards, with rings of pipe between them that are cut round"""
    part = Frame()
    legs, foot, head, high = 4, 900.0, 500.0, 2400.0
    at = lambda k, z: tuple((foot + (head - foot) * z / high) * w for w in (math.cos(TAU * k / legs), math.sin(TAU * k / legs))) + (z,)
    solid = lambda k: part.cylinder(at(k, 0), minus(at(k, high), at(k, 0)), 84.15)
    for k in range(legs):
        part.member(pipe_section(84.15, 7.1), at(k, 0), at(k, high), X, [at(k, 0), at(k, high)])
    for z in (800.0, 1900.0):
        for k in range(legs):
            a, b = at(k, z), at((k + 1) % legs, z)
            part.member(pipe_section(38, 4), a, b, Z, [a, b], [solid(k), solid((k + 1) % legs)])
    return part


def around(radius, wall, length, low, high, nozzles, others=lambda part: [], part=None):
    """A vessel along z between two profiles of heads, which are lists of corners from the axis to the shell and from there to the axis.
    A nozzle is its start, its way, its bore, its wall, and maybe the width and the thickness of a pad on the shell."""
    part = part or Part()
    pipes, bores = [], []
    for start, way, bore, neck, *pad in nozzles:
        pipes.append(part.cylinder(start, way, bore + neck))
        bores.append(part.cylinder(start, way, bore))
        if pad:
            width, thick = pad
            pipes.append(part.common(part.cylinder((0, 0, 0), (0, 0, length), radius + wall + thick), part.cylinder(start, way, bore + neck + width)))
    outside, hollow = [part.turned(low(by) + high(by)) for by in (1, 0)]
    whole = part.join(outside, *pipes, *others(part))
    return part, part.cut(whole, hollow, *bores)


def elliptic(radius, wall, z, side, thin=None):
    """A 2:1 head with its inside flush with the shell's, below or above it"""
    thin = thin or wall

    def profile(is_out):
        a, b = radius + (thin if is_out else 0), radius / 2 + (thin if is_out else 0)
        shell = radius + (wall if is_out else 0)
        curve = [("ellipse", (0, z), (a, z))]
        ends = [] if a == shell else [(shell, z)]
        return [(0, z - b)] + curve + [(a, z)] + ends if side < 0 else ends + [(a, z)] + curve + [(0, z + b)]
    return profile


def column(part=None, base=0.0):
    """A vessel that stands on a skirt with a base ring, with a reinforced nozzle, two others, and one in its upper head"""
    radius, wall, length = 400.0, 10.0, 1500.0
    skirt, far = 8.0, 450.0
    z = base + far
    nozzles = [((0, 0, z + 500), (560 * math.cos(0.4), 560 * math.sin(0.4), 0), 100.0, 8.0, 60.0, 10.0), ((0, 0, z + 1000), (0, 540, 0), 50.0, 6.0),
               ((0, 0, z + 1200), (-380, -380, 0), 40.0, 5.0), ((0, 0, z + length + 100), (0, 0, 260), 75.0, 8.0)]

    def feet(part):
        outer = radius + wall
        return [part.cut(part.cylinder((0, 0, base), (0, 0, far), outer), part.cylinder((0, 0, base), (0, 0, far), outer - skirt)),
                part.cut(part.cylinder((0, 0, base), (0, 0, 20), outer + 60), part.cylinder((0, 0, base), (0, 0, 20), outer - 60))]
    part, body = moved_vessel(radius, wall, length, z, nozzles, part)
    # The kernel can't add the skirt to a vessel that isn't hollow yet.
    part.join(body, *feet(part))
    return part, {"walls": [5, 6, 8, 10, 20]}


def moved_vessel(radius, wall, length, z, nozzles, part):
    """A vessel whose lower tangent line is at a height. Pads need a shell to lie on, which `around` has at 0."""
    part = part or Part()
    pads = [nozzle for nozzle in nozzles if len(nozzle) > 4]

    def more(part):
        found = []
        for start, way, bore, neck, width, thick in pads:
            found.append(part.common(part.cylinder((0, 0, z), (0, 0, length), radius + wall + thick), part.cylinder(start, way, bore + neck + width)))
        return found
    return around(radius, wall, length, elliptic(radius, wall, z, -1), elliptic(radius, wall, z + length, 1), [nozzle[:4] for nozzle in nozzles], more, part=part)


def drum():
    """A lying vessel on two saddles with thinner heads, and nozzles above and below"""
    radius, wall, length = 500.0, 12.0, 2400.0
    # It lies along z, and down is -x.
    outer, plate, wide, height = radius + wall, 10.0, 1.6 * radius, 750.0

    def saddles(part):
        found = []
        for z in (450.0, length - 450):
            found.append(part.common(part.cylinder((0, 0, z - 75), (0, 0, 150), outer + plate), part.box((-2 * radius, -wide / 2, z - 75), (2 * radius, wide, 150))))
            found.append(part.box((-height, -wide / 2, z - plate / 2), (height, wide, plate)))
            found += [part.box((-height, y - plate / 2, z - 60), (height, plate, 120)) for y in (-0.55 * radius, 0.0, 0.55 * radius)]
            found.append(part.box((-height - 15, -wide / 2 - 30, z - 90), (15, wide + 60, 180)))
        return found
    nozzles = [((0, 0, 1200), (700, 0, 0), 150.0, 10.0), ((0, 0, 800), (640, 0, 0), 40.0, 5.0), ((0, 0, 1200), (-640, 0, 0), 30.0, 5.0),
               ((150, 0, length + 100), (0, 0, 280), 50.0, 6.0)]
    # A plate of 10 lies between the saddles and the shell of 12.
    part, _ = around(radius, wall, length, elliptic(radius, wall, 0, -1, 9.0), elliptic(radius, wall, length, 1, 9.0), nozzles, saddles)
    return part, {"walls": [5, 6, 9, 10, 12, 15, 22]}


def stepped_column():
    """Two shells of different width with a cone between them, a closed lower end, and a nozzle in each part"""
    small, large, wall, cone = 300.0, 500.0, 10.0, 400.0
    slope = math.atan((large - small) / cone)
    by = wall * math.tan(slope / 2)

    def low(is_out):
        a, b = (large + wall, large / 2 + wall) if is_out else (large, large / 2)
        return [(0, -b), ("ellipse", (0, 0), (a, 0)), (a, 0), (a, 1000 + (by if is_out else 0))]

    def high(is_out):
        a, b = (small + wall, small / 2 + wall) if is_out else (small, small / 2)
        return [(a, 1000 + cone + (by if is_out else 0)), (a, 2200), ("ellipse", (0, 2200), (a, 2200)), (0, 2200 + b)]
    nozzles = [((0, 0, 500), (0, 660, 0), 125.0, 9.0), ((0, 0, 1800), (430, 0, 0), 60.0, 7.0), ((0, 0, 1800), (-300, 300, 0), 25.0, 4.0)]
    part, _ = around(large, wall, 0, low, high, nozzles)
    return part, {"walls": [4, 7, 9, 10]}


def silo():
    """A shell with a roof and a hopper that are cones, a pipe under the hopper, and a manhole"""
    radius, wall, outlet, length = 900.0, 8.0, 100.0, 1600.0
    low_turn, high_turn = math.radians(45), math.radians(65)
    drop = (radius - outlet) / math.tan(low_turn)
    by, small_by, roof_by = (wall * math.tan(turn / 2) for turn in (low_turn, low_turn, high_turn))

    def low(is_out):
        t = wall if is_out else 0
        return [(0, -drop - 200), (outlet + t, -drop - 200), (outlet + t, -drop - (small_by if is_out else 0)), (radius + t, -by if is_out else 0)]

    def high(is_out):
        t = wall if is_out else 0
        rim = length + (roof_by if is_out else 0)
        return [(radius + t, rim), (0, rim + (radius + t) / math.tan(high_turn))]
    part, _ = around(radius, wall, length, low, high, [((0, 0, 700), (1150, 0, 0), 250.0, 6.0)])
    return part, {"walls": [6, 8]}


def ringed_vessel():
    """A vessel for vacuum: rings around its shell, half balls as heads, a nozzle between two rings and one in a head"""
    radius, wall, length = 500.0, 10.0, 2000.0

    def ball(z, side):
        def profile(is_out):
            a = radius + (wall if is_out else 0)
            ends = [("arc", (0, z)), (a, z)]
            return [(0, z - a)] + ends if side < 0 else ends[::-1] + [(0, z + a)]
        return profile

    def rings(part):
        return [part.cylinder((0, 0, z), (0, 0, 8), radius + wall + 60) for z in (300, 750, 1250, 1700)]
    nozzles = [((0, 0, 1000), (0, 680, 0), 80.0, 7.0), ((150, 0, length + 200), (0, 0, 420), 40.0, 5.0)]
    part, _ = around(radius, wall, length, ball(0, -1), ball(length, 1), nozzles, rings)
    return part, {"walls": [5, 7, 8, 10]}


def ladder():
    """Two flat tubes with rods between them"""
    part = Frame()
    side = box_section(30, 60, 3, 4.5)
    for y in (-215, 215):
        part.member(side, (0, y, 0), (0, y, 3000), X, [(0, y, 0), (0, y, 3000)])
    for k in range(10):
        z = 150 + 300 * k
        part.member({"rod": 10, "name": "circle", "sizes": [10]}, (0, -200, z), (0, 200, z), Z, [(0, -215, z), (0, 215, z)])
    return part


def flush_floor():
    """Four columns, two deep beams between them, and joists between those whose tops are level with theirs, so that their middles are higher"""
    part = Frame()
    long, wide, top = 5000, 3000, 3500
    for x in (0, long):
        for y in (0, wide):
            part.member(HEB160, (x, y, 0), (x, y, top), X, [(x, y, 0), (x, y, top - 150)])
    for y in (0, wide):
        part.member(IPE300, (80, y, top - 150), (long - 80, y, top - 150), Z, [(0, y, top - 150), (long, y, top - 150)])
    for k in range(4):
        x = 1000 + 1000 * k
        notches = [part.block((x - 60, y - 76, top - 30), (x + 60, y + 76, top + 5)) for y in (0, wide)]
        part.member(IPE200, (x, 3.55, top - 100), (x, wide - 3.55, top - 100), Z, None, notches)
    return part


def on_frame():
    """The gate of phase 3: the standing vessel on the support, in one file"""
    part = support(Frame(), half=600.0, high=2500.0)
    _, known = column(part, base=2500.0)
    return part, known


def frame_of(build):
    part = build()
    return part, {}


PARTS = {
    "t01_column": column,
    "t02_drum": drum,
    "t03_stepped_column": stepped_column,
    "f01_portal": lambda: frame_of(portal),
    "f02_support": lambda: frame_of(support),
    "f03_truss": lambda: frame_of(truss),
    "f04_platform": lambda: frame_of(platform),
    "f05_rack": lambda: frame_of(rack),
    "f06_pipe_frame": lambda: frame_of(pipe_frame),
    "g01_vessel_on_frame": on_frame,
    "t04_silo": silo,
    "t05_ringed_vessel": ringed_vessel,
    "f07_ladder": lambda: frame_of(ladder),
    "f08_flush_floor": lambda: frame_of(flush_floor),
}
# Nobody may tune the code to these. They are run at a phase's gate and not in between.
HELD_OUT = {"t02_drum", "t03_stepped_column", "f05_rack", "f06_pipe_frame", "t04_silo", "t05_ringed_vessel", "f07_ladder", "f08_flush_floor"}


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    if pathlib.Path(__file__).resolve().parents[2] in [folder, *folder.parents]:
        sys.exit("the folder can't be in the repository")
    folder.mkdir(parents=True, exist_ok=True)
    listed, failed = {}, 0
    for name in sys.argv[2:] or PARTS:
        part, known = PARTS[name]()
        members = getattr(part, "members", [])
        script = folder / f"{name}.geo"
        script.write_text("\n".join(part.lines + ["all[]=Volume{:};", 'Printf("solids %g", #all[]);', f'Save "{folder / name}.step";', "Exit;"]))
        found = subprocess.run(["gmsh", "-", str(script), "-v", "5"], capture_output=True, text=True, cwd=folder)
        words = [int(float(line.split()[-1])) for line in found.stdout.splitlines() if "solids " in line]
        solids = len(members) + ("walls" in known)
        good = "Error" not in found.stdout and words == [solids] and (folder / f"{name}.step").exists()
        failed += not good
        print("made" if good else "FAILED", name, words, "solids of", solids, "" if good else found.stdout[-1500:] + found.stderr[-500:])
        listed[name] = {"held_out": name in HELD_OUT, "members": members, "solids": solids, **known}
    if len(sys.argv) == 2:
        (folder / "list.json").write_text(json.dumps(listed, indent=1) + "\n")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
