"""Site-format puzzles + their mined features -> puzzlegen --enrich input.
    python prep_enrich.py <site.jsonl> <mined features jsonl> <out.jsonl>
The site's solution and per-step keys (trimmed lines) are used, so the continuation starts at the
site's end position."""
import json, sys
site, mined, out = sys.argv[1:4]
feats = {}
for l in open(mined, encoding='utf8'):
    p = json.loads(l)
    feats[p['id']] = p
n = 0
with open(out, 'w', encoding='utf8') as f:
    for l in open(site, encoding='utf8'):
        p = json.loads(l)
        m = feats.get(p['id'])
        if not m:
            continue
        fe = dict(m['features'])
        fe['enriched'] = False
        steps = p['steps']
        keys = [s.get('keys') or [] for s in steps]
        rec = dict(p)
        rec['key_moves'] = keys
        rec['features'] = fe
        rec['plies_site'] = len(p['solution'])
        fe['plies'] = len(p['solution'])
        f.write(json.dumps(rec) + '\n')
        n += 1
print(n, 'records')
