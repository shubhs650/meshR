#!/usr/bin/env python3
"""Meshes the 1,000 models of ABC that `fetch_abc.py` draws, and says what came of each.

usage: abc_files.py [--kind tet|hex|mostly|auto] [--order 1|2|both] [--held-out | --all] [--only ID...] [--failed REPORT] [--report FILE] [--processes N] [--time SECONDS] [--memory MB]. Without --held-out or --all it takes the
800 that may be looked at. --failed takes only those that weren't meshed or were wrong in an earlier report. MESHR_DATA/abc is where the models are.

Nobody chose these files, so there is no list of what has to come out. Each gets the same job as in mesh_files.py: a size of 1/20 of the model's diagonal, not below 1/400 of it. Bodies that touch need a word
on how they are joined, so a model that is refused for that gets another job with `share`. If vertices or edges are off their curves and surfaces by less than 1/1000 of the diagonal, another job with
`sew` says that this is fine, as a user would who has read the reason. If bodies are in the same place, another job has `overlap cut`, and if that can't be done, `overlap keep` meshes each of them by
itself. If it isn't clear how bodies touch, or they do so in a point or a line, `overlap keep touching` leaves all of them apart. All of these are counted apart. What comes out is one of:
  meshed        accepted by meshR's checker and by the judge of compare_files.py, which shares nothing with meshR, with the volume that Gmsh's CAD kernel finds, to a part in 1,000. After `overlap cut` it
                is that of all bodies united, if the kernel can do that
  refused       with a reason
  other volume  meshed, but the two volumes differ. Each one has to be looked at: files with gaps or crossing faces have no volume that is beyond doubt
  wrong         the judge found fault with the mesh, and meshR didn't
  crash, timeout
With --kind hex, solids are cut at their corners and swept, with a size of 1/30 of the diagonal and 2 minutes for each. Most of these models can't be, and the reasons say why. With --kind mostly, which is of
first order only, solids are swept if that goes without cuts, and get hexahedra in rows with other elements between them if not. With --kind auto, the planner
chooses: shells and beams for what is thin, hexahedra where a body can be swept, and tetrahedra for the rest, all joined where they touch. The judge of tests/corpus looks at these kinds.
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
import traceback

import compare_files
import mesh_files

sys.path.append(str(mesh_files.HERE / "tests/corpus"))
import run as corpus  # noqa: E402

HERE, FOLDER = mesh_files.HERE, mesh_files.DATA / "abc"


def ask(file, is_united=False):
    try:
        return mesh_files.ask_gmsh(file, 120, is_united)
    except subprocess.TimeoutExpired:
        return 0.0


def united(file):
    """The volume of all bodies united by Gmsh's CAD kernel, asked once, or None if it can't do that"""
    kept = FOLDER / "united" / f"{file.stem}.txt"
    if not kept.exists():
        kept.parent.mkdir(exist_ok=True)
        kept.write_text(repr(ask(file, True)))
    return float(kept.read_text()) or None


def volumes(files, pool):
    """What Gmsh finds, asked once, or None if it finds none"""
    kept = FOLDER / "volumes.json"
    known = json.loads(kept.read_text()) if kept.exists() else {}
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


# The lines of a job by its kind, for elements of the first and of the second order
KINDS = {
    "tet": (["size 1/20", "smallest 1/400", "turn 30"], ["elements tet4 quad4", "elements tet10 quad8"], []),
    "hex": (["size 1/30", "turn 30"], ["elements hex8", "elements hex20"], ["cut corners"]),
    "mostly": (["size 1/20", "smallest 1/400", "turn 30"], ["elements hex8 tet4"], []),
    "auto": (["size 1/20", "smallest 1/400", "turn 30"], ["elements auto first-order", "elements auto"], ["auto"]),
}


def run(file, kind, order, true, longest, memory):
    """As the job is, and again with what the refusal asks for, as often as that is something new"""
    share, overlap, sewn, cut = "", "", 0.0, None
    while True:
        steps = ([f"sew {sewn:.3g}"] if sewn else []) + ([overlap] if overlap else []) + ([share] if share else [])
        try:
            row = attempt(file, kind, order, true, longest, memory, steps)
        except Exception:
            # One that this script can't judge mustn't end the run for all others.
            row = {"id": file.stem, "order": order, "outcome": "crash", "said": "here: " + traceback.format_exc()[-600:]}
        if steps:
            row["step"] = ", ".join(steps)
        if cut:
            row["cut"] = cut
        why = reason(row)
        gap = re.search(r" is (\S+) away from ", row["said"]) if why in ("edge-off-curve", "edge-off-surface") else None
        if why == "touching-bodies" and not share:
            share = "share"
        elif gap and sewn < 1.5 * float(gap[1]) <= 1e-3 * diagonal(file):
            sewn = 1.5 * float(gap[1])
        elif why == "bodies-overlap" and not overlap:
            overlap = "overlap cut"
        elif overlap == "overlap cut" and row["outcome"] in ("refused", "timeout"):
            overlap, share, cut = "overlap keep", "", row["said"]
        elif why in MEETING and overlap != APART:
            overlap, share = APART, ""
        else:
            return row


# What can't be wrong between bodies that nothing joins
MEETING = ("touch-unclear", "too-close", "bodies-overlap", "still-joined")
APART = "overlap keep touching"


def known_of(folder, file, steps):
    """What meshR reads in the file, for the judge: bodies, volume and area in mm. Its reading is compared with that of Gmsh apart from this."""
    # Without `sew` it doesn't read some at all.
    sewn = [step for step in steps if step.startswith("sew ")]
    (folder / "read.job").write_text("\n".join(["meshr-job 1", f'geometry "{file}"', "unit mm", *sewn]) + "\n")
    said = subprocess.run([HERE / "build/meshr", "--threads", "1", "prepare", "read.job"], capture_output=True, text=True, errors="replace", timeout=120, cwd=folder).stdout
    bodies, volume, area = (re.search(pattern, said, re.M)[1] for pattern in (r"^model: (\d+) bodies", r"^volume (\S+) mm", r"^area (\S+) mm"))
    return {"bodies": int(bodies), "volume": float(volume), "area": float(area), "curved": True, "close": 1e-3}


def look(folder, file, kind, order, job, inside, log):
    """What a judge has to say who shares nothing with meshR"""
    if kind == "tet":
        return compare_files.judged(folder / "mesh.inp", order, inside)
    truth, mesh = known_of(folder, file, job), corpus.sf.Input((folder / "mesh.inp").read_text())
    if "overlap cut" in job:
        truth["volume"] = inside
    if "share" in job or "overlap cut" in job or kind == "auto":
        # Whether bodies hang together afterwards depends on where they touch, and the checker sees that.
        del truth["bodies"], truth["area"]
    # Pieces of a body share nodes, and only those. So they hang together in as many parts as there were bodies.
    parts = truth.pop("bodies") if kind == "hex" and truth.get("bodies", 1) > 1 else None
    judge = corpus.Judge(truth, job, log, mesh)
    judge.is_cut |= parts is not None
    judge.all()
    if parts is not None:
        judge.same("the number of parts that hang together", corpus.sf.pieces(len(mesh.points), *(nodes for *_, nodes in mesh.elements))[0], parts)
    return {"wrong": judge.faults, "elements": sum(len(nodes) for *_, nodes in mesh.elements), "shapes": collections.Counter(shape for shape, _, _, nodes in mesh.elements for _ in nodes)}


def attempt(file, kind, order, true, longest, memory, steps):
    row = {"id": file.stem, "order": order}
    first, elements, last_steps = KINDS[kind]
    job = [*first, *steps, *last_steps, elements[order - 1]]
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "a.job").write_text("\n".join(["meshr-job 1", f'geometry "{file}"', "unit mm", *job, "output mesh.inp"]) + "\n")
        start = time.time()
        try:
            done = subprocess.run(["bash", "-c", f'ulimit -v {2 * memory * 1024}; exec "$0" --threads 1 --memory {memory} mesh a.job', HERE / "build/meshr"], capture_output=True, text=True, errors="replace",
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
        own = look(folder, file, kind, order, job, inside, done.stdout)
        moved = re.search(r"^(\d+) middle nodes are up to (\S+) mm off the surface", done.stdout, re.M)
        # What part of the volume hexahedra and wedges have, if there is anything beside them
        by = dict(re.findall(r"(\w+) \d+ \((\S+)%\)", (re.search(r"^by volume: (.*)", done.stdout, re.M) or [""] * 2)[1]))
        row["rows"] = float(by.get("hexahedra", 0)) + float(by.get("wedges", 0)) if by else None
        row |= {"elements": own["elements"], "angle": own.get("angle"), "volume": inside, "true": true, "said": "; ".join(own["wrong"]), "moved": moved and moved[0], "shapes": own.get("shapes")}
        if own["wrong"] or not own["elements"]:
            return row | {"outcome": "wrong"}
        if "overlap cut" in steps:
            row["true"] = true = united(file)
        # Shells and beams have the volume of their solids only about.
        if true is not None and not abs(inside - true) <= (1e-3 if kind != "auto" else 0.1) * true:
            return row | {"outcome": "other volume", "said": f"{inside!r} and Gmsh {true!r}"}
        return row | {"outcome": "meshed"}


def reason(row):
    """The words by which refusals are counted"""
    said = re.match(r"refused(?: by the checker)?: ([\w-]+)", row["said"])
    return said[1] if row["outcome"] == "refused" and said else ""


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--kind", choices=KINDS, default="tet")
    options.add_argument("--order", default="both")
    options.add_argument("--held-out", action="store_true")
    options.add_argument("--all", action="store_true")
    options.add_argument("--only", nargs="*")
    options.add_argument("--failed")
    options.add_argument("--report")
    options.add_argument("--processes", type=int, default=4)
    options.add_argument("--time", type=int, help="300 s, or 120 with --kind hex")
    options.add_argument("--memory", type=int, default=3500, help="in MB, for each process")
    options = options.parse_args()
    longest = options.time or (120 if options.kind == "hex" else 300)
    lists = ["seen", "held"] if options.all else ["held"] if options.held_out else ["seen"]
    ids = [line for name in lists for line in (FOLDER / "lists" / f"{name}.txt").read_text().split()]
    if options.failed:
        ids = sorted({row["id"] for row in json.loads(pathlib.Path(options.failed).read_text()) if row["outcome"] != "meshed"} & set(ids))
    files = [FOLDER / "models" / f"{one}.step" for one in ids if not options.only or one in options.only]
    files.sort(key=lambda file: -file.stat().st_size)
    subprocess.run([HERE / "tools/rt", "build", "meshr"], check=True, cwd=HERE)
    orders = [int(options.order)] if options.order != "both" else [1, 2][:len(KINDS[options.kind][1])]
    rows, start = [], time.time()
    # The judge takes as long as meshR for large meshes, and one interpreter runs only one of them at a time.
    with concurrent.futures.ProcessPoolExecutor(options.processes) as pool:
        true = volumes(files, pool)
        jobs = [pool.submit(run, file, options.kind, order, true[file], longest, options.memory) for order in orders for file in files]
        for job in concurrent.futures.as_completed(jobs):
            rows.append(job.result())
            if len(rows) % 25 == 0:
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
        if options.kind == "mostly":
            parts = [row["rows"] if row["rows"] is not None else 100.0 for row in some if row["outcome"] == "meshed" and (row["shapes"].get("C3D8") or row["rows"])]
            print("  hexahedra and wedges have " + ", ".join(f"{least}% of the volume or more in {sum(part >= least for part in parts)}" for least in (90, 75, 50, 25)) + f", of {len(parts)}")
        groups = collections.defaultdict(list)
        for row in some:
            if row["outcome"] != "meshed":
                groups[row["outcome"], reason(row)].append(row["id"])
        for (outcome, why), names in sorted(groups.items(), key=lambda item: -len(item[1])):
            print(f"  {len(names):4} {outcome} {why}: {' '.join(names[:12])}")
    sys.exit(any(row["outcome"] in ("wrong", "crash", "timeout") for row in rows))


if __name__ == "__main__":
    main()
