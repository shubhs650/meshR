"""Pressure vessel parts with exact volumes, and parts that a CAD kernel combined, with its own word for their volume and area"""

import math
import pathlib
import random
import re
import subprocess
import sys
import tempfile

from case import Case, add, family, solid, tets
from pierced import Tool, hole, nozzle, through_plane, through_sphere
from shapes import chamfered_box, turned
from step import Z
from volumes import Body, volume

sys.path.append(str(pathlib.Path(__file__).resolve().parents[2] / "outside"))
from vessel_parts import Part, lug  # noqa: E402

TAU = 2 * math.pi


def torispherical(outside, wall, straight):
    """A crown as wide as the diameter and a knuckle of a tenth, as in DIN 28011"""
    crown, knuckle = outside, outside / 10
    x = outside / 2 - knuckle
    up = math.sqrt((crown - knuckle) ** 2 - x ** 2)
    way = (x / (crown - knuckle), up / (crown - knuckle))
    at = lambda radius: (radius * way[0], -up + radius * way[1])
    # Outside from the straight part to the top, and back inside
    return [(outside / 2 - wall, -straight), (outside / 2, -straight), (outside / 2, 0), ("arc", (x, 0), 1), at(crown), ("arc", (0, -up), 1), (0, crown - up),
            (0, crown - wall - up), ("arc", (0, -up), -1), at(crown - wall), ("arc", (x, 0), -1), (outside / 2 - wall, 0)]


def vessels():
    family("vessels")
    for wall, size in ((20, "1/12"), (4, "1/12"), (1, "1/20")):
        r = 200
        solid(f"head_ellipsoidal_{r // wall}", f"a 2:1 head with a radius of {r // wall} walls", turned([
            [(r, -30), (r + wall, -30), (r + wall, 0), ("ellipse", (0, 0), (r + wall, r / 2 + wall), 0.0, 1), (0, r / 2 + wall), (0, r / 2), ("ellipse", (0, 0), (r, r / 2), 0.0, -1), (r, 0)]]),
            sizes=(size,), hex="blocks")
    solid("head_torispherical", "a crown and a knuckle", turned([torispherical(400, 8, 30)]), sizes=("1/12",), hex="blocks")
    solid("head_flat", "a flat end with a knuckle", turned([[(190, -40), (200, -40), (200, 0), ("arc", (180, 0), 1), (180, 20), (0, 20), (0, 10), (180, 10), ("arc", (180, 0), -1), (190, 0)]]),
          sizes=("1/12",), hex="blocks")
    half = lambda r, long: [(0, -r), ("arc", (0, 0), 1), (r, 0), (r, long), ("arc", (0, long), 1), (0, long + r)]
    solid("vessel_closed", "a cylinder with half spheres and the cavity between them", turned([half(110, 300), half(100, 300)]), sizes=("1/15",), hex="blocks")
    small, large = 100.0, 200.0
    lean = math.radians(30)
    solid("cone_knuckles", "a cone between two cylinders, with sharp corners", turned([
        [(large, 0), (large + 10, 0), (large + 10, 100), (small + 10, 100 + 100 / math.tan(lean)), (small + 10, 400), (small, 400), (small, 100 + 100 / math.tan(lean)), (large, 100)]]),
        sizes=("1/15",), hex="turned")
    left, right = [], []
    for k in range(6):
        for own, r in ((left, 100.0), (right, 102.0)):
            own += [(r, 20.0 * k), (r + 15, 20.0 * k + 6), (r + 15, 20.0 * k + 12), (r, 20.0 * k + 18)]
    solid("bellows", "six waves in a thin wall", turned([right + left[::-1]]), sizes=("1/20",), hex="turned")

    def flange(name, about, outer, bore, thick, hub, count, circle_at, bolt, sizes=("1/12",)):
        profile = [(bore, 0), (outer, 0), (outer, thick), *(((hub[0], thick), (hub[1], hub[2])) if hub else ()), (bore, hub[2] if hub else thick)]
        if not bore:
            profile = [(0, 0), (outer, 0), (outer, thick), (0, thick)]
        shape = turned([profile], 0)
        low = next(k for k, face in enumerate(shape.faces) if face.surface[0] == "plane" and face.surface[2][2] < 0)
        high = next(k for k, face in enumerate(shape.faces) if face.surface[0] == "plane" and face.surface[1][2] == thick)
        for k in range(count):
            angle = TAU * (k + 0.5) / count
            hole(shape, Tool((circle_at * math.cos(angle), circle_at * math.sin(angle), 0.0), Z), bolt, (low, through_plane((0, 0, 0), Z)), (high, through_plane((0, 0, thick), Z)))
        solid(name, about, shape, sizes=sizes, hex="blocks" if hub else "swept")
    flange("flange_blind_8", "a plate with 8 bolt holes", 110, 0, 18, None, 8, 90, 9)
    flange("flange_ring_4", "a loose ring with 4 holes", 82, 45, 16, None, 4, 65, 9)
    flange("flange_neck_8", "a hub that gets thinner towards the pipe", 110, 50, 20, (70, 56, 60), 8, 90, 9)
    flange("flange_neck_24", "24 holes with narrow bridges between them", 300, 200, 40, (225, 208, 110), 24, 270, 15, sizes=("1/15",))
    ball = lambda r: [(0, -r), ("arc", (0, 0), 1), (0, r)]
    shape = turned([ball(150), ball(147)], 0)
    for way, bore, wall in (((0, 0, 1), 40, 4), ((0, 0.2, -1), 25, 3), ((1, 0, 0), 15, 3)):
        nozzle(shape, Tool((0, 0, 0), way), bore + wall, 190, (0, through_sphere((0, 0, 0), 150)), bore, (1, through_sphere((0, 0, 0), 147)), 48)
    solid("ball_vessel", "a spherical vessel with a wall of a fiftieth and three nozzles", shape, sizes=("1/15",), hex="blocks")


