#!/usr/bin/env python3
"""Train the board NNUE (src/engine/nnue.rs) on records from `ktools nnuedata`.

    python scripts/nnue/train.py --out data/kairos.nnue games/nnue/a games/nnue/b@2 ...

Each dataset is the prefix `ktools nnuedata` wrote (`prefix.rec/.idx/.brd/.ftr`), optionally
weighted (`prefix@w`). The network predicts the evaluation z (internal units, side to move's
view) and is trained so that sigmoid(z / K) matches lam * sigmoid(teacher / K) + (1 - lam) *
result, or just the result where a record has no teacher score. Validation holds out whole
games (every `--val-mod`th game number). `--parity prefix` loads `--init` and prints its
evaluation of the first records of `prefix`, for comparison with `ktools nnuerecs`.
"""
import argparse
import math
import os
import struct
import time
from concurrent.futures import ThreadPoolExecutor

import numpy as np
import torch

# nnue::ROLES (NNUE_ROLES for exports made with the past boards' roles).
ROLES = int(__import__('os').environ.get('NNUE_ROLES', 6))
# Dense inputs (nnue::ND); NNUE_ND for exports made with more of the handcrafted terms.
ND = int(__import__('os').environ.get('NNUE_ND', 2 * 54 + 2 * 30 + 4))
NR = 2 * 12 * 9 * 5 * 2 * 2 + 2 * 12 * 12 * 5 * 2  # relation features (nnue::NR)
MAGIC = b'KNNUE018'
# One head per bucket of the active timeline count (nnue::bucket): 1, 2, 3-4, 5 or more.
BUCKETS, LINES = 4, ND - 4
REC = np.dtype([('h', '<f4', 4), ('d', '<i2', ND)])
BRD = np.dtype([('rec', '<u4'), ('role', '<u2'), ('n', '<u2'), ('off', '<u8')])


IDX = np.dtype([('b', '<u8'), ('r', '<u8')])

# King-zone features (trainer-only experiment, docs/design/king_aware_nnue.md option A): per board
# and view, what stands within 2 squares of each of that view's own royals: (kind, own/enemy,
# offset, royal rank class), empty in-board squares as (offset, rank class), and a flag for a
# board without an own royal. NNUE_ZONE=1 (or --zone) computes them in every batch.
ZONE = os.environ.get('NNUE_ZONE') == '1'
# Threat features (`ktools nnuedata` NNUE_THREATS: .tix/.thr next to the export; nnue::NT):
# enemy attacks on each own royal's square and neighbours, per board and view. NNUE_THREATS=1
# (or --threats) reads them into every batch.
THREATS = os.environ.get('NNUE_THREATS') == '1'
NT = 12 * 9 * 2 * 3
# Linked boards (`ktools nnuedata`: prefix.lnk, per board line * 8 + half-turns back, 255 none):
# each active timeline's latest board adds the embeddings of the position's other boards to its
# own, through one small matrix per link type (timelines apart 0, 1, 2+; half-turns back 0-4;
# nnue::NL).
NL = 3 * 5


def links(lnk, local, role):
    """(reader, sender, link type) of every linked pair of a batch's boards."""
    send, recv = np.nonzero(lnk != 255)[0], np.nonzero((lnk != 255) & (role < 3))[0]
    cnt = np.bincount(local[send], minlength=local[-1] + 1 if len(local) else 0)
    start = np.cumsum(cnt) - cnt
    i = np.repeat(recv, cnt[local[recv]])
    j = send[ranges(start[local[recv]], cnt[local[recv]])]
    i, j = i[i != j], j[i != j]
    li, lj = lnk[i].astype(np.int64), lnk[j].astype(np.int64)
    return i, j, np.minimum(np.abs((li >> 3) - (lj >> 3)), 2) * 5 + (lj & 7)


# Attack features (nnue::NA), computed on the training device: every piece a piece attacks or
# defends on its own board by a physical move, as (attacker kind and side, target kind and side,
# target square). Kinds are king, queen, bishop, knight, rook, pawn, the rare ones as the closest
# of these; unicorns and dragons are left out.
NA = 12 * 12 * 64
# Mobility features (nnue::NM), after the attacks: every piece but pawns by how many squares it can
# go to on its own board, as (kind and side, class of that count, square).
NM = 10 * 8 * 64
_MOBILITY = [0, 1, 2, 3, 3, 4, 4, 5, 5, 5, 6, 6, 6, 6] + [7] * 14
# Safety features (nnue::NS), after those: every piece by its cheapest attacker (none, pawn, bishop or
# knight, rook, queen, king) and its defence (none, by a piece, by a pawn) on its own board, as (kind
# and side, attacker * 3 + defence, square).
NS = 12 * 18 * 64
_PRICE = [5, 4, 2, 2, 3, 1]
# Check features (nnue::NC), after those: every square a queen, bishop, knight or rook can go to and
# check an enemy royal from, on its own board, as (kind, side, safe from capture, square).
NC = 4 * 2 * 2 * 64
# Special features (nnue::NU), after those: what a piece is besides its kind above, as (brawn, princess,
# royal queen, common king, then unmoved king, rook, pawn; side, square): board features from the 9th kind on.
NU = 7 * 2 * 64
NROWS = NA + NM + NS + NC + NU
_MERGED = [0, 1, 2, 3, 4, 5, -9, -9, 5, 1, 1, 0]
_RAYS = [(1, 1), (1, -1), (-1, 1), (-1, -1), (1, 0), (-1, 0), (0, 1), (0, -1)]
_JUMPS = [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)]


_ORTH, _DIAG = [(0, 1), (0, -1), (1, 0), (-1, 0)], [(1, 1), (1, -1), (-1, 1), (-1, -1)]
# Cross checks (nnue::NX): per role of an active timeline's latest board and side, the landings that
# check a royal of another board where the piece can be captured, those where it cannot, and the pieces
# that attack one already.
NX = 3 * 2 * 3


def shifted(x, dy, dx):
    """Bitboards (int64) with every square moved by (dy, dx)."""
    if dx:
        keep = sum(1 << f for f in range(max(dx, 0), 8 + min(dx, 0)))
        keep = sum(keep << 8 * r for r in range(8))
        x = (x << dx if dx > 0 else x >> -dx) & (keep - (1 << 64) if keep >> 63 else keep)
    return x << 8 * dy if dy > 0 else (x >> -8 * dy) & ((1 << 64 + 8 * dy) - 1) if dy < 0 else x


