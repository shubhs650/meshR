"""Families in which the file or the job is what is hard: features to remove, assemblies, ways to write the same thing, scales, settings, and broken files"""

import math
import re

from case import Case, add, either, family, known, many, meshed, refused, solid, tets, wrong
from pierced import Tool, hole, nozzle, through_cylinder, through_sphere
from rings import Segment, circle, rounded
from shapes import box, cells, polyhedron, prism, ring_of_tube, rounded_box, turned
from solids import grid
from splines import rational_ball
from step import X, Z, Shape, Style, assembled, moved, rotation, written

TAU = 2 * math.pi
NONE = ((1, 0, 0), (0, 1, 0), (0, 0, 1))
BLOCK = [(0, 0), (60, 0), (60, 40), (0, 40)]


def features():
    family("features")

    def part(name, about, shape, *runs, first=tets(("1/12",))):
        add(Case(name, about, written([shape], name), known([shape]), [*first, *runs]))

    def after(steps, volume, area, faces, **more):
        """What steps leave. A step that says that it did something else than this is a failure too."""
        return meshed(*steps, "size 1/12", "elements tet10", volume=volume, area=area, faces=faces, **more)

    def cylinder(r, h):
        return math.pi * r * r * h, TAU * r * (r + h)
    whole = 60 * 40 * 10.0
    skin = 2 * (2400 + 600 + 400.0)
    plate = prism([BLOCK, circle((12, 12), 2), circle((30, 20), 4), circle((48, 28), 8)], 10.0)
    volume = lambda *radii: whole - 10 * math.pi * sum(r * r for r in radii)
    side = lambda *radii: skin + sum(TAU * r * 10 - TAU * r * r for r in radii)
    part("three_holes", "holes of three sizes, removed by their diameter", plate,
         after(["remove-holes 5"], volume(4, 8), side(4, 8), 8, euler=-2), after(["remove-holes 9"], volume(8), side(8), 7, euler=0), after(["remove-holes 20"], whole, skin, 6, euler=2),
         after(["remove-feature faces on cylinder 30 20 0  0 0 1  4"], volume(2, 8), side(2, 8), 8, euler=-2),
         after(["group KEEP faces on cylinder 12 12 0  0 0 1  2", "remove-holes 20"], volume(2), side(2), 7, euler=0))
    blind = cells(grid(3, 3, 3) - {(1, 1, 2)}, [0, 25, 35, 60], [0, 15, 25, 40], [0, 5, 6, 10])
    part("pocket", "a square pocket", blind, after(["remove-holes 12"], whole, skin, 6))
    part("pad", "a square boss", cells(grid(3, 3, 1) | {(1, 1, 1)}, [0, 25, 35, 60], [0, 15, 25, 40], [0, 10, 13]), after(["remove-bosses 12"], whole, skin, 6))
    disc = cylinder(30, 10)[0]
    part("counterbore", "a hole in two steps", turned([[(6, 0), (30, 0), (30, 10), (12, 10), (12, 6), (6, 6)]]), after(["remove-holes 25"], *cylinder(30, 10), 3, euler=2),
         after(["remove-holes 15"], math.pi * (900 * 10 - 144 * 4), cylinder(30, 10)[1] + TAU * 12 * 4, 5, euler=2))
    bar = hole(prism([circle((0, 0), 10)], 60.0), Tool((0, 0, 30), (0, 1, 0)), 4, (0, through_cylinder(10, False)), (0, through_cylinder(10)), 96)
    part("bar_cross_hole", "a hole across a round bar, exactly as wide as the limit", bar, after(["remove-holes 7.99"], bar.volume, bar.area, 4, euler=0),
         after(["remove-holes 8.0001"], *cylinder(10, 60), 3, euler=2))
    part("drilled", "a blind hole with the cone of its drill", turned([[(0, 0), (30, 0), (30, 20), (5, 20), (5, 8), (0, 5)]]), after(["remove-holes 11"], *cylinder(30, 20), 3))
    part("round_boss", "a boss with a hole in it", turned([[(3, 0), (30, 0), (30, 10), (8, 10), (8, 18), (3, 18)]]),
         after(["remove-holes 7"], disc + math.pi * 64 * 8, cylinder(30, 10)[1] + TAU * 8 * 8, 5, euler=2), after(["remove-holes 7", "remove-bosses 17"], *cylinder(30, 10), 3, euler=2))
    part("all_round", "a box with all edges round", rounded_box((60, 40, 20), 3), after(["remove-fillets 3"], 48000.0, 2 * (2400 + 1200 + 800.0), 6))
    corners = prism([rounded(BLOCK, 5.0)], 10.0)
    part("four_round_corners", "a plate with four round edges", corners, after(["remove-fillets 5"], whole, skin, 6), after(["remove-fillets 4"], corners.volume, corners.area, 10))
    inner = [(0, 0), (60, 0), (60, 10), (15, 10), ("arc", (15, 15), -1), (10, 15), (10, 40), (0, 40)]
    part("angle_fillet", "a fillet in an inner corner", prism([inner], 20.0), *(after([step], 20 * (600 + 300.0), 2 * 900 + 20 * 200.0, 8) for step in ("remove-fillets 5", "remove-strips faces on cylinder 15 15 0  0 0 1  5")))
    turned_part = [(0, 0), (30, 0), (30, 10), (13, 10), ("arc", (13, 13), -1), (10, 13), (10, 40), (0, 40)]
    part("shaft_fillet", "a fillet around a shaft", turned([turned_part]), after(["remove-fillets 3"], math.pi * (900 * 10 + 100 * 30.0), cylinder(30, 10)[1] + TAU * 10 * 30, 5))
    bevel = [(0, 0), (60, 0), (60, 36), (56, 40), (0, 40)]
    part("chamfer", "one edge cut off", prism([bevel], 10.0), after(["remove-chamfers 6"], whole, skin, 6))
    part("shaft_chamfer", "a chamfer around a shaft", turned([[(0, 0), (20, 0), (20, 38), (18, 40), (0, 40)]]), after(["remove-chamfers 3"], *cylinder(20, 40), 3))
    split = cells(grid(3, 2, 1), [0, 20, 40, 60], [0, 25, 40], [0, 10], whole_faces=False)
    part("faces_split", "a plate whose sides are many faces", split, after(["merge-faces 0.001", "merge-edges 1"], whole, skin, 6))
    thirds = prism([circle((0, 0), 20, 3)], 30.0)
    part("cylinder_in_thirds", "a cylinder of three faces", thirds, after(["merge-faces 0.001"], thirds.volume, thirds.area, 3))
    tiny = cells(grid(2, 1, 1), [0, 59.999, 60], [0, 40], [0, 10], whole_faces=False)
    part("strip_of_a_thousandth", "a strip of 0.001 along one side", tiny, after(["merge-faces 0.0001"], whole, skin, 6), after(["remove-slivers 0.01"], whole, skin, 6), first=many("1/12", "a strip of 0.001 with a length of 40 takes 40 / 0.001 elements along it, and about 7 million in all"))
    points = [(0, 0, 0), (60, 0, 0), (60, 40, 0), (0, 40, 0), (0, 0, 10), (60, 0, 10), (60, 40, 10), (0, 40, 10), (59.999, 0, 0)]
    dent = polyhedron(points, [[3, 2, 1, 8, 0], [4, 5, 6, 7], [0, 8, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]])
    part("edge_of_a_thousandth", "an edge of 0.001 along a longer one", dent, after(["remove-short-edges 0.01"], whole, skin, 6), after(["merge-edges 1"], whole, skin, 6))
    half = lambda r: [(0, -r), ("arc", (0, 0), 1), (0, r)]
    shape = nozzle(turned([half(50), half(46)], 0), Tool((0, 0, 0), (0, 1, 0)), 8, 75, (0, through_sphere((0, 0, 0), 50)), 6, (1, through_sphere((0, 0, 0), 46)), 48)
    # The nozzle becomes a solid peg on a ball that is still hollow. Its foot is where the cylinder of 8 leaves the ball, at sqrt(50^2 - 8^2).
    foot = math.sqrt(50 ** 2 - 8 ** 2)
    left = 4 / 3 * math.pi * (50 ** 3 - 46 ** 3) + math.pi * 64 * 75 - TAU / 3 * (50 ** 3 - foot ** 3)
    skin_left = 4 * math.pi * (50 ** 2 + 46 ** 2) - TAU * 50 * (50 - foot) + TAU * 8 * (75 - foot) + math.pi * 64
    part("vessel_bore", "a vessel with a nozzle: filling its bore must leave the vessel hollow", shape, after(["remove-holes 15"], left, skin_left, 4, euler=4, pieces=2))
    # Six faces that share nothing, as many programs write them
    for gap, name in ((0.0, "0"), (1e-4, "4"), (1e-2, "2")):
        loose = Shape(kind="sheet")
        block = box((60, 40, 10))
        for number, face in enumerate(block.faces):
            corners = []
            for loop in face.loops:
                for edge, along in loop:
                    corners.append(block.points[block.edges[edge].ends[0 if along else 1]])
            # Every other face is moved out by the gap.
            shift = [gap * (number % 2) * x for x in face.surface[2]]
            own = [loose.vertex([p + s for p, s in zip(corner, shift)]) for corner in corners]
            loop = [(loose.edge(a, b), True) for a, b in zip(own, [*own[1:], own[0]])]
            loose.face(("plane", tuple(p + s for p, s in zip(face.surface[1], shift)), *face.surface[2:]), [loop])
        loose.area = block.area
        truth = {"volume": whole, "area": skin, "bodies": 1, "pieces": 1, "euler": 2, "curved": False, "close": max(1e-9, gap)}
        runs = [meshed(f"sew {max(10 * gap, 1e-6)}", "size 1/12", f"elements {kind}") for kind in ("tet4", "tet10")]
        runs.append(refused("no-section not-sewn", "size 1/12", "elements quad8", why="without sewing it is six sheets, and a sheet needs a thickness"))
        add(Case(f"loose_faces_{name}", f"a box of six faces that share no edge, {gap} apart", written([loose.close()], f"loose_faces_{name}"), truth, runs))


