#!/usr/bin/env python3
"""Train the eval net (src/engine/evalnet.rs) on records from `ktools netdata`.

    python scripts/evalnet/train.py --out data/evalnet.bin games/net/*.bin [more.bin@2 ...]

Each record is NI + 4 float32: inputs (side to move's view), handcrafted score, engine
score or NaN, result (1/0.5/0 for the side to move), game number. The net predicts a
residual r (centipawns, capped) and is trained so that sigmoid((base + r) / K) matches
lam * sigmoid(teacher / K) + (1 - lam) * result (just the result where there is no score).
Validation holds out whole games. Held-out test sets for comparing nets (e.g. with
games/compare.py-style metrics) must be built with NETDATA_NO_CHECK=1 so that positions with
the side to move in check are left out (see `ktools netdata`); training records keep them. A file given as `path@w` weighs its records by w (e.g. to
favour games of the newest engines); files are memory-mapped and streamed to the device.
"""
import argparse
import os
import struct

import numpy as np
import torch

NI = 113


nn_cols = []


def load(specs):
    """Memory-mapped record files and their weights (`path@w`, `path@w:n` = every n-th record)."""
    parts = []
    for spec in specs:
        path, _, w = spec.partition('@')
        w, _, every = w.partition(':')
        a = np.memmap(path, dtype=np.float32, mode='r')
        parts.append((a.reshape(-1, NI + 4)[::int(every or 1)], float(w or 1)))
        side = path[:-4] + '.nn.f32'
        nn_cols.append(np.memmap(side, dtype=np.float32, mode='r')[::int(every or 1)] if os.path.exists(side) else None)
    return parts


def fit_k(base, wdl):
    best = None
    for k in np.geomspace(100, 50000, 60):
        p = 1 / (1 + np.exp(-base / k))
        loss = np.mean((p - wdl) ** 2)
        if best is None or loss < best[0]:
            best = (loss, k)
    return best[1], best[0]


class Net(torch.nn.Module):
    def __init__(self, h1, h2):
        super().__init__()
        self.l1 = torch.nn.Linear(NI, h1)
        self.l2 = torch.nn.Linear(h1, h2)
        self.l3 = torch.nn.Linear(h2, 1)

    def forward(self, x):
        x = torch.clamp(self.l1(x), 0, 1)
        x = torch.clamp(self.l2(x), 0, 1)
        return self.l3(x).squeeze(1)


