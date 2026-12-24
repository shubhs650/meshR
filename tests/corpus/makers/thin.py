"""Families for shells, beams and 2D elements: thin solids, frames, and sheets without a thickness"""

import math

from case import Case, add, either, family, known, meshed, refused
from pierced import Tool, hole, nozzle, through_cylinder, through_sphere
from rings import circle, ellipse, length, ring, rounded
from shapes import cells, polyhedron, prism, ring_of_tube, sheet, turned
from solids import grid, pipe, triangles
from step import X, Z, Shape, cross, dot, moved, unit, written
from step import add as plus

TAU = 2 * math.pi
SHELLS = ("quad8", "quad4", "tri6", "tri3", "quad8 only")


def thin(name, about, shape, walls, middle=None, size="1/15", shapes=SHELLS, more=(), hex=None):
    """A solid whose walls become shells. `walls` are their thicknesses, and `middle` the area of the surface between their sides, or None if it isn't
    clear where that ends."""
    truth = {"walls": sorted(walls), "parts": 1, "curved": shape.is_curved, **({"middle": middle} if middle else {})}
    runs = [meshed(f"size {size}", *more, "idealise shells", f"elements {shape}") for shape in shapes]
    add(Case(name, about, written([shape], name), {**known([shape]), "shells": truth}, runs, hex=hex))


def thick(name, about, shape, reasons, why, more=()):
    add(Case(name, about, written([shape], name), known([shape]), [refused(reasons, "size 1/15", *more, "idealise shells", "elements quad8", why=why)]))


def strip(points, thickness):
    """The outline of a line of straight pieces with a thickness, mitred at its corners, and the length of its middle"""
    left, right = [], []
    h = thickness / 2
    ways = [unit((b[0] - a[0], b[1] - a[1], 0.0)) for a, b in zip(points, points[1:])]
    for k, p in enumerate(points):
        before, after = ways[max(k - 1, 0)], ways[min(k, len(ways) - 1)]
        mean = unit(plus(before, after))
        reach = h / dot(mean, after)
        left.append((p[0] - reach * mean[1], p[1] + reach * mean[0]))
        right.append((p[0] + reach * mean[1], p[1] - reach * mean[0]))
    return right + left[::-1], sum(math.dist(a, b) for a, b in zip(points, points[1:]))


