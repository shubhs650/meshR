"""Reads an Abaqus input file and measures the mesh in it. It shares nothing with the engine or with meshcheck, so it is a second opinion on both.

`python3 tests/corpus/solver_file.py` tests it on single elements whose volumes are known.
"""

import itertools
import math
import re

import numpy as np

TETS = {"C3D4": 1, "C3D10": 2}
SOLIDS = {"C3D4": ("tet", 4), "C3D10": ("tet", 10), "C3D8": ("hex", 8), "C3D20": ("hex", 20), "C3D20R": ("hex", 20), "C3D6": ("wedge", 6), "C3D15": ("wedge", 15), "C3D5": ("pyramid", 5)}
FLAT = {"S3": 3, "STRI65": 6, "S6": 6, "S4": 4, "S8R": 8}
FLAT |= {f"{kind}{count}": count for kind in ("CPS", "CPE", "CAX") for count in (3, 4, 6, 8)}
LINES = {"B31": 2, "B32": 3, "B32R": 3, "T3D2": 2, "T3D3": 3}
# Corners of each side, by the places of the nodes, so that they turn counterclockwise from outside
SIDES = {
    "tet": [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)],
    "hex": [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)],
    "wedge": [(0, 2, 1), (3, 4, 5), (0, 1, 4, 3), (1, 2, 5, 4), (2, 0, 3, 5)],
    "pyramid": [(0, 3, 2, 1), (0, 1, 4), (1, 2, 4), (2, 3, 4), (3, 0, 4)],
}
EDGES = {
    "tet": [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)],
    "hex": [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)],
    "wedge": [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3), (0, 3), (1, 4), (2, 5)],
}


def numbers(text, kind=float):
    """Of a block with commas and line ends between them, where a line that goes on ends with a comma. Text of a million elements has no room as a list."""
    return np.fromstring(text.replace(",\n", ",").replace("\n", ",").rstrip(", "), dtype=kind, sep=",")


def blocks(text):
    """The parts that start with a line of one star each, without that star. One at a time, since a large file has no room twice."""
    starts = [found.start() for found in re.finditer(r"(?m)^\*(?!\*)", text)]
    for start, end in zip(starts, starts[1:] + [len(text) + 1]):
        yield text[start + 1:end - 1]


class Input:
    """Nodes, elements by type and set, sections, and named surfaces"""

    def __init__(self, text):
        self.points, self.elements, self.sections, self.surfaces, self.sets, self.materials = np.zeros((0, 3)), [], [], {}, {}, set()
        # Pairs of surfaces, and nodes with the set of those that they hold
        self.ties, self.links, self.node_sets = [], [], {}
        for block in blocks(text):
            head, _, body = block.partition("\n")
            words = [word.strip() for word in head.split(",")]
            kind, values = words[0].upper(), dict(word.split("=", 1) for word in words[1:] if "=" in word)
            if "**" in body:
                body = "\n".join(line for line in body.split("\n") if not line.startswith("**"))
            if kind == "NODE":
                rows = numbers(body).reshape(-1, 4)
                assert (rows[:, 0] == np.arange(1, len(rows) + 1)).all(), "nodes aren't numbered one after the other"
                self.points = rows[:, 1:]
            elif kind == "ELEMENT":
                shape = values["TYPE"]
                width = 1 + (SOLIDS[shape][1] if shape in SOLIDS else FLAT.get(shape) or LINES[shape])
                rows = numbers(body, np.int64).reshape(-1, width)
                self.elements.append((shape, values.get("ELSET", ""), rows[:, 0], rows[:, 1:] - 1))
            elif kind.endswith(" SECTION"):
                self.materials.add(values["MATERIAL"])
                self.sections.append((kind.split()[0], values.get("SECTION", ""), values["ELSET"], [line.split(",") for line in body.split("\n") if line]))
            elif kind == "ELSET":
                self.sets[values["ELSET"]] = [word for word in re.split(r"[,\s]+", body) if word]
            elif kind == "NSET":
                self.node_sets[values["NSET"]] = numbers(body, np.int64) - 1
            elif kind == "TIE":
                self.ties.append([word.strip() for word in body.strip().split(",")])
            elif kind == "COUPLING":
                self.links.append((int(values["REF NODE"]) - 1, values["SURFACE"]))
            elif kind == "SURFACE":
                self.surfaces[values["NAME"].upper()] = [tuple(word.strip() for word in line.split(",")) for line in body.split("\n") if line.strip()]

    def area(self, rows):
        """Of a surface that is given by sides of tetrahedra, as `element, S1` to `element, S4`"""
        total = 0.0
        for shape, _, numbers, nodes in self.elements:
            place = {number: n for n, number in enumerate(numbers.tolist())}
            for side in ("S1", "S2", "S3", "S4"):
                own = [place[int(row[0])] for row in rows if row[1] == side and int(row[0]) in place]
                corners = {"S1": (0, 1, 2), "S2": (0, 3, 1), "S3": (1, 3, 2), "S4": (2, 3, 0)}[side]
                total += float(areas(self.points, nodes[own][:, with_middles(SOLIDS[shape][0], nodes.shape[1], corners)]).sum())
        return total


