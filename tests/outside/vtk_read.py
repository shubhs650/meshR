#!/usr/bin/env python3
"""Lets VTK read our VTK files, and asks its own classes for their node order.

usage: vtk_read.py DIRECTORY, which has files that `tools/rt outside` writes. VTK is only used here, and no part of the engine.
"""

import sys

import vtk

# The corners of our edges, which `crates/mesh_core/src/shape.rs` defines. The middle nodes follow the corners in this order.
SECOND_ORDER = {
    "QuadraticEdge": [(0, 1)],
    "QuadraticTriangle": [(0, 1), (1, 2), (2, 0)],
    "QuadraticQuad": [(0, 1), (1, 2), (2, 3), (3, 0)],
    "QuadraticTetra": [(0, 1), (1, 2), (2, 0), (0, 3), (1, 3), (2, 3)],
    "QuadraticWedge": [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3), (0, 3), (1, 4), (2, 5)],
    "QuadraticHexahedron": [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)],
}


def check_order():
    for name, edges in SECOND_ORDER.items():
        cell = getattr(vtk, "vtk" + name)()
        for node in range(cell.GetNumberOfPoints()):
            cell.GetPointIds().SetId(node, node)
        corners = cell.GetNumberOfPoints() - len(edges)
        if name == "QuadraticEdge":
            continue
        for number in range(cell.GetNumberOfEdges()):
            ids = cell.GetEdge(number).GetPointIds()
            a, b, middle = (ids.GetId(k) for k in range(3))
            assert set(edges[middle - corners]) == {a, b}, (name, middle)


def read(path):
    reader = vtk.vtkUnstructuredGridReader()
    failed = []
    reader.AddObserver("ErrorEvent", lambda *_: failed.append(path))
    reader.SetFileName(path)
    reader.ReadAllScalarsOn()
    reader.Update()
    assert not failed, f"VTK can't read {path}"
    return reader.GetOutput()


def volume_and_faults(grid):
    """The volume by VTK's shape functions, and how many cells VTK thinks are wrong"""
    volume = 0.0
    for number in range(grid.GetNumberOfCells()):
        cell = grid.GetCell(number)
        volume += integral(cell)
    validator = vtk.vtkCellValidator()
    validator.SetInputData(grid)
    validator.Update()
    state = validator.GetOutput().GetCellData().GetArray("ValidityState")
    states = {}
    for number in range(state.GetNumberOfTuples()):
        what = int(state.GetTuple1(number))
        states[what] = states.get(what, 0) + 1
    return volume, states


def integral(cell):
    """The volume of a cell, by the derivatives of VTK's own shape functions"""
    count = cell.GetNumberOfPoints()
    places = [cell.GetPoints().GetPoint(node) for node in range(count)]
    total = 0.0
    for at, weight in RULES[cell.GetCellType()]:
        slopes = [0.0] * (3 * count)
        cell.InterpolateDerivs(at, slopes)
        rows = [[sum(slopes[k * count + n] * places[n][x] for n in range(count)) for x in range(3)] for k in range(3)]
        (a, b, c), (d, e, f), (g, h, i) = rows
        total += weight * (a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g))
    return total


def rules():
    """Points and weights, by the product of Gauss rules in a cube that is folded onto each shape"""
    gauss = [(0.5 - 0.15**0.5, 5 / 18), (0.5, 8 / 18), (0.5 + 0.15**0.5, 5 / 18)]
    cube = [((x, y, z), a * b * c) for x, a in gauss for y, b in gauss for z, c in gauss]
    wedge = [((x * (1 - y), y, z), w * (1 - y)) for (x, y, z), w in cube]
    tet = [((x * (1 - y) * (1 - z), y * (1 - z), z), w * (1 - y) * (1 - z) ** 2) for (x, y, z), w in cube]
    return {10: tet, 24: tet, 13: wedge, 26: wedge, 12: cube, 25: cube, 14: cube}


RULES = rules()


def main():
    folder = sys.argv[1]
    check_order()
    third, half, one = 1 / 6, 1 / 2, 1.0
    shown = []
    for name, volume, cells in [
        ("each", 2 * (third + half + one), 6),
        ("pyramid", 1 / 3, 1),
        ("ball_1", None, None),
        ("ball_2", None, None),
        ("two_blocks", None, None),
    ]:
        grid = read(f"{folder}/{name}.vtk")
        facts = open(f"{folder}/{name}.mesh").read().split("\n")
        nodes = int(next(line for line in facts if line.startswith("nodes ")).split()[1])
        elements = sum(int(line.split()[2]) for line in facts if line.startswith("elements "))
        assert grid.GetNumberOfPoints() == nodes and grid.GetNumberOfCells() == elements, name
        if cells:
            assert cells == elements
        else:
            start = next(k for k, line in enumerate(facts) if line.startswith("measures "))
            rows = [line.split() for line in facts[start + 1 :] if line.startswith("body ")]
            volume = sum(float(row[2]) + float(row[3]) for row in rows)
        found, states = volume_and_faults(grid)
        assert abs(found / volume - 1) < 2e-3, (name, found, volume)
        assert states == {0: elements}, (name, states)
        bodies = {int(grid.GetCellData().GetArray("body").GetTuple1(k)) for k in range(elements)}
        shown.append(f"{name}: {elements} cells, bodies {sorted(bodies)}, volume {found:.6f}")
    # The groups of `command_line.py`: the same nodes as in the Abaqus file
    for name in ["plate_tet4", "plate_tet10"]:
        data, groups = read(f"{folder}/{name}.vtk").GetPointData(), 0
        for part in open(f"{folder}/{name}.inp").read().split("*NSET, NSET=")[1:]:
            group, _, rest = part.partition("\n")
            if not group.startswith("N_FACE_"):
                nodes = {int(item) for item in rest.split("*")[0].replace("\n", ",").split(",") if item}
                array = data.GetArray(group)
                assert nodes == {k + 1 for k in range(array.GetNumberOfTuples()) if array.GetTuple1(k)}, (name, group)
                groups += 1
        assert groups == 5 and data.GetArray("PART").GetRange() == (1.0, 1.0), name
    print("VTK", vtk.vtkVersion().GetVTKVersion(), "reads our files: " + "; ".join(shown))


main()
