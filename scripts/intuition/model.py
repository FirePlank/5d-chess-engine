"""The intuition network (src/engine/intuition): a transformer over position tokens with
geometric attention biases, a value head on the position token and a head scoring each board
move from its piece's token and its destination. Must match src/engine/intuition/net.rs."""
import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

# src/engine/intuition/tokens.rs
FIELD_SIZES = [27, 2, 8, 8, 21, 20, 6]
MOVE_SIZES = [8, 8, 21, 20, 27, 6]
NO_TOKEN = 65535
# Relative geometry of two tokens: file/rank difference (15 x 15), timeline/time difference.
DXY = 15 * 15
DLT = 41 * 39

POS_DT = np.dtype([('tok', '<u4'), ('mov', '<u4'), ('ntok', '<u2'), ('nmv', '<u2'), ('score', '<i4'), ('depth', 'u1'),
                   ('proven', 'u1'), ('split', 'u1'), ('human', 'u1'), ('swing', '<f4'), ('ntl', 'u1'), ('pad', 'u1'),
                   ('nroots', '<u2'), ('pad2', '<u4')])
MOV_DT = np.dtype([('from', '<u2'), ('dest', '<u2'), ('f', 'u1', 6), ('score', '<i4'), ('depth', 'u1'), ('proven', 'u1'),
                   ('tier', 'u1'), ('inbest', 'u1'), ('pad', 'u1', 2)])


def win_prob(score, ntl):
    """engine::display_scale and wdl: internal score -> expected score for its side."""
    s = score.astype(np.float64)
    cp = s * 100.0 / (4650.0 * (1.0 + 0.14 * (np.maximum(ntl, 1) - 1)))
    p = 1.0 / (1.0 + np.power(3.0, -np.clip(cp, -1000, 1000) / 100.0))
    p = np.where(s >= 20000, 1.0, np.where(s <= -20000, 0.0, p))
    return p.astype(np.float32)


