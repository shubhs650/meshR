"""Bodies with free-form faces, whose volume is the integral of polynomials and so exact up to rounding"""

import math

import numpy as np

from rings import NODES, WEIGHTS, basis, slopes
from step import X, Z, Shape


def hermite(count, is_closed=False):
    """The matrices that turn `count` + 1 values and slopes, at 0, 1, ... `count`, into the points of a cubic spline that meets them, and its knots"""
    values, ways = np.zeros((2 * count + 2, count + 1)), np.zeros((2 * count + 2, count + 1))
    values[0, 0] = values[-1, -1] = 1.0
    row = 1
    for k in range(count):
        values[row, k] = 1.0
        ways[row, k] = 1 / 3
        values[row + 1, k + 1] = 1.0
        ways[row + 1, k + 1] = -1 / 3
        row += 2
    if is_closed:
        for matrix in (values, ways):
            matrix[:, 0] += matrix[:, -1]
            matrix[:, -1] = 0.0
    return values, ways, [0.0] * 4 + [float(k) for k in range(1, count) for _ in range(2)] + [float(count)] * 4


def curve_through(of, count):
    """A closed curve near `of`, a function from a whole turn, 0 to 1, to points"""
    t = np.arange(count + 1) / count
    step = 1e-3 / count
    at = lambda shift: np.array([of(x + shift * step) for x in t], float)
    slope = (8 * (at(1) - at(-1)) - (at(2) - at(-2))) / (12 * step) / count
    values, ways, knots = hermite(count, True)
    points = values @ at(0) + ways @ slope
    return ("spline", 3, [tuple(map(float, p)) for p in points], knots, None)


def net(of, counts, closed=False):
    """The points and knots of a cubic surface near `of`, a function of u and v from 0 to 1. With `closed` it closes along u."""
    n, m = counts
    u, v = np.arange(n + 1) / n, np.arange(m + 1) / m
    hu, hv = 1e-3 / n, 1e-3 / m
    pattern = {1: 8 / 12, -1: -8 / 12, 2: -1 / 12, -2: 1 / 12}
    at = lambda a, b: np.array([[of(x + a * hu, y + b * hv) for y in v] for x in u], float)
    f = at(0, 0)
    fu = sum(w * at(a, 0) for a, w in pattern.items()) / (hu * n)
    fv = sum(w * at(0, b) for b, w in pattern.items()) / (hv * m)
    fuv = sum(w * z * at(a, b) for a, w in pattern.items() for b, z in pattern.items()) / (hu * n * hv * m)
    values, ways, us = hermite(n, closed)
    rows, row_ways = np.tensordot(values, f, 1) + np.tensordot(ways, fu, 1), np.tensordot(values, fv, 1) + np.tensordot(ways, fuv, 1)
    values, ways, vs = hermite(m)
    points = np.einsum("jk,ikx->ijx", values, rows) + np.einsum("jk,ikx->ijx", ways, row_ways)
    if closed:
        points[-1] = points[0]
    return points, (us, vs)


def quadrature(knots):
    names = sorted(set(knots))
    halves = [((b - a) / 2, a) for a, b in zip(names, names[1:])]
    return np.concatenate([a + h * (NODES + 1) for h, a in halves]), np.concatenate([h * WEIGHTS for h, _ in halves])


def surface_integrals(points, degrees, knots, weights=None):
    """The area of a B-spline surface, and the integral of x times the x of its normal: its share of the volume if all other faces are square to x"""
    (u, wu), (v, wv) = map(quadrature, knots)

    def at(points, degrees, knots):
        return np.einsum("ai,ijx,bj->abx", basis(degrees[0], knots[0], u), points, basis(degrees[1], knots[1], v))

    def derivatives(points):
        along_u, inner_u = slopes(degrees[0], points, knots[0])
        along_v, inner_v = slopes(degrees[1], np.swapaxes(points, 0, 1), knots[1])
        return (at(points, degrees, knots), at(along_u, (degrees[0] - 1, degrees[1]), (inner_u, knots[1])),
                at(np.swapaxes(along_v, 0, 1), (degrees[0], degrees[1] - 1), (knots[0], inner_v)))
    if weights is None:
        place, du, dv = derivatives(points)
    else:
        weights = np.array(weights, float)[..., None]
        whole, du, dv = derivatives(np.concatenate([points * weights, weights], 2))
        w = whole[..., 3:]
        place = whole[..., :3] / w
        du, dv = (du[..., :3] - du[..., 3:] * place) / w, (dv[..., :3] - dv[..., 3:] * place) / w
    normal = np.cross(du, dv)
    both = np.outer(wu, wv)
    return float((both * np.linalg.norm(normal, axis=2)).sum()), np.array([(both * place[..., k] * normal[..., k]).sum() for k in range(3)])


