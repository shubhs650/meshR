"""Prisms and tubes whose sides are divided into faces that end at different heights, as they are where other parts were cut from a solid"""

import math
import random
from fractions import Fraction

from case import family, meshed, solid, tets
from shapes import X, Z, Shape, polyhedron, prism
from rings import circle

TAU = 2 * math.pi


def tile(left, right, low, high):
    """A part of a side, by its corners as seen from outside"""
    return [(left, low), (right, low), (right, high), (left, high)]


def step(wide, high, at):
    """Two rectangles above each other"""
    return [tile(0, wide, 0, at), tile(0, wide, at, high)]


def tee(wide, high, begin, at):
    """Two rectangles above each other, to the right of a third one"""
    return [tile(0, begin, 0, high), tile(begin, wide, 0, at), tile(begin, wide, at, high)]


def windmill(wide, high):
    """Five rectangles around each other, so that no line leads through all of them"""
    (a, b), (c, d) = (wide / 4, 5 * wide / 8), (high / 4, 5 * high / 8)
    return [tile(0, b, 0, c), tile(b, wide, 0, d), tile(a, wide, d, high), tile(0, a, c, high), tile(a, b, c, d)]


def patches(own, wide, high, least, most):
    """Rectangles by chance: one is cut in two or in a windmill, and then its parts are, while they are large enough. All corners are at whole numbers."""
    def parts(left, right, low, high, more):
        across, up = right - left, high - low
        if more == 0 or max(across, up) < 2 * least:
            return [(left, right, low, high)]
        if min(across, up) >= 3 * least and own.random() < 0.4:
            a = own.randint(left + least, right - 2 * least)
            b = own.randint(a + least, right - least)
            c = own.randint(low + least, high - 2 * least)
            d = own.randint(c + least, high - least)
            halves = [(left, b, low, c), (b, right, low, d), (a, right, d, high), (left, a, c, high), (a, b, c, d)]
        elif across >= 2 * least and (up < 2 * least or own.random() < 0.5):
            at = own.randint(left + least, right - least)
            halves = [(left, at, low, high), (at, right, low, high)]
        else:
            at = own.randint(low + least, high - least)
            halves = [(left, right, low, at), (left, right, at, high)]
        return [part for half in halves for part in parts(*half, more - 1)]
    return [tile(*part) for part in parts(0, wide, 0, high, most)]


def refined(polygon, corners):
    """A polygon with all corners of others that lie on its sides. The numbers are fractions."""
    points = []
    for a, b in zip(polygon, [*polygon[1:], polygon[0]]):
        way = [q - p for p, q in zip(a, b)]
        size = sum(x * x for x in way)
        on = []
        for c in corners:
            off = [q - p for p, q in zip(a, c)]
            part = Fraction(sum(x * y for x, y in zip(off, way))) / size
            if 0 < part < 1 and all(part * x == y for x, y in zip(way, off)):
                on.append((part, c))
        points += [a, *(c for _, c in sorted(on))]
    return points


def tiled(outline, high, sides, hole=(), inner=None, lean=(0, 0), rise=0):
    """A prism over a polygon, which turns counterclockwise and may have a hole that turns clockwise. `sides` and `inner` have the parts of some of their sides
    by number. The upper end is moved by `lean` and `rise` times as much higher as it is further along x."""
    faces, rings = [], []
    for ring, divided in (outline, sides), (hole, inner or {}):
        ring = [tuple(map(Fraction, p)) for p in ring]
        for k, (p, q) in enumerate(zip(ring, [*ring[1:], *ring[:1]])):
            # All sides that are divided are along an axis, so that their lengths are whole.
            long = abs(q[0] - p[0]) + abs(q[1] - p[1])
            for part in divided.get(k, [tile(0, long, 0, high)]):
                faces.append([(p[0] + (q[0] - p[0]) * Fraction(u) / long, p[1] + (q[1] - p[1]) * Fraction(u) / long, Fraction(z)) for u, z in part])
        rings.append(ring)
    corners = {point for face in faces for point in face}
    ends = [[[(*p, Fraction(z)) for p in ring] for ring in rings if ring] for z in (0, high)]
    loops = [[face] for face in faces] + [[ring[::-1] for ring in ends[0]], ends[1]]
    numbers = {}
    faces = [[[numbers.setdefault(point, len(numbers)) for point in refined(ring, corners)] for ring in face] for face in loops]
    place = lambda x, y, z: tuple(map(float, (x + lean[0] * z / high, y + lean[1] * z / high, z * (1 + Fraction(rise) * x))))
    return polyhedron([place(*point) for point in numbers], faces)