def assemblies():
    family("assemblies")
    a, b = box((20, 20, 20)), box((10, 10, 10), (40, 5, 5))
    solid("two_boxes", "two bodies far from each other", a, b)
    for gap, name in ((0.5, "40"), (0.01, "2000")):
        solid(f"boxes_close_{name}", f"two bodies with {gap} between them", a, box((20, 20, 20), (20 + gap, 3, 3)))
    half = lambda r, z=0.0: [(0, z - r), ("arc", (0, z), 1), (0, z + r)]
    solid("ball_in_cavity", "a ball that floats in the cavity of another one", turned([half(20), half(15)]), turned([half(10)]))
    solid("three_shells", "hollow balls within each other", *(turned([half(r), half(r - 2)]) for r in (20, 15, 10)))
    plate = prism([BLOCK, *(circle((x, y), 5) for x in (15, 45) for y in (10, 30))], 8.0)
    bolts = [moved(turned([[(0, -5), (8, -5), (8, 0), (4.8, 0), (4.8, 15), (0, 15)]]), by=(x, y, -0.2)) for x in (15, 45) for y in (10, 30)]
    solid("bolts_with_play", "a plate and four bolts in its holes, 0.2 from it all around", plate, *bolts, sizes=("1/15",))
    solid("balls_27", "27 balls", *(moved(turned([half(4)]), by=(10 * i, 10 * j, 10 * k)) for i, j, k in sorted(grid(3, 3, 3))), sizes=("1/12",))
    links = [moved(ring_of_tube(10, 2), rotation(X, math.pi / 2 * (k % 2)), (14.0 * k, 0, 0)) for k in range(4)]
    solid("chain", "four rings that go through each other without touching", *links, sizes=("1/15",))
    places = [(rotation(Z, 0.5 * k), (30.0 * k, 5.0 * k, 0.0)) for k in range(5)]
    ell = prism([[(0, 0), (20, 0), (20, 5), (5, 5), (5, 15), (0, 15)]], 6.0)
    ell.name = "ell"
    parts = [(ell, places), (box((8, 8, 8)), [(NONE, (0, 40, 0)), (rotation((1, 1, 1), 1.0), (40, 60, 0))])]
    all = [moved(shape, *place) for shape, own in parts for place in own]
    solid("instances", "two parts that an assembly uses five times and twice", *all, text=assembled(parts, "instances"))
    touching = "too-close coincident-nodes not-supported skin-crosses faces-cross duplicate-face duplicate-facet facets-not-shown-apart overlapping-elements"

    def later(name, about, shapes):
        """Bodies that touch in a point or along an edge can't be joined there, and a mesh of them has two parts."""
        add(Case(name, about, written(shapes, name), known(shapes, pieces=None, euler=None), [
            either(touching, "size 1/10", f"elements {kind}", why="there is no face in which they could be joined, so a refusal is right too") for kind in ("tet4", "tet10")]))

    def unsaid(name, about, shapes):
        """The family `joined` has more of these, with jobs that say how they are joined."""
        add(Case(name, about, written(shapes, name), known(shapes, pieces=None, euler=None), [
            refused("touching-bodies", "size 1/10", f"elements {kind}", why="they touch in a face, and nothing says whether they are joined") for kind in ("tet4", "tet10")]))
    unsaid("touch_whole_face", "two boxes with a whole face in common", [a, box((20, 20, 20), (20, 0, 0))])
    unsaid("touch_part_of_face", "a small box on a large one", [a, box((10, 10, 10), (5, 5, 20))])
    unsaid("touch_shifted", "two boxes whose faces overlap in a part of each", [a, box((20, 20, 20), (20, 7, 7))])
    unsaid("pin_in_hole", "a pin that fills a hole", [prism([BLOCK, circle((30, 20), 8)], 10.0), prism([circle((30, 20), 8)], 10.0)])
    unsaid("layers", "three sheets on each other", [box((40, 40, 2), (0, 0, 2 * k)) for k in range(3)])
    later("touch_edge", "two boxes that touch along an edge", [a, box((20, 20, 20), (20, 20, 0))])
    later("touch_corner", "two boxes that touch in a point", [a, box((20, 20, 20), (20, 20, 20))])
    later("touch_ball", "a ball that touches a box in a point", [box((20, 20, 20)), moved(turned([half(10)]), by=(10, 10, 30))])
    ball = [turned([half(10)]), moved(turned([half(10)]), by=(12, 1, 0))]
    apart = math.sqrt(145)
    cap = 2 * math.pi * 10 * (10 - apart / 2)
    small = box((5, 5, 5), (8, 8, 8))
    # What both have, and what is left once one of them has lost it, and once both are one
    lapped("overlap", "two boxes that run into each other", [a, box((20, 20, 20), (10, 5, 5))], 2250.0, {}, {"area": 4800 - 2 * 525.0}, hexes=("hex8", "hex20"))
    lapped("overlap_balls", "two balls that run into each other", ball, math.pi * (40 + apart) * (20 - apart) ** 2 / 12, {}, {"area": 2 * (2 * math.pi * 200 - cap)})
    lapped("overlap_little", "two boxes that overlap by a thousandth", [a, box((20, 20, 20), (19.98, 5, 5))], 4.5, {}, {"area": 4800 - 2 * (225 + 2 * 0.3)})
    lapped("inside", "a box within a solid one", [a, small], 125.0, {"area": 2400 + 2 * 150.0, "pieces": 3, "euler": 6}, {"area": 2400.0})
    lapped("twice", "the same box twice", [a, box((20, 20, 20))], 8000.0, {"area": 2400.0, "bodies": 1, "pieces": 1, "euler": 2}, {"area": 2400.0})