def main():
    global NI
    ap = argparse.ArgumentParser()
    ap.add_argument('files', nargs='+')
    ap.add_argument('--out', default='data/evalnet.bin')
    ap.add_argument('--h1', type=int, default=64)
    ap.add_argument('--h2', type=int, default=32)
    ap.add_argument('--epochs', type=int, default=30)
    ap.add_argument('--batch', type=int, default=8192)
    ap.add_argument('--lr', type=float, default=1e-3)
    ap.add_argument('--lam', type=float, default=0.5)
    ap.add_argument('--k', type=float, default=0, help='logistic scale (0 = fit to results)')
    ap.add_argument('--scale', type=float, default=400.0, help='net output to centipawns')
    ap.add_argument('--cap', type=float, default=3000.0)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--peras-w', type=float, default=0.0, help='weight of the Peras label (<file>.peras.npy, scripts/chess/peras_align.py) in the target of single-timeline records')
    ap.add_argument('--peras-k', type=float, default=0.0, help='Peras label from its cp through 1/(1+exp(-cp/K)) instead of its own WDL')
    ap.add_argument('--half', action='store_true', help='keep the inputs as float16 on the device')
    ap.add_argument('--anti', type=int, default=0, help='antisymmetric net with this many features per side (the rule variants: 17): r(x) = (f(x) - f(swap(x))) / 2, swap = the two sides\' blocks exchanged and the base score (input 2 * anti + 2) negated; written as KNET0002')
    ap.add_argument('--ni', type=int, default=NI, help='inputs per record (the rule variants\' nets: 39, src/variant/eval.rs)')
    ap.add_argument('--init', help='start from this KNET0001 blob (a fine-tune) instead of zero output weights')
    ap.add_argument('--blend', type=float, default=0.0, help="the NNUE's share of the evaluation (0.75 = nnue_blend 75): train the residual so that the blend nn * b + (base + r) * (1 - b) fits, with the NNUE scores from <file>.nn.f32 (ktools netdata with NETDATA_NN)")
    ap.add_argument('--ema', type=float, default=0.0, help='keep an exponential moving average of the weights with this decay per step and write it')
    a = ap.parse_args()
    NI = a.ni
    torch.manual_seed(a.seed)
    rng = np.random.default_rng(a.seed)

    parts = load(a.files)
    col = lambda j: np.concatenate([np.array(d[:, j]) for d, _ in parts])
    base, teach, wdl = col(NI), col(NI + 1), col(NI + 2)
    game = np.concatenate([np.array(d[:, NI + 3], dtype=np.float64) + k * 1e6 for k, (d, _) in enumerate(parts)])
    weight = np.concatenate([np.full(len(d), w, dtype=np.float32) for d, w in parts])
    pe = None
    if a.peras_w > 0:
        cols = []
        for spec, (d, _) in zip(a.files, parts):
            side = spec.partition('@')[0][:-4] + '.peras.npy'
            if os.path.exists(side):
                v = np.load(side)
                assert len(v) == len(d), side
                v = v[:, 0] if a.peras_k <= 0 else 1 / (1 + np.exp(-v[:, 1].astype(np.float64) / a.peras_k))
                cols.append(v.astype(np.float32))
            else:
                cols.append(np.full(len(d), np.nan, dtype=np.float32))
        pe = np.concatenate(cols)
    n_all = len(base)
    bl = np.zeros(n_all, dtype=np.float32)
    nnv = np.zeros(n_all, dtype=np.float32)
    if a.blend > 0:
        nnv = np.concatenate([np.array(c) if c is not None else np.full(len(d), np.nan, dtype=np.float32) for c, (d, _) in zip(nn_cols, parts)])
        assert len(nnv) == n_all
        has_nn = ~np.isnan(nnv)
        bl[has_nn] = a.blend
        nnv = np.nan_to_num(nnv)
        print(f'NNUE scores on {has_nn.mean():.1%} of the records, blend {a.blend}')
    prior = bl * nnv + (1 - bl) * base
    k = a.k
    if k == 0:
        k, loss = fit_k(prior, wdl)
        print(f'K fitted to results: {k:.0f} (loss {loss:.5f})')
    has_t = ~np.isnan(teach)
    print(f'{n_all} records, {has_t.mean():.1%} with engine scores, K {k:.0f}')
    target = wdl.copy()
    tt = 1 / (1 + np.exp(-np.nan_to_num(teach) / k))
    target[has_t] = a.lam * tt[has_t] + (1 - a.lam) * wdl[has_t]
    if pe is not None:
        hp = ~np.isnan(pe)
        target[hp] = (1 - a.peras_w) * target[hp] + a.peras_w * pe[hp]
        print(f'Peras labels on {hp.mean():.1%} of the records, weight {a.peras_w}')

    games = np.unique(game)
    val_games = set(rng.choice(games, size=max(1, len(games) // 10), replace=False).tolist())
    is_val = np.isin(game, np.array(sorted(val_games), dtype=game.dtype))
    # Input statistics over the training rows, and the normalized inputs, streamed in chunks
    # from the mapped files (the records can take more memory than a few copies allow).
    chunk = 1 << 20

    def chunks():
        off = 0
        for d, _ in parts:
            for s in range(0, len(d), chunk):
                yield off + s, np.asarray(d[s:s + chunk, :NI])
            off += len(d)
    s1, s2, n = np.zeros(NI), np.zeros(NI), 0
    for s, xx in chunks():
        xx = xx[~is_val[s:s + len(xx)]].astype(np.float64)
        s1 += xx.sum(0)
        s2 += (xx * xx).sum(0)
        n += len(xx)
    mean = (s1 / n).astype(np.float32)
    std = np.maximum(np.sqrt(np.maximum(s2 / n - (s1 / n) ** 2, 0)), 0.05).astype(np.float32)
    NSA = a.anti
    if NSA:
        # Symmetric normalization: a side's feature has the same statistics in either block,
        # and the base score is centred on 0, so swapping normalized inputs = normalizing
        # swapped ones.
        m1, m2 = s1 / n, s2 / n
        for i in range(NSA):
            mm = (m1[i] + m1[NSA + i]) / 2
            ss = (m2[i] + m2[NSA + i]) / 2
            sd = max(np.sqrt(max(ss - mm * mm, 0)), 0.05)
            mean[i] = mean[NSA + i] = mm
            std[i] = std[NSA + i] = sd
        bi = 2 * NSA + 2
        mean[bi] = 0.0
        std[bi] = max(np.sqrt(m2[bi]), 0.05)

    dev = 'cuda' if torch.cuda.is_available() else 'cpu'
    T = lambda v: torch.tensor(v, dtype=torch.float32, device=dev)
    X = torch.empty((n_all, NI), dtype=torch.float16 if a.half else torch.float32, device=dev)
    for s, xx in chunks():
        X[s:s + len(xx)] = torch.from_numpy(((xx - mean) / std).astype(np.float32)).to(dev).to(X.dtype)
    W = T(weight)
    B, Y = T(base), T(target)
    BL, NN = T(bl), T(nnv)
    tr = torch.tensor(np.nonzero(~is_val)[0], device=dev)
    va = torch.tensor(np.nonzero(is_val)[0], device=dev)

    net = Net(a.h1, a.h2).to(dev)
    torch.nn.init.zeros_(net.l3.weight)
    torch.nn.init.zeros_(net.l3.bias)
    if a.init:
        # Unfold the blob's normalization with this data's mean/std.
        b = open(a.init, 'rb').read()
        assert b[:8] == b'KNET0001'
        ni, h1, h2 = struct.unpack('<III', b[8:20])
        assert (ni, h1, h2) == (NI, a.h1, a.h2), (ni, h1, h2)
        v = np.frombuffer(b[28:], dtype='<f4')
        sizes = [h1 * ni, h1, h2 * h1, h2, h2, 1]
        w1, b1, w2, b2, w3, b3 = np.split(v, np.cumsum(sizes)[:-1])
        w1 = w1.reshape(h1, ni)
        with torch.no_grad():
            net.l1.weight.copy_(T(w1 * std[None, :]))
            net.l1.bias.copy_(T(b1 + (w1 * mean[None, :]).sum(1)))
            net.l2.weight.copy_(T(w2.reshape(h2, h1)))
            net.l2.bias.copy_(T(b2))
            net.l3.weight.copy_(T(w3.reshape(1, h2)))
            net.l3.bias.copy_(T(b3))
    ema = None
    if a.ema > 0:
        import copy
        ema = copy.deepcopy(net)
    opt = torch.optim.AdamW(net.parameters(), lr=a.lr, weight_decay=1e-5)
    steps = a.epochs * (len(tr) // a.batch + 1)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, max_lr=a.lr, total_steps=steps, pct_start=0.1)

    def raw(x):
        if not NSA:
            return net(x)
        xs = x.clone()
        xs[:, :NSA], xs[:, NSA:2 * NSA] = x[:, NSA:2 * NSA], x[:, :NSA]
        xs[:, 2 * NSA + 2] = -x[:, 2 * NSA + 2]
        return (net(x) - net(xs)) / 2

    def predict(idx):
        r = torch.clamp(raw(X[idx].float()) * a.scale, -a.cap, a.cap)
        return torch.sigmoid((BL[idx] * NN[idx] + (1 - BL[idx]) * (B[idx] + r)) / k)

    def evaluate(idx):
        with torch.no_grad():
            tot = 0.0
            for s in range(0, len(idx), 65536):
                j = idx[s:s + 65536]
                tot += torch.sum(W[j] * (predict(j) - Y[j]) ** 2).item()
            return tot / W[idx].sum().item()

    with torch.no_grad():
        base_val = (torch.sum(W[va] * (torch.sigmoid((BL[va] * NN[va] + (1 - BL[va]) * B[va]) / k) - Y[va]) ** 2) / W[va].sum()).item()
    print(f'validation loss without net: {base_val:.5f}')
    for ep in range(1, a.epochs + 1):
        perm = tr[torch.randperm(len(tr), device=dev)]
        for s in range(0, len(perm), a.batch):
            j = perm[s:s + a.batch]
            loss = torch.sum(W[j] * (predict(j) - Y[j]) ** 2) / W[j].sum()
            opt.zero_grad()
            loss.backward()
            opt.step()
            sched.step()
            if ema is not None:
                with torch.no_grad():
                    for pe_, pn in zip(ema.parameters(), net.parameters()):
                        pe_.mul_(a.ema).add_(pn, alpha=1 - a.ema)
        if ema is not None:
            live = net
            net = ema
            e_tr, e_va = evaluate(tr), evaluate(va)
            net = live
            print(f'epoch {ep:3d} train {evaluate(tr):.5f} val {evaluate(va):.5f} ema train {e_tr:.5f} val {e_va:.5f}')
        else:
            print(f'epoch {ep:3d} train {evaluate(tr):.5f} val {evaluate(va):.5f}')
    if ema is not None:
        net = ema

    # Fold normalization into layer 1 and write the blob.
    w1 = net.l1.weight.detach().cpu().numpy() / std[None, :]
    b1 = net.l1.bias.detach().cpu().numpy() - (net.l1.weight.detach().cpu().numpy() * (mean / std)[None, :]).sum(1)
    w2 = net.l2.weight.detach().cpu().numpy()
    b2 = net.l2.bias.detach().cpu().numpy()
    w3 = net.l3.weight.detach().cpu().numpy().reshape(-1)
    b3 = net.l3.bias.detach().cpu().numpy().reshape(-1)
    with open(a.out, 'wb') as f:
        f.write(b'KNET0002' if NSA else b'KNET0001')
        f.write(struct.pack('<III', NI, a.h1, a.h2))
        f.write(struct.pack('<ff', a.scale, a.cap))
        for arr in (w1, b1, w2, b2, w3, b3):
            f.write(np.ascontiguousarray(arr, dtype='<f4').tobytes())
    # Reference outputs for the Rust forward pass check.
    with torch.no_grad():
        r = torch.clamp(raw(X[:4].float()) * a.scale, -a.cap, a.cap).cpu().numpy()
    print('first residuals', np.round(r, 1).tolist())
    print(f'wrote {a.out}')


if __name__ == '__main__':
    main()
