# Opening book re-check, 2026-12-24 (Kairos 2.9.0)

Every recommended action whose own position the engine would play differently, searched at 1M nodes, the doubtful ones at 6M and the close early ones at 24M. More than half a pawn worse than the best: known, not recommended (unless the mover is still at +1.5 or better). 0.35 to 0.5 worse: a lower weight.

## No longer recommended (99)

| Line | Move | Engine prefers | Costs | Score after |
|---|---|---|---|---|
| 1.e3 1.e6 | (0T2)Nf3 | (0T2)d1f3 | 1.08 | -0.46 |
| 1.e4 1.e5 | (0T2)Nf3 | (0T2)d1f3 | 0.90 | -0.38 |
| 1.e4 1.e6 | (0T2)Nf3 | (0T2)d1f3 | 0.62 | -0.53 |
| 1.Nf3 1.Nf6 2.e3 | (0T2)c5 | (0T2)c7c6 | 0.84 | -0.58 |
| 1.e3 1.Nf6 2.Bb5 | (0T2)a5 | (0T2)c7c6 | 0.59 | +0.00 |
| 1.e3 1.Nf6 2.b4 | (0T2)c5 | (0T2)h7h5 | 0.58 | -0.60 |
| 1.e3 1.Nf6 2.Bb5 | (0T2)a5 | (0T2)c7c6 | 0.52 | +0.00 |
| 1.e3 1.Nf6 2.g4 | (0T2)g5 | (0T2)d7d5 | 0.52 | +0.08 |
| 1.e3 1.Nf6 2.b4 2.e6 | (0T3)c3 | (0T3)c1b2 | 1.86 | -1.77 |
| 1.e3 1.Nf6 2.b4 2.e6 | (0T3)Nh3 | (0T3)c1b2 | 1.43 | -1.34 |
| 1.Nf3 1.Nf6 2.e3 2.c5 | (0T3)Bd3 | (0T3)b2b4 | 0.83 | -0.25 |
| 1.Nf3 1.Nf6 2.Nd4 2.e6 | (0T3)c3 | (0T3)d4f3 | 0.64 | -1.25 |
| 1.Nf3 1.Nf6 2.e3 2.d5 | (0T3)Bd3 | (0T3)b2b4 | 0.56 | -0.64 |
| 1.Nf3 1.Nf6 2.c4 2.c5 | (0T3)b3 | (0T3)g2g3 | 0.55 | -0.25 |
| 1.Nf3 1.Nf6 2.e3 2.e6 | (0T3)b3 | (0T3)b1c3 | 0.52 | -0.35 |
| 1.Nf3 1.Nf6 2.Na3 2.d5 | (0T3)Nb5 | (0T3)c2c3 | 0.51 | -0.68 |
| 1.e3 1.Nf6 2.b4 2.e6 3.Nh3 | (0T3)Bd6 | (0T3)f6g4 | 1.66 | -0.32 |
| 1.e3 1.Nf6 2.Bb5 2.e6 3.c3 | (0T3)Nd5 | (0T3)c7c6 | 0.98 | -0.15 |
| 1.Nf3 1.Nf6 2.Nd4 2.e6 3.c3 | (0T3)c5 | (0T3)f6g4 | 0.74 | +0.39 |
| 1.Nf3 1.Nf6 2.Nd4 2.c5 3.Nf5 | (0T3)e6 | (0T3)d7d5 | 0.68 | +0.46 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 | (0T3)Qb6 | (0T3)d7d5 | 0.54 | -0.88 |
| 1.e3 1.Nf6 2.g4 2.d5 3.g5 | (0T3)Ne4 | (0T3)f6g4 | 0.54 | +0.10 |
| 1.Nf3 1.Nf6 2.e3 2.c5 3.b3 3.Nc6 4.Bb2 4.b6 | (0T5)Ng5 | (0T5)b2f6 | 1.08 | +0.94 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.dxc5 3.e6 4.Bd2 4.Bxc5 5.e3 | (0T5)Qb6 | (0T5)b8c6 | 0.79 | -0.41 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.dxc5 3.e6 4.Bd2 4.Bxc5 5.e3 5.Qb6 | (0T6)Qc1 | (0T6)b1c3 | 1.32 | -0.91 |
| 1.e4 1.Nf6 2.d4 2.e6 3.c3 3.Ng4 4.Qxg4 4.f5 5.Qh5+ 5.g6 | (0T6)Qf3 | (0T6)h5g5 | 0.79 | -2.29 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.Nc3 3.Nc6 4.d3 4.b5 5.cxb5 5.Nd4 6.e3 | (0T6)Nxb5 | (0T6)c8b7 | 1.05 | -0.61 |
| 1.Nf3 1.Nf6 2.e3 2.e6 3.c3 3.c5 4.Qb3 4.Qa5 5.Q>>xf7+~ (>L1) (1T1)Kxf7 (1T2)Nf3 | (1T2)Ke8 | (1T2)g8f6 | 2.88 | -1.21 |
| 1.e3 1.Nf6 2.b4 2.d5 3.Bb2 3.c6 4.Bxf6 4.h5 5.Bxe7+ 5.Qxe7 6.Qf3 6.f5 | (0T7)Qg3 | (0T7)b1c3 | 1.20 | -1.13 |
| 1.e3 1.Nf6 2.b4 2.d5 3.Bb2 3.c6 4.Bxf6 4.h5 5.Bxe7+ 5.Qxe7 6.Qf3 6.f5 7.Qg3 7.g5 | (0T8)Nf3 | (0T8)g3f3 | 1.14 | -1.95 |
| 1.c4 1.c5 2.Nf3 2.Nf6 3.b3 3.Ne6 4.Bb2 4.g6 5.Nc3 5.Bg7 6.Nd5 6.Nxd5 7.cxd5 7.Nd4 | (0T8)e3 | (0T8)b2d4 | 0.59 | +0.63 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 | (0T9)Nxf7 | (0T9)f4d6 | 2.84 | +0.41 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 | (0T9)Nxf7 | (0T9)f4d6 | 2.29 | +0.90 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 9.Bxd6 9.Qxd6 | (0T10)Nxf7 | (0T10)g5(0T9)g7 | 2.42 | +1.03 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 9.Bxd6 9.Qxd6 | (0T10)Nxf7 | (0T10)g5(0T9)g7 | 2.30 | +0.98 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 | (0T11)Kd1 | (0T11)b1a3 | 0.81 | -0.02 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 | (0T11)Kd1 | (0T11)g2g3 | 0.68 | +0.12 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.O-O 11.Ne4 | (0T12)Qe1 | (0T12)g5e4 | 0.57 | +0.26 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qf8 11.Ne5 11.Kd8 12.Qe2 12.g6 | (0T13)Rf1 | (0T13)e2f3 | 2.61 | +1.09 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 | (0T13)Kd2 | (0T13)b1a3 | 1.79 | -1.92 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 | (0T13)Kd2 | (0T13)b1a3 | 1.76 | -1.92 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 | (0T13)Qe5 | (0T13)g5f7 | 1.62 | -0.47 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 | (0T13)Kd2 | (0T13)b1a3 | 1.42 | -1.40 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Kd8 12.Nd2 12.Qf8 | (0T13)Ng6 | (0T13)d2c4 | 1.31 | +1.34 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Ne4 | (0T13)Kd1 | (0T13)b1d2 | 1.01 | +1.10 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Ne4 | (0T13)Kd1 | (0T13)b1d2 | 0.89 | +1.08 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Kd8 12.Nd2 12.Qf8 | (0T13)Ng6 | (0T13)d2c4 | 0.81 | +1.38 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 | (0T13)Kd2 | (0T13)b1a3 | 0.62 | -0.72 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Qd5 13.Qe2 13.g6 | (0T14)Ne4 | (0T14)f4f5 | 2.06 | +0.85 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.g4 12.e5 13.g5 13.e4 | (0T14)gxf6 | (0T14)d3d1 | 1.89 | -0.26 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.g4 12.e5 13.g5 13.e4 | (0T14)gxf6 | (0T14)d3d1 | 1.84 | -0.29 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qd7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Qd5 13.Qe2 13.g6 | (0T14)Ne4 | (0T14)f4f5 | 1.79 | +0.90 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 13.Kd2 13.Qc5 | (0T14)dxc5 | (0T14)f1(0T9)f6 | 1.57 | -1.68 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.Qc2 12.e5 13.Ng6 13.Qf7 | (0T14)Qf5 | (0T14)g6h8 | 1.15 | +0.03 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Kd8 | (0T14)dxe6 | (0T14)d2c4 | 1.10 | +0.09 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 13.Kd2 13.Qc5 | (0T14)dxc5 | (0T14)f1(0T9)f6 | 1.03 | -1.68 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Kd8 | (0T14)dxe6 | (0T14)d2c4 | 0.96 | +0.12 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Qc7 13.f5 13.Qb6 | (0T14)fxe6+ | (0T14)f1(0T9)f6 | 0.79 | -0.67 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 | (0T14)Nf3 | (0T14)g5e6 | 0.74 | +0.91 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Qb6 | (0T14)Qg1 | (0T14)f1h3 | 0.72 | +1.40 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Nxe4 12.Nxe4 12.Qf4 13.Nbd2 13.dxe4 | (0T14)Qxe4 | (0T14)d2e4 | 0.69 | +0.61 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.h6 11.Qe2 11.hxg5 12.Ne4 12.Qd7 13.Q>>xe6+~ (>L1) (1T9)Qe7 | (1T10)Qc8+ | (1T10)e6e7 | 0.70 | -1.85 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.h6 11.Qe2 11.hxg5 12.Ne4 12.Qd7 13.Q>>xe6+~ (>L1) (1T9)Qe7 | (1T10)Qc8+ | (1T10)e6e7 | 0.70 | -1.85 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Qe5 13.Nd7 14.Qe2 14.hxg5 | (0T15)fxg5 | (0T15)d4d5 | 1.16 | -3.50 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Qe5 13.Nd7 14.Qe2 14.hxg5 | (0T15)fxg5 | (0T15)e2g4 | 1.13 | -3.50 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.cxd5 | (0T15)Nge4 | (0T15)e1g1 | 0.78 | +0.07 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.cxd5 | (0T15)Nge4 | (0T15)e1g1 | 0.78 | +0.07 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.Nf6 | (0T15)e5 | (0T15)g5(0T13)g4 | 0.55 | +0.60 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.h6 11.Qe2 11.hxg5 12.Ne4 12.Qd7 13.Q>>xe6+~ (>L1) (1T9)Qe7 (1T10)Qc8+ (1T10)Qd8 | (1T11)Ne6+ | (1T11)c8d8 | 1.10 | -2.96 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.h6 11.Qe2 11.hxg5 12.Ne4 12.Qd7 13.Q>>xe6+~ (>L1) (1T9)Qe7 (1T10)Qc8+ (1T10)Qd8 | (1T11)Ne6+ | (1T11)c8d8 | 1.10 | -2.96 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 15.f5 15.Qxf5 | (0T16)Qxf5 | (0T16)e4e3 | 1.55 | -0.88 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Nxd5 15.Nc4 15.Ne3+ | (0T16)Nxe3 | (0T16)f2e3 | 1.53 | +0.63 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Nxd5 15.Nc4 15.Ne3+ | (0T16)Nxe3 | (0T16)f2e3 | 1.27 | +0.66 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.Nxf7 14.Qxf7 15.f5 15.Qxf5 | (0T16)Qxf5 | (0T16)e4e3 | 1.02 | -0.88 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.h6 14.Nxe6+ 14.fxe6 15.Qe1 15.Qd6 16.Qe2 16.g6 | (0T17)Qg4 | (0T17)b1a3 | 1.81 | +0.36 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ne4 12.Qe1 12.Nxf2+ 13.Qxf2 13.h6 14.Nxe6+ 14.fxe6 15.Qe1 15.Qd6 16.Qe2 16.g6 | (0T17)Qg4 | (0T17)b1a3 | 1.73 | +0.41 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.Qh3 14.Qf7 15.gxf6 15.Qxf6 16.f4 16.Qf5 | (0T17)Qh4 | (0T17)h3f5 | 1.60 | -1.20 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.Qh3 14.Qf7 15.gxf6 15.Qxf6 16.f4 16.Qf5 | (0T17)Qh4 | (0T17)h3f5 | 1.17 | -0.89 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.Nc5+ 16.Kc8 | (0T17)O-O-O | (0T17)c5(0T16)c7 | 0.96 | +0.33 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.Nc5+ 16.Kc8 | (0T17)O-O-O | (0T17)c5(0T16)c7 | 0.96 | +0.33 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.fxg7 15.Nd7 16.gxf8=Q+ 16.Nxf8 | (0T17)f4 | (0T17)h1g1 | 0.65 | +0.56 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Ne4 16.Na6 17.dxe6 17.O-O-O | (0T18)e7 | (0T18)f1g1 | 1.21 | -1.19 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Ne4 16.Na6 17.dxe6 17.O-O-O | (0T18)e7 | (0T18)f1g1 | 1.21 | -1.19 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qg4 14.Qxg4 14.Nxg4 15.Nc4 15.Kd7 16.dxe6+ 16.fxe6 17.Na5 17.Kc8 | (0T18)Nc4 | (0T18)e1g1 | 0.89 | -0.64 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.d5 17.c5 | (0T18)Nxc5+ | (0T18)e1c1 | 0.85 | +0.95 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qg4 14.Qxg4 14.Nxg4 15.Nc4 15.Kd7 16.dxe6+ 16.fxe6 17.Na5 17.Kc8 | (0T18)Nc4 | (0T18)e1g1 | 0.71 | -0.64 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.hxg5 16.Ne4 16.Kd7 17.dxe6+ 17.fxe6 | (0T18)hxg4 | (0T18)e4c5 | 0.68 | +1.28 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.Qh3 14.Qf7 15.gxf6 15.Qxf6 16.f4 16.Qf5 17.Qh4 17.Rf6 18.Rg1 18.Rg6 | (0T19)Rg3 | (0T19)g1g6 | 2.36 | -2.27 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.Qh3 14.Qf7 15.gxf6 15.Qxf6 16.f4 16.Qf5 17.Qh4 17.Rf6 18.Rg1 18.Rg6 | (0T19)Rg3 | (0T19)g1g6 | 2.34 | -2.24 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.fxg7 15.Nd7 16.gxf8=Q+ 16.Nxf8 17.f4 17.Qh5 18.h4 18.Ng6 | (0T19)Qe2 | (0T19)b1d2 | 1.26 | -0.18 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.Nc5+ 17.Kc8 18.O-O 18.Nd7 | (0T19)Ne4 | (0T19)a1e1 | 1.03 | -0.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.exd5 14.exd5 15.Nde4 15.dxe4 16.Nxe4 16.Kd7 17.Nc5+ 17.Kc8 18.O-O 18.Nd7 | (0T19)Ne4 | (0T19)a1e1 | 1.03 | -0.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f4 12.Nb4 13.Kd2 13.Ne4+ 14.Kc1 14.Nd3+ 15.Qxd3 15.Kg8 16.Qe2 16.Qf8 17.Qh5 17.Nxc3+ 18.Nxc3 18.Qb4 | (0T19)Qg4 | (0T19)a1b1 | 0.76 | +0.47 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.fxg7 15.Nd7 16.gxf8=Q+ 16.Nxf8 17.f4 17.Qh5 18.h4 18.Ng6 | (0T19)Qe2 | (0T19)b1d2 | 0.58 | +0.54 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.Nd2 15.Qxf6 16.f4 16.Qh4+ 17.Qf2 17.Rxf4+ 18.Qxh4 18.Rxh4 | (0T19)Nf3 | (0T19)h1g1 | 0.56 | +0.84 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.Nd3+ 17.Qxd3 17.Rf2 18.Rf1 18.Qxh2 19.Qd1 19.Qxg2 20.Nd2 20.h5 | (0T21)Rg1 | (0T21)f1f2 | 2.58 | -2.17 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Na6 12.f3 12.Nb4 13.Kd2 13.Ne4+ 14.fxe4+ 14.Kg8 15.Kc1 15.Rf8 16.Qe2 16.Nd3+ 17.Qxd3 17.Rf2 18.Rf1 18.Qxh2 19.Qd1 19.Qxg2 20.Nd2 20.h5 | (0T21)Rg1 | (0T21)f1f2 | 2.52 | -2.17 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 | (0T21)Nc4 | (0T21)e5(0T20)c5 | 2.44 | +0.77 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qxg2 14.Rf1 14.Qg4 15.Qxg4 15.Nxg4 16.Nc4 16.Kd7 17.dxe6+ 17.fxe6 18.Rg1 18.h5 19.Rxg4 19.hxg4 20.Ne5+ 20.Kd8 | (0T21)Nc4 | (0T21)e5(0T20)c5 | 2.44 | +0.77 |