CROSSING = "bodies-overlap skin-crosses faces-cross boundary-crosses overlapping-elements surface-crosses coincident-nodes facets-not-shown-apart"


def lapped(name, about, shapes, common, cut, united, *more, hexes=(), size="1/10"):
    """Bodies that are in the same place somewhere. Nothing can be done without a word, and there are three: each has its own mesh, one loses what both have, or they become one.
    `common` is the volume that they have twice, and `cut` and `united` say what else is another one afterwards."""
    truth = known(shapes)
    less = {"volume": truth["volume"] - common, "common": None}
    add(Case(name, about, written(shapes, name), truth, [
        *(refused(CROSSING, f"size {size}", f"elements {kind}", why="two bodies can't be in one place") for kind in ("tet4", "tet10")),
        *(meshed(f"size {size}", "overlap keep", f"elements {kind}", common=common) for kind in ("tet4", "tet10", *hexes)),
        meshed(f"size {size}", "overlap cut", "elements tet10", **less, **cut),
        meshed(f"size {size}", "overlap unite", "elements tet10", **less, **{"bodies": 1, "pieces": 1, "euler": 2, **united}), *more]))


def overlaps():
    family("overlaps")
    tau = 2 * math.pi
    a = box((20, 20, 20))
    lapped("flush", "two boxes that run into each other with four sides in the same planes", [a, box((20, 20, 20), (10, 0, 0))], 4000.0, {"area": 2400 + 1600.0}, {"area": 3200.0}, hexes=("hex8", "hex20"))
    lapped("three_in_a_row", "three boxes, each of which runs into the next one", [box((20, 20, 20), (15 * k, 3 * k, 3 * k)) for k in range(3)], 2 * 5 * 17 * 17.0, {}, {"area": 7200 - 4 * (17 * 17 + 2 * 5 * 17.0)},
           hexes=("hex8",))

    # A bolt that is thicker than its hole. The plate is larger, so it loses, unless the job says who does.
    plate, bolt = prism([BLOCK, circle((30, 20), 5)], 10.0), moved(prism([circle((30, 20), 5.2)], 30.0), by=(0, 0, -10))
    wide, thin = math.pi * 5.2 ** 2, math.pi * 25
    of_plate, of_bolt = 2 * (2400 - wide) + 2000 + tau * 5.2 * 10, 2 * wide + tau * 5.2 * 30
    lapped("press_fit", "a bolt that is thicker than its hole", [plate, bolt], 10 * (wide - thin), {"area": of_plate + of_bolt}, {"area": of_plate + of_bolt - 2 * tau * 5.2 * 10},
           meshed("size 1/10", "overlap cut bodies 1 by bodies 0", "elements tet10", volume=plate.volume + 20 * wide + 10 * thin, area=plate.area + 2 * wide + tau * (5.2 * 20 + 5 * 10) + 2 * (wide - thin)))

    # Two round bars across each other. The integrals run once around, where equal steps are as good as anything.
    r, big, steps = 6.0, 10.0, 720
    turn = [tau * (k + 0.5) / steps for k in range(steps)]
    part = tau / steps
    common = part / 2 * sum((2 * r * math.cos(t)) ** 2 * math.sqrt(big ** 2 - (r * math.sin(t)) ** 2) for t in turn)
    of_thin = part * sum(r * 2 * math.sqrt(big ** 2 - (r * math.sin(t)) ** 2) for t in turn)
    of_thick = part * sum(2 * (r * math.cos(t)) ** 2 * big / math.sqrt(big ** 2 - (r * math.sin(t)) ** 2) for t in turn)
    bars = [moved(prism([circle((0, 0), big)], 50.0), by=(0, 0, -25)), moved(prism([circle((0, 0), r)], 50.0), rotation((0, 1, 0), math.pi / 2), by=(-25, 0, 0))]
    both = sum(shape.area for shape in bars)
    lapped("crossed_bars", "two round bars across each other", bars, common, {"area": both - of_thick + of_thin, "euler": 2}, {"area": both - of_thick - of_thin})

    half = math.sqrt(big ** 2 - 16)
    ball, bar = turned([[(0, -10), ("arc", (0, 0), 1), (0, 10)]]), moved(prism([circle((0, 0), 4)], 40.0), by=(0, 0, -20))
    caps, side = 2 * tau * big * (big - half), tau * 4 * 2 * half
    lapped("ball_on_bar", "a bar through a solid ball", [ball, bar], 4 / 3 * math.pi * (big ** 3 - half ** 3), {"area": ball.area + bar.area - caps + side, "euler": 2}, {"area": ball.area + bar.area - caps - side})

    tube = lambda inner, outer, low, high: turned([[(inner, low), (outer, low), (outer, high), (inner, high)]])
    first, second = tube(10, 12, 0, 40), tube(11.8, 14, 5, 45)
    ring = lambda inner, outer: math.pi * (outer ** 2 - inner ** 2)
    left = tau * 14 * 40 + tau * 12 * 35 + tau * 11.8 * 5 + ring(12, 14) + ring(11.8, 14) + ring(11.8, 12)
    lapped("sleeve", "a tube that is pressed into another one", [first, second], 35 * ring(11.8, 12), {"area": first.area + left, "euler": 0},
           {"area": first.area + left - 2 * (tau * 12 * 35 + ring(11.8, 12)), "euler": 0})

    # The planner would make a beam of the bar, and that would go through the block.
    block, bar = box((40, 40, 20), (-20, -20, 0)), moved(prism([circle((0, 0), 3)], 200.0), by=(0, 0, -90))
    both, ring, side = block.area + bar.area, math.pi * 9, tau * 3 * 20
    lapped("long_bar", "a long round bar through a block", [block, bar], 20 * ring, {"area": both - 2 * ring + side, "euler": 2}, {"area": both - 2 * ring - side},
           meshed("size 1/10", "overlap keep", "auto", "elements auto", common=20 * ring))


