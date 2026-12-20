"""Gate numbers for the intuition network on the allocation benchmark suites (games/int/gate,
copied from target/alloc): top-1 / top-3 of the network against cold searches.
usage: gate.py <dir> <net tag> [shallow tags...]   (files <suite>.<tag>.tsv from ktools intgate)"""
import csv, re, sys
from pathlib import Path

d = Path(sys.argv[1])
net_tag = sys.argv[2]
shallow = sys.argv[3:] or ['k8500', 'k25000']
SUITES = ['puzzles', 'replication', 'tactics', 'sac_mined', 'attack_suite', 'swings']


def rows(p):
    with open(p, encoding='utf8') as f:
        return {r[0]: r for r in csv.reader(f, delimiter='\t', quoting=csv.QUOTE_NONE)}


def norm(m):
    return re.sub(r'[QRBNUDWSYC]$', '', m.strip())


def match_action(action, answer):
    """report.py's rule: the returned action equals one of the options (order-free); `!` avoids."""
    if not action or action == '-':
        return False
    avoid = answer.startswith('!')
    opts = answer.lstrip('!').split(' | ')
    hit = any(sorted(map(norm, action.split())) == sorted(map(norm, o.split())) for o in opts)
    return avoid != hit


def match_move(moves, answer, k):
    """The network's top-k board moves contain a move of an option (`!`: its top move avoids)."""
    avoid = answer.startswith('!')
    opts = [set(map(norm, o.split())) for o in answer.lstrip('!').split(' | ')]
    top = [norm(m) for m in moves.split(',')[:k] if m]
    if avoid:
        return bool(top) and not any(top[0] in o for o in opts)
    return any(m in o for m in top for o in opts)


ref125 = rows(d / 'swings125.tsv')
off = {s: rows(d / f'{s}-off.tsv') for s in ('puzzles', 'replication')}
out = {}
for s in SUITES:
    src = rows(d / f'{s}.tsv')
    answer = {i: (ref125[i][2] if s == 'swings' else r[1]) for i, r in src.items()}
    net = rows(d / f'{s}.{net_tag}.tsv')
    line = [f'{s:13s} n {len(src):4d}']
    line.append(f'net top1 {sum(match_move(net[i][1], answer[i], 1) for i in src):4d} top3 {sum(match_move(net[i][1], answer[i], 3) for i in src):4d}')
    for t in shallow:
        sh = rows(d / f'{s}.{t}.tsv')
        line.append(f'{t} {sum(match_action(sh[i][3], answer[i]) for i in src):4d}')
    print('  '.join(line))
    out[s] = (src, answer, net)
# The 50 misses: puzzles the allocation study's 25k baseline (d30f6a6) returned wrongly.
misses = [(s, i) for s in ('puzzles', 'replication') for i, r in off[s].items() if not match_action(r[2], out[s][1][i])]
for k in (1, 3, 5):
    print(f'misses ({len(misses)}): net top{k} {sum(match_move(out[s][2][i][1], out[s][1][i], k) for s, i in misses)}', end='  ')
print()
for t in shallow:
    print(f'misses: {t} {sum(match_action(rows(d / f"{s}.{t}.tsv")[i][3], out[s][1][i]) for s, i in misses)}', end='  ')
print()