def cross_checks(b, maps):
    """Per record, over the active timelines' latest boards: the squares where a queen, bishop, knight or
    rook can land and check a royal of another board (at most 3 steps away through time and timelines),
    not checking one on its own board, and the pieces standing on such squares already (NX counts).
    `maps`: what `attack_features` returns."""
    cover, line, grid, royal = maps
    dev, n = grid.device, b['dense'].shape[0]
    role, lnk, rec, nb = b['role'].long(), b['lnk'].long(), b['board_rec'].long(), len(grid)
    bit = 1 << torch.arange(64, device=dev)
    pack = lambda m: (m * bit).sum(-1)
    used = lnk < 255
    tab = torch.full((n * 256 + 1,), nb, dtype=torch.long, device=dev)
    tab[(rec * 256 + lnk)[used]] = used.nonzero()[:, 0]
    lat = ((role < 3) & used).nonzero()[:, 0]
    r, ln = rec[lat], lnk[lat] >> 3
    end = torch.tensor([0, 2, 1], device=dev)[role[lat]]          # half-turns after the present
    ends = torch.full((n * 32,), -99, dtype=torch.long, device=dev)
    ends[r * 32 + ln] = end
    side = grid & 1
    royal = torch.cat([pack(royal), torch.zeros(2, 1, dtype=torch.long, device=dev)], 1)
    occ = torch.cat([pack(grid != -1), torch.full((1,), -1, dtype=torch.long, device=dev)])

    def at(s, dl, dw):
        v = end + 2 + (end % 2 != s).long()
        w, m = v + dw, ln + dl
        good = (m >= 0) & (m < 31)
        e = torch.where(good, ends[(r * 32 + m).clamp(0, n * 32 - 1)], -99)
        back = (e - w).clamp(min=0)
        good &= (e > -99) & (w <= e + 2 + (e % 2 != s).long()) & (back <= 4)
        return torch.where(good, tab[torch.where(good, (r * 32 + m) * 8 + back, n * 256)], nb)

    out = []
    for s in (0, 1):
        rook = torch.zeros(len(lat), dtype=torch.long, device=dev)
        bishop, queen, knight = rook, rook, rook
        for dl in (-1, 0, 1):
            for dt in (-1, 0, 1):
                if (dl, dt) in ((0, 0), (0, 1)):
                    continue
                ids = [at(s, dl * q, 2 * dt * q) for q in (1, 2, 3)]
                k, o = [royal[1 - s][x] for x in ids], [occ[x] for x in ids]

                def seen(dirs):
                    hit = torch.zeros_like(rook)
                    for dy, dx in dirs:
                        shut = torch.zeros_like(rook)
                        for q in (1, 2, 3):
                            hit = hit | shifted(k[q - 1], -dy * q, -dx * q) & ~shut
                            shut = shut | shifted(o[q - 1], -dy * q, -dx * q)
                    return hit
                still, orth = seen([(0, 0)]), seen(_ORTH)
                queen = queen | still | orth | seen(_DIAG)
                if dl and dt:
                    bishop = bishop | still
                else:
                    rook, bishop = rook | still, bishop | orth
                    for dy, dx in _ORTH:
                        knight = knight | shifted(k[0], 2 * dy, 2 * dx) | shifted(k[1], dy, dx)
        for dl, dt in ((1, 2), (1, -2), (-1, 2), (-1, -2), (2, 1), (2, -1), (-2, 1), (-2, -1)):
            knight = knight | royal[1 - s][at(s, dl, 2 * dt)]
        own = pack((grid[lat] != -1) & (side[lat] == s))
        foe = pack(cover[1 - s::2, lat].any(0))
        diag, orth, jump = (pack(line[i, 1 - s, lat]) for i in range(3))
        parts = [0, 0, 0]
        for i, (z, same) in enumerate(((queen, diag | orth), (bishop, diag), (knight, jump), (rook, orth))):
            go = pack(cover[(i + 1) * 2 + s, lat]) & z & ~own & ~same
            for j, x in enumerate((go & foe, go & ~foe, pack(grid[lat] == (i + 1) * 2 + s) & z)):
                parts[j] = parts[j] + ((x[:, None] >> torch.arange(64, device=dev)) & 1).sum(1)
        out += parts
    x = torch.zeros(n * 3, 6, dtype=torch.long, device=dev).index_add_(0, r * 3 + role[lat], torch.stack(out, 1))
    return x.view(n, NX)


def cross_counts(b, maps):
    """The cross checks of batch `b`, the engine's own where it has them."""
    return b['xc'] if bool((b['xc'][:, 0] >= 0).all()) else cross_checks(b, maps)


def cross_inputs(c):
    """Head inputs (at scale ONE) of the counts `c`: the count, then whether there is any."""
    return torch.cat([c.clamp(max=15) * 32, (c > 0) * ONE], 1)


