#!/usr/bin/env bash
# SPRT on GitHub runners: commits `test: <name>` (= <base> + patch + .github/sprt.json) on the
# `sprt` branch, sums the shards' live pair counts, cancels the run once the LLR crosses a
# bound, and saves games + Final Summary under games/sprt. Record the verdict afterwards with
# scripts/sprt_done.sh.
#   scripts/sprt_run.sh <name> <base-sha> <patch-file|-> <games> [tc] [elo0] [elo1]
#   tc: "tc 10+0.1" (default) | "tc 300+0/t3" (delay clocks: /tT s per active timeline,
#       /dD s per action; see src/bin/sprt.rs) | "movetime 100" | "nodes 20000" | "depth 4"
#   Env: SHARDS (default 40), NEW_ARGS / OLD_ARGS (extra engine args, default none),
#        BASE (self | cpp:<engine>, e.g. cpp:zero-capture-check-pw), MIN_GAMES, RUN_ID,
#        OLD_SHA (build the old engine from this commit instead of <base-sha>, e.g. to
#        measure main against an earlier version; use with patch "-"),
#        MAX_MIN (wall-clock cap in minutes, default 20: the run is cancelled then and the
#        result is read from the games played so far),
#        BOOK (openings from this G file of the repo, e.g. data/books/timelines4.g, each
#        played with both colors; default: generated openings),
#        THREADS (search threads of both engines, default 1; a runner then plays nproc/THREADS
#        games at once),
#        PRIOR (continue a test: the earlier run's pentanomial counts "LL,LD,WL+DD,WD,WW", from
#        its summary, are added to the live LLR, so the bounds apply to both runs together, and
#        the combined result is appended to the summary; give the continuation another NAME and
#        SEED_BASE=<SHARDS> so its shards play other opening orders),
#        GH_RETRY_S (how long one GitHub call is retried through network errors, default 1800),
#        TC_NEW (time odds: the new engine's own clock, base+inc seconds, e.g. 80+0.8, with tc
#        a clock tc for the old one; new may equal old: teacher games, docs/design/teacher_games_plan.md),
#        SELFPLAY=1 (self-play data instead of a test: new may equal old, no BOOK, every game
#        gets its own generated opening of BOOK_PLIES actions (default 10) within BOOK_MARGIN internal
#        units of the best (default 1200), and fixed-node searches get +-15% jitter; set MIN_GAMES to the
#        game count so the LLR never stops it; SEED_BASE offsets the shards' seeds so another
#        self-play run gets other openings).
#   Network trouble never stops it: every gh call has a timeout and is retried, a run whose
#   status cannot be read is waited on (or past the time cap cancelled when GitHub answers
#   again), and the shard download retries until the artifacts come.
set -euo pipefail
NAME=$1 BASE_SHA=$2 PATCH=$3 GAMES=$4 TC=${5:-tc 10+0.1} E0=${6:-0} E1=${7:-5}
R=${ROOT:-$(git rev-parse --show-toplevel)}; W="$R/../5d-sprt-branch"
[ "$PATCH" = "-" ] || PATCH=$(realpath "$PATCH")
mkdir -p "$R/games/sprt"
# A git network call, retried for 15 minutes.
net() { for _ in $(seq 60); do "$@" && return; sleep 15; done; return 1; }
# A gh call retried (60 s timeout each, a hung TLS handshake included) for up to GH_RETRY_S.
ghr() {
  local o end=$(( $(date +%s) + ${GH_RETRY_S:-1800} )) n=0
  while :; do
    o=$(timeout -k 10 60 "$@") && { echo "$o"; return 0; }
    n=$((n + 1))
    (( n == 1 || n % 10 == 0 )) && echo "$(date +%H:%M:%S) GitHub call failed ($n): $*; retrying" >&2
    [ "$(date +%s)" -ge "$end" ] && return 1
    sleep 15
  done
}
REPO=$(ghr gh repo view --json nameWithOwner -q .nameWithOwner)
if [ -n "${RUN_ID:-}" ]; then
  ID=$RUN_ID; SHA=$(ghr gh run view "$ID" --json headSha -q .headSha)
