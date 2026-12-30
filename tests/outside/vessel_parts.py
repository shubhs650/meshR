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

    def cone(self, start, axis, low, high):
        return self.solid("Cone({{}})={{{{{}}}}};".format(",".join(map(repr, (*start, *axis, low, high)))))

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

    def rotated(self, solid, angle):
        """Turned around the z axis"""
        self.lines.append(f"Rotate{{{{0,0,1}},{{0,0,0}},{angle!r}}}{{Volume{{{solid}}};}}")
        return solid

    def extruded(self, corners, by):
        """A flat outline with straight sides, moved along a line"""
        self.last = (self.last // 1000 + 1) * 1000
        points, sides = [], []
        for corner in corners:
            points.append(self.number())
            self.lines.append(f"Point({points[-1]})={{{','.join(map(repr, corner))}}};")
        for a, b in zip(points, points[1:] + points[:1]):
            sides.append(self.number())
            self.lines.append(f"Line({sides[-1]})={{{a},{b}}};")
        whole = self.number()
        self.lines.append(f"Curve Loop({whole})={{{','.join(map(str, sides))}}};Plane Surface({whole})={{{whole}}};")
        self.lines.append(f"t{whole}[]=Extrude{{{','.join(map(repr, by))}}}{{Surface{{{whole}}};}};v{whole}=t{whole}[1];Recursive Delete{{Surface{{{whole}}};}}")
        return f"v{whole}"


def around(count, start=0.0):
    """Angles with the same distance all around, from the first one on"""
    return [start + k * TAU / count for k in range(count)]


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


def outlet_flange(radius, wall, length, turn):
    """A nozzle with a flange and bolt holes on a round pad"""
    part = Part()
    middle, outer = length / 2, radius + wall
    way = (math.cos(turn), math.sin(turn))
    def pipe(low, high, r, y=0.0, z=0.0):
        return part.cylinder((low * way[0] - y * way[1], low * way[1] + y * way[0], middle + z), ((high - low) * way[0], (high - low) * way[1], 0), r)
    pad = part.common(part.cylinder((0, 0, 0), (0, 0, length), outer + 12), pipe(0, outer + 100, 170))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), pipe(0, radius + 200, 94), pad, pipe(radius + 170, radius + 200, 155))
    holes = [pipe(radius + 160, radius + 210, 11, 130 * math.cos(a), 130 * math.sin(a)) for a in around(8, math.pi / 8)]
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), pipe(0, radius + 210, 84), *holes)
    return part, None


def skirt_chairs(radius, wall, height):
    """The foot of a skirt with eight anchor chairs of two ribs and a plate each"""
    part = Part()
    parts = [part.cylinder((0, 0, 0), (0, 0, height), radius + wall), part.cylinder((0, 0, 0), (0, 0, 25), radius + 130)]
    for a in around(8):
        parts += [part.rotated(part.box((radius + wall / 2, side - 6, 25), (100, 12, 200)), a) for side in (-60, 60)]
        parts.append(part.rotated(part.box((radius + wall / 2, -80, 225), (100, 160, 20)), a))
    holes = [part.cylinder(((radius + 75) * math.cos(a), (radius + 75) * math.sin(a), -1), (0, 0, 300), 18) for a in around(8)]
    part.cut(part.join(*parts), part.cylinder((0, 0, 0), (0, 0, height), radius), *holes)
    return part, None


def half_pipe_ring():
    """A shell with half a pipe around it, for heating"""
    part = Part()
    middle = ("arc", (512, 200))
    out = part.turned([(500, 0), (512, 0), (512, 150), middle, (562, 200), middle, (512, 250), (512, 600), (500, 600)])
    part.cut(out, part.turned([(512, 156), middle, (556, 200), middle, (512, 244)]))
    return part, None


def cone_nozzle(radius, wall, angle, height):
    """A nozzle square to the side of a cone"""
    part = Part()
    lost, high = math.tan(angle), height / 2
    at = radius - high * lost
    way = (math.cos(angle), 0, math.sin(angle))
    start = (at - 150 * way[0], 0, high - 150 * way[2])
    def cone(off):
        return part.cone((0, 0, 0), (0, 0, height), radius + off, radius - height * lost + off)
    whole = part.join(cone(wall / math.cos(angle)), part.cylinder(start, tuple(400 * w for w in way), 70))
    part.cut(whole, cone(0), part.cylinder(start, tuple(500 * w for w in way), 62))
    return part, None


