"""Closed lines in a plane, and their exact area, length and first moment. Prisms, turned shapes and flat sheets are made of them.

A ring is a list of segments, each from where the last one ended. It is counterclockwise around material and clockwise around a hole, once
`rings` has turned it.
"""

import math
from dataclasses import dataclass

import numpy as np

NODES, WEIGHTS = np.polynomial.legendre.leggauss(24)


@dataclass
class Segment:
    """`kind` is "line", "arc" (with radii (r, r)), "ellipse" (with radii and `turn` of its first axis) or "spline" (with `spline`)"""
    kind: str
    start: tuple
    end: tuple
    centre: tuple = (0.0, 0.0)
    radii: tuple = (0.0, 0.0)
    turn: float = 0.0
    # Of the angle, from where to where
    angles: tuple = (0.0, 0.0)
    # Degree, points and knots
    spline: tuple = ()

    def reversed(self):
        spline = ()
        if self.spline:
            degree, points, knots = self.spline
            spline = (degree, points[::-1], [knots[0] + knots[-1] - knot for knot in reversed(knots)])
        return Segment(self.kind, self.end, self.start, self.centre, self.radii, self.turn, self.angles[::-1], spline)

    def pieces(self):
        """Ranges of its parameter in which it is smooth and turns little"""
        if self.kind == "line":
            return [(0.0, 1.0)]
        if self.kind == "spline":
            names = sorted(set(self.spline[2]))
            return list(zip(names, names[1:]))
        low, high = self.angles
        count = max(1, math.ceil(abs(high - low) / 0.8))
        steps = [low + (high - low) * k / count for k in range(count + 1)]
        return list(zip(steps, steps[1:]))

    def at(self, t):
        """Points and derivatives at many parameters"""
        t = np.asarray(t, float)
        if self.kind == "line":
            a, b = np.array(self.start), np.array(self.end)
            return a + np.outer(t, b - a), np.outer(np.ones_like(t), b - a)
        if self.kind == "spline":
            degree, points, knots = self.spline
            return spline_at(degree, np.array(points, float), knots, t)
        (a, b), c, s = self.radii, math.cos(self.turn), math.sin(self.turn)
        x, y, dx, dy = a * np.cos(t), b * np.sin(t), -a * np.sin(t), b * np.cos(t)
        return (np.stack([self.centre[0] + c * x - s * y, self.centre[1] + s * x + c * y], 1), np.stack([c * dx - s * dy, s * dx + c * dy], 1))

    def integral(self, of):
        """Of a function of points and derivatives along it"""
        total = 0.0
        for low, high in self.pieces():
            half = (high - low) / 2
            point, way = self.at(low + half * (NODES + 1))
            total += half * float(WEIGHTS @ of(point, way))
        return total


def basis(degree, knots, t):
    """The basis functions at many parameters, by the recurrence of Cox and de Boor"""
    knots, t = np.asarray(knots, float), np.asarray(t, float)
    count = len(knots) - degree - 1
    last = np.searchsorted(knots, knots[-1]) - 1
    span = np.clip(np.searchsorted(knots, t, side="right") - 1, degree, last)
    own = np.zeros((len(t), len(knots) - 1))
    own[np.arange(len(t)), span] = 1.0
    for p in range(1, degree + 1):
        next = np.zeros((len(t), len(knots) - 1 - p))
        for i in range(len(knots) - 1 - p):
            left, right = knots[i + p] - knots[i], knots[i + p + 1] - knots[i + 1]
            if left > 0:
                next[:, i] += (t - knots[i]) / left * own[:, i]
            if right > 0:
                next[:, i] += (knots[i + p + 1] - t) / right * own[:, i + 1]
        own = next
    return own[:, :count]


def slopes(degree, points, knots):
    """The points and knots of the derivative"""
    points, knots = np.asarray(points, float), np.asarray(knots, float)
    gaps = knots[degree + 1:-1] - knots[1:-degree - 1]
    gaps = np.where(gaps > 0, gaps, np.inf)
    shape = (-1,) + (1,) * (points.ndim - 1)
    return degree * (points[1:] - points[:-1]) / gaps.reshape(shape), knots[1:-1]


def spline_at(degree, points, knots, t):
    ways, inner = slopes(degree, points, knots)
    return np.tensordot(basis(degree, knots, t), points, 1), np.tensordot(basis(degree - 1, inner, t), ways, 1)


