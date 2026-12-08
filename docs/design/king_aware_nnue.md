# King-aware NNUE: giving the net a sense of where the king is

Status: proposal (2026-12-07). Supersedes nothing; complements `docs/design/nnue_plan.md`, which
already asked for "a modest king-relative feature component only after a controlled comparison".

## Why

Every recent site loss turned on an exposed king (the f7 sacrifice lines, Qxh7+/Nh5+ in JGB7ss,
the London Ng5 attacks). The engine finds the deciding moves only at depth 12-13. Search work can
shave that a little (king_exposed_lmr, travel_check_reach). An evaluation that already says "this
king is in trouble" makes the search look in the right place sooner, and it costs no depth.

What the net sees today (data/kairos.nnue, KNNUE003: NB 2048, acc 128, emb 32, hidden 32, racc 0):

- Per board, sparse features **(kind, own/enemy, square)** plus unmoved flags, from both colours'
  views, are summed into a 128-wide accumulator per view, then go through a clipped ReLU to a
  32-wide board embedding. Embeddings are pooled by role (mandatory, optional, opponent, inactive,
  past near, past far).
- The king is one feature among the others. "King on g8, f7 pawn gone, enemy queen on h5" can
  only be represented by the 128 hidden units after the sum. The first layer, which holds almost
  all of the parameters, has no piece-to-king interaction.
- Cross-board danger (travel attacks onto past boards) reaches the head only through the HCE
  counts (`royal_5d`, `past_line`) in the 172 dense inputs. The learned relation channel
  (`relation_features`, racc) never paid in SPRT.

In chess, conditioning the piece features on the king is the single most important NNUE input
idea: HalfKP was the original NNUE, and Stockfish's HalfKAv2_hm (king-square buckets with
horizontal mirroring, plus a factorizer during training) is still its first layer. Kairos never
tried it, because a 5D board can hold 0, 1 or several royals. That problem has a simple answer
(below).

## Design constraints learned the hard way (from memory/NNUE results)

1. **Speed is Elo.** acc 256 was better offline and lost -7.2 in play. Anything that makes the
   per-leaf cost larger needs to buy that back. The cost per new board today is an incremental
   update (~0.4 us) + the l2 layer (~0.45 us).
2. **Fine-tuning the shipped net works; from-scratch retrains plateaued.** ft11 +10.2 and ft11e6
   +24.7 came from fine-tuning the shipped .pt; net_past11 from scratch was -5.0. So a new
   architecture should be a **strict superset of the current net**: new weights start at zero,
   so the first network is *exactly* the shipped one, and fine-tuning can only move away from it
   where the data says so.
3. **Data is fixed at ~400k SPRT games** (p_nn13..17, ~9M quiet records). Rare combinations get
   few updates, so the new parameters must be **few, or factorized** (shared base weights + small
   deltas).
4. **Pooling shape is fragile** (PAST_BACK 8 into past_far: -85.9). Don't touch roles or pooling in
   the same change.
5. **The site downloads the net** (wasm). The net is 0.55 MB today; a 4-8 MB first layer is a real
   cost there.

## Candidates

### A. King-zone features (recommended first)

Add a second sparse feature set per board and view, relative to **that view's own royal(s)**:

    (kind, own/enemy, dx, dy, royal rank class)   for pieces with |dx| <= 2 and |dy| <= 2

- 12 kinds x 2 x 25 offsets x 3 rank classes (back rank / second / advanced) = **1,800
  features**, + ~2 flags (no royal on this board, several royals). That is 0.46 MB more i16
  weights at acc 128 (net 0.55 -> 1.0 MB).
- **Empty zone squares count too**: an "empty" kind for offsets with no piece. A missing f7 pawn
  is the signal, and an empty square is otherwise invisible to a sum of piece features.
- Several royals: each adds its own zone features (multiplicity is explicit; no arbitrary
  anchor). No royal: one "kingless" flag feature.
- Both views: view v's zone is around v's own king, so the *enemy* king's shelter appears in the
  opponent view's accumulator, and the embedding sees both (it concatenates them).
- **Cost:** a board's zone features change when a piece enters or leaves the 5x5 window, or
  all at once when the king moves. A king move is a refresh of the zone part only (~25 rows),
  which is cheaper than a full board refresh. Most moves touch 0-2 zone rows.
- **Init:** zone rows start at 0, so the net equals the shipped one. Then fine-tune with the
  ft11e6 recipe on p_nn13..17.
- **Why first:** it targets exactly the failure (shelter and attackers next to the king), the
  first-layer cost is small, and the inference cost barely changes.

### B. HalfKA-5D: king-bucketed board features with mirroring (the chess-proven form)

