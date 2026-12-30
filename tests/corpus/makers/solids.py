"""Families of plain solids: polyhedra, prisms, turned shapes, free-form bodies, and round holes and tubes in curved walls"""

import itertools
import math
import random

from case import either, family, many, meshed, solid, tets
from pierced import Tool, blind, dimple, flared, hole, nozzle, through_cone, through_cylinder, through_plane, through_sphere
from rings import Segment, circle, ellipse, rounded
from shapes import box, cells, chamfered_box, corner_cut_off, hull, polyhedron, prism, ring_in_two, ring_of_tube, rounded_box, turned
from splines import curve_through, rational_ball, rational_circle, solid_net, spline_box, tube
from step import X, Y, Z, Shape

TAU = 2 * math.pi


def grid(*counts):
    return set(itertools.product(*map(range, counts)))


def even(count, step=10.0):
    return [step * k for k in range(count + 1)]


def antiprism(count, radius, height, turn):
    """Two regular rings, one turned against the other, with triangles between them that fold inwards if the turn is towards the wrong side"""
    points = [(radius * math.cos(TAU * k / count), radius * math.sin(TAU * k / count), 0.0) for k in range(count)]
    points += [(radius * math.cos(TAU * k / count + turn), radius * math.sin(TAU * k / count + turn), height) for k in range(count)]
    faces = [list(range(count))[::-1], list(range(count, 2 * count))]
    for k in range(count):
        j = (k + 1) % count
        faces += [[k, j, count + k], [j, count + j, count + k]]
    return points, faces


def twisted(count, radius, height, turn):
    """The same with the other diagonals, which makes the sides hollow. With three corners this is Schönhardt's polyhedron, which needs a point inside."""
    points, faces = antiprism(count, radius, height, turn)
    faces = faces[:2]
    for k in range(count):
        j = (k + 1) % count
        faces += [[k, j, count + j], [k, count + j, count + k]]
    return polyhedron(points, faces)


def notched(count, depth, wide=0.2, gap=0.5):
    """After Chazelle: a block with thin notches from below and from above, whose edges lie close to a saddle from both sides. Any mesh of it needs
    many points inside."""
    size = count + 1.0
    points, numbers = [], {}

    def at(*place):
        if place not in numbers:
            numbers[place] = len(points)
            points.append(place)
        return numbers[place]
    low, high = -depth, size * size + depth
    faces = []
    mouths = [(k - wide, k + wide) for k in range(1, count + 1)]
    edges = [0.0, *(x for mouth in mouths for x in mouth), size]
    for a, b in zip(edges[::2], edges[1::2]):
        faces.append([at(a, 0.0, low), at(a, size, low), at(b, size, low), at(b, 0.0, low)])
        faces.append([at(0.0, a, high), at(size, a, high), at(size, b, high), at(0.0, b, high)])
    for k in range(1, count + 1):
        k = float(k)
        # A notch from below, along y, whose ridge is at z = x y
        a, b = at(k, 0.0, 0.0), at(k, size, k * size)
        for x, turn in ((k - wide, -1), (k + wide, 1)):
            c, d = at(x, 0.0, low), at(x, size, low)
            faces += [loop[::turn] for loop in ([c, a, d], [a, b, d])]
        # And one from above, along x, a little higher than the same saddle
        a, b = at(0.0, k, gap), at(size, k, k * size + gap)
        for y, turn in ((k - wide, -1), (k + wide, 1)):
            c, d = at(0.0, y, high), at(size, y, high)
            faces += [loop[::turn] for loop in ([c, a, d], [a, b, d])]
    front, back = [], []
    for k in range(1, count + 1):
        k = float(k)
        front += [at(k - wide, 0.0, low), at(k, 0.0, 0.0), at(k + wide, 0.0, low)]
        back += [at(k - wide, size, low), at(k, size, k * size), at(k + wide, size, low)]
    left, right = [], []
    for k in range(1, count + 1):
        k = float(k)
        left += [at(0.0, k - wide, high), at(0.0, k, gap), at(0.0, k + wide, high)]
        right += [at(size, k - wide, high), at(size, k, k * size + gap), at(size, k + wide, high)]
    corner = lambda x, y, z: at((0.0, size)[x], (0.0, size)[y], (low, high)[z])
    faces.append([corner(0, 0, 0), *front, corner(1, 0, 0), corner(1, 0, 1), corner(0, 0, 1)])
    faces.append([corner(0, 1, 1), corner(1, 1, 1), corner(1, 1, 0), *back[::-1], corner(0, 1, 0)])
    faces.append([corner(0, 0, 0), corner(0, 0, 1), *left, corner(0, 1, 1), corner(0, 1, 0)])
    faces.append([corner(1, 1, 0), corner(1, 1, 1), *right[::-1], corner(1, 0, 1), corner(1, 0, 0)])
    return polyhedron(points, faces)


def spiked(points, faces, height):
    """A pyramid on each face of a convex body around the origin"""
    points, found = list(points), []
    for face in faces:
        middle = [sum(points[k][n] for k in face) / len(face) for n in range(3)]
        points.append(tuple(height * x for x in middle))
        found += [[a, b, len(points) - 1] for a, b in zip(face, [*face[1:], face[0]])]
    return points, found


def random_block(seed, size, count):
    """Boxes of a grid that hang together by whole faces, without two that touch at an edge or a corner alone"""
    chance = random.Random(seed)
    filled = {(0, 0, 0)}
    while len(filled) < count:
        near = {tuple(c + (s if n == k else 0) for k, c in enumerate(cell)) for cell in filled for n in range(3) for s in (-1, 1)} - filled
        near = sorted(cell for cell in near if all(0 <= c < size for c in cell))
        filled.add(next(cell for cell in chance.sample(near, len(near)) if is_clean(filled | {cell})))
    planes = [[0.0] for _ in range(3)]
    for own in planes:
        for _ in range(size):
            own.append(own[-1] + chance.choice([5.0, 10.0, 20.0]))
    return cells(filled, *planes)


def is_clean(filled):
    """Whether the surface of these boxes is a surface at every edge and corner"""
    for cell in {tuple(c + d for c, d in zip(cell, shift)) for cell in filled for shift in itertools.product((-1, 0), repeat=3)}:
        around = [tuple(c + d for c, d in zip(cell, shift)) for shift in itertools.product((0, 1), repeat=3)]
        for has in (True, False):
            own = {box for box in around if (box in filled) == has}
            if not own:
                continue
            seen, new = set(), [min(own)]
            while new:
                box = new.pop()
                if box in seen:
                    continue
                seen.add(box)
                new += [other for other in own - seen if sum(map(abs, (a - b for a, b in zip(box, other)))) == 1]
            if seen != own:
                return False
    return True


