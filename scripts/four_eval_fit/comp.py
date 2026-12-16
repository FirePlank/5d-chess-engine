"""4-player eval fit by component: `python comp.py <ffa|teams> [bootstraps]` in a folder with
<mode>.bin from `ktools v4data <mode> <games> <nodes> <seed> <mode>.bin [threads]`.
FFA: pairwise (Bradley-Terry) fit of final placement on each seat's features; Teams: logistic
fit of the result on the team difference (+ side to move). Prints logit per unit, with the
bootstrap (by game) standard error. Results of 2026-12-16 in four_search.rs's eval constants."""
import sys
from fit import *
mode=sys.argv[1]
a, X, res, fin = load(mode+".bin")
games=a[:,0].astype(int); teams= mode=="teams"
al = X[...,15] if not teams else np.ones(X.shape[:2])
mat = (X[...,0:5]@VAL + X[...,5]*6 + X[...,6])*al/100
cols={"mat_pawns":mat,"cover":X[...,7]*al,"enem":X[...,8]*al,"nc2":X[...,9]*al,"nc":X[...,10]*al,"zcol":X[...,17]*al,"zatt":X[...,18]*al,"kingatt":X[...,19]*al,
 "tl":X[...,13]*al,"hang_imm":X[...,20]*al,"hang_urg":X[...,21]*al,"hang_after":X[...,22]*al}
if not teams: cols.update({"pts":X[...,14],"alive":al})
names=list(cols); G=np.stack([cols[n] for n in names],-1)
mover=a[:,2].astype(int)
def fit(idx):
    if teams:
        dx=(G[idx,0]+G[idx,2]-G[idx,1]-G[idx,3]); tm=np.where(mover[idx]%2==0,1.,-1.)[:,None]
        dx=np.concatenate([dx,tm],1); y=res[idx,0:1]; m=np.ones_like(y); dx=dx[:,None,:]
    else:
        pairs=[(i,j) for i in range(4) for j in range(i+1,4)]
        dx=np.stack([G[idx,i]-G[idx,j] for i,j in pairs],1)
        y=np.stack([(res[idx,i]>res[idx,j]) for i,j in pairs],1).astype(float)
        m=np.stack([(res[idx,i]!=res[idx,j]) for i,j in pairs],1).astype(float)
    sd=dx.reshape(-1,dx.shape[-1]).std(0)+1e-9
    D=torch.tensor(dx/sd);Y=torch.tensor(y);M=torch.tensor(m)
    w=torch.zeros(dx.shape[-1],dtype=torch.float64,requires_grad=True)
    opt=torch.optim.LBFGS([w],max_iter=300,line_search_fn="strong_wolfe")
    def cl():
        opt.zero_grad(); l=(torch.nn.functional.binary_cross_entropy_with_logits(D@w,Y,reduction="none")*M).sum()/M.sum()+1e-4*(w**2).sum(); l.backward(); return l
    opt.step(cl); return w.detach().numpy()/sd
ug=np.unique(games); print(mode,"records",len(a),"games",len(ug))
w=fit(np.arange(len(a)))
rng=np.random.default_rng(0); B=[]
for b in range(int(sys.argv[2]) if len(sys.argv)>2 else 10):
    pick=rng.choice(ug,len(ug)); idx=np.concatenate([np.where(games==g)[0] for g in pick]); B.append(fit(idx))
sd=np.array(B).std(0)
nm=names+(["tomove"] if teams else [])
for n,v,s in zip(nm,w,sd): print(f"{n:>10} {v:8.4f} +- {s:.4f}  logit/unit")