Each view's piece features become **(own-king bucket, kind, own/enemy, square)**:

- Buckets from the view's own king square with **horizontal mirroring** (king on files e-h:
  mirror the board, so 32 squares). Then 8 buckets (back-rank corner, back-rank centre, 2nd
  rank, advanced, x queen side/king side after mirroring), plus "no royal" and "several royals"
  buckets that use the plain features (the fallback the old plan asked for).
- **Factorizer:** train as base(kind, own/enemy, sq) + delta(bucket, kind, own/enemy, sq). At export
  the two are summed into one table per bucket, so inference is the same one-row-per-piece sum
  as today. Base = shipped ft weights and deltas = 0 at init give an exact copy of the shipped net.
- **Cost:** the first-layer table grows x10 (2048 x 10 x 128 i16 = 5.2 MB). Accumulator cost per
  move is unchanged. A king move into another bucket forces a full refresh of that view (rare
  outside endgames, but 5D kings flee by travel more often). Memory traffic: the bigger table
  means more cache misses. This is the main speed risk; measure it with abbench NPS pairs.
- **Data risk:** 10x first-layer parameters on 9M records. The factorizer is what makes this
  workable in chess with far more data; here it is essential.

### C. Threat features (later, only if A or B pays)

Recent strong engines add sparse "attacker kind -> attacked kind/square" features. For 5D the
expensive part is cross-board attacks, which `relation_features` already tried (racc, no Elo).
Same-board threats only, limited to the royal zone, would be a small extension of A.

### D. Bigger accumulator or deeper head

Already measured: acc 256 lost on speed. Not proposed.

## Recommendation

**A, then B.** A is the cheapest direct encoding of "is this king exposed", costs ~0.5 MB and
almost no speed, and with zero-init plus a fine-tune it starts at exactly current strength. If A
gains, B is the next step. If A is flat, B's 10x table is unlikely to pay on this much data either,
and the next lever is data rather than shape.

## Plan for A (about 2-3 days of work, 1 training, 1 SPRT)

0. **Diagnostic, half a day, before any code.** On held-out p_nn17 records, split the shipped net's
   result log loss by an exposure flag (own king's zone has <= 1 own pawn, or the king is off its
   back rank with queens on). If the exposed bucket is not clearly worse than the rest, stop: the
   net already sees it.
1. **Trainer** (`scripts/nnue/train.py`): derive zone features from each board's existing feature
   list (the king feature gives the royal square). No re-export needed. Add a second
   `EmbeddingBag(NZ, acc)` summed into the same accumulator (or rows appended to `ft`), with rows
   initialised to zero. `--init` loads the shipped .pt into the old rows.
2. **Format:** KNNUE004 = 003 + NZ zone rows. The engine reads 003 nets as NZ = 0, so the current
   net keeps working and the site can roll out independently.
3. **Engine** (`src/engine/nnue.rs`): `zone_features(b, h, view)`; in `update_board` handle
   changed squares inside a window, or a moved royal (zone refresh). Prove exactness against
   the trainer's reference (`--parity`, as for every net change) and with the existing
   cached-vs-reference test.
4. **Speed check:** abbench NPS pairs, main vs zone build with the shipped net padded with zero
   rows (identical node oracle by construction) on bench_ab.g, m6.g and tl4.g. Budget: <= 3% NPS.
5. **Fine-tune:** ft11e6 recipe (6 epochs, lr 3e-4, lam 0.7) on p_nn16 + p_nn17 (data the shipped
   net has not seen) with the zone rows trainable. Control: the same fine-tune without zone rows
   (net_ft17; that run is ready to go anyway, since p_nn17 is exported).
6. **Judge:** attack suite (data/attack_suite.g, 7/14 now) and sac_mined.g, then **one** SPRT on the
   mixed book at 10+0.1 vs the control's result. Merge on the retrain rule (Elo > 0).

Risks: zone features also change on quiet moves near the king, so incremental updates get a little
more work; the "empty" kind adds up to 24 features per board per view. If step 4 shows too
much cost, drop the empty-square features and keep piece-only zone features.

## Step 0 result (2026-12-07): the simple signal is already in the net

`scripts/nnue/exposure_diag.py` on 396k p_nn17 records (games the shipped net never trained on).
Records are bucketed by the kings on their mandatory boards (exposed = at most one own pawn next
to the king). "Gap" is the result log loss of the net minus that of the search score on the
same records:

| Bucket | Share | Gap |
|---|---|---|
| both sheltered, queens on | 38% | 0.005 |
| one or both exposed, queens on | 43% | 0.015-0.022 |
| exposed, no queens | 14% | 0.022-0.031 |