## Lower weight (40)

| Line | Move | Engine prefers | Costs | Score after |
|---|---|---|---|---|
| 1.Nf3 1.Nf6 | (0T2)Na3 | (0T2)c2c4 | 0.40 | -0.24 |
| 1.Nf3 1.Nf6 2.Na3 | (0T2)e6 | (0T2)d7d5 | 0.42 | -0.19 |
| 1.Nf3 1.Nf6 2.e3 | (0T2)e6 | (0T2)c7c6 | 0.40 | -0.13 |
| 1.e3 1.Nf6 2.Bb5 | (0T2)e6 | (0T2)c7c6 | 0.40 | +0.13 |
| 1.Nf3 1.Nf6 2.e3 2.d5 | (0T3)h3 | (0T3)b2b4 | 0.44 | -0.48 |
| 1.Nf3 1.Nf6 2.c4 2.c5 | (0T3)e3 | (0T3)g2g3 | 0.42 | -0.05 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.g3 | (0T3)e6 | (0T3)g7g6 | 0.46 | -0.75 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.g3 | (0T3)b6 | (0T3)g7g6 | 0.44 | -0.73 |
| 1.Nf3 1.Nf6 2.Na3 2.d5 3.Nb5 | (0T3)c5 | (0T3)c7c6 | 0.42 | +0.21 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.e3 | (0T3)Qb6 | (0T3)g7g6 | 0.40 | -0.21 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.dxc5 | (0T3)e6 | (0T3)e7e5 | 0.38 | +0.57 |
| 1.c3 1.Nf6 2.Qa4 2.c6 3.Qc4 | (0T3)Qb6 | (0T3)d7d5 | 0.36 | +0.44 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.Nc3 3.Nc6 | (0T4)e3 | (0T4)g2g3 | 0.50 | -0.14 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.e3 3.Qb6 | (0T4)Qb3 | (0T4)d1c2 | 0.44 | -0.33 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 | (0T4)e3 | (0T4)b1a3 | 0.39 | +0.27 |
| 1.Nf3 1.Nf6 2.Nd4 2.d5 3.e3 3.c6 | (0T4)c4 | (0T4)d1f3 | 0.38 | -0.99 |
| 1.Nf3 1.Nf6 2.c4 2.c5 3.Nc3 3.Nc6 4.d3 | (0T4)b5 | (0T4)g7g6 | 0.41 | -0.54 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.Qb3 3.Qb6 4.Qxb6 4.axb6 | (0T5)d4 | (0T5)g2g3 | 0.45 | -0.61 |
| 1.Nf3 1.Nf6 2.c4 2.c6 3.Qb3 3.Qb6 4.Qxb6 4.axb6 | (0T5)Nc3 | (0T5)g2g3 | 0.45 | -0.61 |
| 1.Nf3 1.Nf6 2.Na3 2.c6 3.Nc4 3.d5 4.Nce5 4.Be6 | (0T5)e3 | (0T5)c2c3 | 0.37 | -0.38 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 4.e6 | (0T5)Nbd2 | (0T5)d4d5 | 0.36 | +0.56 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.e3 4.Nc6 5.d5 | (0T5)Nb4 | (0T5)g7g6 | 0.38 | -0.93 |
| 1.Nf3 1.Nf6 2.d4 2.c5 3.c3 3.Qb6 4.dxc5 4.Qxc5 5.Be3 5.Qb5 | (0T6)Qb3 | (0T6)e3d4 | 0.41 | +0.43 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 | (0T9)exf4 | (0T9)g5f7 | 0.43 | -0.26 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.g6 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 | (0T11)Qc2 | (0T11)d3d1 | 0.46 | +1.02 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 | (0T11)Qf1 | (0T11)b1d2 | 0.38 | -0.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Nbd7 11.Qe2 11.Ng4 | (0T12)O-O | (0T12)d2e4 | 0.44 | +0.48 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.e5 12.Qe1 12.e4 | (0T13)Nxe4 | (0T13)b1d2 | 0.47 | +2.24 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.O-O 11.Ne4 12.Qe1 12.Nxg5 | (0T13)fxg5 | (0T13)b1d2 | 0.43 | +0.21 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.g6 12.Nxg6 12.Qf7 | (0T13)Nf4 | (0T13)g6e5 | 0.42 | +1.40 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.h6 10.Nxe6+ 10.fxe6 11.Qf3 11.Bxf4 12.exf4 12.Rf7 | (0T13)Qe2 | (0T13)f3h3 | 0.37 | +0.55 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 | (0T14)Nf3 | (0T14)g5e6 | 0.42 | +0.95 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.g4 12.e5 13.g5 13.e4 14.gxf6 14.Qxf6 | (0T15)Qe2 | (0T15)d3d2 | 0.48 | -0.76 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Qe7 11.Nxh8 11.Nbd7 12.g4 12.e5 13.g5 13.e4 14.gxf6 14.Qxf6 | (0T15)Qe2 | (0T15)d3d2 | 0.38 | -0.76 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.h6 13.Nf3 13.Nd7 14.Qe2 14.Nf6 15.Ne5 15.Nd5 | (0T16)g3 | (0T16)f4f5 | 0.50 | +1.15 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Bxf4 9.exf4 9.Qe7 10.Nd2 10.Ne4 11.Ndxe4 11.dxe4 12.Qxe4 12.Nd7 13.O-O 13.h6 14.f5 14.Qxg5 15.fxe6 15.O-O-O | (0T16)exd7+ | (0T16)e4(0T14)e6 | 0.45 | +1.26 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Bxf4 10.exf4 10.Qe7 11.Kd1 11.Ng4 12.Qxg4 12.Nd7 13.Nxe6+ 13.fxe6 14.Re1 14.Nf6 15.Qh3 15.O-O-O | (0T16)Rxe6 | (0T16)b1d2 | 0.44 | -0.30 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qg4 13.Qxg4 13.Nxg4 14.h3 14.h6 15.exd5 15.hxg5 16.Ne4 16.Kd7 17.dxe6+ 17.fxe6 | (0T18)hxg4 | (0T18)e4c5 | 0.43 | +1.45 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Qe7 9.Bxd6 9.Qxd6 10.Nxf7 10.Kxf7 11.Qf1 11.Ke8 12.g4 12.Qc7 13.g5 13.Rf8 14.gxf6 14.Qf7 15.Nd2 15.Qxf6 16.f4 16.Qh4+ 17.Qf2 17.Rxf4+ 18.Qxh4 18.Rxh4 | (0T19)Nf3 | (0T19)h1g1 | 0.50 | +0.84 |
| 1.Nf3 1.Nf6 2.d4 2.d5 3.c3 3.c6 4.Bf4 4.Bf5 5.e3 5.e6 6.Bd3 6.Bxd3 7.Qxd3 7.Bd6 8.Ng5 8.Rf8 9.Qe2 9.Qe7 10.Bxd6 10.Qxd6 11.e4 11.Qf4 12.Nd2 12.Qxg5 13.exd5 13.Qh5 14.Qxh5 14.Nxh5 15.Ne4 15.Kd7 16.dxe6+ 16.fxe6 17.Nc5+ 17.Kc8 18.O-O-O 18.Nf4 19.Rhe1 19.Nd7 20.Ne4 20.Kb8 | (0T21)Nd6 | (0T21)e4c5 | 0.42 | +0.14 |
