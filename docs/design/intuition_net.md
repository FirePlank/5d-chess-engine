# Intuition network

A transformer that scores every board move of a 5D position and the position itself, trained on
deep-search action values (after DeepMind's "Grandmaster-level chess without search", 2024).
Goal: see ideas Kairos finds only after 10-13 plies (travel captures, sacrifices before a check,
queen travels onto an earlier king) and use that at the root.

## Pieces

| Part | Where |
|---|---|
| Position picks (archived SPRT games, site games) | `ktools intpick` (src/engine/intuition/label.rs), scripts/intuition/sample_games.py |
| Labels (per board move value + position value) | `ktools intlabel`, `.github/workflows/intlabel.yml`, scripts/intuition/label_run.sh |
| Tokens | src/engine/intuition/tokens.rs |
| Training arrays | `ktools intexport` |
| Model, trainer, export, parity | scripts/intuition/{model,train,export,parity}.py |
| Rust inference | src/engine/intuition/net.rs (`ktools intcheck` = parity dump) |
| Gate | `ktools intgate`, scripts/intuition/gate.py, suites in games/int/gate (from target/alloc) |
| Engine use | src/engine/ab.rs (root order, protected actions, disagreement time) |

## Data

Picks: per game the position before the largest swing of the recorded scores (the mover's win
chance by its own search against 1 - the opponent's next search, 0.25 or more) plus one random
position; 8x8 only; repeats (by position hash) dropped. Splits: 3% of openings (first 8 actions)
held out entirely (`ohold`), 3% of the other games (`hold`), the rest `train`.
Pool: 2.11M of 7.2M archived games (993 files) sampled at 30%, a quarter of those (528k games)
picked: 588k positions (125k swing positions). Site games: all 9,171 positions of the 440 site
games (games/site_human_1218/site_games_all.jsonl).

Labels (`intlabel 8000,6,80000,300000`): the position at 300k nodes (score, depth, best
action); the root's actions as the engine generates them (`AlphaBeta::root_actions`, mate probes
and up to the root cap of 1000); each board move of them searched over the actions playing it
(`set_root_actions`) at 8k nodes, the 6 best again at 80k. One table per position. Moves outside
the generated root actions get no label. A proven-lost position labels only its value.
A restricted search with `set_root_require` was tried first: with nothing allowed early in the
enumeration it walks the whole action space (minutes per move at many timelines).

Cost: about 1.3M nodes per position, 55-65 s per position per thread on the local box with 12
labelling threads.

## Tokens

Seen from the side to move (ranks mirrored and timelines negated for Black). One token per piece
of every timeline's last board, one per changed square of each of the 4 boards before it (its
contents there), and a position token (timeline count, active count). Fields: piece (12 kinds x
mine/theirs, empty, other, position), unmoved, file, rank, timeline (-10..10), time relative to
the present (-15..+4 half-turns), board role (must move, may move, opponent's, inactive, past).
Moves: from token, destination token (a piece on a last board) or none, destination file, rank,
timeline, time, piece there, board role.

## Model

Pre-LN transformer encoder with learned attention biases per head on the relative file/rank
(15x15) and timeline/time (41x39) of each token pair. Value head on the position token (logit of
the expected score); move head relu(W h_from + V (e_dest + h_dest)) -> policy logit and
action-value logit. Losses: value BCE, per-move action value BCE, and policy cross entropy
against softmax(win probability / 0.05) over the labelled moves.

Rust inference is plain f32 with a fixed operation order and its own exp: parity with PyTorch
(fp32, no TF32) is 2.4e-6 at most on 200 positions (random 4.5M-parameter net).

## Results

(below, as they come)

### Data so far (2026-12-21 morning)

- b1 on GitHub (36 shards, 5h10m): 175,917 of 180,171 picks labelled (~4.9k per 4-vCPU runner,
  ~3x the local rate per thread). 3 shards hung on one position past the 350 min job limit
  (artifacts still uploaded): label searches now also carry a movetime cap.
- Local (12 threads): ~22k positions by 07:00.
- Imitation sets (`ktools intgames`, every 10th scored position of 2 x 528k other archived games,
  played action = policy target, recorded score = value): bc1 2.05M, bc2 2.05M positions.

### Label noise

The 300k-node position search's action contains a best-labelled move in only 63% of positions;
on average 4.4 moves share the best label (multi-board actions); the gap from the best label to
the next is under 163 internal (~3.5 displayed cp at one timeline) in 25% of positions and under
643 in half. Strict top-1 against these labels is a noisy target for every player.

### Gate runs

Held-out = the labelled `hold`/`ohold` positions of b1 (8,709 with 2+ labelled moves, 1,836 of
them swing positions). Shallow searches: cold, one thread, counted mate scan.

| Player | held-out top-1 | top-3 | swing top-1 |
|---|---:|---:|---:|
| Kairos 8.5k nodes | 0.452 | | 0.278 |
| Kairos 25k nodes | 0.499 | | 0.328 |
| imitation only (bc256, 4.6M) + loc fine-tune | 0.284 | 0.466 | 0.197 (local hold) |
| g1: bc init, b1 fine-tune (win-prob policy target) | 0.281 | 0.471 | 0.148 |

Suites (top-1 / top-3 of the network; searches returned action):

| Suite | n | k8500 | k25000 | bc only (e1) | g1 |
|---|---:|---:|---:|---:|---:|
| 100 puzzles | 100 | 50 | 79 | 9 / 21 | 15 / 32 |
| 151 replication | 151 | 97 | 122 | 19 / 48 | 44 / 76 |
| tactics | 69 | 58 | 60 | 32 / 45 | 37 / 52 |
| sacrifices | 73 | 54 | 67 | 26 / 50 | 45 / 58 |
| attack suite | 14 | 5 | 5 | 4 / 6 | 4 / 7 |
| 600 swings (125k ref) | 600 | 351 | 448 | 130 / 255 | 165 / 288 |
| 50 misses (top-1/3/5) | 50 | 3 | 0 | 4 / 10 / 12 | 4 / 17 / 26 |

The old allocation model ranked 16 (misses model) / 8 (first model) of the 50 misses first.

Findings: imitation pretraining helps (fine-tune from it 0.278 vs 0.21 from scratch on 10k);
destination move layers + cross-pair geometry (g2, 5.9M) gave nothing at epoch 1 (0.281) and
cost 3x the training time; the win-probability policy target is flat in decided positions
(changed to the logit of the win probability / 0.5); a 0.5M net memorizes 2,000 positions only
after thousands of steps (no input bug: 0.80 train top-1 at 200 epochs).

### Improvements tried after g1 (all on the b1 held-out set, 8,954-10,117 positions)

| Run | Change | held-out top-1 | swing top-1 | misses top-1/3/5 |
|---|---|---:|---:|---|
| g1 | bc256b init, b1 + local, win-prob policy target | 0.285 | 0.152 | 4 / 17 / 26 |
| g2 | + destination move layers (2) + cross-pair geometry, 5.9M | 0.281 (ep 1, 3x slower) | 0.148 | 5 / 13 / 23 |
| g3 | logit policy target, 4x more optimizer steps (batch <= 64) | 0.271 | 0.149 | 7 / 23 / 29 |
| p4 | g1 recipe, b1 only, 3 epochs | 0.281 | 0.159 | 4 / 19 / 25 |
| p10 | p4 with 10 past half-turns of board changes (+24% tokens) | 0.281 | 0.158 | - |
| quarter | p4 on 42k positions (1/4 of b1) | 0.278 | 0.144 | - |
| sz384 | imitation only, 1M positions, 11.7M params | 0.258 (no fine-tune) | 0.120 | - |

Suites for p4 / g3: puzzles 18/42, 20/45; replication 39/76, 38/79; tactics 38/54, 41/52;
sacrifices 52/63, 46/60; attack suite 8/9, 5/9; 600 swings 154/286, 159/277 (top-1 / top-3).

Verdict: every variant plateaus at 26-28% top-1 against the deep labels, while 8.5k- and 25k-node
searches get 45% and 50% (swings: 15% against 28% / 33%). Four times the labelled data moves
top-1 by 0.3 points, ten past half-turns and the move layers by nothing, a bigger net is no
better. The labels' learnable signal beyond imitation of the engine's own play is small: the
dense fine-tune adds ~2 points over imitation alone. The gate is not met.

The one signal: the network's top-5 holds the answer of 29 of the 50 puzzles 25k-node search
misses (g3; top-3 23, top-1 7; the allocation model ranked 16 first).

Labelled data at the end: b1 175,917, b2 164,852 (35 of 36 shards; run cancelled at 4h40m),
local 37,263 = 378,032 positions (games/int/labels_b1, labels_b2, local1.tsv in this worktree;
picks b1.jsonl, b2.jsonl, local1.jsonl). b3 was cancelled before it started.

### Final test: protect the network's top 5 root actions

One patch on 859b0c9 (games/int/intuition_top5.patch): g3 embedded (native only, 18 MB f32;
the wasm build has no network), at the root the five actions whose least likely move has the
highest policy logit are never reduced (both root loops). Nothing else.

Cost: 54 ms per root inference at 75 tokens on one core; abbench NPS pairs on
data/bench_timeline.g at 60k nodes per position: new/base 0.634 median over 51 pairs (many-
timeline roots have up to 384 tokens).

SPRT intuition_top5 vs 859b0c9 (mixed.g, 8775 clock TC, 30 shards): **Elo -95.7 +/- 12.5**,
2580 games, LLR -10.85, H0 accepted at 8 minutes, rejected (games file deleted, Elo <= -30).
Most of this is cost: 37% fewer nodes plus ~55-60 ms of single-thread network time per root
search at a fast clock. Protecting five root actions from LMR also spends depth on actions the
search already orders low.

## Closed (2026-12-21)

The line is closed and nothing is merged to main. Reasons: the network plateaus at 26-28% top-1
against deep labels whatever the data, size or features, below the 45-50% of a cheap search;
the one engine use worth testing lost 96 Elo. What is left is the misses signal: on positions
25k-node search gets wrong, the network's top 5 holds the answer 58% of the time (29/50). A
cheaper, smaller network used only to order root actions, never to protect, or used offline to pick
positions for analysis, could reuse it. The code, labels (378k positions) and nets stay on this
branch (games/int: g1/g3/p4 checkpoints and .bin exports, labels_b1, labels_b2, local1.tsv).
