#!/usr/bin/env python3
"""Meshes the synthetic corpus and judges what came of each job. It runs on one machine, with nothing but meshR and numpy.

usage: run.py [--only TEXT...] [--as VARIANT...] [--seed N] [--hex] [--report FILE] [--keep FOLDER] [--processes N]

Each case in cases.json is a STEP file, what is known of its shape, and jobs with what should come of them: a mesh, or a refusal for one of
some reasons. A mesh is judged by the solver file that comes out, which `solver_file.py` reads: volume, area, bodies, closed boundary, holes,
walls and members, against what is known, and none of it against what meshR says of itself.

VARIANT is how the file is given to meshR, and all of them unless --as names some, but only the first for cases that take minutes:
  drawn      as it is
  turned     rotated about a skew axis and moved, which --seed changes
  shuffled   its entities numbered and ordered in another way
Whether a shape can be meshed has nothing to do with these, so what should come of a job stays the same.

A failure that is known is in open.json, below the bug that it comes from. It still counts as a failure in the table, but only others make this
program fail, and so does an entry that isn't a failure any more: it has to go. --hex asks for hexahedra in each solid too, in place of its own jobs.
"""

import argparse
import collections
import concurrent.futures
import json
import math
import os
import pathlib
import random
import re
import resource
import shutil
import signal
import subprocess
import sys
import tempfile
import time

# One thread for each process. More of them only wait for each other where several cases run at once.
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")

import numpy as np  # noqa: E402

import solver_file as sf  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
MESHR = pathlib.Path(os.environ.get("MESHR", HERE.parents[1] / "build" / "meshr"))
VARIANTS = ("drawn", "turned", "shuffled")
SECONDS, MEMORY = 300, 4 << 30
# How far off an estimate of the number of elements may be, up or down
FORECAST = 4
# An element that is lower than this part of its edges has a volume, and that is all that can be said for it.
FLAT = 1e-6
NUMBER = r"[-+]?\d+(?:\.\d*)?(?:[eE][-+]?\d+)?"
PLACE = re.compile(rf"\b(CARTESIAN_POINT|DIRECTION)(\s*\(\s*'[^']*'\s*,\s*\(\s*)({NUMBER})\s*,\s*({NUMBER})\s*,\s*({NUMBER})(\s*\))")


# ---------------------------------------------------------------------------------------------------------------------- Variants of a file

def turned(text, seed):
    """The same shapes, rotated and moved. All frames turn with them, so parts that an assembly places are right too."""
    if re.search(r"AXIS2_PLACEMENT3D\s*\([^;]*\$", text) or "TRANSFORMATION_OPERATOR" in text:
        return None  # An axis that isn't written wouldn't turn.
    rng = random.Random(f"turned {seed}")
    axis = np.array([rng.gauss(0, 1) for _ in range(3)])
    x, y, z = axis / np.linalg.norm(axis)
    angle = rng.uniform(0.3, 2.8)
    cross = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    matrix = np.eye(3) + math.sin(angle) * cross + (1 - math.cos(angle)) * cross @ cross
    places = [np.array([float(match[n]) for n in (3, 4, 5)]) for match in PLACE.finditer(text) if match[1] == "CARTESIAN_POINT"]
    if not places:
        return None
    shift = float(np.abs(places).max()) * np.array([rng.uniform(-3, 3) for _ in range(3)])

    def put(match):
        own = matrix @ [float(match[n]) for n in (3, 4, 5)] + (shift if match[1] == "CARTESIAN_POINT" else 0)
        return f"{match[1]}{match[2]}" + ",".join(part if "." in (part := repr(float(value))) else part.replace("e", ".e") for value in own) + match[6]
    return PLACE.sub(put, text)


def shuffled(text, seed):
    """The same file with its entities in another order, and with other numbers"""
    head, found, rest = text.partition("DATA;")
    body, end, tail = rest.rpartition("ENDSEC;")
    # Up to each semicolon that isn't in a string
    entities = [part.strip() for part in re.findall(r"(?:'(?:[^']|'')*'|[^;'])+", body) if part.strip()]
    if not found or not end or not all(re.match(r"#\d+\s*=", one) for one in entities):
        return None
    rng = random.Random(f"shuffled {seed}")
    numbers = [int(re.match(r"#(\d+)", one)[1]) for one in entities]
    fresh = [n * 3 + 7 for n in range(len(numbers))]
    rng.shuffle(fresh)
    named = dict(zip(numbers, fresh))
    rng.shuffle(entities)
    # A # in a name isn't a reference, so names stay out of it.
    parts = [re.split(r"('(?:[^']|'')*')", one) for one in entities]
    lines = ["".join(part if n % 2 else re.sub(r"#(\d+)", lambda match: f"#{named[int(match[1])]}", part) for n, part in enumerate(one)) for one in parts]
    return head + found + "\n" + ";\n".join(lines) + ";\n" + end + tail


