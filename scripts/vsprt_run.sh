#!/usr/bin/env bash
# SPRT of the rule-variant search on GitHub runners (.github/workflows/vsprt-remote.yml):
# commits `test: <name>` (= <base> + patch + .github/vsprt.json) on the `vsprt` branch, sums the
# shards' live pair counts, stops the run at the merge rule's point or the time cap, and saves
# games + Final Summary (with per-variant Elo) under games/vsprt.
#   scripts/vsprt_run.sh <name> <base-sha> <patch-file|-> <pairs> [movetime-ms] [elo0] [elo1]
#   Env: SHARDS (default 40), VARIANTS (default atomic,duck,hex; ffa,teams: 4-player), MAX_MIN (default 20), VOPEN
#        (random opening turns, default 2), SEED_BASE, OLD_SHA (old engine from this commit),
#        RUN_ID (re-attach to a run), STOP_LLR=1 (stop at the LLR bounds instead of the
#        "Elo minus error above 0" merge rule).
set -euo pipefail
NAME=$1 BASE_SHA=$2 PATCH=$3 PAIRS=$4 MT=${5:-100} E0=${6:-0} E1=${7:-5}
R=$(git rev-parse --show-toplevel)
# The vsprt branch's worktree wherever it is checked out (else one beside the repo).
W=$(git -C "$R" worktree list --porcelain | awk '/^worktree /{w=substr($0,10)} $0=="branch refs/heads/vsprt"{print w; exit}')
[ -n "$W" ] || W="$R/../5d-vsprt-branch"
[ "$PATCH" = "-" ] || PATCH=$(realpath "$PATCH")
mkdir -p "$R/games/vsprt"
ghr() {
  local o end=$(( $(date +%s) + ${GH_RETRY_S:-1800} ))
  while :; do
    o=$(timeout -k 10 60 "$@") && { echo "$o"; return 0; }
    [ "$(date +%s)" -ge "$end" ] && return 1
    sleep 15
  done
}
REPO=$(ghr gh repo view --json nameWithOwner -q .nameWithOwner)
if [ -n "${RUN_ID:-}" ]; then
  ID=$RUN_ID; SHA=$(ghr gh run view "$ID" --json headSha -q .headSha)
else
  git -C "$R" fetch -q origin
  if [ ! -d "$W" ]; then
    if git -C "$R" ls-remote --exit-code --heads origin vsprt > /dev/null; then
      git -C "$R" worktree add -q -B vsprt "$W" origin/vsprt
    else
      git -C "$R" worktree add -q -B vsprt "$W" "$BASE_SHA"
    fi
  fi
  cd "$W"
  git ls-remote --exit-code --heads origin vsprt > /dev/null && git reset -q --hard origin/vsprt
  # Each test starts from its base exactly (the branch's history is only a log of tests).
  git read-tree -u --reset "$BASE_SHA"
  [ "$PATCH" = "-" ] || git apply --index "$PATCH"
  jq -n --arg n "$NAME" --arg o "${OLD_SHA:-$BASE_SHA}" --argjson p "$PAIRS" --argjson sh "${SHARDS:-40}" \
        --argjson mt "$MT" --arg v "${VARIANTS:-atomic,duck,hex}" --argjson ms "$(( ${MAX_MIN:-20} * 60 - 420 ))" \
        --argjson sb "${SEED_BASE:-0}" --argjson vo "${VOPEN:-2}" \
        '{name:$n, old:$o, pairs:$p, shards:$sh, movetime:$mt, variants:$v, max_seconds:$ms, seed_base:$sb, vopen:$vo}' > .github/vsprt.json
  git add -A && git commit -q --allow-empty -m "test: $NAME"
  SHA=$(git rev-parse HEAD)
  for try in 1 2 3 4 5; do git push -q -f origin vsprt && break; [ $try = 5 ] && exit 1; sleep 10; done
  ID=""
  for _ in $(seq 60); do
    ID=$(gh run list --branch vsprt --limit 10 --json databaseId,headSha,workflowName \
         -q ".[] | select(.headSha==\"$SHA\" and .workflowName==\"VSPRT remote\") | .databaseId" | head -1)
    [ -n "$ID" ] && break; sleep 5
  done