def header_box():
    """The header of an air cooler: a box with tube holes in one side, plug holes in the other and a nozzle"""
    part = Part()
    at = [(45 + 62 * k, 45 + 70 * j) for k in range(6) for j in range(2)]
    whole = part.join(part.box((0, 0, 0), (400, 120, 160)), part.cylinder((200, 60, 150), (0, 0, 110), 45))
    part.cut(whole, part.box((15, 12, 20), (370, 96, 120)), part.cylinder((200, 60, 100), (0, 0, 200), 38), *[part.cylinder((x, -1, z), (0, 14, 0), 12.7) for x, z in at],
             *[part.cylinder((x, 107, z), (0, 14, 0), 14) for x, z in at])
    return part, None


def ring_gussets(radius, wall, length):
    """A T ring around a shell with six gussets under it"""
    part = Part()
    outer = radius + wall
    rim = part.cut(part.cylinder((0, 0, 336), (0, 0, 100), radius + 92), part.cylinder((0, 0, 336), (0, 0, 100), radius + 80))
    gussets = [part.rotated(part.box((radius + wall / 2, -5, 336), (80, 10, 44)), a) for a in around(6)]
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), part.cylinder((0, 0, 380), (0, 0, 12), radius + 80), rim, *gussets)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius))
    return part, None


def head_legs(radius, wall):
    """Four round legs on a head that is half a ball"""
    part = Part()
    out = part.join(part.ball((0, 0, 0), radius + wall), part.cylinder((0, 0, 0), (0, 0, 300), radius + wall))
    out = part.common(out, part.box((-500, -500, -500), (1000, 1000, 750)))
    legs = [part.cylinder((300 * math.cos(a), 300 * math.sin(a), -600), (0, 0, 450), 44) for a in around(4, 0.3)]
    part.cut(part.join(out, *legs), part.ball((0, 0, 0), radius), part.cylinder((0, 0, 0), (0, 0, 300), radius))
    return part, None


def opposite_nozzles(radius, wall, length):
    """Two nozzles across from each other, and two smaller ones square to them and a little higher"""
    part = Part()
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((-480, 0, 400), (960, 0, 0), 90), part.cylinder((0, -460, 430), (0, 920, 0), 60))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((-480, 0, 400), (960, 0, 0), 80), part.cylinder((0, -460, 430), (0, 920, 0), 52))
    return part, None


def lug_gussets(radius, wall, length):
    """A support lug on a pad: two plates and two ribs with a slanted front between them"""
    part = Part()
    outer = radius + wall
    pad = part.common(part.cylinder((0, 0, 200), (0, 0, 300), outer + 12), part.box((radius / 2, -150, 200), (radius, 300, 300)))
    plates = [part.box((radius / 2, -130, 240), (radius / 2 + wall + 170, 260, 20)), part.box((radius / 2, -130, 440), (radius / 2 + wall + 90, 260, 16))]
    front = [(radius / 2, 260), (outer + 165, 260), (outer + 165, 300), (outer + 85, 440), (radius / 2, 440)]
    ribs = [part.extruded([(x, y, z) for x, z in front], (0, 14, 0)) for y in (-100, 86)]
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), pad, *plates, *ribs)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((outer + 110, 0, 200), (0, 0, 100), 15))
    return part, None


def nozzle_inside(radius, wall, length):
    """A nozzle that goes on into the shell"""
    part = Part()
    pipe = ((radius - 60, 0, length / 2), (320, 0, 0), 130)
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder(*pipe))
    part.cut(whole, part.cut(part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder(*pipe)), part.cylinder((radius - 100, 0, length / 2), (400, 0, 0), 114))
    return part, None


def dome_pad_nozzle(radius, wall):
    """A nozzle with a pad beside the axis of a head that is half a ball"""
    part = Part()
    out = part.common(part.join(part.ball((0, 0, 0), radius + wall), part.cylinder((0, 0, -100), (0, 0, 100), radius + wall)), part.box((-900, -900, -100), (1800, 1800, 1000)))
    pad = part.common(part.ball((0, 0, 0), radius + wall + 12), part.cylinder((200, 0, 300), (0, 0, 600), 130))
    whole = part.join(out, pad, part.cylinder((200, 0, 400), (0, 0, 350), 70))
    part.cut(whole, part.ball((0, 0, 0), radius), part.cylinder((0, 0, -100), (0, 0, 100), radius), part.cylinder((200, 0, 300), (0, 0, 600), 62))
    return part, None


def davit_block():
    """The socket of a davit: a plate with four holes, a pipe on it and a web through both"""
    part = Part()
    whole = part.join(part.box((0, 0, 0), (120, 80, 40)), part.cylinder((60, 40, 40), (0, 0, 90), 32), part.box((55, 0, 40), (10, 80, 50)))
    part.cut(whole, part.cylinder((60, 40, -1), (0, 0, 140), 20), *[part.cylinder((x, y, -1), (0, 0, 42), 7) for x in (15, 105) for y in (15, 65)])
    return part, None