def variants(case, wanted, seed):
    """The names of those that a case has, with the text of each file, or None for the file as it is"""
    text = (HERE / case["file"]).read_text()
    for name in wanted or (VARIANTS[:1] if case["heavy"] else VARIANTS):
        if name == "drawn":
            yield name, None
        elif case["family"] in ("broken", "dialects") and "volume" not in case["truth"]:
            continue
        else:
            other = {"turned": turned, "shuffled": shuffled}[name](text, seed)
            if other is not None:
                yield name, other


# ------------------------------------------------------------------------------------------------------------------------------ Judgement

class Judge:
    """What is wrong with a mesh, by what is known of its shape"""

    def __init__(self, truth, job, log, mesh):
        self.truth, self.log, self.mesh, self.faults, self.seen = truth, log, mesh, [], {}
        words = [line.split() for line in job]
        # Where `smallest` stops the sizes, a side may turn by up to 60 degrees.
        turn = 60.0 if any(line[0] == "smallest" for line in words) else next((float(line[1]) for line in words if line[0] == "turn"), 30.0)
        self.shapes = [line[1:] for line in words if line[0] == "elements"]
        self.elements = self.shapes[0]
        self.is_shell = any(line[0] in ("shell", "idealise") for line in words)
        self.is_cut = truth.get("bodies") == 1 and any(line[0] == "cut" for line in words)
        self.is_shared, self.is_linked = (any(line[0] in names for line in words) for names in (("share", "auto"), ("link",)))
        self.is_shared |= any(line[:2] == ["overlap", how] for line in words for how in ("cut", "unite"))
        self.is_auto = self.elements[0] == "auto"
        self.is_mostly = {"hex8", "tet4"} <= set(self.elements)
        second = self.elements == ["auto"] or any(self.elements[0] == shape for shape in ("tet10", "hex20", "wedge15", "tri6", "quad8", "line3"))
        # Chords that turn by t lose t^2 / 6 of what is inside an arc, and parabolas t^4 / 480. A ball loses that in two ways, and some sides turn by
        # more than was asked for, since three of them make a triangle.
        rad = math.radians(turn)
        self.bent = rad ** 4 / 60 if second else rad ** 2 / 3
        if (self.is_auto or self.is_mostly) and any(sf.SOLIDS.get(shape, "")[:1] == ("hex",) for shape, *_ in mesh.elements):
            # A quadrilateral whose sides turn by t each way is t^2 / 12 below a ball in both, which is t^2 / 2 of the volume.
            self.bent *= 1.5

    def compare(self, name, found, known, allowed):
        """Allowed is a part of what is known"""
        off = (found - known) / known if known else found
        self.seen[name] = off
        if not abs(off) <= allowed:
            self.faults.append(f"{name} is {found:.9g} in place of {known:.9g}, {off:+.2%} and {allowed:.2g} is allowed")

    def same(self, name, found, known):
        if found != known:
            self.faults.append(f"{name} is {found} in place of {known}")

    def allowed(self, curved):
        """The part of a volume or area that may be missing. Nodes lie on a grid of 2^40 steps along the model, so a flat shape changes by up to
        what its skin sweeps in one step, which is much for one that is thin or a needle."""
        if curved:
            return self.bent
        size = float(np.linalg.norm(np.ptp(self.mesh.points, axis=0)))
        return 1e-9 + self.truth.get("area", 0.0) * size * 2.0 ** -39 / self.truth["volume"] if self.truth.get("volume") else 1e-9

    def solids(self):
        mesh, truth = self.mesh, self.truth
        cells = [(sf.SOLIDS[shape][0], nodes, name) for shape, name, _, nodes in mesh.elements if shape in sf.SOLIDS]
        volume = 0.0
        for kind, nodes, _ in cells:
            size, least = sf.volumes(mesh.points, kind, nodes)
            volume += float(size.sum())
            if not (size > 0).all() or not (least > 0).all():
                self.faults.append(f"{int((~((size > 0) & (least > 0))).sum())} elements are turned inside out, at least in part")
        flat = sum(int((sf.flatness(mesh.points, nodes) < FLAT).sum()) for kind, nodes, _ in cells if kind == "tet")
        if flat:
            self.faults.append(f"{flat} elements are so flat that no solver could use them")
        self.compare("the volume", volume, truth["volume"], max(self.allowed(truth["curved"]), truth.get("close", 0)))
        # Each body on its own, as bodies may share nodes where they touch
        pieces = {name: set(names) for name, names in mesh.sets.items() if name.startswith("E_BODY_")}
        bodies = list(pieces.values())
        by_planner = self.elements[0] == "auto" and re.search(r"(?m)^line \d+: `cut corners( partly)? body \d+`", self.log)
        if by_planner:
            # So do the pieces into which the planner cut a body. They have its name and a number behind it.
            names = {f"E_BODY_{number}": re.sub(r"(/\d+)+$", "", name) for number, name in re.findall(r"(?m)^body (\d+) (.+?): ", self.log)}
            whole = {}
            for name, own in pieces.items():
                whole.setdefault(names.get(name, name), set()).update(own)
            bodies = list(whole.values())
        if self.is_cut:
            # The pieces of the only body share nodes, and together they are that body.
            bodies = [set().union(*bodies)]
        connected = closed_pieces = euler = 0
        area, sides_of_faces, outside = 0.0, 0, []
        if by_planner:
            # The sides where two pieces meet are inside of the body, and those of the cut's faces
            outside = [side for names in pieces.values() for side in sf.surface([(kind, sf.corners_of(kind, nodes)) for kind, nodes, name in cells if name in names])[0]]
        for names in bodies:
            own = [(kind, sf.corners_of(kind, nodes)) for kind, nodes, name in cells if name in names]
            full = [(kind, nodes) for kind, nodes, name in cells if name in names]
            if not full:
                if not self.is_linked:
                    self.faults.append("a body has no elements")
                continue
            connected += sf.pieces(len(mesh.points), *(nodes for _, nodes in own))[0]
            sides, faults = sf.surface(own)
            if faults:
                self.faults.append(f"{faults} sides belong to three elements or more")
            is_closed, number, one = sf.closed_surface(len(mesh.points), sides)
            if not is_closed:
                self.faults.append("the boundary isn't closed")
            closed_pieces, euler = closed_pieces + number, euler + one
            area += sum(float(sf.areas(mesh.points, nodes).sum()) for nodes in sf.outer(full))
            sides_of_faces += sum(map(len, sides))
            outside += [] if by_planner else sides
        if "bodies" in truth:
            if not self.is_linked:
                self.same("the number of bodies", len(bodies), truth["bodies"])
            self.same("the number of parts that hang together", connected, truth["bodies"])
        for name, found in (("pieces", closed_pieces), ("euler", euler)):
            if name in truth:
                self.same({"pieces": "the number of closed surfaces", "euler": "vertices less edges plus sides"}[name], found, truth[name])
        if "area" in truth:
            self.compare("the area", area, truth["area"], max(self.allowed(truth["curved"]), truth.get("close", 0)))
        named = sum(len(rows) for name, rows in mesh.surfaces.items() if re.fullmatch(r"S_FACE_\d+", name))
        if self.is_shared or by_planner:
            # A side between two bodies, or two pieces of one, is outside of both and named once.
            self.same("the number of sides in the surfaces of the faces", named, len({tuple(sorted(row)) for sides in outside for row in sides.tolist()}))
        elif not self.is_cut:
            self.same("the number of sides in the surfaces of the faces", named, sides_of_faces + sum(len(nodes) for shape, _, _, nodes in mesh.elements if shape in sf.FLAT))
        elif named < sides_of_faces:
            # Those of the cuts come on top.
            self.faults.append(f"the surfaces of the faces have {named} sides, and there are {sides_of_faces} outside")
        if truth.get("common") is not None:
            # What the program says that bodies have twice. Its lines through the mesh are a twentieth of a side apart or less.
            found = sum(float(one) for one in re.findall(rf" have about ({NUMBER}) mm\^3 in common around ", self.log))
            self.compare("the volume in common", found, truth["common"], self.bent * 2 + 0.02)
        for name, known in truth.get("groups", {}).items():
            rows = mesh.surfaces.get(name)
            if rows is None:
                self.faults.append(f"there is no surface {name}")
            else:
                self.compare(f"the area of {name}", mesh.area(rows), known, self.allowed(truth["curved"]))

    def flat(self, truth):
        """Shells and 2D elements. `truth` has the area, or for walls their thicknesses and the area in their middle."""
        mesh, points = self.mesh, self.mesh.points
        sheets = [(name, nodes, nodes[:, :3 if nodes.shape[1] in (3, 6) else 4]) for shape, name, _, nodes in mesh.elements if shape in sf.FLAT]
        thickness = {name: float(rows[0][0]) for kind, _, name, rows in mesh.sections if kind in ("SHELL", "SOLID") and rows}
        areas = {name: 0.0 for name, _, _ in sheets}
        for name, nodes, corners in sheets:
            areas[name] += float(sf.areas(points, nodes).sum())
            p = points[corners]
            count = corners.shape[1]
            turns = np.stack([np.cross(p[:, (k + 1) % count] - p[:, k], p[:, (k + 2) % count] - p[:, (k + 1) % count]) for k in range(count)], 1)
            if not (np.einsum("ekx,ex->ek", turns, turns.sum(1)) > 0).all():
                self.faults.append("an element is folded or has a corner of 180 degrees or more")
        if "only" in self.elements and any(corners.shape[1] == 3 for _, _, corners in sheets):
            self.faults.append("there are triangles, and the job allows none")
        known = truth.get("middle", truth.get("area"))
        total = sum(areas.values())
        if known is not None:
            self.compare("the area", total, known, max(self.allowed(truth["curved"]), truth.get("close", 0)))
        if "walls" in truth:
            found = sorted({round(value, 6) for value in thickness.values()})
            if len(found) != len(truth["walls"]) or any(abs(a - b) > 1e-4 * b for a, b in zip(found, truth["walls"])):
                self.faults.append(f"the walls are {found} thick in place of {truth['walls']}")
            self.compare("the volume of the walls", sum(areas[name] * thickness[name] for name in areas), truth.get("filled", self.truth["volume"]), 0.15 + self.allowed(truth["curved"]))
        if "parts" in truth:
            self.same("the number of parts that hang together", sf.pieces(len(points), *(nodes for _, nodes, _ in sheets))[0], truth["parts"])
        steps = np.concatenate([np.stack([corners[:, k], corners[:, (k + 1) % corners.shape[1]]], 1) for _, _, corners in sheets for k in range(corners.shape[1])])
        _, index, where, counts = np.unique(np.sort(steps, 1), axis=0, return_index=True, return_inverse=True, return_counts=True)
        if "free" in truth:
            free = set(index[counts == 1].tolist())
            length, start = 0.0, 0
            # In the order in which `steps` has them
            for _, nodes, corners in sheets:
                count = corners.shape[1]
                for k in range(count):
                    own = [n for n in range(len(nodes)) if start + n in free]
                    ends = [k, (k + 1) % count] + ([count + k] if nodes.shape[1] > count else [])
                    length += float(sf.lengths(points, nodes[own][:, ends]).sum())
                    start += len(nodes)
            self.compare("the length of free edges", length, truth["free"], self.allowed(truth["curved"]))
        if not self.is_shell and (counts > 2).any():
            self.faults.append("three elements of a plane meet at one side")

    def beams(self, truth):
        mesh, lengths, nodes_of = self.mesh, collections.Counter(), []
        # What is below a solid section is a truss, which has an area alone.
        section = {name: form if kind == "BEAM" else "TRUSS" for kind, form, name, _ in mesh.sections}
        for shape, name, _, nodes in mesh.elements:
            if shape in sf.LINES:
                # With a middle node, the nodes stand in the order in which they lie along the beam.
                ways = np.diff(mesh.points[nodes], axis=1)
                lengths[section[name]] += float(np.linalg.norm(ways, axis=2).sum())
                nodes_of.append(nodes)
                if not (np.linalg.norm(ways, axis=2) > 0).all():
                    self.faults.append("a beam has no length")
        self.same("the sections", sorted(lengths), sorted(truth["lengths"]))
        for form, known in truth["lengths"].items():
            self.compare(f"the length of {form}", lengths[form], known, 1e-6 if not truth.get("curved") else self.bent)
        self.same("the number of parts that hang together", sf.pieces(len(mesh.points), *nodes_of)[0], truth["parts"])

    def chosen(self):
        """Shells or beams in place of a solid, whose volume they have up to what `idealise` allows. The checker sees that all hangs together."""
        own = re.search(rf"^volume of the geometry ({NUMBER})", self.log, re.M)
        self.compare("the volume with all thicknesses and sections", float(own[1]), self.truth["volume"], 0.1 + self.allowed(self.truth["curved"]))
        if any(shape in sf.FLAT for shape, *_ in self.mesh.elements):
            # Where walls meet, three elements or more have a side in common.
            self.is_shell = True
            self.flat({"curved": self.truth["curved"]})
        if "joined" in self.truth:
            self.together({"joined": self.truth["joined"]})

    def together(self, truth):
        """How many parts there are if ties and links count, and how many of those there are"""
        mesh = self.mesh
        nodes = [nodes for *_, nodes in mesh.elements]
        ties = [np.concatenate([sf.owners(mesh, name) for name in tie]) for tie in mesh.ties]
        links = [np.append(node, sf.held(mesh, name)) for node, name in mesh.links]
        self.same("the number of bodies that are joined", sf.pieces(len(mesh.points), *nodes, *(row[None, :] for row in ties + links))[0], truth["joined"])
        if "ties" in truth:
            self.same("the number of ties", len(ties), truth["ties"])
        if "links" in truth:
            self.same("the number of links", len(links), truth["links"])
        size = float(np.linalg.norm(np.ptp(mesh.points, axis=0)))
        for row in links:
            far = float(np.linalg.norm(mesh.points[row[1:]] - mesh.points[row[0]], axis=1).max())
            if far > size / 8:
                self.faults.append(f"a node is held by one that is {far:.3g} away")

    def all(self):
        kinds = {shape for shape, *_ in self.mesh.elements}
        self.is_auto = self.is_auto and not kinds <= sf.SOLIDS.keys()
        family = {"aut": sf.SOLIDS, "tet": sf.TETS, "hex": sf.SOLIDS, "tri": sf.FLAT, "qua": sf.FLAT, "lin": sf.LINES}[self.elements[0][:3]]
        if self.is_linked or self.is_auto:
            family = {**sf.SOLIDS, **sf.FLAT, **sf.LINES}
        elif "joined" in self.truth and self.elements[0] != "auto":
            family = sf.SOLIDS
            forms = {sf.SOLIDS[shape][0] for shape in kinds & family.keys()}
            if not self.is_mostly:
                self.same("the kinds of elements", sorted({"swept" if form in ("hex", "wedge") else "tet" for form in forms - {"pyramid"}}), sorted({"tet" if line[0] in ("tet4", "tet10") else "swept" for line in self.shapes}))
        if not kinds or not kinds <= family.keys():
            self.faults.append(f"it is made of {', '.join(sorted(kinds)) or 'nothing'}")
            return
        # The number that `plan` promises before any mesh is made, where there are enough elements to speak of a number
        count, share = int(re.search(r"^elements (\d+)", self.log, re.M)[1]), float(re.search(rf"^({NUMBER}) of the elements that were expected", self.log, re.M)[1])
        self.same("the number of elements that the log states", count, sum(len(nodes) for *_, nodes in self.mesh.elements))
        if count > 1000 and not 1 / FORECAST <= share <= FORECAST:
            self.faults.append(f"there are {share} times as many elements as were expected")
        used = np.unique(np.concatenate([nodes.ravel() for *_, nodes in self.mesh.elements]))
        self.same("the number of nodes that an element uses", len(used), len(self.mesh.points))
        if "materials" in self.truth:
            self.same("the materials", sorted(self.mesh.materials), self.truth["materials"])
        if self.is_auto:
            self.chosen()
            return
        if "joined" in self.truth:
            self.together(self.truth)
        if self.is_linked:
            if self.truth["bodies"]:
                self.solids()
            own = re.search(rf"^volume of the geometry ({NUMBER})", self.log, re.M)
            self.compare("the volume of the geometry", float(own[1]), self.truth["whole"], 1e-6)
            if "shells" in self.truth:
                self.flat({"curved": False, **self.truth["shells"]})
            if "beams" in self.truth:
                self.beams(self.truth["beams"])
        elif family in (sf.TETS, sf.SOLIDS) or self.is_shared or "ties" in self.truth:
            self.solids()
            own = re.search(rf"^volume of the geometry ({NUMBER})", self.log, re.M)
            self.compare("the volume of the geometry", float(own[1]), self.truth["volume"], max(1e-6, self.truth.get("close", 0)))
            if "faces" in self.truth and not self.is_cut:
                self.same("the number of faces", int(re.findall(r"^model: \d+ bodies, (\d+) faces", self.log, re.M)[-1]), self.truth["faces"])
        elif family is sf.LINES:
            self.beams(self.truth["beams"])
        else:
            self.flat(self.truth.get("shells", self.truth))


