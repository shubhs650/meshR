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


def rings(profile):
    """The volume of a profile of straight lines that turns around the z axis"""
    total = 0.0
    for (a, low), (b, high) in zip(profile, profile[1:] + profile[:1]):
        total += (high - low) * (a * a + a * b + b * b) / 3
    return abs(math.pi * total)


def turned_part(profile):
    """A part of straight lines alone, turned"""
    part = Part()
    part.turned(profile)
    return part, rings(profile)


def reducer(large, small, wall, height, knuckle, flare, ends):
    """A reducer with a knuckle at its large end and a flare at the small one"""
    # The inside goes down the cone at an angle for which knuckle, cone and flare fit into the height
    low, high = 0.0, math.radians(80)
    for _ in range(80):
        middle = (low + high) / 2
        turn = (knuckle + flare + wall) * math.sin(middle)
        width = large - small - (knuckle + flare + wall) * (1 - math.cos(middle))
        low, high = (middle, high) if turn + width / math.tan(max(middle, 1e-9)) > height else (low, middle)
    way = (math.cos(low), math.sin(low))
    under, over = (large - knuckle, 0.0), (small + wall + flare, height)
    at = lambda centre, radius, sign: (centre[0] + sign * radius * way[0], centre[1] + sign * radius * way[1])
    part = Part()
    part.turned([(large, -ends), (large + wall, -ends), (large + wall, 0), ("arc", under), at(under, knuckle + wall, 1),
                 at(over, flare, -1), ("arc", over), (small + wall, height), (small + wall, height + ends), (small, height + ends), (small, height),
                 ("arc", over), at(over, flare + wall, -1), at(under, knuckle, 1), ("arc", under), (large, 0)])
    return part, None


def tube_sheet(radius, thick, hole, pitch, rows, rim):
    """A plate with holes for tubes in triangles, and a thinner rim to bolt it"""
    part = Part()
    plate = part.join(part.cylinder((0, 0, 0), (0, 0, thick), radius), part.cylinder((0, 0, 0), (0, 0, rim[1]), radius + rim[0]))
    places = [(pitch * (i + j / 2), pitch * j * math.sqrt(3) / 2) for i in range(-rows, rows + 1) for j in range(-rows, rows + 1) if abs(i + j) <= rows]
    part.cut(plate, *(part.cylinder((x, y, -1), (0, 0, thick + 2), hole) for x, y in places))
    return part, math.pi * (radius ** 2 * thick + ((radius + rim[0]) ** 2 - radius ** 2) * rim[1] - len(places) * hole ** 2 * thick)


def channel(radius, wall, length, plate):
    """The channel of a heat exchanger, with a plate across its middle"""
    part = Part()
    pipe = part.cut(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, 0), (0, 0, length), radius))
    across = part.common(part.box((-radius - wall / 2, -plate / 2, 0), (2 * radius + wall, plate, length)), part.cylinder((0, 0, 0), (0, 0, length), radius + wall / 2))
    part.join(pipe, across)
    h = plate / 2
    return part, tube_volume(radius, wall, length) + length * 2 * (h * math.sqrt(radius ** 2 - h * h) + radius ** 2 * math.asin(h / radius))


def welded_nozzle(radius, wall, length, bore, neck, out, inwards, weld):
    """A nozzle that reaches into the shell, with a weld as wide as high at the outside"""
    part = Part()
    outside = part.cylinder((0, 0, 0), (0, 0, length), radius + wall)
    pipe = part.cylinder((radius - inwards, 0, length / 2), (out - radius + inwards, 0, 0), bore + neck)
    # The weld is what a cone around the pipe has outside of the shell
    cone = part.solid("Cone({{}})={{{{{}}}}};".format(",".join(map(repr, (radius - 20, 0, length / 2, wall + weld + 20, 0, 0, bore + neck + weld + wall + 20, bore + neck)))))
    shell = part.cut(outside, part.cylinder((0, 0, 0), (0, 0, length), radius))
    cone = part.cut(cone, part.cylinder((0, 0, 0), (0, 0, length), radius + wall / 2))
    whole = part.join(shell, pipe, cone)
    part.cut(whole, part.cylinder((radius - inwards - 1, 0, length / 2), (out, 0, 0), bore))
    return part, None


