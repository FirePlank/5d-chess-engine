"""Train the intuition network on ktools intexport arrays.
usage: train.py out.pt prefix... [--epochs N] [--d 256] [--layers 8] [--heads 8] [--ff 512]
Positions of split 0 train; splits 1 (held-out games) and 2 (held-out openings) validate."""
import argparse, math, time
import numpy as np
import torch
import torch.nn.functional as F
from model import Net, Data, segment_softmax_ce, segment_argmax

ap = argparse.ArgumentParser()
ap.add_argument('out')
ap.add_argument('prefixes', nargs='+')
ap.add_argument('--epochs', type=int, default=12)
ap.add_argument('--d', type=int, default=256)
ap.add_argument('--layers', type=int, default=8)
ap.add_argument('--heads', type=int, default=8)
ap.add_argument('--ff', type=int, default=512)
ap.add_argument('--mdec', type=int, default=0, help='move layers attending from the destination')
ap.add_argument('--geo', type=int, default=2, help='attention bias tables: 2 (file/rank, timeline/time) or 6 (+ cross pairs)')
ap.add_argument('--lr', type=float, default=5e-4)
ap.add_argument('--wd', type=float, default=0.01)
ap.add_argument('--budget', type=float, default=2.5e6, help='batch size x tokens^2')
ap.add_argument('--maxb', type=int, default=384)
ap.add_argument('--temp', type=float, default=0.5, help='policy target temperature on the logit of the win probability (ln 3 per displayed 100 cp)')
ap.add_argument('--wv', type=float, default=1.0)
ap.add_argument('--wq', type=float, default=1.0)
ap.add_argument('--wp', type=float, default=1.0)
ap.add_argument('--init', default=None)
ap.add_argument('--seed', type=int, default=1)
ap.add_argument('--train-splits', default='0,3', help='splits trained on (0 labelled, 3 imitation)')
ap.add_argument('--eval-train', type=int, default=0, help='also report this many training positions')
ap.add_argument('--flip', action='store_true', help='mirror files of positions that cannot castle (augmentation)')
ap.add_argument('--limit', type=int, default=0, help='use only this many training positions')
a = ap.parse_args()

torch.manual_seed(a.seed)
rng = np.random.default_rng(a.seed)
dev = 'cuda'
data = Data(a.prefixes, dev)
split = data.pos['split']
train_idx = np.nonzero(np.isin(split, [int(x) for x in a.train_splits.split(',')]))[0]
if a.limit:
    train_idx = train_idx[:a.limit]
val_idx = np.nonzero((split == 1) | (split == 2))[0]
print(f'{len(data)} positions: {len(train_idx)} train, {len(val_idx)} validation', flush=True)
ntok = data.pos['ntok'].astype(np.int64)


def batches(idx, shuffle):
    idx = idx.copy()
    if shuffle:
        rng.shuffle(idx)
    out = []
    for c in range(0, len(idx), 8192):
        chunk = idx[c:c + 8192]
        chunk = chunk[np.argsort(ntok[chunk], kind='stable')]
        i = 0
        while i < len(chunk):
            j = i + 1
            while j < len(chunk) and j - i < a.maxb and (j + 1 - i) * ntok[chunk[j]] ** 2 <= a.budget:
                j += 1
            out.append(chunk[i:j])
            i = j
    if shuffle:
        rng.shuffle(out)
    return out


net = Net(a.d, a.layers, a.heads, a.ff, a.geo, a.mdec).to(dev)
if a.init:
    # strict=False: a geo-6 net may start from a geo-2 one (cross tables start at zero).
    missing, unexpected = net.load_state_dict(torch.load(a.init, map_location=dev)['model'], strict=False)
    assert not unexpected and all(k.endswith(('bxl', 'bxt', 'byl', 'byt')) or k.startswith(('mlayers', 'lnm')) for k in missing), (missing, unexpected)
