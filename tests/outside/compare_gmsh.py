#!/usr/bin/env python3
"""Meshes the same shapes with Gmsh and with meshR, on one thread and at the same size, and compares time and angles.

usage: compare_gmsh.py [NAME...]. Run it with the Python that `tools/setup.sh --outside` makes. Gmsh is a separate program that has to be
installed, and neither mesh is the truth. This isn't a part of the gate.
"""

import math
import re
import subprocess
import sys
import tempfile
import time

import numpy

CUT = "BooleanDifference({})={{Volume{{{}}};Delete;}}{{Volume{{{}}};Delete;}};"
JOIN = "BooleanUnion({})={{Volume{{{}}};Delete;}}{{Volume{{{}}};Delete;}};"


def cylinder(number, start, axis, radius):
    return f"Cylinder({number})={{{','.join(map(repr, (*start, *axis, radius)))}}};"


def nozzle():
    x, y = math.cos(0.3), math.sin(0.3)
    outside = cylinder(1, (0, 0, 0), (0, 0, 4), 1.1) + cylinder(2, (0, 0, 2), (2 * x, 2 * y, 0), 0.5) + JOIN.format(3, 1, 2)
    inside = cylinder(4, (0, 0, -1), (0, 0, 6), 1.0) + cylinder(5, (0, 0, 2), (3 * x, 3 * y, 0), 0.4) + JOIN.format(6, 4, 5)
    return outside + inside + CUT.format(7, 3, 6)


def flange():
    angles = [0.1 + k * math.pi / 4 for k in range(8)]
    bolts = [cylinder(10 + k, (1.5 * math.cos(a), 1.5 * math.sin(a), -1), (0, 0, 3), 0.15) for k, a in enumerate(angles)]
    return cylinder(1, (0, 0, 0), (0, 0, 0.4), 2.0) + cylinder(2, (0, 0, -1), (0, 0, 3), 0.8) + "".join(bolts) + CUT.format(30, 1, "2,10:17")


# The shapes of crates/samples/src/shapes.rs and programs/mesh_shape.rs, and the size of an element
SHAPES = {
    "hollow ball": (0.1, "Sphere(1)={0,0,0,1};Sphere(2)={0,0,0,0.9};" + CUT.format(3, 1, 2)),
    "nozzle": (0.1, nozzle()),
    "flange": (0.1, flange()),
    "thin tube": (0.01, cylinder(1, (0, 0, 0), (0, 0, 3), 1.01) + cylinder(2, (0, 0, 0), (0, 0, 3), 1.0) + CUT.format(3, 1, 2)),
}
OPTIONS = """
Mesh.MeshSizeMax={0};Mesh.MeshSizeMin={0};Mesh.MeshSizeFromPoints=0;Mesh.MeshSizeExtendFromBoundary=0;General.NumThreads=1;
Mesh.MshFileVersion=2.2;Mesh.SaveAll=1;
"""


def angles(nodes, tets):
    """The smallest dihedral angle of each element, in degrees"""
    corners = [nodes[tets[:, k]] for k in range(4)]
    least = numpy.full(len(tets), 180.0)
    for a, b, c, d in [(0, 1, 2, 3), (0, 2, 1, 3), (0, 3, 1, 2), (1, 2, 0, 3), (1, 3, 0, 2), (2, 3, 0, 1)]:
        edge = corners[b] - corners[a]
        u, v = numpy.cross(edge, corners[c] - corners[a]), numpy.cross(edge, corners[d] - corners[a])
        turn = numpy.arctan2(numpy.linalg.norm(numpy.cross(u, v), axis=1), (u * v).sum(axis=1))
        least = numpy.minimum(least, numpy.degrees(turn))
    return least


def by_gmsh(name, folder):
    size, shape = SHAPES[name]
    with open(f"{folder}/g.geo", "w") as file:
        file.write('SetFactory("OpenCASCADE");' + shape + OPTIONS.format(size))
    start = time.time()
    run = subprocess.run(["gmsh", "-3", "-nt", "1", f"{folder}/g.geo", "-o", f"{folder}/g.msh"], capture_output=True, text=True, timeout=1200)
    took = time.time() - start
    assert run.returncode == 0, run.stdout[-500:]
    # Reading the model, cutting and writing isn't meshing.
    meshing = sum(float(text) for text in re.findall(r"Done meshing \dD \(Wall ([\d.]+)s", run.stdout + run.stderr))
    lines = open(f"{folder}/g.msh").read().split("\n")
    start = lines.index("$Nodes")
    count = int(lines[start + 1])
    rows = numpy.array([line.split() for line in lines[start + 2 : start + 2 + count]], dtype=float)
    nodes = numpy.zeros((int(rows[:, 0].max()) + 1, 3))
    nodes[rows[:, 0].astype(int)] = rows[:, 1:]
    start = lines.index("$Elements")
    elements = (line.split() for line in lines[start + 2 : start + 2 + int(lines[start + 1])])
    tets = numpy.array([items[-4:] for items in elements if items[1] == "4"], dtype=int)
    return meshing or took, nodes, tets


def by_us(name, folder):
    size, _ = SHAPES[name]
    run = subprocess.run(["build/mesh_shape", name, str(size), "30", "1", f"{folder}/m"], capture_output=True, text=True, timeout=1200)
    assert run.returncode == 0, run.stdout
    took = float(re.search(r"in ([\d.]+) s, then", run.stdout).group(1))
    lines = open(f"{folder}/m.vtk").read().split("\n")
    count = int(lines[4].split()[1])
    nodes = numpy.array([line.split() for line in lines[5 : 5 + count]], dtype=float)
    cells = int(lines[5 + count].split()[1])
    return took, nodes, numpy.array([line.split()[1:] for line in lines[6 + count : 6 + count + cells]], dtype=int)


def main():
    subprocess.run(["tools/rt", "build", "mesh_shape"], check=True)
    print("shape, size | program | seconds | tetrahedra | per second | smallest angle | below 10 and 20 degrees")
    for name in sys.argv[1:] or SHAPES:
        for program, run in [("Gmsh", by_gmsh), ("meshR", by_us)]:
            with tempfile.TemporaryDirectory() as folder:
                took, nodes, tets = run(name, folder)
            least = angles(nodes, tets)
            below = [100.0 * (least < limit).mean() for limit in (10, 20)]
            print(f"{name}, {SHAPES[name][0]} | {program} | {took:.2f} | {len(tets)} | {len(tets) / took:.0f} | {least.min():.1f} "
                  f"| {below[0]:.3f}% {below[1]:.2f}%", flush=True)


main()