# ------------------------------------------------------------------------------------------------------------------------------------ Runs

def mesh(folder, geometry, job):
    """Lets meshR do a job in a folder. Gives its exit code, None if it took too long, and what it wrote."""
    (folder / "case.job").write_text("\n".join(["meshr-job 1", f'geometry "{geometry}"', *job, "output mesh.inp"]) + "\n")

    def limit():
        resource.setrlimit(resource.RLIMIT_AS, (MEMORY, MEMORY))
    start = time.time()
    running = subprocess.Popen([MESHR, "mesh", "case.job"], cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True, preexec_fn=limit)
    try:
        log = running.communicate(timeout=SECONDS)[0]
        code = running.returncode
    except subprocess.TimeoutExpired:
        os.killpg(running.pid, signal.SIGKILL)
        log, code = running.communicate()[0], None
    return code, log, time.time() - start


def judge(folder, truth, job, expect, code, log):
    """What came of a job, in a word, and what is wrong with it if anything is"""
    if code is None:
        return "timeout", [f"it took more than {SECONDS} s"], {}
    lines = [line for line in log.splitlines() if line.strip()]
    if code == 1 and (found := next((line for line in reversed(lines) if line.startswith("refused: ")), None)):
        reason = found.split(": ")[1].split()[0]
        if reason in expect.get("refused", ()):
            return "refused", [], {}
        return "refusal", [found if "refused" not in expect else f"another reason than {', '.join(expect['refused'])}: {found}"], {}
    if code != 0:
        # 3 is the checker's own verdict that the mesh is wrong, and all others are a crash.
        return "checker" if code == 3 else "crash", [f"exit {code}: " + " | ".join(lines[-3:])[:400]], {}
    if "meshed" not in lines:
        return "wrong", ["it ends well and doesn't say that it meshed"], {}
    if not expect.get("meshed"):
        return "accepted", [f"it has to be refused for {', '.join(expect['refused'])}"], {}
    try:
        own = Judge(truth, job, log, sf.Input((folder / "mesh.inp").read_text()))
        own.all()
    except Exception as error:  # noqa: BLE001
        return "wrong", [f"its solver file can't be judged: {type(error).__name__} {error}"], {}
    return "wrong" if own.faults else "meshed", own.faults, own.seen