def forged_wye():
    """Three pipes that meet in a hollow ball"""
    part = Part()
    ways = [(0, 0, -300)] + [(300 * math.sin(a), 0, 300 * math.cos(a)) for a in (D(50), -D(50))]
    whole = part.join(*[part.cylinder((0, 0, 0), way, 75) for way in ways], part.ball((0, 0, 0), 95))
    part.cut(whole, part.ball((0, 0, 0), 72), *[part.cylinder((0, 0, 0), way, 60) for way in ways])
    return part, None


def elbow_support(radius, wall, bend):
    """A bent pipe with a hollow post from the outside of its bend"""
    part = Part()
    def torus(r):
        return part.solid(f"Torus({{}})={{{{0,0,0,{bend},{r},{math.pi / 2!r}}}}};")
    at, way = (bend * math.cos(math.pi / 4), bend * math.sin(math.pi / 4), 0), (260, 260, 0)
    whole = torus(radius + wall)
    post = part.cut(part.cut(part.cylinder(at, way, 55), part.cylinder(at, way, 48)), torus(radius + wall / 2))
    part.cut(part.join(whole, post), torus(radius))
    return part, None


def duct_flange():
    """A square duct with a flange at each end, one of them with bolt holes, and a stiffener between"""
    part = Part()
    whole = part.join(part.box((-150, -100, 0), (300, 200, 400)), part.box((-190, -140, 380), (380, 280, 20)), part.box((-190, -140, 0), (380, 280, 20)), part.box((-165, -115, 190), (330, 230, 12)))
    at = [(x, y) for x in (-170, -57, 57, 170) for y in (-120, 120)] + [(-170, 0), (170, 0)]
    part.cut(whole, part.box((-142, -92, -1), (284, 184, 402)), *[part.cylinder((x, y, 370), (0, 0, 40), 8) for x, y in at])
    return part, None


def slotted_ring():
    """A flanged ring with six slots in its rim and six holes below them"""
    part = Part()
    whole = part.turned([(200, 0), (260, 0), (260, 40), (230, 70), (230, 300), (200, 300)])
    part.cut(whole, *[part.rotated(part.box((190, -10, 250), (60, 20, 60)), a) for a in around(6)], *[part.rotated(part.cylinder((190, 0, 150), (60, 0, 0), 12), a) for a in around(6, 0.5)])
    return part, None


def hillside_pad(radius, wall, length, aside):
    """A nozzle far beside the axis, on a pad"""
    part = Part()
    pad = part.common(part.cylinder((0, 0, 200), (0, 0, 500), radius + wall + 14), part.cylinder((100, aside, 450), (700, 0, 0), 165))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), pad, part.cylinder((100, aside, 450), (700, 0, 0), 84))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((100, aside, 450), (800, 0, 0), 73))
    return part, None


def self_reinforced(radius, wall, length):
    """A forged neck with a conical foot on a thick shell"""
    part = Part()
    foot = part.cone((radius, 0, 450), (170, 0, 0), 190, 90)
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((radius, 0, 450), (400, 0, 0), 90), foot)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((radius - 100, 0, 450), (600, 0, 0), 60))
    return part, None


def saddle_ribs(radius, wall, length, low):
    """A shell on a saddle: wear plate, web, four ribs and a base with holes"""
    part = Part()
    wear = part.common(part.cylinder((0, -130, 0), (0, 260, 0), radius + wall + 12), part.box((-380, -130, -600), (760, 260, 420)))
    web = part.cut(part.box((-350, -8, low), (700, 16, 480)), part.cylinder((0, -40, 0), (0, 80, 0), radius + wall / 2))
    ribs = [part.cut(part.box((x - 7, -100, low), (14, 200, 480)), part.cylinder((0, -150, 0), (0, 300, 0), radius + wall + 6)) for x in (-343, -120, 120, 343)]
    whole = part.join(part.cylinder((0, -length / 2, 0), (0, length, 0), radius + wall), wear, web, *ribs, part.box((-380, -120, low - 25), (760, 240, 25)))
    part.cut(whole, part.cylinder((0, -length / 2, 0), (0, length, 0), radius), *[part.cylinder((x, y, low - 30), (0, 0, 40), 13) for x in (-230, 230) for y in (-70, 70)])
    return part, None


def tubesheet_channel():
    """A tube sheet with its channel, a groove for the partition plate and bolt holes"""
    part = Part()
    at = [(40 * i + 20 * (j % 2), 35 * j) for i in range(-4, 5) for j in range(-4, 5)]
    tubes = [part.cylinder((x, y, -1), (0, 0, 62), 12.7) for x, y in at if math.hypot(x, y) < 165 and abs(y) > 20]
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, 60), 260), part.cylinder((0, 0, 60), (0, 0, 200), 212))
    bolts = [part.cylinder((237 * math.cos(a), 237 * math.sin(a), -1), (0, 0, 62), 9) for a in around(12)]
    part.cut(whole, part.cylinder((0, 0, 60), (0, 0, 200), 200), part.box((-188, -5, 55), (376, 10, 10)), *tubes, *bolts)
    return part, None


