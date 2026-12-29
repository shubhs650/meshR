"""Bodies that touch and are joined: by common faces, by ties, or by links once one of them is a shell or a beam"""

import math

from case import Case, add, either, family, known, meshed, refused
from rings import circle
from shapes import box, cells, prism, turned
from solids import grid
from step import moved, written

TAU = 2 * math.pi


def ring(inner, outer, low, high):
    return turned([[(inner, low), (outer, low), (outer, high), (inner, high)]])


def joined(name, about, shapes, *more, shares=("tet4", "tet10"), one="hex8", is_swept=True):
    """Solids that touch: refused as they are, and meshed once the job says how they are joined. The last one can have hexahedra of its own."""
    for shape in shapes:
        shape.name = "top" if shape is shapes[-1] else "base"
    second = {"hex8": "hex20", "wedge6": "wedge15"}
    others = " ".join(second[word] for word in one.split())
    runs = [refused("touching-bodies", "size 1/10", f"elements {kind}", why="nothing says whether they are joined") for kind in ("tet4", "hex20 wedge15")]
    runs += [meshed("share", "size 1/10", f"elements {kind}", joined=1, ties=0) for kind in shares]
    # Pyramids stand between hexahedra and tetrahedra. The common face may end within the sides of both, which no sweep can follow yet.
    refusals = "not-supported" if is_swept else "not-sweepable"

    def mixed(*job, **truth):
        return meshed(*job, **truth) if is_swept else either(refusals, *job, why="what the bodies have in common divides an edge at one end and not at the other", **truth)
    runs.append(mixed("share", "size 1/10", "elements tet4", f"elements {one} bodies named top", joined=1, ties=0))
    runs.append(refused(refusals, "share", "size 1/10", "elements tet10", f"elements {others} bodies named top", why="no solver has a pyramid with middle nodes"))
    if len(shapes) == 2:
        tie = "tie bodies named base to bodies named top", "size 1/10"
        runs += [meshed(*tie, f"elements {kind}", joined=1, ties=1) for kind in ("tet4", "tet10")]
        runs.append(mixed(*tie, "elements tet10", f"elements {others} bodies named top", joined=1, ties=1))
    add(Case(name, about, written(shapes, name), known(shapes, pieces=None, euler=None), [*runs, *more]))


def linked(name, about, shapes, step, order, left, **parts):
    """Solids of which some become shells or beams. `left` are those that stay, and `parts` says what the others are then. The file names them foot, floor or thin."""
    for shape in shapes:
        shape.name = "foot" if any(shape is one for one in left) else shape.name if shape.name == "floor" else "thin"
    if "shells" in parts:
        parts["shells"]["filled"] = parts["shells"]["middle"] * parts["shells"]["walls"][0]
    after = {key: value for key, value in {**known(left, pieces=None, euler=None), "joined": 1, **parts}.items() if value is not None}
    runs = [refused("touching-bodies", "size 1/12", *step, f"elements {kinds}", why="nothing says that the end is joined to what it stands on") for kinds in order[:1]]
    runs += [meshed("size 1/12", *step, "link", f"elements {kinds}", **after) for kinds in order]
    add(Case(name, about, written(shapes, name), {**known(shapes, pieces=None, euler=None), "whole": math.fsum(shape.volume for shape in shapes)}, runs))


def united(name, about, shapes, whole, walls, middle=None, tidy=()):
    """Solids that touch and are parts of one, which `whole` is. `tidy` are steps that walls need whose faces are in pieces."""
    shells = {"walls": sorted(walls), "parts": 1, "curved": whole.is_curved, **({"middle": middle} if middle else {})}
    runs = [refused("touching-bodies", "size 1/10", "idealise shells", "elements quad8", why="nothing joins the walls once they are shells")]
    runs += [meshed("unite", "size 1/10", f"elements {kind}") for kind in ("tet4", "tet10")]
    runs += [meshed("unite", *tidy, "size 1/12", "idealise shells", f"elements {kind}") for kind in ("quad8", "quad4", "tri6")]
    add(Case(name, about, written(shapes, name), {**known([whole]), "shells": shells}, runs))