def head_nozzles(diameter, wall, skirt, crown, knuckle, pipes):
    """A torispherical head with pipes along its axis: the place, bore, wall and end of each"""
    x = diameter / 2 - wall - knuckle
    inner = crown - knuckle
    z = -math.sqrt(inner ** 2 - x ** 2)
    way = (x / inner, -z / inner)
    at = lambda radius: (radius * way[0], z + radius * way[1])
    part = Part()
    head = part.turned([(x + knuckle, -skirt), (x + knuckle + wall, -skirt), (x + knuckle + wall, 0), ("arc", (x, 0)), at(crown + wall),
                        ("arc", (0, z)), (0, z + crown + wall), (0, z + crown), ("arc", (0, z)), at(crown), ("arc", (x, 0)), (x + knuckle, 0)])
    outside = [head]
    for aside, bore, neck, out in pipes:
        pipe = part.cylinder((aside, 0, 0), (0, 0, out), bore + neck)
        outside.append(part.cut(pipe, part.ball((0, 0, z), crown + wall / 2)))
    whole = part.join(*outside)
    part.cut(whole, *(part.cylinder((aside, 0, 0), (0, 0, out + 1), bore) for aside, bore, _, out in pipes))
    return part, None


def elbow(bore, wall, bend, ends, plate, thick, count, circle, hole):
    """A quarter bend between two straight pipes, one with a flat flange"""
    part = Part()
    def solid(radius, far):
        down = part.cylinder((0, 0, -ends - far), (0, 0, ends + far), radius)
        number = part.solid("Torus({{}})={{{{{}}}}};".format(",".join(map(repr, (0, 0, 0, bend, radius, math.pi / 2)))))
        part.lines.append(f"Rotate{{{{1,0,0}},{{0,0,0}},Pi/2}}{{Volume{{{number}}};}}")
        part.moved(number, (-bend, 0, 0))
        across = part.cylinder((-bend, 0, bend), (-ends - far, 0, 0), radius)
        return part.join(down, number, across)
    outside = solid(bore + wall, 0)
    disc = part.cylinder((0, 0, -ends), (0, 0, thick), plate)
    whole = part.join(outside, disc)
    part.cut(whole, solid(bore, 1), *bolts(part, count, circle, hole, -ends - 1, -ends + thick + 1))
    area = lambda radius: math.pi * radius ** 2
    return part, (area(bore + wall) - area(bore)) * (2 * ends + bend * math.pi / 2) + (area(plate) - area(bore + wall)) * thick - count * area(hole) * thick


def forged_nozzle(radius, wall, length, bore, hub, neck, out):
    """A nozzle whose thick hub narrows to the pipe, on a shell"""
    part = Part()
    shell = part.cylinder((0, 0, 0), (0, 0, length), radius + wall)
    start = (radius / 2, 0, length / 2)
    thick = part.cylinder(start, (radius / 2 + wall + hub[1], 0, 0), bore + hub[0])
    cone = part.solid("Cone({{}})={{{{{}}}}};".format(",".join(map(repr, (radius + wall + hub[1], 0, length / 2, hub[2], 0, 0, bore + hub[0], bore + neck)))))
    pipe = part.cylinder((radius + wall + hub[1] + hub[2], 0, length / 2), (out - radius - wall - hub[1] - hub[2], 0, 0), bore + neck)
    whole = part.join(shell, thick, cone, pipe)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder(start, (out, 0, 0), bore))
    return part, None


def bracket(radius, wall, length, plate, wide, high, deep):
    """A support bracket on a shell: a base plate and two ribs"""
    part = Part()
    shell = part.cylinder((0, 0, 0), (0, 0, length), radius + wall)
    low = length / 2 - high / 2
    base = part.box((radius / 2, -wide / 2, low), (radius / 2 + wall + deep, wide, plate))
    ribs = [part.box((radius / 2, y - plate / 2, low + plate), (radius / 2 + wall + deep - 10, plate, high)) for y in (-wide / 3, wide / 3)]
    whole = part.join(shell, base, *ribs)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((radius + wall + 0.6 * deep, 0, low - 1), (0, 0, plate + 2), wide / 12))
    return part, None


def jacket(radius, wall, length, low, high, gap, cover):
    """A shell with a jacket around it that slopes to it at both ends. What is between them is a cavity."""
    r = radius + wall
    outside = [(radius, 0), (r, 0), (r, low), (r + gap + cover, low + gap + cover), (r + gap + cover, high - gap - cover), (r, high), (r, length), (radius, length)]
    # As far from the slope as the cover is thick
    by = cover * math.sqrt(2)
    inside = [(r, low + by), (r + gap, low + by + gap), (r + gap, high - by - gap), (r, high - by)]
    part = Part()
    part.cut(part.turned(outside), part.turned(inside))
    return part, rings(outside) - rings(inside)