else
  net git -C "$R" fetch -q origin
  if [ ! -d "$W" ]; then
    if git -C "$R" ls-remote --exit-code --heads origin sprt > /dev/null; then
      git -C "$R" worktree add -q -B sprt "$W" origin/sprt
    else
      git -C "$R" worktree add -q -b sprt "$W" "$BASE_SHA"
    fi
  fi
  cd "$W"
  ! git rev-parse -q --verify origin/sprt > /dev/null || git reset -q --hard origin/sprt
  git merge -q --no-edit -m "merge main into sprt" "$BASE_SHA"
  if ! git diff --quiet "$BASE_SHA" HEAD -- . ':!.github/sprt.json'; then
    echo "sprt branch differs from $BASE_SHA outside .github/sprt.json; record or revert the last test first" >&2
    exit 1
  fi
  [ "$PATCH" = "-" ] || git apply "$PATCH"
# Without a book every shard generates its own openings and they repeat a few of them hundreds of
# times: only for self-play data.
if [ -n "${SELFPLAY:-}" ]; then BK=""; else BK="${BOOK:-data/books/mixed.g}"; fi
  jq -n --arg n "$NAME" --arg o "${OLD_SHA:-$BASE_SHA}" --arg tc "$TC" --argjson g "$GAMES" \
        --argjson e0 "$E0" --argjson e1 "$E1" --argjson sh "${SHARDS:-40}" \
        --arg na "${NEW_ARGS:-}" --arg oa "${OLD_ARGS:-}" --arg b "${BASE:-self}" --arg bk "$BK" --argjson ms "$(( ${MAX_MIN:-20} * 60 - 360 ))" --argjson th "${THREADS:-1}"         --argjson sp "$([ -n "${SELFPLAY:-}" ] && echo true || echo false)" --argjson bp "${BOOK_PLIES:-10}" --argjson bm "${BOOK_MARGIN:-1200}" --argjson sb "${SEED_BASE:-0}" --arg tcn "${TC_NEW:-}" \
        '{name:$n, old:$o, games:$g, shards:$sh, tc:$tc, elo0:$e0, elo1:$e1, new_args:$na, old_args:$oa, base:$b, book:$bk, max_seconds:$ms, threads:$th, selfplay:$sp, book_plies:$bp, book_margin:$bm, seed_base:$sb, tc_new:$tcn}' \
        > .github/sprt.json
  git add -A && git commit -q -m "test: $NAME"
  SHA=$(git rev-parse HEAD)
  for try in 1 2 3 4 5; do git push -q origin sprt && break; [ $try = 5 ] && exit 1; sleep 10; done
  ID=""
  for _ in $(seq 60); do
    ID=$(timeout 60 gh run list --branch sprt --limit 10 --json databaseId,headSha,workflowName \
         -q ".[] | select(.headSha==\"$SHA\" and .workflowName==\"SPRT remote\") | .databaseId" | head -1) || true
    [ -n "$ID" ] && break; sleep 5
  done
