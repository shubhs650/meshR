#!/usr/bin/env python3
"""Fetches 1,000 STEP files of ABC: `fetch_abc.py FOLDER`, for example /opt/meshr-data/abc. Nothing of it may be committed, since each model belongs to whoever drew it.

ABC has a million models in 100 pieces of 7z. This takes the first three, 3.9 GB in all, one after the other, and draws the models from them by chance with a fixed seed, whatever they hold.
It needs 7z (`apt-get install 7zip`) and 4 GB of free space, and removes each piece once it's unpacked. A piece comes from the owner's server, or from a copy if that one is down, and
counts only if it has the MD5 sum that the owner publishes: https://deep-geometry.github.io/abc-dataset/data/md5.yml.

What is written: FOLDER/models/ID.step, and FOLDER/lists/seen.txt and held.txt with one ID in each line. held.txt has a fifth of them, which nobody looks at while working on the engine."""
import hashlib
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

# S. Koch et al., "ABC: A Big CAD Model Dataset For Geometric Deep Learning", CVPR 2019, arXiv:1812.06216
SOURCES = ['https://archive.nyu.edu/rest/bitstreams/{number}/retrieve', 'https://www.modelscope.cn/datasets/Mask2X/abc_dataset/resolve/master/step/{name}']
PIECES = [
    ('abc_0000_step_v00.7z', 88598, 1594129754, '695388be7a278c7798c8c8ae239772ac'),
    ('abc_0001_step_v00.7z', 88602, 1485845271, '5ecfe71230bfd57dac4624f4f9c7a7e3'),
    ('abc_0002_step_v00.7z', 88634, 785984798, '932c177ffe1f9601d2cd163085302278'),
]
ENTRY = re.compile(r'(?:\d{4}/)?(\d{8})/\1_[0-9a-f]+_step_\d{3}\.step')


def fetch(source, path, size):
    """Goes on where an earlier attempt stopped"""
    for attempt in range(20):
        have = path.stat().st_size if path.exists() else 0
        if have >= size:
            return
        try:
            request = urllib.request.Request(source, headers={'Range': f'bytes={have}-'} if have else {})
            with urllib.request.urlopen(request, timeout=60) as answer, path.open('ab' if have and answer.status == 206 else 'wb') as out:
                shutil.copyfileobj(answer, out, 1 << 20)
        except OSError as error:
            if attempt == 0 and not have:
                raise
            print(f'  {error}, again', flush=True)
            time.sleep(2)
    raise OSError('too many attempts')


def sum_of(path):
    with path.open('rb') as file:
        return hashlib.file_digest(file, 'md5').hexdigest()


def get(name, number, size, md5, folder):
    path = folder / name
    for source in SOURCES:
        source = source.format(number=number, name=name)
        try:
            fetch(source, path, size)
        except OSError as error:
            print(f'{source}: {error}', flush=True)
            continue
        if path.stat().st_size == size and sum_of(path) == md5:
            print(f'{name} from {source}, with the MD5 sum of the owner', flush=True)
            return path
        print(f'{source}: not the same file as the owner\'s', flush=True)
        path.unlink()
    sys.exit(f'no source has {name}')


def entries(path):
    """Each model's first file, by the model's number"""
    listed = subprocess.run(['7z', 'l', '-slt', '-ba', path], capture_output=True, text=True, check=True).stdout
    found = {}
    for name in sorted(re.findall(r'^Path = (.*)$', listed, re.M)):
        entry = ENTRY.fullmatch(name)
        if entry:
            found.setdefault(entry[1], name)
    return found


def main():
    folder = Path(sys.argv[1])
    (folder / 'models').mkdir(parents=True, exist_ok=True)
    (folder / 'lists').mkdir(exist_ok=True)
    taken = []
    for k, (name, number, size, md5) in enumerate(PIECES):
        part, count = folder / 'lists' / f'{name}.txt', [334, 333, 333][k]
        if not part.exists():
            path = get(name, number, size, md5, folder)
            inside = entries(path)
            some = sorted(random.Random(1812 + k).sample(sorted(inside), count))
            with tempfile.TemporaryDirectory(dir=folder) as space:
                (Path(space) / 'names').write_text(''.join(f'{inside[one]}\n' for one in some))
                subprocess.run(['7z', 'e', '-y', f'-o{space}/out', path, f'@{space}/names'], stdout=subprocess.DEVNULL, check=True)
                for one in some:
                    # Only the number of a file's name is used, so nothing of the archive decides where it goes.
                    file = Path(space) / 'out' / inside[one].rsplit('/', 1)[-1]
                    if file.is_symlink() or not file.is_file():
                        sys.exit(f'{inside[one]} is no file')
                    file.rename(folder / 'models' / f'{one}.step')
            part.write_text(''.join(f'{one}\n' for one in some))
            path.unlink()
            print(f'{name}: {count} of {len(inside)} models', flush=True)
        taken += part.read_text().split()
    held = set(random.Random(6216).sample(taken, len(taken) // 5))
    (folder / 'lists' / 'held.txt').write_text(''.join(f'{one}\n' for one in taken if one in held))
    (folder / 'lists' / 'seen.txt').write_text(''.join(f'{one}\n' for one in taken if one not in held))
    print(f'{len(taken)} models, {len(held)} of them held back')


if __name__ == '__main__':
    main()