def tiled_tube(outer, inner, high, parts):
    """A tube with its outside divided. `parts` are around it by their angles in degrees, and one of them may go on past 360."""
    shape = Shape(is_curved=True)
    numbers, edges = {}, {}

    def point(angle, z, radius):
        key = angle % 360, z, radius
        if key not in numbers:
            numbers[key] = shape.vertex((radius * math.cos(math.radians(angle)), radius * math.sin(math.radians(angle)), z))
        return numbers[key]

    def edge(a, b):
        """From one place on the outside to another. The second face at an edge has it the other way."""
        middle = (a[0] + b[0]) / 2 % 360, (a[1] + b[1]) / 2
        if middle in edges:
            return edges.pop(middle)[0], False
        ends = tuple(point(*place, outer) for place in (a, b))
        curve = ("line",) if a[0] == b[0] else ("circle", (0.0, 0.0, float(a[1])), Z if b[0] > a[0] else (0.0, 0.0, -1.0), X, float(outer))
        edges[middle] = shape.edge(*ends, curve), ends
        return edges[middle][0], True
    corners = {(Fraction(angle) + turn, Fraction(z)) for part in parts for angle, z in part for turn in (-360, 0, 360)}
    for k, part in enumerate(parts):
        ring = refined([tuple(map(Fraction, corner)) for corner in part], corners)
        shape.face(("cylinder", (0.0, 0.0, 0.0), Z, X, float(outer)), [[edge(a, b) for a, b in zip(ring, [*ring[1:], ring[0]])]], name=f"outside {k}")
    # What is left of the edges belongs to the ends, which use it the other way.
    bore = [shape.edge(*[point(0, z, inner)] * 2, ("circle", (0.0, 0.0, float(z)), Z, X, float(inner))) for z in (0, high)]
    shape.face(("cylinder", (0.0, 0.0, 0.0), Z, X, float(inner)), [[(bore[0], False)], [(bore[1], True)]], False, "inside")
    for z, axis, own in ((0, (0.0, 0.0, -1.0), bore[0]), (high, Z, bore[1])):
        left = {ends[1]: (ends[0], number) for (_, at), (number, ends) in edges.items() if at == z}
        start = at = min(left)
        loop = []
        while not loop or at != start:
            at, number = left[at]
            loop.append((number, False))
        shape.face(("plane", (0.0, 0.0, float(z)), axis, X), [loop, [(own, z == 0)]], name="above" if z else "below")
    ring = math.pi * (outer * outer - inner * inner)
    shape.volume, shape.area = ring * high, 2 * ring + TAU * (outer + inner) * high
    return shape.close()


def bored(shape, at, radius, high):
    """The same with a round hole all the way up"""
    tool = prism([circle(at, radius)], high)
    points, first = len(shape.points), len(shape.edges)
    shape.points += tool.points
    for own in tool.edges:
        shape.edge(own.ends[0] + points, own.ends[1] + points, own.curve)
    side = tool.faces[0]
    shape.face(side.surface, [[(edge + first, not along) for edge, along in reversed(loop)] for loop in side.loops], not side.same, "hole")
    for face, own in zip(shape.faces[-3:-1], tool.faces[1:]):
        # The hole in an end turns the other way.
        face.loops.append([(edge + first, not along) for edge, along in reversed(own.loops[0])])
    size = math.pi * radius * radius
    shape.volume, shape.area, shape.is_curved = shape.volume - size * high, shape.area - 2 * size + TAU * radius * high, True
    return shape.close()


