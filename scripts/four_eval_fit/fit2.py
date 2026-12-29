"""Round 2 of the 4-player eval fit (v4data records with NF=48 features per seat).
`python fit2.py <ffa|teams> <file.bin> [model] [bootstraps]`: fits the outcome on the named
feature groups (FFA: pairwise placement; Teams: logistic on the team difference + side to move),
prints logit per unit with bootstrap SE and the 5-fold (by game) held-out loss against the base.
Feature indices: see seat_features in src/variant/four_search.rs."""
import os
import sys
import numpy as np
import torch

torch.set_num_threads(2)

NF = int(os.environ.get("NF", "56"))  # 48 before round 3
NC = 4 + 4 * NF + 4 + 4 + 1
VAL = np.array([100, 300, 330, 500, 950])


def load(path, min_turn=0):
    a = np.fromfile(path, dtype=np.float32)
    a = a[: len(a) // NC * NC].reshape(-1, NC)
    a = a[a[:, 1] >= min_turn]
    X = a[:, 4:4 + 4 * NF].reshape(-1, 4, NF).astype(np.float64)
    res = a[:, 4 + 4 * NF:8 + 4 * NF].astype(np.float64)
    return a, X, res


def features(a, X, teams):
    al = X[..., 15] if not teams else np.ones(X.shape[:2])
    mover = a[:, 2].astype(int)
    order = X[..., 23]  # 0 the mover, 1 next...
    F = {}
    F["mat"] = (X[..., 0:5] @ VAL) / 100 * al
    F["padv"] = X[..., 5] * al
    F["minc"] = X[..., 6] * al
    F["cover"] = X[..., 7] * al
    F["enem"] = X[..., 8] * al
    F["nc2"] = X[..., 9] * al
    F["nc"] = X[..., 10] * al
    F["zcol"] = X[..., 17] * al
    F["zatt"] = X[..., 18] * al
    F["kingatt"] = X[..., 19] * al
    F["tl"] = X[..., 13] * al
    F["tl_inact"] = X[..., 39] * al
    F["hang_imm"] = X[..., 20] * al
    F["hang_urg"] = X[..., 21] * al
    F["hang_after"] = X[..., 22] * al
    F["threat"] = X[..., 12] * al
    F["attsq"] = X[..., 16] * al
    F["mob"] = X[..., 24] * al
    F["devel"] = X[..., 25] * al
    F["center"] = X[..., 26] * al
    F["doubled"] = X[..., 27] * al
    F["isolated"] = X[..., 28] * al
    F["pfar"] = X[..., 29] * al
    F["krank"] = X[..., 30] * al
    for k in (1, 2, 3):
        F[f"z_by{k}"] = X[..., 30 + k] * al
        F[f"k_by{k}"] = X[..., 33 + k] * al
    F["boards"] = X[..., 38] * al
    F["checks"] = X[..., 42] * al
    F["escape"] = X[..., 43] * al
    F["attw"] = X[..., 44] * al
    F["matsq"] = (X[..., 45] / 40) ** 2 * al
    # Turn-order dependent: the king's zone/square attacked by the seat that moves next after s
    # in this turn's order (relative to the mover).
    F["tomove"] = (order == 0) * al
    # Attackers that move before s from here (seat s+k moves before s when order(s) + k >= 4).
    kb = sum(X[..., 33 + k] * (order + k >= 4) for k in (1, 2, 3))
    ka = sum(X[..., 33 + k] * (order + k < 4) for k in (1, 2, 3))
    zb = sum(X[..., 30 + k] * (order + k >= 4) for k in (1, 2, 3))
    za = sum(X[..., 30 + k] * (order + k < 4) for k in (1, 2, 3))
    F["k_before"] = kb * al
    F["k_after"] = ka * al
    F["z_before"] = zb * al
    F["z_after"] = za * al
    F["k_mover"] = X[..., 19] * (order == 0) * al
    F["KB"] = kb * al
    F["KA"] = ka * (order > 0) * al
    F["ZB"] = zb * al
    F["ZA"] = za * (order > 0) * al
    F["ZM"] = za * (order == 0) * al
    F["z_mover"] = X[..., 17] * (order == 0) * al
    # Phase: own material x total material on the boards (Teams: material matters by phase).
    tot = X[..., 45].sum(1, keepdims=True) / 100
    F["mat_x_tot"] = F["mat"] * tot
    F["cover_x_tot"] = F["cover"] * tot
    # The eval as it stands (centipawns, bcdea34: seat_terms + FFA points), the scale for the fit.
    m0 = X[..., 0:5] @ VAL + X[..., 5] * 6 + X[..., 6]
    if teams:
        cur = m0 + 100 * X[..., 7] - 12 * X[..., 8] - 15 * X[..., 9] - 500 * X[..., 19] - 80 * X[..., 17] - 400 * X[..., 13]
    else:
        cur = (m0 + 140 * X[..., 7] - 1500 * kb - 500 * F["k_mover"] - 200 * F["KA"] - 50 * zb - 10 * F["ZM"] - 50 * F["ZA"]
               + 100 * X[..., 16] - 80 * X[..., 43] - 100 * X[..., 13] - 100 * (1.5 * X[..., 20] + 2.5 * X[..., 21] + 0.4 * X[..., 22]))
        cur = cur * al + 40 * X[..., 14]
    F["cur"] = cur / 100
    if X.shape[-1] > 48:
        # Round 3 (king capture): counted over active boards, not averaged.
        kbn = sum(X[..., 47 + k] * (order + k >= 4) for k in (1, 2, 3))
        kan = sum(X[..., 47 + k] * (order + k < 4) for k in (1, 2, 3))
        F["KBn"] = kbn * al
        F["KAn"] = kan * (order > 0) * al
        F["KMn"] = X[..., 42] * (order == 0) * al
        F["KBn1"] = np.minimum(kbn, 1) * al
        F["pzone"] = X[..., 51] * al
        F["ozone"] = X[..., 52] * al
        F["mated"] = X[..., 53] * al
        F["kboards"] = X[..., 54] * al
        F["mated_b"] = X[..., 53] * (order > 0) * al
    # Threats against the next seat's king (s attacks seat s+1's king / zone: s = (s+1)+3).
    F["thr_next"] = np.roll(X[..., 36], -1, axis=1) * al
    F["zthr_next"] = np.roll(X[..., 33], -1, axis=1) * al
    # Partner coordination (Teams): an opponent's zone attacked by both partners (product).
    co = np.zeros(X.shape[:2])
    for s in range(4):
        for t in range(4):
            if (t - s) % 2 == 1:
                co[:, s] += X[:, t, 30 + (s - t) % 4] * X[:, t, 30 + (s + 2 - t) % 4]
    F["coord"] = co * al
    F["mat_x_tot2"] = F["mat"] * (tot - tot.mean())
    F["hang_all"] = (X[..., 20] + X[..., 21] + X[..., 22]) * al
    F["mob_x_tot"] = F["attsq"] * tot
    if not teams:
        F["pts"] = X[..., 14]
        F["alive"] = al
        F["checks2"] = np.minimum(X[..., 42], 2) * al
    return F, mover


def design(F, names):
    return np.stack([F[n] for n in names], -1)


def make(G, res, mover, idx, teams):
    if teams:
        dx = G[idx, 0] + G[idx, 2] - G[idx, 1] - G[idx, 3]
        tm = np.where(mover[idx] % 2 == 0, 1.0, -1.0)[:, None]
        dx = np.concatenate([dx, tm], 1)[:, None, :]
        y = res[idx, 0:1]
        m = np.ones_like(y)
    else:
        pairs = [(i, j) for i in range(4) for j in range(i + 1, 4)]
        dx = np.stack([G[idx, i] - G[idx, j] for i, j in pairs], 1)
        y = np.stack([(res[idx, i] > res[idx, j]) for i, j in pairs], 1).astype(float)
        m = np.stack([(res[idx, i] != res[idx, j]) for i, j in pairs], 1).astype(float)
    return dx, y, m


def fit(dx, y, m, l2=1e-4):
    sd = dx.reshape(-1, dx.shape[-1]).std(0) + 1e-9
    D = torch.tensor(dx / sd); Y = torch.tensor(y); M = torch.tensor(m)
    w = torch.zeros(dx.shape[-1], dtype=torch.float64, requires_grad=True)
    opt = torch.optim.LBFGS([w], max_iter=300, line_search_fn="strong_wolfe")

    def cl():
        opt.zero_grad()
        l = (torch.nn.functional.binary_cross_entropy_with_logits(D @ w, Y, reduction="none") * M).sum() / M.sum() + l2 * (w ** 2).sum()
        l.backward()
        return l
    opt.step(cl)
    return w.detach().numpy() / sd


def loss(w, dx, y, m):
    z = np.clip(dx @ w, -30, 30)
    p = 1 / (1 + np.exp(-z))
    l = -(y * np.log(p + 1e-12) + (1 - y) * np.log(1 - p + 1e-12))
    return (l * m).sum() / m.sum()


def cv(G, res, mover, games, teams, k=5):
    ug = np.unique(games)
    rng = np.random.default_rng(1)
    perm = rng.permutation(ug)
    tot = 0.0
    for f in range(k):
        te = np.isin(games, perm[f::k])
        tr = ~te
        w = fit(*make(G, res, mover, np.where(tr)[0], teams))
        tot += loss(w, *make(G, res, mover, np.where(te)[0], teams))
    return tot / k


MODELS = {
    "ord2": ["mat", "padv", "minc", "cover", "KB", "KA", "k_mover", "ZB", "ZA", "ZM", "tl", "hang_imm", "hang_urg", "hang_after", "attsq"],
    "ord": ["mat", "padv", "minc", "cover", "enem", "nc2", "KB", "KA", "k_mover", "ZB", "ZA", "ZM", "tl", "hang_imm", "hang_urg", "hang_after"],
    # Round 3 bases: the eval's terms as they stand (bcdea34).
    "ffa_cur": ["mat", "padv", "minc", "cover", "KB", "k_mover", "KA", "ZB", "ZM", "ZA", "attsq", "escape", "tl", "hang_imm", "hang_urg", "hang_after"],
    "teams_cur": ["mat", "padv", "minc", "cover", "enem", "nc2", "kingatt", "zcol", "tl"],
    "base": ["mat", "padv", "minc", "cover", "enem", "nc2", "zcol", "kingatt", "tl", "hang_imm", "hang_urg", "hang_after"],
}

if __name__ == "__main__":
    mode, path = sys.argv[1], sys.argv[2]
    teams = mode == "teams"
    a, X, res = load(path)
    F, mover = features(a, X, teams)
    games = a[:, 0].astype(int)
    print(mode, "records", len(a), "games", len(np.unique(games)))
    base = MODELS[os.environ.get("BASE", "base")] + ([] if teams else ["pts", "alive"])
    if len(sys.argv) > 5 and sys.argv[5] == "cur":
        base = ["cur"] + ([] if teams else ["alive"])
    extra = sys.argv[3].split(",") if len(sys.argv) > 3 and sys.argv[3] else []
    names = base + extra
    G = design(F, names)
    w = fit(*make(G, res, mover, np.arange(len(a)), teams))
    ug = np.unique(games)
    rng = np.random.default_rng(0)
    B = []
    for b in range(int(sys.argv[4]) if len(sys.argv) > 4 else 10):
        pick = rng.choice(ug, len(ug))
        idx = np.concatenate([np.where(games == g)[0] for g in pick])
        B.append(fit(*make(G, res, mover, idx, teams)))
    sd = np.array(B).std(0)
    nm = names + (["tomove_team"] if teams else [])
    for n, v, s in zip(nm, w, sd):
        print(f"{n:>12} {v:8.4f} +- {s:.4f}  ({v / w[0] * 100:7.1f} cp)")
    print("cv loss base", cv(design(F, base), res, mover, games, teams), "model", cv(G, res, mover, games, teams) if extra else "")