def eccentric_cone(low, high, wall, aside, height):
    """A cone between two shells whose axes don't meet"""
    part = Part()
    def solid(off):
        part.last = (part.last // 1000 + 1) * 1000
        a, b, whole = part.number(), part.number(), part.number()
        part.lines.append(f"Circle({a})={{0,0,0,{low + off}}};Circle({b})={{{aside},0,{height},{high + off}}};Curve Loop({a})={{{a}}};Curve Loop({b})={{{b}}};Ruled ThruSections({whole})={{{a},{b}}};")
        return part.join(whole, part.cylinder((0, 0, -150), (0, 0, 150), low + off), part.cylinder((aside, 0, height), (0, 0, 150), high + off))
    out = solid(wall)
    part.cut(out, solid(0))
    return part, None


def bellows():
    """Two waves of a thick expansion joint, as arcs of 20 around the middle of the wall's both sides"""
    outside = [(206, 0), (206, 20), ("arc", (226, 20)), (226, 40), (240, 40), ("arc", (240, 60)), (260, 60), ("arc", (240, 60)), (240, 80), (226, 80), ("arc", (226, 100)), (206, 100), ("arc", (226, 100)),
               (226, 120), (240, 120), ("arc", (240, 140)), (260, 140), ("arc", (240, 140)), (240, 160), (226, 160), ("arc", (226, 180)), (206, 180), (206, 200)]
    inside = [(200, 200), (200, 180), ("arc", (226, 180)), (226, 154), (240, 154), ("arc", (240, 140)), (254, 140), ("arc", (240, 140)), (240, 126), (226, 126), ("arc", (226, 100)), (200, 100), ("arc", (226, 100)),
              (226, 74), (240, 74), ("arc", (240, 60)), (254, 60), ("arc", (240, 60)), (240, 46), (226, 46), ("arc", (226, 20)), (200, 20), (200, 0)]
    return round_part(outside + inside)


def lateral():
    """A branch at 45 degrees"""
    part = Part()
    way = (math.cos(D(45)), 0, math.cos(D(45)))
    whole = part.join(part.cylinder((0, 0, -350), (0, 0, 700), 120), part.cylinder((0, 0, 0), tuple(420 * w for w in way), 80))
    part.cut(whole, part.cylinder((0, 0, -350), (0, 0, 700), 108), part.cylinder((0, 0, 0), tuple(430 * w for w in way), 71))
    return part, None


def skirt_opening(radius, wall, height):
    """A skirt with a base ring and an opening with a collar"""
    part = Part()
    collar = ((radius - 60, 0, 420), (140, 0, 0), 165)
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, height), radius + wall), part.cylinder((0, 0, 0), (0, 0, 30), radius + 110), part.cylinder(*collar))
    inside = part.cut(part.cylinder((0, 0, 0), (0, 0, height), radius), part.cylinder(*collar))
    holes = [part.cylinder(((radius + 65) * math.cos(a), (radius + 65) * math.sin(a), -1), (0, 0, 40), 15) for a in around(12)]
    part.cut(whole, inside, part.cylinder((radius - 100, 0, 420), (300, 0, 0), 153), *holes)
    return part, None


def stud_pad():
    """A thick pad in a flat cover beside its axis, with blind holes for studs"""
    part = Part()
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, 40), 300), part.cylinder((90, 0, 0), (0, 0, 85), 120))
    holes = []
    for a in around(8, 0.2):
        x, y = 90 + 88 * math.cos(a), 88 * math.sin(a)
        holes.append(part.join(part.cylinder((x, y, 45), (0, 0, 60), 10), part.cone((x, y, 39), (0, 0, 6), 0, 10)))
    part.cut(whole, part.cylinder((90, 0, -1), (0, 0, 100), 50), *holes, *[part.cylinder((270 * math.cos(a), 270 * math.sin(a), -1), (0, 0, 50), 11) for a in around(16)])
    return part, None


def capped_trunnion(radius, wall, length, turn):
    """A trunnion to lift a vessel: a pipe on a round pad, with a plate on its end. The shell has no hole there."""
    part = Part()
    middle, outer = length / 2, radius + wall
    way = (math.cos(turn), math.sin(turn))
    def pipe(low, high, r):
        return part.cylinder((low * way[0], low * way[1], middle), ((high - low) * way[0], (high - low) * way[1], 0), r)
    pad = part.common(part.cylinder((0, 0, 0), (0, 0, length), outer + wall), pipe(0, outer + 100, 210))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), pipe(0, radius + 250, 110), pad, pipe(radius + 230, radius + 250, 150))
    inside = part.cut(pipe(0, radius + 230, 94), part.cylinder((0, 0, 0), (0, 0, length), outer + wall / 2))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), inside)
    return part, None


