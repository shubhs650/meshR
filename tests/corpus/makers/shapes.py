"""Shapes with exact volumes and areas: prisms, turned shapes, polyhedra, boxes on a grid, spline bodies, and cylinders that go through others"""

import math
from fractions import Fraction

import numpy as np

import rings as flat
from step import X, Y, Z, Shape, add, cross, dot, moved, rotation, unit  # noqa: F401

TAU = 2 * math.pi


def raised(segment, z):
    """The curve of a segment in the plane at a height"""
    lift = lambda p: (float(p[0]), float(p[1]), float(z))
    if segment.kind == "line":
        return ("line",)
    if segment.kind == "spline":
        degree, points, knots = segment.spline
        return ("spline", degree, [lift(p) for p in points], knots, None)
    up = Z if segment.angles[1] > segment.angles[0] else (0.0, 0.0, -1.0)
    x = (math.cos(segment.turn), math.sin(segment.turn), 0.0)
    if segment.kind == "arc":
        return ("circle", lift(segment.centre), up, X, segment.radii[0])
    return ("ellipse", lift(segment.centre), up, x, *segment.radii)


def prism(profile, height, seams=False, names=True, base=0.0):
    """Rings, moved up. A whole circle makes a face with two loops, or with a seam."""
    all = flat.rings(profile)
    shape = Shape(is_curved=any(segment.kind != "line" for own in all for segment in own))
    ends = [[], []]
    for own in all:
        count = len(own)
        corners = [[shape.vertex((*segment.start, base + h)) for segment in own] for h in (0, height)]
        edges = [[shape.edge(corners[k][i], corners[k][(i + 1) % count], raised(segment, base + (0, height)[k])) for i, segment in enumerate(own)]
                 for k in (0, 1)]
        needs_posts = count > 1 or seams
        posts = [shape.edge(corners[0][i], corners[1][i]) for i in range(count)] if needs_posts else []
        for i, segment in enumerate(own):
            low, high = edges[0][i], edges[1][i]
            j = (i + 1) % count
            loops = [[(low, True), (posts[j], True), (high, False), (posts[i], False)]] if needs_posts else [[(low, True)], [(high, False)]]
            name = f"side {len(shape.faces)}" if names else ""
            if segment.kind == "line":
                along = unit((segment.end[0] - segment.start[0], segment.end[1] - segment.start[1], 0.0))
                shape.face(("plane", (*segment.start, base), cross(along, Z), along), loops, name=name)
            elif segment.kind == "arc":
                shape.face(("cylinder", (*segment.centre, base), Z, X, segment.radii[0]), loops, segment.angles[1] > segment.angles[0], name)
            else:
                shape.face(("swept", raised(segment, base), (0.0, 0.0, float(height))), loops, name=name)
        ends[0].append([(edge, False) for edge in reversed(edges[0])])
        ends[1].append([(edge, True) for edge in edges[1]])
    shape.face(("plane", (0.0, 0.0, base), (0.0, 0.0, -1.0), X), ends[0], name="below" if names else "")
    shape.face(("plane", (0.0, 0.0, base + height), Z, X), ends[1], name="above" if names else "")
    size, around = sum(map(flat.area, all)), sum(map(flat.length, all))
    shape.volume, shape.area = size * height, 2 * size + around * height
    return shape.close()


def sheet(profile):
    """Rings as one flat sheet in the plane z = 0"""
    all = flat.rings(profile)
    shape = Shape(kind="sheet", is_curved=any(segment.kind != "line" for own in all for segment in own))
    loops = []
    for own in all:
        corners = [shape.vertex((*segment.start, 0.0)) for segment in own]
        loops.append([(shape.edge(corners[i], corners[(i + 1) % len(own)], raised(segment, 0.0)), True) for i, segment in enumerate(own)])
    shape.face(("plane", (0.0, 0.0, 0.0), Z, X), loops, name="sheet")
    shape.area = sum(map(flat.area, all))
    return shape.close()