def attack_features(own, offsets, heights):
    """(own view's features, other view's, offsets) of boards given their own-view features, and the maps
    for `cross_checks`: per board and square, what each kind and side attacks, from where each side's
    royals can be checked, what stands there and which are royals."""
    dev, nb = own.device, len(offsets)
    board = torch.repeat_interleave(torch.arange(nb, device=dev), torch.diff(offsets, append=offsets.new_tensor([len(own)])))
    piece = own < NK * 128
    on = (own >= 8 * 128) & (own < 8 * 128 + NU)
    special, ub = own[on] - 8 * 128, board[on]
    f, board = own[piece], board[piece]
    y, x = (f >> 3) & 7, f & 7
    code = torch.tensor([k * 2 + e for k in _MERGED for e in (0, 1)], device=dev)[f >> 6]
    # A mailbox with a margin of 2: -1 empty, -2 outside, -4 or -3 a piece left out (by side).
    grid = torch.full((nb, 12 * 12), -2, dtype=torch.int16, device=dev)
    inside = (torch.arange(8, device=dev)[:, None] * 12 + torch.arange(8, device=dev)[None] + 26).flatten()
    grid[:, inside] = -1
    grid = grid.flatten()
    at = board * 144 + 26 + y * 12 + x
    grid[at] = torch.where(code < 0, ((f >> 6) & 1) - 4, code).to(torch.int16)
    kind, enemy = code >> 1, code & 1
    diag, orth, king, pawn = (kind == 1) | (kind == 2), (kind == 1) | (kind == 4), kind == 0, kind == 5
    boards, feats = [], []
    reach = torch.zeros_like(code)
    here = torch.zeros(nb * 144, dtype=torch.int64, device=dev)
    here[at] = torch.arange(len(at), device=dev)
    hits, moves = [], []

    def add(src, to, hit):
        reach.index_add_(0, src, ((hit == -1) | (hit != -2) & (hit & 1 != enemy[src])).long())
        on = hit != -2
        moves.append(code[src[on]] * nb * 144 + to[on])
        ok = hit >= 0
        src, to, hit = src[ok], to[ok], hit[ok].long()
        hits.append((src, here[to]))
        c = to - board[src] * 144 - 26
        boards.append(board[src])
        feats.append((code[src] * 12 + hit) * 64 + torch.div(c, 12, rounding_mode='floor') * 8 + c % 12)

    for k, (dy, dx) in enumerate(_RAYS):
        d = dy * 12 + dx
        slide = diag if k < 4 else orth
        near = king | (pawn & (enemy == (dy < 0))) if k < 4 else king
        src = (slide | near).nonzero()[:, 0]
        to = at[src] + d
        hit = grid[to]
        add(src, to, hit)
        for _ in range(6):
            go = (hit == -1) & slide[src]
            src, to = src[go], to[go] + d
            hit = grid[to]
            add(src, to, hit)
    src = (kind == 3).nonzero()[:, 0]
    for dy, dx in _JUMPS:
        to = at[src] + dy * 12 + dx
        add(src, to, grid[to])
    b, f = torch.cat(boards), torch.cat(feats)
    sq, pair = f & 63, f >> 6
    other = ((torch.div(pair, 12, rounding_mode='floor') ^ 1) * 12 + (pair % 12 ^ 1)) * 64 + (heights[b] - 1 - (sq >> 3)) * 8 + (sq & 7)
    # Safety: the cheapest attacker and the best defender of every piece.
    src, to = (torch.cat(v) for v in zip(*hits))
    price, foe = torch.tensor(_PRICE, device=dev)[kind[src]], enemy[src] != enemy[to]
    low = torch.full_like(code, 6).scatter_reduce_(0, to[foe], price[foe], 'amin') % 6
    held = torch.zeros_like(code).scatter_reduce_(0, to[~foe], 1 + (price[~foe] == 1).long(), 'amax')
    m = code >= 0
    own_s, other_s = (NA + NM + ((code[m] ^ e) * 18 + (low * 3 + held)[m]) * 64 for e in (0, 1))
    b = torch.cat([b, board[m]])
    f = torch.cat([f, own_s + y[m] * 8 + x[m]])
    other = torch.cat([other, other_s + (heights[board[m]] - 1 - y[m]) * 8 + x[m]])
    m = (code >= 0) & (code < 10)
    code, level = code[m], torch.tensor(_MOBILITY, device=dev)[reach[m]]
    own_m, other_m = ((code ^ e) * 8 + level for e in (0, 1))
    b = torch.cat([b, board[m]])
    f = torch.cat([f, NA + own_m * 64 + y[m] * 8 + x[m]])
    other = torch.cat([other, NA + other_m * 64 + (heights[board[m]] - 1 - y[m]) * 8 + x[m]])
    # Checks: what each kind and side attacks, and from where each side's royals can be checked
    # (by a diagonal, a line and a knight).
    cover = torch.zeros(12 * nb * 144, dtype=torch.bool, device=dev)
    cover[torch.cat(moves)] = True
    cover = cover.view(12, -1)
    lines = torch.zeros(3, 2, nb * 144, dtype=torch.bool, device=dev)
    royal = torch.isin(own[piece] >> 7, torch.tensor(ROYAL_KINDS, device=dev))
    side, start = (own[piece] >> 6 & 1)[royal], at[royal]
    royals = torch.zeros(2, nb * 144, dtype=torch.bool, device=dev)
    royals[side, start] = True
    for k, (dy, dx) in enumerate(_RAYS + _JUMPS):
        who, to = side, start
        for _ in range(7 if k < 8 else 1):
            to = to + dy * 12 + dx
            hit = grid[to]
            on = hit != -2
            lines[k >> 2 if k < 8 else 2, who[on], to[on]] = True
            who, to = who[hit == -1], to[hit == -1]
    for e in (0, 1):
        land = (grid == -1) | (grid != -2) & (grid & 1 != e)
        safe = ~cover[1 - e::2].any(0)
        diag, orth, jump = lines[:, 1 - e]
        for k, z in enumerate((diag | orth, diag, jump, orth)):
            to = (cover[(k + 1) * 2 + e] & z & land).nonzero()[:, 0]
            c, on = to % 144 - 26, torch.div(to, 144, rounding_mode='floor')
            row, y, x = (k * 2 + e) * 2 + safe[to].long(), torch.div(c, 12, rounding_mode='floor'), c % 12
            b = torch.cat([b, on])
            f = torch.cat([f, NA + NM + NS + row * 64 + y * 8 + x])
            other = torch.cat([other, NA + NM + NS + (row ^ 2) * 64 + (heights[on] - 1 - y) * 8 + x])
    b = torch.cat([b, ub])
    f = torch.cat([f, NA + NM + NS + NC + special])
    sq = special & 63
    other = torch.cat([other, NA + NM + NS + NC + ((special >> 6) ^ 1) * 64 + (heights[ub] - 1 - (sq >> 3)) * 8 + (sq & 7)])
    b, order = torch.sort(b)
    n = torch.bincount(b, minlength=nb)
    maps = (cover.view(12, nb, 144)[:, :, inside], lines.view(3, 2, nb, 144)[:, :, :, inside], grid.view(nb, 144)[:, inside], royals.view(2, nb, 144)[:, :, inside])
    return f[order], other[order], torch.cumsum(n, 0) - n, maps


TIX = np.dtype([('off', '<u8'), ('na', '<u2'), ('nb', '<u2')])
NK = 12                      # nnue::KINDS
ROYAL_KINDS = (0, 10)        # king, royal queen
NZ = NK * 2 * 25 * 3 + 25 * 3 + 1
_DY, _DX = np.divmod(np.arange(25), 5)
_DY, _DX = _DY - 2, _DX - 2


def zone_features(feats, counts, heights):
    """Zone feature lists of boards whose board features are `feats` (concatenated, `counts`
    per board), heights `heights`: (features, per-board offsets)."""
    nb = len(counts)
    board = np.repeat(np.arange(nb), counts)
    piece = feats < NK * 128
    f, bo = feats[piece], board[piece]
    code, sq = f >> 6, f & 63            # code = kind * 2 + rel
    grid = np.full((nb, 64), -1, dtype=np.int64)
    grid[bo, sq] = code
    royal = ((code >> 1) == ROYAL_KINDS[0]) | ((code >> 1) == ROYAL_KINDS[1])
    royal &= (code & 1) == 0
    rb, rs = bo[royal], sq[royal]
    r, c = rs >> 3, rs & 7
    rc = np.minimum(r, 2)
    rr, cc = r[:, None] + _DY[None, :], c[:, None] + _DX[None, :]
    ok = (rr >= 0) & (rr < heights[rb][:, None]) & (cc >= 0) & (cc < 8)
    g = grid[rb[:, None], np.clip(rr, 0, 7) * 8 + np.clip(cc, 0, 7)]
    off = np.arange(25)[None, :]
    z = np.where(g >= 0, (g * 25 + off) * 3 + rc[:, None], NK * 2 * 25 * 3 + off * 3 + rc[:, None])
    zb = np.broadcast_to(rb[:, None], z.shape)[ok]
    z = z[ok]
    kingless = np.setdiff1d(np.arange(nb), rb)
    zb = np.concatenate([zb, kingless])
    z = np.concatenate([z, np.full(len(kingless), NZ - 1)])
    order = np.argsort(zb, kind='stable')
    n = np.bincount(zb, minlength=nb)
    return z[order].astype(np.int64), np.concatenate([[0], np.cumsum(n)[:-1]]).astype(np.int64)