fi
echo "run $ID  https://github.com/$REPO/actions/runs/$ID"
run_status() { GH_RETRY_S=120 ghr gh api "repos/$REPO/actions/runs/$ID" -q .status || echo unknown; }
cancel_and_wait() {
  local end=$(( $(date +%s) + 300 ))
  timeout -k 10 60 gh api -X POST "repos/$REPO/actions/runs/$ID/cancel" > /dev/null 2>&1 || true
  until [ "$(run_status)" = completed ] || [ "$(date +%s)" -ge "$end" ]; do sleep 10; done
}
T0=$(date +%s); tick=0
while :; do
  [ "$(run_status)" = completed ] && break
  if [ $(( $(date +%s) - T0 )) -ge $(( ${MAX_MIN:-20} * 60 )) ]; then
    echo "time cap of ${MAX_MIN:-20} min reached: run cancelled"; cancel_and_wait; break
  fi
  if (( tick % 6 == 0 )); then
    SUM=$(gh api "repos/$REPO/commits/$SHA/status?per_page=100" \
      -q '[.statuses[] | select(.context | startswith("vsprt/shard-"))] | group_by(.context) | map(max_by(.updated_at)) | .[] | .description' 2> /dev/null \
      | awk -F, '{ for (i = 1; i <= 5; i++) s[i] += $i } END { printf "%d,%d,%d,%d,%d", s[1], s[2], s[3], s[4], s[5] }' || echo 0,0,0,0,0)
    OUT=$(python "$R/scripts/sprt_merge.py" --from-counts "$SUM" --elo0 "$E0" --elo1 "$E1")
    echo "$(date +%H:%M:%S) $(tr '\n' ' ' <<< "$OUT")"
    if [ -n "${STOP_LLR:-}" ]; then
      grep -q '^stop=true' <<< "$OUT" && { echo "LLR bound crossed: run cancelled"; cancel_and_wait; break; }
    fi
  fi
  tick=$((tick + 1)); sleep 10
done
SETUP=$(ghr gh api "repos/$REPO/actions/runs/$ID/jobs?per_page=100" -q '[.jobs[] | select(.name | startswith("play") | not)] | map(.conclusion) | join(",")') || SETUP=""
if grep -qE 'failure|timed_out|startup_failure' <<< "$SETUP"; then
  echo "ERROR: run $ID setup failed ($SETUP)" >&2
  gh run view "$ID" --log-failed 2> /dev/null | grep -E '##\[error\]|error\[' | head -8 >&2
  exit 2
fi
T="$R/games/vsprt/.remote_${NAME}_$$"; rm -rf "$T"
tries=0
until timeout -k 10 600 gh run download "$ID" -p "shard-*" -D "$T"; do
  rm -rf "$T"; tries=$((tries + 1)); [ $tries -ge 40 ] && { echo "ERROR: no shard artifacts" >&2; exit 2; }
  sleep 30
done
S="$R/games/vsprt/summary_${NAME}.txt"
python "$R/scripts/sprt_merge.py" --label "$NAME" --old "${OLD_SHA:-$BASE_SHA}" --elo0 "$E0" --elo1 "$E1" \
  --out "$R/games/vsprt/games_${NAME}.jsonl" "$T"/shard-*/shard_*.jsonl | tee "$S"
# Per variant: each shard's pairs split by their variant.
for v in $(tr ',' ' ' <<< "${VARIANTS:-atomic,duck,hex}"); do
  C=$(for f in "$T"/shard-*/shard_*.jsonl; do grep "\"variant\":\"$v\"" "$f" > "$T/_v.jsonl" || true; python "$R/scripts/sprt_merge.py" --counts "$T/_v.jsonl"; done \
      | awk -F, '{ for (i = 1; i <= 5; i++) s[i] += $i } END { printf "%d,%d,%d,%d,%d", s[1], s[2], s[3], s[4], s[5] }')
  echo "$v: $(python "$R/scripts/sprt_merge.py" --from-counts "$C" | grep '^elo=')" | tee -a "$S"
done
rm -rf "$T"