def ask(name, part, folder):
    """The STEP file that the kernel writes, and what it says of the shape: volume, area, and the pieces and Euler's number of its surface by a mesh"""
    path = pathlib.Path(folder) / name
    script = [*part.lines, "all[]=Volume{:};", "faces[]=Surface{:};", "m=0;", "a=0;", "For k In {0:#all[]-1}", "m+=Mass Volume{all[k]};", "EndFor",
              "For k In {0:#faces[]-1}", "a+=Mass Surface{faces[k]};", "EndFor", 'Printf("found %g %.16g %.16g", #all[], m, a);', f'Save "{path}.step";',
              "Mesh.MeshSizeFromCurvature=16;", "Mesh.MshFileVersion=2.2;", "Mesh 2;", f'Save "{path}.msh";', "Exit;"]
    path.with_suffix(".geo").write_text("\n".join(script))
    done = subprocess.run(["gmsh", "-", f"{path}.geo", "-v", "3"], capture_output=True, text=True, cwd=folder)
    if "Error" in done.stdout + done.stderr:
        print(name, [line for line in (done.stdout + done.stderr).splitlines() if "Error" in line][:1])
    words = next((line.split()[-3:] for line in done.stdout.splitlines() if "found " in line), None)
    if not words:
        return None
    bodies, volume, area = int(words[0]), float(words[1]), float(words[2])
    lines = path.with_suffix(".msh").read_text().split("$Elements\n")[1].splitlines()[1:]
    corners = [tuple(map(int, line.split()[-3:])) for line in lines if line.split()[1:2] == ["2"]]
    sides = {tuple(sorted(side)) for a, b, c in corners for side in ((a, b), (b, c), (c, a))}
    parent = {}

    def root(k):
        while parent.setdefault(k, k) != k:
            parent[k] = parent[parent[k]]
            k = parent[k]
        return k
    for a, b in sides:
        parent[root(a)] = root(b)
    nodes = {k for corner in corners for k in corner}
    truth = {"volume": volume, "area": area, "bodies": bodies, "pieces": len({root(k) for k in nodes}), "euler": len(nodes) - len(sides) + len(corners), "curved": True}
    if 2 * len(sides) != 3 * len(corners):
        # The kernel couldn't mesh every face, so it knows nothing of the whole surface.
        print(f"{name}: its surface isn't closed in Gmsh's mesh")
        truth["pieces"] = truth["euler"] = None
    text = path.with_suffix(".step").read_text()
    text = re.sub(r"FILE_NAME\(.*?\);", f"FILE_NAME('{name}','',(''),(''),'tests/corpus/make.py with the CAD kernel of Gmsh','','');", text, flags=re.S)
    return text, truth


# Taken from the committed files if the kernel isn't there
KEPT = {}


def kernel(name, about, part, volume=None, sizes=("1/12",), hex=None, close=3e-6):
    """A part that the kernel combined. `volume` is what a formula says, and else the kernel's own value counts, which is good to `close`."""
    if name in KEPT:
        text, truth = KEPT[name]
    elif KEPT:
        return  # One that the kernel couldn't make
    else:
        with tempfile.TemporaryDirectory() as folder:
            found = ask(name, part, folder)
        is_off = found and volume is not None and abs(found[1]["volume"] - volume) > 1e-5 * volume
        if is_off:
            print(f"{name}: Gmsh finds {found[1]['volume']}, and it is {volume}")
            found[1]["area"] = None
        if not found or is_off and abs(found[1]["volume"] - volume) > 1e-3 * volume:
            # Its file would describe something else, so nobody could say what is right.
            print(f"{name} is left out: Gmsh finds {found and found[1]['volume']}, and it is {volume}")
            return
        text, truth = found
        if volume is not None:
            truth["volume"] = volume
        truth["close"] = close
    add(Case(name, about, text, truth, tets(sizes), hex=hex))


