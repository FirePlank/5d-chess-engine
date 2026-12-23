"""leaf_join.py out dir: joins a leaf_run.sh directory's shards into games/leaf/<out>.*"""
import glob, os, sys
import numpy as np

out, d = sys.argv[1:3]
BRD = np.dtype([('rec', '<u4'), ('role', '<u2'), ('n', '<u2'), ('off', '<u8')])
IDX = np.dtype([('b', '<u8'), ('r', '<u8')])
REC = np.dtype([('h', '<f4', 4), ('d', '<i2', 172)])
o = {e: open(f'games/leaf/{out}.{e}', 'wb') for e in ('rec', 'idx', 'brd', 'ft1', 'rel', 'lnk', 'xc')}
fs = sorted(x[:-4] for x in glob.glob(f'games/leaf/{d}/leaf_*.rec'))
nr = nb = nf = nq = 0
for k, f in enumerate(fs):
    read = lambda e, t: np.fromfile(f'{f}.{e}', t)
    r, b, i, t, q, l, x = (read(*a) for a in (('rec', REC), ('brd', BRD), ('idx', IDX), ('ft1', '<u2'), ('rel', '<u2'), ('lnk', 'u1'), ('xc', '<i2')))
    assert len(r) == len(i) == len(x) // 18 and len(b) == len(l) and int(b['n'].astype(np.int64).sum()) == len(t), f
    # Games stay apart (negative: positions with captures pending).
    r['h'][:, 2] += np.where(r['h'][:, 2] < 0, -1, 1) * k * 4000
    b['rec'] += nr
    b['off'] += nf
    i['b'] += nb
    i['r'] += nq
    for e, v in (('rec', r), ('brd', b), ('idx', i), ('ft1', t), ('rel', q), ('lnk', l), ('xc', x)):
        v.tofile(o[e])
    nr, nb, nf, nq = nr + len(r), nb + len(b), nf + len(t), nq + len(q)
print(len(fs), 'shards', nr, 'records')
