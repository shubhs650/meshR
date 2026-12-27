#!/usr/bin/env python3
"""Meshes every STEP file of the test sets, and says what came of each. This is the gate of phase 2, on files that aren't in the repository.

usage: mesh_files.py [--order 1|2|both] [--only TEXT] [--held-out] [--hex] [--report FILE]. `tools/fetch-benchmarks.sh` and `vessel_parts.py` get
the files. Each one gets a job that asks for an Abaqus file in millimetres, with a size of 1/20 of the model's diagonal, not below 1/400 of it,
and sides that turn by up to 30 degrees.

A file passes if the checker accepted its mesh, and the volume that the importer found is the true one, or if it was refused for the reason
in REFUSED. The true volume is step-conformance's own for its made parts, to a part in 10^9, and that of `vessel_parts.py` for vessels, to a
part in 10^6 where a formula gives it. For all others it is what Gmsh's CAD kernel finds, to a part in 10^4: many files have gaps, and each
kernel bridges them in its own way. Gmsh is asked once, and volumes.txt keeps what it said. It says nothing about a file that it can't read.
For the files in MEASURED, Gmsh's own finer and finer meshes contradict that number, and theirs counts.

With --hex the vessel parts are cut and filled with hexahedra, with a size of 1/30, and HEX_REFUSED has those that can't be. This is the gate of phase 4.

Everything else fails: another refusal, a refusal by the checker, a crash, a run of more than two minutes, and also a mesh where a refusal is
right.
"""

import argparse
import collections
import concurrent.futures
import json
import math
import os
import pathlib
import re
import statistics
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parents[2]
DATA = pathlib.Path(os.environ.get("MESHR_DATA", "/opt/meshr-data"))
# The files that have to be refused: the reason, and why it is right
REFUSED = {
    "bowl_01.step": ("no-section", "it holds a surface and no solid, and the job gives no thickness; thin_files.py does"),
    "nist_ftc_08_asme1_ap242-e1-tg.stp": ("no-bodies", "it holds triangles and no surfaces"),
    "freeform_panel.step": ("creased-surface", "its surface folds back over itself"),
    "i16o_s9.step": ("short-edge", "two of its edges are 4e-7 mm long; REPAIRED has it without them"),
}
# Refused files that have to mesh with a step of preparation
REPAIRED = {"i16o_s9.step": "remove-short-edges 0.001"}
# Volumes to a part in 10^4 where Gmsh's formula is off: two of its surface meshes, extrapolated by `measured_volume.py FILE SIZE SIZE`
MEASURED = {
    "i23o_s31.step": 13854.66,  # 0.6 0.3
    "i05o_m5.step": 2266.72,  # 0.4 0.2
    "n04o_transition_prism.step": 11.33789,  # 0.06 0.03
    "i26o_gc_turbo_vol1.step": 1191189.35,  # 1 0.5
}
# The vessel parts that can't be cut into sweeps
HEX_REFUSED = {
    "v09_nozzle_tangential.step": ("no-cuts-found", "the wall between nozzle and shell ends as sharp as a knife"),
    "v20_saddle.step": ("no-cuts-found", "webs, ribs and wear plate meet at angles for which the search finds no cuts"),
}
SETS = {"step-conformance": "step-conformance", "nist": "NIST", "mambo": "MAMBO", "hexme": "HexMe", "vessels": "pressure-vessel parts"}


def files(held_out, is_hex):
    found = [] if is_hex else [DATA / line for line in (DATA / "list.txt").read_text().splitlines()]
    for line in (DATA / "vessels" / "list.txt").read_text().splitlines():
        name, _, _, kind = line.split()
        if held_out or kind != "held-out":
            found.append(DATA / "vessels" / f"{name}.step")
    return found


def integral(loop, power):
    """The integral of y^power along a loop in the plane of x and y, over x. With 1 that is the area inside, and with 2 the volume of
    the solid that turns around the axis of x, over pi, both up to their sign."""
    total = 0.0
    for piece in loop:
        if "segment" in piece:
            (x0, y0), (x1, y1) = piece["segment"]["from"], piece["segment"]["to"]
            total += (x1 - x0) * ((y0 + y1) / 2 if power == 1 else (y0 * y0 + y0 * y1 + y1 * y1) / 3)
        else:
            arc = piece["arc"]
            c, r, a, b = arc["center"][1], arc["radius"], arc["start"], arc["start"] + arc["sweep"]
            # The integrals of sin, sin^2 and sin^3 from a to b
            one = math.cos(a) - math.cos(b)
            two = (b - a) / 2 - (math.sin(2 * b) - math.sin(2 * a)) / 4
            three = one - (math.cos(a) ** 3 - math.cos(b) ** 3) / 3
            total -= r * (c * one + r * two if power == 1 else c * c * one + 2 * c * r * two + r * r * three)
    return total


