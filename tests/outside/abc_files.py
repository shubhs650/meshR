#!/usr/bin/env python3
"""Meshes the 1,000 models of ABC that `fetch_abc.py` draws, and says what came of each.

usage: abc_files.py [--order 1|2|both] [--held-out | --all] [--only ID...] [--failed REPORT] [--report FILE] [--processes N] [--time SECONDS] [--memory MB]. Without --held-out or --all it takes the
800 that may be looked at. --failed takes only those that weren't meshed or were wrong in an earlier report. MESHR_DATA/abc is where the models are.

Nobody chose these files, so there is no list of what has to come out. Each gets the same job as in mesh_files.py: a size of 1/20 of the model's diagonal, not below 1/400 of it. Bodies that touch need a word
on how they are joined, so a model that is refused for that gets another job with `share`. If vertices or edges are off their curves and surfaces by less than 1/1000 of the diagonal, another job with
`sew` says that this is fine, as a user would who has read the reason. Both are counted apart. What comes out is one of:
  meshed        accepted by meshR's checker and by the judge of compare_files.py, which shares nothing with meshR, with the volume that Gmsh's CAD kernel finds, to a part in 1,000
  refused       with a reason
  other volume  meshed, but the two volumes differ. Each one has to be looked at: files with gaps or crossing faces have no volume that is beyond doubt
  wrong         the judge found fault with the mesh, and meshR didn't
  crash, timeout
The last three are faults of meshR until someone has shown otherwise. The reasons are counted at the end, and the exit code is 1 if there is a wrong mesh, a crash or a timeout."""

import argparse
import collections
import concurrent.futures
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import time

import compare_files
import mesh_files

HERE, FOLDER = mesh_files.HERE, mesh_files.DATA / "abc"


def volumes(files, pool):
    """What Gmsh finds, asked once, or None if it finds none"""
    kept = FOLDER / "volumes.json"
    known = json.loads(kept.read_text()) if kept.exists() else {}

    def ask(file):
        try:
            return mesh_files.ask_gmsh(file, 120)
        except subprocess.TimeoutExpired:
            return 0.0
    missing = [file for file in files if file.stem not in known]
    known |= {file.stem: volume for file, volume in zip(missing, pool.map(ask, missing))}
    kept.write_text(json.dumps(known, indent=0, sort_keys=True))
    return {file: known[file.stem] or None for file in files}


def diagonal(file):
    """That of the box around all vertices, in mm"""
    text = file.read_text(errors="replace")
    number = r"\s*([-+.\dEe]+)\s*"
    points = {at[1]: [float(at[k]) for k in (2, 3, 4)] for at in re.finditer(rf"(#\d+)\s*=\s*CARTESIAN_POINT\s*\([^(]*\({number},{number},{number}\)", text)}
    vertices = [points[at] for at in re.findall(r"=\s*VERTEX_POINT\s*\(\s*'[^']*'\s*,\s*(#\d+)", text) if at in points]
    unit = 1 if re.search(r"\.MILLI\.\s*,\s*\.METRE\.", text) else 1000
    return unit * sum((max(axis) - min(axis)) ** 2 for axis in zip(*vertices)) ** 0.5


def run(file, order, true, longest, memory):
    """As the job is, and again with what the refusal asks for, as often as that is something new"""
    share, sewn = "", 0.0
    while True:
        steps = ([f"sew {sewn:.3g}"] if sewn else []) + ([share] if share else [])
        row = attempt(file, order, true, longest, memory, "\n".join(steps))
        if steps:
            row["step"] = ", ".join(steps)
        gap = re.search(r" is (\S+) away from ", row["said"]) if reason(row) in ("edge-off-curve", "edge-off-surface") else None
        if reason(row) == "touching-bodies" and not share:
            share = "share"
        elif gap and sewn < 1.5 * float(gap[1]) <= 1e-3 * diagonal(file):
            sewn = 1.5 * float(gap[1])
        else:
            return row


