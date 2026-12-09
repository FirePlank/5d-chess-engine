"""SPSA tuning of the engine's `T_<name>` search constants (fishtest's recipe) with local games.

Each iteration perturbs every parameter by +-c_k, plays `--games` paired games (ktools-free:
target/release/sprt.exe, theta+ as new, theta- as base, mixed book) and moves theta by
a_k / c_k * (wins - losses) * delta. State is saved after every iteration (resumable).

  python scripts/spsa.py <state.json> [--iters 1300] [--games 30] [--tc 5+0.05] [--conc 15]

The engine (games/spsa/kairos_tune.exe, with sprt.exe beside it) must be built with the
tunables patch (games/sprt/patches/spsa_tunables.patch).
"""
import argparse, json, math, os, random, re, subprocess, sys

# name: (start, c_end, min, max)
PARAMS = {
    'LMR_BASE': (100, 10, 0, 250),
    'LMR_DIV': (300, 15, 150, 600),
    'SING_MARGIN': (100, 10, 20, 300),
    'ASP_WINDOW': (750, 60, 200, 2000),
    'RFP_MARGIN': (250, 20, 80, 600),
    'NMP_DIV': (400, 30, 200, 800),
    'COMBO_MARGIN': (250, 25, 50, 800),
    'HIST_MUL': (8, 1, 2, 20),
    'HIST_CAP': (4000, 300, 1000, 12000),
    'EFFORT_SCALE': (75, 5, 40, 100),
}
R_END, ALPHA, GAMMA = 0.002, 0.602, 0.101


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('state')
    ap.add_argument('--iters', type=int, default=1300)
    ap.add_argument('--games', type=int, default=30)
    ap.add_argument('--tc', default='5+0.05')
    ap.add_argument('--conc', type=int, default=15)
    a = ap.parse_args()
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    # Own copies (SPSA_BIN, default games/spsa): a rebuild of target/ must not swap them mid-run.
    bins = os.environ.get('SPSA_BIN', os.path.join(root, 'games', 'spsa'))
    exe = os.path.join(bins, 'kairos_tune.exe')
    sprt = os.path.join(bins, 'sprt.exe')
    if os.path.exists(a.state):
        st = json.load(open(a.state))
    else:
        st = {'k': 0, 'theta': {n: float(p[0]) for n, p in PARAMS.items()}, 'games': 0, 'score': 0, 'history': []}
    n_it = a.iters
    big_a = 0.1 * n_it
    while st['k'] < n_it:
        k = st['k'] + 1
        theta = st['theta']
        plus, minus, delta = {}, {}, {}
        for n, (_, c_end, lo, hi) in PARAMS.items():
            c = c_end * n_it ** GAMMA
            ck = c / k ** GAMMA
            d = random.choice((-1, 1))
            delta[n] = (d, ck)
            plus[n] = min(hi, max(lo, theta[n] + ck * d))
            minus[n] = min(hi, max(lo, theta[n] - ck * d))
        cmd = [sprt, '--new', exe, '--base', exe, '--book', os.path.join(root, 'data', 'books', 'mixed.g'),
               '--tc', a.tc, '--concurrency', str(a.conc), '--compact', '--seed', str(1000 + k),
               '--min-games', str(a.games), '--max-games', str(a.games)]
        for n in PARAMS:
            cmd += ['--new-option', f'T_{n}={round(plus[n])}', '--base-option', f'T_{n}={round(minus[n])}']
        out = subprocess.run(cmd, capture_output=True, text=True, cwd=root).stdout
        m = re.search(r'Games: \d+ \(W (\d+) / D (\d+) / L (\d+)\)', out)
        if not m:
            print('no result:', out[-500:], file=sys.stderr)
            continue
        w, d_, l = map(int, m.groups())
        result = w - l
        for n, (_, c_end, lo, hi) in PARAMS.items():
            c = c_end * n_it ** GAMMA
            a_coef = R_END * c_end ** 2 * (big_a + n_it) ** ALPHA
            ak = a_coef / (big_a + k) ** ALPHA
            d, ck = delta[n]
            theta[n] = min(hi, max(lo, theta[n] + ak / ck * result * d))
        st['k'] = k
        st['games'] += w + d_ + l
        st['score'] += result
        if k % 10 == 0:
            st['history'].append({'k': k, 'theta': dict(theta)})
        tmp = a.state + '.tmp'
        json.dump(st, open(tmp, 'w'), indent=1)
        os.replace(tmp, a.state)
        print(f'k {k} W {w} D {d_} L {l} | ' + ' '.join(f'{n} {theta[n]:.1f}' for n in PARAMS), flush=True)


if __name__ == '__main__':
    main()