def held(mesh, name):
    """The nodes of a surface that names a set of them"""
    return np.concatenate([mesh.node_sets[row[0]] for row in mesh.surfaces[name]])


def owners(mesh, name):
    """The nodes of all elements that a surface has sides of"""
    wanted = {int(row[0]) for row in mesh.surfaces[name]}
    return np.concatenate([nodes[[number in wanted for number in numbers.tolist()]].ravel() for _, _, numbers, nodes in mesh.elements])


def basis(kind, count, places):
    """The derivatives of the shape functions at some places, as [place, node, way]"""
    r, s, t = places.T
    one, zero = np.ones_like(r), np.zeros_like(r)
    if kind in ("tet", "wedge"):
        # Corner functions of the triangle or tetrahedron, with their slopes
        bary = [1 - r - s - t, r, s, t] if kind == "tet" else [1 - r - s, r, s]
        slopes = [(-one, -one, -one), (one, zero, zero), (zero, one, zero), (zero, zero, one)] if kind == "tet" else [(-one, -one, zero), (one, zero, zero), (zero, one, zero)]
    if kind == "tet":
        if count == 4:
            return np.stack([np.stack(slope, 1) for slope in slopes], 1)
        found = [[(4 * b - 1) * d for d in slope] for b, slope in zip(bary, slopes)]
        found += [[4 * (bary[i] * slopes[j][n] + bary[j] * slopes[i][n]) for n in range(3)] for i, j in EDGES["tet"]]
    elif kind == "wedge":
        found = []
        for sign in (-1, 1):
            for b, slope in zip(bary, slopes):
                if count == 6:
                    found.append([d * (1 + sign * t) / 2 for d in slope[:2]] + [b * sign / 2])
                else:
                    # b ((2 b - 1)(1 + zt) - (1 - t^2)) / 2
                    rest = (2 * b - 1) * (1 + sign * t) - (1 - t * t)
                    found.append([d * (rest + 2 * b * (1 + sign * t)) / 2 for d in slope[:2]] + [b * ((2 * b - 1) * sign + 2 * t) / 2])
        if count == 15:
            for sign in (-1, 1):
                for i, j in ((0, 1), (1, 2), (2, 0)):
                    found.append([2 * (bary[i] * slopes[j][n] + bary[j] * slopes[i][n]) * (1 + sign * t) for n in range(2)] + [2 * bary[i] * bary[j] * sign])
            found += [[d * (1 - t * t) for d in slope[:2]] + [-2 * b * t] for b, slope in zip(bary, slopes)]
    else:
        corners = [(-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1), (-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]
        found = []
        for a, b, c in corners:
            u, v, w = 1 + a * r, 1 + b * s, 1 + c * t
            if count == 8:
                found.append([a * v * w / 8, b * u * w / 8, c * u * v / 8])
            else:
                rest = a * r + b * s + c * t - 2
                found.append([a * v * w * (rest + u) / 8, b * u * w * (rest + v) / 8, c * u * v * (rest + w) / 8])
        if count == 20:
            for i, j in EDGES["hex"]:
                a, b, c = ((x + y) / 2 for x, y in zip(corners[i], corners[j]))
                u, v, w = (1 - r * r if a == 0 else 1 + a * r), (1 - s * s if b == 0 else 1 + b * s), (1 - t * t if c == 0 else 1 + c * t)
                du, dv, dw = (-2 * r if a == 0 else a * one), (-2 * s if b == 0 else b * one), (-2 * t if c == 0 else c * one)
                found.append([du * v * w / 4, u * dv * w / 4, u * v * dw / 4])
    return np.stack([np.stack(one, 1) for one in found], 1)


def rule(kind):
    """Places and weights that are exact for the determinants of these elements"""
    nodes, weights = np.polynomial.legendre.leggauss(5)
    if kind == "hex":
        return np.array(list(itertools.product(nodes, repeat=3))), np.array([a * b * c for a, b, c in itertools.product(weights, repeat=3)])
    unit, half = (nodes + 1) / 2, weights / 2
    places, sizes = [], []
    if kind == "wedge":
        for (u, a), (v, b), (w, c) in itertools.product(zip(unit, half), zip(unit, half), zip(nodes, weights)):
            places.append((u, v * (1 - u), w))
            sizes.append(a * b * c * (1 - u))
    else:
        for (u, a), (v, b), (w, c) in itertools.product(zip(unit, half), repeat=3):
            places.append((u, v * (1 - u), w * (1 - u) * (1 - v)))
            sizes.append(a * b * c * (1 - u) ** 2 * (1 - v))
    return np.array(places), np.array(sizes)


def determinant(a, b, c):
    """Of matrices with these rows, whose three numbers come first"""
    return a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])