fi
echo "run $ID  https://github.com/$REPO/actions/runs/$ID"
STALL_S=1200
declare -A LAST_SEEN LAST_CHANGE
# The run's status, or "unknown" after 2 min without GitHub (the loop goes on and keeps
# checking the time cap).
run_status() { GH_RETRY_S=120 ghr gh api "repos/$REPO/actions/runs/$ID" -q .status || echo unknown; }
# Cancel the run (a completed run needs none) and wait up to 5 min for it to stop; the shard
# download that follows works either way.
cancel_and_wait() {
  local end=$(( $(date +%s) + 300 )) st
  # Sent once, not through ghr: GitHub refuses to cancel a run that already finished, and ghr
  # would retry that refusal for GH_RETRY_S (30 min) before the shards were downloaded.
  timeout -k 10 60 gh api -X POST "repos/$REPO/actions/runs/$ID/cancel" > /dev/null 2>&1 || true
  until st=$(run_status); [ "$st" = completed ] || [ "$(date +%s)" -ge "$end" ]; do sleep 10; done
}
tick=0
T0=$(date +%s)
while :; do
  [ "$(run_status)" = completed ] && break
  # Wall-clock cap (MAX_MIN, default 20): cancel and use the games played so far.
  if [ $(( $(date +%s) - T0 )) -ge $(( ${MAX_MIN:-20} * 60 )) ]; then
    echo "time cap of ${MAX_MIN:-20} min reached: run cancelled, result from the games so far"
    cancel_and_wait; break
  fi
  if (( tick % 6 == 0 )); then
    LINES=$(gh api "repos/$REPO/commits/$SHA/status?per_page=100" \
      -q '[.statuses[] | select(.context | startswith("sprt/shard-"))] | group_by(.context)
          | map(max_by(.updated_at)) | .[] | "\(.context)|\(.state)|\(.description)"' 2> /dev/null || true)
    SUM=$(awk -F'|' -v prior="${PRIOR:-0,0,0,0,0}" 'BEGIN { split(prior, s, ",") } NF == 3 { split($3, c, ","); for (i = 1; i <= 5; i++) s[i] += c[i] }
          END { printf "%d,%d,%d,%d,%d", s[1], s[2], s[3], s[4], s[5] }' <<< "$LINES")
    OUT=$(python "$R/scripts/sprt_merge.py" --from-counts "$SUM" --elo0 "$E0" --elo1 "$E1")
    echo "$(date +%H:%M:%S) $(tr '\n' ' ' <<< "$OUT")"
    NOW=$(date +%s); STUCK=""
    while IFS='|' read -r CTX STATE DESC; do
      [ -n "$CTX" ] || continue
      if [ "${LAST_SEEN[$CTX]:-}" != "$DESC" ]; then LAST_SEEN[$CTX]=$DESC; LAST_CHANGE[$CTX]=$NOW; fi
      if [ "$STATE" = pending ] && [ $(( NOW - ${LAST_CHANGE[$CTX]} )) -ge $STALL_S ]; then STUCK="$STUCK $CTX"; fi
    done <<< "$LINES"
    # A self-play run keeps going: one hung shard costs only its own games.
    if [ -n "$STUCK" ] && [ -z "${SELFPLAY:-}" ]; then
      echo "stalled for $((STALL_S / 60)) min:$STUCK; cancelling"
      cancel_and_wait; break
    fi
    if grep -q '^stop=true' <<< "$OUT" && [ "$(sed -n 's/^pairs=//p' <<< "$OUT")" -ge $(( ${MIN_GAMES:-0} / 2 )) ]; then
      echo "LLR bound crossed ($(grep '^llr=' <<< "$OUT")): run cancelled"
      cancel_and_wait; break
    fi
  fi
  tick=$((tick + 1)); sleep 10
done
# A run whose setup failed (build error, null test, bad config) played no games: stop here
# instead of waiting for shard artifacts that will never exist.
SETUP=$(ghr gh api "repos/$REPO/actions/runs/$ID/jobs?per_page=100" -q '[.jobs[] | select(.name | startswith("play") | not)] | map(.conclusion) | join(",")') || SETUP=""
if grep -qE 'failure|timed_out|startup_failure' <<< "$SETUP"; then
  echo "ERROR: run $ID setup failed ($SETUP):" >&2
  gh run view "$ID" --log-failed 2> /dev/null | grep -E '##\[error\]' | head -5 >&2
  exit 2
fi
T="$R/games/sprt/.remote_${NAME}_$$"; rm -rf "$T"
tries=0
until timeout -k 10 600 gh run download "$ID" -p "shard-*" -D "$T"; do
  rm -rf "$T"; tries=$((tries + 1))
  if [ $tries -ge 60 ]; then
    echo "ERROR: no shard artifacts for run $ID after $tries attempts" >&2
    exit 2
  fi
  echo "shard download failed; retrying in 30s" >&2; sleep 30
done
python "$R/scripts/sprt_merge.py" --label "$NAME" --old "${OLD_SHA:-$BASE_SHA}" --elo0 "$E0" --elo1 "$E1" \
  --out "$R/games/sprt/games_${NAME}.jsonl" "$T"/shard-*/shard_*.jsonl \
  | tee "$R/games/sprt/summary_${NAME}.txt"
rm -rf "$T"
# A continued test: its pairs and the earlier run's together.
if [ -n "${PRIOR:-}" ]; then
  NEWC=$(sed -n 's/^Pentanomial [^:]*: \[\(.*\)\]$/\1/p' "$R/games/sprt/summary_${NAME}.txt" | tr -d ' ')
  COMB=$(awk -F, -v p="$PRIOR" '{ split(p, q, ","); printf "%d,%d,%d,%d,%d", $1 + q[1], $2 + q[2], $3 + q[3], $4 + q[4], $5 + q[5] }' <<< "$NEWC")
  { echo "==== Combined with the earlier run (pentanomial $PRIOR) ===="
    python "$R/scripts/sprt_merge.py" --from-counts "$COMB" --elo0 "$E0" --elo1 "$E1"; } \
    | tee -a "$R/games/sprt/summary_${NAME}.txt"
fi