def notched_ring(radius, wall, length):
    """A T ring around a shell with a gap where a nozzle is"""
    part = Part()
    rim = part.cut(part.cylinder((0, 0, 300), (0, 0, 100), radius + 122), part.cylinder((0, 0, 300), (0, 0, 100), radius + 110))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, 344), (0, 0, 12), radius + 110), rim)
    whole = part.cut(whole, part.box((radius + wall + 1e-9, -130, 250), (300, 260, 200)))
    whole = part.join(whole, part.cylinder((radius, 0, 350), (260, 0, 0), 70))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((radius - 100, 0, 350), (400, 0, 0), 60))
    return part, None


def angle_leg(radius, wall, length):
    """A leg of an angle section on a shell, with a foot plate"""
    part = Part()
    outer = radius + wall
    leg = [part.box((outer - 2, -60, -500), (12, 120, 850)), part.box((outer - 2, -60, -500), (110, 12, 850)), part.box((radius - 60, -110, -520), (230, 220, 20))]
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, length), outer), *leg)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), *[part.cylinder((radius + x, y, -530), (0, 0, 40), 11) for x, y in ((-20, 80), (140, 80), (140, -85))])
    return part, None


def manway_hinge(radius, thick):
    """A cover with bolt holes, two ears for a hinge and a handle"""
    part = Part()
    ears = [part.box((radius - 20, y, 0), (130, 20, thick)) for y in (-50, 30)] + [part.cylinder((radius + 80, y, thick / 2), (0, 20, 0), 32) for y in (-50, 30)]
    handle = [part.cylinder((-150, y, thick), (0, 0, 60), 7) for y in (-55, 55)] + [part.box((-160, -70, thick + 50), (20, 140, 20))]
    holes = [part.cylinder(((radius - 40) * math.cos(a), (radius - 40) * math.sin(a), -1), (0, 0, thick + 5), 15) for a in around(16, math.pi / 16)]
    part.cut(part.join(part.cylinder((0, 0, 0), (0, 0, thick), radius), *ears, *handle), part.cylinder((radius + 80, -60, thick / 2), (0, 120, 0), 14), *holes)
    return part, None


def knuckle_nozzle(radius, wall):
    """A nozzle along the axis of a 2:1 head, over its knuckle"""
    part = Part()
    def dished(r, high):
        ball = part.ball((0, 0, 0), r)
        part.lines.append(f"Dilate{{{{0,0,0}},{{1,1,{high / r!r}}}}}{{Volume{{{ball}}};}}")
        return ball
    out, inside = dished(radius + wall, radius / 2 + wall), dished(radius, radius / 2)
    head = part.common(part.join(out, part.cylinder((0, 0, -150), (0, 0, 150), radius + wall)), part.box((-600, -600, -150), (1200, 1200, 600)))
    whole = part.join(head, part.cylinder((330, 0, 60), (0, 0, 340), 70))
    part.cut(whole, inside, part.cylinder((0, 0, -150), (0, 0, 150), radius), part.cylinder((330, 0, -50), (0, 0, 460), 60))
    return part, None


def valve_body():
    """A straight valve: a hollow ball between two flanged ends, and a neck with a flange and bolt holes for the bonnet"""
    part = Part()
    ends = [part.cylinder((x, 0, 0), (18, 0, 0), 82) for x in (-150, 132)]
    whole = part.join(part.cylinder((-150, 0, 0), (300, 0, 0), 48), part.ball((0, 0, 0), 78), part.cylinder((0, 0, 0), (0, 0, 130), 52), part.cylinder((0, 0, 115), (0, 0, 20), 90), *ends)
    holes = [part.cylinder((71 * math.cos(a), 71 * math.sin(a), 110), (0, 0, 30), 7) for a in around(8, math.pi / 8)]
    part.cut(whole, part.cylinder((-150, 0, 0), (300, 0, 0), 35), part.ball((0, 0, 0), 58), part.cylinder((0, 0, 0), (0, 0, 140), 38), *holes)
    return part, None


def crossed_plates(radius, wall, length):
    """Two plates that cross in a shell, with a pipe's hole where they meet and holes to drain at the wall"""
    part = Part()
    plates = [part.rotated(part.box((-radius - 5, -6, 60), (2 * radius + 10, 12, 200)), a) for a in (0, math.pi / 2)]
    whole = part.join(part.cut(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, 0), (0, 0, length), radius)), *plates)
    part.cut(whole, *[part.rotated(part.cylinder((radius, -20, 60), (0, 40, 0), 25), a) for a in around(4)], part.cylinder((0, 0, 0), (0, 0, length), 60))
    return part, None


