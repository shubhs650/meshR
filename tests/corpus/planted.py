#!/usr/bin/env python3
"""Tests the judge of run.py: it takes right meshes, breaks each in some way, and fails if the judge doesn't notice. It needs build/meshr.

usage: planted.py
"""

import json
import pathlib
import re
import sys
import tempfile

import numpy as np

import run
import solver_file

HERE = pathlib.Path(__file__).resolve().parent


def element(number, change):
    """Changes the nodes of one element of the first block, or takes it out"""
    def broken(mesh):
        shape, name, numbers, nodes = mesh.elements[0]
        row = change(nodes[number].copy())
        if row is None:
            numbers, nodes = np.delete(numbers, number), np.delete(nodes, number, axis=0)
        else:
            nodes[number] = row
        mesh.elements[0] = shape, name, numbers, nodes
    return broken


def swap(a, b):
    def change(row):
        row[[a, b]] = row[[b, a]]
        return row
    return change


missing = element(3, lambda row: None)


def twice(mesh):
    shape, name, numbers, nodes = mesh.elements[0]
    mesh.elements[0] = shape, name, np.append(numbers, 99999), np.concatenate([nodes, nodes[-1:]])


def torn(mesh):
    """The first element gets nodes of its own at the same places."""
    nodes = mesh.elements[0][3]
    count = len(mesh.points)
    mesh.points = np.concatenate([mesh.points, mesh.points[nodes[0]]])
    nodes[0] = np.arange(count, len(mesh.points))


def stretched(axis, factor):
    def broken(mesh):
        mesh.points[:, axis] *= factor
    return broken


def node_elsewhere(mesh):
    """A middle node of the first element, which is moved by a tenth of the model"""
    mesh.points[mesh.elements[0][3][0, 4]] += 0.1 * np.ptp(mesh.points, axis=0)


def lonely_node(mesh):
    mesh.points = np.concatenate([mesh.points, [[1.0, 1.0, 1.0]]])


def side_missing(mesh):
    mesh.surfaces["S_FACE_0"].pop()


def flattened(mesh):
    """The last corner of the first element nearly falls into the plane of the others. That moves its neighbours too."""
    nodes = mesh.elements[0][3][0]
    a, b, c, d = mesh.points[nodes[:4]]
    normal = np.cross(b - a, c - a)
    mesh.points[nodes[3]] = d - (1 - 1e-8) * np.dot(d - a, normal) / np.dot(normal, normal) * normal


def body_missing(mesh):
    mesh.elements.pop()


def thicker(mesh):
    place = next(n for n, own in enumerate(mesh.sections) if own[3])
    kind, form, name, rows = mesh.sections[place]
    mesh.sections[place] = kind, form, name, [["3.0"]]


def another_section(mesh):
    mesh.sections = [(kind, "RECT" if form == "BOX" else form, name, rows) for kind, form, name, rows in mesh.sections]


def straight(mesh):
    """All middle nodes go to the middle of their edges."""
    nodes = mesh.elements[0][3]
    for place, (a, b) in enumerate(solver_file.EDGES["tet"], 4):
        mesh.points[nodes[:, place]] = (mesh.points[nodes[:, a]] + mesh.points[nodes[:, b]]) / 2


def untied(mesh):
    mesh.ties.pop()


def unlinked(mesh):
    mesh.links.pop()


def held_far_away(mesh):
    """The first link holds the furthest node as well."""
    node, name = mesh.links[0]
    far = np.argmax(np.linalg.norm(mesh.points - mesh.points[node], axis=1))
    own = mesh.surfaces[name][0][0]
    mesh.node_sets[own] = np.append(mesh.node_sets[own], far)


def parted(mesh):
    """The first body gets nodes of its own."""
    shape, name, numbers, nodes = mesh.elements[0]
    count = len(mesh.points)
    mesh.points = np.concatenate([mesh.points, mesh.points])
    mesh.elements[0] = shape, name, numbers, nodes + count


def pyramids_missing(mesh):
    mesh.elements = [block for block in mesh.elements if block[0] != "C3D5"]


SOLID = [("an element is left out", missing), ("two corners of an element are swapped", element(0, swap(1, 2))), ("an element is there twice", twice), ("an element has nodes of its own", torn),
         ("all is a hundredth too long", stretched(0, 1.01)), ("the mesh is mirrored", stretched(1, -1.0)), ("a surface lacks a side", side_missing), ("a node belongs to no element", lonely_node)]