class Records:
    """Records with their boards, board features and relation features (`ktools nnuedata`)."""

    def batch(self, rows):
        """Tensors of records `rows` (sorted): head, dense, and the boards' features."""
        rows = np.asarray(rows, dtype=np.int64)
        rec = self.rec[rows]
        idx, nidx = self.idx[rows], self.idx[np.minimum(rows + 1, self.n - 1)]
        last = rows + 1 >= self.n
        first = idx['b'].astype(np.int64)
        nxt = np.where(last, len(self.brd), nidx['b'].astype(np.int64))
        r0 = idx['r'].astype(np.int64)
        rn = np.where(last, len(self.rel), nidx['r'].astype(np.int64)) - r0
        if len(self.rel) == 0:
            r0, rn = np.zeros_like(r0), np.zeros_like(r0)
        rel = self.rel[ranges(r0, rn)].astype(np.int64)
        rel_offsets = np.concatenate([[0], np.cumsum(rn)[:-1]]).astype(np.int64)
        counts = nxt - first
        board_rows = ranges(first, counts)
        brd = self.brd[board_rows]
        local = np.repeat(np.arange(len(rows)), counts)
        n = brd['n'].astype(np.int64)
        off = brd['off'].astype(np.int64)
        own = self.ftr[ranges(off, n)].astype(np.int64)
        if self.one_view:
            # The other colour's view (nnue::other_view): own/enemy swapped, ranks mirrored.
            h = np.repeat((brd['role'] >> 8).astype(np.int64), n)
            s = own & 63
            other = (((own >> 6) ^ 1) << 6) + (s & 7) + 8 * (h - 1 - (s >> 3))
        else:
            other = self.ftr[ranges(off + n, n)].astype(np.int64)
        offsets = np.concatenate([[0], np.cumsum(n)[:-1]]).astype(np.int64)
        extra = {}
        if THREATS:
            t = self.tix[board_rows]
            na, nb_ = t['na'].astype(np.int64), t['nb'].astype(np.int64)
            to = t['off'].astype(np.int64)
            ta = self.thr[ranges(to, na)].astype(np.int64)
            tb = self.thr[ranges(to + na, nb_)].astype(np.int64)
            extra.update({'town': torch.from_numpy(ta), 'town_off': torch.from_numpy(np.concatenate([[0], np.cumsum(na)[:-1]]).astype(np.int64)),
                          'tother': torch.from_numpy(tb), 'tother_off': torch.from_numpy(np.concatenate([[0], np.cumsum(nb_)[:-1]]).astype(np.int64))})
        if ZONE:
            hb = (brd['role'] >> 8).astype(np.int64)
            zo, zoo = zone_features(own, n, hb)
            zt, zto = zone_features(other, n, hb)
            extra.update({'zown': torch.from_numpy(zo), 'zown_off': torch.from_numpy(zoo),
                          'zother': torch.from_numpy(zt), 'zother_off': torch.from_numpy(zto)})
        i, j, t = links(self.lnk[board_rows], local, brd['role'] & 0xff)
        extra.update({'lnk': torch.from_numpy(self.lnk[board_rows]), 'lto': torch.from_numpy(i), 'lfrom': torch.from_numpy(j), 'lt': torch.from_numpy(t)})
        # The engine's cross checks (.xc), else -1: `cross_checks` counts them from the boards of the
        # export, which end 4 half-turns back.
        extra['xc'] = torch.from_numpy(np.array(self.xc[rows], dtype=np.int64) if self.xc is not None else np.full((len(rows), NX), -1))
        return {**extra,
            'head': torch.from_numpy(np.ascontiguousarray(rec['h'])),
            'dense': torch.from_numpy(rec['d'].astype(np.float32)),
            'own': torch.from_numpy(own), 'other': torch.from_numpy(other),
            'offsets': torch.from_numpy(offsets),
            'board_rec': torch.from_numpy(local), 'role': torch.from_numpy((brd['role'] & 0xff).astype(np.int64)),
            'height': torch.from_numpy((brd['role'] >> 8).astype(np.int64)),
            'rel': torch.from_numpy(rel), 'rel_offsets': torch.from_numpy(rel_offsets),
        }


class Data(Records):
    """One `nnuedata` export, memory-mapped."""

    def __init__(self, spec, relations=True):
        prefix, _, w = spec.partition('@')
        self.weight = float(w or 1)
        self.rec = np.memmap(prefix + '.rec', dtype=REC, mode='r')
        self.idx = np.memmap(prefix + '.idx', dtype=IDX, mode='r')
        # A network without relations never reads them (an empty file stands in).
        self.rel = np.memmap(prefix + '.rel', dtype='<u2', mode='r') if relations else np.zeros(0, dtype='<u2')
        self.brd = np.memmap(prefix + '.brd', dtype=BRD, mode='r')
        # One view stored (.ft1, the other computed) or, in older exports, both (.ftr).
        self.one_view = os.path.exists(prefix + '.ft1')
        self.ftr = np.memmap(prefix + ('.ft1' if self.one_view else '.ftr'), dtype='<u2', mode='r')
        self.n = len(self.rec)
        self.lnk = np.memmap(prefix + '.lnk', dtype=np.uint8, mode='r')
        self.xc = np.memmap(prefix + '.xc', dtype='<i2', mode='r').reshape(self.n, NX) if os.path.exists(prefix + '.xc') else None
        if THREATS:
            self.tix = np.memmap(prefix + '.tix', dtype=TIX, mode='r')
            self.thr = np.memmap(prefix + '.thr', dtype='<u2', mode='r') if os.path.getsize(prefix + '.thr') else np.zeros(0, dtype='<u2')

    def block(self, a, b):
        """Records a..b read into memory (one sequential read of each file), as `Records`."""
        return Block(self, a, b)


class Block(Records):
    def __init__(self, d, a, b):
        self.weight, self.one_view = d.weight, d.one_view
        self.rec = np.array(d.rec[a:b])
        idx = np.array(d.idx[a:b])
        b0, r0 = int(idx[0]['b']), int(idx[0]['r'])
        b1 = int(d.idx[b]['b']) if b < d.n else len(d.brd)
        r1 = int(d.idx[b]['r']) if b < d.n else len(d.rel)
        if len(d.rel) == 0:
            r0 = r1 = 0
        self.brd = np.array(d.brd[b0:b1])
        f0 = int(self.brd[0]['off']) if len(self.brd) else 0
        f1 = int(self.brd[-1]['off']) + (1 if d.one_view else 2) * int(self.brd[-1]['n']) if len(self.brd) else 0
        self.ftr = np.array(d.ftr[f0:f1])
        self.rel = np.array(d.rel[r0:r1])
        self.lnk = np.array(d.lnk[b0:b1])
        self.xc = None if d.xc is None else np.array(d.xc[a:b])
        self.brd['off'] -= f0
        if THREATS:
            self.tix = np.array(d.tix[b0:b1])
            if len(self.tix):
                t0 = int(self.tix[0]['off'])
                t1 = int(self.tix[-1]['off']) + int(self.tix[-1]['na']) + int(self.tix[-1]['nb'])
                self.thr = np.array(d.thr[t0:t1])
                self.tix['off'] -= t0
            else:
                self.thr = np.zeros(0, dtype='<u2')
        self.idx = np.empty(len(idx), dtype=IDX)
        self.idx['b'] = idx['b'] - b0
        self.idx['r'] = idx['r'] - r0 if len(d.rel) else 0
        self.n = b - a


def ranges(starts, counts):
    """The concatenated index ranges [s, s + c)."""
    counts = np.asarray(counts, dtype=np.int64)
    total = int(counts.sum())
    if total == 0:
        return np.zeros(0, dtype=np.int64)
    ends = np.cumsum(counts)
    base = np.repeat(np.asarray(starts, dtype=np.int64) - (ends - counts), counts)
    return base + np.arange(total, dtype=np.int64)


def bucket(lines):
    """nnue::bucket of the active timeline counts `lines`."""
    return (lines > 1).long() + (lines > 2).long() + (lines > 4).long()


