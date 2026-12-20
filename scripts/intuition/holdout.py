"""Held-out labelled positions against the network and cold searches.
  holdout.py make <picks.jsonl> <out.tsv> <rows.tsv>...   intgate input of the held-out labelled positions
  holdout.py score <rows-glob> <held-out.tsv> <tag>=<intgate out>...   top-1 / top-3 against the labels
A move is right when its label is the position's best label (every move of the best action)."""
import glob, json, sys
from collections import defaultdict


def label_rows(paths):
    out = {}
    for p in paths:
        for line in open(p, encoding='utf8'):
            c = line.rstrip('\n').split('\t')
            if len(c) < 9:
                continue
            mv = {}
            for col in c[8:]:
                w = col.split(' ')
                if len(w) >= 5:
                    mv[w[0]] = int(w[1])
            out[c[1]] = mv
    return out


if sys.argv[1] == 'make':
    rows = label_rows(sys.argv[4:])
    n = 0
    with open(sys.argv[3], 'w', encoding='utf8', newline='\n') as o:
        for line in open(sys.argv[2], encoding='utf8'):
            j = json.loads(line)
            if j['split'] == 'train' or j['id'] not in rows or len(rows[j['id']]) < 2:
                continue
            tag = ('S' if j['swing'] > 0 else '-') + j['split'][0]
            o.write(f"{j['id']}\t{tag}\tG 1 {j['position']} moves {j['moves']}\n")
            n += 1
    print(n, 'held-out positions ->', sys.argv[3])
else:
    rows = label_rows(glob.glob(sys.argv[2]))
    swing_ids = {l.split('\t')[0] for l in open(sys.argv[3], encoding='utf8') if l.split('\t')[1].startswith('S')}
    for spec in sys.argv[4:]:
        tag, path = spec.split('=', 1)
        hit = defaultdict(lambda: [0, 0, 0])
        for line in open(path, encoding='utf8'):
            c = line.rstrip('\n').split('\t')
            mv = rows.get(c[0])
            if not mv:
                continue
            best = max(mv.values())
            good = {m for m, v in mv.items() if v >= best}
            if c[1] != '-':
                top = c[1].split(',')
                r1, r3 = top[0] in good, any(m in good for m in top[:3])
            else:
                act = c[3].split()
                r1 = r3 = any(m in good for m in act)
            for k in ('all', 'swing' if c[0] in swing_ids else 'quiet'):
                hit[k][0] += 1
                hit[k][1] += r1
                hit[k][2] += r3
        print(tag, '  '.join(f'{k}: n {v[0]} top1 {v[1] / v[0]:.3f} top3 {v[2] / v[0]:.3f}' for k, v in sorted(hit.items())))