def spline_box(solid, degrees, knots, names=("u", "v", "w")):
    """A body with six faces and twelve edges from a net of points [i][j][k] with these degrees and knots along each way. It has to turn as x, y and z do."""
    solid = np.array(solid, float)
    shape = Shape(is_curved=True)
    ends = [(0, -1)] * 3
    corners = {(i, j, k): shape.vertex(solid[ends[0][i], ends[1][j], ends[2][k]]) for i in (0, 1) for j in (0, 1) for k in (0, 1)}
    edges = {}
    for n in range(3):
        m, o = (n + 1) % 3, (n + 2) % 3
        for i in (0, 1):
            for j in (0, 1):
                where = [slice(None)] * 3
                where[m], where[o] = (0, -1)[i], (0, -1)[j]
                points = solid[tuple(where)]
                spot = [0, 0, 0]
                spot[m], spot[o] = i, j
                a = tuple(spot)
                spot[n] = 1
                curve = ("spline", degrees[n], [tuple(map(float, p)) for p in points], list(knots[n]), None)
                if degrees[n] == 1 and len(points) == 2:
                    curve = ("line",)
                edges[n, i, j] = shape.edge(corners[a], corners[tuple(spot)], curve)
    volume = area = 0.0
    for n in range(3):
        m, o = (n + 1) % 3, (n + 2) % 3
        for side in (0, 1):
            face = np.take(solid, (0, -1)[side], axis=n)
            # Taking one axis out leaves the others in their order, and that isn't the cyclic one for the middle axis.
            if n == 1:
                face = np.swapaxes(face, 0, 1)
            own = [list(knots[m]), list(knots[o])]
            size, shares = surface_integrals(face, (degrees[m], degrees[o]), own)
            area += size
            volume += (1 if side else -1) * float(shares.sum()) / 3
            # An edge along m is numbered by its places along o and n, and one along o by those along n and m.
            loop = [(edges[m, 0, side], True), (edges[o, side, 1], True), (edges[m, 1, side], False), (edges[o, side, 0], False)]
            if not side:
                loop = [(edge, not along) for edge, along in reversed(loop)]
            surface = ("spline", (degrees[m], degrees[o]), [[tuple(map(float, p)) for p in row] for row in face], own, None)
            shape.face(surface, [loop], bool(side), f"{names[n]}{side}")
    shape.volume, shape.area = volume, area
    return shape.close()


def solid_net(of, counts):
    """A trivariate net near `of`, a function of u, v and w from 0 to 1: cubic along ways with a count, and straight along those with 0"""
    ways = []
    for count in counts:
        ways.append((1, [0.0, 0.0, 1.0, 1.0], np.eye(2), np.zeros((2, 2)), 1) if count == 0 else (3, hermite(count)[2], *hermite(count)[:2], count))
    counts = [way[4] for way in ways]
    places = [np.arange(count + 1) / count for count in counts]
    steps = [1e-3 / count for count in counts]
    pattern = {1: 8 / 12, -1: -8 / 12, 2: -1 / 12, -2: 1 / 12}

    def at(shifts):
        return np.array([[[of(*(p + s * h for p, s, h in zip(place, shifts, steps))) for place in ((x, y, z) for z in places[2])] for y in places[1]]
                         for x in places[0]], float)

    def slope(which):
        """The mixed derivative along the ways in `which`, for one step of each"""
        terms = [((0, 0, 0), 1.0)]
        for n in which:
            terms = [(tuple(s + (a if k == n else 0) for k, s in enumerate(shifts)), w * z / (steps[n] * counts[n])) for shifts, w in terms for a, z in pattern.items()]
        return sum(w * at(shifts) for shifts, w in terms)
    total = 0.0
    for mask in range(8):
        which = [n for n in range(3) if mask >> n & 1]
        if any(ways[n][0] == 1 for n in which):
            continue
        own = slope(which)
        for n in range(3):
            own = np.moveaxis(np.tensordot(ways[n][3 if n in which else 2], own, (1, n)), 0, n)
        total = total + own
    return total, [way[0] for way in ways], [way[1] for way in ways]