def meridian(segment, angle):
    """The curve of a segment (r, z) in the plane at an angle around z"""
    c, s = math.cos(angle), math.sin(angle)
    lift = lambda p: (float(p[0]) * c, float(p[0]) * s, float(p[1]))
    if segment.kind == "line":
        return ("line",)
    if segment.kind == "spline":
        degree, points, knots = segment.spline
        return ("spline", degree, [lift(p) for p in points], knots, None)
    # Counterclockwise from r to z is around minus the direction in which the angle grows.
    sign = 1.0 if segment.angles[1] > segment.angles[0] else -1.0
    axis = (sign * s, -sign * c, 0.0)
    x = (math.cos(segment.turn) * c, math.cos(segment.turn) * s, math.sin(segment.turn))
    if segment.kind == "arc":
        return ("circle", lift(segment.centre), axis, (c, s, 0.0), segment.radii[0])
    return ("ellipse", lift(segment.centre), axis, x, *segment.radii)


def turned_surface(segment):
    """And whether its normal points to the right of the segment, which is outside"""
    if segment.kind == "line":
        (r0, z0), (r1, z1) = segment.start, segment.end
        if z0 == z1:
            return ("plane", (0.0, 0.0, z0), Z if r1 < r0 else (0.0, 0.0, -1.0), X), True
        if r0 == r1:
            return ("cylinder", (0.0, 0.0, min(z0, z1)), Z, X, r0), z1 > z0
        # From its narrow end on
        (narrow, low), (wide, high) = sorted([segment.start, segment.end])
        axis = Z if high > low else (0.0, 0.0, -1.0)
        return ("cone", (0.0, 0.0, low), axis, X, narrow, math.atan2(wide - narrow, abs(high - low))), z1 > z0
    is_forward = segment.angles[1] > segment.angles[0]
    if segment.kind == "arc" and segment.centre[0] == 0.0:
        return ("sphere", (0.0, 0.0, segment.centre[1]), Z, X, segment.radii[0]), is_forward
    if segment.kind == "arc":
        return ("torus", (0.0, 0.0, segment.centre[1]), Z, X, segment.centre[0], segment.radii[0]), is_forward
    curve = meridian(segment, 0.0)
    if segment.kind == "ellipse" and 0.0 in (segment.start[0], segment.end[0]):
        # The other half would make the same surface again.
        sign = 1.0 if segment.angles[1] > segment.angles[0] else -1.0
        curve = ("trimmed", curve, sign * segment.angles[0], sign * segment.angles[1])
    return ("turned", curve, (0.0, 0.0, 0.0), Z), True


def turned(profile, cuts=1, angle=None):
    """Rings of (r, z), turned around z. Faces that go all around have no seam with `cuts` = 0, one with 1, and consist of several with more.
    With an angle it isn't all around, and `cuts` says into how many parts it goes."""
    all = flat.rings(profile)
    shape = Shape(is_curved=True)
    parts = max(cuts, 1)
    whole = angle is None
    turn = TAU if whole else angle
    angles = [turn * k / parts for k in range(parts + (not whole))]
    caps = [[], []]
    starts = []
    for own in all:
        count = len(own)
        starts.append(len(shape.faces))
        places = {}
        circles = {}
        for i, segment in enumerate(own):
            r, z = segment.start
            for k, at in enumerate(angles):
                places[i, k] = places[i, 0] if r == 0 and k else shape.vertex((r * math.cos(at), r * math.sin(at), z))
            if r > 0:
                for k in range(parts):
                    circles[i, k] = shape.edge(places[i, k], places[i, (k + 1) % len(angles)], ("circle", (0.0, 0.0, z), Z, X, r))
        lines = {}
        for i, segment in enumerate(own):
            j = (i + 1) % count
            is_axis = segment.kind == "line" and segment.start[0] == segment.end[0] == 0.0
            surface, same = (None, True) if is_axis else turned_surface(segment)
            # Nothing is gained by a seam in a plane.
            is_open = whole and (cuts == 0 or (cuts == 1 and surface and surface[0] == "plane"))
            if not is_open and not (is_axis and whole):
                for k, at in enumerate(angles):
                    lines[i, k] = lines[i, 0] if is_axis and k else shape.edge(places[i, k], places[j, k], meridian(segment, at))
            if is_axis:
                continue
            for k in range(parts):
                low, high = circles.get((i, k)), circles.get((j, k))
                if is_open:
                    loops = [[(edge, along)] for edge, along in ((low, True), (high, False)) if edge is not None]
                    if len(loops) < 2 and surface[0] == "cone":
                        loops.append(("vertex", places[i if low is None else j, 0]))
                    if not loops:
                        # A whole ball has no edge at all, but a face needs a loop.
                        loops.append(("vertex", places[i, 0]))
                else:
                    last = (k + 1) % len(angles)
                    loops = [[step for step in ((low, True), (lines[i, last], True), (high, False), (lines[i, k], False)) if step[0] is not None]]
                shape.face(surface, loops, same, f"turned {len(shape.faces)}")
        if not whole:
            caps[0].append([(lines[i, 0], True) for i in range(count)])
            caps[1].append([(lines[i, parts], False) for i in reversed(range(count))])
    size = sum(map(flat.area, all))
    if not whole:
        c, s = math.cos(angle), math.sin(angle)
        shape.face(("plane", (0.0, 0.0, 0.0), (0.0, -1.0, 0.0), X), caps[0], name="first cap")
        shape.face(("plane", (0.0, 0.0, 0.0), (-s, c, 0.0), (c, s, 0.0)), caps[1], name="last cap")
    moment = sum(segment.integral(lambda p, d: p[:, 0] ** 2 / 2 * d[:, 1]) for own in all for segment in own)
    skin = sum(abs(segment.integral(lambda p, d: p[:, 0] * np.hypot(d[:, 0], d[:, 1]))) for own in all for segment in own)
    shape.volume, shape.area = turn * moment, turn * skin + (0 if whole else 2 * size)
    # Only what an edge or a loop needs stays.
    used = {end for edge in shape.edges for end in edge.ends} | {loop[1] for face in shape.faces for loop in face.loops if loop[0] == "vertex"}
    numbers = {old: new for new, old in enumerate(sorted(used))}
    shape.points = [shape.points[old] for old in sorted(used)]
    for edge in shape.edges:
        edge.ends = tuple(numbers[end] for end in edge.ends)
    for face in shape.faces:
        face.loops = [("vertex", numbers[loop[1]]) if loop[0] == "vertex" else loop for loop in face.loops]
    shape.close()
    # Turned all around, each ring is a closed surface of its own: the outside, or that of a cavity.
    if whole:
        shape.shells = [list(range(low, high)) for low, high in zip(starts, [*starts[1:], len(shape.faces)])]
    return shape