def truth(file):
    """The volume that the makers of step-conformance state for a part"""
    stated = file.with_name(file.stem + ".truth.json")
    if not stated.exists():
        return None
    parts = json.loads(stated.read_text())
    solids = sum(math.pi * abs(integral(solid["profile"], 2)) for solid in parts["solids"])
    prisms = sum(prism["height"] * (abs(integral(prism["loops"][0], 1)) - sum(abs(integral(loop, 1)) for loop in prism["loops"][1:]))
                 for prism in parts.get("prisms", []))
    return solids + prisms or None


def ask_gmsh(file, longest=None, is_united=False):
    """The volume that its kernel finds: the sum over all solids, or that of all solids united"""
    script = "\n".join(['SetFactory("OpenCASCADE");', 'Geometry.OCCTargetUnit="MM";', f'v[]=ShapeFromFile("{file}");', "all[]=Volume{:};", *["v[]=BooleanFragments{ Volume{all[]}; Delete; }{};", "all[]=Volume{:};"] * is_united, "m=0;",
                        "For k In {0:#all[]-1}", "m+=Mass Volume{all[k]};", "EndFor", 'Printf("volume %.15g", m);', "Exit;"])
    name = file.with_suffix(".geo").name.replace(" ", "_")
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder) / name
        path.write_text(script)
        found = subprocess.run(["gmsh", "-", str(path), "-v", "5"], capture_output=True, text=True, errors="replace", cwd=folder, timeout=longest)
    words = [line.split()[-1] for line in found.stdout.splitlines() if line.startswith("volume ")]
    return float(words[0]) if words else 0.0


def volumes(todo, pool):
    """For each file, its volume and the part of it by which ours may differ"""
    kept = DATA / "volumes.txt"
    known = {}
    if kept.exists():
        known = {line.rsplit(" ", 1)[0]: float(line.rsplit(" ", 1)[1]) for line in kept.read_text().splitlines()}
    missing = [file for file in todo if str(file.relative_to(DATA)) not in known and file.parent.name != "vessels"]
    for file, volume in zip(missing, pool.map(ask_gmsh, missing)):
        known[str(file.relative_to(DATA))] = volume
    kept.write_text("".join(f"{name} {volume!r}\n" for name, volume in sorted(known.items())))
    made = [line.split() for line in (DATA / "vessels" / "list.txt").read_text().splitlines()]
    made = {name: (float(mass), 1e-4) if true == "None" else (float(true), 1e-6) for name, mass, true, _ in made}

    def of(file):
        if truth(file):
            return truth(file), 1e-9
        if file.parent.name == "vessels":
            return made[file.stem]
        if file.name in MEASURED:
            return MEASURED[file.name], 1e-4
        return known[str(file.relative_to(DATA))] or None, 1e-4
    return {file: of(file) for file in todo}


JOB = """meshr-job 1
geometry "{}"
unit mm
size 1/20
smallest 1/400
turn 30
elements {}
output mesh.inp
{}
"""
HEX_JOB = """meshr-job 1
geometry "{}"
unit mm
size 1/30
turn 30
cut corners
elements {}
output mesh.inp
{}
"""


def run(file, order, is_hex, is_mostly, step):
    """What came of it, the line that says so, all that was printed, and the time it took"""
    start = time.time()
    with tempfile.TemporaryDirectory() as folder:
        job = pathlib.Path(folder) / "a.job"
        # One for sheets as well, since a job without it is refused for that, and one file has a sheet without a thickness.
        elements = [["tet4 quad4", "tet10 quad8"], ["hex8", "hex20"]][is_hex][order - 1]
        elements = "hex8 tet4 quad4" if is_mostly else elements
        job.write_text((HEX_JOB if is_hex else JOB).format(file, elements, step))
        command = 'ulimit -v 11000000; exec build/meshr mesh "$1"'
        try:
            done = subprocess.run(["bash", "-c", command, "bash", str(job)], capture_output=True, text=True, timeout=120, cwd=HERE)
        except subprocess.TimeoutExpired:
            return "timeout", "", "", time.time() - start
        has_file = job.with_name("mesh.inp").exists()
    seconds, line = time.time() - start, done.stdout.strip().splitlines()[-1] if done.stdout.strip() else ""
    if done.returncode == 0 and line == "meshed" and has_file:
        return "meshed", line, done.stdout, seconds
    if done.returncode == 1 and line.startswith("refused: ") and not has_file:
        return "refused", line, done.stdout, seconds
    if done.returncode == 3 and not has_file:
        return "refused by the checker", line, done.stdout, seconds
    return "crash", f"exit {done.returncode}: {line} {done.stderr[-300:]}", done.stdout, seconds


