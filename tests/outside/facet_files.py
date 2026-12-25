#!/usr/bin/env python3
"""Fills closed surfaces of triangles with tetrahedra: `facet_files.py FOLDER/models --list FOLDER/lists/valid.txt [--without LIST] [--most N] [--from N] [--log FILE] [--time SECONDS]`.

FOLDER is where `fetch_thingi10k.py` puts Thingi10K. A model comes out as meshed, which the checker has accepted, or refused with a reason. Everything else is a fault: a crash, no end
within the time, or a mesh that the checker doesn't accept. A program that wants more than --memory MB ends as one that crashed, by signal 5 and without a word, so run it again with more: a million
triangles may take 8 GB and an hour. --most takes files with at most N triangles, --from those with more than N."""
import argparse
import collections
import concurrent.futures
import json
import os
import re
import resource
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def triangles(path):
    """How many, by the size of a file with bytes. One that is text has fewer."""
    return (path.stat().st_size - 84) // 50


def run(program, path, seconds, memory, more):
    def limit():
        resource.setrlimit(resource.RLIMIT_AS, (memory << 20, memory << 20))
    start = time.time()
    try:
        done = subprocess.run([program, path, *more], capture_output=True, text=True, timeout=seconds, preexec_fn=limit)
    except subprocess.TimeoutExpired:
        return {'outcome': 'no end', 'reason': f'after {seconds} s', 'text': '', 'seconds': seconds}
    text = (done.stdout.strip().splitlines() or [''])[-1]
    row = {'text': text, 'seconds': round(time.time() - start, 2)}
    if done.returncode != 0 or not text.startswith(('meshed: ', 'refused: ')):
        first = (done.stderr.strip().splitlines() or [''])[0]
        return {**row, 'outcome': 'crashed', 'reason': f'exit {done.returncode}: {first[:200]}'}
    outcome, rest = text.split(': ', 1)
    if outcome == 'meshed':
        return {**row, 'outcome': outcome, 'reason': '', 'tets': int(re.search(r'(\d+) tets', rest)[1]), 'angle': float(re.search(r'smallest angle ([\d.]+)', rest)[1])}
    if rest.startswith('NOT ACCEPTED'):
        return {**row, 'outcome': 'not accepted', 'reason': rest.split(': ')[1].split(' at ')[0]}
    return {**row, 'outcome': outcome, 'reason': rest.split(':')[0]}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('models', type=Path)
    parser.add_argument('--list', type=Path, action='append', required=True)
    parser.add_argument('--without', type=Path)
    parser.add_argument('--only', nargs='*')
    parser.add_argument('--most', type=int, default=10**9)
    parser.add_argument('--from', dest='least', type=int, default=0)
    parser.add_argument('--every', type=int, default=1, help='takes one of N')
    parser.add_argument('--time', type=int, default=600)
    parser.add_argument('--memory', type=int, default=3500, help='in MB, for each process')
    parser.add_argument('--processes', type=int, default=os.cpu_count())
    parser.add_argument('--skin', action='store_true', help='stops once the tetrahedra have all triangles')
    parser.add_argument('--log', type=Path)
    parser.add_argument('--program', default=str(ROOT / 'build/fill_facets'))
    args = parser.parse_args()
    ids = sorted({int(line) for path in args.list for line in path.read_text().split()} - {int(line) for line in (args.without.read_text().split() if args.without else [])})
    paths = [args.models / f'{one}.stl' for one in ids if not args.only or str(one) in args.only]
    absent = [path.stem for path in paths if not path.exists()]
    paths = [path for path in paths if path.exists() and args.least < triangles(path) <= args.most][::args.every]
    # The largest first, so that none is left over at the end
    paths.sort(key=triangles, reverse=True)
    rows, start, last = {}, time.time(), 0
    with concurrent.futures.ThreadPoolExecutor(args.processes) as pool:
        for path, row in zip(paths, pool.map(lambda path: run(args.program, path, args.time, args.memory, ['skin'] if args.skin else []), paths)):
            rows[path.stem] = {'triangles': triangles(path), **row}
            # Whoever stops a run of hours still has what it found.
            if args.log and time.time() > last + 20:
                args.log.write_text(json.dumps(rows, indent=1))
                last = time.time()
    counts = collections.Counter(row['outcome'] for row in rows.values())
    print(f'{len(rows)} models in {time.time() - start:.0f} s, {len(absent)} absent: ' + ', '.join(f'{count} {name}' for name, count in counts.most_common()))
    reasons = collections.defaultdict(list)
    for name, row in rows.items():
        if row['outcome'] != 'meshed':
            reasons[row['outcome'], row['reason']].append(name)
    for (outcome, reason), names in sorted(reasons.items(), key=lambda item: -len(item[1])):
        print(f'  {len(names):5} {outcome}, {reason}: {" ".join(names[:12])}')
    if args.log:
        args.log.write_text(json.dumps(rows, indent=1))
    sys.exit(any(counts[name] for name in ('no end', 'crashed', 'not accepted')))


if __name__ == '__main__':
    main()