class Net(torch.nn.Module):
    def __init__(self, acc, emb, hidden, racc, use_dense, dense_mul, out_scale, pool_max=False):
        super().__init__()
        self.acc, self.emb, self.hidden, self.racc, self.use_dense = acc, emb, hidden, racc, use_dense
        # Each role's boards pooled by sum, and with `pool_max` by elementwise max as well: a
        # sum dilutes the one board that decides (a mate on any board loses) among the rest.
        self.pool_max = pool_max
        self.heads = 1
        self.rel = torch.nn.EmbeddingBag(NR, max(racc, 1), mode='sum')  # unused when racc is 0
        self.rb = torch.nn.Parameter(torch.full((max(racc, 1),), 0.1))
        self.b1 = torch.nn.Parameter(torch.zeros(acc))
        self.att = torch.nn.EmbeddingBag(NROWS, acc, mode='sum')
        self.l2 = torch.nn.Linear(2 * acc, emb)
        self.link = torch.nn.Linear(emb, NL * emb)
        self.lh = torch.nn.Linear(ROLES * emb * (2 if pool_max else 1) + ROLES + racc + ND + 2 * NX, hidden)
        self.lo = torch.nn.Linear(hidden, 1)
        self.register_buffer('dense_mul', torch.as_tensor(dense_mul, dtype=torch.float32))
        self.out_scale = out_scale
        with torch.no_grad():
            self.rel.weight.normal_(0, 0.05)
            self.b1.fill_(0.1)
            # Attack and link weights start at zero.
            self.att.weight.zero_()
            self.link.weight.zero_()
            self.link.bias.zero_()

    def add_zone(self):
        """King-zone rows, zero: the network's output is unchanged until they train."""
        self.zone = torch.nn.EmbeddingBag(NZ, self.acc, mode='sum')
        with torch.no_grad():
            self.zone.weight.zero_()

    def add_pool_max(self):
        """Turns on max pooling for a net trained without it: the head's max columns start at
        zero, so the net evaluates exactly as before until they train."""
        k = ROLES * self.emb
        old = self.lh
        lh = torch.nn.Linear(old.in_features + k, old.out_features)
        with torch.no_grad():
            lh.weight.zero_()
            lh.weight[:, :k] = old.weight[:, :k]
            lh.weight[:, 2 * k:] = old.weight[:, k:]
            lh.bias.copy_(old.bias)
        self.lh = lh
        self.pool_max = True

    def add_buckets(self):
        """One copy of the head per bucket: the output is unchanged until they train apart."""
        lh, lo = self.lh, self.lo
        self.heads = BUCKETS
        self.lh = torch.nn.Linear(lh.in_features, lh.out_features * BUCKETS)
        self.lo = torch.nn.Linear(self.hidden, BUCKETS)
        with torch.no_grad():
            self.lh.weight.copy_(lh.weight.repeat(BUCKETS, 1))
            self.lh.bias.copy_(lh.bias.repeat(BUCKETS))
            self.lo.weight.copy_(lo.weight.repeat(BUCKETS, 1))
            self.lo.bias.copy_(lo.bias.repeat(BUCKETS))

    def add_threats(self):
        """Threat rows, zero: the network's output is unchanged until they train."""
        self.thr = torch.nn.EmbeddingBag(NT, self.acc, mode='sum')
        with torch.no_grad():
            self.thr.weight.zero_()

    def forward(self, b):
        fo, ft, off, maps = attack_features(b['own'], b['offsets'], b['height'])
        s_own, s_other = self.att(fo, off), self.att(ft, off)
        if hasattr(self, 'thr'):
            s_own = s_own + self.thr(b['town'], b['town_off'])
            s_other = s_other + self.thr(b['tother'], b['tother_off'])
        if hasattr(self, 'zone'):
            s_own = s_own + self.zone(b['zown'], b['zown_off'])
            s_other = s_other + self.zone(b['zother'], b['zother_off'])
        a_own = torch.clamp(s_own + self.b1, 0, 1)
        a_other = torch.clamp(s_other + self.b1, 0, 1)
        e = self.l2(torch.cat([a_own, a_other], 1))
        m = self.link(torch.clamp(e, 0, 1)).view(len(e), NL, self.emb)
        e = torch.clamp(e.index_add(0, b['lto'], m[b['lfrom'], b['lt']]), 0, 1)
        n = b['dense'].shape[0]
        slot = b['board_rec'] * ROLES + b['role']
        pooled = torch.zeros(n * ROLES, self.emb, device=e.device).index_add_(0, slot, e)
        counts = torch.zeros(n * ROLES, device=e.device).index_add_(0, slot, torch.ones_like(slot, dtype=torch.float32))
        r = torch.clamp(self.rel(b['rel'], b['rel_offsets']) + self.rb, 0, 1)[:, :self.racc]
        d = b['dense'] * self.dense_mul if self.use_dense else torch.zeros_like(b['dense'])
        parts = [pooled.view(n, ROLES * self.emb)]
        if self.pool_max:
            # (Embeddings are >= 0, so a role without boards keeps the zeros it starts from.)
            mx = torch.zeros(n * ROLES, self.emb, device=e.device).scatter_reduce(0, slot.unsqueeze(1).expand(-1, self.emb), e, reduce='amax', include_self=True)
            parts.append(mx.view(n, ROLES * self.emb))
        x = torch.cat(parts + [counts.view(n, ROLES), r, d], 1)
        x = torch.cat([x, cross_inputs(cross_counts(b, maps)).to(x.dtype) / ONE], 1)
        h = torch.clamp(self.lh(x), 0, 1)
        if self.heads > 1:
            k = bucket(b['dense'][:, LINES])
            h = h.view(n, self.heads, self.hidden)[torch.arange(n, device=h.device), k]
            return ((h * self.lo.weight[k]).sum(1) + self.lo.bias[k]) * self.out_scale
        return self.lo(h).squeeze(1) * self.out_scale

    def clip(self):
        """Keep the weights inside what the engine's integers hold (i8 at scale 64 after the
        first layer; first-layer accumulators inside i16)."""
        with torch.no_grad():
            # i8 at scale ONE << FINE; the checks have two rows each in the engine.
            top = 127 / (ONE << FINE)
            self.att.weight.clamp_(-2 * top, 2 * top)
            for rows in (self.att.weight[:CHECKS], self.att.weight[CHECKS + NC:]):
                rows.clamp_(-top, top)
            for m in ('zone', 'thr'):
                if hasattr(self, m):
                    getattr(self, m).weight.clamp_(-FT_MAX, FT_MAX)
            self.b1.clamp_(-FT_MAX, FT_MAX)
            self.rel.weight.clamp_(-200, 200)
            for w in (self.l2.weight, self.lh.weight, self.link.weight):
                w.clamp_(-127 / 64, 127 / 64)

    def quantize(self):
        """The engine's integer model (src/engine/nnue.rs, KNNUE018), as numpy arrays."""
        g = lambda t: t.detach().cpu().double().numpy()
        r = lambda a: np.floor(a + 0.5).astype(np.int64)
        q = {
            'ft_b': r(g(self.b1) * (ONE << FINE)).astype(np.int16) + np.int16(1 << (FINE - 1)),
            'att_w': r(g(self.att.weight) * (ONE << FINE)).astype(np.int16),
            'l2_w': np.clip(r(g(self.l2.weight).T * 64), -128, 127).astype(np.int8),
            'l2_b': r(g(self.l2.bias) * ONE * 64).astype(np.int32),
            'link_w': np.clip(r(np.stack(np.split(g(self.link.weight), NL)).transpose(0, 2, 1) * 64), -128, 127).astype(np.int8),
            'link_b': r(g(self.link.bias) * ONE * 64).astype(np.int32),
            'rel_w': r(g(self.rel.weight)[:, :self.racc] * ONE).astype(np.int16),
            'rel_b': r(g(self.rb)[:self.racc] * ONE).astype(np.int32),
            'dense_m': r(g(self.dense_mul) * ONE * (1 << FIX)).astype(np.int32),
            'head_w': np.clip(r(np.stack(np.split(g(self.lh.weight), self.heads)).transpose(0, 2, 1) * (1 << HEAD_SHIFT)), -32767, 32767).astype(np.int16),
            'head_b': r(g(self.lh.bias) * ONE * (1 << HEAD_SHIFT)).astype(np.int32),
            'out_w': r(g(self.lo.weight).reshape(-1) * 64).astype(np.int32),
            'out_b': r(g(self.lo.bias) * ONE * 64).astype(np.int32),
            'out_q': int(r(np.array(self.out_scale / (ONE * 64) * (1 << FIX)))),
        }
        q.update(acc=self.acc, emb=self.emb, hidden=self.hidden, racc=self.racc, use_dense=self.use_dense, pool_max=self.pool_max, heads=self.heads)
        return q

    def to_bytes(self):
        return qbytes(self.quantize())