def volumes(points, kind, nodes):
    """Of each solid element, and the least determinant at the places of the rule and at its corners, over its mean"""
    count = nodes.shape[1]
    if kind == "pyramid":
        # Its bottom is the surface that its four corners span, and both ways to cut it have that volume as their mean.
        cut = [np.concatenate([nodes[:, [a, b, c, 4]] for a, b, c in pair]) for pair in (((0, 1, 2), (0, 2, 3)), ((0, 1, 3), (1, 2, 3)))]
        both = [volumes(points, "tet", own) for own in cut]
        size = len(nodes)
        return sum(own[0][:size] + own[0][size:] for own in both) / 2, np.minimum.reduce([part for own in both for part in (own[1][:size], own[1][size:])])
    places, weights = rule(kind)
    corners = {"tet": [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)], "hex": list(itertools.product((-1, 1), repeat=3)),
               "wedge": [(a, b, c) for a, b in ((0, 0), (1, 0), (0, 1)) for c in (-1, 1)]}[kind]
    if count == 4:
        p = points[nodes]
        size = np.linalg.det(p[:, 1:] - p[:, :1]) / 6
        return size, np.sign(size)
    slopes = basis(kind, count, np.concatenate([places, np.array(corners, float)]))
    total, ways = len(slopes), slopes.transpose(2, 0, 1).reshape(-1, count)
    found, least = [], []
    for part in np.array_split(nodes, max(1, len(nodes) // 2000)):
        # One product of two matrices has the derivatives in all three ways, at all places, of all three coordinates of all elements.
        rows = (ways @ points[part].transpose(1, 2, 0).reshape(count, -1)).reshape(3, total, 3, len(part))
        own = determinant(*(row.transpose(1, 0, 2) for row in rows))
        size = weights @ own[:len(weights)]
        found.append(size)
        least.append(own.min(0) * weights.sum() / np.abs(size))
    return np.concatenate(found), np.concatenate(least)


def flatness(points, nodes):
    """How flat each tetrahedron is, by its corners: six times its volume over the product of the three edges at a corner, at the corner where that is most.
    It is 0 for one without a volume, and not small for a long and slender one."""
    p = points[nodes[:, :4]]
    volume = np.abs(np.linalg.det(p[:, 1:] - p[:, :1]))
    long = {pair: np.linalg.norm(p[:, pair[0]] - p[:, pair[1]], axis=1) for pair in itertools.combinations(range(4), 2)}
    corners = [math.prod(own for pair, own in long.items() if corner in pair) for corner in range(4)]
    return volume / np.minimum.reduce(corners)


def areas(points, nodes):
    """Of each triangle or quadrilateral, flat or bent"""
    count = nodes.shape[1]
    if count == 3:
        p = points[nodes]
        return np.linalg.norm(np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0]), axis=1) / 2
    gauss, weights = np.polynomial.legendre.leggauss(7)
    if count == 6:
        unit, half = (gauss + 1) / 2, weights / 2
        places = [((u, v * (1 - u)), a * b * (1 - u)) for (u, a), (v, b) in itertools.product(zip(unit, half), repeat=2)]
        slopes = []
        for (r, s), _ in places:
            bary, ways = [1 - r - s, r, s], [(-1, -1), (1, 0), (0, 1)]
            slopes.append([[(4 * b - 1) * d for d in way] for b, way in zip(bary, ways)]
                          + [[4 * (bary[i] * ways[j][n] + bary[j] * ways[i][n]) for n in range(2)] for i, j in ((0, 1), (1, 2), (2, 0))])
    else:
        places = [((u, v), a * b) for (u, a), (v, b) in itertools.product(zip(gauss, weights), repeat=2)]
        corners, slopes = [(-1, -1), (1, -1), (1, 1), (-1, 1)], []
        for (r, s), _ in places:
            if count == 4:
                slopes.append([[a * (1 + b * s) / 4, b * (1 + a * r) / 4] for a, b in corners])
                continue
            own = [[a * (1 + b * s) * (2 * a * r + b * s) / 4, b * (1 + a * r) * (a * r + 2 * b * s) / 4] for a, b in corners]
            own += [[-r * (1 - s), -(1 - r * r) / 2], [(1 - s * s) / 2, -s * (1 + r)], [-r * (1 + s), (1 - r * r) / 2], [-(1 - s * s) / 2, -s * (1 - r)]]
            slopes.append(own)
    slopes, sizes, found = np.array(slopes, float), np.array([w for _, w in places]), []
    for part in np.array_split(nodes, max(1, len(nodes) // 2000)):
        ways = np.einsum("pnw,enx->epwx", slopes, points[part])
        found.append(np.linalg.norm(np.cross(ways[:, :, 0], ways[:, :, 1]), axis=2) @ sizes)
    return np.concatenate(found)


def lengths(points, nodes):
    """Of straight lines, or of parabolas whose middle node comes last"""
    p = points[nodes]
    if nodes.shape[1] == 2:
        return np.linalg.norm(p[:, 1] - p[:, 0], axis=1)
    gauss, weights = np.polynomial.legendre.leggauss(7)
    return sum(weight * np.linalg.norm((x - 0.5) * p[:, 0] + (x + 0.5) * p[:, 1] - 2 * x * p[:, 2], axis=1) for x, weight in zip(gauss, weights))


def pieces(count, *links):
    """How many parts nodes hang together in, among those that some element uses"""
    parent = np.arange(count)
    links = np.concatenate([np.stack([nodes[:, 0].repeat(nodes.shape[1] - 1), nodes[:, 1:].ravel()], 1) for nodes in links])
    while True:
        a, b = parent[links[:, 0]], parent[links[:, 1]]
        if (a == b).all():
            break
        low, high = np.minimum(a, b), np.maximum(a, b)
        np.minimum.at(parent, high, low)
        while True:
            next = parent[parent]
            if (next == parent).all():
                break
            parent = next
    return len(np.unique(parent[np.unique(links)])), parent


def with_middles(kind, count, side):
    """The places of a side's nodes in an element: its corners, and then the middle nodes between them if there are any"""
    if count in (4, 5, 6, 8):
        return list(side)
    middle = {frozenset(edge): {"tet": 4, "hex": 8, "wedge": 6}[kind] + n for n, edge in enumerate(EDGES[kind])}
    return [*side, *(middle[frozenset((side[k], side[(k + 1) % len(side)]))] for k in range(len(side)))]


def alike(sides):
    """Where each side comes first among those with the same corners, and how many of them there are"""
    rows = np.sort(sides, 1).astype(np.int64)
    count = int(rows.max()) + 1
    # Two numbers for each side, in which no two sets of corners agree
    low, high = rows[:, 0] * count + rows[:, 1], rows[:, 2] * count + rows[:, -1]
    order = np.lexsort((high, low))
    low, high = low[order], high[order]
    starts = np.flatnonzero(np.concatenate([[True], (low[1:] != low[:-1]) | (high[1:] != high[:-1])]))
    return order[starts], np.diff(np.append(starts, len(order)))


def outer(cells):
    """The outer sides of solid elements with their middle nodes, one array for each shape and order"""
    found = []
    for size in (3, 4):
        parts = [nodes[:, with_middles(kind, nodes.shape[1], side)] for kind, nodes in cells for side in SIDES[kind] if len(side) == size]
        if parts:
            sides = np.concatenate(parts)
            first, counts = alike(sides[:, :size])
            found.append(sides[first[counts == 1]])
    return found


def corners_of(kind, nodes):
    """The nodes of elements without those between corners"""
    return nodes[:, :len({n for side in SIDES[kind] for n in side})]


def surface(cells):
    """The outer sides of solid elements, as triangles and quadrilaterals of corners. A side that is there three times is a fault."""
    found, faults = [], 0
    for size in (3, 4):
        sides = [nodes[:, list(side)] for kind, nodes in cells for side in SIDES[kind] if len(side) == size]
        if not sides:
            continue
        sides = np.concatenate(sides)
        first, counts = alike(sides)
        faults += int((counts > 2).sum())
        found.append(sides[first[counts == 1]])
    return found, faults


def closed_surface(count, sides):
    """Whether each edge of the sides has two of them that agree on the outside, how many pieces there are, and vertices less edges plus sides"""
    steps = np.concatenate([np.stack([own[:, k], own[:, (k + 1) % own.shape[1]]], 1) for own in sides for k in range(own.shape[1])])
    keys = steps[:, 0] * count + steps[:, 1]
    twins = steps[:, 1] * count + steps[:, 0]
    values, counts = np.unique(keys, return_counts=True)
    is_closed = bool((counts == 1).all() and np.array_equal(values, np.unique(twins)))
    number, _ = pieces(count, *sides)
    return is_closed, number, len(np.unique(steps)) - len(steps) // 2 + sum(map(len, sides))


def test():
    def one(kind, count, points):
        points = np.array(points, float)
        if count > len(points):
            points = np.concatenate([points, [(points[a] + points[b]) / 2 for a, b in EDGES[kind]]])
        # Any straight map changes the volume by its determinant.
        matrix = np.array([[1.3, 0.2, 0.1], [-0.3, 0.9, 0.4], [0.2, -0.1, 1.7]])
        found, least = volumes(points @ matrix.T, kind, np.arange(count)[None])
        return found[0] / np.linalg.det(matrix), least[0]
    tet = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)]
    hexa = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)]
    wedge = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1), (1, 0, 1), (0, 1, 1)]
    pyramid = [*hexa[:4], (0.5, 0.5, 1)]
    for kind, count, points, volume in (("tet", 4, tet, 1 / 6), ("tet", 10, tet, 1 / 6), ("hex", 8, hexa, 1), ("hex", 20, hexa, 1), ("wedge", 6, wedge, 1 / 2), ("wedge", 15, wedge, 1 / 2),
                                        ("pyramid", 5, pyramid, 1 / 3)):
        found, least = one(kind, count, points)
        assert abs(found - volume) < 1e-12 and least > 0.99, (kind, count, found, least)
        # Its sides close and look outwards: the volume by them is the same.
        nodes = np.arange(len(points))[None]
        sides, faults = surface([(kind, nodes)])
        is_closed, number, euler = closed_surface(len(points), sides)
        p = np.array(points, float)
        outside = sum(float(np.linalg.det(p[[side[0], side[k], side[k + 1]]])) / 6 for own in sides for side in own for k in range(1, len(side) - 1))
        assert is_closed and (number, euler, faults) == (1, 2, 0) and abs(outside - volume) < 1e-12, (kind, is_closed, number, euler, outside)
    # A needle isn't flat, and what is a millionth high is.
    assert flatness(np.array([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1000)], float), np.arange(4)[None])[0] > 0.9
    assert 1e-7 < flatness(np.array([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0.3, 0.3, 1e-6)], float), np.arange(4)[None])[0] < 1e-5
    turned = [tet[0], tet[2], tet[1], tet[3]]
    assert one("tet", 4, turned)[0] < 0 and one("tet", 10, turned)[0] < 0
    c = math.sqrt(0.5)
    quarter = np.array([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0.5, 0, 0), (c, c, 0), (0, 0.5, 0)])
    square = np.array([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0.5, 0, 0), (1, 0.5, 0), (0.5, 1, 0), (0, 0.5, 0)])
    # The area under a parabola through the ends and the middle of the quarter: 1/2 and 2/3 of its chord times its height
    assert abs(areas(quarter, np.arange(6)[None])[0] - (0.5 + 2 / 3 * math.sqrt(2) * (1 - c))) < 1e-12
    assert abs(areas(square, np.arange(8)[None])[0] - 1) < 1e-12 and abs(areas(square, np.arange(4)[None])[0] - 1) < 1e-12
    # An arc of the parabola y = x^2 from 0 to 1
    arc = np.array([(0, 0, 0), (1, 1, 0), (0.5, 0.25, 0)])
    assert abs(lengths(arc, np.array([[0, 1, 2]]))[0] - (math.sqrt(5) / 2 + math.asinh(2) / 4)) < 1e-6 and lengths(arc, np.array([[0, 1]]))[0] == math.sqrt(2)
    print("solver_file: volumes, sides, areas and lengths of all elements are right")


if __name__ == "__main__":
    test()
