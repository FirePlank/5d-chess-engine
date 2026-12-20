"""Write a trained .pt as the engine's network file (src/engine/intuition/net.rs order).
usage: export.py in.pt out.bin"""
import struct, sys
import numpy as np
import torch

ck = torch.load(sys.argv[1], map_location='cpu')
sd, c = ck['model'], ck['cfg']
out = [b'KINTNET1', struct.pack('<4I', c['d'], c['layers'], c['heads'], c['ff'])]
def w(name):
    out.append(sd[name].float().numpy().astype('<f4').tobytes())
for i in range(7):
    w(f'emb.{i}.weight')
for l in range(c['layers']):
    p = f'blocks.{l}.'
    for n in ('ln1.weight', 'ln1.bias', 'qkv.weight', 'qkv.bias', 'out.weight', 'out.bias', 'ln2.weight', 'ln2.bias',
              'ff1.weight', 'ff1.bias', 'ff2.weight', 'ff2.bias', 'bxy', 'blt'):
        w(p + n)
for n in ('ln.weight', 'ln.bias', 'v1.weight', 'v1.bias', 'v2.weight', 'v2.bias'):
    w(n)
for i in range(6):
    w(f'memb.{i}.weight')
for n in ('mfrom.weight', 'mfrom.bias', 'mdest.weight', 'm2.weight', 'm2.bias'):
    w(n)
data = b''.join(out)
open(sys.argv[2], 'wb').write(data)
print(f'{len(data) / 1e6:.1f} MB -> {sys.argv[2]}')
