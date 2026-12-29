"""Round holes and tubes through curved walls. The edge where two surfaces cross has a formula, and the volume is an integral over a disc."""

import math
from dataclasses import dataclass

import numpy as np

from splines import curve_through
from step import across, add, cross, dot, unit


@dataclass
class Tool:
    """A cylinder's axis: where it starts and its direction"""
    start: tuple
    way: tuple

    def __post_init__(self):
        self.way = unit(self.way)
        self.one = across(self.way)
        self.two = cross(self.way, self.one)

    def beside(self, a, b):
        return add(add(self.start, self.one, a), self.two, b)

    def at(self, a, b, s):
        return add(self.beside(a, b), self.way, s)


def through_cylinder(radius, last=True):
    """How far along the tool a line leaves the cylinder around z, or enters it, with the cosine between the line and the surface there"""
    def of(tool, a, b):
        p, d = tool.beside(a, b), tool.way
        square, middle = d[0] ** 2 + d[1] ** 2, p[0] * d[0] + p[1] * d[1]
        root = np.sqrt(middle ** 2 - square * (p[0] ** 2 + p[1] ** 2 - radius ** 2))
        s = (-middle + (root if last else -root)) / square
        return s, root / radius
    return of


def through_sphere(centre, radius, last=True):
    def of(tool, a, b):
        p, d = add(tool.beside(a, b), centre, -1.0), tool.way
        middle = dot(p, d)
        root = np.sqrt(middle ** 2 - dot(p, p) + radius ** 2)
        return -middle + (root if last else -root), root / radius
    return of


def through_plane(origin, normal):
    def of(tool, a, b):
        slope = dot(tool.way, unit(normal))
        return dot(add(origin, tool.beside(a, b), -1.0), unit(normal)) / slope, abs(slope)
    return of


def through_cone(tip, slope, last=True):
    """A cone around z that opens upwards from its tip, as wide as `slope` times its height"""
    def of(tool, a, b):
        p, d = add(tool.beside(a, b), (0.0, 0.0, tip), -1.0), tool.way
        square = d[0] ** 2 + d[1] ** 2 - (slope * d[2]) ** 2
        middle = p[0] * d[0] + p[1] * d[1] - slope ** 2 * p[2] * d[2]
        root = np.sqrt(middle ** 2 - square * (p[0] ** 2 + p[1] ** 2 - (slope * p[2]) ** 2))
        s = (-middle + (root if last else -root)) / square
        height = p[2] + s * d[2]
        return s, root / (slope * height * math.sqrt(1 + slope ** 2))
    return of


def disc(tool, radius, of):
    """The integrals over the disc of how far a line goes and of the area that it cuts out of the surface"""
    # The square of the sine takes up the root that a tangent tool has at its rim.
    nodes, weights = np.polynomial.legendre.leggauss(80)
    turn = np.pi / 4 * (nodes + 1)
    r, w = np.sin(turn), np.pi / 4 * weights * np.cos(turn)
    angles = 2 * np.pi * np.arange(720) / 720
    a, b = radius * np.outer(r, np.cos(angles)), radius * np.outer(r, np.sin(angles))
    s, slope = of(tool, a, b)
    each = radius ** 2 * np.outer(w * r, np.full(720, 2 * np.pi / 720))
    return float((each * s).sum()), float((each / slope).sum())


def rim(shape, tool, radius, of, count):
    """The edge where the tool's side crosses the surface, counterclockwise as seen from where the tool goes, and the mean of how far it is"""
    def at(t):
        a, b = radius * math.cos(2 * math.pi * t), radius * math.sin(2 * math.pi * t)
        return tuple(map(float, tool.at(a, b, float(of(tool, a, b)[0]))))
    angles = 2 * np.pi * np.arange(4096) / 4096
    far = of(tool, radius * np.cos(angles), radius * np.sin(angles))[0]
    mean = float(np.mean(far))
    if np.ptp(far) < 1e-12 * radius:
        # Square to a plane it is a circle.
        centre = tool.at(0.0, 0.0, mean)
        vertex = shape.vertex(add(centre, tool.one, radius))
        return shape.edge(vertex, vertex, ("circle", centre, tool.way, tool.one, radius)), mean
    curve = curve_through(at, count)
    vertex = shape.vertex(curve[2][0])
    return shape.edge(vertex, vertex, curve), mean


def hole(shape, tool, radius, near, far, count=48):
    """A round hole between two faces, each given as (face, the function that finds it). The tool enters by `near` and leaves by `far`."""
    (near_face, near_of), (far_face, far_of) = near, far
    low, low_mean = rim(shape, tool, radius, near_of, count)
    high, high_mean = rim(shape, tool, radius, far_of, count)
    shape.faces[near_face].loops.append([(low, True)])
    shape.faces[far_face].loops.append([(high, False)])
    shape.face(("cylinder", tool.start, tool.way, tool.one, radius), [[(low, False)], [(high, True)]], False, f"hole {len(shape.faces)}")
    (low_volume, low_area), (high_volume, high_area) = disc(tool, radius, near_of), disc(tool, radius, far_of)
    shape.volume -= high_volume - low_volume
    shape.area += 2 * math.pi * radius * (high_mean - low_mean) - low_area - high_area
    shape.is_curved = True
    return shape.connect()


