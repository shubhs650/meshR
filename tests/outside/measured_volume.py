#!/usr/bin/env python3
"""The volume of a STEP file by Gmsh's own meshes, where its formula and we don't agree.

usage: measured_volume.py FILE SIZE SIZE. A flat triangle leaves a curved surface by the square of its size, so what two sizes give leads to what a size
of 0 would give. Both sizes are in millimetres, the larger one first.
"""

import math
import pathlib
import subprocess
import sys
import tempfile

GEO = """SetFactory("OpenCASCADE");
Geometry.OCCTargetUnit = "MM";
Merge "{}";
Mesh.MeshSizeMax = {};
Mesh.MeshSizeMin = {};
Mesh.MeshSizeFromCurvature = 0;
"""


def enclosed(file, size):
    """The volume within Gmsh's triangles, and their number"""
    with tempfile.TemporaryDirectory() as folder:
        geo, msh = pathlib.Path(folder) / "a.geo", pathlib.Path(folder) / "a.msh"
        geo.write_text(GEO.format(file.resolve(), size, size / 20))
        subprocess.run(["gmsh", geo, "-2", "-format", "msh22", "-o", msh, "-v", "1"], check=True, capture_output=True, timeout=600)
        lines = msh.read_text().splitlines()
    start = lines.index("$Nodes") + 2
    nodes = {}
    for line in lines[start:start + int(lines[start - 1])]:
        number, *place = line.split()
        nodes[int(number)] = [float(x) for x in place]
    start = lines.index("$Elements") + 2
    elements = [[int(word) for word in line.split()] for line in lines[start:start + int(lines[start - 1])]]
    triangles = [element[-3:] for element in elements if element[1] == 2]
    # Seen from a point of the surface, since far away rounding counts
    origin = nodes[triangles[0][0]]
    parts = []
    for triangle in triangles:
        a, b, c = [[x - o for x, o in zip(nodes[node], origin)] for node in triangle]
        parts.append(a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
    return abs(math.fsum(parts)) / 6, len(triangles)


def main():
    file, (large, small) = pathlib.Path(sys.argv[1]), map(float, sys.argv[2:4])
    found = []
    for size in (large, small):
        volume, count = enclosed(file, size)
        print(f"size {size}: {count} triangles, volume {volume:.9g}")
        found.append(volume)
    print(f"extrapolated: {found[1] + (found[1] - found[0]) / ((large / small) ** 2 - 1):.9g}")


if __name__ == "__main__":
    main()
