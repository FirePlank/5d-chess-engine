"""Mark positions of an export whose id is listed (e.g. gate suite positions) as split 4: neither
trained on nor validated. usage: exclude.py ids.txt prefix..."""
import sys
import numpy as np
from model import POS_DT

bad = set(open(sys.argv[1]).read().split())
for p in sys.argv[2:]:
    pos = np.fromfile(p + '.pos', dtype=POS_DT)
    ids = open(p + '.ids').read().split()
    hit = np.array([i in bad for i in ids])
    pos['split'][hit] = 4
    pos.tofile(p + '.pos')
    print(p, int(hit.sum()), 'excluded')