def weld_on(bore, wall, length, plate, thick, weld, count, circle, hole):
    """A flat flange on a pipe that ends within it, with a weld on either side"""
    part = Part()
    r, low = bore + wall, 12
    profile = [(bore, low), (r, low), (r + weld, low - weld), (r + weld, 0), (plate, 0), (plate, thick), (r + weld, thick), (r, thick + weld), (r, length), (bore, length)]
    body = part.turned(profile)
    part.cut(body, *bolts(part, count, circle, hole, -1, thick + 1))
    return part, rings(profile) - count * math.pi * hole ** 2 * thick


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


def in_steps(profile, count=4000):
    """A profile with arcs as one of straight lines alone, for its volume"""
    found = []
    for k, item in enumerate(profile):
        if not isinstance(item[0], str):
            found.append(item)
            continue
        kind, (x, z), *_ = item
        (a, b), (c, d) = profile[k - 1], profile[(k + 1) % len(profile)]
        assert kind == "arc" and abs(math.hypot(a - x, b - z) - math.hypot(c - x, d - z)) < 1e-9
        start, turn = math.atan2(b - z, a - x), math.atan2(d - z, c - x) - math.atan2(b - z, a - x)
        turn = (turn + math.pi) % TAU - math.pi
        found += [(x + math.hypot(a - x, b - z) * math.cos(start + turn * i / count), z + math.hypot(a - x, b - z) * math.sin(start + turn * i / count)) for i in range(1, count)]
    return found


def round_part(profile, holes=()):
    """A part of straight lines and arcs, turned, with bolt holes: the count, their circle and radius, and from where to where they go"""
    part = Part()
    body = part.turned(profile)
    volume = rings(in_steps(profile))
    if holes:
        count, circle, hole, low, high = holes
        part.cut(body, *bolts(part, count, circle, hole, low - 1, high + 1))
        volume -= count * math.pi * hole ** 2 * (high - low)
    return part, volume


def dished_cover(bore, plate, thick, crown, wall, holes):
    """A cover that is a piece of a ball, whose rim is welded into a ring with bolt holes"""
    low = 10.0
    centre = low - math.sqrt(crown ** 2 - bore ** 2)
    high = centre + math.sqrt((crown + wall) ** 2 - bore ** 2)
    profile = [(bore, 0), (plate, 0), (plate, thick), (bore, thick), (bore, high), ("arc", (0, centre)), (0, centre + crown + wall), (0, centre + crown), ("arc", (0, centre)), (bore, low)]
    return round_part(profile, (*holes, 0, thick))


def flared_joint(radius, wall, bend, out, flat):
    """An expansion joint of a shell that turns outwards, goes on as wide as `out`, and turns back again. All bends have the same radius on their hollow side."""
    first, second = (radius + wall + bend, 0), (radius + wall + bend + out, 2 * bend + wall)
    r, x, y = radius + wall, first[0], second[0]
    inside = [(radius, -200), (radius, 0), ("arc", first), (x, bend + wall), (y, bend + wall), ("arc", second), (y + bend, second[1])]
    outside = [(r, -200), (r, 0), ("arc", first), (x, bend), (y, bend), ("arc", second), (y + bend + wall, second[1])]
    middle = second[1] + flat / 2
    over = lambda at: (at[0], 2 * middle - at[1])
    above = lambda half: [("arc", over(item[1])) if item[0] == "arc" else over(item) for item in reversed(half)]
    return round_part(inside + above(inside) + (outside + above(outside))[::-1])


def mitred_bend(bore, wall, bend, pieces, ends):
    """A quarter bend of straight pieces of pipe, cut at the planes half way between them, with straight ends"""
    part = Part()
    step = math.pi / 2 / pieces
    long = 2 * bend * math.tan(step / 2)
    # The corners of the middle line in the plane of x and z, which starts at the origin along z
    ways = [(math.sin(k * step), math.cos(k * step)) for k in range(pieces + 1)]
    corners = [(0.0, 0.0)]
    for k, (x, z) in enumerate(ways):
        far = ends if k in (0, pieces) else long
        corners.append((corners[-1][0] + far * x, corners[-1][1] + far * z))

    def solid(radius, more):
        found = []
        for k, (x, z) in enumerate(ways):
            (a, c), (b, d) = corners[k], corners[k + 1]
            reach = 2 * radius
            piece = part.cylinder((a - reach * x, 0, c - reach * z), ((b - a) + 2 * reach * x, 0, (d - c) + 2 * reach * z), radius)
            # What is beyond each end's plane goes. At the two open ends it is square, and between two pieces it leans.
            for (u, w), turn, sign in ((corners[k], k * step - (step / 2 if k else 0), -1), (corners[k + 1], k * step + (step / 2 if k < pieces else 0), 1)):
                past = more if (k == 0 and sign < 0) or (k == pieces and sign > 0) else 0
                box = part.box((u - 4 * reach, -4 * reach, w + (past if sign > 0 else -past - 8 * reach)), (8 * reach, 8 * reach, 8 * reach))
                part.lines.append(f"Rotate{{{{0,1,0}},{{{u!r},0,{w!r}}},{turn!r}}}{{Volume{{{box}}};}}")
                piece = part.cut(piece, box)
            found.append(piece)
        return part.join(*found)
    part.cut(solid(bore + wall, 0), solid(bore, 1))
    return part, tube_volume(bore, wall, 2 * ends + (pieces - 1) * long)