# The case and job, and each way to break its mesh
PLANTED = [
    ("cube", "size 1/4; elements tet4", [*SOLID, ("an element is flat", flattened)]),
    ("cube", "size 1/4; elements tet10", [*SOLID, ("two middle nodes are swapped", element(0, swap(5, 8))), ("a middle node lies elsewhere", node_elsewhere)]),
    ("cavity", "size 1/10; elements tet4", [("an element is left out", missing)]),
    ("two_boxes", "size 1/10; elements tet4", [("a body is missing", body_missing)]),
    ("ball", "size 1/10; elements tet10", [("the ball is an egg", stretched(2, 1.02)), ("elements of second order are straight", straight)]),
    ("bracket", "size 10; elements tet10", [("the elements at the holes are straight", straight)]),
    ("tee", "size 1/15; idealise shells; elements quad4", [
        ("an element is left out", missing), ("an element is folded", element(3, swap(1, 2))), ("a wall has another thickness", thicker), ("an element has nodes of its own", torn)]),
    ("stack", "share; size 1/10; elements tet4", [*SOLID, ("the bodies share no nodes", parted)]),
    ("stack", "share; size 1/10; elements tet4; elements hex8 bodies named top", [("there are no pyramids", pyramids_missing), ("the last body is missing", body_missing)]),
    ("stack", "tie bodies named base to bodies named top; size 1/10; elements tet10", [("the tie is missing", untied), ("an element is left out", missing)]),
    ("plate_and_pad", "unite; size 1/10; elements auto", [*SOLID, ("two pieces of the body share no nodes", parted), ("a piece is missing", body_missing)]),
    ("drilled", "size 1/12; elements auto first-order", [("two pieces of the body share no nodes", parted), ("a piece is missing", body_missing)]),
    ("two_posts", "size 1/12; idealise beams bodies named thin; link; elements tet10 line3", [
        ("a link is missing", unlinked), ("a link holds something far away", held_far_away), ("an element is left out", missing), ("a body is missing", body_missing)]),
    ("can_on_ring", "size 1/12; idealise shells bodies named thin; link; elements tet10 quad8", [("a wall has another thickness", thicker), ("there are no links", lambda mesh: mesh.links.clear())]),
    ("square", "size 1/12; plane-stress 2 faces all; elements quad8", [("an element is left out", missing), ("an element is there twice", twice), ("an element has nodes of its own", torn)]),
    ("ladder", "size 1/20; idealise beams; elements line3", [
        ("an element is left out", element(0, lambda row: None)), ("an element has nodes of its own", torn), ("a member has another section", another_section), ("the middle node comes last", element(0, swap(1, 2)))]),
]


def main():
    solver_file.test()
    cases = {case["name"]: case for case in json.loads((HERE / "cases.json").read_text())}
    missed = count = 0
    for name, wanted, ways in PLANTED:
        case = cases[name]
        if "elements auto" in wanted:
            case = run.left_to_the_planner(case)
        one = next(one for one in case["runs"] if "; ".join(one["job"]) == wanted)
        truth = {**case["truth"], **one.get("truth", {})}
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            code, log, _ = run.mesh(folder, HERE / case["file"], one["job"])
            text = (folder / "mesh.inp").read_text()
            outcome, faults, _ = run.judge(folder, truth, one["job"], one["expect"], code, log)
            assert outcome == "meshed", (name, wanted, faults)
            for about, broken in ways:
                mesh = solver_file.Input(text)
                broken(mesh)
                # The log states the count of elements, and the judge has to see each fault without that.
                states = sum(len(nodes) for *_, nodes in mesh.elements)
                own = run.Judge(truth, one["job"], re.sub(r"(?m)^elements \d+", f"elements {states}", log), mesh)
                own.all()
                faults = own.faults
                count += 1
                missed += not faults
                print(f"{'noticed' if faults else 'MISSED '} {name} [{wanted}] {about}: {'; '.join(faults)[:150]}")
    # What the program itself says, without a mesh
    good = "volume of the geometry 1\nmeshed\n"
    for about, code, log, expect, wanted in (
            ("a crash", 132, "panicked", {"meshed": True}, "crash"), ("a run without end", None, "", {"meshed": True}, "timeout"),
            ("the checker says no", 3, "refused: flat-element: element 3", {"refused": ["flat-element"]}, "checker"),
            ("a refusal of a good shape", 1, "refused: skin-crosses: node 3", {"meshed": True}, "refusal"),
            ("another reason", 1, "refused: skin-crosses: node 3", {"refused": ["open-shell"]}, "refusal"), ("a mesh of a broken shape", 0, good, {"refused": ["open-shell"]}, "accepted"),
            ("no word that it meshed", 0, "volume of the geometry 1\n", {"meshed": True}, "wrong")):
        outcome, faults, _ = run.judge(HERE, {}, ["size 1", "elements tet4"], expect, code, log)
        count += 1
        missed += not faults or outcome != wanted
        print(f"{'noticed' if faults and outcome == wanted else 'MISSED '} {about}: {outcome}")
    print(f"{count} planted faults, {missed} missed")
    sys.exit(1 if missed else 0)


if __name__ == "__main__":
    main()
