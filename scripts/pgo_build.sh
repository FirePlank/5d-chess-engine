#!/usr/bin/env bash
# Profile-guided release build of a binary (default ktools): same code, same search (identical
# abbench oracle), about 9% more nodes per second (2026-12-21: 1.089 median on tl_many locally,
# and 1.089 on data/pgo_train.g with release.yml's x86-64-v3 flags, pinned interleaved pairs).
#   scripts/pgo_build.sh [bin=ktools]   -> target/pgo/[<target>/]release/<bin>[.exe]
# Environment: PGO_CPU (target-cpu, default native), PGO_TARGET (a --target triple, default the
# host), PGO_FEATURES (cargo features, e.g. variants). release.yml builds kairos this way.
# Needs llvm-profdata (`rustup component add llvm-tools`). The training run is ktools abbench on
# data/pgo_train.g (games/tl_many.g + games/mid42.g) and the two bench files at a node cap; the
# engine library is shared, so a profile trained by ktools applies to kairos.
set -euo pipefail
bin=${1:-ktools}
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cpu=${PGO_CPU:-native}
args=(--release --locked)
[[ -n "${PGO_FEATURES:-}" ]] && args+=(--features "$PGO_FEATURES")
sub=release
if [[ -n "${PGO_TARGET:-}" ]]; then args+=(--target "$PGO_TARGET"); sub="$PGO_TARGET/release"; fi
data="$root/target/pgo-data"
mkdir -p "$data"
rm -f "$data"/*.profraw "$data"/merged.profdata
win() { command -v cygpath >/dev/null && cygpath -m "$1" || echo "$1"; }
profdata=$(ls "$(rustc --print sysroot)"/lib/rustlib/*/bin/llvm-profdata* 2>/dev/null | head -1 || true)
[[ -z "$profdata" ]] && profdata=$(ls ~/.rustup/toolchains/*/lib/rustlib/*/bin/llvm-profdata* 2>/dev/null | head -1 || true)
[[ -z "$profdata" ]] && { echo "llvm-profdata not found: rustup component add llvm-tools"; exit 1; }
RUSTFLAGS="-C target-cpu=$cpu -Cprofile-generate=$(win "$data")" cargo build "${args[@]}" --bin ktools --target-dir target/pgo-gen
# The build scripts' own instrumented runs leave profiles too: only the training run's count.
rm -f "$data"/*.profraw
for f in data/pgo_train.g data/bench_timeline.g data/bench_ab.g; do
  AB_NODES=8000 "target/pgo-gen/$sub/ktools" abbench "$f" 48 | tail -1
done
ls "$data"/*.profraw >/dev/null
"$profdata" merge -o "$data/merged.profdata" "$data"/*.profraw
RUSTFLAGS="-C target-cpu=$cpu -Cprofile-use=$(win "$data/merged.profdata")" cargo build "${args[@]}" --bin "$bin" --target-dir target/pgo
echo "built target/pgo/$sub/$bin"