def lug(radius, wall, length, pad, plate, wide, high, eye):
    """A lifting lug on a pad on a shell: a plate along the axis with a round top and a hole"""
    part = Part()
    middle, outer = length / 2, radius + wall
    tall = pad[2]
    under = part.common(part.cylinder((0, 0, middle - tall / 2), (0, 0, tall), outer + pad[1]), part.box((radius / 2, -pad[0] / 2, middle - tall / 2), (radius, pad[0], tall)))
    stand = part.box((radius + wall / 2, -plate / 2, middle - wide / 2), (wall / 2 + high, plate, wide))
    top = part.cylinder((outer + high, -plate / 2, middle), (0, plate, 0), wide / 2)
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), under, stand, top)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((outer + high, -plate, middle), (0, 2 * plate, 0), eye))
    return part, None


def long_hole(radius, wall, length, bore, straight, neck, out):
    """A hand hole whose neck is two half circles with straight sides between them, along the shell"""
    part = Part()
    def solid(r, far):
        ends = [part.cylinder((0, 0, length / 2 + z), (far, 0, 0), r) for z in (-straight / 2, straight / 2)]
        return part.join(*ends, part.box((0, -r, length / 2 - straight / 2), (far, 2 * r, straight)))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), solid(bore + neck, out))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), solid(bore, out + 1))
    return part, None


def baffle(radius, thick, cut, hole, pitch, rods):
    """A baffle of an exchanger: a disc without a segment, with holes for the tubes and four larger ones for the rods between baffles"""
    part = Part()
    disc = part.cut(part.cylinder((0, 0, 0), (0, 0, thick), radius), part.box((cut, -2 * radius, -1), (2 * radius, 4 * radius, thick + 2)))
    count = int(radius / pitch) + 1
    at = [(pitch * (i + (j % 2) / 2), pitch * j * math.sqrt(3) / 2) for i in range(-count, count + 1) for j in range(-count, count + 1)]
    around = [(0.86 * radius * math.cos(a), 0.86 * radius * math.sin(a)) for a in map(math.radians, (75, 135, 225, 285))]
    free = [(x, y) for x, y in at if math.hypot(x, y) < radius - 2 * hole and x < cut - 2 * hole and all(math.dist((x, y), rod) > rods + 2 * hole for rod in around)]
    part.cut(disc, *(part.cylinder((x, y, -1), (0, 0, thick + 2), hole) for x, y in free), *(part.cylinder((x, y, -1), (0, 0, thick + 2), rods) for x, y in around))
    lost = radius ** 2 * math.acos(cut / radius) - cut * math.sqrt(radius ** 2 - cut ** 2)
    return part, thick * (math.pi * radius ** 2 - lost - len(free) * math.pi * hole ** 2 - 4 * math.pi * rods ** 2)