def vortex_breaker(radius, wall):
    """The bottom of a head with an outlet, and crossed plates in it that keep the liquid from turning"""
    part = Part()
    head = part.common(part.ball((0, 0, 0), radius + wall), part.box((-400, -400, -400), (800, 800, 400)))
    whole = part.join(head, part.cylinder((0, 0, 0), (0, 0, 80), radius + wall), part.cylinder((0, 0, -480), (0, 0, 200), 60))
    whole = part.cut(whole, part.ball((0, 0, 0), radius), part.cylinder((0, 0, 0), (0, 0, 80), radius), part.cylinder((0, 0, -480), (0, 0, 250), 50))
    plates = [part.common(part.rotated(part.box((-90, -4, -330), (180, 8, 60)), a), part.ball((0, 0, 0), radius + wall / 2)) for a in (0, math.pi / 2)]
    part.join(whole, *plates)
    return part, None


def jacket_nozzle(radius, wall, jacket, length):
    """A shell in a jacket, and a nozzle that goes through both"""
    part = Part()
    shell = part.cut(part.cylinder((0, 0, 0), (0, 0, length), radius + wall), part.cylinder((0, 0, 0), (0, 0, length), radius))
    outside = part.cut(part.cylinder((0, 0, 60), (0, 0, 380), jacket), part.cylinder((0, 0, 72), (0, 0, 356), jacket - 10))
    whole = part.join(shell, outside, part.cylinder((radius, 0, 250), (180, 0, 0), 50))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, length), radius), part.cylinder((radius - 50, 0, 250), (400, 0, 0), 42))
    return part, None


def lens_clamp():
    """Half of a clamp around two hubs, with lugs for bolts"""
    part = Part()
    ring = part.turned([(118, 0), (170, 0), (170, 70), (118, 70), (118, 55), (140, 48), (140, 22), (118, 15)])
    half = part.common(ring, part.box((-300, 0, -10), (600, 300, 100)))
    whole = part.join(half, part.box((150, 0, 10), (70, 30, 50)), part.box((-220, 0, 10), (70, 30, 50)))
    part.cut(whole, part.cylinder((0, 0, 10), (0, 0, 50), 145), *[part.cylinder((x, -1, 35), (0, 40, 0), 12) for x in (195, -195)])
    return part, None


def y_strainer():
    """A flanged pipe with a pocket that leans by 45 degrees and has a flange with holes"""
    part = Part()
    half = math.sqrt(0.5)
    far = lambda long, start=0.0, aside=0.0, over=0.0: ((start * half + aside * half, over, -start * half + aside * half), (long * half, 0, -long * half))
    whole = part.join(part.cylinder((-200, 0, 0), (400, 0, 0), 60), part.cylinder((-200, 0, 0), (20, 0, 0), 100), part.cylinder((180, 0, 0), (20, 0, 0), 100),
                      part.cylinder(*far(330), 56), part.cylinder(*far(22, 310), 98))
    holes = [part.cylinder(*far(50, 300, 80 * math.cos(a), 80 * math.sin(a)), 8) for a in around(6, 0.2)]
    part.cut(whole, part.cylinder((-200, 0, 0), (400, 0, 0), 50), part.cylinder(*far(340), 46), *holes)
    return part, None


def partition_channel(radius, wall, length):
    """An exchanger's channel with a nozzle, a flange with holes and a plate that parts it"""
    part = Part()
    axis = ((0, 0, 0), (0, 0, length))
    outside = part.join(part.cylinder(*axis, radius + wall), part.cylinder((0, 0, 0), (0, 0, 30), radius + 70), part.cylinder((0, 0, 150), (300, 0, 0), 55))
    shell = part.cut(outside, part.cylinder(*axis, radius), part.cylinder((0, 0, 150), (310, 0, 0), 47))
    whole = part.join(shell, part.box((-6, -radius - wall / 2, 0), (12, 2 * radius + wall, length)))
    part.cut(whole, *[part.cylinder(((radius + 42) * math.cos(a), (radius + 42) * math.sin(a), -1), (0, 0, 40), 10) for a in around(12, math.pi / 12)])
    return part, None


def skirt_vents(radius, wall):
    """A skirt on a head, with a row of vents right below the joint"""
    part = Part()
    head = part.common(part.ball((0, 0, 0), radius + wall), part.box((-500, -500, -500), (1000, 1000, 500)))
    whole = part.join(head, part.cylinder((0, 0, 0), (0, 0, 150), radius + wall), part.cylinder((0, 0, -500), (0, 0, 460), radius + wall))
    whole = part.cut(whole, part.ball((0, 0, 0), radius), part.cylinder((0, 0, 0), (0, 0, 150), radius))
    inside = part.cut(part.cylinder((0, 0, -500), (0, 0, 460), radius + 1), part.ball((0, 0, 0), radius + wall))
    part.cut(whole, inside, *[part.rotated(part.cylinder((radius - 60, 0, -160), (140, 0, 0), 25), a) for a in around(6)])
    return part, None