def polyhedra():
    family("polyhedra")
    solid("cube", "a cube, the plainest solid", box((10, 10, 10)), sizes=("2", "1/4", "1/20"), hex="mapped")
    solid("brick", "three different sides", box((10, 25, 40)), hex="mapped")
    solid("plate_flat", "a plate a hundred times as wide as thick", box((100, 100, 1)), sizes=("1/10", "1/40"), hex="mapped")
    flat = [meshed("size 1/50", "through 0", "across 0", f"elements {shape}") for shape in ("tet4", "tet10")]
    solid("foil", "a plate two thousand times as wide as thick", box((100, 100, 0.05)), hex="mapped",
          runs=[*many("1/10", "elements as long as it is thick are 100 x 100 x 7 / 0.05^2, 28 million, and the job doesn't ask for longer ones"), *flat])
    solid("rod_square", "a bar a thousand times as long as wide", box((1000, 1, 1)), sizes=("1/10", "1/400"), hex="mapped")
    s = 1 / math.sqrt(3)
    tetrahedron = [(1, 1, 1), (1, -1, -1), (-1, 1, -1), (-1, -1, 1)]
    four = [[0, 1, 2], [0, 3, 1], [0, 2, 3], [1, 3, 2]]
    solid("tetrahedron", "regular", polyhedron(tetrahedron, four), sizes=("1", "1/3", "1/10"), hex="blocks")
    eight = [(10, 0, 0), (0, 10, 0), (0, 0, 10), (-10, 0, 0), (0, -10, 0), (0, 0, -10)]
    octahedron = [[0, 1, 2], [1, 3, 2], [3, 4, 2], [4, 0, 2], [1, 0, 5], [3, 1, 5], [4, 3, 5], [0, 4, 5]]
    solid("octahedron", "regular", polyhedron(eight, octahedron), hex="blocks")
    solid("chamfered_block", "a block whose edges are cut off, with a triangle at each corner", chamfered_box((40, 30, 20), 5), hex="blocks")
    solid("chamfered_corner", "three edges cut off that meet in a triangle", corner_cut_off((40, 30, 20), 8, False), hex="blocks")
    solid("mitred_corner", "three edges cut off that meet in a point", corner_cut_off((40, 30, 20), 8, True), hex="blocks")
    solid("star_of_eight", "a pyramid on each face of an octahedron", polyhedron(*spiked(eight, octahedron, 2.0)))
    solid("star_of_needles", "sharp spikes on an octahedron, ten times as high as it", polyhedron(*spiked(eight, octahedron, 30.0)), sizes=("1/10",))
    solid("star_hollow", "an octahedron whose faces are pushed inwards", polyhedron(*spiked(eight, octahedron, 0.4)))
    golden = (1 + math.sqrt(5)) / 2
    twenty = [p for a in (-1, 1) for b in (-golden, golden) for p in ((0.0, a, b), (a, b, 0.0), (b, 0.0, a))]
    solid("icosahedron", "twenty triangles", hull([tuple(10.0 * x for x in p) for p in twenty]))
    solid("pyramid", "on a square", polyhedron([(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 10, 0), (5, 5, 12)], [[3, 2, 1, 0], [0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]),
          hex="no")
    solid("frustum", "a pyramid without its tip", polyhedron(
        [(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 10, 0), (3, 3, 8), (7, 3, 8), (7, 7, 8), (3, 7, 8)],
        [[3, 2, 1, 0], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]]), hex="mapped")
    base, over = [(0, 0), (10, 0), (17, 7), (7, 7)], (21, 9)
    leaning = [(x, y, 0) for x, y in base] + [(x + over[0], y + over[1], 5) for x, y in base]
    sides = [[4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]]
    solid("block_leaning", "six flat sides, and the top is far off to a side: whatever fills it has poor corners", polyhedron(leaning, [[3, 2, 1, 0], *sides]), hex="mapped")
    plate = [(x, y, z) for z in (0, -8) for x, y in ((-8, -8), (25, -8), (25, 15), (-8, 15))]
    solid("block_leaning_on_plate", "the same block on a plate, from which one cut parts it", polyhedron(
        leaning + plate, [*sides, [[8, 9, 10, 11], [3, 2, 1, 0]], [15, 14, 13, 12], [12, 13, 9, 8], [13, 14, 10, 9], [14, 15, 11, 10], [15, 12, 8, 11]]), hex="blocks")
    solid("prism_of_three", "a wedge element as a part", prism([[(0, 0), (10, 0), (0, 10)]], 20.0), hex="swept")
    for degrees in (30, 50, 58):
        solid(f"twisted_{degrees}", f"Schönhardt's polyhedron, turned by {degrees} degrees: no mesh of it can do without a point inside",
              twisted(3, 10.0, 12.0, -math.radians(degrees)), sizes=("1", "1/10"))
    solid("twisted_six", "the same kind of body with six corners", twisted(6, 10.0, 12.0, -math.radians(25)))
    solid("notched_2", "after Chazelle: thin notches from below and above whose edges nearly meet along a saddle", notched(2, 4.0))
    solid("notched_4", "the same with four notches each", notched(4, 6.0), sizes=("1", "1/10"))
    for height, name in ((1e-1, "1"), (1e-3, "3")):
        solid(f"flat_tetrahedron_{name}", f"four corners nearly in one plane: {height} high and 10 wide",
              polyhedron([(0, 0, 0), (10, 0, 0), (0, 10, 0), (3, 3, height)], [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]]), sizes=("1/4",))
    for long, name in ((100, "2"), (10000, "4")):
        solid(f"needle_{name}", f"a tetrahedron {long} times as long as wide", polyhedron([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0.3, 0.3, long)], [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]]),
              sizes=("1/10",))
    for degrees in (10, 1, 0.1):
        solid(f"blade_{str(degrees).replace('.', '_')}", f"two faces that meet at {degrees} degrees", prism([[(0, 0), (20, 0), (20, 20 * math.tan(math.radians(degrees)))]], 10.0),
              hex="swept" if degrees > 5 else None)
    for part, name in ((1e-2, "2"), (1e-4, "4"), (1e-6, "6")):
        cut = 10 * part
        points = [(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 10, 0), (0, 0, 10), (10, 0, 10), (0, 10, 10), (10, 10, 10 - cut), (10 - cut, 10, 10), (10, 10 - cut, 10)]
        solid(f"cut_corner_{name}", f"a cube that lost a corner of {part} of its width", polyhedron(
            points, [[3, 2, 1, 0], [0, 1, 5, 4], [3, 0, 4, 6], [1, 2, 7, 9, 5], [2, 3, 6, 8, 7], [4, 5, 9, 8, 6], [7, 8, 9]]), sizes=("1/5",))
    solid("split_faces", "a cube whose sides are nine faces each, all in one plane", cells(grid(3, 3, 3), *[even(3)] * 3, whole_faces=False), hex="mapped")
    solid("split_faces_uneven", "the same with strips a thousandth as wide as the rest", cells(grid(3, 3, 3), *[[0, 10, 10.01, 20]] * 3, whole_faces=False),
          runs=many("1/10", "twelve strips of 20 x 0.01 take about 4 million elements"))
    for far, name in ((1.0, "1"), (1e-3, "4")):
        solid(f"point_on_edge_{name}", f"a cube with a vertex in the middle of an edge, {far} from its end", polyhedron(
            [(0, 0, 0), (10, 0, 0), (10, 10, 0), (0, 10, 0), (0, 0, 10), (10, 0, 10), (10, 10, 10), (0, 10, 10), (far, 0, 0)],
            [[3, 2, 1, 8, 0], [4, 5, 6, 7], [0, 8, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]]), sizes=("1/5",))
    for seed, count in ((1, 8), (2, 14), (3, 24), (4, 40)):
        chance = random.Random(seed)
        solid(f"hull_{count}", f"the convex hull of {count} random points", hull([tuple(chance.uniform(-10, 10) for _ in range(3)) for _ in range(count)]))
    menger = {cell for cell in grid(3, 3, 3) if sum(c == 1 for c in cell) < 2}
    solid("sponge_1", "a cube with three square holes that cross", cells(menger, *[even(3)] * 3), hex="mapped")
    second = {cell for cell in grid(9, 9, 9) if tuple(c // 3 for c in cell) in menger and tuple(c % 3 for c in cell) in menger}
    solid("sponge_2", "Menger's sponge of the second step, with 81 tunnels", cells(second, *[even(9)] * 3), sizes=("1/12",), hex="mapped")
    solid("cage", "the twelve edges of a cube as thin bars", cells({c for c in grid(3, 3, 3) if sum(x == 1 for x in c) < 2}, *[[0, 1, 19, 20]] * 3), hex="mapped")
    solid("cavity", "a cube with a cubic cavity", cells(grid(3, 3, 3) - {(1, 1, 1)}, *[even(3)] * 3), hex="mapped")
    solid("cavity_thin", "a cavity whose wall is a five hundredth of the cube", cells(grid(3, 3, 3) - {(1, 1, 1)}, *[[0, 0.1, 49.9, 50]] * 3),
          runs=[*many("1/10", "elements as long as it is thick are 6 x 50 x 50 x 7 / 0.1^2, 10 million"), *flat])
    solid("cavities", "eight cavities", cells(grid(5, 5, 5) - {c for c in grid(5, 5, 5) if all(x % 2 for x in c)}, *[even(5)] * 3), hex="mapped")
    solid("staircase", "ten steps", cells({(i, 0, k) for i in range(10) for k in range(i + 1)}, even(10), [0, 30], even(10)), hex="mapped")
    solid("comb", "ten teeth, thin and close to each other", cells({(i, j, 0) for i in range(21) for j in range(2) if j == 0 or i % 2 == 0}, even(21, 1), [0, 5, 30], [0, 10]),
          hex="mapped")
    solid("slit", "a block with a slit as narrow as a thousandth of it", cells(grid(3, 2, 1) - {(1, 1, 0)}, [0, 10, 10.02, 20], [0, 5, 20], [0, 10]), hex="mapped",
          runs=[*tets(), meshed("size 1/10", "across 0", "elements tet10")])
    solid("pit", "a deep and narrow pocket", cells(grid(3, 3, 2) - {(1, 1, 1)}, [0, 9, 11, 20], [0, 9, 11, 20], [0, 1, 40]), hex="mapped")
    solid("cross_of_three", "three bars through one point", cells({(1, 1, 1), (0, 1, 1), (2, 1, 1), (1, 0, 1), (1, 2, 1), (1, 1, 0), (1, 1, 2)}, *[[0, 20, 24, 44]] * 3), hex="mapped")
    maze = ["#########", "#.....#.#", "#.###.#.#", "#...#...#", "###.#.###", "#...#...#", "#.#####.#", "#.......#", "#########"]
    solid("maze", "walls that wind between two plates", cells(
        {(i, j, 0) for i in range(9) for j in range(9)} | {(i, j, 1) for i in range(9) for j in range(9) if maze[j][i] == "#"},
        [0, 1, 8, 9, 16, 17, 24, 25, 32, 33], [0, 1, 8, 9, 16, 17, 24, 25, 32, 33], [0, 1, 10]), sizes=("1/12",), hex="mapped")
    for seed, size, count in ((11, 3, 9), (12, 4, 20), (13, 5, 45), (14, 6, 90)):
        solid(f"blocks_{count}", f"{count} boxes of different sizes that hang together at random", random_block(seed, size, count), hex="mapped")
    corners = 6
    points = []
    for k in range(corners):
        c, s = math.cos(TAU * k / corners), math.sin(TAU * k / corners)
        points += [(r * c, r * s, z) for r, z in ((20, 0), (30, 0), (30, 8), (20, 8))]
    faces = [[4 * k + i, 4 * ((k + 1) % corners) + i, 4 * ((k + 1) % corners) + (i + 1) % 4, 4 * k + (i + 1) % 4] for k in range(corners) for i in range(4)]
    solid("ring_of_six", "a ring with flat sides", polyhedron(points, faces), hex="swept")


def gear(teeth, inner, outer):
    corners = []
    for k in range(teeth):
        for part, r in ((0.0, inner), (0.3, inner), (0.4, outer), (0.9, outer)):
            angle = TAU * (k + part) / teeth
            corners.append((r * math.cos(angle), r * math.sin(angle)))
    return corners


def prisms():
    family("prisms")
    solid("disc", "a cylinder", prism([circle((0, 0), 10)], 8.0), sizes=("1/3", "1/10", "1/30"), hex="swept")
    solid("coin", "a cylinder a hundred times as wide as high", prism([circle((0, 0), 50)], 1.0), hex="swept")
    solid("wire", "a cylinder five hundred times as long as wide", prism([circle((0, 0), 1)], 1000.0), hex="swept")
    solid("washer", "a plate with one round hole", prism([circle((0, 0), 10), circle((0, 0), 5)], 3.0), hex="swept")
    for gap, name in ((0.5, "20"), (0.05, "200"), (0.005, "2000")):
        solid(f"washer_eccentric_{name}", f"a hole that comes as close as {gap} to the rim of a disc of 10", prism([circle((0, 0), 10), circle((5 - gap, 0), 5)], 3.0),
              sizes=("1/10",), hex="swept")
    solid("plate_one_hole", "a plate with a hole in its middle", prism([[(0, 0), (40, 0), (40, 30), (0, 30)], circle((20, 15), 6)], 5.0), sizes=("1/5", "1/10", "1/30"), hex="swept")
    solid("plate_tiny_hole", "a hole a five hundredth as wide as the plate", prism([[(0, 0), (100, 0), (100, 100), (0, 100)], circle((40, 60), 0.1)], 5.0), hex="swept")
    solid("plate_25_holes", "holes in rows", prism([[(0, 0), (60, 0), (60, 60), (0, 60)], *(circle((10 + 10 * i, 10 + 10 * j), 3) for i in range(5) for j in range(5))], 4.0), hex="swept")
    for gap, name in ((0.2, "50"), (0.01, "1000")):
        solid(f"holes_close_{name}", f"two holes of 10 with {gap} between them", prism([[(0, 0), (50, 0), (50, 30), (0, 30)], circle((20 - gap / 2, 15), 5), circle((30 + gap / 2, 15), 5)], 5.0), hex="swept")
        solid(f"hole_at_edge_{name}", f"a hole of 10 that leaves {gap} of the plate beside it", prism([[(0, 0), (40, 0), (40, 30), (0, 30)], circle((20, 5 + gap), 5)], 5.0), hex="swept")
    solid("stadium", "two half circles with lines between them", prism([[(0, 0), (20, 0), ("arc", (20, 5), 1), (20, 10), (0, 10), ("arc", (0, 5), 1)]], 4.0), hex="swept")
    solid("slot", "a plate with a long hole", prism([[(-10, -10), (30, -10), (30, 20), (-10, 20)], [(0, 0), (20, 0), ("arc", (20, 5), 1), (20, 10), (0, 10), ("arc", (0, 5), 1)]], 4.0), hex="swept")
    solid("rounded_plate", "round corners", prism([rounded([(0, 0), (40, 0), (40, 30), (0, 30)], 5.0)], 5.0), hex="swept")
    solid("rounded_plate_fine", "round corners with a radius of a four hundredth of the plate", prism([rounded([(0, 0), (40, 0), (40, 30), (0, 30)], 0.1)], 5.0), hex="swept")
    solid("gear", "24 teeth and a bore", prism([gear(24, 18.0, 22.0), circle((0, 0), 6)], 6.0), hex="swept")
    points = [(r * math.cos(TAU * k / 10), r * math.sin(TAU * k / 10)) for k, r in enumerate([20.0, 5.0] * 5)]
    solid("star", "five sharp points", prism([points], 5.0), hex="swept")
    solid("polygon_100", "a hundred flat sides that look like a cylinder", prism([[(20 * math.cos(TAU * k / 100), 20 * math.sin(TAU * k / 100)) for k in range(100)]], 10.0), hex="swept")
    reach = 10 * math.sqrt(3)
    centres = [(10.0, 0.0), (0.0, reach), (-10.0, 0.0)]
    solid("cusps", "what is left between three round bars that touch: its faces meet at an angle of zero", prism(
        [[(0, 0), ("arc", centres[0], -1), (5.0, reach / 2), ("arc", centres[1], -1), (-5.0, reach / 2), ("arc", centres[2], -1)]], 10.0), sizes=("1/10",))
    solid("lens", "two arcs", prism([[(0.0, -8.0), ("arc", (-6.0, 0.0), 1), (0.0, 8.0), ("arc", (6.0, 0.0), 1)]], 6.0), hex="swept")
    solid("crescent", "two arcs that are bent the same way, with sharp tips", prism([[(0.0, -8.0), ("arc", (0.0, 0.0), 1), (0.0, 8.0), ("arc", (-6.0, 0.0), -1)]], 6.0), hex="swept")
    # The arc turns by 8 degrees, so with a coarse size both sides of the shaving want one segment each.
    solid("shaving", "a flat arc and its chord, like what a plane takes off a round bar", prism([[(0.0, -8.0), ("arc", (-115.0, 0.0), 1), (0.0, 8.0)]], 6.0), runs=tets(("1/1",), "smallest 1/1") + tets(), hex="swept")
    def split_ring(gap):
        outer, inner = math.sqrt(400 - gap ** 2), math.sqrt(225 - gap ** 2)
        return [(outer, gap), ("arc", (0, 0), 1), (outer, -gap), (inner, -gap), ("arc", (0, 0), -1), (inner, gap)]
    solid("ring_with_slit", "a ring that is open by 0.02", prism([split_ring(0.01)], 6.0), hex="swept")
    solid("keyhole", "a round hole that goes on into a slot", prism(
        [[(-20, -30), (20, -30), (20, 20), (-20, 20)], [(-3, -15), (3, -15), (3, -4), ("arc", (0, 0), 1), (-3, -4)]], 5.0), hex="swept")
    solid("ellipse_plate", "an ellipse with an elliptic hole across it", prism([ellipse((0, 0), (30, 20)), ellipse((0, 0), (5, 15), 0.2)], 5.0), hex="swept")
    solid("ellipse_thin", "an ellipse twenty times as long as wide", prism([ellipse((0, 0), (40, 2))], 5.0))
    outline = curve_through(lambda t: ((20 + 6 * math.cos(TAU * t) + 2 * math.cos(3 * TAU * t)) * math.cos(TAU * t), (20 + 6 * math.cos(TAU * t)) * math.sin(TAU * t)), 12)
    solid("cam", "a free curve as its outline", prism([[Segment("spline", outline[2][0], outline[2][-1], spline=(3, outline[2], outline[3]))], circle((3, 0), 5)], 8.0), hex="swept")
    # A parabola from the right to the left, in two parts. The parameter runs 97 times as fast through the second one.
    top, slope = lambda x: 1 + 0.02 * x * (10 - x), lambda x: 0.02 * (10 - 2 * x)
    inner = [((a + b) / 2, top(a) + slope(a) * (b - a) / 2) for a, b in ((10.0, 9.8), (9.8, 0.0))]
    curve = ("spline", 2, [inner[0], (9.8, top(9.8)), inner[1]], [0.0] * 3 + [1.99] * 2 + [3.0] * 3)
    solid("strip_uneven", "a strip below a curve whose parameter suddenly runs much faster", prism([[(0, 0), (10, 0), (10, 1), curve, (0, 1)]], 0.2), sizes=("1/120",), hex="swept")
    solid("beam_i", "a rolled section, with its roundings", prism(
        [rounded([(-50, 0), (50, 0), (50, 8), (3, 8), (3, 92), (50, 92), (50, 100), (-50, 100), (-50, 92), (-3, 92), (-3, 8), (-50, 8)], [0, 0, 0, 12, 12, 0, 0, 0, 0, 12, 12, 0])], 400.0),
        sizes=("1/20",), hex="swept")
    solid("tubesheet_61", "61 holes on triangles", prism([circle((0, 0), 50), *(circle(at, 3.8) for at in triangles(4, 10.0))], 12.0), sizes=("1/12",), hex="swept")
    inside, outside = [(6.0, 0.0)], [(8.0, 0.0)]
    for k in range(5):
        # Half circles around two centres in turn, each 2 wider than the one before
        centre, sign = ((0.0, 0.0), -1) if k % 2 == 0 else ((2.0, 0.0), 1)
        for own, radius in ((inside, 6.0 + 2 * k), (outside, 8.0 + 2 * k)):
            own += [("arc", centre, 1), (centre[0] + sign * radius, 0.0)]
    back = [("arc", item[1], -1) if isinstance(item[0], str) else item for item in reversed(inside)]
    solid("spiral", "a strip that winds around itself", prism([outside + back], 6.0), sizes=("1/15",), hex="swept")
    solid("wedge_curved", "a sector of a disc with an angle of 15 degrees", prism([[(0, 0), (20, 0), ("arc", (0, 0), 1), (20 * math.cos(math.radians(15)), 20 * math.sin(math.radians(15)))]], 5.0), hex="swept")


def triangles(reach, step):
    """Places in a pattern of triangles: a hexagon with `reach` steps along each side"""
    return [(step * (i + j / 2), step * j * math.sqrt(3) / 2) for i in range(-reach, reach + 1) for j in range(-reach, reach + 1) if abs(i + j) <= reach]


def turned_shapes():
    family("turned")
    half = lambda r, z=0.0: [(0, z - r), ("arc", (0, z), 1), (0, z + r)]
    solid("ball", "a sphere", turned([half(10)]), sizes=("1/3", "1/10", "1/30"), hex="blocks")
    solid("ball_hollow", "a thick hollow sphere", turned([half(10), half(6)]), hex="blocks")
    for t, name in ((1.0, "10"), (0.1, "100")):
        solid(f"ball_shell_{name}", f"a hollow sphere of 10 with a wall of {t}", turned([half(10), half(10 - t)]), sizes=("1/10",), hex="blocks")
    solid("ball_half", "half a sphere", turned([[(0, 0), (10, 0), ("arc", (0, 0), 1), (0, 10)]]), hex="blocks")
    solid("ball_cap_flat", "a slice of a large sphere, a hundred times as wide as high", turned([cap(50.0, 1.0)]), sizes=("1/10",))
    solid("ball_almost_whole", "a sphere that lost a slice of a thousandth", turned([[(0, -9.99), (math.sqrt(100 - 9.99 ** 2), -9.99), ("arc", (0, 0), 1), (0, 10)]]))
    solid("ball_offset_cavity", "a cavity that comes close to the outside", turned([half(10), half(5, 4.9)]))
    solid("napkin_ring", "a sphere with a wide hole through it", turned([[(8, -6), ("arc", (0, 0), 1), (8, 6)]]), hex="turned")
    solid("ball_bored", "half a sphere with a hole along its axis", turned([[(3, 0), (20, 0), ("arc", (0, 0), 1), (3, math.sqrt(391))]], 0), hex="blocks")
    solid("ball_on_rod", "half a sphere on the end of a rod", turned([[(0, 0), (20, 0), ("arc", (0, 0), 1), (5, math.sqrt(375)), (5, 30), (0, 30)]], 0), hex="blocks")
    solid("cone", "with its tip", turned([[(0, 0), (10, 0), (0, 20)]]), sizes=("1/5", "1/10", "1/30"), hex="blocks")
    solid("cone_needle", "a cone with a half angle of one degree", turned([[(0, 0), (1, 0), (0, 1 / math.tan(math.radians(1)))]]))
    solid("cone_flat", "a cone with a half angle of 88 degrees", turned([[(0, 0), (50, 0), (0, 50 * math.tan(math.radians(2)))]]))
    solid("cone_double", "two cones on each other", turned([[(0, -10), (8, 0), (0, 10)]]))
    solid("cone_hole", "a hole that ends as a cone", turned([[(0, 0), (10, 0), (10, 20), (3, 20), (3, 8), (0, 5)]]), hex="turned")
    solid("cone_frustum", "a cone without its tip", turned([[(0, 0), (10, 0), (4, 15), (0, 15)]]), hex="swept")
    solid("cone_tiny_top", "a cone cut so near its tip that the end is a thousandth as wide as the foot", turned([[(0, 0), (10, 0), (0.01, 19.98), (0, 19.98)]]))
    solid("hourglass", "two cones joined by a neck of a hundredth", turned([[(0, 0), (10, 0), (0.1, 10), (10, 20), (0, 20)]]), hex="swept")
    solid("torus", "a ring with a round section", ring_of_tube(20, 5), sizes=("1/5", "1/10", "1/30"), hex="swept")
    solid("torus_fat", "a ring whose hole is a hundredth as wide", ring_of_tube(10.05, 10), hex="swept")
    solid("torus_slender", "a ring a hundred times as wide as thick", ring_of_tube(100, 1), hex="swept")
    solid("torus_hollow", "a ring made of tube", ring_of_tube(20, 5, 4), hex="swept")
    solid("torus_no_seam", "a ring whose surface has no edge at all in the file", ring_of_tube(20, 5, cuts=0), hex="swept")
    solid("o_ring", "a ring whose section is a spline, in an inner and an outer face with edges that go around it in two arcs each",
          ring_in_two(20, 5, rational_circle((20, 0, 0), (0, -1, 0), X, 5)), hex="swept")
    solid("capsule", "a cylinder between two half spheres", turned([[(0, -10), ("arc", (0, 0), 1), (10, 0), (10, 30), ("arc", (0, 30), 1), (0, 40)]]), hex="blocks")
    solid("egg", "a sphere drawn long", turned([[(0, -20), ("ellipse", (0, 0), (10, 20), 0.0, 1), (0, 20)]]), hex="blocks")
    solid("disc_elliptic", "a sphere pressed flat, with a sharp bend all around", turned([[(0, -2), ("ellipse", (0, 0), (30, 2), 0.0, 1), (0, 2)]]))
    solid("pulley", "grooves of different shapes", turned([[(5, 0), (20, 0), (20, 4), (15, 8), (20, 12), (20, 14), ("arc", (20, 17), -1), (20, 20), (20, 24), (5, 24)]]), hex="turned")
    solid("bearing_ring", "a ring with a round track", turned([[(20, 0), (28, 0), (28, 12), (20, 12), (20, 9), ("arc", (18, 6), -1), (20, 3)]]), hex="turned")
    solid("bottle", "a neck, a shoulder and a hollow bottom", turned([rounded([(0, 3), (12, 0), (15, 0), (15, 30), (5, 40), (5, 50), (4, 50), (4, 39.5), (14, 29.5), (14, 4.5), (0, 4.5)],
                                                                       [0, 0, 1.5, 6, 4, 0, 0, 5, 5, 0.8, 0])]), sizes=("1/15",), hex="turned")
    profile = [(5, 0), (9, 0), (9, 12), (5, 12)]
    for degrees in (1, 30, 90, 180, 270, 359):
        angle = math.radians(degrees)
        solid(f"sector_{degrees}", f"a ring that is turned by {degrees} degrees only", turned([profile], 2 if degrees > 180 else 1, angle), hex="mapped")
    solid("melon_slice", "a sphere turned by 40 degrees: both flat sides meet along the axis", turned([half(10)], 1, math.radians(40)))
    solid("cake_slice", "a cylinder turned by 25 degrees", turned([[(0, 0), (10, 0), (10, 5), (0, 5)]], 1, math.radians(25)), hex="swept")
    solid("elbow", "a bend of pipe", turned([[*circle_items((30, 0), 5)], [*circle_items((30, 0), 4)]], 1, math.radians(90)), hex="swept")
    solid("elbow_solid", "a bend of a round bar by 200 degrees", turned([[*circle_items((12, 0), 5)]], 2, math.radians(200)), hex="swept")
    for cuts in (0, 2, 3):
        name = {0: "no_seam", 2: "two_faces", 3: "three_faces"}[cuts]
        about = {0: "faces that go all around without an edge", 2: "each turned face in two halves", 3: "each turned face in three parts"}[cuts]
        solid(f"mixed_{name}", about, turned([[(0, 0), (10, 0), (10, 5), ("arc", (12, 5), -1), (12, 7), (15, 7), (8, 20), (3, 20), (3, 12), ("arc", (0, 12), -1), (0, 9)]], cuts))


def cap(wide, high):
    """The profile of a slice of a sphere on a plane"""
    radius = (wide ** 2 + high ** 2) / (2 * high)
    return [(0, 0), (wide, 0), ("arc", (0, high - radius), 1), (0, high)]


def circle_items(centre, radius):
    return [(centre[0] + radius, centre[1]), ("arc", centre, 1), (centre[0] - radius, centre[1]), ("arc", centre, 1)]


def shafts():
    """Turned solids with material on their axis, which are swept neither along it nor around it as they are, and pits that are like that"""
    family("turned")
    drill = 5 / math.sqrt(3)
    groove = lambda r, z, deep: [(r, z - deep), ("arc", (r, z), -1), (r, z + deep)]
    solid("shaft_with_grooves", "two round grooves, a shoulder and a ring", turned([[(0, 0), (15, 0), *groove(15, 20, 2), (15, 40), (20, 40), (20, 50), (15, 50), *groove(15, 65, 3), (15, 80), (0, 80)]]), hex="turned")
    solid("pin_with_round_ends", "a pin with flat domes and a neck", turned([[(0, -3), ("arc", (0, (100 - 9) / 6), 1), (10, 0), (10, 20), (6, 24), (6, 40), (10, 44), (10, 60), ("arc", (0, 60 - (100 - 9) / 6), 1), (0, 63)]]), hex="turned")
    solid("bar_with_round_pits", "half a ball is missing at both ends", turned([[(0, 5), ("arc", (0, 0), -1), (5, 0), (12, 0), (12, 40), (8, 40), ("arc", (0, 40), -1), (0, 32)]]), hex="turned")
    solid("center_drilled", "a shaft with the holes of a lathe in both ends", turned([[(0, 4 + drill / 2.5), (2, 4), (2, 3), (5, 0), (18, 0), (18, 60), (5, 60), (2, 57), (2, 56), (0, 56 - drill / 2.5)]]), hex="turned")
    solid("thermowell", "a closed tube that gets narrower, with a flange", turned([[(0, 0), (8, 0), (10, 90), (25, 90), (25, 102), (4, 102), (4, 9), (0, 9 - 4 / math.sqrt(3))]]), hex="turned")
    solid("plug_with_tip", "a cone on a shaft with a groove", turned([[(0, -4), (10, 0), *groove(10, 12, 1.5), (10, 30), (0, 30)]]), hex="turned")
    solid("knob", "a ball on a foot", turned([[(0, 0), (12, 0), (12, 4), (5, 8), (5, 12), ("arc", (0, 12 + math.sqrt(75)), 1), (0, 22 + math.sqrt(75))]]), hex="turned")
    solid("ball_with_groove", "a groove around the middle of a ball", turned([[(0, -20), ("arc", (0, 0), 1), (math.sqrt(400 - 9), -3), (16, -3), (16, 3), (math.sqrt(400 - 9), 3), ("arc", (0, 0), 1), (0, 20)]]), hex="turned")
    plate = lambda: prism([[(0, 0), (80, 0), (80, 60), (0, 60)]], 15.0)
    solid("plate_with_dimple", "half a ball is missing in the middle of a plate", dimple(plate(), 5, 40, 30, 15.0, 9), hex="turned")
    solid("plate_with_dimples", "four of different sizes", dimple(dimple(dimple(dimple(plate(), 5, 18, 16, 15.0, 6), 5, 58, 15, 15.0, 9), 5, 22, 44, 15.0, 8), 5, 60, 43, 15.0, 4), hex="turned")
    flare = flared(prism([[(0, 0), (34, 0), (34, 20), (0, 20)]], 5.0), 4, 5, 8.5, 10, 5.0, 3, 0.3, 3, 1.5)
    solid("plate_with_flare", "a bored boss with a fillet around its foot, and a hole from the edge", blind(flare, Tool((34.0, 10.0, 2.5), (-1.0, 0.0, 0.0)), 1.5, 1, 14.0), hex="turned")


def freeform():
    family("freeform")

    def body(name, about, of, counts, sizes=("1/10",), runs=None, hex="mapped"):
        solid(name, about, spline_box(*solid_net(of, counts)), sizes=sizes, runs=runs, hex=hex)
    body("bump", "a block with one soft hill", lambda u, v, w: (40 * u, 30 * v, w * (8 + 6 * math.exp(-20 * ((u - 0.5) ** 2 + (v - 0.4) ** 2)))), (6, 6, 0))
    body("waves", "a block with waves on top", lambda u, v, w: (40 * u, 40 * v, w * (8 + 2 * math.sin(3 * TAU * u) * math.sin(2 * TAU * v))), (12, 8, 0), sizes=("1/10", "1/25"))
    body("ripples", "waves much finer than the elements asked for", lambda u, v, w: (40 * u, 10 * v, w * (5 + 0.3 * math.sin(20 * TAU * u))), (80, 0, 0), sizes=("1/5",))
    body("saddle", "a surface that bends both ways", lambda u, v, w: (30 * u, 30 * v, 20 * w + 24 * (u - 0.5) ** 2 - 24 * (v - 0.5) ** 2), (2, 2, 0))
    body("panel_thin", "a bent panel, a hundredth as thick as wide", lambda u, v, w: (100 * u, 100 * v, w + 12 * math.sin(math.pi * u) * math.sin(math.pi * v)), (4, 4, 0))

    def twist(turns, wide, thick, long):
        def of(u, v, w):
            angle = TAU * turns * w
            x, y = wide * (u - 0.5), thick * (v - 0.5)
            return (x * math.cos(angle) - y * math.sin(angle), x * math.sin(angle) + y * math.cos(angle), long * w)
        return of
    body("twist_quarter", "a square bar twisted by 90 degrees", twist(0.25, 10, 10, 40), (0, 0, 4))
    body("twist_whole", "a flat bar twisted by a whole turn", twist(1.0, 20, 4, 60), (0, 0, 16))

    def coil(turns, radius, rise, thick):
        def of(u, v, w):
            angle = TAU * turns * w
            r = radius + thick * (u - 0.5)
            return (r * math.cos(angle), r * math.sin(angle), rise * turns * w + thick * (v - 0.5))
        return of
    # Its first two ways and the third turn as x, y and z do only with the first two in this order.
    body("coil", "three turns of a spring with a square section", lambda u, v, w: coil(3, 20, 8, 4)(v, u, w), (0, 0, 36), sizes=("1/12",))
    body("coil_tight", "a spring whose turns are a hundredth of its wire apart", lambda u, v, w: coil(2, 20, 4.04, 4)(v, u, w), (0, 0, 24), sizes=("1/12",))
    body("arch", "a bar bent over 180 degrees", lambda u, v, w: ((20 + 4 * u) * math.cos(math.pi * w), 10 * v, (20 + 4 * u) * math.sin(math.pi * w)), (0, 0, 8))
    round_at = lambda x, y, r: lambda u, z: (x + r * math.cos(TAU * u), y + r * math.sin(TAU * u), z)

    def vase(more):
        return lambda u, v: (*(r * (10 + more + 4 * math.sin(4 * v)) for r in (math.cos(TAU * u), math.sin(TAU * u))), 40 * v)
    solid("vase", "a free surface that closes", tube(vase(0), (12, 6)))
    solid("vase_hollow", "the same as a tube", tube(vase(1), (12, 6), vase(0)), hex="swept")
    solid("vase_no_seam", "the same without the edge where the surface closes", tube(vase(1), (12, 6), vase(0), seams=False), hex="swept")
    solid("reducer_eccentric", "a tube from one circle to a smaller one beside it",
          tube(lambda u, v: round_at(4 * v * v * (3 - 2 * v), 0, 12 - 4 * v * v * (3 - 2 * v))(u, 30 * v), (12, 4),
               lambda u, v: round_at(4 * v * v * (3 - 2 * v), 0, 11 - 4 * v * v * (3 - 2 * v))(u, 30 * v)), hex="swept")

    def star_column(u, v):
        angle, r = TAU * (u + 0.15 * v), 10 + 2.5 * math.cos(5 * TAU * u)
        return (r * math.cos(angle), r * math.sin(angle), 30 * v)
    solid("star_column", "a twisted column with five ridges", tube(star_column, (40, 4)), hex="swept")

    def bend(more):
        return lambda u, v: (15 * math.sin(math.pi * v) ** 2 + (5 + more) * math.cos(TAU * u), (5 + more) * math.sin(TAU * u), 50 * v)
    solid("tube_bent", "a tube that leans out and comes back", tube(bend(1), (12, 8), bend(0)), hex="swept")
    # The outer side of a thinner tube alone. With finer sides its skin has folds.
    solid("rod_bent", "a round bar that leans out and comes back", tube(bend(-3), (12, 8)), hex="swept", runs=[*tets(), meshed("size 1/10", "turn 20", "elements tet4")])
    solid("ball_rational", "a sphere as one rational spline with poles", rational_ball(10.0), hex="blocks")
    # A net of degree 1 with a fold along a line of its own knots
    roof = [[[(x, y, z * w) for w in (0, 1)] for y in (0.0, 20.0)] for x, z in ((0.0, 5.0), (10.0, 12.0), (20.0, 5.0))]
    shape = spline_box(roof, [1, 1, 1], [[0.0, 0.0, 1.0, 2.0, 2.0], [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]])
    solid("roof_in_one_face", "a face with a sharp fold in its middle where the file has no edge", shape, hex="mapped",
          runs=[either("creased-surface", "size 1/10", f"elements {kind}", why="ISO 10303-42 wants an edge there, so a refusal that says so is as good as a mesh with the fold")
                for kind in ("tet4", "tet10")])


def pipe(outer, inner, length, cuts=0):
    """Its outside is face 1 and its inside face 3."""
    return turned([[(inner, 0), (outer, 0), (outer, length), (inner, length)]], cuts)


def pierced_walls():
    family("pierced")

    def tee(name, about, wide, wall, neck, thick, out, long=None, aside=0.0, lean=0.0, sizes=("1/12",)):
        long = long or 4 * wide
        shape = pipe(wide, wide - wall, long)
        # Not over the point where the circles start
        tool = Tool((aside, 0, long / 2), (0, math.cos(math.radians(lean)), math.sin(math.radians(lean))))
        nozzle(shape, tool, neck, out, (1, through_cylinder(wide)), neck - thick, (3, through_cylinder(wide - wall)), 96)
        solid(name, about, shape, sizes=sizes, hex="blocks")
    for part in (0.05, 0.2, 0.5, 0.9):
        tee(f"nozzle_{str(part).replace('.', '_')}", f"a nozzle {part} times as wide as its pipe", 50, 5, 50 * part, max(1.0, 4 * part), 90)
    for lean in (30, 55):
        tee(f"nozzle_leaning_{lean}", f"a nozzle that leans by {lean} degrees along the pipe", 50, 5, 15, 3, 130, long=300, lean=lean)
    tee("nozzle_aside", "a nozzle half way beside the axis", 50, 5, 12, 3, 80, aside=22)
    # Nearly as wide as the pipe, so the pipe has hardly any room beside them
    tee("nozzle_0_98", "a nozzle that is 1 narrower than its pipe on each side", 50, 5, 49, 4.9, 110, long=220)
    tee("nozzle_leaning_0_9", "a wide nozzle that leans by 30 degrees", 50, 5, 45, 4.5, 170, long=320, lean=30)
    tee("nozzle_leaning_0_95", "a wide nozzle that leans by 45 degrees", 50, 5, 47.5, 4.75, 220, long=420, lean=45)
    # As thick as a sixth of the radius, where cuts from edge to edge lie flat in the pipe's wall or lead nowhere
    for angle, part, out, long in ((30, 0.6, 340, 700), (45, 0.7, 230, 500), (45, 0.8, 230, 500), (60, 0.7, 180, 400), (75, 0.94, 160, 360)):
        name = f"branch_{angle}_{str(part).replace('.', '_')}"
        tee(name, f"a branch at {angle} degrees to its pipe, {part} times as wide", 60, 10, 60 * part, 10 * part, out, long=long, lean=90 - angle)
    tee("nozzle_aside_wide", "a wide nozzle beside the axis, which nearly touches the pipe's side", 50, 5, 35, 3.5, 100, aside=8)
    tee("nozzle_thin_0_95", "a wide nozzle, with walls of a fortieth of the radius", 100, 2.5, 95, 2.4, 190)
    tee("nozzle_tangential", "a nozzle whose outside nearly touches the pipe's side", 50, 5, 12.4, 5.1, 80, aside=37.5)
    tee("nozzle_thin_wall", "walls of a hundredth of the radius", 100, 1, 30, 0.8, 150, long=300, sizes=("1/12",))
    tee("nozzle_thick_wall", "a wall of half the radius", 50, 25, 20, 10, 100)
    long = 200
    shape = pipe(50, 45, long)
    for k in range(3):
        nozzle(shape, Tool((0, 0, 60 + 40 * k), (0, 1, 0)), 19.5, 80, (1, through_cylinder(50)), 17, (3, through_cylinder(45)), 96)
    solid("nozzles_in_a_row", "three nozzles with a ligament of 1 between them", shape, sizes=("1/12",), hex="blocks")
    shape = pipe(50, 45, long)
    for k in range(7):
        angle = 0.5 + TAU * k / 7
        hole(shape, Tool((0, 0, 40 + 20 * k), (math.cos(angle), math.sin(angle), 0)), 4, (3, through_cylinder(45)), (1, through_cylinder(50)))
    solid("pipe_with_holes", "seven holes on a helix", shape, sizes=("1/12",), hex="blocks")
    shape = pipe(50, 49.5, long)
    hole(shape, Tool((0, 0, 100), (0, 1, 0)), 0.5, (3, through_cylinder(49.5)), (1, through_cylinder(50)))
    solid("pinhole", "a hole of 1 in a wall of 0.5 of a pipe of 100", shape, sizes=("1/12",))
    rod = lambda: prism([circle((0, 0), 10)], 60.0)
    solid("rod_cross_hole", "a round bar with a hole across it", hole(rod(), Tool((0, 0, 30), (0, 1, 0)), 4, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 96), hex="blocks")
    solid("rod_leaning_hole", "a hole across a round bar, which leans and passes beside the axis", hole(rod(), Tool((1.5, 0, 30), (0, 1, 0.3)), 3, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 96), hex="blocks")
    solid("rod_wide_hole", "a hole nearly as wide as the bar", hole(rod(), Tool((0, 0, 30), (0, 1, 0)), 9.8, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 192), hex="blocks")
    shape = hole(rod(), Tool((0, 0, 15), (0, 1, 0)), 3, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 96)
    solid("rod_two_holes", "two holes across a bar at different angles", hole(shape, Tool((0, 0, 40), (0.6, 0.8, 0.5)), 4, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 96), hex="blocks")
    half = lambda r: [(0, -r), ("arc", (0, 0), 1), (0, r)]
    shape = turned([half(50), half(46)], 0)
    for way, bore in (((1, 0.3, 0.2), 8), ((-0.2, 1, 0.4), 12), ((0.1, -1, 0.1), 5), ((-1, -0.1, -0.5), 10)):
        nozzle(shape, Tool((0, 0, 0), way), bore + 2, 75, (0, through_sphere((0, 0, 0), 50)), bore, (1, through_sphere((0, 0, 0), 46)), 48)
    solid("ball_with_nozzles", "a hollow sphere with four nozzles", shape, sizes=("1/12",), hex="blocks")
    shape = turned([half(20)], 0)
    solid("ball_drilled", "a sphere with a hole beside its middle", hole(shape, Tool((3, 2, 0), (1, 1, 0.5)), 5, (0, through_sphere((0, 0, 0), 20, False)), (0, through_sphere((0, 0, 0), 20)), 96))
    shape = turned([[(20, 0), (50, 60), (46, 60), (16, 0)]], 0)
    slope = 0.5
    nozzle(shape, Tool((0, 0, 40), (0, 1, -0.2)), 10, 80, (0, through_cone(-40.0, slope)), 8, (2, through_cone(-32.0, slope)), 96)
    solid("cone_with_nozzle", "a nozzle on a hollow cone", shape, sizes=("1/12",), hex="blocks")
    plate = prism([[(0, 0), (60, 0), (60, 60), (0, 60)]], 10.0)
    solid("plate_slanted_hole", "a hole at 60 degrees to the plate's normal", hole(plate, Tool((14, 30, 0), (math.sin(math.radians(60)), 0, math.cos(math.radians(60)))), 5,
          (4, through_plane((0, 0, 0), (0, 0, 1))), (5, through_plane((0, 0, 10), (0, 0, 1))), 48), hex="swept")
    turn = math.radians(5)
    solid("needle_hole", "a hole of 0.4 through 50 that leans by 5 degrees, with six segments around it", hole(prism([[(0, 0), (60, 0), (60, 60), (0, 60)]], 50.0),
          Tool((14, 30, 0), (math.sin(turn), 0, math.cos(turn))), 0.2, (4, through_plane((0, 0, 0), (0, 0, 1))), (5, through_plane((0, 0, 50), (0, 0, 1))), 48), runs=tets(("1/10",), "smallest 1/400"))
    r = 10.0
    shape = Shape(is_curved=True)
    ends = [shape.vertex((0, 0, -r)), shape.vertex((0, 0, r))]
    root = math.sqrt(0.5)
    arcs = []
    for k in range(4):
        angle = math.pi / 4 + math.pi / 2 * k
        way = (math.cos(angle), math.sin(angle), 0.0)
        # From below over the side to the top
        arcs.append(shape.edge(*ends, ("ellipse", (0.0, 0.0, 0.0), (way[1], -way[0], 0.0), way, r / root, r)))
    for k in range(4):
        # Faces that look along +y, -x, -y and +x, on the cylinder around x for the first
        axis = X if k % 2 == 0 else Y
        shape.face(("cylinder", (0.0, 0.0, 0.0), axis, Z, r), [[(arcs[(k + 1) % 4], True), (arcs[k], False)]], name=f"side {k}")
    shape.volume, shape.area = 16 / 3 * r ** 3, 16 * r ** 2
    solid("two_cylinders_common", "what two equal cylinders that cross have in common, by Steinmetz: 16 r^3 / 3", shape.close(), hex="blocks")


def rounded_boxes():
    family("rounded")
    solid("rounded_box", "all edges and corners round", rounded_box((40, 30, 20), 4), sizes=("1/6", "1/12"), hex="blocks")
    solid("rounded_box_tight", "the same with a radius of a fortieth, where rows of hexahedra would take many more elements than tetrahedra", rounded_box((40, 30, 20), 1), sizes=("1/8",), hex="blocks")
    solid("rounded_box_fine", "the same with a radius of a four hundredth", rounded_box((40, 30, 20), 0.1), sizes=("1/8",), hex="blocks")
    solid("rounded_box_full", "so round that the flat faces are strips of 0.02", rounded_box((20.02, 20.02, 40), 10), sizes=("1/10",), hex="blocks")
    solid("block_fine_and_coarse", "a tiny rounding beside a large one", prism([rounded([(0, 0), (40, 0), (40, 30), (0, 30)], [10.0, 0.05, 5.0, 0.5])], 20.0), sizes=("1/8",), hex="swept")


def all_solids():
    polyhedra()
    prisms()
    turned_shapes()
    shafts()
    freeform()
    pierced_walls()
    rounded_boxes()
