# Opening book re-check, 2026-12-27 (Kairos 3.3.0)

Every recommended action the engine would not play itself, searched at 600k nodes, the doubtful ones at 5M. Stricter than the last check: more than 0.35 pawns worse than the best is known, not recommended (unless the mover is still at +1.5 or better); 0.15 to 0.35 worse gets a lower weight. A lower weight changes nothing where the action is the only recommended one.

## No longer recommended (95)

| Line | Move | Engine prefers | Costs | Score after |
|---|---|---|---|---|
| start | (0T1)e4 | (0T1)g1f3 | 0.71 | -0.53 |
| 1.d4 1.Nf6 | (0T2)Bf4 | (0T2)c2c3 | 0.75 | -0.61 |
| 1.e4 1.d5 | (0T2)Qh5 | (0T2)f1b5 | 0.65 | +0.33 |
| 1.d4 1.Nf6 2.Bf4 | (0T2)d5 | (0T2)c7c5 | 0.70 | -0.09 |
| 1.e3 1.Nf6 2.b4 | (0T2)a5 | (0T2)d7d5 | 0.69 | -0.53 |
| 1.Nf3 1.Nf6 2.Nd4 | (0T2)c5 | (0T2)b8c6 | 0.53 | +0.33 |
| 1.e3 1.Nf6 2.g4 | (0T2)g5 | (0T2)d7d5 | 0.41 | -0.01 |
| 1.Nf3 1.Nf6 2.e3 | (0T2)e6 | (0T2)c7c6 | 0.38 | -0.27 |
| 1.e3 1.Nf6 2.b4 2.h5 | (0T3)c3 | (0T3)g1f3 | 0.67 | -0.59 |
| 1.Nf3 1.Nf6 2.e3 2.d5 | (0T3)h3 | (0T3)c2c4 | 0.53 | -0.41 |
| 1.Nf3 1.Nf6 2.c4 2.c5 | (0T3)e3 | (0T3)g2g3 | 0.41 | -0.10 |
| 1.Nf3 1.Nf6 2.Nd4 2.c5 3.Nf5 | (0T3)g6 | (0T3)d7d5 | 0.55 | +0.78 |
| 1.c3 1.Nf6 2.Qa4 2.c6 3.Qc4 | (0T3)Qb6 | (0T3)d7d5 | 0.55 | +0.43 |
| 1.Nf3 1.Nf6 2.Na3 2.d5 3.Nb5 | (0T3)c5 | (0T3)c7c6 | 0.52 | +0.04 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.g3 | (0T3)b6 | (0T3)d7d6 | 0.50 | -0.81 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.e3 | (0T3)Qb6 | (0T3)d7d6 | 0.48 | -0.30 |
| 1.e3 1.Nf6 2.b4 2.e6 3.Bb2 | (0T3)d5 | (0T3)b8c6 | 0.38 | -0.33 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.dxc5 | (0T3)e6 | (0T3)e7e5 | 0.37 | +0.62 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 | (0T4)e3 | (0T4)d4d5 | 0.75 | +0.26 |
| 1.Nf3 1.Nf6 2.Nd4 2.d5 3.e3 3.c6 | (0T4)c4 | (0T4)d1f3 | 0.61 | -1.14 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 | (0T4)e4 | (0T4)c1f4 | 0.57 | -0.44 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.e3 3.Qb6 | (0T4)Qb3 | (0T4)d1c2 | 0.48 | -0.18 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.Nc3 3.Nc6 | (0T4)e3 | (0T4)g2g3 | 0.46 | -0.09 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.dxc5 3.Qa5+ | (0T4)Bd2 | (0T4)d1d2 | 0.46 | -0.10 |
| 1.Nf3 1.Nf6 2.e3 2.d5 3.Bd3 3.c6 | (0T4)Ng5 | (0T4)b2b3 | 0.44 | -0.68 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.e3 3.Qb6 | (0T4)Qa4 | (0T4)d1c2 | 0.38 | -0.08 |
| 1.c3 1.Nf6 2.Qa4 2.c6 3.a3 3.d5 4.Qb3 | (0T4)Qb6 | (0T4)d8d6 | 0.46 | +0.63 |
| 1.e3 1.Nf6 2.Bb5 2.c6 3.c3 3.cxb5 4.Qb3 | (0T4)Qc7 | (0T4)d8a5 | 0.37 | +1.11 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 | (0T4)Nc6 | (0T4)c5d4 | 0.36 | -0.62 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.Qb3 3.Qb6 4.Qxb6 4.axb6 | (0T5)Nc3 | (0T5)g2g3 | 0.63 | -0.89 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.Qb3 3.Qb6 4.Qxb6 4.axb6 | (0T5)d4 | (0T5)g2g3 | 0.45 | -0.71 |
| 1.Nf3 1.Nf6 2.Na3 2.c6 3.Nc4 3.d5 4.Nce5 4.Be6 | (0T5)e3 | (0T5)d2d4 | 0.40 | -0.51 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 4.Nc6 5.d5 | (0T5)Nb4 | (0T5)g7g6 | 0.43 | -1.05 |
| 1.Nf3 1.Nf6 2.e3 2.c5 3.b3 3.Nc6 4.Bb2 4.b6 5.Ng5 5.e6 | (0T6)Bxf6 | (0T6)g5f7 | 1.56 | +1.38 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 4.Nc6 5.d5 5.Nb4 6.d6 | (0T6)e6 | (0T6)b6d6 | 0.64 | -0.26 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.dxc5 4.Qxc5 5.Be3 5.Qb5 6.Qb3 6.Qxb3 7.axb3 | (0T7)Nc6 | (0T7)d7d6 | 0.40 | -0.95 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 | (0T9)exf4 | (0T9)g5f7 | 0.57 | -0.43 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 | (0T9)exf4 | (0T9)g5f7 | 0.46 | -0.40 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 | (0T10)Nd2 | (0T10)d3h3 | 0.72 | -0.16 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 | (0T10)Nd2 | (0T10)d3h3 | 0.61 | -0.16 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 | (0T11)Qf1 | (0T11)b1d2 | 0.41 | -0.28 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 | (0T11)Qc2 | (0T11)d3e2 | 0.39 | +0.65 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Nbd7 | (0T12)Qe1 | (0T12)b1d2 | 1.07 | +0.71 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Nbd7 | (0T12)Qe1 | (0T12)b1d2 | 1.03 | +0.65 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ng4 11.Qe2 11.h5 | (0T12)Nc4 | (0T12)h2h3 | 0.43 | -0.22 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.h6 10.Nxe6+ 10.fxe6 11.Qf3 11.Bxf4 12.exf4 12.Qe7 | (0T13)Qe2 | (0T13)e1g1 | 0.65 | -0.02 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 | (0T13)Nf3 | (0T13)g5f7 | 0.48 | +0.74 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 | (0T13)Nf3 | (0T13)g5f7 | 0.38 | +0.80 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Qc7 13.f5 13.Qb6 | (0T14)fxe6+ | (0T14)b1d2 | 0.67 | -0.62 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 | (0T14)Qe2 | (0T14)e1g1 | 0.46 | +0.32 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 | (0T14)Nf3 | (0T14)g5e6 | 0.38 | +0.88 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 | (0T14)Qe2 | (0T14)e1g1 | 0.37 | +0.25 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.dxe4 12.g3 12.Qd5 13.Q>>xe6+~ (>L1) (1T9)Qe7 | (1T10)Qc8+ | (1T10)e6d6 | 1.20 | -0.50 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 14.Qe2 14.O-O | (0T15)Nh4 | (0T15)e2e4 | 2.25 | +0.78 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 14.Qe2 14.O-O | (0T15)Nh4 | (0T15)e2e4 | 1.92 | +1.11 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.f3 14.Ng4 | (0T15)g3 | (0T15)h2h4 | 0.70 | +1.00 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.Nf6 | (0T15)e5 | (0T15)g5(0T13)g4 | 0.63 | +0.51 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.Nd2 13.Rf8 14.Nf3 14.Nbd7 | (0T15)Ng5 | (0T15)g4g5 | 0.46 | +0.01 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 | (0T15)f5 | (0T15)a1e1 | 0.45 | -0.19 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 | (0T15)f5 | (0T15)a1e1 | 0.42 | -0.34 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Qd5 13.O-O 13.Qxe4+ 14.Nxe4 14.O-O | (0T15)Nc5 | (0T15)f1e1 | 0.38 | +0.73 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Qd5 13.O-O 13.Qxe4+ 14.Nxe4 14.O-O | (0T15)Nc5 | (0T15)f1e1 | 0.38 | +0.73 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.e5 14.Re1 14.e4 15.Rxe4 15.dxe4 | (0T16)Qe3 | (0T16)f2e2 | 1.09 | +1.49 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 | (0T16)dxe6+ | (0T16)e4c5 | 0.57 | +0.55 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 | (0T16)dxe6+ | (0T16)e4c5 | 0.57 | +0.55 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 14.Qe2 14.Nf6 15.Ne5 15.Nd5 | (0T16)g3 | (0T16)f4f5 | 0.44 | +0.98 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 14.Qe2 14.Nf6 15.Ne5 15.Nd5 | (0T16)g3 | (0T16)f4f5 | 0.42 | +1.12 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Qf5 14.O-O-O 15.Nxe5 15.Qe7 | (0T16)Nxc6+ | (0T16)b1d2 | 0.39 | +1.42 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 13.Kd2 13.Ne4+ 14.Kc1 14.Nd3+ 15.Qxd3 15.Kg8 | (0T16)Qe2 | (0T16)d3c2 | 0.37 | -0.64 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.Rf7 | (0T17)cxb4 | (0T17)h1f1 | 1.03 | -1.71 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qg4 14.Qxg4 14.Nxg4 15.Nc4 15.Kd7 16.dxe6+ 16.fxe6 | (0T17)O-O-O | (0T17)c4e5 | 0.81 | -0.02 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.fxg7 15.Nd7 16.gxf8=Q+ 16.Nxf8 | (0T17)f4 | (0T17)b1d2 | 0.72 | +0.33 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qg4 14.Qxg4 14.Nxg4 15.Nc4 15.Kd7 16.dxe6+ 16.fxe6 | (0T17)O-O-O | (0T17)c4e5 | 0.70 | +0.09 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Nf4 16.Nd6+ 16.Ke7 | (0T17)Nxb7 | (0T17)d6e4 | 0.57 | +1.01 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nge4 16.dxe4 | (0T17)Nxe4 | (0T17)d2c4 | 0.52 | +0.86 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nf3 14.Nf6 15.Qe2 15.Nd5 16.g3 16.Qf6 | (0T17)Nh4 | (0T17)c3c4 | 0.41 | +1.23 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nge4 16.dxe4 | (0T17)Nxe4 | (0T17)d2c4 | 0.40 | +0.82 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.dxe6+ 16.fxe6 17.O-O-O 17.Nf4 | (0T18)Rhe1 | (0T18)g2g3 | 0.98 | -0.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.d5 17.c5 | (0T18)Nxc5+ | (0T18)e1c1 | 0.96 | +0.87 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.dxe6+ 16.fxe6 17.O-O-O 17.Nf4 | (0T18)Rhe1 | (0T18)g2g3 | 0.60 | -0.03 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nge4 16.dxe4 17.Nxe4 17.Kd7 | (0T18)Nc5+ | (0T18)d4d5 | 0.51 | +0.96 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Ne4 16.Na6 17.dxc6 17.bxc6 | (0T18)h3 | (0T18)f1g1 | 0.50 | +0.02 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nge4 16.dxe4 17.Nxe4 17.Kd7 | (0T18)Nc5+ | (0T18)d4d5 | 0.50 | +0.96 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Ne4 16.Na6 17.dxc6 17.bxc6 | (0T18)h3 | (0T18)f1g1 | 0.44 | +0.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Qf5 14.O-O-O 15.Nxe5 15.Qe7 16.Nxc6+ 16.bxc6 17.Qd3 17.Nb8 | (0T18)Qf5+ | (0T18)b1d2 | 0.38 | +0.95 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.c5 17.Rf1 17.cxd4 18.Rxf8+ 18.Qxf8 | (0T19)cxb4 | (0T19)g2g4 | 10.67 | -15.00 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.c5 17.Rf1 17.cxd4 18.Rxf8+ 18.Qxf8 | (0T19)cxb4 | (0T19)b2b3 | 10.49 | -15.00 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.Nc5+ 17.Kc8 18.O-O 18.Nf6 | (0T19)Rfe1 | (0T19)a1e1 | 0.39 | +1.44 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 15.f5 15.Qxf5 16.Qxf5 16.exf5 17.Rae1+ 17.Kf7 18.Re6 18.Kxe6 19.Re1+ 19.Kf7 | (0T20)Re2 | (0T20)e1e3 | 0.51 | -0.71 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 15.f5 15.Qxf5 16.Qxf5 16.exf5 17.Rae1+ 17.Kf7 18.Re6 18.Kxe6 19.Re1+ 19.Kf7 | (0T20)Re2 | (0T20)e1e3 | 0.51 | -0.71 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.dxe6+ 16.fxe6 17.Nc5+ 17.Kc8 18.O-O-O 18.Nf4 19.Rhe1 19.Nd7 20.Ne4 20.Kb8 | (0T21)Nd6 | (0T21)g2g3 | 0.57 | -0.40 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.Nd2 15.Qxf6 16.f4 16.Qh4+ 17.Qf2 17.Rxf4+ 18.Qxh4 18.Rxh4 19.Nf3 19.Re4 20.Ng5 20.Nd7 | (0T21)Nxe4 | (0T21)e1c1 | 0.45 | +0.77 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.Nd2 15.Qxf6 16.f4 16.Qh4+ 17.Qf2 17.Rxf4+ 18.Qxh4 18.Rxh4 19.Nf3 19.Re4 20.Ng5 20.Nd7 | (0T21)Nxe4 | (0T21)e1c1 | 0.40 | +0.77 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 21.Nc4 21.Kd7 | (0T22)Ne5+ | (0T22)e1c1 | 0.70 | -0.34 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 21.Nc4 21.Kd7 | (0T22)Ne5+ | (0T22)e1c1 | 0.70 | -0.34 |