def thick_tee():
    """A tee with thick walls whose branch is narrower than the run"""
    part = Part()
    whole = part.join(part.cylinder((-250, 0, 0), (500, 0, 0), 100), part.cylinder((0, 0, 0), (0, 0, 230), 80))
    part.cut(whole, part.cylinder((-250, 0, 0), (500, 0, 0), 75), part.cylinder((0, 0, 0), (0, 0, 240), 58))
    return part, None


def cluster_cover():
    """A cover with bolt holes, three nozzles close together and a small one between them"""
    part = Part()
    at = lambda radius, a, z: (radius * math.cos(a), radius * math.sin(a), z)
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, 30), 220), *[part.cylinder(at(95, a, 20), (0, 0, 130), 38) for a in around(3)], part.cylinder((0, 0, 20), (0, 0, 60), 30))
    part.cut(whole, *[part.cylinder(at(95, a, -1), (0, 0, 160), 31) for a in around(3)], part.cylinder((0, 0, -1), (0, 0, 100), 20),
             *[part.cylinder(at(195, a, -1), (0, 0, 40), 11) for a in around(12)])
    return part, None


def quick_door():
    """The flange of a door that opens quickly: a ring with six lugs inside and a groove behind them"""
    part = Part()
    ring = part.turned([(230, 0), (300, 0), (300, 120), (200, 120), (200, 85), (230, 85)])
    part.cut(ring, *[part.rotated(part.box((150, -55, 80), (78, 110, 50)), a) for a in around(6)])
    return part, None


def ring_leg(radius, wall):
    """A ring beam with a hollow section around a shell, with four openings for legs"""
    part = Part()
    rings = [part.cylinder((0, 0, z), (0, 0, 12), radius + 90) for z in (200, 300)]
    outside = part.cut(part.cylinder((0, 0, 200), (0, 0, 112), radius + 82), part.cylinder((0, 0, 200), (0, 0, 112), radius + 72))
    whole = part.join(part.cylinder((0, 0, 0), (0, 0, 500), radius + wall), *rings, outside)
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, 500), radius), *[part.rotated(part.box((radius + 60, -40, 230), (60, 80, 50)), a) for a in around(4)])
    return part, None


def double_wall(radius):
    """Two shells that eight stay pipes hold together"""
    part = Part()
    axis = ((0, 0, 0), (0, 0, 300))
    shells = [part.cut(part.cylinder(*axis, inner + 10), part.cylinder(*axis, inner)) for inner in (radius, radius + 70)]
    stays = [part.cut(part.rotated(part.cylinder((radius - 10, 0, 150), (110, 0, 0), 22), a), part.cylinder(*axis, radius + 5)) for a in around(8)]
    part.cut(part.join(*shells, *stays), *[part.rotated(part.cylinder((radius - 60, 0, 150), (200, 0, 0), 15), a) for a in around(8)])
    return part, None


def inclined_head_nozzle(radius, wall):
    """A nozzle that leans on a head, with a pad around it"""
    part = Part()
    way = (math.sin(math.radians(25)), 0, math.cos(math.radians(25)))
    far = lambda start, long: ((150 + start * way[0], 0, start * way[2]), (long * way[0], 0, long * way[2]))
    head = part.common(part.join(part.ball((0, 0, 0), radius + wall), part.cylinder((0, 0, -100), (0, 0, 100), radius + wall)), part.box((-900, -900, -100), (1800, 1800, 1000)))
    pad = part.common(part.ball((0, 0, 0), radius + 2 * wall), part.cylinder(*far(250, 500), 120))
    whole = part.join(head, pad, part.cylinder(*far(300, 330), 68))
    part.cut(whole, part.ball((0, 0, 0), radius), part.cylinder((0, 0, -100), (0, 0, 100), radius), part.cylinder(*far(200, 500), 58))
    return part, None