FT_MAX = 1.9       # |bias of the first layer|, and |zone or threat weight|
ONE = 127          # nnue::ONE
FINE = 2           # nnue::FINE
CHECKS = NA + NM + NS   # the first check row
SHIFT = 6          # nnue::SHIFT
HEAD_SHIFT = 8     # nnue::HEAD_SHIFT
FIX = 16           # nnue::FIX


def qbytes(q):
    assert not q.get('pool_max'), 'max pooling has no engine format'
    out = bytearray(MAGIC)
    out += struct.pack('<11I', NROWS + NC, q['acc'], q['emb'], ROLES, ND, q['hidden'], NR, q['racc'], int(q['use_dense']), q['heads'], NL)
    att = q['att_w'].reshape(NROWS, q['acc'])
    chk = att[CHECKS:CHECKS + NC]
    att = np.concatenate([att[:CHECKS], chk >> 1, chk - (chk >> 1), att[CHECKS + NC:]])
    assert np.abs(att).max() <= 127, 'an attack row past i8'
    q = dict(q, att_w=att.astype(np.int8))
    for k in ('ft_b', 'att_w', 'l2_w', 'l2_b', 'link_w', 'link_b', 'rel_w', 'rel_b', 'dense_m', 'head_w', 'head_b', 'out_w', 'out_b'):
        out += np.ascontiguousarray(q[k]).astype(q[k].dtype.newbyteorder('<')).tobytes()
    out += struct.pack('<i', q['out_q'])
    return bytes(out)


def shr_round(x, bits):
    return (x + (1 << (bits - 1))) >> bits


def qforward(q, b):
    """The engine's integer evaluation of batch `b` (numpy, exact): what Rust computes."""
    acc, emb, hid = q['acc'], q['emb'], q['hidden']
    nb = len(b['offsets'])
    fo, ft, fb, *maps = attack_features(b['own'], b['offsets'], b['height'])
    fo, ft, fb = fo.numpy(), ft.numpy(), fb.numpy()
    fb, attw = np.append(fb, len(fo)), q['att_w'].reshape(NROWS, acc).astype(np.int64)
    out_e = np.zeros((nb, emb), dtype=np.int64)
    for k in range(nb):
        a = []
        for att in (fo, ft):
            s = q['ft_b'].astype(np.int64) + attw[att[fb[k]:fb[k + 1]]].sum(0)
            assert np.all(np.abs(s) <= 32767), 'accumulator past i16'
            a.append(np.clip(s >> FINE, 0, ONE))
        a = np.concatenate(a)
        out_e[k] = (q['l2_b'].astype(np.int64) + a @ q['l2_w'].reshape(2 * acc, emb).astype(np.int64)) >> SHIFT
    tell = q['link_b'].reshape(1, NL, emb) + np.einsum('bi,tie->bte', np.clip(out_e, 0, ONE), q['link_w'].reshape(NL, emb, emb).astype(np.int64))
    told = np.zeros((nb, emb), dtype=np.int64)
    np.add.at(told, b['lto'].numpy(), tell[b['lfrom'].numpy(), b['lt'].numpy()])
    out_e = np.clip(out_e + (told >> SHIFT), 0, ONE)
    n = b['dense'].shape[0]
    rec, role = b['board_rec'].numpy(), b['role'].numpy()
    pooled = np.zeros((n, ROLES, emb), dtype=np.int64)
    counts = np.zeros((n, ROLES), dtype=np.int64)
    np.add.at(pooled, (rec, role), out_e)
    np.add.at(counts, (rec, role), 1)
    parts = [np.minimum(pooled.reshape(n, ROLES * emb), 32767)]
    if q.get('pool_max'):
        maxed = np.zeros((n, ROLES, emb), dtype=np.int64)
        np.maximum.at(maxed, (rec, role), out_e)
        parts.append(maxed.reshape(n, ROLES * emb))
    racc = q['racc']
    relw = q['rel_w'].reshape(NR, racc).astype(np.int64)
    rel, ro = b['rel'].numpy(), np.append(b['rel_offsets'].numpy(), len(b['rel']))
    ract = np.stack([np.clip(q['rel_b'].astype(np.int64) + relw[rel[ro[i]:ro[i + 1]]].sum(0), 0, ONE) for i in range(n)]) if racc else np.zeros((n, 0), dtype=np.int64)
    d = b['dense'].numpy().astype(np.int64)
    if not q['use_dense']:
        d = np.zeros_like(d)
    dq = np.where(d != 0, np.clip(shr_round(d * q['dense_m'].astype(np.int64), FIX), -32767, 32767), 0)
    x = np.concatenate(parts + [np.minimum(counts * ONE, 32767), ract, dq, cross_inputs(cross_counts(b, *maps)).numpy()], 1)
    k = bucket(b['dense'][:, LINES]).numpy() if q['heads'] > 1 else np.zeros(n, dtype=np.int64)
    s = q['head_b'].reshape(-1, hid)[k].astype(np.int64) + np.einsum('ni,nih->nh', x, q['head_w'].reshape(q['heads'], -1, hid).astype(np.int64)[k])
    h = np.clip(s >> HEAD_SHIFT, 0, ONE)
    o = q['out_b'][k] + (h * q['out_w'].reshape(-1, hid)[k].astype(np.int64)).sum(1)
    return shr_round(o * q['out_q'], FIX)


def save(net, out):
    """The engine's file, and the float checkpoint (`out`.pt) to resume or check from. A net with
    king-zone rows has no engine format yet: only the checkpoint."""
    if not hasattr(net, 'zone') and not hasattr(net, 'thr'):
        open(out, 'wb').write(net.to_bytes())
    torch.save({'zone': hasattr(net, 'zone'), 'thr': hasattr(net, 'thr'), 'acc': net.acc, 'emb': net.emb, 'hidden': net.hidden, 'racc': net.racc, 'use_dense': net.use_dense, 'out_scale': net.out_scale, 'pool_max': getattr(net, 'pool_max', False), 'heads': net.heads,
                'state': net.state_dict()}, out + '.pt')