def thin_solids():
    family("thin")
    t, deep = 2.0, 60.0
    thin("sheet", "one plate", prism([[(0, 0), (100, 0), (100, 60), (0, 60)]], t), [t], 6000.0)
    turn = lambda start, angle, far: (start[0] + far * math.cos(math.radians(angle)), start[1] + far * math.sin(math.radians(angle)))
    rolled = [(0.0, 0.0)]
    for k in range(12):
        rolled.append(turn(rolled[-1], 5 * k, 10))
    for name, about, points in (
        ("angle", "a plate bent by 90 degrees", [(0, 0), (60, 0), (60, 40)]),
        ("angle_sharp", "a plate bent by 135 degrees", [(0, 0), (60, 0), (20, 40)]),
        ("angle_flat", "a plate bent by 5 degrees", [(0, 0), (50, 0), (50 + 50 * math.cos(math.radians(5)), 50 * math.sin(math.radians(5)))]),
        ("angle_2", "a plate bent by 2 degrees", [(0, 0), (50, 0), turn((50, 0), 2, 50)]),
        ("joggle", "a plate that goes on 1.7 higher, behind a part that rises by 5 degrees", [(0, 0), (40, 0), turn((40, 0), 5, 20), turn(turn((40, 0), 5, 20), 0, 40)]),
        ("plate_rolled", "a plate rolled in 12 flat strips, with 5 degrees between them", rolled),
        ("channel", "a U", [(0, 40), (0, 0), (50, 0), (50, 40)]),
        ("zigzag", "seven bends", [(20 * k, 15 * (k % 2)) for k in range(9)]),
    ):
        outline, long = strip(points, t)
        thin(name, about, prism([outline], deep), [t], long * deep)
    thin("tee", "a plate on another one", cells({(0, 0, 0), (1, 0, 0), (2, 0, 0), (1, 0, 1)}, [0, 40, 42, 80], [0, 60], [0, 2, 42]), [2], 80 * 60 + 41 * 60)
    thin("tee_unequal", "a thin plate on a thick one", cells({(0, 0, 0), (1, 0, 0), (2, 0, 0), (1, 0, 1)}, [0, 40, 41, 80], [0, 60], [0, 4, 44]), [1, 4], 80 * 60 + 42 * 60)
    thin("cross", "two plates through each other", cells({(1, 0, 1), (0, 0, 1), (2, 0, 1), (1, 0, 0), (1, 0, 2)}, [0, 40, 42, 82], [0, 60], [0, 30, 32, 62]), [2], 82 * 60 + 62 * 60)
    side = [0, 2, 78, 80]
    thin("tube_square", "a square tube", cells({(i, j, 0) for i, j in grid(3, 3) if (i, j) != (1, 1)}, side, side, [0, 100]), [2], 4 * 78 * 100, hex="swept")
    thin("case_closed", "a closed box with a cavity", cells(grid(3, 3, 3) - {(1, 1, 1)}, side, side, side), [2], 6 * 78 * 78)
    thin("case_open", "a box without a lid", cells(grid(3, 3, 2) - {(1, 1, 1)}, side, side, [0, 2, 50]), [2], 78 * 78 + 4 * 78 * 49)
    ribs = [0, 20, 22, 40, 42, 60, 62, 80]
    thin("panel_ribs", "a plate with three ribs", cells({(i, 0, 0) for i in range(7)} | {(i, 0, 1) for i in (1, 3, 5)}, ribs, [0, 60], [0, 2, 17]), [2], 80 * 60 + 3 * 60 * 16)
    thin("panel_grid", "ribs both ways that cross", cells({(i, j, 0) for i, j in grid(7, 7)} | {(i, j, 1) for i, j in grid(7, 7) if i % 2 or j % 2}, ribs, ribs, [0, 2, 17]),
         [2], 80 * 80 + 6 * 80 * 16, size="1/12")
    thin("plate_step", "a plate that gets thicker, flush below", prism([[(0, 0), (80, 0), (80, 3), (40, 3), (40, 2), (0, 2)]], deep), [2, 3], 80 * deep)
    thin("plate_pad", "a second plate on a part of the first one", cells(
        {(i, j, 0) for i, j in grid(3, 3)} | {(1, 1, 1)}, [0, 30, 60, 90], [0, 30, 60, 90], [0, 3, 5]), [3, 5], 8100.0)
    thin("sheet_holes", "a plate with 19 holes", prism([[(-60, -60), (60, -60), (60, 60), (-60, 60)], *(circle(at, 6) for at in triangles(2, 20.0))], t), [t],
         14400 - 19 * math.pi * 36, size="1/20")
    thin("tube_thin", "a cylinder of 50 with a wall of 1", pipe(50, 49, 120), [1], TAU * 49.5 * 120)
    thin("tube_very_thin", "a cylinder of 500 with a wall of 1", pipe(500, 499, 1000), [1], TAU * 499.5 * 1000)
    thin("tube_with_seam", "the same tube with a seam in the file", pipe(50, 49, 120, 1), [1], TAU * 49.5 * 120)
    thin("trough", "half a cylinder", turned([[(49, 0), (50, 0), (50, 120), (49, 120)]], 1, math.pi), [1], math.pi * 49.5 * 120)
    half = lambda r: [(0, -r), ("arc", (0, 0), 1), (0, r)]
    thin("ball_thin", "a closed hollow sphere", turned([half(50), half(49)]), [1], 4 * math.pi * 49.5 ** 2)
    thin("dome", "half a hollow sphere", turned([[(49, 0), (50, 0), ("arc", (0, 0), 1), (0, 50), (0, 49), ("arc", (0, 0), -1)]]), [1], TAU * 49.5 ** 2)
    thin("ring_tube_thin", "a ring made of thin tube", ring_of_tube(60, 15, 14), [1], 4 * math.pi ** 2 * 60 * 14.5)
    slant = 1 / math.cos(math.atan2(20, 60))
    thin("cone_thin", "a cone without its tip", turned([[(50, 0), (50 + 1.5 * slant, 0), (30 + 1.5 * slant, 60), (30, 60)]]), [1.5])
    thin("can", "a cylinder with flat ends and a cavity", turned([[(0, 0), (50, 0), (50, 80), (0, 80)], [(0, 2), (48, 2), (48, 78), (0, 78)]]), [2],
         TAU * 49 * 78 + 2 * math.pi * 49 ** 2)
    thin("can_baffles", "a tube with two plates with holes in it", turned([[(48, 0), (50, 0), (50, 120), (48, 120), (48, 82), (15, 82), (15, 80), (48, 80), (48, 42), (15, 42), (15, 40), (48, 40)]]), [2],
         TAU * 49 * 120 + 2 * math.pi * (49 ** 2 - 15 ** 2))
    outer, inner = [], []
    for k in range(5):
        sign = 1 if k % 2 == 0 else -1
        c = (20.0 * k, 0.0)
        outer += [(c[0] - 10 - sign * 0.5, 0.0), ("arc", c, -sign)]
        inner += [(c[0] - 10 + sign * 0.5, 0.0), ("arc", c, -sign)]
    outer.append((90.0 + 0.5, 0.0))
    inner.append((90.0 - 0.5, 0.0))
    back = [("arc", item[1], -item[2]) if isinstance(item[0], str) else item for item in reversed(inner)]
    thin("sheet_corrugated", "five half round waves", prism([outer + back], deep), [1], 5 * math.pi * 10 * deep, size="1/20")
    outline = ring([(0, 0), (55, 0), ("arc", (55, 5), 1), (60, 5), (60, 45), (58, 45), (58, 5), ("arc", (55, 5), -1), (55, 2), (0, 2)])
    thin("angle_round", "a plate bent with a radius", prism([outline], deep), [2], (55 + math.pi / 2 * 4 + 40) * deep)
    # The bend is 0.17 long inside and 0.35 outside, and the wall 2 thick.
    c, s = math.cos(math.radians(5)), math.sin(math.radians(5))
    at = lambda radius, along: (50 + radius * s + along * c, 4 - radius * c + along * s)
    outline = ring([(0, 0), (50, 0), ("arc", (50, 4), 1), at(4, 0), at(4, 50), at(2, 50), at(2, 0), ("arc", (50, 4), -1), (50, 2), (0, 2)])
    shape = prism([outline], deep)
    add(Case("angle_round_5", "a plate bent by 5 degrees with a radius", written([shape], "angle_round_5"), known([shape]), [
        refused("not-supported", "size 1/15", "idealise shells", "elements quad8", why="the round faces of the bend are far narrower than the wall is thick, and are no walls"),
        # Then the middles go on straight until they meet.
        *(meshed("size 1/15", "remove-fillets 5", "idealise shells", f"elements {shape}", shells={
            "walls": [2.0], "parts": 1, "curved": False, "middle": 2 * (50 + 3 * math.tan(math.radians(2.5))) * deep}) for shape in ("quad8", "tri3")),
    ]))
    shape = pipe(50, 49, 200)
    nozzle(shape, Tool((0, 0, 100), (0, 1, 0)), 20, 90, (1, through_cylinder(50)), 19.2, (3, through_cylinder(49)), 96)
    thin("tube_nozzle", "a tube on a tube, with another wall", shape, [0.8, 1], size="1/15")
    shape = turned([half(50), half(49)], 0)
    for way in ((1, 0.3, 0.2), (-0.2, 1, 0.4), (-0.3, -0.5, -1)):
        nozzle(shape, Tool((0, 0, 0), way), 10, 70, (0, through_sphere((0, 0, 0), 50)), 9.2, (1, through_sphere((0, 0, 0), 49)), 48)
    thin("ball_nozzles", "three tubes on a hollow sphere", shape, [0.8, 1], size="1/15")
    shape = pipe(50, 49, 160)
    for k in range(3):
        hole(shape, Tool((0, 0, 40 + 40 * k), (0, 1, 0)), 8, (3, through_cylinder(49)), (1, through_cylinder(50)))
    thin("tube_holes", "a tube with three holes", shape, [1], size="1/15")
    thin("plate_taper_small", "a plate whose thickness changes by 5 percent", prism([[(0, 0), (100, 0), (100, 2.1), (0, 2)]], deep), [2.05])
    thick("plate_taper_large", "a plate that is twice as thick at one end", prism([[(0, 0), (100, 0), (100, 4), (0, 2)]], deep), "tapered", "one thickness can't stand for it")
    thick("lump", "a cube", cells({(0, 0, 0)}, [0, 10], [0, 10], [0, 10]), "not-thin", "nothing about it is thin")
    thick("plate_with_block", "a thick block on a thin plate", cells({(i, j, 0) for i, j in grid(3, 3)} | {(1, 1, 1)}, [0, 30, 60, 90], [0, 30, 60, 90], [0, 2, 32]),
          "not-thin tapered no-common-surface other-volume no-joint", "the block is no wall")