def ring_of_tube(major, minor, inner=None, cuts=1):
    """A whole torus, which has no edges but its cuts"""
    shape = Shape(is_curved=True)
    for radius, same in ((minor, True), (inner, False)):
        if radius is None:
            continue
        surface = ("torus", (0.0, 0.0, 0.0), Z, X, major, radius)
        if cuts == 0:
            shape.face(surface, [("vertex", shape.vertex((major + radius, 0.0, 0.0)))], same, euler=0)
            continue
        at = shape.vertex((major + radius, 0.0, 0.0))
        long = shape.edge(at, at, ("circle", (0.0, 0.0, 0.0), Z, X, major + radius))
        short = shape.edge(at, at, ("circle", (major, 0.0, 0.0), (0.0, -1.0, 0.0), X, radius))
        loop = [(long, True), (short, True), (long, False), (short, False)]
        shape.face(surface, [loop if same else [(edge, not along) for edge, along in reversed(loop)]], same)
    shape.volume = 2 * math.pi ** 2 * major * (minor ** 2 - (inner or 0.0) ** 2)
    shape.area = 4 * math.pi ** 2 * major * (minor + (inner or 0.0))
    shape.shells = [[k] for k in range(len(shape.faces))]
    return shape


def ring_in_two(major, minor, section):
    """A whole torus in an inner and an outer face, which meet at the highest and the lowest circle, each of these in two arcs. `section` is the curve that turns around the axis."""
    shape = Shape(is_curved=True)
    circles = []
    for z in (minor, -minor):
        ends = [shape.vertex((side * major, 0.0, z)) for side in (1, -1)]
        circle = ("circle", (0.0, 0.0, z), Z, X, major)
        circles.append([shape.edge(ends[0], ends[1], circle), shape.edge(ends[1], ends[0], circle)])
    for is_outside in (True, False):
        loops = []
        for (one, other), is_high in zip(circles, (True, False)):
            along = is_high != is_outside
            loops.append([(one, True), (other, True)] if along else [(other, False), (one, False)])
        shape.face(("turned", section, (0.0, 0.0, 0.0), Z), loops, True, name="outside" if is_outside else "inside")
    shape.volume = 2 * math.pi ** 2 * major * minor ** 2
    shape.area = 4 * math.pi ** 2 * major * minor
    shape.shells = [[0, 1]]
    return shape