def leaning_head_nozzle(radius, wall, skirt, bore, neck, out, aside, lean):
    """A nozzle that stands square on a 2:1 head, away from its axis"""
    part = Part()
    head = part.turned(ellipse_head(radius, wall, skirt))
    height = math.sqrt(radius ** 2 - aside ** 2) / 2
    way = (math.sin(lean), 0, math.cos(lean))
    start = tuple(p - 80 * w for p, w in zip((aside, 0, height), way))
    pipe = part.cylinder(start, tuple((out + 80) * w for w in way), bore + neck)
    inside = part.turned([(0, -skirt), (radius, -skirt), (radius, 0), ("ellipse", (0, 0), (radius, 0)), (0, radius / 2)])
    whole = part.join(head, part.cut(pipe, inside))
    part.cut(whole, part.cylinder(start, tuple((out + 81) * w for w in way), bore))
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
    "v21_shell_rings": lambda: turned_part([(500, 0), (512, 0), (512, 300), (572, 300), (572, 316), (512, 316), (512, 900), (572, 900), (572, 916), (512, 916),
                                            (512, 1200), (500, 1200)]),
    "v22_shell_taper": lambda: turned_part([(500, 0), (530, 0), (530, 300), (512, 354), (512, 800), (500, 800)]),
    "v23_reducer": lambda: reducer(400, 200, 10, 350, 60, 40, 100),
    "v24_tube_sheet": lambda: tube_sheet(200, 60, 9.6, 32, 4, (70, 30)),
    "v25_channel": lambda: channel(250, 10, 400, 12),
    "v26_nozzle_welded": lambda: welded_nozzle(300, 12, 700, 70, 9, 460, 40, 10),
    "v27_head_two_nozzles": lambda: head_nozzles(1000, 14, 40, 1000, 100, [(0, 90, 10, 280), (260, 40, 6, 240)]),
    "v28_elbow_flange": lambda: elbow(100, 8, 300, 150, 170, 22, 8, 140, 11),
    "v29_nozzle_forged": lambda: forged_nozzle(500, 25, 900, 80, (45, 60, 60), 12, 760),
    "v30_flat_end": lambda: turned_part([(40, 0), (330, 0), (330, 200), (290, 260), (290, 500), (250, 500), (250, 80), (40, 80)]),
    "v31_jacket": lambda: jacket(400, 10, 760, 100, 640, 40, 8),
    "v32_support_bracket": lambda: bracket(400, 12, 700, 16, 200, 220, 160),
    "v33_two_close_nozzles": lambda: vessel(300, 12, 900, [(60, 8, 460, 380, 0.0), (60, 8, 460, 560, 0.0)]),
    "v34_slip_on_flange": lambda: weld_on(100, 8, 300, 170, 24, 9, 8, 140, 11),
    "v35_trunnion": lambda: nozzle(400, 12, 900, 90, 12, 700, pad=(60, 12), turn=0.4),
    "v36_thick_cylinder": lambda: turned_part([(300, 0), (450, 0), (450, 120), (420, 150), (420, 800), (300, 800), (300, 420), (290, 410), (290, 300), (300, 290)]),
    "v37_half_ball_taper": lambda: round_part([(600, -250), (630, -250), (630, -42), (616, 0), ("arc", (0, 0)), (0, 616), (0, 600), ("arc", (0, 0)), (600, 0)]),
    "v38_dished_cover": lambda: dished_cover(300, 380, 50, 480, 14, (16, 345, 13)),
    "v39_flange_ring_groove": lambda: round_part([(80, -8), (107, -8), (110, 0), (118, 0), (121, -8), (150, -8), (150, 0), (185, 0), (185, 40), (122, 40), (95, 110), (95, 130), (80, 130)],
                                                 (8, 165, 14, 0, 40)),
    "v40_flared_joint": lambda: flared_joint(400, 12, 36, 60, 90),
    "v41_mitred_bend": lambda: mitred_bend(150, 10, 450, 3, 260),
    "v42_lifting_lug": lambda: lug(500, 14, 700, (160, 12, 260), 25, 120, 110, 22),
    "v43_hand_hole": lambda: long_hole(400, 14, 800, 60, 100, 16, 520),
    "v44_baffle": lambda: baffle(290, 12, 140, 12.8, 34, 8),
    "v45_forged_skirt_ring": lambda: round_part([(470, 0), (500, 0), (500, 150), ("arc", (515, 150)), (515, 165), ("arc", (515, 150)), (530, 150), (530, 40), (560, 40), (560, 330), (540, 400), (530, 400), (530, 260),
                                                 ("arc", (470, 260)), (470, 200)]),
    "v46_leaning_head_nozzle": lambda: leaning_head_nozzle(600, 14, 50, 75, 10, 230, 330, math.atan2(330, 4 * math.sqrt(600 ** 2 - 330 ** 2) / 2)),
}
# Nobody may tune the code to these. They are run at a phase's gate and not in between.
HELD_OUT = {"v08_nozzle_hillside", "v12_cone_knuckle", "v16_head_nozzle", "v17_manway",
            "v23_reducer", "v26_nozzle_welded", "v29_nozzle_forged", "v32_support_bracket", "v35_trunnion",
            "v37_half_ball_taper", "v38_dished_cover", "v39_flange_ring_groove", "v40_flared_joint", "v41_mitred_bend", "v42_lifting_lug", "v43_hand_hole", "v44_baffle", "v45_forged_skirt_ring",
            "v46_leaning_head_nozzle"}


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
