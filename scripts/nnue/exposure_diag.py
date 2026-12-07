#!/usr/bin/env python3
"""How well a network judges positions with an exposed king (docs/design/king_aware_nnue.md,
step 0), on records it was not trained on.

    python scripts/nnue/exposure_diag.py games/nnue/q_ft11e6.nnue.pt games/nnue/p_nn17 [max records]

Buckets each record by the kings on its mandatory boards (role 0), from the side to move's view:
a king is exposed when at most one pawn of its own colour stands next to it. For each bucket it
prints the count, the mean result, the result log loss of the net and of the search score
(teacher), the gap between them on the records with a score, and the net's mean bias against the teacher (net minus teacher, in expected score).
"""
import sys

import numpy as np
import torch

sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
import train  # noqa: E402

K = 4350.0
OWN_K, ENEMY_K = 0, 64          # (kind 0 king, own/enemy) * 64
OWN_P, ENEMY_P = 640, 704       # (kind 5 pawn, own/enemy) * 64
OWN_Q, ENEMY_Q = 128, 192       # (kind 1 queen, own/enemy) * 64


def king_ring(s):
    x, y = s % 8, s // 8
    return [(y + dy) * 8 + x + dx for dx in (-1, 0, 1) for dy in (-1, 0, 1)
            if (dx or dy) and 0 <= x + dx < 8 and 0 <= y + dy < 8]


RING = [set(king_ring(s)) for s in range(64)]


def exposed(feats, king_base, pawn_base):
    """Kings of that colour among `feats` with at most one own pawn next to them."""
    fs = set(int(f) for f in feats)
    kings = [f - king_base for f in fs if king_base <= f < king_base + 64]
    return sum(1 for k in kings if sum(1 for s in RING[k] if pawn_base + s in fs) <= 1), len(kings)


def main():
    ckpt, prefix = sys.argv[1], sys.argv[2]
    limit = int(sys.argv[3]) if len(sys.argv) > 3 else 400_000
    net = train.load(ckpt).eval()
    d = train.Data(prefix, relations=False)
    rng = np.random.default_rng(7)
    rows = np.sort(rng.choice(d.n, size=min(limit, d.n), replace=False))
    stats = {}
    dump = []  # per record: net z, teacher, result, own exposed, enemy exposed, queens, game
    for a in range(0, len(rows), 8192):
        b = d.batch(rows[a:a + 8192])
        with torch.no_grad():
            z = net(b).numpy()
        head = b['head'].numpy()
        own = b['own'].numpy()
        offs = np.append(b['offsets'].numpy(), len(own))
        brec, role = b['board_rec'].numpy(), b['role'].numpy()
        flags = np.zeros((len(z), 3), dtype=np.int64)   # own exposed, enemy exposed, queens on
        for i in np.nonzero(role == 0)[0]:
            f = own[offs[i]:offs[i + 1]]
            r = brec[i]
            flags[r, 0] += exposed(f, OWN_K, OWN_P)[0]
            flags[r, 1] += exposed(f, ENEMY_K, ENEMY_P)[0]
            flags[r, 2] |= int(((f >= OWN_Q) & (f < ENEMY_Q + 64)).any())
        for j in range(len(z)):
            t, res = head[j, 0], head[j, 1]
            if np.isnan(res):
                continue
            o, e, q = flags[j]
            dump.append((z[j], t, res, o, e, q, head[j, 2]))
            key = ('own king exposed' if o else 'own king sheltered') + ', ' + ('enemy exposed' if e else 'enemy sheltered') + (', queens on' if q else ', no queens')
            pn = 1 / (1 + np.exp(-z[j] / K))
            pt = None if np.isnan(t) else 1 / (1 + np.exp(-t / K))
            s = stats.setdefault(key, [0, 0.0, 0.0, 0.0, 0, 0.0, 0.0])
            ll = lambda p: -(res * np.log(max(p, 1e-6)) + (1 - res) * np.log(max(1 - p, 1e-6)))
            s[0] += 1
            s[1] += res
            s[2] += ll(pn)
            if pt is not None:
                s[3] += ll(pt)
                s[4] += 1
                s[5] += pn - pt
                s[6] += ll(pn)
    np.save(prefix + '.expdiag.npy', np.array(dump, dtype=np.float64))
    print(f'{"bucket":58} {"n":>8} {"result":>7} {"ll net":>7} {"ll tchr":>7} {"gap":>7} {"net-tchr":>9}')
    for key in sorted(stats):
        n, res, lln, llt, nt, bias, llnt = stats[key]
        gap = (llnt - llt) / nt if nt else float('nan')
        print(f'{key:58} {n:8d} {res / n:7.3f} {lln / n:7.4f} {llt / max(nt, 1):7.4f} {gap:7.4f} {bias / max(nt, 1):+9.4f}')


if __name__ == '__main__':
    main()