def attempt(file, order, true, longest, memory, step):
    row = {"id": file.stem, "order": order}
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "a.job").write_text(mesh_files.JOB.format(file, ["tet4 quad4", "tet10 quad8"][order - 1], step))
        start = time.time()
        try:
            done = subprocess.run(["bash", "-c", f'ulimit -v {memory * 1024}; exec "$0" --threads 1 mesh a.job', HERE / "build/meshr"], capture_output=True, text=True, errors="replace",
                                  timeout=longest, cwd=folder)
        except subprocess.TimeoutExpired:
            return row | {"outcome": "timeout", "said": f"after {longest} s", "seconds": longest}
        row["seconds"] = round(time.time() - start, 2)
        last = (done.stdout.strip().splitlines() or [""])[-1]
        has_file = (folder / "mesh.inp").exists()
        if done.returncode in (1, 3) and last.startswith("refused") and not has_file:
            return row | {"outcome": "refused", "said": last}
        if done.returncode != 0 or last != "meshed" or not has_file:
            return row | {"outcome": "crash", "said": f"exit {done.returncode}: {last[:200]} {done.stderr[-300:]}"}
        inside = float(re.search(r"^volume of the geometry (\S+) mm", done.stdout, re.M)[1])
        own = compare_files.judged(folder / "mesh.inp", order, inside)
        moved = re.search(r"^(\d+) middle nodes are up to (\S+) mm off the surface", done.stdout, re.M)
        row |= {"elements": own["elements"], "angle": own.get("angle"), "volume": inside, "true": true, "said": "; ".join(own["wrong"]), "moved": moved and moved[0]}
        if own["wrong"] or not own["elements"]:
            return row | {"outcome": "wrong"}
        if true is not None and not abs(inside - true) <= 1e-3 * true:
            return row | {"outcome": "other volume", "said": f"{inside!r} and Gmsh {true!r}"}
        return row | {"outcome": "meshed"}


def reason(row):
    """The words by which refusals are counted"""
    said = re.match(r"refused(?: by the checker)?: ([\w-]+)", row["said"])
    return said[1] if row["outcome"] == "refused" and said else ""


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--order", default="both")
    options.add_argument("--held-out", action="store_true")
    options.add_argument("--all", action="store_true")
    options.add_argument("--only", nargs="*")
    options.add_argument("--failed")
    options.add_argument("--report")
    options.add_argument("--processes", type=int, default=4)
    options.add_argument("--time", type=int, default=300)
    options.add_argument("--memory", type=int, default=3500, help="in MB, for each process")
    options = options.parse_args()
    lists = ["seen", "held"] if options.all else ["held"] if options.held_out else ["seen"]
    ids = [line for name in lists for line in (FOLDER / "lists" / f"{name}.txt").read_text().split()]
    if options.failed:
        ids = sorted({row["id"] for row in json.loads(pathlib.Path(options.failed).read_text()) if row["outcome"] != "meshed"} & set(ids))
    files = [FOLDER / "models" / f"{one}.step" for one in ids if not options.only or one in options.only]
    files.sort(key=lambda file: -file.stat().st_size)
    subprocess.run([HERE / "tools/rt", "build", "meshr"], check=True, cwd=HERE)
    orders = [1, 2] if options.order == "both" else [int(options.order)]
    rows, start = [], time.time()
    with concurrent.futures.ThreadPoolExecutor(options.processes) as pool:
        true = volumes(files, pool)
        jobs = [pool.submit(run, file, order, true[file], options.time, options.memory) for order in orders for file in files]
        for job in concurrent.futures.as_completed(jobs):
            rows.append(job.result())
            if len(rows) % 100 == 0:
                print(f"{len(rows)} of {len(jobs)}, {time.time() - start:.0f} s", flush=True)
                if options.report:
                    pathlib.Path(options.report).write_text(json.dumps(rows, indent=1))
    rows.sort(key=lambda row: (row["order"], row["id"]))
    if options.report:
        pathlib.Path(options.report).write_text(json.dumps(rows, indent=1) + "\n")
    for order in orders:
        some = [row for row in rows if row["order"] == order]
        counts = collections.Counter(row["outcome"] for row in some)
        helped = collections.Counter(re.sub(r" [\d.e-]+", "", row["step"]) for row in some if row["outcome"] == "meshed" and "step" in row)
        print(f"order {order}, {len(some)} models: " + ", ".join(f"{count} {name}" for name, count in counts.most_common()) + ". Of those meshed, " + (", ".join(f"{count} with `{step}`" for step, count in helped.items()) or "none") + " needed another job")
        groups = collections.defaultdict(list)
        for row in some:
            if row["outcome"] != "meshed":
                groups[row["outcome"], reason(row)].append(row["id"])
        for (outcome, why), names in sorted(groups.items(), key=lambda item: -len(item[1])):
            print(f"  {len(names):4} {outcome} {why}: {' '.join(names[:12])}")
    sys.exit(any(row["outcome"] in ("wrong", "crash", "timeout") for row in rows))


if __name__ == "__main__":
    main()
