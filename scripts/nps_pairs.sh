#!/usr/bin/env bash
# Interleaved NPS pairs for speed-only changes, bounded by wall time.
#   scripts/nps_pairs.sh <base_ktools.exe> <new_ktools.exe> [file.g] [minutes] [nodes]
# Each run is `abbench <file> 99` capped at AB_NODES per position, so a run costs about the same
# whatever the depth would have been. Pairs alternate base/new (order flipped each pair) until the
# next pair would pass the time budget (default 20 minutes). Prints each pair's new/base NPS ratio
# and the median; node counts must match (a mismatch means the change is not speed-only).
set -u
base=$1; new=$2; file=${3:-data/bench_timeline.g}; minutes=${4:-20}; nodes=${5:-60000}
deadline=$(( $(date +%s) + minutes * 60 ))
run() { AB_NODES=$nodes "$1" abbench "$file" 99 2>&1 | tail -1; }
field() { sed -n "s/.*nodes \([0-9]*\) in [0-9.]*s (\([0-9]*\) nps).*/\1 \2/p"; }
ratios=(); pair=0; last=0
while :; do
  now=$(date +%s)
  (( pair > 0 && now + last > deadline )) && break
  t0=$now
  if (( pair % 2 == 0 )); then b=$(run "$base" | field); n=$(run "$new" | field)
  else n=$(run "$new" | field); b=$(run "$base" | field); fi
  last=$(( $(date +%s) - t0 ))
  read bn bnps <<<"$b"; read nn nnps <<<"$n"
  [[ -z "${bnps:-}" || -z "${nnps:-}" ]] && { echo "bench failed: base='$b' new='$n'"; exit 1; }
  [[ "$bn" != "$nn" ]] && echo "WARNING: node counts differ (base $bn, new $nn)"
  r=$(awk -v a="$nnps" -v b="$bnps" 'BEGIN{printf "%.4f", a/b}')
  ratios+=("$r"); pair=$((pair + 1))
  echo "pair $pair: base $bnps nps, new $nnps nps, new/base $r (${last}s)"
done
printf '%s\n' "${ratios[@]}" | sort -n | awk '{a[NR]=$1} END{m=(NR%2)?a[(NR+1)/2]:(a[NR/2]+a[NR/2+1])/2; printf "median new/base %.4f over %d pairs (min %s max %s)\n", m, NR, a[1], a[NR]}'
