"""Weights of puzzlegen's rating from what people solved: rated puzzle rounds and the checkmates in
one people had in real games. Game rows carry their own terms for the size and stage of the
position (someone with many timelines late in a game is usually winning), so those say nothing
about puzzles. fit_rating.py [fit FREEDOM|cv]. Inputs in games/pr: human.jsonl (puzzlegen --human), ls_*.jsonl (--enrich)"""
import json,math,glob,sys
import numpy as np
from collections import defaultdict
from scipy.optimize import minimize
from concurrent.futures import ProcessPoolExecutor
H=[json.loads(l) for l in open('games/pr/human.jsonl',encoding='utf8')]; P={}
for f in glob.glob('games/pr/ls_*.jsonl'):
    for l in open(f,encoding='utf8'): p=json.loads(l); P[p['id']]=p
s=open('C:/Users/Jesse/Documents/Coding/Javascript/5d-chess-lab/.tools/pw/rounds.json',encoding='utf8').read()
R=[r for r in json.loads(s[s.index('{'):s.rindex('}')+1])['rows'] if r['rated'] and r['puzzle'] in P]
L=lambda x:math.log2(max(x,1)); B=400.; Q=math.log(10)/400
S=[('jump',120,60),('branch',220,80),('extra key move',150,70),('no check on own board',150,70),('own check, not mated there',60,50),('cross reach step',35,20),('boards x2',90,50),('lines x2',50,40),('choices x2',25,20),('escapes x2',8,8),('lookalike mate fails',40,40),('few mates x2',20,12)]
E=[('later steps share',.35,.15),('each more step',60,40),('quiet first move',60,50),('sacrifice',60,50),('fork',30,30),('engine effort x2',50,30),('idea ply',25,20),('no visible payoff',250,80),('save',160,80)]
W0=np.array([a[1] for a in S+E],float); SD=np.array([a[2] for a in S+E],float); ns=len(S); n=len(W0)
def step(x):
    m=x['mate']; near=m and x['own_check'] and x['looks_mate']
    return [x['travel']==1,x['travel']==2,min(x['keys']-1,3),not x['own_check'] and (m or x['cross_reach']>0),m and x['own_check'] and not x['looks_mate'],0 if near else min(max(x['cross_reach']-1,0),6),L(x['boards']),L(x['lines']),max(L(x['choices'])-5,0),max(L(x['escapes'])-2,0) if m else 0,min(x['fake_mates'],2),max(0,8-L(x['mates'])) if m and x['mates'] else 0]
def prep(p):
    f=p['features']; X=np.array([step(x) for x in f['sight']],float)
    return X,np.array([len(X)-1,f['quiet_key'],min(f['sacrifice']/900,1),f['fork_peak'],math.log2(max(f['find_nodes'],250)/250),min(max(f['idea_plies']-1,0),10) if f['payoff'] in('material','mate') else 0,f['payoff']=='none',f['payoff']=='save'],float)
def prate(w,X,e):
    c=X@w[:ns]; k=int(c.argmax()); o=c.sum()-c[k]
    return B+c[k]+w[ns]*o+e@w[ns+1:],np.r_[X[k]+w[ns]*(X.sum(0)-X[k]),o,e]
def oldh(s):
    b,l=max(s['boards'],1),max(s['lines'],1); return 400+(220+120*math.log2(b) if b>1 else 0)+140*min(math.log2(l),4)+(0 if s['own_check'] else 150)+(60 if s['travel']==2 else 0)