def numbers(log):
    """Quality and the count of elements, which are reported and not judged"""
    found = {}
    for key, pattern in (("estimate", rf"^({NUMBER}) of the elements that were expected"), ("elements", r"^elements (\d+)"), ("dihedral", rf"^smallest dihedral angle ({NUMBER})"),
                         ("corner", rf"^smallest corner angle ({NUMBER})"), ("jacobian", rf"^smallest scaled Jacobian ({NUMBER})"),
                         ("determinant", rf"^least determinant over the mean one, at least ({NUMBER})")):
        if match := re.search(pattern, log, re.M):
            found[key] = float(match[1])
    return found


def run(case, wanted, seed, keep):
    """All jobs of a case, in the variants that are wanted"""
    rows = []
    for variant, text in variants(case, wanted, seed):
        with tempfile.TemporaryDirectory() as name:
            folder = pathlib.Path(name)
            geometry = HERE / case["file"]
            if text is not None:
                geometry = folder / f"{case['name']}.step"
                geometry.write_text(text)
            for number, one in enumerate(case["runs"]):
                if variant == "turned" and any(re.search(r" (on|at|in box|along) |^(plane-|axisymmetric)", line) for line in one["job"]):
                    continue  # The job names a place, a direction or the plane z = 0, and that doesn't turn with the file.
                (folder / "mesh.inp").unlink(missing_ok=True)
                code, log, seconds = mesh(folder, geometry, one["job"])
                outcome, faults, seen = judge(folder, {**case["truth"], **one.get("truth", {})}, one["job"], one["expect"], code, log)
                rows.append({"case": case["name"], "family": case["family"], "variant": variant, "job": "; ".join(one["job"]), "outcome": outcome, "faults": faults, "seconds": round(seconds, 2),
                             "off": seen, **numbers(log)})
                if keep and faults:
                    place = pathlib.Path(keep) / f"{case['name']}-{variant}-{number}"
                    place.mkdir(parents=True, exist_ok=True)
                    shutil.copy(geometry, place / f"{case['name']}.step")
                    (place / "case.job").write_text((folder / "case.job").read_text().replace(str(geometry), f"{case['name']}.step"))
                    (place / "log.txt").write_text(log)
    return rows