def rewritten(shape, how):
    """The same shape with its surfaces or curves in another form"""
    def ray(point, way):
        return ("ray", point, way)
    shape = moved(shape)
    for face in shape.faces:
        kind, *rest = face.surface
        if how == "turned" and kind in ("cylinder", "cone", "sphere", "torus"):
            origin, axis, x, *sizes = rest
            at = lambda r, h, o=origin, a=axis, d=x: tuple(p + r * q + h * s for p, q, s in zip(o, d, a))
            back = tuple(-c for c in (axis[1] * x[2] - axis[2] * x[1], axis[2] * x[0] - axis[0] * x[2], axis[0] * x[1] - axis[1] * x[0]))
            if kind == "cylinder":
                curve = ray(at(sizes[0], 0), axis)
            elif kind == "cone":
                curve = ray(at(sizes[0], 0), tuple(math.cos(sizes[1]) * a + math.sin(sizes[1]) * d for a, d in zip(axis, x)))
            elif kind == "sphere":
                curve = ("trimmed", ("circle", origin, back, x, sizes[0]), -math.pi / 2, math.pi / 2)
            else:
                curve = ("circle", at(sizes[0], 0), back, x, sizes[1])
            face.surface = ("turned", curve, origin, axis)
        if how == "swept" and kind == "cylinder":
            origin, axis, x, radius = rest
            face.surface = ("swept", ("circle", origin, axis, x, radius), axis)
        if how == "plane as sweep" and kind == "plane":
            origin, normal, x = rest
            y = (normal[1] * x[2] - normal[2] * x[1], normal[2] * x[0] - normal[0] * x[2], normal[0] * x[1] - normal[1] * x[0])
            face.surface = ("swept", ray(origin, x), y)
    if how == "rational circles":
        for edge in shape.edges:
            if edge.curve[0] == "circle" and edge.ends[0] == edge.ends[1]:
                edge.curve = rational_circle(*edge.curve[1:])
    return shape