def joined(name, about, added, removed=(), **more):
    """Everything in `added` as one body without everything in `removed`, with its volume by `volumes`"""
    part = Part()

    def number(body):
        kind = {"box": "Box", "ball": "Sphere", "cylinder": "Cylinder", "cone": "Cone"}[body.kind]
        values = [x for size in body.sizes for x in (size if isinstance(size, (tuple, list)) else [size])]
        made = part.solid(f"{kind}({{}})={{{{{','.join(map(repr, values))}}}}};")
        if body.about:
            axis, angle, about = body.about
            part.lines.append(f"Rotate{{{{{','.join(map(repr, axis))}}},{{{','.join(map(repr, about))}}},{angle!r}}}{{Volume{{{made}}};}}")
        return made
    first, *others = map(number, added)
    result = f"Volume{{{first}}}"
    for kind, own in (("BooleanUnion", others), ("BooleanDifference", list(map(number, removed)))):
        if own:
            part.lines.append(f"r{part.number()}()={kind}{{{result};Delete;}}{{Volume{{{','.join(map(str, own))}}};Delete;}};")
            result = f"Volume{{r{part.last}()}}"
    kernel(name, about, part, volume=None if name in KEPT else volume(added, removed), **more)


def combined():
    family("combined")
    box, ball, cylinder, cone = (lambda *sizes, kind=kind: Body(kind, *sizes) for kind in ("box", "ball", "cylinder", "cone"))

    def tee(name, about, others, **more):
        """Pipes of one size that meet"""
        both = [[cylinder((0, 0, -120), (0, 0, 240), r), *(cylinder((0, 0, 0), way, r) for way in others)] for r in (50, 44)]
        joined(name, about, *both, **more)
    tee("tee_equal", "two pipes of the same width: their edges cross where they are tangent", [(120, 0, 0)], hex="blocks")
    tee("cross_equal", "the same with a branch on both sides", [(120, 0, 0), (-120, 0, 0)], hex="blocks")
    # The branch reaches 0.7 above the end of the pipe, which leaves a sliver there.
    tee("wye_equal", "a branch of the same width at 45 degrees", [(130, 0, 130)], hex="blocks")
    joined("wye_equal_long", "the same where the pipe goes on beyond the branch", *([cylinder((0, 0, -120), (0, 0, 300), r), cylinder((0, 0, 0), (130, 0, 130), r)] for r in (50, 44)), hex="blocks")
    # The cut between them ends at the plane, on edges that meet the curves across from each other.
    joined("tee_half", "half of a pipe with a branch nearly as wide, up to the plane through both axes", [cylinder((0, 0, -120), (0, 0, 240), 50), cylinder((0, 0, 0), (130, 0, 0), 46)],
           [cylinder((0, 0, -120), (0, 0, 240), 44), cylinder((0, 0, 0), (130, 0, 0), 41), box((-60, -60, -130), (200, 60, 260))], hex="blocks")
    # The flat ends of the branch's half have narrow corners, and only one of the two is a good net.
    joined("tee_half_leaning", "the same with a branch at 60 degrees", [cylinder((0, 0, -120), (0, 0, 240), 50), cylinder((0, 0, 0), (156, 0, 90), 45)],
           [cylinder((0, 0, -120), (0, 0, 240), 44), cylinder((0, 0, 0), (156, 0, 90), 40), box((-60, -60, -130), (300, 60, 300))], hex="blocks")
    # Where the walls differ, one of the two edges between the pipes has corners and the other one has none.
    walls = lambda way, *radii: [[cylinder((0, 0, -120), (0, 0, 240), pipe), cylinder((0, 0, 0), way, branch)] for pipe, branch in radii]
    joined("tee_one_bore", "two pipes of the same bore, where the branch has the thinner wall", *walls((120, 0, 0), (50, 49), (44, 44)), hex="blocks")
    joined("tee_one_outside", "two pipes of the same width, where the branch has the thicker wall", *walls((120, 0, 0), (50, 50), (45, 44)), hex="blocks")
    joined("tee_one_outside_leaning", "the same with a branch at 60 degrees", *walls((130, 0, 75), (50, 50), (45, 44)), hex="blocks")
    hull, bore = walls((120, 0, 0), (50, 49), (44, 44))
    joined("tee_one_bore_half", "half of a tee with one bore, whose corner is in the middle of the edge inside", hull, [*bore, box((-60, -60, -130), (200, 60, 260))], hex="blocks")
    shell, hollow = cylinder((0, 0, 0), (0, 0, 200), 100), cylinder((0, 0, 0), (0, 0, 200), 92)
    joined("lifting_lug", "a plate with a hole on a shell", [shell, box((95, -6, 70), (55, 12, 60))], [hollow, cylinder((130, -20, 100), (0, 40, 0), 12)])
    kernel("lug_on_pad", "a plate with a round top and a hole, on a pad on a shell", lug(100, 8, 200, (60, 6, 100), 12, 50, 40, 10)[0], hex="blocks")
    # Layers square to the shell's axis leave the least here, and lead nowhere. Those along it do.
    kernel("lug_on_large_shell", "the same on a shell that hardly bends under the pad", lug(500, 14, 700, (160, 12, 260), 25, 120, 110, 22)[0], hex="blocks")
    joined("shell_on_saddle", "a shell on a plate that reaches around it", [cylinder((0, 0, 0), (0, 0, 300), 100), box((-160, -80, 130), (160, 160, 12)), box((-172, -90, 110), (12, 180, 52))],
           [cylinder((0, 0, 0), (0, 0, 300), 92)])
    long = lambda start, end, r: [box((start, -r, 80), (end - start, 2 * r, 40)), *(cylinder((start, 0, z), (end - start, 0, 0), r) for z in (80, 120))]
    joined("hand_hole", "a shell with a neck that has two round and two straight sides", [shell, *long(60, 130, 14)], [hollow, *long(50, 140, 10)], hex="blocks")
    # An edge with a corner in the middle of its row has lines and curves in it, and its two sides of the wall are one face outside and three inside.
    joined("hand_hole_half", "half of a shell with a neck that has round and straight sides", [shell, *long(60, 130, 14)], [hollow, *long(50, 140, 10), box((-120, 0, -10), (260, 120, 220))], hex="blocks")
    joined("duct_on_pipe", "a square duct on a shell", [shell, box((60, -30, 70), (75, 60, 60))], [hollow, box((50, -24, 76), (90, 48, 48))], hex="blocks")
    # Each cut between its plates and the shell ends in the middle of an edge of another piece, which has nothing across from there.
    joined("bracket_on_shell", "a plate with two ribs and a hole on a shell", [shell, box((95, -35, 80), (45, 70, 8)), *(box((95, y, 88), (38, 6, 60)) for y in (-24, 18))],
           [hollow, cylinder((125, 0, 70), (0, 0, 30), 5)], hex="blocks")
    # What stands on a wall is cut off along it and leaves its outline there. The other side of the wall needs that too, or the wall has to be cut along all sides of the outline.
    ribbed = [shell, box((50, -40, 70), (105, 80, 8)), box((50, 22, 78), (80, 6, 60))]
    joined("ribs_on_shell", "a base plate with a rib on a shell", ribbed, [hollow], hex="blocks")
    joined("ribs_on_shell_half", "half of it, where the outline ends at the plane of symmetry", ribbed, [hollow, box((-120, -120, -10), (300, 120, 220))], hex="blocks")
    joined("post_on_dome", "a square post on half a ball", [ball((0, 0, 0), 100), box((25, -12, 60), (24, 24, 70))], [ball((0, 0, 0), 92), box((-120, -120, -120), (240, 240, 120))], hex="blocks")
    joined("blocks_across", "a plate with a block on one side and one that is turned by 30 degrees on the other, so that their outlines cross",
           [box((0, 0, 0), (120, 90, 10)), box((25, 20, 10), (50, 40, 30)), box((45, 35, -30), (45, 35, 30)).turned((0, 0, 1), math.radians(30), (60, 45, 0))], hex="blocks")
    # Lines of one nozzle's cut that go on through the wall lean beside the other nozzle, so planes do better here.
    near = lambda pipe, branch: [cylinder((0, 0, 0), (0, 0, 300), pipe), *(cylinder((0, 0, z), (150, 0, 0), branch) for z in (112.5, 187.5))]
    joined("nozzles_near", "a shell with two nozzles beside each other", near(100, 30), near(92, 25), hex="blocks")
    # Seen from the far side of one of these holes, the next one is behind it.
    sunk = [(70, 60), (110, 60), (70, 100), (150, 30)]
    joined("plate_countersunk", "a plate with four countersunk holes, two of them beside a third", [box((0, 0, 0), (200, 120, 20))],
           [*(cylinder((x, y, -1), (0, 0, 22), 6) for x, y in sunk), *(cone((x, y, 12), (0, 0, 10), 6, 12.25) for x, y in sunk)], hex="swept")
    lugs = lambda r: [cylinder((0, y, 0), (0, 0, 14), r) for y in (-42, 42)]
    joined("cap_with_lugs", "a cap with two drilled lugs at its foot", [cylinder((0, 0, 0), (0, 0, 28), 34), *lugs(13)], [cylinder((0, 0, 0), (0, 0, 25), 28), *lugs(5)], hex="blocks")
    # What stands on a side of a stack of layers leaves an outline there that no line of the stack follows.
    block, hole = box((-30, -20, 0), (60, 40, 30)), cylinder((0, 0, 0), (0, 0, 30), 8)
    joined("boss_on_block", "a round boss on the side of a block with a hole through it", [block, cylinder((-4, 0, 14), (0, 38, 0), 9)], [hole], hex="blocks")
    joined("boss_near_edge", "the same half a millimetre from an edge", [block, cylinder((6, 0, 10.5), (0, 38, 0), 10)], [hole], hex="blocks")
    joined("bosses_on_block", "bosses on three sides of a block, two of them beside each other",
           [block, cylinder((-16, 0, 16), (0, 38, 0), 10), cylinder((12, 0, 13), (0, 34, 0), 8), cylinder((0, 4, 15), (45, 0, 0), 7), box((-10, -30, 8), (24, 15, 13))], [hole], hex="blocks")
    # Three boxes that turn around one axis, each with two of its sides
    high = 20 / math.sqrt(3)
    side = lambda: box((-10, 5, 15 - high / 2), (20, 30, high))
    joined("boss_hexagonal", "a boss with six sides on a block", [block, side(), *(side().turned((0, 1, 0), turn, (0, 0, 15)) for turn in (TAU / 6, TAU / 3))], [hole], hex="blocks")
    joined("pipe_on_block", "a pipe that ends on the side of a block", [block, cylinder((2, 0, 15), (0, 42, 0), 11)], [hole, cylinder((2, 20, 15), (0, 30, 0), 7)], hex="blocks")
    joined("duct_on_block", "a square pipe with a round bore that ends on the side of a block", [block, box((-11, 5, 4), (22, 35, 22))], [hole, cylinder((0, 20, 15), (0, 30, 0), 7)], hex="blocks")
    joined("lug_on_block", "a plate with a round top and a hole on the side of a block", [block, box((-12, 5, 11), (24, 30, 8)), cylinder((0, 35, 11), (0, 0, 8), 12)], [hole, cylinder((0, 35, 5), (0, 0, 20), 5)], hex="blocks")
    joined("blocks_with_pipe", "two blocks with a pipe between them", [block, box((-30, 45, 5), (60, 40, 30)), cylinder((3, 10, 17), (0, 50, 0), 10)],
           [hole, cylinder((0, 65, 0), (0, 0, 40), 8), cylinder((3, 20, 17), (0, 25, 0), 6)], hex="blocks")
    rim, bore = cylinder((0, 0, 0), (0, 0, 30), 60), cylinder((0, 0, 0), (0, 0, 30), 35)
    around = lambda turn, reach: (reach * math.cos(turn), reach * math.sin(turn), 0.0)
    joined("boss_on_rim", "a round boss on the rim of a flange", [rim, cylinder((*around(0.4, 40)[:2], 16), around(0.4, 40), 9)], [bore], hex="blocks")
    joined("ring_with_lugs", "a ring with two bosses beside each other and a lug on its outside",
           [cylinder((0, 0, 0), (0, 0, 40), 60), *(cylinder((*around(turn, 40)[:2], 20), around(turn, 34), 10) for turn in (0.4, 0.85)), box((-75, -12, 14), (30, 24, 10))],
           [cylinder((0, 0, 0), (0, 0, 40), 44)], hex="blocks")
    # What turns around the axis, without what is beyond the six sides. The chamfers are 30 degrees off the flat ends.
    def hexagonal(across, turned, removed):
        far = 2 * across
        beyond = lambda: box((across / 2, -far, -far), (far, 2 * far, 2 * far))
        return turned, [*(beyond().turned((0, 0, 1), k * TAU / 6, (0, 0, 0)) for k in range(6)), *removed]
    slope = math.tan(math.radians(30))
    joined("hex_nut", "a nut with six sides, whose ends and bore are chamfered",
           *hexagonal(30, [cone((0, 0, 0), (0, 0, 4 * slope), 14, 18), cylinder((0, 0, 4 * slope), (0, 0, 18 - 8 * slope), 18), cone((0, 0, 18 - 4 * slope), (0, 0, 4 * slope), 18, 14)],
                      [cylinder((0, 0, -1), (0, 0, 20), 8.75), cone((0, 0, 0), (0, 0, 1.5), 10.25, 8.75), cone((0, 0, 16.5), (0, 0, 1.5), 8.75, 10.25)]), hex="blocks")
    joined("hex_bolt", "a bolt with six sides on its head", *hexagonal(30, [cylinder((0, 0, 0), (0, 0, 12.5 - 4 * slope), 18), cone((0, 0, 12.5 - 4 * slope), (0, 0, 4 * slope), 18, 14),
                                                                                    cylinder((0, 0, -58), (0, 0, 58), 10), cone((0, 0, -60), (0, 0, 2), 8, 10)], []), hex="blocks")
    # The blind end of the bore needs a core and halves around it, and the wings with their holes need a plane on each side of it.
    winged = [cylinder((0, 0, 0), (0, 0, 38), 13), box((-32, 5, 0), (64, 8, 38))]
    drilled = [cylinder((x, 0, 19), (0, 20, 0), 3.5) for x in (-23, 23)]
    joined("socket_round", "a socket with wings on a wall, whose bore ends in half a ball", winged, [*drilled, cylinder((0, 0, 12), (0, 0, 30), 9), ball((0, 0, 12), 9)], hex="blocks")
    joined("socket_chamfered", "the same with a flat end and a chamfer around it", winged, [*drilled, cylinder((0, 0, 7), (0, 0, 35), 9), cone((0, 0, 4), (0, 0, 3), 6, 9)], hex="blocks")
    def filleted(name, about, outer, fillet, low, thick, wide=30.0, high=26.0, bore=9.5, inner=6.5, bottom=3.0, drill=1.3):
        """Such a socket with a round corner at the bottom of its bore, and fillets between it and the side of its wings at the height `low`"""
        part = Part()
        # The middle of a fillet, and where it touches the socket
        x, y = math.sqrt((outer + fillet) ** 2 - (low - fillet) ** 2), low - fillet
        near, foot = math.sqrt(outer ** 2 - low ** 2) - 1, y * outer / (outer + fillet)
        fillets = [part.cut(part.box((min(side * near, side * x), foot, 0), (x - near, low + 1 - foot, high)), part.cylinder((side * x, y, 0), (0, 0, high), fillet)) for side in (1, -1)]
        body = part.join(part.cylinder((0, 0, 0), (0, 0, high), outer), part.box((-wide, low, 0), (2 * wide, thick, high)), *fillets)
        corner = bore - inner
        pit = part.turned([(0, bottom), (inner, bottom), ("arc", (inner, bottom + corner)), (bore, bottom + corner), (bore, high + 4), (0, high + 4)])
        part.cut(body, pit, *(part.cylinder((side * 21, 0, high / 2), (0, 20, 0), drill) for side in (1, -1)))
        # Half of a circle's chord, added up from one height to another
        chords = lambda r, start, end: sum(sign * (h * math.sqrt(r * r - h * h) + r * r * math.asin(h / r)) / 2 for h, sign in ((end, 1), (start, -1)))
        outline = 2 * (chords(outer, -outer, foot) + x * (low - foot) - chords(fillet, foot - y, low - y) + wide * thick + chords(outer, low + thick, outer))
        round_part = math.pi * (inner ** 2 * corner + inner * math.pi * corner ** 2 / 2 + corner ** 3 * 2 / 3)
        volume = outline * high - round_part - math.pi * bore ** 2 * (high - bottom - corner) - 2 * math.pi * drill ** 2 * thick
        kernel(name, about, part, volume=volume, hex="blocks")
    filleted("socket_filleted", "the same with fillets at the wings and in the bore", 13.0, 3.0, 9.0, 3.5)
    filleted("socket_with_plate", "a socket through the middle of a plate, with fillets on one side", 13.0, 3.0, 6.5, 4.0)
    def valve(name, about, bolts):
        """A hollow ball between two flanged pipes, and a neck with a flange. All pipes cross within the ball, so each of them adds only what is outside of it."""
        part = Part()
        ends = [part.cylinder((x, 0, 0), (6, 0, 0), 27) for x in (-50, 44)]
        body = part.join(part.cylinder((-50, 0, 0), (100, 0, 0), 16), part.ball((0, 0, 0), 26), part.cylinder((0, 0, 0), (0, 0, 44), 17), part.cylinder((0, 0, 38), (0, 0, 6), 30), *ends)
        holes = [part.cylinder((23.5 * math.cos(a), 23.5 * math.sin(a), 36), (0, 0, 10), 2.5) for a in (math.pi / 8 + k * math.pi / 4 for k in range(bolts))]
        part.cut(body, part.cylinder((-50, 0, 0), (100, 0, 0), 11.5), part.ball((0, 0, 0), 19), part.cylinder((0, 0, 0), (0, 0, 46), 12.5), *holes)
        beyond = lambda r, far, own: math.pi * r * r * far - 2 * math.pi / 3 * (own ** 3 - (own ** 2 - r * r) ** 1.5)
        whole = lambda own, run, neck: 4 * math.pi / 3 * own ** 3 + 2 * beyond(run, 50, own) + beyond(neck, 44, own)
        rims = math.pi * 6 * (2 * (27 ** 2 - 16 ** 2) + 30 ** 2 - 17 ** 2 - bolts * 2.5 ** 2)
        kernel(name, about, part, volume=whole(26, 16, 17) - whole(19, 11.5, 12.5) + rims, hex="blocks")
    valve("valve", "a hollow ball between two flanged pipes, with a flanged neck", 0)
    valve("valve_with_bolts", "the same with bolt holes in the flange of its neck", 8)
    joined("slot_in_rod", "a rod with a long pocket that ends in it", [cylinder((0, 0, 0), (0, 0, 200), 40)], long(20, 45, 12), hex="blocks")
    branches = lambda r: [cylinder((0, 0, 50 + 75 * k), (100, 0, 0), r) for k in range(5)]
    joined("manifold", "a header with five branches", [cylinder((0, 0, 0), (0, 0, 400), 40), *branches(20)], [cylinder((0, 0, 0), (0, 0, 400), 34), *branches(16)])
    joined("three_bores", "three equal bores that cross in the middle of a cube", [box((-20, -20, -20), (40, 40, 40))],
           [cylinder(start, way, 12) for start, way in (((-20, 0, 0), (40, 0, 0)), ((0, -20, 0), (0, 40, 0)), ((0, 0, -20), (0, 0, 40)))])
    joined("snowman", "three balls that run into each other", [ball((0, 0, 0), 20), ball((0, 0, 30), 14), ball((0, 0, 50), 9)])
    joined("edge_drilled", "holes along two edges of a cube", [box((0, 0, 0), (40, 40, 40))], [cylinder((0, 0, 0), (0, 0, 40), 10), cylinder((40, 40, -5), (0, 0, 30), 10)], hex="blocks")
    for sunk, name in ((1.0, "10"), (0.01, "1000")):
        angle = math.degrees(math.acos(1 - sunk / 10))
        joined(f"rod_on_plate_{name}", f"a rod that is sunk into a plate by {sunk}, so that they meet at {angle:.1f} degrees",
               [box((-40, -30, -10), (80, 60, 10)), cylinder((-30, 0, 10 - sunk), (60, 0, 0), 10)])
    chance = random.Random(5)
    joined("cheese", "a cube without twenty balls at random places", [box((0, 0, 0), (50, 50, 50))],
           [ball(tuple(round(chance.uniform(0, 50), 2) for _ in range(3)), round(chance.uniform(3, 9), 2)) for _ in range(20)])
    for seed in range(1, 13):
        chance = random.Random(100 + seed)
        near = lambda reach: tuple(round(chance.uniform(-reach, reach), 2) for _ in range(3))
        size = lambda low, high: round(chance.uniform(low, high), 2)

        def one():
            kind, at = chance.choice(["box", "box", "cylinder", "cylinder", "ball", "cone"]), near(18)
            if kind == "ball":
                return ball(at, size(6, 14))
            made = box(at, tuple(size(8, 30) for _ in range(3))) if kind == "box" else cylinder(at, near(30), size(4, 10)) if kind == "cylinder" else \
                cone(at, near(25), size(6, 12), size(1, 5))
            return made.turned(near(1), size(0, 3), at)
        joined(f"random_{seed:02}", "a cube with three random bodies added and three taken away", [box((-20, -20, -20), (40, 40, 40)), *(one() for _ in range(3))], [one() for _ in range(3)])

    part = Part()
    # Not over the seams of the cylinders, where the kernel fails
    out = lambda reach: (reach * math.cos(0.5), reach * math.sin(0.5), 0.0)
    start = (*out(60)[:2], 150.0)
    shell = part.cylinder((0, 0, 0), (0, 0, 300), 105)
    plate = part.common(part.cylinder((0, 0, 0), (0, 0, 300), 115), part.cylinder(start, out(100), 65))
    whole = part.join(shell, plate, part.cylinder(start, out(110), 38))
    part.cut(whole, part.cylinder((0, 0, 0), (0, 0, 300), 95), part.cylinder(start, out(110), 30))
    kernel("nozzle_with_pad", "a plate around the foot of a nozzle", part, close=1e-4)
    part = Part()
    r, wall = 200, 10
    outside = part.turned([(0, 0), (r + wall, 0), ("ellipse", (0, 0), (r + wall, 0)), (0, r / 2 + wall)])
    necks = [part.cylinder((0, 0, 0), (0, 0, 180), 40), part.cylinder((120, 0, 0), (0, 0, 150), 25)]
    inside = part.turned([(0, 0), (r, 0), ("ellipse", (0, 0), (r, 0)), (0, r / 2)])
    bores = [part.cylinder((0, 0, 0), (0, 0, 180), 34), part.cylinder((120, 0, 0), (0, 0, 150), 20)]
    part.cut(part.join(outside, *necks), inside, *bores)
    kernel("head_two_nozzles", "an ellipsoidal head with a nozzle in its middle and one near its rim", part, close=1e-4)
    part = Part()
    part.common(part.ball((0, 0, 0), 30), part.ball((40, 0, 0), 30))
    kernel("lens_of_balls", "what two balls have in common, with a sharp edge", part, volume=math.pi * (4 * 30 + 40) * (2 * 30 - 40) ** 2 / 12)
    part = Part()
    block = part.box((0, 0, 0), (40, 30, 20))
    part.lines.append(f"e[]=Unique(Abs(Boundary{{Surface{{Abs(Boundary{{Volume{{{block}}};}})}};}}));Fillet{{{block}}}{{e[]}}{{5}}")
    kernel("fillets_of_kernel", "a box whose edges the kernel rounded", part, volume=30 * 20 * 10 + 10 * (600 + 200 + 300) + math.pi * 25 * 60 + 4 / 3 * math.pi * 125)
    joined("eighth_of_ball", "three flat sides and a round one, which all have three edges", [ball((0, 0, 0), 20)], [box(at, (60, 60, 60)) for at in ((-60, -30, -30), (-30, -60, -30), (-30, -30, -60))], hex="blocks")
    joined("quarter_of_ball", "two halves of a disc and a round side between them, which all have two edges", [ball((0, 0, 0), 20)], [box(at, (60, 60, 60)) for at in ((-30, -60, -30), (-30, -30, -60))], hex="blocks")
    # By how much a rounding makes the block narrower, over its height, and the square of that
    lost, squared = (1 - math.pi / 4) * 64, (5 / 3 - math.pi / 2) * 512

    def block_with(name, about, edges, volume):
        """A block with some edges rounded by 8, each named by the coordinates that are the same along it"""
        part = Part()
        block = part.box((0, 0, 0), (40, 30, 20))
        for k, edge in enumerate(edges):
            low, high = ([own if own is not None else end for own, end in zip(edge, size)] for size in ((0, 0, 0), (40, 30, 20)))
            part.lines.append(f"e{k}[]=Curve In BoundingBox{{{','.join(str(x - 0.1) for x in low)},{','.join(str(x + 0.1) for x in high)}}};")
        part.lines.append(f"Fillet{{{block}}}{{{','.join(f'e{k}[]' for k in range(len(edges)))}}}{{8}}")
        kernel(name, about, part, volume=volume, hex="blocks")
    block_with("round_corner", "three rounded edges that meet in a part of a ball", [(None, 0, 20), (0, None, 20), (0, 0, None)], 24000 - lost * (40 + 30 + 20 - 24) - 512 * (1 - math.pi / 6))
    block_with("round_edges_two", "two rounded edges that meet at a sharp one", [(None, 0, 20), (0, None, 20)], 24000 - lost * (40 + 30) + squared)
    block_with("round_edges_four", "all four edges of the top rounded, with sharp ones between them", [(None, 0, 20), (0, None, 20), (None, 30, 20), (40, None, 20)], 24000 - 2 * lost * (40 + 30) + 4 * squared)
    part = Part()
    block = part.box((0, 0, 0), (40, 30, 20))
    # Each edge comes with one of the two sides beside it.
    part.lines.append(f"Chamfer{{{block}}}{{{','.join(map(str, range(1, 13)))}}}{{1,1,1,1,2,2,2,2,3,3,4,4}}{{3}}")
    block = part.cut(block, part.cylinder((20, 15, -1), (0, 0, 22), 6), part.cylinder((-1, 15, 10), (42, 0, 0), 3))
    # What both holes have in common, by a sum around the narrow one, which is exact for a smooth function of an angle
    both = sum(36 * math.cos(t) ** 2 * math.sqrt(36 - 9 * math.sin(t) ** 2) for t in (math.pi * k / 200 for k in range(200))) * math.pi / 200
    kernel("block_drilled_across", "a block whose edges are cut off, with two holes that cross", part, volume=chamfered_box((40, 30, 20), 3).volume - math.pi * (36 * 20 + 9 * 40) + both, hex="blocks")
    part = Part()
    angle = part.join(part.box((0, 0, 0), (60, 40, 8)), part.box((0, 0, 0), (8, 40, 50)))
    angle = part.cut(angle, part.cylinder((40, 12, -1), (0, 0, 20), 4), part.cylinder((40, 28, -1), (0, 0, 20), 4), part.cylinder((-1, 20, 35), (20, 0, 0), 8))
    part.lines.append(f"f[]=Curve In BoundingBox{{7.9,-0.1,7.9,8.1,40.1,8.1}};Fillet{{{angle}}}{{f[]}}{{6}}")
    kernel("bracket_fillet", "an angle with holes and a fillet", part, volume=40 * (480 + 336 + 36 - 9 * math.pi) - math.pi * (2 * 16 + 64) * 8)
    part = Part()
    part.join(part.solid("Torus({})={{0,0,0,40,8}};"), part.cylinder((-40, 0, 0), (80, 0, 0), 5))
    kernel("ring_and_rod", "a bar across a torus", part, close=1e-4)


def all_vessels():
    vessels()
    combined()
