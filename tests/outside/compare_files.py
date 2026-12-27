#!/usr/bin/env python3
"""Meshes the STEP files of the test sets with Gmsh and with meshR, and judges both meshes in the same way.

usage: compare_files.py [--order 1|2|both] [--only TEXT...] [--report FILE] [--again FILE] [--processes N] [--abc seen|held]. It needs what mesh_files.py needs, and
Gmsh is a separate program that has to be installed. Neither mesh is the truth, and this isn't a part of the gate. --again takes Gmsh's results from
the report of an earlier run for each file where meshR's number of elements is still about the same, so that only meshR runs. --abc takes the models of fetch_abc.py in place of the other files. There, a model whose bodies touch gets `share` when meshR asks for it. Gmsh meshes such bodies
one by one without a word, and its mesh counts as good although they don't hang together.

Both get the same wishes: a size of 1/20 of the model's diagonal, not below 1/400 of it, and 12 elements to a full turn. They still don't make the same number of elements
of them. So Gmsh runs again with its size factor changed until it is within 15% of meshR's number, four times at most, and its last run counts. If it makes no mesh, it may try with 1/2 and
1/4 of the sizes. Each has one thread, and the time is that of the processor for the whole program: reading, meshing, its own checks and writing the Abaqus file.

Gmsh runs with its own defaults, and then once more with what its manual offers for the case: `Mesh.Algorithm3D=10` (HXT) for first order and `Mesh.HighOrderOptimize=1`
for second order.

The judge shares nothing with either program. A mesh is wrong if an element has no volume or a negative one, if the determinant of a second-order one isn't positive at
one of 129 places, if a side belongs to three elements, or if the volume of all is more than 10% off, or 2% in second order. The volume that it should have comes from
mesh_files.py. If the program itself warned of that, the outcome is `warned`.
"""

import argparse
import concurrent.futures
import json
import os
import pathlib
import re
import statistics
import subprocess
import sys
import tempfile
import traceback

import numpy as np

HERE = pathlib.Path(__file__).resolve().parents[2]
sys.path[:0] = [str(HERE / "tests/outside"), str(HERE / "tests/corpus")]
import mesh_files  # noqa: E402
import solver_file  # noqa: E402

LONGEST = 300
SCRIPT = """Geometry.OCCTargetUnit="MM";
Merge "{file}";
Mesh.MeshSizeMax={most!r};
Mesh.MeshSizeMin={least!r};
Mesh.MeshSizeFromCurvature=12;
Mesh.MeshSizeFactor={factor!r};
{more}
"""
BETTER = {1: "Mesh.Algorithm3D=10;", 2: "Mesh.HighOrderOptimize=1;"}


# Runs a command from a small process, since a large one would pass its own memory on as that of its child. The limit is the processor's time, so that it doesn't matter
# what else the machine does. A program that only waits is stopped as well.
LAUNCHER = """
import resource, signal, subprocess, sys
resource.setrlimit(resource.RLIMIT_AS, (6 << 30, 6 << 30))
longest = int(sys.argv[1])
def limit():
    resource.setrlimit(resource.RLIMIT_CPU, (longest, longest + 5))
with open("log", "w") as log:
    try:
        code = subprocess.run(sys.argv[2:], stdout=log, stderr=subprocess.STDOUT, timeout=5 * longest, preexec_fn=limit).returncode
        if code in (-signal.SIGXCPU, -signal.SIGKILL):
            code = None
    except subprocess.TimeoutExpired:
        code = None
used = resource.getrusage(resource.RUSAGE_CHILDREN)
print(code, used.ru_utime + used.ru_stime, used.ru_maxrss / 1024)
"""


def measured(command, folder):
    """Its exit code, or None if it took too long, what it printed, the seconds of the processor, and the most memory in MB"""
    ran = subprocess.run([sys.executable, "-I", "-S", "-c", LAUNCHER, str(LONGEST), *map(str, command)], capture_output=True, text=True, cwd=folder, check=True)
    code, seconds, memory = ran.stdout.split()
    return None if code == "None" else int(code), (folder / "log").read_text(errors="replace"), float(seconds), float(memory)


