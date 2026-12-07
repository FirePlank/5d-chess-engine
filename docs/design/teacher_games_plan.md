# Teacher games: teaching the net what deeper search knows (plan, 2026-12-06)

## Why

Site losses op7pTy and qayxss (games/site_losses3/) show the blind spot every earlier loss round
showed: the king opened (f7 gone, g-file open) facing a queen that can travel onto a past board.

- After 9. Nxf7 Kxf7 Kairos rates Black fine even at 120 s / 14 threads / depth 14.
- Bb8, the move that makes the attack decisive, appears only at root depth 12-13 (~100M nodes).
- The cost is inherent: about 90% of the nodes sit in 2-3-timeline subtrees, mostly in check,
  with an effective branching factor near 4. It is not a pruning bug, and narrowing evasions has
  always lost Elo.
- A checks-only mate solver finds these wins only 1-4 moves before the end, later than the
  normal search does (games/site_losses3/solve*.txt).

So the fix has to come from the evaluation. The net learns from game results and the games'
own search scores. In self-play neither side finds these attacks, so the data never shows the
danger, and main-vs-main self-play has hurt three times anyway.

Teacher games break that loop. One side (the teacher) searches several times longer:
- its search scores are deeper labels for the positions where it moves;
- its wins show which positions the normal-depth eval misjudges.

Over rounds the knowledge moves backwards:
1. A net that knows the position before Bb8 is lost lets a normal search see that a few plies
   sooner.
2. That search's games then teach the position before that.

## What already failed, and how this differs

| Tried | Result | Difference here |
|---|---|---|
| Deep relabels of SPRT positions (16k at 2M nodes, 210k at 1M) | no gain | labels only, on positions normal play chose; here the deep side also *plays*, reaching the attacks |
| Main-vs-main self-play data (20k nodes; 10+0.1 mixed book) | -18, -14, -17 | same strength both sides, so no new knowledge in the results |
| HCE/NNUE travel-check terms, past-board 8 | -5.7, -85.9, -6.7 | hand features; here the net learns from outcomes |
| In-tree mate probes, extensions | all <= 0 | search cost; this costs nothing at play time |

Risk stays real: the gain could be zero, as with the relabels. The pilot is sized to find out
cheaply.

## Steps

### 1. Measure first: an attack suite (local, ~1 h)