def polyhedron(points, faces, names=True):
    """Faces are lists of points, counterclockwise from outside, or lists of such lists, of which the others are holes"""
    shape = Shape()
    for point in points:
        shape.vertex(point)
    known = {}
    volume, area = Fraction(0), 0.0
    exact = [tuple(Fraction(x) for x in point) for point in shape.points]
    for number, face in enumerate(faces):
        loops, normal = [], (0.0, 0.0, 0.0)
        for own in (face if isinstance(face[0], (list, tuple)) else [face]):
            loop = []
            for a, b in zip(own, [*own[1:], own[0]]):
                if (b, a) in known:
                    loop.append((known.pop((b, a)), False))
                else:
                    known[a, b] = shape.edge(a, b)
                    loop.append((known[a, b], True))
            loops.append(loop)
            for b, c in zip(own[1:], own[2:]):
                p, q, r = exact[own[0]], exact[b], exact[c]
                volume += dot(p, cross(q, r)) / 6
                normal = add(normal, tuple(map(float, cross(add(q, p, -1), add(r, p, -1)))))
        size = math.sqrt(dot(normal, normal))
        area += size / 2
        first = face[0] if isinstance(face[0], (list, tuple)) else face
        along = max((add(shape.points[b], shape.points[a], -1.0) for a, b in zip(first, first[1:])), key=lambda way: dot(way, way))
        normal = unit(normal)
        along = unit(add(along, normal, -dot(along, normal)))
        shape.face(("plane", shape.points[first[0]], normal, along), loops, name=f"side {number}" if names else "")
    shape.volume, shape.area = float(volume), area
    return shape.close()


def hull(points):
    """The convex hull of points in general places, by its definition. It is meant for a few dozen points."""
    faces = []
    # All of them times a power of two are integers, which are faster than fractions.
    exact = [tuple(int(Fraction(x) * 2 ** 80) for x in point) for point in points]
    count = len(points)
    for a in range(count):
        for b in range(a + 1, count):
            for c in range(b + 1, count):
                normal = cross(add(exact[b], exact[a], -1), add(exact[c], exact[a], -1))
                sides = {(d > 0) - (d < 0) for k in range(count) if k not in (a, b, c) for d in [dot(normal, add(exact[k], exact[a], -1))]}
                assert 0 not in sides or sides >= {-1, 1}, "four points lie in one face"
                if sides == {-1}:
                    faces.append((a, b, c))
                elif sides == {1}:
                    faces.append((a, c, b))
    used = sorted({k for face in faces for k in face})
    return polyhedron([points[k] for k in used], [[used.index(k) for k in face] for face in faces])


def cells(filled, xs, ys, zs, whole_faces=True):
    """Boxes of a grid as one solid. `filled` has the numbers (i, j, k) of the boxes and the lists have where the grid's planes are.
    With `whole_faces`, squares in one plane are one face, and else each is its own."""
    filled = set(filled)
    planes = (xs, ys, zs)
    # Squares by their plane, each with its place in it: (axis, side, level) -> set of (u, v)
    squares = {}
    for cell in filled:
        for axis in range(3):
            for side in (-1, 1):
                beside = list(cell)
                beside[axis] += side
                if tuple(beside) not in filled:
                    level = cell[axis] + (side > 0)
                    squares.setdefault((axis, side, level), set()).add((cell[(axis + 1) % 3], cell[(axis + 2) % 3]))
    numbers, points, faces = {}, [], []

    def corner(axis, level, u, v):
        place = [0, 0, 0]
        place[axis], place[(axis + 1) % 3], place[(axis + 2) % 3] = level, u, v
        place = tuple(place)
        if place not in numbers:
            numbers[place] = len(points)
            points.append(tuple(planes[k][place[k]] for k in range(3)))
        return numbers[place]

    for (axis, side, level), own in sorted(squares.items()):
        if not whole_faces:
            for u, v in sorted(own):
                loop = [corner(axis, level, *at) for at in ((u, v), (u + 1, v), (u + 1, v + 1), (u, v + 1))]
                faces.append(loop if side > 0 else loop[::-1])
            continue
        left = set(own)
        while left:
            # Squares that hang together by their sides
            group, new = set(), [min(left)]
            while new:
                at = new.pop()
                if at in left:
                    left.discard(at)
                    group.add(at)
                    new += [(at[0] + 1, at[1]), (at[0] - 1, at[1]), (at[0], at[1] + 1), (at[0], at[1] - 1)]
            steps = {}
            for u, v in group:
                for beside, a, b in (((u, v - 1), (u, v), (u + 1, v)), ((u + 1, v), (u + 1, v), (u + 1, v + 1)), ((u, v + 1), (u + 1, v + 1), (u, v + 1)),
                                     ((u - 1, v), (u, v + 1), (u, v))):
                    if beside not in group:
                        steps.setdefault(a, []).append(b)
            assert all(len(ends) == 1 for ends in steps.values()), "two squares touch at a corner alone"
            loops = []
            while steps:
                start = min(steps)
                walk = [start]
                while True:
                    next = steps.pop(walk[-1])[0]
                    if next == start:
                        break
                    walk.append(next)
                loops.append(walk)
            # The one with the lowest corner is around all others.
            loops.sort(key=min)
            loops = [[corner(axis, level, *at) for at in walk] for walk in loops]
            faces.append([loop if side > 0 else loop[::-1] for loop in loops])
    # Corners in the middle of a straight line stay only if another line starts there.
    if whole_faces:
        faces = without_flat_corners(points, faces)
    used = sorted({k for face in faces for loop in (face if isinstance(face[0], list) else [face]) for k in loop})
    place = {old: new for new, old in enumerate(used)}
    renumber = lambda loop: [place[k] for k in loop]
    faces = [[renumber(loop) for loop in face] if isinstance(face[0], list) else renumber(face) for face in faces]
    shape = polyhedron([points[k] for k in used], faces)
    return shape.connect()


