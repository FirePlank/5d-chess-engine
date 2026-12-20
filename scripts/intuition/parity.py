"""PyTorch outputs of a .pt on the first n positions of an export, as ktools intcheck prints
them, and the largest difference from its file. usage: parity.py in.pt prefix n rust.txt"""
import sys
import numpy as np
import torch
from model import Net, Data

ck = torch.load(sys.argv[1], map_location='cuda')
net = Net(**ck['cfg']).cuda().eval()
net.load_state_dict(ck['model'])
torch.backends.cuda.matmul.allow_tf32 = False
torch.backends.cudnn.allow_tf32 = False
data = Data([sys.argv[2]], 'cuda')
n = int(sys.argv[3])
rust = [list(map(float, l.split())) for l in open(sys.argv[4])]
worst = 0.0
with torch.no_grad():
    for i in range(n):
        bt = data.batch(torch.tensor([i], device='cuda'))
        v, m = net(*bt[:6])
        mine = [float(v[0])] + [float(x) for x in m.flatten()]
        r = rust[i]
        assert len(r) == len(mine), (i, len(r), len(mine))
        worst = max(worst, max(abs(a - b) for a, b in zip(r, mine)))
print(f'{n} positions, largest difference {worst:.2e}')