def blocks(path):
    """Each keyword of an Abaqus file with its values, and the lines below it"""
    for block in re.split(r"\n\*(?!\*)", "\n" + path.read_text())[1:]:
        head, _, body = block.partition("\n")
        yield head.upper().replace(" ", ""), body


def shape_of(head):
    """How many nodes the tetrahedra below this keyword have, or 0"""
    shape = re.search(r"TYPE=(\w+)", head)
    return solver_file.SOLIDS[shape[1]][1] if head.startswith("ELEMENT") and shape and shape[1] in solver_file.TETS else 0


def number_of(path):
    """How many tetrahedra there are, which takes less time than to read them"""
    return sum(body.count(",") // shape_of(head) for head, body in blocks(path) if shape_of(head)) if path.exists() else 0


def tetrahedra(path):
    """The nodes and the tetrahedra of an Abaqus file, whoever wrote it"""
    points, cells = [], []
    for head, body in blocks(path):
        body = "\n".join(line for line in body.split("\n") if not line.startswith("**"))
        if head == "NODE" or head.startswith("NODE,"):
            points.append(solver_file.numbers(body).reshape(-1, 4))
        elif shape_of(head):
            cells.append(solver_file.numbers(body).astype(np.int64).reshape(-1, 1 + shape_of(head))[:, 1:])
    if not points or not cells:
        return np.zeros((0, 3)), np.zeros((0, 4), np.int64)
    points, cells = np.concatenate(points), np.concatenate(cells)
    place = np.full(int(points[:, 0].max()) + 1, -1)
    place[points[:, 0].astype(np.int64)] = np.arange(len(points))
    return points[:, 1:], place[cells]


def angles(points, cells):
    """The smallest angle between two sides of each element, in degrees, by its corners"""
    corners = [points[cells[:, k]] for k in range(4)]
    least = np.full(len(cells), 180.0)
    for a, b, c, d in [(0, 1, 2, 3), (0, 2, 1, 3), (0, 3, 1, 2), (1, 2, 0, 3), (1, 3, 0, 2), (2, 3, 0, 1)]:
        edge = corners[b] - corners[a]
        u, v = np.cross(edge, corners[c] - corners[a]), np.cross(edge, corners[d] - corners[a])
        least = np.minimum(least, np.degrees(np.arctan2(np.linalg.norm(np.cross(u, v), axis=1), (u * v).sum(axis=1))))
    return least


def determinants(points, cells):
    """The volume of each element, and its least determinant over the mean one"""
    sizes, least = solver_file.volumes(points, "tet", cells[:, :4])
    if cells.shape[1] == 10:
        # With each middle node in the middle, the determinant is the same everywhere.
        bent = np.zeros(len(cells), bool)
        for k, (a, b) in enumerate(solver_file.EDGES["tet"]):
            start, end = points[cells[:, a]], points[cells[:, b]]
            bent |= np.abs(points[cells[:, 4 + k]] - (start + end) / 2).max(1) > 1e-9 * np.abs(end - start).max(1)
        if bent.any():
            sizes[bent], least[bent] = solver_file.volumes(points, "tet", cells[bent])
    return sizes, least


def judged(path, order, true):
    """What there is to say of a mesh, and what is wrong with it"""
    points, cells = tetrahedra(path) if path.exists() else (np.zeros((0, 3)), np.zeros((0, 4)))
    if len(cells) == 0:
        return {"elements": 0, "wrong": []}
    sizes, least = determinants(points, cells)
    corners, places = np.unique(cells[:, :4], return_inverse=True)
    count, places = len(corners), places.reshape(-1, 4)
    assert count < 2_000_000, "too many corners for the numbers of the sides"
    sides = np.sort(np.concatenate([places[:, list(side)] for side in solver_file.SIDES["tet"]]), 1)
    _, counts = np.unique((sides[:, 0] * count + sides[:, 1]) * count + sides[:, 2], return_counts=True)
    folded, thrice, volume = int(((least <= 0) | (sizes <= 0)).sum()), int((counts > 2).sum()), float(sizes.sum())
    off, angle = None if true is None else volume / true - 1, angles(points, cells)
    wrong = [f"{folded} folded"] * (folded > 0) + [f"{thrice} sides of three elements"] * (thrice > 0)
    if off is not None and abs(off) > {1: 0.1, 2: 0.02}[order]:
        wrong.append(f"volume {off:+.1%}")
    return {"elements": len(cells), "folded": folded, "off": off, "parts": solver_file.pieces(len(points), cells)[0], "angle": float(angle.min()),
            "below 10": float((angle < 10).mean()), "below 20": float((angle < 20).mean()), "determinant": float(least.min()), "wrong": wrong}


def outcome(own, code, warned):
    if code is None:
        return "timeout"
    if code < 0 or code > 3:
        return "crash"
    if own["said"] or own["elements"] == 0:
        return "refused"
    return ("warned" if warned else "wrong") if own["wrong"] else "meshed"


def compare(file, orders, true, earlier):
    rows, factor, hopeless = [], 1.0, False
    for order in orders:
        found = {"file": str(file.relative_to(mesh_files.DATA)), "order": order}
        rows.append(found)
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            for step in ("", "share\n") if mesh_files.DATA / "abc" in file.parents else ("",):
                (folder / "a.job").write_text(mesh_files.JOB.format(file, ["tet4 quad4", "tet10 quad8"][order - 1], step))
                code, log, seconds, memory = measured([HERE / "build/meshr", "--threads", "1", "mesh", "a.job"], folder)
                why = re.search(r"^refused.*", log, re.M)
                if not (why and "touching-bodies" in why[0]):
                    break
            ours = found["meshR"] = judged(folder / "mesh.inp", order, true) | {"seconds": seconds, "memory": memory, "said": why[0] if why else ""}
            ours["outcome"] = outcome(ours, code, False)
            box = re.search(r"^within (\S+) (\S+) (\S+) and (\S+) (\S+) (\S+)$", log, re.M)
            if not box:
                continue
            old = earlier.get((found["file"], order))
            if old and "Gmsh" in old and abs(old["meshR"]["elements"] - ours["elements"]) <= 0.03 * ours["elements"]:
                found |= {name: old[name] for name in ("Gmsh", "Gmsh, better")}
                factor, hopeless = old["Gmsh"]["factor"], not old["Gmsh"]["elements"]
                continue
            box = np.array(box.groups(), float)
            diagonal = float(np.linalg.norm(box[3:] - box[:3]))

            def gmsh(more):
                (folder / "g.inp").unlink(missing_ok=True)
                (folder / "g.geo").write_text(SCRIPT.format(file=file, most=diagonal / 20, least=diagonal / 400, factor=factor, more=more))
                return measured(["gmsh", "-3", "-nt", "1", "-order", order, "-format", "inp", "g.geo", "-o", "g.inp"], folder)

            def keep(name, code, log, seconds, memory):
                # Its optimiser calls it an error when it doesn't reach its goal, and the mesh may still be right.
                # Lines follow it that only say how many errors there were.
                why = re.search(r"^Error\s*:(?! Failed to reach critical value| Optimization failed| ---| Mesh generation error summary| +\d+ | Check the full log).*", log, re.M)
                own = found[name] = judged(folder / "g.inp", order, true) | {"seconds": seconds, "memory": memory, "said": why[0] if why else "", "factor": factor}
                own["outcome"] = outcome(own, code, "jac. < 0" in log)

            tries = 0
            while True:
                ran, tries = gmsh(""), tries + 1
                count = 0 if ran[0] is None else number_of(folder / "g.inp")
                if count and ours["elements"] and tries < 4 and abs(count / ours["elements"] - 1) > 0.15:
                    factor *= (count / ours["elements"]) ** (1 / 3)
                elif not count and ran[0] is not None and factor > 0.25 and tries < 4 and not hopeless:
                    factor /= 2
                else:
                    break
            hopeless = not count
            keep("Gmsh", *ran)
            keep("Gmsh, better", *gmsh(BETTER[order]))
    return rows


def summary(rows):
    for order in sorted({row["order"] for row in rows}):
        own = [row for row in rows if row["order"] == order]
        print(f"\norder {order}, {len(own)} files")
        for name in ("meshR", "Gmsh", "Gmsh, better"):
            some = [row[name] for row in own if name in row]
            counts = {kind: sum(one["outcome"] == kind for one in some) for kind in ("meshed", "refused", "warned", "wrong", "crash", "timeout")}
            both = [row[name] for row in own if all(n in row and row[n]["elements"] and row[n]["outcome"] in ("meshed", "warned", "wrong") for n in ("meshR", "Gmsh", "Gmsh, better"))
                    and abs(row["Gmsh"]["elements"] / row["meshR"]["elements"] - 1) <= 0.15]
            print(f"{name}: " + ", ".join(f"{count} {kind}" for kind, count in counts.items() if count))
            if both:
                angle, offs = [one["angle"] for one in both], [abs(one["off"]) for one in both if one["off"] is not None]
                print(f"  {len(both)} files with as many elements: {sum(one['elements'] for one in both)} elements in {sum(one['seconds'] for one in both):.0f} s, "
                      f"smallest angle usually {statistics.median(angle):.1f} and at worst {min(angle):.2f}, below 10 degrees {100 * np.mean([one['below 10'] for one in both]):.3f}%, "
                      f"below 20 {100 * np.mean([one['below 20'] for one in both]):.2f}%, volume usually {100 * statistics.median(offs):.4f}% off, "
                      f"memory at most {max(one['memory'] for one in both):.0f} MB")
        ratios = sorted((row["meshR"]["seconds"] / row["Gmsh"]["seconds"], row["file"]) for row in own if "Gmsh" in row and row["meshR"]["elements"] and row["Gmsh"]["elements"]
                        and abs(row["Gmsh"]["elements"] / row["meshR"]["elements"] - 1) <= 0.15)
        if ratios:
            slow = [one for one in ratios if one[0] > 2]
            print(f"meshR's time over Gmsh's: usually {statistics.median(one[0] for one in ratios):.2f}, from {ratios[0][0]:.2f} to {ratios[-1][0]:.2f}. More than twice for {len(slow)} of {len(ratios)}")
            for ratio, name in slow[::-1][:20]:
                print(f"  {ratio:.1f} {name}")


def main():
    options = argparse.ArgumentParser()
    options.add_argument("--order", default="both")
    options.add_argument("--only", nargs="*", default=[""])
    options.add_argument("--report")
    options.add_argument("--again")
    options.add_argument("--processes", type=int, default=3)
    options.add_argument("--abc", choices=["seen", "held"])
    options = options.parse_args()
    subprocess.run([HERE / "tools/rt", "build", "meshr"], check=True, cwd=HERE)
    abc = mesh_files.DATA / "abc"
    files = [abc / "models" / f"{one}.step" for one in (abc / f"lists/{options.abc}.txt").read_text().split()] if options.abc else mesh_files.files(True, False)
    todo = [file for file in files if any(text in str(file) for text in options.only)]
    todo.sort(key=lambda file: -file.stat().st_size)
    orders = [1, 2] if options.order == "both" else [int(options.order)]
    earlier = {(row["file"], row["order"]): row for row in json.loads(pathlib.Path(options.again).read_text())} if options.again else {}
    rows, broken = [], 0
    with concurrent.futures.ThreadPoolExecutor(options.processes) as pool:
        if options.abc:
            import abc_files  # It needs this script itself.
            true = {file: (volume, 0) for file, volume in abc_files.volumes(todo, pool).items()}
        else:
            true = mesh_files.volumes(todo, pool)
        jobs = {pool.submit(compare, file, orders, true[file][0], earlier): file for file in todo}
        for job in concurrent.futures.as_completed(jobs):
            if job.exception():
                broken += 1
                print(f"{jobs[job]}: this script failed", *traceback.format_exception(job.exception()), flush=True)
                continue
            for row in job.result():
                rows.append(row)
                print(f"order {row['order']} {row['file']}: " + "; ".join(
                    f"{name} {row[name]['outcome']} {row[name]['elements']} in {row[name]['seconds']:.1f} s {' '.join(row[name]['wrong'])} {row[name]['said'][:120]}".strip()
                    for name in ("meshR", "Gmsh", "Gmsh, better") if name in row), flush=True)
            if options.report:
                pathlib.Path(options.report).write_text(json.dumps(sorted(rows, key=lambda row: (row["order"], row["file"])), indent=1) + "\n")
    summary(rows)
    sys.exit(1 if broken else 0)


if __name__ == "__main__":
    main()