def without_flat_corners(points, faces):
    near = {}
    for face in faces:
        for loop in face:
            for a, b in zip(loop, [*loop[1:], loop[0]]):
                near.setdefault(a, set()).add(b)
                near.setdefault(b, set()).add(a)

    def is_flat(k):
        if len(near[k]) != 2:
            return False
        a, b = (add(points[other], points[k], -1.0) for other in near[k])
        return cross(a, b) == (0.0, 0.0, 0.0)
    flat_ones = {k for k in near if is_flat(k)}
    return [[[k for k in loop if k not in flat_ones] for loop in face] for face in faces]


def box(size, low=(0, 0, 0)):
    a, b, c = size
    shape = cells({(0, 0, 0)}, [0, a], [0, b], [0, c])
    return moved(shape, by=low) if any(low) else shape


def corner_cut_off(size, cut, is_pointed):
    """A box with three edges cut off that meet at a corner, in a small triangle or in a point"""
    a, b, c = size
    points = [(0, 0, 0), (a, 0, 0), (0, b, 0), (0, 0, c)]
    points += [(0, b - cut, c), (0, b, c - cut), (a - cut, 0, c), (a, 0, c - cut), (a - cut, b, 0), (a, b - cut, 0)]
    normals = [(-1, 0, 0), (0, -1, 0), (0, 0, -1), (1, 0, 0), (0, 1, 0), (0, 0, 1), (0, 1, 1), (1, 0, 1), (1, 1, 0)]
    if is_pointed:
        half = cut / 2
        points += [(a - half, b - half, c - half)]
        # Where two cuts meet on a face
        points += [(a, b - cut, c - cut), (a - cut, b, c - cut), (a - cut, b - cut, c)]
    else:
        points += [(a, b - cut, c - cut), (a - cut, b, c - cut), (a - cut, b - cut, c)]
        normals.append((1, 1, 1))
    return polyhedron(points, [around(points, normal) for normal in normals])


def around(points, normal):
    """The points of a convex solid that are the furthest along a direction, counterclockwise seen from there"""
    far = max(dot(point, normal) for point in points)
    own = [k for k, point in enumerate(points) if dot(point, normal) == far]
    middle = [sum(points[k][axis] for k in own) / len(own) for axis in range(3)]
    ahead = add(points[own[0]], middle, -1)
    aside = cross(normal, ahead)
    turn = lambda k: math.atan2(dot(add(points[k], middle, -1), aside) / math.sqrt(dot(aside, aside)), dot(add(points[k], middle, -1), ahead) / math.sqrt(dot(ahead, ahead)))
    return sorted(own, key=turn)