def dimple(shape, face, x, y, z, radius):
    """Half of a ball taken out of a flat face at the height z that looks up"""
    vertex = shape.vertex((x + radius, y, z))
    rim = shape.edge(vertex, vertex, ("circle", (x, y, z), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), radius))
    shape.faces[face].loops.append([(rim, False)])
    shape.face(("sphere", (x, y, z), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), radius), [[(rim, True)]], False, f"dimple {len(shape.faces)}")
    shape.volume -= 2 * math.pi / 3 * radius ** 3
    shape.area += math.pi * radius ** 2
    shape.is_curved = True
    return shape.connect()


def flared(shape, bottom, top, x, y, z, bore, wide, radius, high):
    """A round boss that is `wide` more than its bore at its end and gets wider towards its foot by a fillet. The plate below it has its faces at 0 and at the height z."""
    turn = math.acos((radius - high) / radius)
    end, foot = bore + wide, bore + wide + radius * math.sin(turn)

    def circle(height, r):
        vertex = shape.vertex((x + r, y, height))
        return shape.edge(vertex, vertex, ("circle", (x, y, height), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), r))
    low, outside, inside, around = circle(0.0, bore), circle(z + high, end), circle(z + high, bore), circle(z, foot)
    shape.faces[bottom].loops.append([(low, True)])
    shape.faces[top].loops.append([(around, False)])
    shape.face(("torus", (x, y, z + radius), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), foot, radius), [[(around, True)], [(outside, False)]], False, f"flare {len(shape.faces)}")
    shape.face(("cylinder", (x, y, 0.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0), bore), [[(low, False)], [(inside, True)]], False, f"bore {len(shape.faces)}")
    shape.face(("plane", (x, y, z + high), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0)), [[(outside, True)], [(inside, False)]], name=f"end {len(shape.faces)}")
    # At an angle t from the foot the boss has the radius foot - radius * sin(t), and is radius * (1 - cos(t)) high.
    sines = radius ** 2 / 2 * (turn - math.sin(turn) * math.cos(turn))
    squares = radius ** 3 * (2 / 3 - math.cos(turn) + math.cos(turn) ** 3 / 3)
    shape.volume += math.pi * (foot ** 2 * high - 2 * foot * sines + squares - bore ** 2 * (z + high))
    shape.area += 2 * math.pi * radius * (foot * turn - radius * (1 - math.cos(turn))) + math.pi * (end ** 2 - 2 * bore ** 2 - foot ** 2) + 2 * math.pi * bore * (z + high)
    shape.is_curved = True
    return shape.connect()


def blind(shape, tool, radius, face, deep):
    """A round hole with a flat bottom, square to a flat face where the tool starts"""
    def circle(at):
        vertex = shape.vertex(add(at, tool.one, radius))
        return shape.edge(vertex, vertex, ("circle", at, tool.way, tool.one, radius))
    bottom = tool.at(0.0, 0.0, deep)
    low, high = circle(tool.start), circle(bottom)
    shape.faces[face].loops.append([(low, True)])
    shape.face(("cylinder", tool.start, tool.way, tool.one, radius), [[(low, False)], [(high, True)]], False, f"hole {len(shape.faces)}")
    shape.face(("plane", bottom, tuple(-w for w in tool.way), tool.one), [[(high, False)]], name=f"bottom {len(shape.faces)}")
    shape.volume -= math.pi * radius ** 2 * deep
    shape.area += 2 * math.pi * radius * deep
    shape.is_curved = True
    return shape.connect()


def nozzle(shape, tool, radius, out, outside, bore=None, inside=None, count=48):
    """A tube that stands on a face, up to `out` along the tool, and is square there. Its bore goes through the wall to the face `inside`.
    Without a bore it is a solid boss."""
    face, of = outside
    foot, mean = rim(shape, tool, radius, of, count)
    shape.faces[face].loops.append([(foot, False)])
    end = tool.at(0.0, 0.0, out)

    def circle(r):
        vertex = shape.vertex(add(end, tool.one, r))
        return shape.edge(vertex, vertex, ("circle", end, tool.way, tool.one, r))
    top = circle(radius)
    shape.face(("cylinder", tool.start, tool.way, tool.one, radius), [[(foot, True)], [(top, False)]], True, f"neck {len(shape.faces)}")
    volume, area = disc(tool, radius, of)
    shape.volume += math.pi * radius ** 2 * out - volume
    shape.area += 2 * math.pi * radius * (out - mean) + math.pi * radius ** 2 - area
    loops = [[(top, True)]]
    if bore:
        face, of = inside
        low, mean = rim(shape, tool, bore, of, count)
        shape.faces[face].loops.append([(low, True)])
        high = circle(bore)
        loops.append([(high, False)])
        shape.face(("cylinder", tool.start, tool.way, tool.one, bore), [[(low, False)], [(high, True)]], False, f"bore {len(shape.faces)}")
        volume, area = disc(tool, bore, of)
        shape.volume -= math.pi * bore ** 2 * out - volume
        shape.area += 2 * math.pi * bore * (out - mean) - math.pi * bore ** 2 - area
    shape.face(("plane", end, tool.way, tool.one), loops, name=f"end {len(shape.faces)}")
    shape.is_curved = True
    return shape.connect()