def rational_circle(centre, axis, x, radius):
    y = (axis[1] * x[2] - axis[2] * x[1], axis[2] * x[0] - axis[0] * x[2], axis[0] * x[1] - axis[1] * x[0])
    around = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0)]
    points = [tuple(c + radius * (a * p + b * q) for c, p, q in zip(centre, x, y)) for a, b in around]
    return ("spline", 2, points, [0.0] * 3 + [1.0] * 2 + [2.0] * 2 + [3.0] * 2 + [4.0] * 3, [1.0 if k % 2 == 0 else math.sqrt(0.5) for k in range(9)])


def sample(cuts=1):
    """Every simple kind of face in one part"""
    return turned([[(0, 0), (20, 0), (20, 8), (12, 16), (12, 22), ("arc", (12, 25), -1), (12, 28), (12, 34), ("arc", (0, 34), 1), (0, 46)]], cuts)


def dialects():
    family("dialects")
    part = sample()

    def way(name, about, shape=part, style=Style(), text=None, runs=None):
        solid(name, about, shape, style=style, text=text, runs=runs)
    way("plain", "a turned part with a plane, cylinders, a cone, a torus and a sphere, as the others in this family")
    way("inches", "its lengths are inches", style=Style(unit="in", uncertainty=1e-7))
    way("metres", "its lengths are metres", moved(part, size=1e-3), Style(unit="m", uncertainty=1e-9))
    way("degrees", "its angles are degrees", style=Style(degrees=True))
    way("comments", "comments with quotes and entities in them", style=Style(comments=True))
    way("no_outer_bounds", "no loop says that it is the outer one", style=Style(outer=False))
    way("ap203", "the schema of AP203", style=Style(schema="CONFIG_CONTROL_DESIGN"))
    way("ap242", "the schema of AP242", style=Style(schema="AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }"))
    way("surfaces_turned", "every round surface is a line or a circle that turns", rewritten(part, "turned"))
    way("surfaces_swept", "cylinders are circles that are swept", rewritten(part, "swept"))
    way("planes_swept", "planes are lines that are swept", rewritten(prism([BLOCK, circle((30, 20), 8)], 10.0), "plane as sweep"))
    way("circles_rational", "circles are rational splines", rewritten(part, "rational circles"))
    plain = written([part], "part")
    way("names", "names with letters of other alphabets and quotes", text=plain.replace("MANIFOLD_SOLID_BREP('part'", "MANIFOLD_SOLID_BREP('Beh\\X\\E4lter \\X2\\03A9\\X0\\ it''s'"))
    way("one_line", "no line ends but between its sections", text=re.sub(r";\n#", ";#", plain))
    way("many_lines", "a line for each value", text=re.sub(r",(?=#|\d|-|\.)", ",\n  ", plain))
    lines = plain.split("\n")
    first = lines.index("DATA;") + 1
    last = lines.index("ENDSEC;", first)
    way("backwards", "entities in the opposite order, so that all are used before they are there", text="\n".join(lines[:first] + lines[first:last][::-1] + lines[last:]))
    far = re.sub(r"#(\d+)", lambda found: f"#{int(found[1]) * 1000003}", plain)
    way("large_numbers", "entities with numbers beyond 32 bits", text=far)
    way("lower_exponents", "numbers such as 2.E1", text=re.sub(r"(?<=[(,])(-?)(\d)(\d)\.(?=[,)])", r"\1\2.\3E+01", plain))
    # The surface's normal and the flag that turns it around, both the other way
    way("flags_turned", "planes that look inwards with a flag that turns them", flipped(part))
    way("flags_wrong", "flags that say the opposite of what the loops say", text=re.sub(r"(ADVANCED_FACE\(.*),\.T\.\)", r"\1,.F.)", plain), runs=[
        either("loops-reversed", "size 1/10", f"elements {kind}", why="the file contradicts itself, so saying so is as good as mending it") for kind in ("tet4", "tet10")])
    way("tight_uncertainty", "a file that promises 1e-12", style=Style(uncertainty=1e-12))
    way("loose_uncertainty", "a file that promises no more than 0.1", style=Style(uncertainty=0.1))
    egg = [(0, -20), ("ellipse", (0, 0), (10, 20), 0.0, 1), (0, 20)]
    for cuts, name in ((1, "seam"), (2, "halves")):
        shape = turned([egg], cuts)
        for face in shape.faces:
            face.surface = ("turned", face.surface[1][1], *face.surface[2:])
        runs = [either("not-supported", "size 1/10", f"elements {kind}", why="the whole ellipse turns around an axis that it crosses, and ISO 10303-42 forbids that") for kind in ("tet4", "tet10")]
        way(f"egg_untrimmed_{name}", "a whole ellipse turned around its own axis, as some programs write it", shape, runs=tets() if cuts == 1 else runs)


def flipped(shape):
    shape = moved(shape)
    for face in shape.faces:
        if face.surface[0] == "plane":
            kind, origin, normal, x = face.surface
            face.surface, face.same = (kind, origin, tuple(-c for c in normal), x), not face.same
    return shape


def scales():
    family("scales")
    shapes = {
        "block": (cells(grid(3, 3, 3) - {(1, 1, 1), (1, 1, 2)}, [0, 10, 20, 30], [0, 10, 20, 30], [0, 10, 20, 30]), "a block with a pocket"),
        "knob": (sample(), "the turned part of the dialects"),
    }
    for name, (shape, about) in shapes.items():
        for unit in ("um", "cm", "ft", "km"):
            solid(f"{name}_{unit}", f"{about} in {unit}", shape, style=Style(unit=unit), sizes=("1/8",))
        for power in (-6, -3, 3, 6):
            size = 10.0 ** power
            solid(f"{name}_1e{power}".replace("-", "m"), f"{about}, 10^{power} times as large, in millimetres", moved(shape, size=size), style=Style(uncertainty=1e-7 * size), sizes=("1/8",))
        for power in (3, 5, 7):
            far = 10.0 ** power
            solid(f"{name}_far_{power}", f"{about}, {far:g} away from the origin", moved(shape, by=(far, -0.7 * far, 0.3 * far)), sizes=("1/8",),
                  style=Style(uncertainty=1e-6 if power < 7 else 1e-5), close=1e-9 if power < 4 else 1e-7 if power < 7 else 1e-5)