def jacket_branch(lean, branch, gap, radius=60, length=400):
    """Two pipes, one in the other, with rings at their ends, and a branch on the outer one that leans"""
    part = Part()
    inner = radius - 8 - gap
    way = (math.cos(lean), 0, math.sin(lean))
    low = (0, 0, length / 2 - 60)
    axis = ((0, 0, 0), (0, 0, length))
    whole = part.join(part.cylinder(*axis, radius), part.cylinder(low, [260 * x for x in way], branch))
    room = part.join(part.cylinder((0, 0, 12), (0, 0, length - 24), radius - 8), part.cylinder(low, [312 * x for x in way], branch - 6))
    part.cut(whole, part.cut(room, part.cylinder(*axis, inner)), part.cylinder(*axis, inner - 8))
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
    "v47_nozzle_flange": lambda: outlet_flange(400, 12, 900, 0.4),
    "v48_skirt_chairs": lambda: skirt_chairs(500, 12, 600),
    "v49_half_pipe_ring": half_pipe_ring,
    "v50_cone_nozzle": lambda: cone_nozzle(500, 12, D(20), 600),
    "v51_header_box": header_box,
    "v52_stiffener_gusset": lambda: ring_gussets(400, 10, 800),
    "v53_leg_on_head": lambda: head_legs(400, 10),
    "v54_opposite_nozzles": lambda: opposite_nozzles(300, 12, 800),
    "v55_clamp_hub": lambda: round_part([(80, 0), (140, 0), (140, 18), (112, 28), (112, 60), (96, 100), (96, 220), (80, 220)]),
    "v56_lug_gussets": lambda: lug_gussets(350, 14, 700),
    "v57_internal_projection": lambda: nozzle_inside(500, 16, 1000),
    "v58_dome_pad_nozzle": lambda: dome_pad_nozzle(600, 12),
    "v59_davit_block": davit_block,
    "v60_y_forging": forged_wye,
    "v61_flange_pair_ring": lambda: round_part([(300, 0), (420, 0), (420, 60), (345, 60), (312, 140), (312, 300), (300, 300), (300, 62), (330, 62), ("arc", (330, 56)), (336, 56), (336, 50), (300, 50)],
                                               (20, 385, 14, 0, 60)),
    "v62_elbow_support": lambda: elbow_support(100, 8, 300),
    "v63_box_duct_flange": duct_flange,
    "v64_shell_with_slot_ring": slotted_ring,
    "v65_hillside_nozzle": lambda: hillside_pad(500, 16, 900, 300),
    "v66_self_reinforced": lambda: self_reinforced(400, 60, 900),
    "v67_saddle_ribs": lambda: saddle_ribs(400, 12, 500, -620),
    "v68_tubesheet_channel": tubesheet_channel,
    "v69_eccentric_cone": lambda: eccentric_cone(400, 250, 12, 150, 400),
    "v70_bellows": bellows,
    "v71_rtj_flange": lambda: round_part([(100, 0), (145, 0), (149, 9), (157, 9), (161, 0), (245, 0), (245, 55), (150, 55), (118, 120), (118, 200), (100, 200)], (12, 205, 16, 0, 55)),
    "v72_lateral": lateral,
    "v73_skirt_opening": lambda: skirt_opening(450, 12, 800),
    "v74_stud_pad": stud_pad,
    "v75_trunnion": lambda: capped_trunnion(600, 20, 800, 0.4),
    "v76_t_ring": lambda: notched_ring(500, 12, 700),
    "v77_fillet_weld_nozzle": lambda: round_part([(50, -30), (62, -30), (62, -8), (70, 0), (260, 0), (260, 20), (74, 20), (62, 32), (62, 200), (50, 200)]),
    "v78_angle_leg": lambda: angle_leg(300, 10, 500),
    "v79_manway_hinge": lambda: manway_hinge(350, 45),
    "v80_head_knuckle_nozzle": lambda: knuckle_nozzle(500, 14),
    "v81_valve_body": valve_body,
    "v82_welded_tee_plate": lambda: crossed_plates(350, 10, 400),
    "v83_vortex_breaker": lambda: vortex_breaker(300, 10),
    "v84_jacket_nozzle": lambda: jacket_nozzle(300, 12, 360, 500),
    "v85_apex_cone": lambda: round_part([(40, -120), (50, -120), (50, 0), (260, 360), (330, 360), (330, 390), (250, 390), (250, 365), (40, 12)], (12, 295, 12, 360, 390)),
    "v86_lens_clamp": lens_clamp,
    "v87_y_strainer": y_strainer,
    "v88_partition_channel": lambda: partition_channel(200, 10, 260),
    "v89_skirt_vents": lambda: skirt_vents(400, 12),
    "v90_thick_tee": thick_tee,
    "v91_cluster_cover": cluster_cover,
    "v92_quick_door": quick_door,
    "v93_ring_leg": lambda: ring_leg(300, 10),
    "v94_lap_joint": lambda: round_part([(100, 0), (145, 0), (145, 10), (122, 10), ("arc", (122, 22)), (110, 22), (110, 160), (100, 160)]),
    "v95_double_wall": lambda: double_wall(250),
    "v96_inclined_head_nozzle": lambda: inclined_head_nozzle(500, 14),
    "v97_jacket_branch": lambda: jacket_branch(D(45), 36, 10),
    "v98_jacket_branch_small": lambda: jacket_branch(D(45), 30, 14),
    "v99_jacket_branch_steep": lambda: jacket_branch(D(60), 40, 8),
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
