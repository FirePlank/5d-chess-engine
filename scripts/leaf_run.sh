#!/usr/bin/env bash
# Training positions from inside searches, on GitHub runners: `ktools leafgen` on every shard of
# <games.jsonl> (one search per game, the quiet positions its quiescence evaluated labelled by their
# own searches), pushed as `relabel: <name>` on the `relabel` branch; the shards' nnuedata records
# land in games/leaf/<name>/leaf_<k>.*
#   scripts/leaf_run.sh <name> <games.jsonl> <shards> <leaves> <nodes> <label nodes> [max_seconds]
#   Env: ALL=1 (positions with captures pending too), LEAF_PATCH (the leafgen tool patch),
#   BASE (the engine: a commit, to visit the positions of an earlier run again)
set -euo pipefail
NAME=$1 GAMES=$(realpath "$2") SHARDS=$3 ARGS="$4 $5 $6" MAXS=${7:-2400}
R=${ROOT:-$(git rev-parse --show-toplevel)}; W="$R/../5d-relabel-branch"; P=$(realpath "${LEAF_PATCH:-$R/scripts/nnue/leafgen.patch}")
ghr() { local o end=$(( $(date +%s) + 1800 )); while :; do o=$(timeout 600 "$@") && { echo "$o"; return 0; }; [ "$(date +%s)" -ge "$end" ] && return 1; sleep 15; done; }
git -C "$R" fetch -q origin
cd "$W"
git reset -q --hard origin/relabel
git merge -q --no-edit -X theirs -m "merge main into relabel" origin/main
git checkout -q "${BASE:-origin/main}" -- src Cargo.toml Cargo.lock data
git checkout -q origin/main -- .github/workflows/relabel.yml
git apply --whitespace=nowarn "$P"
mkdir -p "relabel/$NAME"
python - "$GAMES" "relabel/$NAME" "$SHARDS" <<'EOF'
import gzip, sys
src, out, n = sys.argv[1], sys.argv[2], int(sys.argv[3])
fs = [gzip.open(f'{out}/shard_{k + 1}.jsonl.gz', 'wt', encoding='utf8') for k in range(n)]
for i, line in enumerate(open(src, encoding='utf8')):
    fs[i % n].write(line)
for f in fs:
    f.close()
EOF
python - "$ARGS" "${ALL:+LEAF_ALL=1 }${LEAF_TL:+LEAF_TL=$LEAF_TL }" <<'EOF'
import sys
p = '.github/workflows/relabel.yml'
s = open(p, encoding='utf8').read()
i, j = s.index('          ./bins/ktools labelrun'), s.index('      - if: always()')
s = s[:i] + f'          {sys.argv[2]}LEAF_SECONDS="${{{{ needs.setup.outputs.max_seconds }}}}" ./bins/ktools leafgen leaf_${{{{ matrix.shard }}}} 100000000 {sys.argv[1]} picks.jsonl\n\n' + s[j:]
s = s.replace('path: label_${{ matrix.shard }}.tsv', 'path: leaf_${{ matrix.shard }}.*')
open(p, 'w', encoding='utf8', newline='\n').write(s)
EOF
printf '{"name": "%s", "shards": %s, "nodes": 0, "max_seconds": %s}\n' "$NAME" "$SHARDS" "$MAXS" > .github/relabel.json
# (An antivirus scan can hold a new object file for a moment.)
for try in 1 2 3 4 5; do git add -A src Cargo.toml Cargo.lock data .github "relabel/$NAME" && break; [ $try = 5 ] && exit 1; sleep 3; done
git commit -q -m "relabel: $NAME"
SHA=$(git rev-parse HEAD)
[ -z "${DRY:-}" ] || { git show --stat HEAD | tail -5; sed -n '/Label shard/,$p' .github/workflows/relabel.yml; exit 0; }
ghr git push -q origin relabel
REPO=$(ghr gh repo view --json nameWithOwner -q .nameWithOwner); ID=""
while [ -z "$ID" ]; do sleep 15; ID=$(ghr gh run list -R "$REPO" -w Relabel --json databaseId,headSha -q ".[] | select(.headSha == \"$SHA\") | .databaseId" | head -1); done
echo "run $ID  https://github.com/$REPO/actions/runs/$ID"
while [ "$(ghr gh run view "$ID" -R "$REPO" --json status -q .status || echo unknown)" != completed ]; do sleep 45; done
D="$R/games/leaf/$NAME"; mkdir -p "$D"
# One shard per download, each try into a fresh folder: gh never finishes a half-filled one.
get() {
  local t i; [ -s "$D/leaf_$1.rec" ] && return 0
  for i in $(seq 20); do
    t=$(mktemp -d "$D/dl.XXXX")
    timeout 300 gh run download "$ID" -R "$REPO" -D "$t" -n "label-$1" >/dev/null 2>&1 && mv "$t"/leaf_*.* "$D"/ && rmdir "$t" && return 0
    rm -f "$t"/leaf_*; rmdir "$t"; sleep 10
  done
  echo "shard $1 did not download"
}
for k in $(seq "$SHARDS"); do get "$k" & [ $((k % 8)) = 0 ] && wait; done; wait
echo "$(( $(cat "$D"/*.rec | wc -c) / 360 )) records in $D"
