"""Volumes of bodies that are added and taken away, without any CAD kernel: exact along each of many lines, and summed over the lines.

The lines run in a direction that no face shares, so that the sum converges fast: it is good to about a part in 10^5.
"""

import math

import numpy as np

WAY = np.array([0.31, 0.47, 0.83]) / math.sqrt(0.31 ** 2 + 0.47 ** 2 + 0.83 ** 2)


def within(own, low, high):
    return np.maximum(own[0], low), np.minimum(own[1], high)


def slab(p, d, low, high):
    """Where a line is between two planes, given how high it starts and how fast it rises"""
    a, b = (low - p) / d, (high - p) / d
    return np.minimum(a, b), np.maximum(a, b)


def inside(a, b, c):
    """The two ranges in which a t^2 + 2 b t + c <= 0"""
    root = b * b - a * c
    has = root > 0
    root = np.sqrt(np.where(has, root, 0.0))
    first, second = (-b - root) / a, (-b + root) / a
    if a > 0:
        return [(np.where(has, first, np.inf), np.where(has, second, -np.inf))]
    # Between two halves of a cone there may be nothing that is outside.
    return [(np.full_like(c, -np.inf), np.where(has, second, np.inf)), (np.where(has, first, np.inf), np.full_like(c, np.inf))]


class Body:
    """A box, a cylinder, a ball or a cone, which may be turned around an axis through a point"""

    def __init__(self, kind, *sizes):
        self.kind, self.sizes, self.turn, self.about = kind, sizes, None, None

    def turned(self, axis, angle, about):
        self.about = axis, angle, about
        x, y, z = np.array(axis) / math.sqrt(sum(a * a for a in axis))
        cross = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
        self.turn = np.eye(3) + math.sin(angle) * cross + (1 - math.cos(angle)) * cross @ cross, np.array(about, float)
        return self

    def along(self, points, way):
        """Where each line is inside of it, from and to"""
        if self.turn is not None:
            matrix, about = self.turn
            points, way = (points - about) @ matrix + about, way @ matrix
        if self.kind == "box":
            low, size = (np.array(s, float) for s in self.sizes)
            own = np.full(len(points), -np.inf), np.full(len(points), np.inf)
            for n in range(3):
                own = within(own, *slab(points[:, n], way[n], low[n], low[n] + size[n]))
            return own
        if self.kind == "ball":
            centre, radius = self.sizes
            p = points - np.array(centre, float)
            return inside(1.0, p @ way, (p * p).sum(1) - radius ** 2)[0]
        start, axis, one, *other = self.sizes
        other = other[0] if other else one
        axis = np.array(axis, float)
        long = math.sqrt(axis @ axis)
        axis /= long
        p = points - np.array(start, float)
        up, rise = p @ axis, way @ axis
        p, d = p - np.outer(up, axis), way - rise * axis
        k = (other - one) / long
        r = one + k * up
        ranges = inside(d @ d - (k * rise) ** 2, p @ d - r * k * rise, (p * p).sum(1) - r * r)
        ends = slab(up, rise, 0.0, long)
        cut = [within(own, *ends) for own in ranges]
        if len(cut) == 1:
            return cut[0]
        # Only one half of the cone is between its ends.
        is_first = cut[0][1] - cut[0][0] > cut[1][1] - cut[1][0]
        return tuple(np.where(is_first, a, b) for a, b in zip(*cut))


def volume(added, removed, count=1600):
    """Of all in `added` less all in `removed`, by about `count` squared lines"""
    one = np.cross(WAY, [0.2, -0.9, 0.4])
    one /= np.sqrt(one @ one)
    two = np.cross(WAY, one)
    corners = []
    for body in added:
        if body.kind == "box":
            low, size = (np.array(s, float) for s in body.sizes)
            own = [low + size * np.array([i, j, k]) for i in (0, 1) for j in (0, 1) for k in (0, 1)]
        elif body.kind == "ball":
            own = [np.array(body.sizes[0], float) + s * body.sizes[1] * way for way in (one, two) for s in (-1, 1)]
        else:
            start, axis, *radii = body.sizes
            own = [np.array(start, float) + e * np.array(axis, float) + s * max(radii) * way for e in (0, 1) for way in np.eye(3) * math.sqrt(2) for s in (-1, 1)]
        if body.turn is not None:
            matrix, about = body.turn
            own = [matrix @ (p - about) + about for p in own]
        corners += own
    corners = np.array(corners)
    lows = [float((corners @ way).min()) for way in (one, two)]
    steps = [(float((corners @ way).max()) - low) / count for way, low in zip((one, two), lows)]
    total = 0.0
    a = lows[0] + steps[0] * (np.arange(count) + 0.5)
    for block in np.array_split(lows[1] + steps[1] * (np.arange(count) + 0.5), max(1, count * (len(added) + len(removed)) // 1600)):
        u, v = np.meshgrid(a, block, indexing="ij")
        points = np.outer(u.ravel(), one) + np.outer(v.ravel(), two)
        ranges = [body.along(points, WAY) for body in [*added, *removed]]
        lows_of, highs = (np.stack(own, 1) for own in zip(*ranges))
        is_real = highs > lows_of
        lows_of, highs = np.where(is_real, lows_of, 0.0), np.where(is_real, highs, 0.0)
        ends = np.sort(np.concatenate([lows_of, highs], 1), 1)
        middle = (ends[:, 1:] + ends[:, :-1]) / 2
        covered = (middle[:, :, None] > lows_of[:, None, :]) & (middle[:, :, None] < highs[:, None, :])
        is_in = covered[:, :, :len(added)].any(2) & ~covered[:, :, len(added):].any(2)
        total += float(((ends[:, 1:] - ends[:, :-1]) * is_in).sum())
    return total * steps[0] * steps[1]
