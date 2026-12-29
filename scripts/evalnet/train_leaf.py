"""resid.py out blend epochs lr: the residual net (data/evalnet.bin) on search positions, fitted inside `blend` of the NNUE (0: alone)."""
import sys,struct,numpy as np,torch
sys.path.insert(0,'scripts/nnue'); import train as T
out,bl,E,lr=sys.argv[1],float(sys.argv[2]),int(sys.argv[3]),float(sys.argv[4]); NET=sys.argv[5]; K=4350.; dev='cuda'
net=T.load(NET).eval().to(dev)
def get(p):
    r=np.fromfile(p+'.res','<f4').reshape(-1,117); d=T.Data(p,relations=False); z=[]
    with torch.no_grad():
        for a in range(0,d.n,131072):
            k=d.block(a,min(a+131072,d.n)); z+=[net(T.to(k.batch(np.arange(j,min(j+16384,k.n))),dev)) for j in range(0,k.n,16384)]
    return torch.from_numpy(r[:,:113].copy()).to(dev),torch.from_numpy(r[:,113:116].copy()).to(dev),torch.cat(z)
raw=open('data/evalnet.bin','rb').read(); ni,h1,h2=struct.unpack('<III',raw[8:20]); sc,cap=struct.unpack('<ff',raw[20:28]); v=np.frombuffer(raw[28:],'<f4')
X,H,Z=get('games/leaf/m2'); VX,VH,VZ=get('games/leaf/h2'); mean,std=X.mean(0),X.std(0).clamp(min=.05)
P=[torch.tensor(a.copy(),device=dev) for a in np.split(v,np.cumsum([h1*ni,h1,h2*h1,h2,h2]))]; P[0]=P[0].view(h1,ni); P[2]=P[2].view(h2,h1)
P[1]=P[1]+P[0]@mean; P[0]=P[0]*std; P=[torch.nn.Parameter(p) for p in P]
def f(x):
    x=torch.clamp((x-mean)/std@P[0].T+P[1],0,1); x=torch.clamp(x@P[2].T+P[3],0,1); return ((x@P[4]+P[5])*sc).clamp(-cap,cap)
S=lambda z:torch.sigmoid(z/K)
def pred(x,h,z,b): return S((1-b)*(h[:,0]+f(x))+b*z+h[:,2].clamp(-20000,20000))
def ev(b):
    with torch.no_grad(): e=1e4*(pred(VX,VH,VZ,b)-S(VH[:,1]))**2; nm=VH[:,1].abs()<20000; return '%.1f/%.1f'%(e.mean(),e[nm].mean())
print('start alone',ev(0),'blend .75',ev(.75),flush=True)
N=len(X); B=8192; o=torch.optim.AdamW(P,lr=lr,weight_decay=1e-5); s=torch.optim.lr_scheduler.OneCycleLR(o,lr,total_steps=E*(N//B),pct_start=.1)
for e in range(E):
    p=torch.randperm(N,device=dev)
    for i in range(N//B):
        j=p[i*B:(i+1)*B]; l=((pred(X[j],H[j],Z[j],bl)-S(H[j,1]))**2).mean(); o.zero_grad(); l.backward(); o.step(); s.step()
    if e%5==4 or e==E-1: print(e+1,'alone',ev(0),'blend .75',ev(.75),'blend .5',ev(.5),flush=True)
with torch.no_grad():
    w=P[0]/std; b1=P[1]-w@mean; open(out,'wb').write(raw[:28]+b''.join(t.detach().cpu().numpy().astype('<f4').tobytes() for t in (w.reshape(-1),b1,P[2].reshape(-1),P[3],P[4],P[5])))
