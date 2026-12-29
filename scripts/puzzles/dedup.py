"""Drop mined puzzles that repeat an idea: the same side, the same first key moves (or answer) and
the same boards under them, among themselves (keeping the longest line) and against the site's.
    python dedup.py <mined.jsonl> <site.jsonl> <out.jsonl>"""
import json, re, sys
mined, site, out = sys.argv[1:4]
BOARD = re.compile(r'\[([^\]]*)\]')
MOVE = re.compile(r'\((-?\d+)T(-?\d+)\)([a-z]\d+)(?:\((-?\d+)T(-?\d+)\))?([a-z]\d+)')

def boards(position):
    b = {}
    for m in BOARD.finditer(position.split(' fen ', 1)[1]):
        parts = m.group(1).split(':')
        fen, l, t, c = parts[0], parts[1], parts[2], parts[3]
        b[(int(l.replace('+', '')), int(t), c)] = fen
    return b

def signature(p, first):
    side = p['side'] if isinstance(p['side'], str) else ('white' if p['side'] == 1 else 'black')
    c = 'w' if side == 'white' else 'b'
    bs = boards(p['position'])
    sig = [side]
    for mv in sorted(first):
        m = MOVE.match(mv)
        if not m:
            sig.append(mv)
            continue
        l0, t0 = int(m.group(1)), int(m.group(2))
        l1, t1 = (int(m.group(4)), int(m.group(5))) if m.group(4) else (l0, t0)
        sig.append(mv)
        sig.append(bs.get((l0, t0, c), '?'))
        sig.append(bs.get((l1, t1, c), '?'))
    return '|'.join(sig)

def first_of(p):
    km = p.get('key_moves')
    if km is None:
        km = [s.get('keys') or [] for s in p['steps']]
    k = km[0] if km else []
    return k if k else p['solution'][0].split()

seen = set()
for l in open(site, encoding='utf8'):
    p = json.loads(l)
    seen.add(signature(p, first_of(p)))
rows = [json.loads(l) for l in open(mined, encoding='utf8')]
rows.sort(key=lambda p: -len(p['solution']))
keep, dup = [], 0
for p in rows:
    s = signature(p, first_of(p))
    if s in seen:
        dup += 1
        continue
    seen.add(s)
    keep.append(p)
with open(out, 'w', encoding='utf8') as f:
    for p in keep:
        f.write(json.dumps(p) + '\n')
print(len(rows), 'mined,', dup, 'repeats dropped,', len(keep), 'kept')
