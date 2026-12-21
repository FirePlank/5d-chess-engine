"""Write a trained .pt as the engine's network file (src/engine/intuition/net.rs order).
usage: export.py in.pt out.bin"""
import struct, sys
import numpy as np
import torch

ck = torch.load(sys.argv[1], map_location='cpu')
sd, c = ck['model'], ck['cfg']
geo = c.get('geo', 2)
mdec = c.get('mdec', 0)
out = [b'KINTNET3', struct.pack('<6I', c['d'], c['layers'], c['heads'], c['ff'], geo, mdec)]
def w(name):
    out.append(sd[name].float().numpy().astype('<f4').tobytes())
for i in range(7):
    w(f'emb.{i}.weight')
for l in range(c['layers']):
    p = f'blocks.{l}.'
    for n in ('ln1.weight', 'ln1.bias', 'qkv.weight', 'qkv.bias', 'out.weight', 'out.bias', 'ln2.weight', 'ln2.bias',
              'ff1.weight', 'ff1.bias', 'ff2.weight', 'ff2.bias', 'bxy', 'blt'):
        w(p + n)
    if geo == 6:
        for n in ('bxl', 'bxt', 'byl', 'byt'):
            w(p + n)
for n in ('ln.weight', 'ln.bias', 'v1.weight', 'v1.bias', 'v2.weight', 'v2.bias'):
    w(n)
for i in range(6):
    w(f'memb.{i}.weight')
for n in ('mfrom.weight', 'mfrom.bias', 'mdest.weight'):
    w(n)
for l in range(mdec):
    p = f'mlayers.{l}.'
    for n in ('ln1.weight', 'ln1.bias', 'q.weight', 'q.bias', 'kv.weight', 'kv.bias', 'out.weight', 'out.bias',
              'ln2.weight', 'ln2.bias', 'ff1.weight', 'ff1.bias', 'ff2.weight', 'ff2.bias', 'bxy', 'blt'):
        w(p + n)
    if geo == 6:
        for n in ('bxl', 'bxt', 'byl', 'byt'):
            w(p + n)
if mdec:
    w('lnm.weight'), w('lnm.bias')
for n in ('m2.weight', 'm2.bias'):
    w(n)
data = b''.join(out)
open(sys.argv[2], 'wb').write(data)
print(f'{len(data) / 1e6:.1f} MB -> {sys.argv[2]}')
