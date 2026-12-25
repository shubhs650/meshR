#!/usr/bin/env python3
"""Damages files at random and looks for crashes: `damage_files.py [--count N] [--seed N] [--kind step|mesh|job|native] [--program FILE]`. Run it after `tools/rt build meshr`.

The files are those of tests/corpus. A number, a reference, a word, a character or a line is changed, taken away or put in twice.
  step    a STEP file, read by `meshr inspect`
  mesh    a STEP file, meshed by one of its own jobs in the corpus
  job     such a job, with the good STEP file
  native  a mesh in our own format, read by `meshr check` and `meshr convert`
Each run has to end by itself, with a result or with a named reason. A file can still be a good one after such a change, so nothing here says what the answer should be.
What the checker refuses after meshing is listed as well: it is no crash, but the engine should have noticed before."""
import argparse
import collections
import concurrent.futures
import json
import os
import random
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CORPUS = ROOT / 'tests' / 'corpus'
ODD = ['0.', '-1.', '1.E300', '1.E-300', '-1.E300', 'NAN', '1E999', '0', '-1', '7', '2147483648', '9223372036854775807', '99999999999999999999999', '$', '*', '#1', '#999999', "''", '()', '.T.',
       '.F.', '1/0', '-']
TOKEN = re.compile(r"-?\d+\.?\d*(?:[eE][-+]?\d+)?|#\d+|\.[A-Z_]+\.|[A-Za-z_][\w-]*")
SECONDS = 60


def like(token, others, dice):
    """Another token of the same kind, so that the file can still be read and what it says is wrong"""
    if re.fullmatch(r'-?\d+', token):
        return str(dice.choice([int(token) + 1, int(token) - 1, 0, -int(token), 2 * int(token), 10**9]))
    if re.fullmatch(r'-?\d+\.?\d*(?:[eE][-+]?\d+)?', token):
        value = float(token) * dice.choice([0, -1, 0.5, 2, 1.0001, 1e-6, 1e6]) + dice.choice([0, 0, 1e-9, 1])
        text = repr(value).upper()
        return text if '.' in text else text.replace('E', '.E')
    if token in ('.T.', '.F.'):
        return {'.T.': '.F.', '.F.': '.T.'}[token]
    same = [other for other in others if other[0] == token[0] == '#' or other[0].isalpha() and token[0].isalpha() and other.isupper() == token.isupper()]
    return dice.choice(same) if same else token


def damaged(text, end, dice):
    """`end` is what a statement ends with."""
    parts = text.split(end)
    is_gentle = dice.random() < 0.8
    for _ in range(dice.choice([1, 1, 1, 2, 4])):
        place = dice.randrange(len(parts))
        tokens = list(TOKEN.finditer(parts[place]))
        way = dice.random()
        if tokens and (is_gentle or way < 0.6):
            token = dice.choice(tokens)
            new = like(token[0], TOKEN.findall(parts[dice.randrange(len(parts))]), dice) if is_gentle else dice.choice(ODD)
            parts[place] = parts[place][:token.start()] + new + parts[place][token.end():]
        elif way < 0.7 and len(parts) > 1:
            del parts[place]
        elif way < 0.8:
            parts.insert(place, dice.choice(parts))
        elif parts[place]:
            at = dice.randrange(len(parts[place]))
            parts[place] = parts[place][:at] + chr(dice.randrange(32, 127)) + parts[place][at + dice.choice([0, 1, 5]):]
    return end.join(parts)


def call(arguments, folder):
    """The exit code, or None if there was none in time, the reason of a refusal or the last words, and whether that is a proper end"""
    try:
        done = subprocess.run(arguments, capture_output=True, text=True, errors='replace', timeout=SECONDS, cwd=folder)
    except subprocess.TimeoutExpired:
        return None, f'no end within {SECONDS} s', False
    lines, words = done.stdout.strip().splitlines() or [''], done.stderr.strip()[-300:]
    reason = re.match(r'refused: ([a-z-]+)', lines[-1])
    if reason is None and done.returncode == 1 and "isn't valid, and" in done.stdout + done.stderr:
        # What the checker found first, a line for each
        reason = next(filter(None, (re.match(r'([a-z-]+)(?: at .*)?: ', line) for line in lines + words.splitlines())), None)
    if done.returncode == 2 and 'os error' in words:
        return 2, 'no such file', True
    return done.returncode, reason[1] if reason else words or lines[-1], done.returncode == 0 or done.returncode in (1, 3) and reason is not None