# Why a solid may get no hexahedra where the case doesn't say that it can
NO_HEXES = ["not-sweepable", "no-cuts-found", "not-supported"]


def as_hexes(case):
    """Asks for hexahedra in place of the case's own jobs, with cuts where a solid isn't a stack of layers. The case says whether it is made of blocks."""
    if case["hex"] is None or "volume" not in case["truth"]:
        return None
    sizes = dict.fromkeys(next(line for line in one["job"] if line.startswith("size ")) for one in case["runs"] if "meshed" in one["expect"])
    expect = {"meshed": True, "refused": NO_HEXES} if case["hex"] in ("part", "no") else {"meshed": True}
    return {**case, "runs": [{"job": [size, "cut corners", f"elements {shape}"], "expect": expect} for size in list(sizes)[:1] for shape in ("hex8", "hex20", "hex20 wedge15")]}


def as_rows(case):
    """Asks for hexahedra in rows, and other elements between them, in place of tetrahedra."""
    plain = next((one for one in case["runs"] if one["expect"].get("meshed") and any(line.startswith("elements tet") for line in one["job"])), None)
    if plain is None or "volume" not in {**case["truth"], **plain.get("truth", {})}:
        return None
    # What stands for thin bodies stays, in first order
    others = " ".join(first for second, first in (("quad8", "quad4"), ("line3", "line2")) if any(second in line or first in line for line in plain["job"] if line.startswith("elements")))
    return {**case, "runs": [{**plain, "job": [f"elements hex8 tet4 {others}".strip() if line.startswith("elements") else line for line in plain["job"]]}]}