## Lower weight (59)

| Line | Move | Engine prefers | Costs | Score after | Weight |
|---|---|---|---|---|---|
| start | (0T1)c4 | (0T1)d1e3 | 0.26 | -0.03 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.Nd4 | (0T2)e6 | (0T2)b8c6 | 0.35 | +0.51 | 10 -> 3 |
| 1.e4 1.Nf6 2.d4 2.Nxe4 | (0T3)Qf3 | (0T3)d1h5 | 0.78 | +2.34 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.Nd4 2.d5 | (0T3)e3 | (0T3)d4f3 | 0.35 | -0.84 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.c4 2.c6 | (0T3)e3 | (0T3)d2d4 | 0.35 | -0.18 | 5 -> 3 |
| 1.c4 1.c5 2.Nf3 2.Nf6 | (0T3)b3 | (0T3)b2b4 | 0.31 | +0.19 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.e3 2.c5 | (0T3)b3 | (0T3)b2b4 | 0.30 | +0.24 | 5 -> 4 |
| 1.c4 1.Nf6 2.Nf3 2.Ne6 | (0T3)b3 | (0T3)b2b4 | 0.18 | -0.14 | 10 -> 6 |
| 1.e3 1.Nf6 2.b4 2.e6 3.Bb2 | (0T3)Qe7 | (0T3)b8c6 | 0.34 | -0.29 | 10 -> 3 |
| 1.d4 1.Nf6 2.Bf4 2.d5 3.c3 | (0T3)c6 | (0T3)b8c6 | 0.26 | -0.27 | 10 -> 4 |
| 1.e3 1.Nf6 2.b4 2.Ng4 3.Qxg4 3.f5 | (0T4)Qxf5 | (0T4)g4h4 | 0.62 | +3.33 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.Bd2 3.c6 | (0T4)e3 | (0T4)c2c4 | 0.28 | -0.20 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.Nd4 2.e6 3.c3 3.c5 | (0T4)Qb3 | (0T4)d4f3 | 0.28 | -0.65 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.Nd4 2.d5 3.e3 3.c6 | (0T4)Bd3 | (0T4)d1f3 | 0.26 | -0.79 | 10 -> 4 |
| 1.e3 1.e6 2.Qf3 2.Qf6 3.Nc3 3.Nc6 4.Nb5 | (0T4)Qxf3 | (0T4)f8b4 | 0.32 | -0.97 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.c4 2.e6 3.Nc3 3.b6 4.d4 | (0T4)Bb4 | (0T4)c8b7 | 0.19 | -0.76 | 10 -> 6 |
| 1.c4 1.c5 2.Nf3 2.Nf6 3.b3 3.Ne6 4.Bb2 4.g6 | (0T5)Nc3 | (0T5)h2h4 | 0.31 | +0.31 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.c4 2.e6 3.Nc3 3.b6 4.d4 4.Bb4 | (0T5)Bf4 | (0T5)g2g3 | 0.28 | +0.48 | 10 -> 4 |
| 1.e3 1.Nf6 2.b4 2.e6 3.Bb2 3.h5 4.Qf3 4.Qe7 | (0T5)a3 | (0T5)g1h3 | 0.23 | +0.04 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.c4 2.e6 3.Nc3 3.b6 4.d4 4.Bb4 5.Bf4 | (0T5)Bxc3+ | (0T5)c8b7 | 0.33 | -0.81 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.dxc5 4.Qxc5 5.Be3 | (0T5)Qb5 | (0T5)c5f5 | 0.23 | -0.91 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 4.e6 5.Nbd2 5.cxd4 | (0T6)Nxd4 | (0T6)d2c4 | 0.24 | +0.59 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Nbd7 11.Qe2 11.Ng4 | (0T12)O-O | (0T12)d2c4 | 0.34 | +0.60 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 | (0T12)Qxe4 | (0T12)d3e3 | 0.21 | +0.92 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 9.Nxf7 9.Kxf7 10.Bg5 10.Ke8 11.Qc2 11.Rf8 | (0T12)Bxf6 | (0T12)b1d2 | 0.16 | +1.85 | 10 -> 6 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qf8 11.Nxh8 11.Ne4 12.Qe2 12.Qf5 | (0T13)Qf3 | (0T13)g2g4 | 1.44 | +1.83 | 2 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Na6 12.a3 12.e5 | (0T13)Ng6 | (0T13)d3f5 | 1.38 | +3.02 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.e5 12.Qe1 12.e4 | (0T13)Nxe4 | (0T13)b1d2 | 1.34 | +2.49 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.e5 12.Qe1 12.e4 | (0T13)Nxe4 | (0T13)b1d2 | 1.31 | +2.49 | 2 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Na6 12.a3 12.e5 | (0T13)Ng6 | (0T13)d3f5 | 0.82 | +3.58 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.e5 | (0T14)Qe1 | (0T14)f2e2 | 1.59 | +1.53 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Qb6 | (0T14)Qg1 | (0T14)f1h3 | 1.08 | +1.52 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.h6 11.Nxf7 11.Qxf7 12.Qe2 12.Qd7 13.Nf3 13.Qd6 | (0T14)Ne5 | (0T14)e2d3 | 0.25 | +2.34 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Qd5 13.Qe2 13.h5 | (0T14)Rf1 | (0T14)f2f3 | 0.20 | +1.18 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.Nd2 13.Rf8 14.Nf3 14.Nbd7 | (0T15)Ng5 | (0T15)g4g5 | 0.35 | +0.12 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 | (0T15)Nd2 | (0T15)f1h3 | 0.18 | +0.27 | 10 -> 6 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 | (0T15)Nd2 | (0T15)f1h3 | 0.17 | +0.26 | 10 -> 6 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Ne7+ 14.Kxe7 15.dxe5 15.Qg6 | (0T16)Qxg6 | (0T16)e5f6 | 0.87 | +2.12 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Ne7+ 14.Kxe7 15.dxe5 15.Qg6 | (0T16)Qxg6 | (0T16)e5f6 | 0.50 | +2.09 | 10 -> 2 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.O-O-O 14.Qg6 15.dxe6 15.Ne4 16.exf7+ | (0T16)Kd7 | (0T16)e8d8 | 0.21 | -0.56 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Nxd5 14.Ne4 14.Ne3+ 15.Qxe3 15.Qh5 16.Nd6+ 16.Ke7 | (0T17)Nxb7 | (0T17)e3f4 | 1.78 | +2.63 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Nxd5 14.Ne4 14.Ne3+ 15.Qxe3 15.Qh5 16.Nd6+ 16.Ke7 | (0T17)Nxb7 | (0T17)e3f4 | 1.61 | +2.80 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Ke7 | (0T17)Nc5 | (0T17)e1g1 | 0.66 | +1.84 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Qf5 14.O-O-O 15.Nxe5 15.Qe7 16.Nd2 16.Ne4 | (0T17)Nxd7 | (0T17)d2e4 | 0.65 | +2.13 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Qf5 14.O-O-O 15.Nxe5 15.Qe7 16.Nd2 16.Ne4 | (0T17)Nxd7 | (0T17)d2e4 | 0.60 | +2.24 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Nf4 16.Nd6+ 16.Ke7 | (0T17)Nxb7 | (0T17)d6e4 | 0.32 | +1.26 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.Nd2 15.Qxf6 16.f4 16.Nd7 | (0T17)Nf3 | (0T17)f1h3 | 0.30 | +0.19 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Ke7 | (0T17)Nc5 | (0T17)e1g1 | 0.29 | +1.86 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nh7 16.Nf6 | (0T17)Nxf8+ | (0T17)e1g1 | 0.25 | +0.97 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.exd5 16.Nh7 16.Nf6 | (0T17)Nxf8+ | (0T17)e1g1 | 0.18 | +1.01 | 10 -> 6 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 14.Qf5 14.O-O-O 15.Nxe5 15.Qe7 16.Nxc6+ 16.bxc6 17.Qd3 17.Nb8 | (0T18)Qf5+ | (0T18)b1d2 | 0.34 | +0.84 | 10 -> 3 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.Rf7 17.cxb4 17.Qf8 | (0T18)Nd2 | (0T18)b1c3 | 0.20 | -1.95 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.e5 14.Re1 14.e4 15.Rxe4 15.dxe4 16.Qe3 16.f5 17.Qh3 17.g6 18.Qxh7 18.Qf6 | (0T19)Qxb7 | (0T19)h7c7 | 0.77 | +2.15 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.e5 14.Re1 14.e4 15.Rxe4 15.dxe4 16.Qe3 16.f5 17.Qh3 17.g6 18.Qxh7 18.Qf6 | (0T19)Qxb7 | (0T19)h7c7 | 0.56 | +2.15 | 10 -> 1 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.Nc5+ 17.Kc8 18.O-O 18.Nf6 | (0T19)Rfe1 | (0T19)a1e1 | 0.26 | +1.47 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.d5 17.Re8 18.dxc6+ 18.Kc7 19.O-O-O 19.Rxe4 | (0T20)cxb7 | (0T20)d1d8 | 0.25 | +1.08 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.dxe6+ 16.fxe6 17.Nc5+ 17.Kc8 18.O-O-O 18.Nf4 19.Rhe1 19.Nd7 20.Ne4 20.Kb8 | (0T21)Nd6 | (0T21)g2g3 | 0.30 | -0.13 | 10 -> 4 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 21.Nc4 21.Kd7 22.Ne5+ 22.Ke8 | (0T23)f4 | (0T23)e1c1 | 0.20 | +0.38 | 10 -> 5 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 21.Nc4 21.Kd7 22.Ne5+ 22.Ke8 | (0T23)f4 | (0T23)e1c1 | 0.20 | +0.38 | 10 -> 5 |

