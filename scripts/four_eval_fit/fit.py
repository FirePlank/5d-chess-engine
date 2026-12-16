"""Texel-style fit of the 4-player eval on v4data records (fit4/*.bin)."""
import sys
import numpy as np
import torch

NF = 24
NC = 4 + 4 * NF + 4 + 4 + 1
NAMES = ["P", "N", "B", "R", "Q", "padv", "minc", "cover", "enem", "nc2", "nc", "unused", "threat",
         "tl_own", "points", "alive", "attsq", "zcol", "zatt", "kingatt", "hang_imm", "hang_urg", "hang_after", "order"]
VAL = np.array([100, 300, 330, 500, 950])


def load(path, min_turn=0):
    a = np.fromfile(path, dtype=np.float32)
    a = a[: len(a) // NC * NC].reshape(-1, NC)
    a = a[a[:, 1] >= min_turn]
    X = a[:, 4:4 + 4 * NF].reshape(-1, 4, NF).copy()
    res = a[:, 4 + 4 * NF:8 + 4 * NF]
    fin = a[:, 8 + 4 * NF:12 + 4 * NF]
    return a, X, res, fin


def current_seat(X, teams):
    """The current seat_terms (DEFAULT_PARAMS: tl=400, avg, hang=50) from the features."""
    m = X[..., 0:5] @ VAL + X[..., 5] * 6 + X[..., 6] + X[..., 7] * 10 - X[..., 8] * 12 - X[..., 9] * 15
    if not teams:
        m = m - 0.5 * 100 * (X[..., 20] + X[..., 21] + X[..., 22])  # hang total (pawns) * 50
    m = m - 400 * X[..., 13]
    return m


def design(X, cols, teams):
    """Per-seat design matrix; dead seats (FFA) keep only points."""
    D = X[..., cols].copy()
    if not teams:
        alive = X[..., 15:16]
        keep = np.array([NAMES[c] in ("points", "alive") for c in cols])
        D[..., ~keep] *= alive
    return D


def fit_ffa(X, res, cols, l2=1e-4, w=None, iters=300):
    D = torch.tensor(design(X, cols, False), dtype=torch.float64)
    R = torch.tensor(res, dtype=torch.float64)
    n, _, k = D.shape
    pairs = [(i, j) for i in range(4) for j in range(4) if i < j]
    dx = torch.stack([D[:, i] - D[:, j] for i, j in pairs], 1)  # n,6,k
    y = torch.stack([(R[:, i] > R[:, j]).double() for i, j in pairs], 1)
    msk = torch.stack([(R[:, i] != R[:, j]).double() for i, j in pairs], 1)
    sd = dx.reshape(-1, k).std(0) + 1e-9
    dxs = dx / sd
    wt = torch.zeros(k, dtype=torch.float64, requires_grad=True)
    opt = torch.optim.LBFGS([wt], max_iter=iters, line_search_fn="strong_wolfe")

    def closure():
        opt.zero_grad()
        z = dxs @ wt
        loss = (torch.nn.functional.binary_cross_entropy_with_logits(z, y, reduction="none") * msk).sum() / msk.sum() + l2 * (wt ** 2).sum()
        loss.backward()
        return loss

    opt.step(closure)
    with torch.no_grad():
        z = dxs @ wt
        loss = (torch.nn.functional.binary_cross_entropy_with_logits(z, y, reduction="none") * msk).sum() / msk.sum()
    return (wt.detach() / sd).numpy(), loss.item()


def bt_loss(f, res):
    """Pairwise loss of seat strengths f (logit units)."""
    tot, cnt = 0.0, 0.0
    for i in range(4):
        for j in range(i + 1, 4):
            m = res[:, i] != res[:, j]
            y = (res[:, i] > res[:, j])[m]
            z = (f[:, i] - f[:, j])[m]
            p = 1 / (1 + np.exp(-np.clip(z, -30, 30)))
            tot += -(y * np.log(p + 1e-12) + (1 - y) * np.log(1 - p + 1e-12)).sum()
            cnt += m.sum()
    return tot / cnt


def fit_scale_ffa(stand, res):
    best = None
    for K in np.geomspace(20, 5000, 80):
        l = bt_loss(stand / K, res)
        if best is None or l < best[1]:
            best = (K, l)
    return best


def fit_teams(X, res, mover, cols, l2=1e-4, iters=300):
    D = design(X, cols, True)
    dx = D[:, 0] + D[:, 2] - D[:, 1] - D[:, 3]
    tomove = np.where(mover % 2 == 0, 1.0, -1.0)[:, None]
    dx = np.concatenate([dx, tomove], 1)
    y = res[:, 0]
    dx = torch.tensor(dx, dtype=torch.float64)
    y = torch.tensor(y, dtype=torch.float64)
    sd = dx.std(0) + 1e-9
    dxs = dx / sd
    wt = torch.zeros(dx.shape[1], dtype=torch.float64, requires_grad=True)
    opt = torch.optim.LBFGS([wt], max_iter=iters, line_search_fn="strong_wolfe")

    def closure():
        opt.zero_grad()
        loss = torch.nn.functional.binary_cross_entropy_with_logits(dxs @ wt, y) + l2 * (wt ** 2).sum()
        loss.backward()
        return loss

    opt.step(closure)
    with torch.no_grad():
        loss = torch.nn.functional.binary_cross_entropy_with_logits(dxs @ wt, y).item()
    return (wt.detach() / sd).numpy(), loss


def teams_loss(e, y):
    p = 1 / (1 + np.exp(-np.clip(e, -30, 30)))
    return float(-(y * np.log(p + 1e-12) + (1 - y) * np.log(1 - p + 1e-12)).mean())
