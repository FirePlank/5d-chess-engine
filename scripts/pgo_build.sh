#!/usr/bin/env bash
# Profile-guided release build of a binary (default ktools): same code, same search (identical
# abbench oracle), about 9% more nodes per second (2026-12-21, tl_many, pinned interleaved pairs).
#   scripts/pgo_build.sh [bin=ktools]   -> target/pgo/release/<bin>.exe
# Needs llvm-profdata (`rustup component add llvm-tools`, any toolchain with the same LLVM major).
# The training run is abbench on the many-timeline and one-timeline benches at a node cap.
set -eu
bin=${1:-ktools}
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
data="$root/target/pgo-data"
mkdir -p "$data"
rm -f "$data"/*.profraw "$data"/merged.profdata
win() { command -v cygpath >/dev/null && cygpath -m "$1" || echo "$1"; }
profdata=$(ls "$(rustc --print sysroot)"/lib/rustlib/*/bin/llvm-profdata* 2>/dev/null | head -1 || true)
[[ -z "$profdata" ]] && profdata=$(ls ~/.rustup/toolchains/*/lib/rustlib/*/bin/llvm-profdata* 2>/dev/null | head -1 || true)
[[ -z "$profdata" ]] && { echo "llvm-profdata not found: rustup component add llvm-tools"; exit 1; }
RUSTFLAGS="-C target-cpu=native -Cprofile-generate=$(win "$data")" cargo build --release --bin ktools --target-dir target/pgo-gen
for f in games/tl_many.g games/mid42.g data/bench_timeline.g data/bench_ab.g; do
  [[ -f "$f" ]] && AB_NODES=8000 target/pgo-gen/release/ktools abbench "$f" 48 | tail -1
done
"$profdata" merge -o "$data/merged.profdata" "$data"/*.profraw
RUSTFLAGS="-C target-cpu=native -Cprofile-use=$(win "$data/merged.profdata")" cargo build --release --bin "$bin" --target-dir target/pgo
echo "built target/pgo/release/$bin"