def ring(items):
    """From corners (x, y), with what leads to the next one between them: ("arc", centre, +1 or -1) with its turn, ("ellipse", centre, radii, turn, +1 or -1),
    or ("spline", degree, inner points, knots). Straight if there is nothing."""
    corners, ways = [], {}
    for item in items:
        if isinstance(item[0], str):
            ways[len(corners) - 1] = item
        else:
            corners.append(tuple(map(float, item)))
    found = []
    for k, start in enumerate(corners):
        end = corners[(k + 1) % len(corners)]
        way = ways.get(k)
        if way is None:
            found.append(Segment("line", start, end))
        elif way[0] == "spline":
            _, degree, inner, knots = way
            found.append(Segment("spline", start, end, spline=(degree, [start, *map(tuple, inner), end], list(knots))))
        else:
            centre = way[1]
            if way[0] == "arc":
                radius, turn, sign = math.dist(centre, start), 0.0, way[2]
                radii = (radius, radius)
                assert abs(math.dist(centre, end) - radius) < 1e-9 * radius, f"{start} and {end} aren't on a circle around {centre}"
            else:
                _, _, radii, turn, sign = way
            c, s = math.cos(turn), math.sin(turn)

            def angle(point):
                x, y = point[0] - centre[0], point[1] - centre[1]
                return math.atan2((-s * x + c * y) / radii[1], (c * x + s * y) / radii[0])
            low, high = angle(start), angle(end)
            while sign * (high - low) <= 1e-12:
                high += sign * 2 * math.pi
            found.append(Segment(way[0], start, end, tuple(map(float, centre)), tuple(map(float, radii)), turn, (low, high)))
    return found


def circle(centre, radius, parts=1, start=0.0):
    """Counterclockwise, in one or more arcs"""
    angles = [start + 2 * math.pi * k / parts for k in range(parts + 1)]
    at = lambda angle: (centre[0] + radius * math.cos(angle), centre[1] + radius * math.sin(angle))
    corners = [at(angle) for angle in angles[:-1]]
    return [Segment("arc", corners[k], corners[(k + 1) % parts], tuple(map(float, centre)), (float(radius),) * 2, 0.0, (angles[k], angles[k + 1]))
            for k in range(parts)]


def ellipse(centre, radii, turn=0.0, parts=2):
    at = lambda t: tuple(Segment("ellipse", (0, 0), (0, 0), centre, radii, turn).at([t])[0][0])
    angles = [2 * math.pi * k / parts for k in range(parts + 1)]
    return [Segment("ellipse", at(angles[k]), at(angles[(k + 1) % parts]), tuple(centre), tuple(radii), turn, (angles[k], angles[k + 1])) for k in range(parts)]


def rounded(corners, radii):
    """A ring of straight lines with rounded corners, given counterclockwise. A radius of 0 leaves a corner sharp, and one number is for all."""
    count = len(corners)
    radii = [radii] * count if isinstance(radii, (int, float)) else radii
    items = []
    for k, (corner, radius) in enumerate(zip(corners, radii)):
        if not radius:
            items.append(corner)
            continue
        before, after = corners[k - 1], corners[(k + 1) % count]
        a = np.array(before, float) - corner
        b = np.array(after, float) - corner
        a, b = a / np.hypot(*a), b / np.hypot(*b)
        half = math.acos(float(np.clip(a @ b, -1, 1))) / 2
        reach = radius / math.tan(half)
        middle = (a + b) / np.hypot(*(a + b)) * radius / math.sin(half) + corner
        sign = 1 if a[1] * b[0] - a[0] * b[1] > 0 else -1
        items += [tuple(corner + reach * a), ("arc", tuple(middle), sign), tuple(corner + reach * b)]
    return ring(items)


def area(own):
    return sum(segment.integral(lambda p, d: (p[:, 0] * d[:, 1] - p[:, 1] * d[:, 0]) / 2) for segment in own)


def length(own):
    return sum(abs(segment.integral(lambda p, d: np.hypot(d[:, 0], d[:, 1]))) for segment in own)


def rings(all):
    """The first ring around the material and the others around holes, each turned that way"""
    found = []
    for place, own in enumerate(all):
        if own and not isinstance(own[0], Segment):
            own = ring(own)
        if (area(own) > 0) != (place == 0):
            own = [segment.reversed() for segment in reversed(own)]
        found.append(own)
    return found
