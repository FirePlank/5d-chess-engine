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
