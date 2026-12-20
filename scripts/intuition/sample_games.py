"""Sample archived SPRT games (games/sprt/games_*.jsonl[.gz]) into one file for `ktools intpick`.
usage: sample_games.py <sprt dir> <out.jsonl> <fraction> [seed]"""
import glob, gzip, os, random, sys

d, out, frac = sys.argv[1], sys.argv[2], float(sys.argv[3])
rng = random.Random(int(sys.argv[4]) if len(sys.argv) > 4 else 1)
files = sorted(glob.glob(os.path.join(d, 'games_*.jsonl')) + glob.glob(os.path.join(d, 'games_*.jsonl.gz')))
n = kept = 0
with open(out, 'w', encoding='utf8', newline='\n') as o:
    for f in files:
        op = gzip.open if f.endswith('.gz') else open
        try:
            with op(f, 'rt', encoding='utf8', errors='replace') as fh:
                for line in fh:
                    n += 1
                    if '"evals"' in line and rng.random() < frac:
                        o.write(line if line.endswith('\n') else line + '\n')
                        kept += 1
        except (OSError, EOFError) as e:
            print('skip', f, e, file=sys.stderr)
print(f'{kept} of {n} games from {len(files)} files -> {out}')