def tube(outer, counts, inner=None, seams=True):
    """A body between two planes across z with a side that closes: `outer` and maybe `inner` are functions of u, once around counterclockwise, and v.
    Their height z may only depend on v, and has to be straight at both ends."""
    shape = Shape(is_curved=True)
    ends = [[], []]
    volume = area = 0.0
    for of, sign in ((outer, 1), (inner, -1)):
        if of is None:
            continue
        points, knots = net(of, counts, True)
        size, shares = surface_integrals(points, (3, 3), knots)
        # The caps have no x in their normal, so the side alone gives the volume, and x and y give it independently.
        assert abs(shares[0] - shares[1]) < 1e-9 * abs(shares[0]), "the ends aren't flat"
        volume += sign * float(shares[0])
        area += size
        points = [[tuple(map(float, p)) for p in row] for row in points]
        corners = [shape.vertex(points[0][k]) for k in (0, -1)]
        rims = [shape.edge(corner, corner, ("spline", 3, [row[k] for row in points], knots[0], None)) for corner, k in zip(corners, (0, -1))]
        if seams:
            seam = shape.edge(*corners, ("spline", 3, points[0], knots[1], None))
            loops = [[(rims[0], True), (seam, True), (rims[1], False), (seam, False)]]
        else:
            loops = [[(rims[0], True)], [(rims[1], False)]]
        if sign < 0:
            loops = [[(edge, not along) for edge, along in reversed(loop)] for loop in loops]
        shape.face(("spline", (3, 3), points, knots, None), loops, sign > 0, "outside" if sign > 0 else "inside")
        ends[0].append([(rims[0], sign < 0)])
        ends[1].append([(rims[1], sign > 0)])
        # Of the flat ends, by the same rule in the plane
        for k in (0, -1):
            rim = np.array([row[k] for row in points])
            t, w = quadrature(knots[0])
            ways, inner_knots = slopes(3, rim, knots[0])
            place, way = basis(3, knots[0], t) @ rim, basis(2, inner_knots, t) @ ways
            area += sign * float(w @ (place[:, 0] * way[:, 1] - place[:, 1] * way[:, 0])) / 2
    low, high = shape.points[0][2], shape.points[1][2]
    shape.face(("plane", (0.0, 0.0, low), (0.0, 0.0, -1.0), X), ends[0], name="below")
    shape.face(("plane", (0.0, 0.0, high), Z, X), ends[1], name="above")
    shape.volume, shape.area = volume, area
    return shape.close()


def rational_circle(centre, axis, x, radius):
    y = (axis[1] * x[2] - axis[2] * x[1], axis[2] * x[0] - axis[0] * x[2], axis[0] * x[1] - axis[1] * x[0])
    around = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0)]
    points = [tuple(c + radius * (a * p + b * q) for c, p, q in zip(centre, x, y)) for a, b in around]
    return ("spline", 2, points, [0.0] * 3 + [1.0] * 2 + [2.0] * 2 + [3.0] * 2 + [4.0] * 3, [1.0 if k % 2 == 0 else math.sqrt(0.5) for k in range(9)])


def rational_ball(radius):
    """A ball as one rational B-spline surface of degree 2, as programs write it that know no spheres. Its poles are edges of the net without length."""
    w = math.sqrt(0.5)
    around = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0)]
    up = [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1)]
    points = [[(radius * r * x, radius * r * y, radius * z) for r, z in up] for x, y in around]
    weights = [[(w if i % 2 else 1.0) * (w if j % 2 else 1.0) for j in range(5)] for i in range(9)]
    knots = [[0.0] * 3 + [1.0] * 2 + [2.0] * 2 + [3.0] * 2 + [4.0] * 3, [0.0] * 3 + [1.0] * 2 + [2.0] * 3]
    shape = Shape(is_curved=True)
    low, high = shape.vertex((0, 0, -radius)), shape.vertex((0, 0, radius))
    seam = shape.edge(low, high, ("spline", 2, points[0], knots[1], weights[0]))
    shape.face(("spline", (2, 2), points, knots, weights), [[(seam, True), (seam, False)]], name="ball")
    shape.volume, shape.area = 4 / 3 * math.pi * radius ** 3, 4 * math.pi * radius ** 2
    return shape.close()
