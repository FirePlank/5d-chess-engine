"""sprt_openings.py games.jsonl...: Elo with 95% error bars that count each opening as one group (repeated openings are not independent games)."""
import json,collections,math,random,sys
def elo(s): s=min(max(s,1e-6),1-1e-6); return -400*math.log10(1/s-1)
def op(g):
    k=0; o=[]
    for x in g['moves'].split():
        if k>=int(g['book']): break
        o.append(x); k+=(x!='submit')
    return g['position']+' '.join(o)
for f in sys.argv[1:]:
    c=collections.defaultdict(list)
    for x in open(f,encoding='utf8'):
        if x.strip(): g=json.loads(x); c[op(g)].append(float(g['score']))
    n=sum(map(len,c.values())); m=sum(map(sum,c.values()))/n; G=len(c)
    se=math.sqrt(G/(G-1)*sum((sum(v)-m*len(v))**2 for v in c.values()))/n; eff=n*n/sum(len(v)**2 for v in c.values())
    e=[sum(v)/len(v) for v in c.values()]; me=sum(e)/G; sq=math.sqrt(sum((x-me)**2 for x in e)/(G-1)/G)
    d=400/math.log(10)/(m*(1-m))
    print(f"{f.split('games_')[-1]:26s} {n:5d} games {G:4d} openings | Elo {elo(m):+6.1f} +- {1.96*se*d:4.1f} | each opening once {elo(me):+6.1f} +- {1.96*sq*d:4.1f} | worth {eff:.0f} openings")
