#!/usr/bin/env python3
"""How much sooner threads reach a depth: a fast stand-in for a multi-threaded SPRT.

    python scripts/smp_ttd.py games.jsonl THREADS NODES POSITIONS engine.exe [engine.exe ...]

Each game position's depth is what a slightly different one-thread search (EvalBlend 74) completes
in NODES nodes. (The timed search must not choose it: it would pick the depths it happened to
finish cheaply, and every other search would look slow.) Then one thread of the first engine and
THREADS threads of every engine search to that depth, in random order. Two lanes run at a time
(2 x THREADS threads: keep that within the physical cores). Prints the speedup over one thread
(geometric mean, 95% interval), the same against the first engine, the nodes all threads
searched per node of one thread, and how often the move is the one-thread search's.
An engine may carry an environment variable: engine.exe@NAME=value.
"""
import json, math, os, random, subprocess, sys, threading, time

path, threads, nodes, npos = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
exes = sys.argv[5:]
LANES = 2


class Engine:
    def __init__(self, exe, t, blend=75):
        exe, _, env = exe.partition('@')
        env = {**os.environ, **dict([env.split('=')])} if env else None
        self.p = subprocess.Popen([exe], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        for o in (f'Threads value {t}', 'Hash value 128', 'MateVerify value counted', f'EvalBlend value {blend}'):
            self.say('setoption name ' + o)

    def say(self, x):
        self.p.stdin.write(x + '\n')

    def search(self, pos, go):
        self.say('5ducinewgame'); self.say('position ' + pos); self.say('isready')
        while self.p.stdout.readline().strip() != 'readyok':
            pass
        t0, depth, n = time.perf_counter(), 0, 1
        self.say('go ' + go)
        while True:
            l = self.p.stdout.readline()
            if not l:
                sys.exit(f'engine died on: position {pos} | go {go}')
            if ' depth ' in l and 'lowerbound' not in l:
                depth = int(l.split(' depth ')[1].split()[0])
                n = max(n, int(l.split(' nodes ')[1].split()[0])) if ' nodes ' in l else n
            if l.startswith(('bestmove', 'nobestmove')):
                return time.perf_counter() - t0, depth, n, l.strip()


rng = random.Random(7)
games = [l for l in open(path) if '"moves"' in l]
rng.shuffle(games)
positions = []
for g in games:
    g = json.loads(g)
    acts = [a for a in g['moves'].split(' submit') if a.strip()]
    if len(acts) >= 10:
        positions.append(g['position'] + ' moves' + ' submit'.join(acts[:rng.randrange(4, len(acts) - 4)]) + ' submit')
lock, rows, nxt = threading.Lock(), [], [0]


def lane(k):
    pick, es = Engine(exes[0], 1, 74), [Engine(exes[0], 1)] + [Engine(x, threads) for x in exes]
    r = random.Random(k)
    while True:
        with lock:
            if len(rows) >= npos or nxt[0] >= len(positions):
                break
            pos = positions[nxt[0]]
            nxt[0] += 1
        t, d, _, _ = pick.search(pos, f'nodes {nodes}')
        if not 4 <= d <= 14 or t < 0.05:
            continue
        res = [None] * len(es)
        for i in r.sample(range(len(es)), len(es)):
            res[i] = es[i].search(pos, f'depth {d}')
        with lock:
            rows.append(res)
    for e in [pick] + es:
        e.say('quit')


ls = [threading.Thread(target=lane, args=(k,)) for k in range(LANES)]
[t.start() for t in ls]
[t.join() for t in ls]


def ci(v):
    m = sum(v) / len(v)
    e = 1.96 * math.sqrt(sum((x - m) ** 2 for x in v) / (len(v) - 1) / len(v))
    return f'x{math.exp(m):.2f} [{math.exp(m - e):.2f}, {math.exp(m + e):.2f}]'


print(f'{len(rows)} positions, {threads} threads')
for i, x in enumerate(exes, 1):
    one = ci([math.log(r[0][0] / r[i][0]) for r in rows])
    first = ci([math.log(r[1][0] / r[i][0]) for r in rows])
    n = ci([math.log(r[i][2] / r[0][2]) for r in rows])
    print(f'{x[-24:]:24} vs 1 thread {one}  vs first {first}  nodes {n}  same move {sum(r[i][3] == r[0][3] for r in rows)}/{len(rows)}')