runs=defaultdict(int)
for h in H: runs[h['game'],h['who']]+=1
Zn=np.array([[1,L(h['sight']['lines']),L(h['sight']['boards']),L(h['sight']['choices']),h['ply']/10] for h in H],float); Zn[:,1:]=(Zn[:,1:]-Zn[:,1:].mean(0))/Zn[:,1:].std(0)
D=[dict(k='p',u=r['who'],g='p%d'%i,x=prep(P[r['puzzle']]),z=np.zeros(5),y=float(r['win']),old=P[r['puzzle']]['rating'],wt=1.) for i,r in enumerate(R)]
D+=[dict(k='h',u=h['who'],g=h['game'],x=(np.array([step(h['sight'])],float),np.zeros(len(E)-1)),z=Zn[i],y=float(h['found']),old=oldh(h['sight']),wt=runs[h['game'],h['who']]**-.5) for i,h in enumerate(H)]
def fit(D,lam=1.,mode='new'):
    us=sorted({d['u'] for d in D}); ix={u:i for i,u in enumerate(us)}; m=len(us)
    k=n if mode=='new' else 1
    # rating weights (or one slope), player strengths, game terms, mean strength
    c0=np.r_[W0 if mode=='new' else [1.],np.full(m,1100.),np.zeros(5),1100.]; c0=np.r_[c0,.7,.7]; sc=np.r_[SD*max(lam,1e-6) if mode=='new' else [.5],np.full(m,300.),np.full(5,150.),300.,.35,.35]
    U=np.array([ix[d['u']] for d in D]); Z=np.array([d['z'] for d in D]); y=np.array([d['y'] for d in D]); wt=np.array([d['wt'] for d in D]); old=np.array([d['old'] for d in D])
    KP=np.array([d['k']=='p' for d in D])
    def f(v):
        z=c0+sc*v; w=z[:k]; th=z[k:k+m]; o=z[k+m:-3]; a_=np.where(KP,z[-2],z[-1])
        if mode=='new':
            a=[prate(w,*d['x']) for d in D]; r=np.array([x[0] for x in a]); J=np.array([x[1] for x in a])
        elif mode=='old': r=1000+w[0]*(old-1000); J=(old-1000)[:,None]
        else: r=np.full(len(D),1000.); J=np.zeros((len(D),1))
        t=(th[U]-1000-a_*(r-1000)+Z@o)*Q; q=1/(1+np.exp(-np.clip(t,-40,40))); v_=(wt*np.logaddexp(0,np.where(y>0,-t,t))).sum(); e=wt*(q-y)*Q
        ea=e*(r-1000); g=np.r_[-((e*a_)@J),np.bincount(U,e,m),e@Z,0.,-ea[KP].sum(),-ea[~KP].sum()]
        dt=(th-z[-3])/300; val=v_+.5*(v[:k]@v[:k])+.5*(dt@dt)+.5*(v[k+m:]@v[k+m:]); G=g*sc; G[:k]+=v[:k]; G[k:k+m]+=dt; G[-3]-=dt.sum(); G[k+m:]+=v[k+m:]
        return val,G
    lo=[(-W0[i]/sc[i],None) for i in range(n)] if mode=='new' else [(0,0)]
    r=minimize(f,np.zeros(len(c0)),jac=True,bounds=lo+[(None,None)]*(m+6)+[(-2,None)]*2,method='L-BFGS-B',options={'maxiter':400}); z=c0+sc*r.x
    return dict(mode=mode,w=np.maximum(z[:k],0),th=dict(zip(us,z[k:k+m])),o=z[k+m:-3],mu=z[-3],a=(z[-2],z[-1]),ok=r.success)
def pred(M,d):
    r=prate(M['w'],*d['x'])[0] if M['mode']=='new' else 1000+M['w'][0]*(d['old']-1000) if M['mode']=='old' else 1000.
    t=(M['th'].get(d['u'],M['mu'])-1000-M['a'][d['k']=='h']*(r-1000)+d['z']@M['o'])*Q; return t
def job(a):
    s,k,lam,mode=a; g=np.random.default_rng(s); gs=sorted({d['g'] for d in D}); m=dict(zip(gs,g.permutation(len(gs))%6))
    M=fit([d for d in D if m[d['g']]!=k],lam,mode); return lam,mode,s,{i:pred(M,d) for i,d in enumerate(D) if m[d['g']]==k}
if __name__=='__main__':
    if sys.argv[1]=='fit':
        lam=float(sys.argv[2]); M=fit(D,lam); print('converged',M['ok'],'game terms',M['o'].round(),'mean player',round(M['mu']),'scales',M['a'])
        for (a,b,c),v in zip(S+E,M['w']): print(f'  {a:28s} start {b:6} -> {v:6.2f}')
        json.dump(M['w'].tolist(),open('games/pr/w2.json','w'))
    else:
        V=[('none',1.),('old',1.)]+[('new',l) for l in(0,.25,.5,1.,1.5,2.5)]; ns_=4
        with ProcessPoolExecutor(8) as ex: O=list(ex.map(job,[(s,k,l,m) for m,l in V for s in range(ns_) for k in range(6)]))
        T={}
        for m,l in V:
            T[m,l]=np.mean([[({i:t for a in O if a[0]==l and a[1]==m and a[2]==s for i,t in a[3].items()})[i] for i in range(len(D))] for s in range(ns_)],0)
        y=np.array([d['y'] for d in D]); K=np.array([d['k'] for d in D]); pid=np.array([d['u'] for d in D]); wt=np.array([d['wt'] for d in D]); us=np.array(sorted(set(pid)))
        ll={k:wt*np.logaddexp(0,np.where(y>0,-t,t)) for k,t in T.items()}; g=np.random.default_rng(0)
        for (m,l),t in T.items():
            d=ll['old',1.]-ll[m,l]; by=np.array([d[pid==u].sum() for u in us]); b=np.mean([by[g.integers(0,len(us),len(us))].sum()>0 for _ in range(4000)])
            f=lambda q:(ll[m,l][q].sum()/wt[q].sum())
            print(f'{m:5s} freedom {l:4}: error puzzles {f(K=="p"):.4f}  games {f(K=="h"):.4f}  both {f(K!=""):.4f}   beats old in {100*b:.0f}% of resamples')