The net falls 3-6x further behind the search where a king is exposed, with no systematic bias
(net minus teacher about 0). But a 5-fold, game-grouped logistic probe, result ~ net logit + own/enemy
exposed + queens (+ interactions with the eval), gains **0.00000** in held-out log loss (queens-on
records: -0.00001). The same terms on top of the search score gain 0.00002. So the net already
uses "this king is exposed". Its extra error there is what search resolves: tactics in
sharp positions, which no static king-shape feature encodes. This matches the earlier
results (hce_exposure terms ~0 offline, Tchaikovsky exposure -0.5 in SPRT).

**Verdict: park A and B.** The plan's own bar (the exposed bucket clearly worse *because of
the missing signal*) is not met. The leverage for exposed-king positions is search
(king_exposed_lmr, travel_check_reach, the mate-horizon work). Revisit only with evidence
that a nonlinear king-zone pattern carries information the linear probe cannot see, e.g. a
trainer-only zone-feature model that beats a same-data control on the exposed buckets
offline *and* then in SPRT.

## Trainer-only zone probe (2026-12-08)

Option A's features computed in `scripts/nnue/train.py` from the stored board features (`--zone`:
per board and view, (kind, own/enemy, offset, royal rank class) within 2 squares of each own
royal, empty in-board squares, a kingless flag; 1,876 rows, zero-initialised, so epoch 0 equals
the shipped net exactly). Evaluated with `games/humanft/zone_eval.py` (float nets vs teacher
scores, MSE x 1e4 in expected score, split by king exposure on the mandatory boards).

| Net | SPRT val games: all / none / stm exp. / opp exp. / both | Held-out human (1M-node labels) |
|---|---|---|
| shipped q_ft17 | 64.4 / 49.3 / 69.6 / 67.4 / 93.7 | 91.6 |
| net_human (control, all weights, 3 ep) | 65.9 / 50.7 / 71.0 / 68.8 / 95.4 | 87.0 |
| zone + all weights, 3 ep, zone lr x10 | 67.9 / 52.6 / 72.9 / 70.4 / 99.1 | 88.4 |
| zone + all weights, 3 ep, zone lr x1 | 66.3 / 51.1 / 71.3 / 69.1 / 96.5 | 87.5 |
| **zone rows only (rest frozen), 6 ep, p_nn14-17 + human** | **62.9 / 47.1 / 68.5 / 66.3 / 93.1** | 89.1 |

The frozen probe shows the zone features carry information the net lacks: val 0.02296 -> 0.02265
(-1.4%), held-out MSE -2.3%, plateaued after ~6 epochs. But the gain is largest where no king is
exposed (-4.5%) and smallest where both are (-0.6%): it is general king-placement knowledge, not
the exposed-king blind spot (the site exposed-king bias is near-tactical: 300k-node search
recovers it). A joint fine-tune on one batch of games does not find it. Next probe: threat
features (enemy attacks onto the own king's zone), which a zone shape cannot express.

## Threat probe (2026-12-08)

Threat features (`NNUE_THREATS=1` in `ktools nnuedata`, `--threats` in train.py, defined by
`threat_features` in `src/engine/nnue.rs`): for each own royal and each in-board square of its
king zone, which enemy piece kinds attack it, by direction (8 + the royal square itself), whether
a non-royal own piece also defends it, and the royal's rank class. NT = 648 rows, zero-initialised,
base frozen, trained on all 11M positions (t_nn14-17, which now carry .tix/.thr).

| Net | val | SPRT val games: all / none / stm / opp / both | Held-out human |
|---|---|---|---|
| shipped q_ft17 | 0.02296 | 64.4 / 49.5 / 69.5 / 67.2 / 93.6 | 91.6 |
| threats only, 6 ep | 0.02281 | 63.6 / 48.1 / 68.8 / 66.9 / 93.8 | 91.5 |
| zone only, 6 ep | 0.02265 | 63.0 / 47.5 / 68.5 / 66.2 / 92.7 | 89.1 |
| zone (from its e4) + threats, 4 more ep | 0.02264 | 64.0 / 48.5 / 69.4 / 67.2 / 93.9 | 90.1 |

Threats alone help half as much as the zone shape, again mostly where no king is exposed, and
leave the both-exposed bucket unchanged. On top of the zone features they add nothing (val level,
held-out slightly worse). **Verdict: the exposed-king error is not a missing eval input.** Neither
king-zone shape nor attack maps move the exposed buckets; the site bias is near-tactical and the
remedy is search. The zone probe's general -1.4% val gain is about one fresh-data retrain's worth,
not enough to pay for a new net format and incremental updates.
