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
| XfEGIW | 2026-10-25 | B | Anonymous 300+0 | reviewed 10-26 | action cap hid the refutation -> lmp_uncap5 (5ab2bd7) |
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
| 0D3RaE | 2026-12-08 | B | nikita 480+3 | not reviewed | `games/site_nikita/`; 4...g6 5.e4 Bg7 6.e5 Bg4 7.Be2 Ne4 8.h3 Nxf2 ... 11.B>>xf7+ travel sac, mated at ply 33 |
| vb6Snk | 2026-12-17 | B | nikita 120+10 | reviewed 12-18 | `games/site_human_1218/` (played by Kairos 2.0.0 desktop); 17...Ne2+ 18.Qxe2 Rxe2 wins the queen, 19.Bh1>>x(0T13)h7+ travel sac. Kairos rates Black +2.9 at d12 (8M nodes, 4 thr) through 22...cxd4, until White's quiet 23.(1T17)h4! (found by White only at d11, ~4M nodes) -> ~0. Static eval then stays Black +2.5..+3.8 (queen up, L1 king exposed) where a 4M-node search says 0 to -2.2 (horizon + exposed-king bias). 24...(1T18)Qb3? loses (90 s/4 thr: Nh5 -0.1); mate by N>>x(-1T17)g7 travel and b4xa5# |
| YcZ734 | 2026-12-19 | B | nikita | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; 9.Nxd5 line, 14...Be6? (-1.0: 15.Bh1 h3, then 16.Bh1>>x(0T10)h7+). Main plays 14...g5 |
| DWsGVQ | 2026-12-19 | B | nikita | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; same game to 14...Be6? (-2.2). Main plays 14...Bd7 |
| 52QkD2 | 2026-12-20 | B | nikita 120+4 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.2.5; 1.Nf3 Nf6 2.c4 c5 3.g3 g6 ... 8.Bg5 Nxd4 9.Qc1 Qd6? 10.Bh6 Bxh6 11.Qxh6 Nf5 12.Nxd5 Nxh6 13.N>>xf5 (king_pressure_holes, 6967409); main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| 2RNtIv | 2026-12-20 | B | nikita 120+4 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.3.0; the same line to move 13; main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| HmSM1w | 2026-12-20 | B | nikita 120+4 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.3.0; 1.c3, level at three timelines (+0.2 to -0.4) until a sudden mate after (1T23)c6a5 (0T23)a4b5. Main sees the mate and plays (1T23)c6e7 (0T23)a4a3 |
| jQeWSq | 2026-12-21 | W | nikita 180+2 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.4.0; better for 25 moves, let it slip to level, then (-1T36)d2c2 (0T36)c1a1? into mate. Main sees it and plays (-1T36)g1h2 (0T36)f1g1 |
| z4MaJy | 2026-12-22 | B | nikita 180+2 | reviewed 12-27 | `games/site_losses5/`; Kairos 2.4.0; the 52QkD2 line again, 14...Q>>xg3? into mate; main plays 9...Bg4, and 12...Qxd5 instead of 12...Nxh6 |
| 4bqJi4 | 2026-12-23 | B | nikita 300+3 | skipped 12-27 | starts from a custom position at turn 17; Kairos 2.7.0 |

Last checked against the database: 2026-12-27 (30 losses; 352 wins and 1 draw in 392 full-strength games). No standard loss by 2.7.0
or later. `games/site_losses5/fetch.mjs` lists losses that are not in this file.