def load(path):
    c = torch.load(path, map_location='cpu')
    net = Net(c['acc'], c['emb'], c['hidden'], c['racc'], c['use_dense'], np.zeros(ND), c['out_scale'], c.get('pool_max', False))
    if c.get('heads', 1) > 1:
        net.add_buckets()
    if c.get('zone'):
        net.add_zone()
    if c.get('thr'):
        net.add_threats()
    net.load_state_dict(c['state'])
    return net


def to(b, dev):
    return {k: v.to(dev, non_blocking=True) for k, v in b.items()}


def target(head, k, lam):
    """The training target and which records have one: the teacher's expected score mixed with
    the result; either alone where the other is missing (NaN: no score, or a game cut off by
    the action limit); none where both are."""
    teacher, result = head[:, 0], head[:, 1]
    q = torch.sigmoid(teacher / k)
    no_t, no_r = torch.isnan(teacher), torch.isnan(result)
    y = torch.where(no_t, result, torch.where(no_r, q, lam * q + (1 - lam) * result))
    return torch.nan_to_num(y), ~(no_t & no_r)


def added(head):
    """What quiescence adds to the static evaluation of a search position with captures pending
    (`ktools leafgen` LEAF_ALL: negative game number, the gain in the ply field); 0 elsewhere."""
    return torch.where(head[:, 2] < 0, head[:, 3], torch.zeros_like(head[:, 3])).clamp(-20000, 20000)


BLOCK = 1 << 20  # records read at once (and shuffled among)


def blocks_of(d):
    return [(a, min(a + BLOCK, d.n)) for a in range(0, d.n, BLOCK)]


def epoch_batches(plan, rng, args):
    """(block, sorted rows) of one epoch's training batches. With --mix K, K blocks are open at
    once and each batch comes from one of them at random (by rows left), so consecutive batches
    mix exports and games instead of running through one block at a time."""
    load = lambda x: x[0].block(x[1], x[2])
    if args.mix <= 1:
        for blk in prefetched(plan, load):
            rows = rng.permutation(np.nonzero(~is_val(blk.rec, args.val_mod))[0])
            for j in range(0, len(rows), args.batch):
                yield blk, np.sort(rows[j:j + args.batch])
        return
    src = prefetched(plan, load)
    active = []

    def refill():
        while len(active) < args.mix:
            blk = next(src, None)
            if blk is None:
                return
            rows = rng.permutation(np.nonzero(~is_val(blk.rec, args.val_mod))[0])
            if len(rows):
                active.append([blk, rows, 0])

    refill()
    while active:
        left = np.array([len(a[1]) - a[2] for a in active], dtype=np.float64)
        i = int(rng.choice(len(active), p=left / left.sum()))
        blk, rows, pos = active[i]
        active[i][2] = pos + args.batch
        yield blk, np.sort(rows[pos:pos + args.batch])
        if active[i][2] >= len(rows):
            active.pop(i)
            refill()


def is_val(rec, val_mod):
    return (rec['h'][:, 2].astype(np.int64) % val_mod) == 0


def dense_scale(data, n=200000):
    """1 / spread of each dense input over the first block's records of each dataset."""
    x = np.concatenate([np.asarray(d.rec['d'][:min(n, d.n)], dtype=np.float32) for d in data])
    return 1.0 / np.maximum(x.std(0), 1.0)


def prefetched(plan, load):
    """`load(item)` for each item of `plan`, the next one read in the background meanwhile."""
    with ThreadPoolExecutor(1) as ex:
        nxt = ex.submit(load, plan[0]) if plan else None
        for k in range(len(plan)):
            cur = nxt.result()
            nxt = ex.submit(load, plan[k + 1]) if k + 1 < len(plan) else None
            yield cur


def held_out(data, val_mod, limit):
    """The validation records (whole games) of every dataset, at most `limit`, as in-memory
    batches."""
    out, n = [], 0
    plan = [(d, a, b) for d in data for a, b in blocks_of(d)]
    for blk in prefetched(plan, lambda x: x[0].block(x[1], x[2])):
        rows = np.nonzero(is_val(blk.rec, val_mod))[0]
        for j in range(0, len(rows), 16384):
            if n >= limit:
                return out
            out.append(blk.batch(rows[j:j + 16384]))
            n += len(rows[j:j + 16384])
    return out


def whole(d, size=16384):
    """Every record of `d` as in-memory batches."""
    out = []
    for a, b in blocks_of(d):
        blk = d.block(a, b)
        out += [blk.batch(np.arange(j, min(j + size, blk.n))) for j in range(0, blk.n, size)]
    return out