`data/attack_suite.g`: the decisive positions of every site loss (games/site_losses2, site_losses3:
the winner's last ~8 moves before the attack was decisive) plus data/sac_mined.g (73).

Per position, record:
- the static eval and the 1 s / 1-thread search score;
- the nodes until the winning move is first preferred.

This is the before/after yardstick next to the SPRT. A net that fixes the blind spot moves these
scores toward the known result.

### 2. Harness: time odds (sprt.rs + sprt_run.sh, small)

Add a separate clock for the new engine: `--tc-new <base+inc>` in src/bin/sprt.rs, with each
side keeping its own clock and the `go` line carrying both, and `TC_NEW` in scripts/sprt_run.sh.
- Teacher = new side (main's engine) at **80+0.8**.
- Student = old side (the same engine) at **10+0.1**.
- 8x time is about 1.5-2 plies.
- Colors alternate in pairs as usual, so the teacher plays both sides of every opening.

### 3. Openings: half attack-prone, half normal

- **Attack-prone half:** `data/books/attack.g`, built by a new `ktools exposedmine` over recent
  SPRT games. It takes positions at plies 10-30 where a side's f-pawn is gone or its king left
  e1/e8 while the opponent's queen or bishop can travel onto a past board within 2 squares of
  that king, deduplicated and balanced (within ~100 cp at 1 s). It also includes the site-loss
  opening lines (London 6...g6 7. Bxf5, the Tones lines) up to the point before the sacrifice.
- **Normal half:** data/books/mixed.g, so the net doesn't drift.

### 4. Export: deep labels only where the teacher moved

Add `NNUE_TEACHER_SIDE=new` to `ktools nnuedata`:
- positions where the student moved keep the result but their score becomes NaN (result-only),
  because those shallow scores are the blind ones;
- positions where the teacher moved keep both.

train.py already handles NaN scores (`target`: result only).

### 5. Pilot data run (GitHub, ~4 h, one run)

- SELFPLAY-style run: new = old = main, `TC_NEW=80+0.8`, BOOK = attack.g and mixed.g interleaved,
  MIN_GAMES = the target, 40 shards.
- Estimate: 10+0.1 SPRTs do ~25k games/h. A teacher game costs ~4.5x, so **~5k games/h, ~20k in
  4 h** (~400k records).
- This runs only when no trained net is waiting for its SPRT (the train -> test -> generate
  order).

### 6. Train (local, ~1 h, one training at a time)

The ft11e6 recipe: fine-tune the shipped net, 6 epochs, lr 3e-4, lam 0.7.
- **Candidate:** teacher data @2 plus p_nn15 and p_nn16 @1.
- **Control:** already measured. ft16b (the same fine-tune on p_nn15 and p_nn16 alone) lost
  -3.8 +/- 7.2, so a candidate that beats that is the teacher data's doing.

### 7. Judge

- **Attack suite:** the scores must move toward the known results. If they don't, stop: the data
  isn't teaching the blind spot.
- **SPRT:** mixed book, 10+0.1, as usual. It merges on Elo > 0 (the retrain rule).
- **Also on timelines4.g:** the blind spot lives in multi-timeline attacks.

### 8. Iterate

If round 1 merges, generate round 2 with the new net. Each round should push the eval's
knowledge of the attack a few plies earlier. Stop when the attack suite stops moving or two
rounds in a row are flat.

## Built (2026-12-06)

- **Time odds:** `sprt --tc-new 80+0.8` (NEW on its own clock, BASE on `--tc`).
  - `TC_NEW=80+0.8` in scripts/sprt_run.sh and `tc_new` in the remote workflow; identical
    engines are allowed when it is set.
  - Local check at 8+0.08 against 2+0.02: 16 games, no forfeits.
- **Export:** `NNUE_TEACHER_SIDE=new|old` in `ktools nnuedata`.
  - The other engine's positions become result-only.
  - Checked: the kept scores are the deeper side's (mean depth 5.7 vs 4.3).
- **Miner:** `ktools exposedmine <out.g> <max> <games.jsonl>...`.
  - It takes one timeline, present turn 5-16, the game's score within 300 cp, and the enemy's f-pawn
    gone or its king off its back-rank homes while the side to move has a queen. EXP_TRAVEL=1
    also requires an immediate travel next to the king; that was too strict, since the site
    attacks start before one exists.
  - Over the 12 latest SPRT files: 23,074 positions from 74,524 games. It catches both site
    losses right after Kxf7.
- **Openings:** data/books/attack.g has every 11th mined position plus the 3 site-loss ones (2,101
  in all). For the pilot it is interleaved 50/50 with data/books/mixed.g.
- **Attack suite:** data/attack_suite.g, 14 decisive moments of the site losses, in tactics
  format.
  - Baseline at main 2db8c3e, `ktools tactics data/attack_suite.g 2000 1`: **7/14**.
  - The 7 misses are the blind spot: 6...g6, Nxf7 in both games, Qh3 in both games, and Bb8 in
    both games.
  - The queen travels and the late mates are already found.

## Work items, in order

1. `ktools attacksuite` + data/attack_suite.g (step 1)
2. sprt.rs `--tc-new`, sprt_run.sh `TC_NEW` (step 2)
3. `ktools exposedmine` + data/books/attack.g (step 3)
4. nnuedata `NNUE_TEACHER_SIDE` (step 4)
5. Pilot run, export, fine-tune, suite, SPRT (steps 5-7)

Items 1-4 are code with no Elo risk (tools and harness), so they go to main once tested. Item 5
follows the usual data/SPRT rules: latest net, one SPRT at a time.

## Pilot result (2026-12-07): rejected

- **Games (teacher1):** 24,000 at 80+0.8 vs 10+0.1 on data/books/teacher.g, same engine (main
  9908b23). The teacher scored +256.3 +/- 5.2 Elo. The games are in games/nnue/teacher1.jsonl,
  outside the SPRT export glob.
- **Export:** `NNUE_QUIET=1 NNUE_TEACHER_SIDE=new` gave 438,517 records (games/nnue/t_teacher1).
- **Fine-tune (q_ft_t1):** the ft16b recipe with t_teacher1@2 added
  (games/nnue/ft_t1.sh). Validation was flat; the best checkpoint was epoch 4.
- **Suites at 1 thread:**
  - The attack suite stayed at 7/14, with the same misses. Nxf7 now evaluates at +4 cp instead of being
    refuted, but Qh3 and Bb8 still need depth 12-13.
  - data/sac_mined.g went from 64/73 to 65/73.
- **SPRT net_teacher1 vs 1258459:** -6.5 +/- 6.2 Elo over 9,022 games on the mixed book at 10+0.1, H0
  accepted. The control ft16b (the same recipe without teacher data) was -3.8 +/- 7.2, so the
  teacher data added nothing measurable and may have cost a few Elo.
- **Reading:** the 8x-time scores do not carry what the attack positions need. The missed moves
  are deep tactics (depth 12+), which a static eval at the student's depth cannot encode from a
  few hundred thousand positions. More teacher data would only change that if the teacher side
  searched much deeper than 8x time allows, so this route is parked.
