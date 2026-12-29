# Level-8 Kairos losses on 5D Chess Lab: ledger

Every full-strength (strength_level 8) game Kairos lost on the site, and whether it has been
reviewed. **Check this file first** when asked to look at new losses; add every new loss here
with its status, and link the data folder and findings.

How to list them: Supabase REST (URL and publishable key in the site's `static/js/net.js`),
`engine_games?strength_level=eq.8&score=eq.0`, then `games?id=in.(...)`. Review with
`node scripts/loss_review.mjs <games.json> <engine.json> <ms> <threads> <ids...>` and
`games/site_losses3/probe.mjs` (one position, every depth).

| Game | Date | Kairos | Opponent | Status | Data / finding |
|---|---|---|---|---|---|
| HHCErs | 2026-10-23 | B | Anonymous 300+0 | reviewed 10-26 | `.claude/worktrees/focused-austin-c300ad/games/site_losses/` |
| UCnmQC | 2026-10-23 | B | Anonymous 300+0 | reviewed 10-26 | same |
| MGNPYr | 2026-10-24 | B | Anonymous 300+0 | reviewed 10-26 | same; Ng5 / queen-travel horizon |
| v4jkO2 | 2026-10-25 | B | Andrey | reviewed 10-26 | same; ...e6e5 horizon (depth 12) |
| nyfjJI | 2026-10-25 | B | Andrey | reviewed 10-26 | same line as v4jkO2 |
| Ps578j | 2026-10-25 | W | Andrey | reviewed 10-26 | same; in `scripts/loss_suite.mjs` |
| zVqatR | 2026-10-25 | W | Andrey | skipped | resignation after 2 moves |
| XfEGIW | 2026-10-25 | B | Anonymous 300+0 | reviewed 10-26 | action cap hid the refutation -> lmp_uncap5 (5ab2bd7). Replayed 12-28: 12...Nxe4 (ply 23) is still played up to about 600,000 nodes (+2), another move at 4 million; after it the loss is forced |
| br1YVN | 2026-10-26 | B | Anonymous 300+0 | reviewed 12-07 | `games/site_losses4/`; London 5...e6 6.Bd3 Bxd3 7.Qxd3 Bd6 8.Ng5: worst 15...Ng6? (-280, main plays Qb6 at 10 s/14 thr), then Nxe6+ / Qg6+ travel attack. Book now plays 5...Nbd7 (2db8c3e) |
| D5RFCZ | 2026-10-26 | W | Anonymous 300+0 | reviewed 12-07 | `games/site_losses4/`; old engine (5ab2bd7) played 3.Bb5? a6 4.d4 axb5 (main: 3.Nc3), later 22.Qc4 (-126) into travel mates. Current engine avoids |
| Cj23UY | 2026-11-04 | W | Andrey | skipped 12-07 | custom start position (variant "Custom"), 0+0 vs Andrey; not a standard-game loss |
| JGB7ss | 2026-11-09 | B | Anonymous 300+0 | reviewed 12-07 | `games/site_losses4/`; London 3.Nc3 Bf5 (out of book): 7...Bh6? (-139, main: Nc6) and 17...Bg5?? into Qxh7+ Kxh7 Nh5+ gxh5 B>>xh6 mate (main: Bg7, +39 at d14). Current engine avoids both at 10 s/14 thr |
| 1uX50a | 2026-11-21 | W | 李胜 | reviewed 11-28 | `games/site_losses2/`; out of book by move 4-6 |
| fihgRN | 2026-11-27 | B | mauer01 | reviewed 11-28 | `games/site_losses2/`; 3...Ng4? 4. Qb3 -> Tones Defense booked (5081bb2) |
| a52SQP | 2026-11-27 | B | mauer01 | reviewed 11-28 | same |
| rR8pgP | 2026-11-27 | B | mauer01 | reviewed 11-28 | same |
| 37FjbY | 2026-11-30 | B | mauer01 | reviewed 12-07 | `games/site_losses4/`; the 3...Ng4? 4.Qb3 Q>>xf7 line again, played by 194e426, which predates the Tones Defense book (5081bb2): covered |
| qayxss | 2026-12-06 | B | Anonymous 300+5 | reviewed 12-06 | `games/site_losses3/`; London 6...g6 -> book 6...Bxd3 (2db8c3e); Bb8 depth 12-13 |
| op7pTy | 2026-12-06 | B | Anonymous 300+5 | reviewed 12-06 | same |
| QRtbMc | 2026-12-08 | B | nikita 480+3 | reviewed 12-08 | `games/site_nikita/`; 3.Nc3 Nc6 4.Bf4 g6 5.e4 dxe4 6.Ne5 Bg7 7.Nxf7 Kxf7 8.Bc4+ e6 (nikita played it 4 times; 2 others won on time). Kairos rates it level (d16 at 6...Bg7: -2), deeper search drifts to White (-7 at d12 -> -47 at d15 after Nxf7). Lost later to 14.Q>>xh7+ travel attack at 3 timelines: +120 at ply 27, -258 by ply 33 |
| 0D3RaE | 2026-12-08 | B | nikita 480+3 | reviewed 12-28 | `games/site_nikita/`; 4...g6 5.e4 Bg7 6.e5 Bg4 7.Be2 Ne4 8.h3 Nxf2 ... 11.B>>xf7+ travel sac, mated at ply 33. Worst move 17.Nxd1+ (+1.0 -> -0.9); today's engine plays another move there |
| vb6Snk | 2026-12-17 | B | nikita 120+10 | reviewed 12-18 | `games/site_human_1218/` (played by Kairos 2.0.0 desktop); 17...Ne2+ 18.Qxe2 Rxe2 wins the queen, 19.Bh1>>x(0T13)h7+ travel sac. Kairos rates Black +2.9 at d12 (8M nodes, 4 thr) through 22...cxd4, until White's quiet 23.(1T17)h4! (found by White only at d11, ~4M nodes) -> ~0. Static eval then stays Black +2.5..+3.8 (queen up, L1 king exposed) where a 4M-node search says 0 to -2.2 (horizon + exposed-king bias). 24...(1T18)Qb3? loses (90 s/4 thr: Nh5 -0.1); mate by N>>x(-1T17)g7 travel and b4xa5# |
| YcZ734 | 2026-12-19 | B | nikita | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; 9.Nxd5 line, 14...Be6? (-1.0: 15.Bh1 h3, then 16.Bh1>>x(0T10)h7+). Main plays 14...g5 |
| DWsGVQ | 2026-12-19 | B | nikita | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; same game to 14...Be6? (-2.2). Main plays 14...Bd7 |
| 52QkD2 | 2026-12-20 | B | nikita 120+4 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; 1.Nf3 Nf6 2.c4 c5 3.g3 g6 ... 8.Bg5 Nxd4 9.Qc1 Qd6? 10.Bh6 Bxh6 11.Qxh6 Nf5 12.Nxd5 Nxh6 13.N>>xf5 (king_pressure_holes, 6967409); main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| 2RNtIv | 2026-12-20 | B | nikita 120+4 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.3.0; the same line to move 13; main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| HmSM1w | 2026-12-20 | B | nikita 120+4 | reviewed 12-28 | `games/site_losses_1228/`; Kairos 2.3.0; 1.c3 Nf6 2.Qa4 Nc6 3.Nf3 d5 4.Qb3 Qd6 5.Q>>x(0T1)f7+, then both white kings travel to inactive timelines: exiled kings, see below. The score slid from +1.4 to -0.7 over 45 moves, then mate. Today's engine still plays 3...d5 and 4...Qd6 and scores the position after the sacrifice +0.5 to +1.2 |
| jQeWSq | 2026-12-21 | W | nikita 180+2 | reviewed 12-28 | `games/site_losses_1228/`; Kairos 2.4.0; 1.Nf3 Nf6 2.Nc3 c6 3.d4 Qb6 4.Qd3 Q>>x(0T0)f2+, then exiled kings: the same plan as HmSM1w. +1.4 slid to -1.0 over 60 moves, then mate. The book no longer plays 2.Nc3; from there today's engine still plays 3.d4 and 4.Qd3 |
| z4MaJy | 2026-12-22 | B | nikita 180+2 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.4.0; the 52QkD2 line again, 14...Q>>xg3? into mate; main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| 4bqJi4 | 2026-12-23 | B | nikita 300+3 | skipped 12-27 | starts from a custom position at turn 17; Kairos 2.7.0 |

Last checked against the database: 2026-12-28 (30 losses; 353 wins and 1 draw in 393 full-strength games, 9 aborted). No standard
loss by 2.7.0 or later. `games/site_losses_1228/fetch.mjs` lists losses that are not in this file.

## Replay of all losses, 2026-12-28

27 standard losses, every position searched by 980b3074 with 300,000 nodes on one thread and no book (about 3 seconds);
seven of the repeated or close decisions again by 163b1d38 with 4 million. Skipped: zVqatR (resigned after 2 moves), Cj23UY and
4bqJi4 (custom positions). Scores as displayed (1.00 = 75% of the points).

- With the book on, no loss is repeated move for move: the book leaves the lost line first, or the engine does.
- Of 55 Kairos moves that cost 12% or more of the winning chances, today's engine still plays 6. Repeated with
  4 million nodes too: qayxss ply 17 (-0.3), vb6Snk ply 37 (+2.6, seen as +0.6 from 500,000 nodes on), XfEGIW ply 27
  (already lost). DWsGVQ and YcZ734 14...Be6 is avoided from about 270,000 nodes on.
- The largest cause that is left: **a queen travels back and takes f7 or f2 with check on turns 4 to 6**. People did it
  in 15 level-8 games and won 6 of them, 22% of all standard losses; the other games are lost 6% of the time. Four are
  the Tones line after 3...Ng4 (37FjbY, a52SQP, fihgRN, rR8pgP; in the book since 5081bb2), two are HmSM1w and jQeWSq.
- In those two the side that gave the queen then moved both kings to inactive timelines (**exiled kings**): it can't be
  mated on the boards in play, while its other pieces go on attacking. The same plan was played in 6ltyKw and eQ3DRW,
  which Kairos won. Today's engine against itself (20,000 nodes a move) from the positions of these two
  games after move 10 lost 121 of 125 games with Kairos's side, from scores of +1.4 to 0.
- Self-play from opening-book lines that contain the sacrifice (so nobody chose it) shows the same: in three lines the
  engine gave the side without the queen 13 to 17%, and it won 49 to 59%. Within one line it won 42 to 68% when it
  exiled its kings and 4 to 25% when it did not.

Fix tried: a term for exiled kings in the evaluation (`games/sprt/patches/hl_exile.patch`). From positions 8 to 16 actions before
an exile it gained +17.9 +- 12.2 (700 games), in normal games it measured -3.8 +- 6.0, at half size -1.2 +- 6.2 (6,300 games
each), so it is not in. Left to try: training on such games. The engine still allows the queen sacrifice.
