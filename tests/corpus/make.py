#!/usr/bin/env python3
"""Writes the synthetic corpus: STEP files that `makers/` draws up, and cases.json with what is known of each and what should come of it.

usage: make.py [--check] [--kernel]. The files are committed, so nobody has to run this to test meshR. It is here to say where they come from,
and to add to them. It needs numpy. The family `combined` is made by the CAD kernel of Gmsh, and is only made again with --kernel. With
--check nothing is written, and it fails if a file isn't what `makers/` gives.
"""

import argparse
import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "makers"))

import case
import joined
import solids
import special
import thin
import vessels
import walls


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--kernel", action="store_true")
    given = parser.parse_args()
    listed = HERE / "cases.json"
    if not given.kernel:
        for own in json.loads(listed.read_text()):
            if own["family"] == "combined":
                vessels.KEPT[own["name"]] = (HERE / own["file"]).read_text(), own["truth"]
    solids.all_solids()
    thin.all_thin()
    vessels.all_vessels()
    special.all_special()
    joined.all_joined()
    walls.all_walls()
    files, lines = {}, []
    for one in case.CASES:
        path = f"parts/{one.family}/{one.name}.step"
        files[path] = one.text
        truth = {key: value for key, value in one.truth.items() if value is not None}
        lines.append(json.dumps({"name": one.name, "family": one.family, "about": one.about, "file": path, "hex": one.hex, "heavy": one.name in case.HEAVY, "truth": truth, "runs": one.runs}))
    files["cases.json"] = "[\n" + ",\n".join(lines) + "\n]\n"
    there = {str(path.relative_to(HERE)): path.read_text() for path in [*HERE.glob("parts/*/*.step"), listed] if path.exists()}
    differ = sorted(name for name in files.keys() | there.keys() if files.get(name) != there.get(name))
    print(f"{len(case.CASES)} cases with {sum(len(one.runs) for one in case.CASES)} jobs, {sum(map(len, files.values())) / 1e6:.1f} MB, {len(differ)} files differ from those that are there")
    if given.check:
        print("\n".join(differ))
        sys.exit(1 if differ else 0)
    for name in differ:
        path = HERE / name
        if name in files:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(files[name])
        else:
            path.unlink()


if __name__ == "__main__":
    main()