def left_to_the_planner(case):
    """Leaves every choice to the planner, for solids of which the case says that they can be filled with tetrahedra. Then there has to be a mesh."""
    plain = next((one for one in case["runs"] if one["expect"].get("meshed") and any(line.startswith("elements tet") for line in one["job"])), None)
    if plain is None or "volume" not in {**case["truth"], **plain.get("truth", {})}:
        return None
    lines = [line for line in plain["job"] if not line.startswith("elements")]
    joins = {line.split()[0] for line in lines} & {"share", "unite", "tie", "idealise", "link"}
    truth = {**case["truth"], **plain.get("truth", {}), **({"volume": case["truth"]["whole"]} if "whole" in case["truth"] else {})}
    runs = [(lines, truth)] if "idealise" not in joins else []
    # What joins the bodies there, and then what the planner has to find by itself
    own = truth if not joins else {**case["truth"], "joined": 1}
    if "unite" in joins:
        # The case tells of one solid, and the planner may leave several with common faces.
        own = {key: value for key, value in own.items() if key not in ("bodies", "pieces", "euler", "area")}
    runs.append(([line for line in lines if line.split()[0] not in joins] + ["auto"], own))
    return {**case, "truth": {}, "runs": [{**plain, "truth": known, "job": [*job, f"elements auto{order}"]} for job, known in runs for order in ("", " first-order")]}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", nargs="+", default=[], help="cases or families with one of these texts in their names")
    parser.add_argument("--as", nargs="+", choices=VARIANTS, dest="variants")
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--hex", action="store_true")
    parser.add_argument("--mostly", action="store_true", help="hexahedra in rows, and other elements between them")
    parser.add_argument("--auto", action="store_true", help="leave every choice to the planner")
    parser.add_argument("--report", type=pathlib.Path, help="a file for all results, as JSON")
    parser.add_argument("--keep", help="a folder for the files, job and log of each failure")
    parser.add_argument("--processes", type=int, default=os.cpu_count())
    given = parser.parse_args()
    if not MESHR.exists():
        sys.exit("there is no build/meshr: tools/rt build meshr")
    cases = [case for case in json.loads((HERE / "cases.json").read_text()) if not given.only or any(text in f"{case['family']}/{case['name']}" for text in given.only)]
    if given.hex:
        cases = [case for case in map(as_hexes, cases) if case]
    if given.mostly:
        cases = [case for case in map(as_rows, cases) if case]
    if given.auto:
        cases = [case for case in map(left_to_the_planner, cases) if case]
    # Each bug has its jobs, and each of them the variants that fail.
    bugs = {} if given.hex or given.mostly or given.auto else {one["bug"]: one for one in json.loads((HERE / "open.json").read_text())}
    known = {(case, job, variant): bug for bug, one in bugs.items() for case, job, *failing in one["jobs"] for variant in failing}
    jobs = {(case, job): bug for (case, job, _), bug in known.items()}
    start, rows = time.time(), []
    with concurrent.futures.ProcessPoolExecutor(given.processes) as pool:
        for done, future in enumerate(concurrent.futures.as_completed([pool.submit(run, case, given.variants, given.seed, given.keep) for case in cases]), 1):
            rows += future.result()
            if done % 20 == 0:
                print(f"{done} of {len(cases)} cases, {time.time() - start:.0f} s", file=sys.stderr, flush=True)
    # In the order of the list, whatever the order in which they ended
    place = {case["name"]: n for n, case in enumerate(cases)}
    rows.sort(key=lambda row: place[row["case"]])
    fresh = 0
    done = set()
    for row in rows:
        key = row["case"], row["job"], row["variant"]
        done.add(key)
        # With another seed a shape lies elsewhere, so a bug may show up or not.
        entry = known.get(key) if given.seed == 1 else jobs.get(key[:2])
        if row["faults"]:
            row["known"] = entry
            if not row["known"]:
                fresh += 1
                print(f"FAILED {row['family']}/{row['case']} {row['variant']} [{row['job']}] {row['outcome']}: {'; '.join(row['faults'])[:500]}")
        elif entry and given.seed == 1:
            fresh += 1
            print(f"FIXED {row['family']}/{row['case']} {row['variant']} [{row['job']}]: take it out of open.json, where it stands for {entry}")
    if not given.only and not given.variants:
        for key in known.keys() - done:
            fresh += 1
            print(f"UNKNOWN {key} is in open.json, and there is no such job")
    print(f"\n{'family':12}{'cases':>7}{'jobs':>7}{'right':>7}{'known':>7}{'failed':>7}{'share right':>13}")
    families = dict.fromkeys(row["family"] for row in rows)
    for family in [*families, None]:
        own = [row for row in rows if family in (None, row["family"])]
        wrong, listed = sum(bool(row["faults"]) for row in own), sum(bool(row.get("known")) for row in own)
        print(f"{family or 'all':12}{len({row['case'] for row in own}):7}{len(own):7}{len(own) - wrong:7}{listed:7}{wrong - listed:7}{(len(own) - wrong) / max(1, len(own)):13.1%}")
    for bug, count in collections.Counter(row["known"] for row in rows if row.get("known")).most_common():
        print(f"{count} jobs: {bug}{': ' + bugs[bug]['about'] if bug in bugs else ''}")
    outcomes = collections.Counter(row["outcome"] for row in rows)
    print("outcomes: " + ", ".join(f"{count} {name}" for name, count in outcomes.most_common()))
    for key, low in (("dihedral", True), ("corner", True), ("jacobian", True), ("determinant", True), ("estimate", True), ("estimate", False), ("seconds", False)):
        own = sorted((row[key], row["case"], row["job"]) for row in rows if key in row and row["outcome"] in ("meshed", "timeout"))
        if own:
            value, case, job = own[0 if low else -1]
            print(f"{'least' if low else 'largest'} {key}: {value:g} in {case} [{job}], and {own[len(own) // 2][0]:g} in the middle one")
    print(f"{time.time() - start:.0f} s")
    if given.report:
        given.report.write_text(json.dumps(rows, indent=0))
    sys.exit(1 if fresh else 0)


if __name__ == "__main__":
    main()