def bar(profile, start, end, up):
    """A prism from one point to another, with the y axis of its section towards `up`"""
    way = plus(end, start, -1.0)
    along = unit(way)
    y = unit(plus(up, along, -dot(up, along)))
    x = cross(y, along)
    shape = prism(profile, math.dist(start, end), names=False)
    return moved(shape, tuple(zip(x, y, along)), start)


def pipe_profile(radius, wall):
    return [circle((0, 0), radius), circle((0, 0), radius - wall)]


def rectangle(width, height):
    return [(-width / 2, -height / 2), (width / 2, -height / 2), (width / 2, height / 2), (-width / 2, height / 2)]


def i_profile(height, width, flange, web, radius=0.0):
    w, h, s = width / 2, height / 2, web / 2
    corners = [(-w, -h), (w, -h), (w, -h + flange), (s, -h + flange), (s, h - flange), (w, h - flange), (w, h), (-w, h), (-w, h - flange), (-s, h - flange),
               (-s, -h + flange), (-w, -h + flange)]
    return [rounded(corners, [radius if k in (3, 4, 9, 10) else 0 for k in range(12)])]


# What Abaqus calls the profiles that the engine finds
PROFILES = {
    "round": ("CIRC", [circle((0, 0), 10)], 400),
    "pipe": ("PIPE", pipe_profile(20, 3), 600),
    "flat": ("RECT", [rectangle(40, 10)], 500),
    "square": ("RECT", [rectangle(20, 20)], 400),
    "tube": ("BOX", [rectangle(60, 40), rectangle(52, 32)], 700),
    "tube_round_corners": ("BOX", [rounded(rectangle(60, 60), 6), rounded(rectangle(52, 52), 2)], 700),
    "i": ("I", i_profile(200, 100, 8.5, 5.6), 2000),
    "i_rolled": ("I", i_profile(200, 200, 15, 9, 18), 3000),
    "angle": ("ARBITRARY", [[(0, 0), (80, 0), (80, 8), (8, 8), (8, 80), (0, 80)]], 1200),
    "channel": ("ARBITRARY", [[(0, 0), (80, 0), (80, 11), (6, 11), (6, 189), (80, 189), (80, 200), (0, 200)]], 2000),
    "zed": ("ARBITRARY", [[(0, 0), (40, 0), (40, 92), (80, 92), (80, 100), (32, 100), (32, 8), (0, 8)]], 1000),
}