class Block(nn.Module):
    def __init__(self, d, heads, ff):
        super().__init__()
        self.ln1 = nn.LayerNorm(d)
        self.qkv = nn.Linear(d, 3 * d)
        self.out = nn.Linear(d, d)
        self.ln2 = nn.LayerNorm(d)
        self.ff1 = nn.Linear(d, ff)
        self.ff2 = nn.Linear(ff, d)
        self.bxy = nn.Parameter(torch.zeros(heads, DXY))
        self.blt = nn.Parameter(torch.zeros(heads, DLT))
        self.heads = heads

    def forward(self, x, rel_xy, rel_lt, mask):
        b, t, d = x.shape
        h = self.heads
        q, k, v = self.qkv(self.ln1(x)).view(b, t, 3, h, d // h).permute(2, 0, 3, 1, 4)
        # bias[b, h, i, j] = bxy[h, rel_xy[b, i, j]] + blt[h, rel_lt[b, i, j]]
        bias = self.bxy[:, rel_xy].permute(1, 0, 2, 3) + self.blt[:, rel_lt].permute(1, 0, 2, 3)
        bias = bias.masked_fill(~mask[:, None, None, :], float('-inf'))
        a = F.scaled_dot_product_attention(q, k, v, attn_mask=bias.to(q.dtype))
        x = x + self.out(a.transpose(1, 2).reshape(b, t, d))
        return x + self.ff2(F.relu(self.ff1(self.ln2(x))))


class Net(nn.Module):
    def __init__(self, d=256, layers=8, heads=8, ff=512):
        super().__init__()
        self.cfg = dict(d=d, layers=layers, heads=heads, ff=ff)
        self.emb = nn.ModuleList([nn.Embedding(n, d) for n in FIELD_SIZES])
        self.blocks = nn.ModuleList([Block(d, heads, ff) for _ in range(layers)])
        self.ln = nn.LayerNorm(d)
        self.v1 = nn.Linear(d, d)
        self.v2 = nn.Linear(d, 1)
        self.memb = nn.ModuleList([nn.Embedding(n, d) for n in MOVE_SIZES])
        self.mfrom = nn.Linear(d, d)
        self.mdest = nn.Linear(d, d, bias=False)
        self.m2 = nn.Linear(d, 2)

    def encode(self, tok, mask):
        """tok [B, T, 7] long, mask [B, T] bool -> hidden [B, T, d]."""
        x = sum(e(tok[..., i]) for i, e in enumerate(self.emb))
        fx, ry, ln, tm = tok[..., 2], tok[..., 3], tok[..., 4], tok[..., 5]
        rel_xy = (fx[:, :, None] - fx[:, None, :] + 7) * 15 + (ry[:, :, None] - ry[:, None, :] + 7)
        rel_lt = (ln[:, :, None] - ln[:, None, :] + 20) * 39 + (tm[:, :, None] - tm[:, None, :] + 19)
        for blk in self.blocks:
            x = blk(x, rel_xy, rel_lt, mask)
        return self.ln(x)

    def forward(self, tok, mask, mb, mfrom, mdest, mf):
        """Moves (flattened over the batch): position mb, from token, destination token (-1:
        none), destination features [M, 6]. Returns value logit [B], move logits [M, 2]
        (policy, action value)."""
        h = self.encode(tok, mask)
        value = self.v2(F.relu(self.v1(h[:, 0]))).squeeze(-1)
        hf = h[mb, mfrom]
        e = sum(m(mf[:, i]) for i, m in enumerate(self.memb))
        hd = torch.where((mdest >= 0)[:, None], h[mb, mdest.clamp(min=0)], torch.zeros_like(hf))
        z = F.relu(self.mfrom(hf) + self.mdest(e + hd))
        return value, self.m2(z)


class Data:
    """Exported arrays (ktools intexport) held on the device; batches padded per batch."""

    def __init__(self, prefixes, device):
        pos, tok, mov, ids = [], [], [], []
        toff = moff = 0
        for p in prefixes:
            a = np.fromfile(p + '.pos', dtype=POS_DT)
            t = np.fromfile(p + '.tok', dtype=np.uint8).reshape(-1, 8)[:, :7]
            m = np.fromfile(p + '.mov', dtype=MOV_DT)
            a = a.copy()
            a['tok'] += toff
            a['mov'] += moff
            toff += len(t)
            moff += len(m)
            pos.append(a), tok.append(t), mov.append(m)
            ids += open(p + '.ids').read().split()
        self.pos = np.concatenate(pos)
        self.ids = ids
        mov = np.concatenate(mov)
        self.dev = device
        # Compact on the device; batches widen what they take.
        self.tok = torch.from_numpy(np.ascontiguousarray(np.concatenate(tok))).to(device)
        self.mfrom = torch.from_numpy(mov['from'].astype(np.int16)).to(device)
        d = mov['dest'].astype(np.int32)
        d[d == NO_TOKEN] = -1
        self.mdest = torch.from_numpy(d.astype(np.int16)).to(device)
        self.mf = torch.from_numpy(np.ascontiguousarray(mov['f'])).to(device)
        ntl = np.repeat(self.pos['ntl'], self.pos['nmv'])
        self.mq = torch.from_numpy(win_prob(mov['score'], ntl)).to(device)
        self.minbest = torch.from_numpy(mov['inbest'].astype(bool)).to(device)
        self.mscore = mov['score']
        self.inbest = mov['inbest']
        self.vq = torch.from_numpy(win_prob(self.pos['score'], self.pos['ntl'])).to(device)
        self.pbc = torch.from_numpy(self.pos['split'] == 3).to(device)
        self.ptok = torch.from_numpy(self.pos['tok'].astype(np.int64)).to(device)
        self.pntok = torch.from_numpy(self.pos['ntok'].astype(np.int64)).to(device)
        self.pmov = torch.from_numpy(self.pos['mov'].astype(np.int64)).to(device)
        self.pnmv = torch.from_numpy(self.pos['nmv'].astype(np.int64)).to(device)

    def __len__(self):
        return len(self.pos)

    def batch(self, idx):
        """idx: LongTensor of positions on the device."""
        nt = self.pntok[idx]
        T = int(nt.max())
        ar = torch.arange(T, device=self.dev)
        mask = ar[None, :] < nt[:, None]
        gi = (self.ptok[idx][:, None] + ar[None, :]).where(mask, torch.zeros_like(mask, dtype=torch.long))
        tok = self.tok[gi].long() * mask[..., None]
        nm = self.pnmv[idx]
        mb = torch.repeat_interleave(torch.arange(len(idx), device=self.dev), nm)
        start = torch.repeat_interleave(self.pmov[idx], nm)
        first = torch.cumsum(nm, 0) - nm
        gm = start + torch.arange(int(nm.sum()), device=self.dev) - torch.repeat_interleave(first, nm)
        return (tok, mask, mb, self.mfrom[gm].long(), self.mdest[gm].long(), self.mf[gm].long(), self.mq[gm], self.vq[idx], gm,
                self.minbest[gm], self.pbc[idx])


def segment_softmax_ce(logits, target_logits, mb, nb):
    """Cross entropy between per-position softmaxes of `target_logits` and `logits` over the
    moves of each position (mb: position of each move)."""
    def lse(x):
        m = torch.full((nb,), -1e30, device=x.device, dtype=x.dtype).scatter_reduce(0, mb, x, 'amax')
        s = torch.zeros(nb, device=x.device, dtype=x.dtype).index_add(0, mb, torch.exp(x - m[mb]))
        return m + torch.log(s)
    lp = logits - lse(logits)[mb]
    tp = torch.exp(target_logits - lse(target_logits)[mb])
    per = torch.zeros(nb, device=logits.device, dtype=logits.dtype).index_add(0, mb, -tp * lp)
    return per


def segment_argmax(x, mb, nb):
    """Index (into x) of each position's largest value."""
    m = torch.full((nb,), -1e30, device=x.device, dtype=x.dtype).scatter_reduce(0, mb, x, 'amax')
    hit = x >= m[mb]
    idx = torch.arange(len(x), device=x.device)
    big = torch.full((nb,), len(x), device=x.device, dtype=torch.long)
    return big.scatter_reduce(0, mb, torch.where(hit, idx, len(x)), 'amin')