def chamfered_box(size, cut):
    """A box whose edges are cut off, which leaves a small triangle at each corner"""
    corners = [(i, j, k) for i in (0, 1) for j in (0, 1) for k in (0, 1)]
    # Each corner has a point on each of the three faces that meet there.
    points = [tuple(size[k] * corner[k] + (0 if k == axis else cut * (1 - 2 * corner[k])) for k in range(3)) for corner in corners for axis in range(3)]
    number = lambda corner, axis: 3 * corners.index(tuple(corner)) + axis
    faces = [[number(corner, axis) for axis in range(3)] for corner in corners]
    for axis in range(3):
        one, other = (axis + 1) % 3, (axis + 2) % 3
        at = lambda **places: [places["own"] if k == axis else places["one"] if k == one else places["other"] for k in range(3)]
        for a in (0, 1):
            faces.append([number(at(own=a, one=i, other=j), axis) for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))])
            faces += [[number(at(own=k, one=a, other=b), side) for k, side in ((0, one), (1, one), (1, other), (0, other))] for b in (0, 1)]
    middle = [x / 2 for x in size]

    def outwards(face):
        a, b, c = (points[k] for k in face[:3])
        normal = cross(add(b, a, -1), add(c, a, -1))
        return face if dot(normal, add(a, middle, -1)) > 0 else face[::-1]
    return polyhedron(points, [outwards(face) for face in faces])


def rounded_box(size, radius):
    """A box whose edges and corners are all rounded: all points closer than the radius to a smaller box"""
    a, b, c = (s - 2 * radius for s in size)
    core = (a, b, c)
    shape = Shape(is_curved=True)
    r = float(radius)
    signs = [(i, j, k) for i in (0, 1) for j in (0, 1) for k in (0, 1)]
    middle = {s: tuple(r + s[n] * core[n] for n in range(3)) for s in signs}
    axes = (X, Y, Z)
    out = lambda s, n: tuple((1.0 if s[n] else -1.0) * x for x in axes[n])
    # One vertex for each corner of the inner box and each axis
    at = {(s, n): shape.vertex(add(middle[s], out(s, n), r)) for s in signs for n in range(3)}
    arcs, lines = {}, {}
    for s in signs:
        for n in range(3):
            # From one axis to the next, around the third
            m, o = (n + 1) % 3, (n + 2) % 3
            axis = unit(cross(out(s, n), out(s, m)))
            arcs[s, o] = shape.edge(at[s, n], at[s, m], ("circle", middle[s], axis, out(s, n), r))
    for s in signs:
        for o in range(3):
            if s[o]:
                continue
            t = tuple(1 if n == o else s[n] for n in range(3))
            for n in range(3):
                if n != o:
                    lines[s, o, n] = shape.edge(at[s, n], at[t, n])
    for s in signs:
        # Whether the axes of this corner turn as x, y and z do
        is_right = sum(s) % 2 == 1
        loop = [(arcs[s, 2], True), (arcs[s, 0], True), (arcs[s, 1], True)]
        if not is_right:
            loop = [(edge, False) for edge, _ in reversed(loop)]
        shape.face(("sphere", middle[s], Z, X, r), [loop], name=f"corner {len(shape.faces)}")
    for (s, o, n) in list(lines):
        m = 3 - o - n
        if m != (n + 1) % 3:
            continue
        # The quarter of a cylinder along axis o, between the directions n and m
        t = tuple(1 if k == o else s[k] for k in range(3))
        loop = [(arcs[s, o], True), (lines[s, o, m], True), (arcs[t, o], False), (lines[s, o, n], False)]
        way = cross(out(s, n), out(s, m))
        if dot(way, axes[o]) < 0:
            loop = [(edge, not along) for edge, along in reversed(loop)]
        shape.face(("cylinder", middle[s], axes[o], axes[n], r), [loop], name=f"rounding {len(shape.faces)}")
    for n in range(3):
        m, o = (n + 1) % 3, (n + 2) % 3
        for side in (0, 1):
            def corner(i, j):
                s = [0, 0, 0]
                s[n], s[m], s[o] = side, i, j
                return tuple(s)
            loop = [(lines[corner(0, 0), m, n], True), (lines[corner(1, 0), o, n], True), (lines[corner(0, 1), m, n], False), (lines[corner(0, 0), o, n], False)]
            if not side:
                loop = [(edge, not along) for edge, along in reversed(loop)]
            s = corner(0, 0)
            shape.face(("plane", shape.points[at[s, n]], out(s, n), axes[m]), [loop], name=f"side {len(shape.faces)}")
    shape.volume = a * b * c + 2 * r * (a * b + b * c + c * a) + math.pi * r * r * (a + b + c) + 4 / 3 * math.pi * r ** 3
    shape.area = 2 * (a * b + b * c + c * a) + TAU * r * (a + b + c) + 4 * math.pi * r * r
    return shape.close()