def frame(name, about, members, lengths, size="1/20", parts=1, more=(), other=()):
    """Solids that become beams. `lengths` says how long the lines of each kind of section are together."""
    truth = {**known(members), "beams": {"lengths": lengths, "parts": parts}}
    runs = [meshed(f"size {size}", *more, "idealise beams", f"elements {shape}") for shape in ("line3", "line2")]
    add(Case(name, about, written(members, name), truth, [*runs, *other]))


def not_a_beam(name, about, members, reasons, why):
    add(Case(name, about, written(members, name), known(members), [refused(reasons, "size 1/20", "idealise beams", "elements line3", why=why)]))


def frames():
    family("frames")
    slanted = lambda long: tuple(long * x for x in unit((1.0, 2.0, 1.5)))
    for name, (kind, profile, long) in PROFILES.items():
        frame(f"member_{name}", f"one member with the section {kind}, not along any axis", [bar(profile, (5, 5, 5), plus((5, 5, 5), slanted(long)), Z)], {kind: long})
    column, beam = PROFILES["i_rolled"][1], PROFILES["i"][1]
    frame("portal", "two columns and a beam between their flanges", [
        bar(column, (0, 0, 0), (0, 0, 3000), X), bar(column, (4000, 0, 0), (4000, 0, 3000), X), bar(beam, (100, 0, 2900), (3900, 0, 2900), Z)], {"I": 2 * 3000 - 2 * 100 + 4000})
    tube = PROFILES["tube_round_corners"][1]
    size, half = 1000.0, 30.0
    members = [bar(tube, (x, y, 0), (x, y, size), X) for x in (0, size) for y in (0, size)]
    levels = (200.0, 900.0)
    members += [bar(tube, (half, y, z), (size - half, y, z), Z) for y in (0, size) for z in levels]
    members += [bar(tube, (x, half, z), (x, size - half, z), Z) for x in (0, size) for z in levels]
    frame("rack_of_tubes", "four posts with beams between them on two levels", members, {"BOX": 4 * size + 8 * size})
    rails = [bar(PROFILES["tube"][1], (0, y, 0), (3000, y, 0), Z) for y in (0, 500)]
    rungs = [bar(PROFILES["round"][1], (300 + 400 * k, 30, 0), (300 + 400 * k, 470, 0), Z) for k in range(7)]
    # A section that the job names stands in place of the one that was found, and trusses have an area alone.
    other = [("beam pipe 20 2 along 0 0 1 edges all", "PIPE"), ("beam rectangle 20 30 along 0 0 1 edges all", "RECT"), ("beam i 40 30 30 3 3 2 along 0 0 1 edges all", "I"), ("truss 314 edges all", "TRUSS")]
    more = [meshed("size 1/20", "idealise beams", line, f"elements {shape}", beams={"lengths": {kind: 9500.0}, "parts": 1}) for line, kind in other for shape in ("line3", "line2")]
    more.append(either("not-supported", "size 1/20", "idealise beams", "beam rectangle 20 30 along 0 0 1 offset 5 0 edges all", "elements line3", why="Abaqus has no such section beside its line",
                       beams={"lengths": {"RECT": 9500.0}, "parts": 1}))
    more.append(meshed("size 1/20", "idealise beams", "material STEEL", "material WOOD edges in box -1 -1 -1  3001 1 1", "elements line3", materials=["STEEL", "WOOD"]))
    frame("ladder", "two rails and seven round rungs", rails + rungs, {"BOX": 6000.0, "CIRC": 7 * 500.0}, other=more)
    beams = [bar(beam, (0, y, 0), (4000, y, 0), Z) for y in (0, 1000, 2000)]
    frame("beams_apart", "three beams that don't touch", beams, {"I": 12000.0}, parts=3)
    count = 12
    chain = [bar(tube, (300.0 * k, 0, 0), (300.0 * (k + 1), 0, 0), Z) for k in range(count)]
    frame("beam_in_pieces", "one line of twelve members that follow each other", chain, {"BOX": 300.0 * count})
    not_a_beam("frame_bent", "a bent pipe", [turned([circle((100, 0), 10), circle((100, 0), 8)], 1, math.pi / 2)], "not-a-member", "only straight members have a line so far")
    points = [(x * s, y * s, z) for z, s in ((0.0, 1.0), (500.0, 0.6)) for x, y in rectangle(40, 40)]
    not_a_beam("frame_tapered", "a member that gets thinner", [polyhedron(points, [[3, 2, 1, 0], [4, 5, 6, 7], [0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]])],
               "not-a-member", "a beam has one section")
    not_a_beam("frame_stub", "a member as long as wide", [prism([rectangle(40, 40)], 40.0)], "not-a-member", "it is a block")
    tee = [[(-50, 0), (50, 0), (50, 10), (5, 10), (5, 100), (-5, 100), (-5, 10), (-50, 10)]]
    not_a_beam("frame_tee", "a section that branches", [prism(tee, 1000.0)], "not-a-member not-supported", "a T isn't among the profiles yet")


