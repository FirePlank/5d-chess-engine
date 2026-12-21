#!/usr/bin/env bash
# Label intuition-network picks on GitHub runners: builds an `intlabel: <name>` commit (this
# checkout's HEAD tree + the workflow + the picks split into shards) without touching the
# working tree, pushes it to the `intlabel` branch, waits for the run and downloads the shards'
# rows into games/int/labels_<name>/ (row index = line of the shard, see shard_map in train).
#   scripts/intuition/label_run.sh <name> <picks.jsonl> <shards> <budget m,top,deep,pos> [max_seconds]
set -euo pipefail
NAME=$1 PICKS=$(realpath "$2") SHARDS=$3 BUDGET=$4 MAXS=${5:-18600}
R=$(git rev-parse --show-toplevel); cd "$R"
ghr() {
  local o end=$(( $(date +%s) + 1800 ))
  while :; do
    o=$(timeout 60 "$@") && { echo "$o"; return 0; }
    [ "$(date +%s)" -ge "$end" ] && return 1; sleep 15
  done
}
TMP=$(mktemp -d "$R/games/int/tmp_XXXX")
mkdir -p "$TMP/intlabel/$NAME"
# Line i of the picks goes to shard (i % SHARDS) + 1.
python - "$PICKS" "$TMP/intlabel/$NAME" "$SHARDS" <<'PY'
import gzip, sys
picks, out, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
fs = [gzip.open(f'{out}/shard_{k + 1}.jsonl.gz', 'wt', encoding='utf8') for k in range(n)]
for i, line in enumerate(open(picks, encoding='utf8')):
    fs[i % n].write(line)
for f in fs:
    f.close()
PY
printf '{"name": "%s", "shards": %s, "budget": "%s", "max_seconds": %s}\n' "$NAME" "$SHARDS" "$BUDGET" "$MAXS" > "$TMP/intlabel.json"
export GIT_INDEX_FILE="$TMP/index"
git read-tree HEAD
git update-index --add --cacheinfo 100644,"$(git hash-object -w .github/workflows/intlabel.yml)",.github/workflows/intlabel.yml
git update-index --add --cacheinfo 100644,"$(git hash-object -w "$TMP/intlabel.json")",.github/intlabel.json
for k in $(seq "$SHARDS"); do
  git update-index --add --cacheinfo 100644,"$(git hash-object -w "$TMP/intlabel/$NAME/shard_$k.jsonl.gz")","intlabel/$NAME/shard_$k.jsonl.gz"
done
TREE=$(git write-tree); unset GIT_INDEX_FILE
SHA=$(git commit-tree "$TREE" -p HEAD -m "intlabel: $NAME")
ghr git push -q -f origin "$SHA:refs/heads/intlabel"
REPO=$(ghr gh repo view --json nameWithOwner -q .nameWithOwner)
ID=""
while [ -z "$ID" ]; do
  sleep 20
  ID=$(ghr gh run list -R "$REPO" -w "Intuition labels" --json databaseId,headSha -q ".[] | select(.headSha == \"$SHA\") | .databaseId" | head -1)
done
echo "run $ID  https://github.com/$REPO/actions/runs/$ID"
while :; do
  st=$(ghr gh run view "$ID" -R "$REPO" --json status -q .status || echo unknown)
  [ "$st" = completed ] && break
  sleep 120
done
D="$R/games/int/labels_$NAME"
mkdir -p "$D"
# Shard by shard: a failed download leaves no half-extracted shard behind to block the retry.
for try in $(seq 20); do
  miss=0
  for k in $(seq "$SHARDS"); do
    [ -s "$D/int-$k/int_$k.tsv" ] && continue
    mkdir -p "$D/int-$k"; rm -f "$D/int-$k/int_$k.tsv"
    timeout 300 gh run download "$ID" -R "$REPO" -n "int-$k" -D "$D/int-$k" > /dev/null 2>&1 || miss=1
  done
  [ $miss = 0 ] && break; sleep 30
done
cp "$PICKS" "$D/picks.jsonl"
echo "$SHARDS" > "$D/shards"
rm "$TMP/intlabel/$NAME/"*.gz "$TMP/intlabel.json" "$TMP/index"; rmdir "$TMP/intlabel/$NAME" "$TMP/intlabel" "$TMP"
echo "labels -> $D ($(cat "$D"/int-*/*.tsv | wc -l) rows)"
