"""Error of nets on positions quiescence evaluated (`ktools leafgen`): leaf_eval.py prefix,prefix net.pt[=elo] ..."""
import sys
import numpy as np, torch
sys.path.insert(0, __import__('os').path.dirname(__import__('os').path.abspath(__file__)))
import train as T
K = 4350.0
dev = 'cuda'
D = [T.Data(p, relations=False) for p in sys.argv[1].split(',')]
B = [b for d in D for b in T.whole(d)]
y = torch.cat([b['head'][:, 0] for b in B]).numpy()
keep = ~np.isnan(y); y = y[keep]
tl = torch.cat([b['dense'][:, 168] for b in B]).numpy()[keep]
g = np.concatenate([b['head'][:, 2].numpy() for b in B])[keep]
gain = torch.cat([T.added(b['head']) for b in B]).numpy()[keep]
S = lambda z: 1 / (1 + np.exp(-z / K))
Y = S(y); near = np.abs(y) < 6000; mate = np.abs(y) >= 20000
print('n', len(y), 'mates %.1f%%' % (100 * mate.mean()), 'tl', np.unique(tl, return_counts=True)[0][:6])
base = None
for a in sys.argv[2:]:
    f, _, e = a.partition('=')
    net = T.load(f).to(dev).eval()
    with torch.no_grad():
        p = torch.cat([net(T.to(b, dev)).cpu() + T.added(b['head']) for b in B]).numpy()[keep]
    er = 1e4 * (S(p) - Y) ** 2
    if base is None: base = er
    d = er - base
    u = np.unique(g); m = np.array([d[g == k].mean() for k in u]) if len(u) < 4000 else d
    r = lambda q: '%6.1f' % er[q].mean()
    print(f'{f.split("/")[-1]:24s} elo {e:>6s} all {r(slice(None))} (vs first {d.mean():+.2f} +- {1.96*m.std()/len(m)**.5:.2f}) no-mate {r(~mate)} near {r(near)} captures {r(gain > 0) if (gain > 0).any() else 0} tl1 {r((tl<=1)&~mate)} tl2 {r((tl==2)&~mate)} tl3+ {r((tl>=3)&~mate)}', flush=True)