def main():
    options = argparse.ArgumentParser()
    options.add_argument("--order", default="both")
    options.add_argument("--only", default="")
    options.add_argument("--held-out", action="store_true")
    options.add_argument("--hex", action="store_true")
    options.add_argument("--mostly", action="store_true", help="hexahedra in rows and other elements between them, in first order")
    options.add_argument("--report")
    options = options.parse_args()
    subprocess.run([HERE / "tools/rt", "build", "meshr"], check=True)
    orders = [1] if options.mostly else [1, 2] if options.order == "both" else [int(options.order)]
    # The largest files first, so that no long run is left at the end
    todo = [file for file in files(options.held_out, options.hex) if options.only in str(file)]
    todo.sort(key=lambda file: -file.stat().st_size)
    lines, failed, alone, table, meshes = [], 0, 0, collections.Counter(), collections.defaultdict(list)
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        true = volumes(todo, pool)
        runs = [(file, order, "") for order in orders for file in todo]
        runs += [(file, order, REPAIRED[file.name]) for order in orders for file in todo if file.name in REPAIRED]
        jobs = {pool.submit(run, file, order, options.hex, options.mostly, step): (file, order, step) for file, order, step in runs}
        for job in concurrent.futures.as_completed(jobs):
            file, order, step = jobs[job]
            outcome, line, text, seconds = job.result()
            expected = None if step else (HEX_REFUSED if options.hex else REFUSED).get(file.name)
            if expected:
                good = outcome == "refused" and line.startswith(f"refused: {expected[0]}: ")
            else:
                good = outcome == "meshed"
                if good:
                    count = int(re.search(r"^elements (\d+)", text, re.M)[1])
                    angle = float(re.search(r"^smallest dihedral angle (\S+)", text, re.M)[1])
                    moved = re.search(r"^(\d+) middle nodes are up to (\S+) mm off the surface", text, re.M)
                    line = f"{count} elements, angles from {angle}" + (f", {moved[1]} middle nodes up to {moved[2]} mm off" if moved else "")
                    meshes[file.relative_to(DATA).parts[0], order].append((count, angle, seconds, moved is not None))
                    found, (volume, part) = float(re.search(r"^volume of the geometry (\S+) mm", text, re.M)[1]), true[file]
                    alone += volume is None
                    if volume is not None and not abs(found - volume) <= part * volume:
                        good, outcome = False, f"meshed with a volume that should be {volume!r}"
            failed += not good
            kind = "meshed" if outcome == "meshed" else "refused rightly" if good else outcome
            table[file.relative_to(DATA).parts[0], order, kind] += 1
            lines.append(f"{'ok  ' if good else 'FAIL'} order {order} {file.relative_to(DATA)}{step and ' with ' + step} {seconds:.1f} s: {outcome}: {line}")
            if not good:
                print(lines[-1][:400], flush=True)
    for (group, order, kind), count in sorted(table.items()):
        print(f"{SETS[group]}, order {order}: {count} {kind}")
        if kind == "meshed":
            counts, angles, times, moved = zip(*meshes[group, order])
            print(f"  {min(counts)} to {max(counts)} elements, smallest angles from {min(angles):.1f} and usually {statistics.median(angles):.1f} degrees, "
                  f"{statistics.median(times):.1f} s usually and {max(times):.1f} s at most" +
                  (f", {sum(moved)} with middle nodes off the surface" if order == 2 else ""))
    if options.report:
        pathlib.Path(options.report).write_text("\n".join(sorted(lines)) + "\n")
    print(f"{len(lines)} runs, {failed} failed, and {alone} meshes whose volume nobody else knows")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