def flat_sheets():
    family("sheets")
    quarter = [(20, 0), (60, 0), (60, 60), (0, 60), (0, 20), ("arc", (0, 0), -1)]

    def one(name, about, profile, size="1/12"):
        shape = sheet(profile)
        truth = {"area": shape.area, "bodies": 1, "curved": shape.is_curved, "free": sum(map(length, [ring(own) if not hasattr(own[0], "kind") else own for own in profile]))}
        runs = [meshed(f"size {size}", "plane-stress 2 faces all", f"elements {kind}") for kind in SHELLS]
        runs += [meshed(f"size {size}", "plane-strain 1 faces all", "elements quad8"), meshed(f"size {size}", "shell 3 offset 0.5 faces all", "elements quad8")]
        if min(point[0] for point in shape.points) >= 0:
            runs.append(meshed(f"size {size}", "axisymmetric faces all", "elements quad8"))
        add(Case(name, about, written([shape], name), truth, runs))
    one("square", "a square", [[(0, 0), (40, 0), (40, 40), (0, 40)]])
    one("strip_long", "a strip a hundred times as long as wide", [[(0, 0), (400, 0), (400, 4), (0, 4)]], size="1/50")
    one("triangle", "three corners", [[(0, 0), (40, 0), (10, 30)]])
    one("triangle_sharp", "a corner of 3 degrees", [[(0, 0), (60, 0), (60, 60 * math.tan(math.radians(3)))]], size="1/20")
    one("ell", "an L", [[(0, 0), (40, 0), (40, 15), (15, 15), (15, 40), (0, 40)]])
    one("five_corners", "a regular pentagon", [[(30 + 20 * math.cos(TAU * k / 5), 30 + 20 * math.sin(TAU * k / 5)) for k in range(5)]])
    one("disc_flat", "a disc", [circle((30, 30), 20)])
    one("annulus", "two circles with one centre", [circle((40, 40), 30), circle((40, 40), 15)])
    one("annulus_eccentric", "a ring that is a twentieth as wide on one side", [circle((40, 40), 30), circle((56, 40), 13)])
    one("quarter_with_hole", "a quarter of a plate with a hole", [quarter])
    one("ellipse_flat", "an ellipse", [ellipse((50, 30), (40, 15), 0.2)])
    one("many_holes", "seven holes", [[(0, 0), (100, 0), (100, 100), (0, 100)], *(circle((50 + x, 50 + y), 8) for x, y in triangles(1, 28.0))], size="1/20")
    one("notch", "a cut as narrow as a hundredth of the plate", [[(0, 0), (50, 0), (50, 60), (25.25, 60), (25.25, 20), (24.75, 20), (24.75, 60), (0, 60)]])
    one("teeth", "nine sharp teeth", [[(0, 0), (90, 0), *((90 - 5 * k, 30 if k % 2 else 15) for k in range(19))]])
    one("section_vessel", "half the section of a vessel with a dished end, for axisymmetric elements", [
        [(50, 0), (55, 0), (55, 100), ("arc", (0, 100), 1), (0, 155), (0, 150), ("arc", (0, 100), -1), (50, 100)]], size="1/30")
    shape = sheet([[(-10, 0), (30, 0), (30, 20), (-10, 20)]])
    add(Case("behind_axis", "a section that goes over the axis", written([shape], "behind_axis"), {"area": shape.area, "bodies": 1, "curved": False}, [
        refused("behind-axis", "size 1/12", "axisymmetric faces all", "elements quad8", why="it would turn through itself"),
        meshed("size 1/12", "plane-stress 1 faces all", "elements quad8")]))

    def bent(name, about, shape, free=None, size="1/12", **more):
        truth = {"area": shape.area, "bodies": 1, "curved": shape.is_curved, "parts": 1, **more, **({} if free is None else {"free": free})}
        add(Case(name, about, written([shape], name), truth, [meshed(f"size {size}", "shell 1 faces all", f"elements {kind}") for kind in SHELLS]))

    def skin(solid, faces, size):
        """Some faces of a solid as a sheet"""
        solid.kind, solid.shells, solid.area = "sheet", [faces], size
        solid.faces = [face for k, face in enumerate(solid.faces) if k in faces]
        solid.shells = [list(range(len(faces)))]
        used = sorted({edge for face in solid.faces for loop in face.loops if loop[0] != "vertex" for edge, _ in loop})
        solid.edges = [solid.edges[k] for k in used]
        for face in solid.faces:
            face.loops = [loop if loop[0] == "vertex" else [(used.index(edge), along) for edge, along in loop] for loop in face.loops]
        return solid
    for cuts, name in ((0, ""), (1, "_seam"), (2, "_halves")):
        shape = prism([circle((0, 0), 20, max(cuts, 1))], 60.0, seams=cuts > 0)
        bent(f"cylinder_open{name}", "the side of a cylinder" + ("" if cuts == 0 else " with a seam" if cuts == 1 else " in two halves"), skin(shape, list(range(max(cuts, 1))), TAU * 20 * 60), 2 * TAU * 20)
    bent("ball_sheet", "a whole sphere without a thickness", skin(turned([[(0, -20), ("arc", (0, 0), 1), (0, 20)]]), [0], 4 * math.pi * 400), 0.0)
    bent("half_ball_sheet", "half a sphere, whose pole is inside of the face", skin(turned([[(0, 0), (20, 0), ("arc", (0, 0), 1), (0, 20)]]), [1], TAU * 400), TAU * 20)
    torus = ring_of_tube(40, 10)
    bent("ring_sheet", "a whole torus without a thickness", skin(torus, [0], 4 * math.pi ** 2 * 400), 0.0)
    bent("cone_sheet", "a cone with its tip", skin(turned([[(0, 0), (20, 0), (0, 40)]]), [1], math.pi * 20 * math.hypot(20, 40)), TAU * 20)
    boxy = cells({(0, 0, 0)}, [0, 40], [0, 30], [0, 20])
    lid = next(k for k, face in enumerate(boxy.faces) if dot(face.surface[2], Z) == 1.0)
    bent("box_sheet", "five sides of a box", skin(boxy, [k for k in range(6) if k != lid], 40 * 30 + 2 * 20 * 70), 140.0)
    # Three plates that share one edge, which no solid's surface has
    shape = Shape(kind="sheet")
    ends = [shape.vertex((0, 0, 0)), shape.vertex((0, 0, 50))]
    middle = shape.edge(*ends)
    for angle in (0.3, 2.2, 4.0):
        way = (math.cos(angle), math.sin(angle), 0.0)
        far = [shape.vertex((30 * way[0], 30 * way[1], z)) for z in (0, 50)]
        edges = [shape.edge(ends[0], far[0]), shape.edge(*far), shape.edge(far[1], ends[1])]
        shape.face(("plane", (0.0, 0.0, 0.0), cross(way, Z), way), [[(edges[0], True), (edges[1], True), (edges[2], True), (middle, False)]])
    shape.area = 3 * 30 * 50.0
    bent("three_plates", "three plates that share an edge", shape.close(), 3 * (60 + 50))
    # A strip that is turned by half a turn and closed has only one side.
    shape = Shape(kind="sheet")
    count, reach = 9, 10.0
    rim = []
    for k in range(count):
        angle = TAU * k / count
        lean = angle / 2
        rim.append([shape.vertex(((40 + s * reach * math.cos(lean)) * math.cos(angle), (40 + s * reach * math.cos(lean)) * math.sin(angle), s * reach * math.sin(lean))) for s in (-1, 1)])
    posts = [shape.edge(*pair) for pair in rim]
    size = 0.0

    def triangle(a, b, c, loop):
        p, q, r = (shape.points[k] for k in (a, b, c))
        normal = cross(plus(q, p, -1.0), plus(r, p, -1.0))
        shape.face(("plane", p, unit(normal), unit(plus(q, p, -1.0))), [loop])
        return math.sqrt(dot(normal, normal)) / 2
    for k in range(count):
        a, b = rim[k]
        c, d = rim[(k + 1) % count]
        far = posts[(k + 1) % count]
        is_last = k == count - 1
        if is_last:
            c, d = d, c
        low, high, slant = shape.edge(a, c), shape.edge(b, d), shape.edge(a, d)
        size += triangle(a, c, d, [(low, True), (far, not is_last), (slant, False)])
        size += triangle(a, d, b, [(slant, True), (high, False), (posts[k], False)])
    shape.area = size
    shape.close()
    add(Case("moebius", "a closed strip with half a turn, which has one side only", written([shape], "moebius"), {"area": size, "bodies": 1, "curved": False}, [
        refused("normals-disagree sides-disagree bad-structure", "size 1/12", "shell 1 faces all", "elements quad8", why="a shell needs a side for its normal, and this has none")]))
    add(Case("no_thickness", "a sheet for which the job gives no section", written([sheet([[(0, 0), (40, 0), (40, 40), (0, 40)]])], "no_thickness"), {"area": 1600.0, "bodies": 1, "curved": False},
             [refused("no-section", "size 1/12", "elements quad8", why="the engine must not invent a thickness")]))


def all_thin():
    thin_solids()
    frames()
    flat_sheets()