print(f'{sum(p.numel() for p in net.parameters()) / 1e6:.2f}M parameters', flush=True)
decay = [p for n, p in net.named_parameters() if p.dim() >= 2 and 'emb' not in n and not n.endswith(('bxy', 'blt', 'bxl', 'bxt', 'byl', 'byt'))]
other = [p for n, p in net.named_parameters() if not (p.dim() >= 2 and 'emb' not in n and not n.endswith(('bxy', 'blt', 'bxl', 'bxt', 'byl', 'byt')))]
opt = torch.optim.AdamW([{'params': decay, 'weight_decay': a.wd}, {'params': other, 'weight_decay': 0}], lr=a.lr, betas=(0.9, 0.98))
steps_per_epoch = len(batches(train_idx, False))
total = steps_per_epoch * a.epochs
warm = max(1, min(1000, total // 20))
sched = torch.optim.lr_scheduler.LambdaLR(opt, lambda s: min(1, (s + 1) / warm) * 0.5 * (1 + math.cos(math.pi * min(1, s / total))))


def losses(bt):
    tok, mask, mb, mfrom, mdest, mf, mq, vq, gm, inbest, bc = bt
    nb = tok.shape[0]
    with torch.autocast('cuda', dtype=torch.bfloat16):
        v, m = net(tok, mask, mb, mfrom, mdest, mf)
    v, m = v.float(), m.float()
    lv = F.binary_cross_entropy_with_logits(v, vq)
    # Imitation positions (split 3) have no move values: the played action's moves are the
    # policy target, and no action-value loss.
    mbc = bc[mb]
    lq_m = F.binary_cross_entropy_with_logits(m[:, 1], mq, reduction='none') * (~mbc)
    cnt = torch.zeros(nb, device=dev).index_add(0, mb, (~mbc).float())
    lq = (torch.zeros(nb, device=dev).index_add(0, mb, lq_m) / cnt.clamp(min=1)).sum() / (cnt > 0).sum().clamp(min=1)
    # Logit space (win probability saturates: in a won position every move would look alike).
    lq_t = torch.logit(mq.clamp(1e-4, 1 - 1e-4)) / a.temp
    target = torch.where(mbc, torch.where(inbest, 0.0, -1e4), lq_t)
    lp = segment_softmax_ce(m[:, 0], target, mb, nb).mean()
    return lv, lq, lp, v, m


def evaluate(idx, name):
    net.eval()
    agg = dict(n=0, lv=0, lq=0, lp=0, top1p=0, top3p=0, top1q=0, inbest=0)
    with torch.no_grad():
        for b in batches(idx, False):
            bt = data.batch(torch.from_numpy(b).to(dev))
            lv, lq, lp, v, m = losses(bt)
            mb, gm = bt[2], bt[8]
            nb = len(b)
            sc = torch.from_numpy(data.mscore[gm.cpu().numpy()].astype(np.float64)).to(dev)
            best = torch.full((nb,), -1e18, device=dev, dtype=torch.float64).scatter_reduce(0, mb, sc, 'amax')
            good = sc >= best[mb]
            ib = torch.from_numpy(data.inbest[gm.cpu().numpy()]).to(dev).bool()
            for key, logit in (('p', m[:, 0]), ('q', m[:, 1])):
                am = segment_argmax(logit, mb, nb)
                ok = am < len(logit)
                am = am.clamp(max=len(logit) - 1)
                agg['top1' + key] += int((good[am] & ok).sum())
                if key == 'p':
                    agg['inbest'] += int((ib[am] & ok).sum())
            # top-3 by policy: rank of each move within its position.
            lg = m[:, 0].clone()
            hit3 = torch.zeros(nb, dtype=torch.bool, device=dev)
            for _ in range(3):
                am = segment_argmax(lg, mb, nb).clamp(max=len(lg) - 1)
                hit3 |= good[am]
                lg[am] = -1e9
            agg['top3p'] += int(hit3.sum())
            agg['n'] += nb
            agg['lv'] += float(lv) * nb
            agg['lq'] += float(lq) * nb
            agg['lp'] += float(lp) * nb
    net.train()
    n = max(agg['n'], 1)
    print(f"  {name}: n {agg['n']} value {agg['lv'] / n:.4f} q {agg['lq'] / n:.4f} policy {agg['lp'] / n:.4f} "
          f"top1 {agg['top1p'] / n:.3f} (q {agg['top1q'] / n:.3f}, in best action {agg['inbest'] / n:.3f}) top3 {agg['top3p'] / n:.3f}", flush=True)
    return agg['lp'] / n, agg['top1p'] / n


sw = val_idx[data.pos['swing'][val_idx] > 0]
hu = val_idx[data.pos['human'][val_idx] > 0]
best = None
step = 0
for ep in range(a.epochs):
    t0 = time.time()
    tot = np.zeros(3)
    nb_ = 0
    for b in batches(train_idx, True):
        bt = data.batch(torch.from_numpy(b).to(dev), a.flip)
        lv, lq, lp, _, _ = losses(bt)
        loss = a.wv * lv + a.wq * lq + a.wp * lp
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_(net.parameters(), 1.0)
        opt.step()
        sched.step()
        step += 1
        tot += [float(lv), float(lq), float(lp)]
        nb_ += 1
    tot /= max(nb_, 1)
    print(f'epoch {ep + 1}: train value {tot[0]:.4f} q {tot[1]:.4f} policy {tot[2]:.4f} ({time.time() - t0:.0f}s, lr {sched.get_last_lr()[0]:.2e})', flush=True)
    if a.eval_train:
        evaluate(train_idx[:a.eval_train], 'train subset')
    lp, top1 = evaluate(val_idx, 'val')
    torch.save({'model': net.state_dict(), 'cfg': net.cfg, 'epoch': ep + 1}, a.out + '.last')
    if len(sw):
        evaluate(sw, 'val swings')
    if len(hu):
        evaluate(hu, 'val site games')
    # The best by top-1 on the labelled validation positions (policy loss as the tie-break).
    if best is None or (top1, -lp) > best:
        best = (top1, -lp)
        torch.save({'model': net.state_dict(), 'cfg': net.cfg, 'epoch': ep + 1}, a.out)
print('best val top1, -policy loss', best)
