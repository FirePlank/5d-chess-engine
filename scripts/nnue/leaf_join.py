"""join.py out dir game-base: joins a leaf_run.sh directory's shards into games/leaf/<out>.*"""
import glob,os,sys,numpy as np
out,d=sys.argv[1:3]; B=np.dtype([('rec','<u4'),('role','<u2'),('n','<u2'),('off','<u8')]); I=np.dtype([('b','<u8'),('r','<u8')]); R=np.dtype([('h','<f4',4),('d','<i2',172)])
fs=sorted(x[:-4] for x in glob.glob(f'games/leaf/{d}/leaf_*.rec')); o={e:open(f'games/leaf/{out}.{e}','wb') for e in('rec','idx','brd','ft1','rel','res')}; nr=nb=nf=0
for k,f in enumerate(fs):
    r=np.fromfile(f+'.rec',R); b=np.fromfile(f+'.brd',B); i=np.fromfile(f+'.idx',I); t=np.fromfile(f+'.ft1','<u2')
    assert len(r)==len(i) and int(b['n'].astype(np.int64).sum())==len(t)
    s=np.where(r['h'][:,2]<0,-1,1); r['h'][:,2]+=s*k*4000; b['rec']+=nr; b['off']+=nf; i['b']+=nb
    r.tofile(o['rec']); b.tofile(o['brd']); i.tofile(o['idx']); t.tofile(o['ft1'])
    if os.path.exists(f+'.res'): q=np.fromfile(f+'.res','<f4').reshape(-1,117); assert len(q)==len(r); q[:,116]+=k*4000; q.tofile(o['res'])
    nr+=len(r); nb+=len(b); nf+=len(t)
g=np.fromfile(f+'.rec',R)['h']; print(len(fs),'shards',nr,'records','captures %.2f'%(g[:,3]>0).mean())
