#!/usr/bin/env python3
"""Fetches models of Thingi10K: `fetch_thingi10k.py FOLDER`. Nothing of it may be committed, since each model has a licence of its own.

It takes those that can be filled, 5,113 by the measures that come with the set, and 500 of all by chance. The set is one archive of 9.6 GB, which passes through and isn't kept.
What is written: FOLDER/models/ID.stl, and FOLDER/lists/valid.txt, chance.txt and held.txt with one ID in each line. held.txt has a fifth of the valid ones, which nobody looks at
while working on the engine."""
import csv
import hashlib
import io
import random
import sys
import tarfile
import urllib.request
from pathlib import Path

# Q. Zhou and A. Jacobson, "Thingi10K: a dataset of 10,000 3D-printing models", arXiv:1605.04797, at this version
SOURCE = 'https://huggingface.co/datasets/Thingi10K/Thingi10K/resolve/2d5d3b2f3cd3711028ad75b12788c13b25559ec6'
MEASURES = 'metadata/geometry_data.csv'


def is_valid(row):
    """Closed, with material on the right side everywhere, and with no two triangles that cross"""
    return row['solid'] == '1' and row['num_self_intersections'] == '0'


def main():
    folder = Path(sys.argv[1])
    (folder / 'models').mkdir(parents=True, exist_ok=True)
    (folder / 'lists').mkdir(exist_ok=True)
    table = folder / 'geometry_data.csv'
    if not table.exists():
        with urllib.request.urlopen(f'{SOURCE}/{MEASURES}', timeout=60) as answer:
            table.write_bytes(answer.read())
    print('measures:', hashlib.sha256(table.read_bytes()).hexdigest())
    rows = sorted(csv.DictReader(io.StringIO(table.read_text())), key=lambda row: int(row['file_id']))
    ids = [int(row['file_id']) for row in rows]
    valid = [int(row['file_id']) for row in rows if is_valid(row)]
    chance = sorted(random.Random(1605).sample(ids, 500))
    held = sorted(random.Random(4797).sample(valid, len(valid) // 5))
    for name, some in (('valid', valid), ('chance', chance), ('held', held)):
        (folder / 'lists' / f'{name}.txt').write_text(''.join(f'{one}\n' for one in some))
    wanted = {one for one in (*valid, *chance) if not (folder / 'models' / f'{one}.stl').exists()}
    print(f'{len(valid)} valid, {len(chance)} by chance, {len(held)} held back; {len(wanted)} to fetch', flush=True)
    if not wanted:
        return
    with urllib.request.urlopen(f'{SOURCE}/Thingi10K.tar.gz', timeout=120) as answer, tarfile.open(fileobj=answer, mode='r|gz') as archive:
        for entry in archive:
            # Only the number of a file's name is used, so nothing of the archive decides where it goes.
            name = entry.name.rsplit('/', 1)[-1]
            stem, _, kind = name.partition('.')
            if not entry.isfile() or kind.lower() != 'stl' or not stem.isdigit() or int(stem) not in wanted:
                continue
            part = folder / 'models' / f'{int(stem)}.part'
            part.write_bytes(archive.extractfile(entry).read())
            part.rename(folder / 'models' / f'{int(stem)}.stl')
            wanted.discard(int(stem))
            if not wanted:
                break
    # A few of the set aren't STL, and are counted as absent.
    print(f'{len(wanted)} not found: {sorted(wanted)[:20]}')


if __name__ == '__main__':
    main()
