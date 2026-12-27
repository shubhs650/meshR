#!/usr/bin/env python3
"""Runs the command line on a small STEP file from inspection to a mesh, and lets CalculiX load and hold the part by its named groups.

usage: command_line.py DIRECTORY, which has the plate.stp that `write_sample` makes. `tools/rt outside` does that. The plate measures 40 by 30 by
10 mm and has holes of radius 3 and 5. What comes out is compared with numbers that follow from this.
"""

import math
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parents[2]
JOB = """meshr-job 1
geometry plate.stp
group FIX faces named "side 3"
group PULL faces on plane 40 0 0  1 0 0
group Bore faces on cylinder 28 15 0  0 0 1  5
group RIM edges in group bore
group CORNER vertices at 40 30 10
group PART bodies all
remove-holes 7
size 4
size 1.5 faces in group BORE
elements {}
"""
LARGE = math.pi * 25
VOLUME = (1200 - LARGE) * 10


def meshr(code, *words):
    """What a command prints, if it ends with this code"""
    done = subprocess.run([HERE / "build/meshr", *map(str, words)], capture_output=True, text=True)
    assert done.returncode == code, f"{words}: exit {done.returncode} and not {code}\n{done.stdout[-1000:]}{done.stderr[-1000:]}"
    return done.stdout


def number_after(text, start):
    line = next(line for line in text.splitlines() if line.startswith(start))
    return float(line[len(start):].split()[0].rstrip(","))


def is_close(found, should, part=1e-9):
    assert abs(found - should) <= part * abs(should), f"{found} and not {should}"


def commands(folder):
    step = folder / "plate.stp"
    text = meshr(0, "inspect", step, "faces", "vertices")
    is_close(number_after(text, "volume "), VOLUME - math.pi * 90)
    faces = [line for line in text.splitlines() if line.startswith("face ")]
    assert len(faces) == 8 and text.count("\nvertex ") == 8, text
    (hole,) = [line for line in faces if '"hole 1"' in line]
    assert "cylinder of radius 5.000000 around 28.000000 15.000000" in hole, hole
    # The place that it states for a face selects that face.
    place = hole.split(" at ")[-1]
    first = folder / "first.job"
    first.write_text(f"meshr-job 1\ngeometry plate.stp\ngroup HERE faces at {place}\n")
    assert f"group HERE: {hole.split(' \"')[0]}\n" in meshr(0, "prepare", first)

    for shape in ["tet4", "tet10"]:
        job = folder / f"plate_{shape}.job"
        job.write_text(JOB.format(shape) + "".join(f"output plate_{shape}.{kind}\n" for kind in ["inp", "vtk", "mesh"]))
        text = meshr(0, "prepare", job, "bodies")
        is_close(number_after(text, "volume "), VOLUME)
        assert "line 9: fill holes" in text and text.count("\ngroup ") == 6, text
        assert "left as it is" not in text, text
        planned = number_after(meshr(0, "plan", job), "about ")
        text = meshr(0, "mesh", job)
        assert text.endswith("meshed\n") and 0.4 < number_after(text, "elements ") / planned < 2.5, text
        outputs = [folder / f"plate_{shape}.{kind}" for kind in ["inp", "vtk", "mesh"]]
        before = [output.read_bytes() for output in outputs]
        assert text == meshr(0, "mesh", job) and before == [output.read_bytes() for output in outputs], "a second run gives other bytes"
        mesh, input = outputs[2], outputs[0]
        assert meshr(0, "check", mesh, input).endswith("valid\n")
        damaged = folder / "damaged.inp"
        damaged.write_text(input.read_text().replace("*NSET, NSET=RIM\n", "*NSET, NSET=RIM\n1,\n", 1))
        meshr(1, "check", mesh, damaged)

    refused = folder / "refused.job"
    for line, code, reason in [("size 3\nlimit 10", 1, "too-many-elements"), ("", 1, "bad-request"), ("size 3\nelements hex20 tet10", 1, "not-supported"), ("size 3\nelements hex8 tet10", 1, "bad-job"), ("size 3\nelements pyramid5", 1, "not-supported"),
                               ("size 3\nsize 4", 1, "bad-job"), ("size 3\nremove-feature faces 0", 1, "not-removable")]:
        refused.write_text(f"meshr-job 1\ngeometry plate.stp\n{line}\noutput refused.inp\n")
        assert f"refused: {reason}: " in meshr(code, "mesh", refused), line
        assert not (folder / "refused.inp").exists(), "a refused job wrote a file"
    # Hexahedra were refused here until they were built.
    filled = folder / "filled.job"
    for shape in ["hex8", "hex20"]:
        filled.write_text(f"meshr-job 1\ngeometry plate.stp\nsize 3\nelements {shape}\noutput filled.inp\noutput filled.mesh\n")
        assert meshr(0, "mesh", filled).endswith("meshed\n")
        assert meshr(0, "check", folder / "filled.mesh", folder / "filled.inp").endswith("valid\n")
    refused.write_text("meshr-job 1\ngeometry nowhere.stp\n")
    for words in [["mesh", refused], ["mesh"], [], ["inspect", step, "holes"], ["remesh", refused], ["check", folder / "nowhere.mesh"]]:
        meshr(2, *words)
    # A mesh that was kept gives the same file as the job did, on any number of threads, and nothing if it is damaged.
    kept, later = folder / "filled.mesh", folder / "later.inp"
    assert meshr(0, "convert", kept, later) == f"wrote {later}\n" and later.read_bytes() == (folder / "filled.inp").read_bytes()
    meshr(0, "--threads", "3", "mesh", filled)
    assert later.read_bytes() == (folder / "filled.inp").read_bytes()
    meshr(0, "convert", kept, folder / "later.vtk")
    later.unlink()
    kept.write_text(kept.read_text().replace("\nend\n", "\n"))
    assert "isn't valid" in meshr(1, "convert", kept, later) and not later.exists()
    assert "not-supported" in meshr(1, "convert", kept, folder / "later.cas")
    meshr(2, "convert", kept)
    # A run that has to end says why and what it was at, and writes nothing.
    later.unlink(missing_ok=True)
    large = folder / "large.job"
    large.write_text("meshr-job 1\ngeometry plate.stp\nsize 0.3\nelements tet10\noutput later.inp\n")
    for option, most, reason in [("--time", 0.5, "out-of-time"), ("--memory", 60, "too-much-memory")]:
        text = meshr(1, option, most, "mesh", large)
        assert f"refused: {reason}: " in text and not later.exists(), text
    for option in ["--time", "--memory"]:
        meshr(2, option, "much", "mesh", large)
        assert meshr(0, option, 1000, "mesh", filled).endswith("meshed\n")
    meshr(2, "--threads", "0", "mesh", filled)