def job_of(case, geometry, dice, output='a.mesh'):
    lines = dice.choice([run for run in case['runs'] if 'job' in run])['job']
    return '\n'.join(['meshr-job 1', f'geometry "{geometry}"', 'unit mm', *lines, f'output {output}', ''])


def run(kind, cases, natives, number, program):
    dice = random.Random(f'{kind} {number}')
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        case = dice.choice(cases)
        source = CORPUS / case['file']
        found = []
        if kind in ('step', 'mesh'):
            file = folder / 'a.step'
            file.write_text(damaged(source.read_text(encoding='latin-1'), ';', dice), encoding='latin-1')
            if kind == 'step':
                found.append(call([program, 'inspect', file], folder))
            else:
                (folder / 'a.job').write_text(job_of(case, file, dice))
                found.append(call([program, 'mesh', folder / 'a.job'], folder))
        elif kind == 'job':
            file = folder / 'a.job'
            file.write_text(damaged(job_of(case, source, dice), '\n', dice), encoding='latin-1')
            found.append(call([program, 'mesh', file], folder))
        else:
            file = folder / 'a.mesh'
            file.write_text(damaged(dice.choice(natives), '\n', dice), encoding='latin-1')
            found.append(call([program, 'check', file], folder))
            found.append(call([program, 'convert', file, folder / 'b.inp'], folder))
        faults = [(code, text) for code, text, is_proper in found if not is_proper]
        kept = file.read_text(encoding='latin-1') if faults or kind != 'native' and found[0][0] == 3 else ''
        return number, case['name'], found, faults, kept


def meshes(cases, program):
    """A few small meshes of different kinds in the native format"""
    texts = []
    for case, elements in zip(cases, ['tet4', 'tet10', 'tri3 line2', 'quad8 line3', 'hex8', 'hex20'] * 40):
        with tempfile.TemporaryDirectory() as folder:
            job = Path(folder) / 'a.job'
            job.write_text(f'meshr-job 1\ngeometry "{CORPUS / case["file"]}"\nunit mm\nsize 1/3\nturn 60\nelements {elements}\noutput a.mesh\n')
            if call([program, 'mesh', job], folder)[0] == 0 and (Path(folder) / 'a.mesh').stat().st_size < 200_000:
                texts.append((Path(folder) / 'a.mesh').read_text())
        if len(texts) >= 24:
            break
    return texts


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--count', type=int, default=2000, help='of each kind')
    parser.add_argument('--seed', type=int, default=1)
    parser.add_argument('--kind', choices=['step', 'mesh', 'job', 'native'], action='append')
    parser.add_argument('--program', type=Path, default=ROOT / 'build' / 'meshr')
    parser.add_argument('--processes', type=int, default=os.cpu_count())
    parser.add_argument('--keep', type=Path, help='a folder for the files that do harm')
    options = parser.parse_args()
    program = options.program.resolve()
    cases = [case for case in json.loads((CORPUS / 'cases.json').read_text()) if not case.get('heavy') and (CORPUS / case['file']).stat().st_size < 200_000]
    order = random.Random(options.seed).sample(cases, len(cases))
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(options.processes) as pool:
        for kind in options.kind or ['step', 'job', 'native', 'mesh']:
            natives = meshes(order, program) if kind == 'native' else []
            count = collections.Counter()
            for number, name, found, faults, kept in pool.map(lambda number: run(kind, cases, natives, number, program), range(options.seed * 10**7, options.seed * 10**7 + options.count)):
                count.update('FAULT' if not is_proper else 'taken' if code == 0 else 'refused by the checker: ' + text if code == 3 else text for code, text, is_proper in found)
                failed += bool(faults)
                for code, text in faults:
                    print(f'FAULT {kind} {number}, from {name}: exit {code}: {text}', flush=True)
                if kept and options.keep:
                    options.keep.mkdir(parents=True, exist_ok=True)
                    (options.keep / f'{kind}_{number}').write_text(kept, encoding='latin-1')
            print(f'{kind}: {options.count} files, ' + ', '.join(f'{text} {times}' for text, times in count.most_common()), flush=True)
    print(f'{failed} failed')
    return failed > 0


if __name__ == '__main__':
    sys.exit(main())