## No longer recommended because of match results (13)

Score of the side playing the move in our own matches at 10+0.1. Two kinds of games count: match games that start right after the move (exact), and games that went through it with the book on. A score of 43% or less is known, not recommended.

| Line | Move | Score | Games |
|---|---|---|---|
| 1.e2e4 1.g8f6 | 2.d2d4 | 38% | 525 |
| 1.g1f3 1.g8f6 2.b1a3 | 2.e7e6 | 43% | 1898 |
| 1.g1f3 1.g8f6 2.c2c4 | 2.c7c5 | 42% | 840 |
| 1.g1f3 1.g8f6 2.c2c4 | 2.e7e6 | 37% | 2130 |
| 1.e2e3 1.g8f6 2.b2b4 2.d7d5 | 3.c1b2 | 35% | 100 |
| 1.g1f3 1.g8f6 2.c2c4 2.c7c6 | 3.d1b3 | 31% | 183 |
| 1.g1f3 1.g8f6 2.c2c4 2.c7c5 3.g2g3 | 3.b8c6 | 38% | 1090 |
| 1.g1f3 1.g8f6 2.c2c4 2.e7e6 3.b1c3 | 3.b7b6 | 31% | 946 |
| 1.g1f3 1.g8f6 2.e2e3 2.e7e6 3.c2c3 | 3.c7c6 | 39% | 1580 |
| 1.e2e4 1.g8f6 2.d2d4 2.e7e6 3.c1g5 3.h7h6 | 4.g5h4 | 28% | 146 |
| 1.g1f3 1.g8f6 2.c2c4 2.c7c5 3.b1c3 3.b8c6 4.g2g3 | 4.g7g6 | 38% | 1188 |
| 1.g1f3 1.g8f6 2.d2d4 2.d7d5 3.c2c3 3.c7c6 4.c1f4 | 4.c8f5 | 38% | 676 |
| 1.g1f3 1.g8f6 2.c2c4 2.c7c6 3.d1b3 3.d8b6 4.b3b6 4.a7b6 | 5.d2d3 | 32% | 118 |