def pulled(folder, shape):
    """Everything by the groups' names: a support, a load on a face, one in the hole, and the nodes of its rim"""
    (folder / f"pull_{shape}.inp").write_text(f"""*MATERIAL, NAME=MATERIAL
*ELASTIC
200000., 0.3
*INCLUDE, INPUT=plate_{shape}.inp
*BOUNDARY
FIX, 1, 3
*STEP
*STATIC
*DSLOAD
PULL, P, -10.
*NODE PRINT, NSET=FIX, TOTALS=ONLY
RF
*NODE PRINT, NSET=RIM
U
*NODE PRINT, NSET=CORNER
U
*END STEP
*STEP
*STATIC
*DSLOAD, OP=NEW
BORE, P, 10.
*NODE PRINT, NSET=FIX, TOTALS=ONLY
RF
*END STEP
""")
    run = subprocess.run(["ccx", f"pull_{shape}"], cwd=folder, capture_output=True, text=True, timeout=300)
    assert run.returncode == 0 and "*ERROR" not in run.stdout, run.stdout[-1500:]
    tables = []
    for line in (folder / f"pull_{shape}.dat").read_text().splitlines():
        try:
            row = [float(word) for word in line.split()]
        except ValueError:
            tables.append((line, []))
            continue
        if row:
            tables[-1][1].append(row)
    forces = [rows[0] for title, rows in tables if "total force" in title and rows]
    (rim,), (corner,) = ([rows for title, rows in tables if "displacements" in title and f"set {name} " in title and rows][:1] for name in ["RIM", "CORNER"])
    # What pulls is the pressure times the area of the end face, and the pressure in a hole is in balance.
    is_close(forces[0][0], -3000.0, 1e-5)
    assert math.hypot(*forces[0][1:]) < 1e-3 and math.hypot(*forces[1]) < 1e-2, forces
    # Without the hole it would be stress over stiffness times length. With it, and held sideways, it is about that.
    (row,) = corner
    stretched = 10 / 200000 * 40
    assert 0.9 * stretched < row[1] < 1.3 * stretched, f"the corner moves by {row[1]}, and a bar by {stretched}"
    # Both circles, with middle nodes for elements of second order
    nodes = {int(line.split(",")[0]): [float(x) for x in line.split(",")[1:]] for line in
             (folder / f"plate_{shape}.inp").read_text().split("*NODE\n")[1].split("*")[0].splitlines()}
    around = {node for node, (x, y, z) in nodes.items() if abs(math.hypot(x - 28, y - 15) - 5) < 1e-6 and min(abs(z), abs(z - 10)) < 1e-6}
    assert {int(row[0]) for row in rim} == around and len(around) > 30, "RIM has other nodes than the two circles"
    return f"{shape}: held by FIX, CalculiX finds {-forces[0][0]:.4f} N for 10 MPa on PULL, and RIM has the {len(around)} nodes of both circles"


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    commands(folder)
    print("the command line does what it says, twice the same")
    for shape in ["tet4", "tet10"]:
        print(pulled(folder, shape))


if __name__ == "__main__":
    main()
