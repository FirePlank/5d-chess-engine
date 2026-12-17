"""Forward selection on top of the base terms: `python select.py <ffa|teams> <file.bin> [rounds]`.
Each round adds the candidate with the lowest 5-fold (by game) held-out loss."""
import sys
import numpy as np
from fit2 import *

mode, path = sys.argv[1], sys.argv[2]
teams = mode == "teams"
a, X, res = load(path)
F, mover = features(a, X, teams)
games = a[:, 0].astype(int)
base = MODELS[__import__("os").environ.get("BASE", "base")] + ([] if teams else ["pts", "alive"])
cands = ["mob", "attsq", "devel", "center", "doubled", "isolated", "pfar", "krank", "escape", "attw", "checks",
         "mat_x_tot", "cover_x_tot", "matsq", "boards", "tl_inact", "z_by1", "z_by2", "z_by3", "k_by1", "k_by2", "k_by3", "threat", "enem", "nc", "zatt", "tomove", "k_before", "k_after", "z_before", "z_after", "k_mover", "z_mover"]
cands += ["KB", "KA", "ZB", "ZA", "ZM", "KBn", "KAn", "KMn", "KBn1", "pzone", "ozone", "mated", "mated_b", "kboards", "thr_next",
          "zthr_next", "coord", "mat_x_tot2", "hang_all", "hang_imm", "hang_urg", "hang_after", "mob_x_tot", "kingatt", "zcol", "nc2", "padv", "minc"]
cands = [c for c in dict.fromkeys(cands) if c in F]
if not teams:
    cands += ["checks2"]
cands = [c for c in cands if c not in base]
cur = list(base)
best = cv(design(F, cur), res, mover, games, teams)
print(f"base {best:.5f}", flush=True)
for r in range(int(sys.argv[3]) if len(sys.argv) > 3 else 6):
    scores = []
    for c in cands:
        if c in cur:
            continue
        scores.append((cv(design(F, cur + [c]), res, mover, games, teams), c))
    scores.sort()
    print(" ".join(f"{c}:{(l - best) * 1e4:+.1f}" for l, c in scores[:10]), flush=True)
    if scores[0][0] >= best - 1e-5:
        break
    best = scores[0][0]
    cur.append(scores[0][1])
    print(f"+ {scores[0][1]} -> {best:.5f}", flush=True)
G = design(F, cur)
w = fit(*make(G, res, mover, np.arange(len(a)), teams))
for n, v in zip(cur + (["tomove_team"] if teams else []), w):
    print(f"{n:>12} {v:8.4f}")
