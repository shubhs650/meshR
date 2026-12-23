#!/bin/bash
# Installs the pinned Rattle toolchain and Bazelisk, and compiles the standard library's interfaces.
# Safe to run again: each step is skipped if its result is already there.
#
#   tools/setup.sh              what every build needs (under a minute)
#   tools/setup.sh --proofs     also checks the library's proofs, which proved builds need (several minutes)
#   tools/setup.sh --outside    also installs CalculiX and VTK, which only tests use (under a minute)
#
# RATTLE_HOME moves the toolchain. It can't be under /tmp, which Bazel hides from what it runs.
set -euo pipefail

home="${RATTLE_HOME:-/opt/rattle-toolchain}"
url="https://github.com/Decryptu/rattle-prebuilt/releases/latest/download/rattle-bootstrapped.tar.zst"
sum="90d6f508b55c08c34d7ed2f948891975eb593b5cfc6d047a7a9200d4191fb03c"
crates="core os access heap global alloc std"
here="$(cd "$(dirname "$0")/.." && pwd)"

need() { command -v "$1" >/dev/null || { echo "installing $1"; apt-get install -y "$2" >/dev/null || { apt-get update >/dev/null && apt-get install -y "$2" >/dev/null; }; }; }
need zstd zstd
need gcc gcc

if [ ! -x "$home/rattle/rattle/build/rattle" ]; then
    mkdir -p "$home"
    archive="$home/rattle-bootstrapped.tar.zst"
    curl -fL --retry 4 -o "$archive" "$url"
    echo "$sum  $archive" | sha256sum -c -
    tar --zstd -xf "$archive" -C "$home"
    rm "$archive"
fi

if ! command -v bazel >/dev/null; then
    curl -fL --retry 4 -o /usr/local/bin/bazel https://github.com/bazelbuild/bazelisk/releases/latest/download/bazelisk-linux-amd64
    chmod +x /usr/local/bin/bazel
fi

# The cache lets every checkout on this machine share the library's proofs.
{
    echo "common --disk_cache=$home/bazel-cache"
    [ "$home" = /opt/rattle-toolchain ] || echo "common --override_module=rattle=$home/rattle/rattle"
} >"$here/user.bazelrc"

# `rattle build` links these files, which lie beside each other. They come from our own module, so
# that a proved build later reuses the same actions.
if [ ! -f "$home/lib/std/std.rts" ]; then
    cd "$here"
    targets=""
    for crate in $crates; do targets="$targets @rattle//library/$crate"; done
    bazel build --output_groups=code $targets
    for crate in $crates; do
        mkdir -p "$home/lib/$crate"
        cp -Lf "bazel-bin/external/rattle+/library/$crate/$crate".{rti,rtc,rtb,rtg,rto,rts} "$home/lib/$crate/"
        chmod u+w "$home/lib/$crate/"*
    done
fi

for wish in "$@"; do
    case "$wish" in
    --proofs)
        cd "$here"
        time bazel build @rattle//library/std ;;
    --outside)
        need ccx calculix-ccx
        python3 -m venv "$home/outside"
        "$home/outside/bin/pip" install --quiet --disable-pip-version-check vtk==9.7.3 ;;
    *) echo "no option $wish" >&2; exit 2 ;;
    esac
done
echo "ready: $home"