def settings():
    """One part with a wall, holes and round faces, and all that a job can ask for"""
    family("settings")
    shape = prism([rounded([(0, 0), (60, 0), (60, 40), (0, 40)], 6.0), circle((20, 20), 8), circle((42, 20), 6)], 10.0)
    base = lambda *lines, kind="tet10", **truth: meshed(*lines, f"elements {kind}", **truth)
    runs = [base(f"size {size}") for size in ("100", "20", "10", "5", "2.5", "1.5")]
    runs += [base("size 10", f"turn {turn}") for turn in ("60", "45", "15", "5")]
    runs += [base("size 10", "turn 60", kind="tet4"), base("size 10", "turn 5", kind="tet4")]
    runs += [base("size 10", f"growth {growth}") for growth in ("0.05", "0.1", "1", "3")]
    runs += [base("size 10", f"through {count}") for count in ("0", "2", "4")]
    runs += [base("size 10", f"across {count}") for count in ("0", "3")]
    runs += [base("size 10", "smallest 5"), base("size 10", "turn 5", "smallest 4")]
    runs += [base("size 10", "size 1 faces on cylinder 20 20 0  0 0 1  8"), base("size 10", "size 0.3 vertices at 6 0 0"), base("size 2", "size 12 edges all")]
    runs += [base("size 10", "group HOLE faces on cylinder 20 20 0  0 0 1  8", "group SMALL faces on cylinder 42 20 0  0 0 1  6", "group TOP faces on plane 0 0 10  0 0 1", "group ALL bodies all",
                  "group RIM edges in group HOLE", groups={"HOLE": 2 * math.pi * 80, "SMALL": 2 * math.pi * 60, "TOP": shape.volume / 10})]
    side = 40 * 10 - 2 * 6 * 10.0
    runs += [base("size 10", "group END faces at 0 20 5", "group BELOW faces in box -1 -1 -1  61 41 0.001", "group BORE faces in box 10 10 -1  30 30 11", "material STEEL", "group BORE faces on cylinder 42 20 0  0 0 1  6",
                  groups={"END": side, "BELOW": shape.volume / 10, "BORE": 2 * math.pi * 140}, materials=["STEEL"])]
    runs += [base("unit m", "size 0.01", volume=shape.volume * 1e-9, area=shape.area * 1e-6), base("unit in", "size 0.4", volume=shape.volume / 25.4 ** 3, area=shape.area / 25.4 ** 2)]
    runs += [refused("too-many-elements", "size 0.05", "elements tet4", why="it takes a billion elements, and the limit is five million"),
             refused("too-many-elements", "size 5", "limit 100", "elements tet4", why="it takes more than the job allows"),
             refused("bad-request bad-job", "size 0", "elements tet4", why="a size has to be positive"), refused("bad-request bad-job", "size -3", "elements tet4", why="a size has to be positive"),
             refused("bad-request bad-job", "size nan", "elements tet4", why="that is no size"), refused("bad-wish", "size 5", "turn 90", "elements tet4", why="the limit is 60 degrees"),
             refused("bad-request bad-job", "elements tet4", why="a job has to say how large elements are"),
             refused("nothing-selected", "size 5", "group G faces on plane 0 0 999  0 0 1", "elements tet4", why="nothing is there"),
             refused("not-supported no-elements bad-request bad-job", "size 5", "elements quad8", why="no shell can fill a solid")]
    add(Case("bracket", "a plate with round corners and two holes", written([shape], "bracket"), known([shape]), runs, hex="swept"))