def all_joined():
    family("joined")
    base = box((40, 30, 10))
    joined("stack", "two blocks with a whole face in common", [base, box((40, 30, 15), (0, 0, 10))], shares=("tet4", "tet10", "hex8", "hex20"))
    joined("block_on_plate", "a block on a part of a plate", [base, box((12, 10, 15), (8, 9, 10))])
    joined("flush_corner", "a block on the corner of a plate", [base, box((12, 10, 15), (0, 0, 10))])
    joined("shifted", "two blocks whose faces overlap in a part of each", [base, box((40, 30, 15), (15, 8, 10))], is_swept=False)
    joined("round_pad", "a round pad on a plate", [base, moved(turned([[(0, 0), (9, 0), (9, 6), (0, 6)]]), by=(20, 15, 10))], one="hex8 wedge6")
    joined("pin", "a pin through a plate, longer than its hole", [prism([[(0, 0), (60, 0), (60, 40), (0, 40)], circle((30, 20), 8)], 10.0), prism([circle((30, 20), 8)], 24.0)], one="hex8 wedge6")
    joined("collar", "a collar on a pipe", [ring(18, 20, 0, 50), ring(20, 28, 15, 25)], one="hex8")
    joined("flanges", "two flanges with their faces on each other", [ring(15, 30, 0, 6), ring(12, 27, 6, 12)], one="hex8")
    # From one outline to the other it is 55 degrees off a right angle, which is too much for a sweep between the two.
    joined("blocks_on_both_sides", "a plate between two blocks that stand on different parts of it", [base, box((16, 12, 15), (18, 14, -15)), box((16, 12, 15), (6, 6, 10))],
           meshed("share", "cut corners", "size 1/10", "elements hex20 wedge15", joined=1, ties=0))
    joined("tower", "four blocks on each other, each smaller than the one below", [box((40 - 8 * k, 40 - 8 * k, 10), (4 * k, 4 * k, 10 * k)) for k in range(4)])

    # What stands on something, and is a shell or a beam then
    foot = box((40, 40, 20), (-20, -20, -20))
    rod = turned([[(0, 0), (2.5, 0), (2.5, 50), (0, 50)]])
    linked("post_on_block", "a round post on a block", [foot, rod], ["idealise beams bodies named thin"], ["tet10 line3", "tet4 line2", "hex20 line3"], [foot],
           beams={"lengths": {"CIRC": 50.0}, "parts": 1}, links=1)
    # A block without one of its corners is no stack of layers in any direction, and has to be cut.
    notched = moved(cells([(i, j, k) for i in range(2) for j in range(2) for k in range(2) if i + j + k < 3], [0, 20, 40], [0, 20, 40], [0, 10, 20]), by=(-20, -20, -20))
    linked("post_on_notched", "a round post on a block without one of its corners", [notched, moved(rod, by=(-10, -10, 0))], ["idealise beams bodies named thin"], ["tet10 line3"], [notched],
           beams={"lengths": {"CIRC": 50.0}, "parts": 1}, links=1)
    posts = [moved(box((3, 5, 40)), by=(x, -10, 0)) for x in (-15, 12)]
    linked("two_posts", "two posts on a block", [foot, *posts], ["idealise beams bodies named thin"], ["tet10 line3", "hex8 line2"], [foot],
           beams={"lengths": {"RECT": 80.0}, "parts": 2}, links=2)
    fin = box((30, 2, 25), (-15, -1, 0))
    linked("fin_on_block", "a thin plate on a block", [foot, fin], ["idealise shells bodies named thin"], ["tet10 quad8", "tet4 tri3", "hex20 quad8"], [foot],
           shells={"middle": 750.0, "walls": [2.0], "parts": 1, "free": 110.0})
    rim, can = ring(24, 40, 0, 8), ring(29, 31, 8, 60)
    linked("can_on_ring", "a thin tube on a ring", [rim, can], ["idealise shells bodies named thin"], ["tet10 quad8", "tet4 quad4"], [rim],
           shells={"middle": TAU * 30 * 52, "walls": [2.0], "parts": 1, "free": 2 * TAU * 30, "curved": True})
    pipe, neck = ring(29, 31, 0, 50), ring(29, 31, 50, 90)
    linked("pipe_goes_on", "a pipe whose upper part is a shell", [pipe, neck], ["idealise shells bodies named thin"], ["tet10 quad8", "hex20 quad8"], [pipe],
           shells={"middle": TAU * 30 * 40, "walls": [2.0], "parts": 1, "free": 2 * TAU * 30, "curved": True})
    floor = box((60, 60, 2), (-30, -30, -2))
    floor.name = "floor"
    linked("post_on_floor", "a post on a thin floor", [floor, rod], ["idealise shells bodies named floor", "idealise beams bodies named thin"], ["quad8 line3", "tri3 line2"], [],
           shells={"middle": 3600.0, "walls": [2.0], "parts": 1, "free": 240.0}, beams={"lengths": {"CIRC": 50.0}, "parts": 1}, links=1)

    # Parts that are welded together: one solid of all, which can then become one shell
    lid = lambda low, high: turned([[(0, low), (50, low), (50, high), (0, high)]])
    united("can_in_courses", "a closed can of two rings and two lids", [lid(0, 2), ring(48, 50, 2, 40), ring(48, 50, 40, 78), lid(78, 80)],
           turned([[(0, 0), (50, 0), (50, 80), (0, 80)], [(0, 2), (48, 2), (48, 78), (0, 78)]]), [2.0], TAU * 49 * 78 + TAU * 49 ** 2, tidy=("merge-faces 0.001",))
    united("courses_step", "two rings of different thickness, flush inside", [ring(48, 50, 0, 60), ring(48, 51, 60, 120)],
           turned([[(48, 0), (50, 0), (50, 60), (51, 60), (51, 120), (48, 120)]]), [2.0, 3.0])
    united("plate_and_pad", "a plate with a pad on it", [box((90, 90, 3)), box((30, 30, 2), (30, 30, 3))],
           cells({(i, j, 0) for i, j in grid(3, 3)} | {(1, 1, 1)}, [0, 30, 60, 90], [0, 30, 60, 90], [0, 3, 5]), [3.0, 5.0], 8100.0)
    ribs = [0, 20, 22, 40, 42, 60, 62, 80]
    united("panel_of_plates", "a plate and three ribs", [box((80, 60, 2)), *(box((2, 60, 15), (x, 0, 2)) for x in (20, 40, 60))],
           cells({(i, 0, 0) for i in range(7)} | {(i, 0, 1) for i in (1, 3, 5)}, ribs, [0, 60], [0, 2, 17]), [2.0], 80 * 60 + 3 * 60 * 16)