def measure(net, batches, k, lam, dev):
    """The training loss (mixed target) and, against game results alone, the log loss and
    squared error: those do not depend on the mix, so they compare recipes."""
    net.eval()
    tot, w, ll, se, nr = 0.0, 0, 0.0, 0.0, 0
    with torch.no_grad():
        for b in batches:
            b = to(b, dev)
            p = torch.sigmoid((net(b) + added(b['head'])) / k)
            y, ok = target(b['head'], k, lam)
            tot += float((((p - y) ** 2) * ok).sum())
            w += int(ok.sum())
            r = b['head'][:, 1]
            has = ~torch.isnan(r)
            pr, rr = p[has].clamp(1e-6, 1 - 1e-6), r[has]
            ll += float(-(rr * torch.log(pr) + (1 - rr) * torch.log(1 - pr)).sum())
            se += float(((pr - rr) ** 2).sum())
            nr += int(has.sum())
    net.train()
    return tot / max(w, 1), ll / max(nr, 1), se / max(nr, 1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('data', nargs='*')
    ap.add_argument('--out', default='games/nnue/kairos.nnue')
    ap.add_argument('--init', help='start from this checkpoint (the .pt saved next to --out)')
    ap.add_argument('--acc', type=int, default=128)
    ap.add_argument('--emb', type=int, default=32)
    ap.add_argument('--hidden', type=int, default=32)
    ap.add_argument('--racc', type=int, default=64, help='relation accumulator width')
    ap.add_argument('--no-dense', action='store_true', help='without the handcrafted counts (a pure NNUE)')
    ap.add_argument('--pool-max', action='store_true', help="the head also reads each role's elementwise max of the board embeddings (trainer-only)")
    ap.add_argument('--buckets', action='store_true', help='one head per bucket of the active timeline count')
    ap.add_argument('--k', type=float, default=4350.0, help='internal units per logistic unit')
    ap.add_argument('--lam', type=float, default=0.9, help='teacher share of the target')
    ap.add_argument('--epochs', type=int, default=10)
    ap.add_argument('--batch', type=int, default=4096)
    ap.add_argument('--lr', type=float, default=1e-3)
    ap.add_argument('--val-mod', type=int, default=20)
    ap.add_argument('--val-limit', type=int, default=500000, help='most validation records')
    ap.add_argument('--test', help='a held-out export (prefix) measured each epoch against game results')
    ap.add_argument('--out-scale', type=float, default=1000.0)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--block', type=int, default=1 << 20, help='records read at once (and shuffled among)')
    ap.add_argument('--mix', type=int, default=1, help='blocks open at once, batches drawn among them (see epoch_batches)')
    ap.add_argument('--ema', type=float, default=0.0, help='decay per step of an average of the weights, evaluated and saved instead of them (0: off)')
    ap.add_argument('--device', help='cuda or cpu (default: cuda when available)')
    ap.add_argument('--parity', help='print the integer evaluation of --init (a .pt) of the first records of this prefix')
    ap.add_argument('--parity-n', type=int, default=20)
    ap.add_argument('--resume', action='store_true',
                    help='continue the unfinished run saved in <out>.resume (same arguments): weights, optimizer, schedule and shuffle as if never stopped')
    ap.add_argument('--stop-after', type=int, help='stop after this epoch, the run left resumable')
    ap.add_argument('--zone', action='store_true', help='add king-zone rows (zero) and train them (trainer-only)')
    ap.add_argument('--att-decay', type=float, default=0.3, help='weight decay of the attack rows, which overfit first')
    ap.add_argument('--threats', action='store_true', help='add threat rows (zero) and train them (trainer-only; NNUE_THREATS exports)')
    ap.add_argument('--zone-only', action='store_true', help='train the added rows (zone, threats) alone, the rest frozen (a probe)')
    ap.add_argument('--zone-lr-mul', type=float, default=10.0, help='learning rate of the zone rows, x --lr')
    ap.add_argument('--save-each', action='store_true',
                    help='also save every epoch as <out>.e<N> (+ .pt), to judge them on another set than val')
    args = ap.parse_args()
    global ZONE, THREATS
    ZONE = ZONE or args.zone
    THREATS = THREATS or args.threats
    dev = args.device or ('cuda' if torch.cuda.is_available() else 'cpu')
    if args.parity:
        net = load(args.init)
        d = Data(args.parity)
        for v in qforward(net.quantize(), d.batch(np.arange(min(args.parity_n, d.n)))):
            print(int(v))
        return
    global BLOCK
    BLOCK = args.block
    torch.manual_seed(args.seed)
    rng = np.random.default_rng(args.seed)
    data = [Data(x, relations=args.racc > 0) for x in args.data]
    val = held_out(data, args.val_mod, args.val_limit)
    test = whole(Data(args.test, relations=args.racc > 0)) if args.test else []
    print('records', sum(d.n for d in data), 'validation', sum(len(b['head']) for b in val), 'test', sum(len(b['head']) for b in test), flush=True)
    if args.init:
        net = load(args.init)
    else:
        net = Net(args.acc, args.emb, args.hidden, args.racc, not args.no_dense, dense_scale(data), args.out_scale, args.pool_max)
    if args.pool_max and not net.pool_max:
        net.add_pool_max()
    if args.buckets and net.heads == 1:
        net.add_buckets()
    if args.zone and not hasattr(net, 'zone'):
        net.add_zone()
    if args.threats and not hasattr(net, 'thr'):
        net.add_threats()
    net.to(dev)
    zp = [p for m in ('zone', 'thr') if hasattr(net, m) for p in getattr(net, m).parameters()]
    rest = [p for p in net.parameters() if p is not net.att.weight and all(p is not q for q in zp)]
    groups = ([] if args.zone_only else [{'params': rest, 'lr': args.lr}, {'params': [net.att.weight], 'lr': args.lr, 'weight_decay': args.att_decay}]) + ([{'params': zp, 'lr': args.lr * args.zone_lr_mul}] if zp else [])
    opt = torch.optim.AdamW(groups, lr=args.lr, weight_decay=1e-5)
    steps = args.epochs * sum(math.ceil(d.n / args.batch) for d in data)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, max_lr=[g['lr'] for g in groups], total_steps=max(steps, 1), pct_start=0.05)
    # The weight average (--ema): the live tensors and their averages, floating point ones only.
    live = [v for v in net.state_dict().values() if v.dtype.is_floating_point]
    ema = [v.detach().clone() for v in live] if args.ema else None

    class averaged:
        """Inside, the network holds the averaged weights (when --ema)."""
        def __enter__(self):
            if ema:
                self.keep = [v.detach().clone() for v in live]
                with torch.no_grad():
                    for v, e in zip(live, ema):
                        v.copy_(e)
        def __exit__(self, *a):
            if ema:
                with torch.no_grad():
                    for v, k in zip(live, self.keep):
                        v.copy_(k)

    def report(ep, extra=''):
        v = measure(net, val, args.k, args.lam, dev)
        line = f'epoch {ep}{extra} val {v[0]:.6f} val_result_ll {v[1]:.5f}'
        if test:
            t = measure(net, test, args.k, args.lam, dev)
            line += f' test_result_ll {t[1]:.5f} test_result_mse {t[2]:.5f}'
        return v[0], line

    # The run's state after each epoch, so a stopped run continues exactly (`--resume`). It exists
    # only while the run is unfinished: a fresh start would overwrite the best checkpoint.
    resume = args.out + '.resume'
    same = {k: v for k, v in vars(args).items() if k not in ('device', 'resume', 'stop_after')}
    if args.resume:
        st = torch.load(resume, map_location='cpu', weights_only=False)
        if st['args'] != same:
            diff = {k: (st['args'].get(k), v) for k, v in same.items() if st['args'].get(k) != v}
            raise SystemExit(f'{resume} was saved with other arguments (saved, given): {diff}')
        net.load_state_dict(st['net'])
        if ema:
            for e, v in zip(ema, st['ema']):
                e.copy_(v)
        opt.load_state_dict(st['opt'])
        sched.load_state_dict(st['sched'])
        rng.bit_generator.state = st['rng']
        best, first = st['best'], st['epoch'] + 1
        print(f'resumed after epoch {st["epoch"]} (best val {best:.6f})', flush=True)
    else:
        if os.path.exists(resume):
            raise SystemExit(f'{resume} holds an unfinished run: continue it with --resume, or delete it to start over')
        with averaged():
            best, line = report(0)
            save(net, args.out)
        print(line, flush=True)
        first = 1
    for ep in range(first, args.epochs + 1):
        tot, n, t0 = 0.0, 0, time.time()
        plan = [(d, a, b) for d in data for a, b in blocks_of(d)]
        rng.shuffle(plan)
        for blk, r in epoch_batches(plan, rng, args):
            b = to(blk.batch(r), dev)
            p = torch.sigmoid((net(b) + added(b['head'])) / args.k)
            y, ok = target(b['head'], args.k, args.lam)
            loss = blk.weight * (((p - y) ** 2) * ok).sum() / ok.sum().clamp(min=1)
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
            net.clip()
            if ema:
                with torch.no_grad():
                    torch._foreach_mul_(ema, args.ema)
                    torch._foreach_add_(ema, live, alpha=1 - args.ema)
            if sched.last_epoch + 1 < steps:
                sched.step()
            tot += float(loss.detach()) * len(r)
            n += len(r)
        rate = n / max(time.time() - t0, 1e-9)
        with averaged():
            v, line = report(ep, f' train {tot / max(n, 1):.6f} ({rate:.0f}/s)')
            if v < best:
                best = v
                save(net, args.out)
                line += ' saved'
            if args.save_each:
                save(net, f'{args.out}.e{ep}')
        print(line, flush=True)
        if ep < args.epochs:
            torch.save({'args': same, 'epoch': ep, 'best': best, 'net': net.state_dict(), 'opt': opt.state_dict(), 'ema': ema,
                        'sched': sched.state_dict(), 'rng': rng.bit_generator.state}, resume + '.tmp')
            os.replace(resume + '.tmp', resume)
            if args.stop_after and ep >= args.stop_after:
                print(f'stopped after epoch {ep}: continue with --resume', flush=True)
                return
        elif os.path.exists(resume):
            os.remove(resume)


if __name__ == '__main__':
    main()
