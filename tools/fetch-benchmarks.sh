#!/bin/bash
# Fetches the test sets of docs/PLAN-2.md for use on this machine. Never commit any of it.
#
#   tools/fetch-benchmarks.sh [FOLDER]     /opt/meshr-data unless told otherwise
#
# Safe to run again: what is there stays. docs/BENCHMARKS.md has the licences.
set -euo pipefail

folder="${1:-/opt/meshr-data}"
here="$(cd "$(dirname "$0")/.." && pwd)"
case "$folder/" in "$here"/*) echo "the folder can't be in the repository" >&2; exit 2 ;; esac
mkdir -p "$folder"
cd "$folder"

# NAME URL COMMIT
clone() {
    [ -d "$1" ] && return
    echo "fetching $1"
    git init -q "$1.part"
    git -C "$1.part" fetch -q --depth 1 "$2" "$3"
    GIT_LFS_SKIP_SMUDGE=1 git -C "$1.part" checkout -q FETCH_HEAD
    mv "$1.part" "$1"
}
clone step-conformance https://github.com/dan335/step-conformance 3f6d18bc32aa636210e1fd6b1081dfe1ebe3e869
clone mambo https://gitlab.com/franck.ledoux/mambo.git a437de186c6c8176bf46aed287608eb7790127d3

if [ ! -d nist ]; then
    echo "fetching nist"
    rm -rf nist.part
    mkdir nist.part
    curl -fsSL --retry 4 -o nist.part/files.zip https://www.nist.gov/document/nist-pmi-step-files
    echo "8fa78429e6d8d9b0d7681d223b6aa9ec98c3772185c55b1a0e3679b21c181911  nist.part/files.zip" | sha256sum -c - >/dev/null
    unzip -q nist.part/files.zip -d nist.part
    mv nist.part nist
fi

# HexMe: the CAD models of Beaufort and others, "Hex me if you can", Computer Graphics Forum 41(5), 2022. 40 of the 63 are STEP files. The others are descriptions for
# Gmsh or files of its CAD kernel, and Gmsh writes them as STEP. Each model has a licence of its own, which its file in `meta` names.
clone hexme https://github.com/cgg-bern/hex-me-if-you-can 8f00f02579037cc893042f2ee2c910b20e3fb1b0
if [ ! -d hexme/step ]; then
    echo "writing HexMe as STEP"
    ! grep -liE "system|include|merge|save" hexme/original/*.geo || { echo "a description would do more than describe a shape" >&2; exit 2; }
    rm -rf hexme/step.part
    mkdir hexme/step.part
    for file in hexme/original/*; do
        name="$(basename "$file")"
        case "$name" in
        *.step | *.stp) cp "$file" "hexme/step.part/${name%.*}.step" ;;
        *) (cd hexme/step.part && gmsh "../original/$name" -0 -o "${name%.*}.step" -v 1 >/dev/null) ;;
        esac
    done
    mv hexme/step.part hexme/step
fi

{
    find step-conformance/corpus nist -iname "*.st*p" -type f
    find mambo/models hexme/step -iname "*.st*p" -type f
} | LC_ALL=C sort >list.txt
echo "$(wc -l <list.txt) STEP files are listed in $folder/list.txt"