def all_walls():
    family("walls")

    def walls(name, about, shape, size="1/10", hex="swept"):
        hexes = [meshed(f"size {size}", f"elements {kind}") for kind in ("hex8", "hex20")] if hex == "swept" else []
        solid(name, about, shape, runs=tets((size,)) + hexes, hex=hex)
    square = [(0, 0), (40, 0), (40, 30), (0, 30)]
    walls("tee_side", "a box with one side in three parts, two of them above each other", tiled(square, 20, {0: tee(40, 20, 15, 8)}))
    walls("stairs_around", "a box whose sides are divided at a height of their own each, so that no edge leads around it", tiled(square, 40, {0: step(40, 40, 10), 1: step(30, 40, 20), 2: step(40, 40, 30)}))
    walls("windmill_side", "a box with five rectangles around each other on one side", tiled(square, 32, {0: windmill(40, 32)}))
    walls("windmills_all", "the same on all four sides", tiled(square, 32, {k: windmill([40, 30][k % 2], 32) for k in range(4)}))
    askew = [[(8, 8), (0, 5), (0, 0), (37, 0), (30, 8)], [(30, 8), (37, 0), (40, 0), (40, 31), (30, 14)], [(30, 14), (40, 31), (40, 32), (4, 32), (8, 14)], [(8, 14), (4, 32), (0, 32), (0, 5), (8, 8)],
             [(8, 8), (30, 8), (30, 14), (8, 14)]]
    walls("windmill_askew", "five faces around each other whose edges aren't upright, and one corner that seems to belong to the wrong face", tiled(square, 32, {0: askew}))
    walls("window_side", "a face within others, two of them as wide as the side", tiled(square, 25, {2: [tile(0, 40, 0, 10), tile(0, 10, 10, 15), tile(10, 30, 10, 15), tile(30, 40, 10, 15), tile(0, 40, 15, 25)]}))
    hollow = [(10, 10), (10, 20), (25, 20), (25, 10)]
    walls("walls_within", "a square hole with steps in its sides, in a box with another step", tiled(square, 30, {0: step(40, 30, 20)}, hollow, {1: step(15, 30, 10), 3: tee(15, 30, 5, 15)}))
    walls("step_and_bore", "a round hole beside a side with a step, whose rows have to be at the height of the step", bored(tiled(square, 30, {0: step(40, 30, 13)}), (20, 15), 7, 30))
    corner = [(0, 0), (40, 0), (40, 15), (15, 15), (15, 40), (0, 40)]
    walls("angle_windmill", "an angle with a windmill on its outside and a step within", tiled(corner, 30, {0: windmill(40, 30), 2: step(25, 30, 20)}))
    walls("leaning_tee", "a leaning box with a side in three parts", tiled(square, 20, {0: tee(40, 20, 15, 8)}, lean=(6, 4)))
    walls("roof_tee", "a box twice as high at its right side, with sides in parts", tiled(square, 20, {0: tee(40, 20, 15, 8), 2: windmill(40, 20)}, rise=Fraction(1, 40)))
    walls("plate_windmill", "a plate of 5 with a windmill on its wide side", tiled([(0, 0), (200, 0), (200, 5), (0, 5)], 160, {0: windmill(200, 160)}), size="1/40")
    around = [tile(0, 225, 0, 15), tile(225, 360, 0, 40), tile(90, 360, 40, 60), tile(0, 90, 15, 60), tile(90, 225, 15, 40)]
    walls("tube_windmill", "a tube with a windmill on its outside", tiled_tube(30, 20, 60, around))
    walls("tube_steps", "a tube whose outside is divided at another height in each third", tiled_tube(30, 24, 40, [tile(0, 120, 0, 10), tile(0, 120, 10, 40), tile(120, 240, 0, 20), tile(120, 240, 20, 40), tile(240, 360, 0, 30), tile(240, 360, 30, 40)]))
    for seed, least, most in ((1, 6, 2), (2, 5, 3), (3, 4, 4), (4, 5, 5)):
        own = random.Random(seed)
        walls(f"patches_{seed}", "a box with all sides in rectangles by chance", tiled(square, 32, {k: patches(own, [40, 30][k % 2], 32, least, most) for k in range(4)}), size="1/16")
    inner = [[(0, 0), (40, 0), (40, 8), (15, 8), (15, 20), (0, 20)], tile(15, 40, 8, 20)]
    walls("inner_corner", "a side with a face that has an inner corner, and one across from it", tiled(square, 20, {0: inner, 2: inner}), hex="no")