def broken():
    family("broken")
    good = box((10, 10, 10))
    text = written([good], "part")
    round_part = prism([circle((0, 0), 10)], 10.0)
    round_text = written([round_part], "part")
    syntax, content = "step-syntax", "step-content"
    wrong("empty", "a file with nothing in it", "", syntax, why="it is no STEP file")
    wrong("not_step", "a file of another kind", "solid cube\n  facet normal 0 0 1\n    outer loop\n      vertex 0 0 0\n    endloop\n  endfacet\nendsolid\n", syntax, why="it is an STL file")
    wrong("cut_off", "a file that ends in the middle", text[:len(text) * 2 // 3], syntax, why="the rest is missing")
    wrong("cut_off_early", "a file that ends in its header", text[:120], syntax, why="there is no data")
    header, data = text.split("DATA;\n")
    wrong("no_data", "a file without entities", header + "DATA;\nENDSEC;\nEND-ISO-10303-21;\n", "no-bodies", why="nothing is in it")
    wrong("no_solid", "a file with points only", header + "DATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\nENDSEC;\nEND-ISO-10303-21;\n", "no-bodies", why="points are no body")
    wrong("quote_open", "a string that doesn't end", text.replace("PRODUCT('part'", "PRODUCT('part", 1), syntax, why="the grammar is broken")
    wrong("same_number", "two entities with one number", text.replace("#3=", "#2=", 1), syntax, why="nobody can say which one is meant")
    place = lambda pattern, source=text: re.search(pattern, source)
    first = place(r"#\d+=PLANE\('',(#\d+)\)")
    wrong("missing_entity", "a plane whose axes aren't in the file", text.replace(first[0], first[0].replace(first[1], "#99999")), content, why="it points to nothing")
    wrong("wrong_entity", "a plane whose axes are a direction", text.replace(first[0], first[0].replace(first[1], place(r"(#\d+)=DIRECTION")[1])), content, why="that is no placement")
    wrong("missing_value", "a plane without its axes", text.replace(first[0], first[0].replace("'',", "'',$").replace(first[1], "")), content, why="a plane needs them")
    corner = place(r"CARTESIAN_POINT\('',\(10\.,10\.,10\.\)\)")
    for name, about, value, reasons in (("not_a_number", "a coordinate that is NAN", "NAN", syntax), ("infinite", "a coordinate that is too large for any number", "1.E999", syntax),
                                        ("text_number", "a coordinate that is a string", "'10.'", content)):
        wrong(name, about, text.replace(corner[0], f"CARTESIAN_POINT('',({value},10.,10.))"), f"{syntax} {content}" if reasons == syntax else reasons, why="it is no number")
    wrong("two_coordinates", "a point with two coordinates", text.replace(corner[0], "CARTESIAN_POINT('',(10.,10.))"), content, why="the file is one of solids")
    wrong("no_direction", "a direction without a length", re.sub(r"DIRECTION\('',\(0\.,0\.,1\.\)\)", "DIRECTION('',(0.,0.,0.))", text), content, why="it leads nowhere")
    for name, value in (("radius_zero", "0."), ("radius_negative", "-10.")):
        wrong(name, f"a cylinder with a radius of {value}", re.sub(r"(CYLINDRICAL_SURFACE\('',#\d+),10\.\)", rf"\1,{value})", round_text), content, why="there is no such cylinder")
    wrong("radius_differs", "a cylinder of 9 whose edges are circles of 10", re.sub(r"(CYLINDRICAL_SURFACE\('',#\d+),10\.\)", r"\1,9.)", round_text), "edge-off-surface", why="the edges aren't on it")
    wrong("circle_differs", "a circle of 9 through a vertex at 10", re.sub(r"(CIRCLE\('',#\d+),10\.\)", r"\1,9.)", round_text), "edge-off-curve edge-off-surface", why="the vertex isn't on it")
    cone = turned([[(0, 0), (10, 0), (4, 15), (0, 15)]])
    for name, angle in (("cone_no_angle", "0."), ("cone_right_angle", "1.5707963267948966"), ("cone_wide_angle", "2.5")):
        wrong(name, f"a cone with a half angle of {angle}", re.sub(r"(CONICAL_SURFACE\('',#\d+,[\d.]+),[\d.]+\)", rf"\1,{angle})", written([cone], "part")),
              content + " edge-off-surface not-supported", why="there is no such cone")
    odd = lambda pattern, new: re.sub(pattern, new, round_text, count=1)
    wrong("unknown_surface", "a kind of surface that nobody has written", odd(r"CYLINDRICAL_SURFACE\('',(#\d+),10\.\)", r"FANCY_SURFACE('',\1,10.)"), "not-supported", why="it can't be guessed")
    spline = written([prism([[Segment("spline", (10.0, 0.0), (10.0, 0.0), spline=(3, [(10, 0), (10, 20), (-20, 10), (-10, -20), (10, 0)], [0.0] * 4 + [1.0] + [2.0] * 4))]], 5.0)], "part")
    wrong("knots_backwards", "knots that go down", re.sub(r"\(4,1,4\),\(0\.,1\.,2\.\)", "(4,1,4),(0.,3.,2.)", spline), content, why="a spline needs them in order")
    wrong("knots_missing", "too few knots for its points", re.sub(r"\(4,1,4\)", "(4,4)", spline).replace("(0.,1.,2.)", "(0.,2.)"), content, why="the numbers don't fit")
    ball = written([rational_ball(10.0)], "part")
    wrong("weight_zero", "a rational surface with a weight of 0", re.sub(r"RATIONAL_B_SPLINE_SURFACE\(\(\(1\.", "RATIONAL_B_SPLINE_SURFACE(((0.", ball), content, why="its pole would lie nowhere")

    open_box = box((10, 10, 10))
    del open_box.faces[2]
    open_box.shells = [list(range(5))]
    wrong("face_missing", "a box without one of its sides", written([open_box], "part"), "open-shell", why="it has no inside")
    double = box((10, 10, 10))
    double.shells = [[0, 1, 2, 3, 4, 5, 3]]
    wrong("face_twice", "a box that names one side twice", written([double], "part"), "open-shell duplicate-face bad-structure not-supported", why="the shell isn't closed as it stands")
    inside_out = box((10, 10, 10))
    for face in inside_out.faces:
        face.loops = [[(edge, not along) for edge, along in reversed(loop)] for loop in face.loops]
        face.same = False
    wrong("inside_out", "a box whose faces all look inwards", written([inside_out], "part"), "inside-out sides-disagree", either_way=True, truth=known([good]),
          why="what is meant is clear, so turning it is as good as saying so")
    one_turned = box((10, 10, 10))
    face = one_turned.faces[0]
    face.loops, face.same = [[(edge, not along) for edge, along in reversed(loop)] for loop in face.loops], False
    wrong("one_face_turned", "a box with one face that looks inwards", written([one_turned], "part"), "open-shell normals-disagree inside-out", either_way=True, truth=known([good]),
          why="its edges don't agree, so it has to be said or mended")
    crosses = "loops-cross skin-crosses faces-cross boundary-crosses surface-crosses overlapping-elements skin-folds inside-out loops-reversed sides-disagree"
    bow = Shape()
    ring = [(0, 0), (20, 12), (20, 0), (0, 10)]
    ends = [[bow.vertex((*p, z)) for p in ring] for z in (0, 10)]
    rims = [[bow.edge(own[k], own[(k + 1) % 4]) for k in range(4)] for own in ends]
    posts = [bow.edge(ends[0][k], ends[1][k]) for k in range(4)]
    for k in range(4):
        (x0, y0), (x1, y1) = ring[k], ring[(k + 1) % 4]
        size = math.hypot(x1 - x0, y1 - y0)
        bow.face(("plane", (*ring[k], 0.0), ((y1 - y0) / size, (x0 - x1) / size, 0.0), ((x1 - x0) / size, (y1 - y0) / size, 0.0)),
                 [[(rims[0][k], True), (posts[(k + 1) % 4], True), (rims[1][k], False), (posts[k], False)]])
    bow.face(("plane", (0.0, 0.0, 0.0), (0.0, 0.0, -1.0), X), [[(edge, False) for edge in reversed(rims[0])]])
    bow.face(("plane", (0.0, 0.0, 10.0), Z, X), [[(edge, True) for edge in rims[1]]])
    wrong("bow_tie", "a prism whose outline crosses itself", written([bow.close()], "part"), crosses, why="one half of it is inside out")

    def plate_with(ring_of_hole):
        return written([prism([BLOCK, ring_of_hole], 10.0)], "part")
    wrong("hole_outside", "a plate with a hole beside it", plate_with(circle((90, 20), 5)), crosses + " open-face", why="the hole isn't in the face")
    wrong("hole_over_edge", "a hole that goes over the edge of its plate", plate_with(circle((58, 20), 5)), crosses, why="the loops cross")
    wrong("holes_crossing", "two holes that run into each other", written([prism([BLOCK, circle((25, 20), 6), circle((33, 20), 6)], 10.0)], "part"), crosses, why="the loops cross")
    wrong("hole_touches_edge", "a hole that touches the edge of its plate in a point", plate_with(circle((55, 20), 5)), crosses + " point-within-edge coincident-nodes", why="the plate has no thickness there")
    half = lambda r, z=0.0: [(0, z - r), ("arc", (0, z), 1), (0, z + r)]
    wrong("cavity_outside", "a cavity beside its solid", written([turned([half(10), half(4, 30)])], "part"), crosses + " not-within", why="there is nothing to be hollow")
    wrong("cavity_crossing", "a cavity that goes through the outside", written([turned([half(10), half(5, 8)])], "part"), crosses, why="the faces cross")
    wrong("cavities_crossing", "two cavities that run into each other", written([turned([half(20), half(6, 3), half(6, -3)])], "part"), crosses, why="the faces cross")
    pair = cells({(0, 0, 0)}, [0, 10], [0, 10], [0, 10]), box((10, 10, 10), (10, 10, 0))
    joined = Shape(volume=2000.0, area=1200.0)
    for own in pair:
        points, edges = len(joined.points), len(joined.edges)
        joined.points += own.points
        joined.edges += [type(edge)(tuple(end + points for end in edge.ends), edge.curve) for edge in own.edges]
        for face in own.faces:
            joined.face(face.surface, [[(edge + edges, along) for edge, along in loop] for loop in face.loops], face.same)
    wrong("touching_edge", "one solid of two boxes that touch along an edge", written([joined.close()], "part"), crosses + " coincident-nodes bad-structure open-shell", why="it is no solid along that edge")
    glued = Shape(volume=2000.0, area=1200.0)
    for own in pair:
        points = [glued.points.index(point) if point in glued.points else glued.vertex(point) for point in own.points]
        numbers = []
        for edge in own.edges:
            ends = [tuple(points[end] for end in way) for way in (edge.ends, edge.ends[::-1])]
            same = next(((number, before.ends == ends[0]) for number, before in enumerate(glued.edges) if before.ends in ends), None)
            numbers.append(same or (glued.edge(*ends[0], edge.curve), True))
        for face in own.faces:
            glued.face(face.surface, [[(numbers[edge][0], along == numbers[edge][1]) for edge, along in loop] for loop in face.loops], face.same)
    assert len(glued.points) == 14 and len(glued.edges) == 23
    wrong("sharing_edge", "one solid of two boxes that have one edge in common", written([glued.close()], "part"), crosses + " bad-structure open-shell not-supported",
          why="it is no solid along that edge")
    # Its surface comes to the middle from above and from below. A mesh would need two nodes there, in one place, so that name is as right as the others.
    wrong("horn", "a torus that touches itself in its middle", written([ring_of_tube(10, 10)], "part"), "not-supported step-content skin-crosses coincident-nodes",
          why="its surface meets itself there in a point")
    wrong("spindle", "a torus that crosses itself", written([ring_of_tube(8, 10)], "part"), "not-supported step-content skin-crosses", why="its inside is there twice")
    double_cone = turned([[(0, 0), (10, 0), (0, 10), (10, 20), (0, 20)]])
    wrong("cones_tip_to_tip", "two cones that touch with their tips", written([double_cone], "part"), crosses + " coincident-nodes bad-structure open-shell not-supported", why="it is no solid at that point")
    loop = assembled([(good, [(NONE, (0, 0, 0))])], "part")
    usage = re.search(r"(#\d+)=ADVANCED_BREP_SHAPE_REPRESENTATION", loop)[1]
    whole = re.search(r"(#\d+)=SHAPE_REPRESENTATION\('',", loop)[1]
    number = max(int(k) for k in re.findall(r"^#(\d+)=", loop, re.M))
    change = re.search(r"(#\d+)=ITEM_DEFINED", loop)[1]
    back = f"#{number + 1}=(REPRESENTATION_RELATIONSHIP('','',{whole},{usage}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION({change}) SHAPE_REPRESENTATION_RELATIONSHIP());\nENDSEC;\nEND-"
    wrong("assembly_loop", "an assembly that is a part of its own part", loop.replace("ENDSEC;\nEND-", back), "no-bodies step-content not-supported bad-structure", why="it has no beginning")
    wrong("no_units", "a file that doesn't say its unit", re.sub(r"\(\(#\d+,#\d+,#\d+\)\) REPRESENTATION_CONTEXT", "($) REPRESENTATION_CONTEXT", text), content + " not-supported", either_way=True,
          truth=known([good]), why="millimetres are a guess, which has to be reported if it is made")


def all_special():
    features()
    assemblies()
    overlaps()
    dialects()
    scales()
    settings()
    broken()
