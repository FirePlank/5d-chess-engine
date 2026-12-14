//! Hand-made positions: the search finds the variants' wins and avoids their blunders.

use super::pos::*;
use super::search::{Limits, Search, MATE};
use super::{parse_board, play::hex_start};
use std::sync::Arc;
use std::time::Duration;

/// An 8x8 board from ranks 8 to 1 (`/`-separated, digits for empty squares, `@` the duck).
fn board8(fen: &str) -> Board {
    let mut rows: Vec<String> = Vec::new();
    for r in fen.split('/') {
        let mut row = String::new();
        for c in r.chars() {
            if let Some(d) = c.to_digit(10) {
                row.push_str(&".".repeat(d as usize));
            } else {
                row.push(c);
            }
        }
        rows.push(row);
    }
    rows.reverse(); // rank 1 first: square y * 8 + x
    parse_board(&rows.concat(), 64).unwrap()
}

/// A one-board 8x8 position with `fen` as White's board (White to move).
fn pos8(fen: &str) -> Pos {
    let mut promo = [[false; MAXSQ]; 2];
    for x in 0..8 {
        promo[0][56 + x] = true;
        promo[1][x] = true;
    }
    let mut on = [false; MAXSQ];
    on[..64].iter_mut().for_each(|o| *o = true);
    let geo = Arc::new(Geo::new(8, 8, on, promo, [[false; MAXSQ]; 2], false));
    Pos::new(geo, false, vec![(0, 0, -1, vec![board8(fen)])])
}

fn think<RU: Rules>(p: &Pos, nodes: u64) -> super::search::Thought {
    let mut s = Search::<RU>::new(p.clone(), 4);
    s.think(&Limits { depth: 64, nodes, movetime: Some(Duration::from_secs(20)), level: 8, multipv: 1 }, &mut |_| {})
}

fn sq(name: &str) -> u8 {
    let b = name.as_bytes();
    ((b[1] - b'1') * 8 + (b[0] - b'a')) as u8
}

fn first_move(t: &super::search::Thought) -> Move {
    match t.turn.first() {
        Some(Step::Move(m)) => *m,
        other => panic!("no move: {other:?}"),
    }
}

#[test]
fn atomic_explodes_the_king() {
    // Qxd7 blows up the black king on e8.
    let p = pos8("4k3/3n4/8/8/8/8/8/3QK3");
    let t = think::<Atomic>(&p, 20000);
    let m = first_move(&t);
    assert_eq!((m.fs, m.ts), (sq("d1"), sq("d7")), "{t:?}");
    assert!(t.score > MATE - 100, "{t:?}");
}

#[test]
fn atomic_refuses_a_losing_explosion() {
    // Qxd7 would take a pawn and a rook but lose the queen in its own blast.
    let p = pos8("2r4k/3p4/8/8/8/8/P7/3QK3");
    let t = think::<Atomic>(&p, 30000);
    let m = first_move(&t);
    assert!(!(m.fs == sq("d1") && m.ts == sq("d7")), "{t:?}");
}

#[test]
fn atomic_kings_side_by_side_are_safe() {
    // The white king touches the black one: a capture next to both is illegal, so the black
    // knight next to them cannot be taken by the queen (it would blow up White's own king).
    let p = pos8("8/8/8/3kn3/3K4/8/8/4Q3");
    let mut ms = Vec::new();
    p.seat_moves::<Atomic>(0, &mut ms, |_, _| true);
    assert!(!ms.iter().any(|m| m.ts == sq("e5")), "queen may not take next to her own king");
}

#[test]
fn duck_takes_the_king() {
    // No check in duck chess: Rxe8 captures the king and wins.
    let p = pos8("4k3/8/8/7@/8/8/4R3/4K3");
    let t = think::<Duck>(&p, 20000);
    let m = first_move(&t);
    assert_eq!((m.fs, m.ts), (sq("e2"), sq("e8")), "{t:?}");
    assert!(t.score > MATE - 100, "{t:?}");
}

#[test]
fn duck_blocks_the_open_king() {
    // White's king on e1 is open to the black rook on e8: after any move, the duck must stand
    // between them on the board just made (or Black takes the king).
    let p = pos8("k3r3/8/8/8/8/8/P7/4K3");
    let t = think::<Duck>(&p, 30000);
    let mut q = p.clone();
    for st in &t.turn {
        match *st {
            Step::Move(m) => std::mem::forget(q.apply::<Duck>(&m)),
            Step::Place(l, v, i) => std::mem::forget(q.place(l, v, i)),
            Step::Submit => {}
        }
    }
    // Black must not be able to take the white king now.
    let mut ms = Vec::new();
    q.seat_moves::<Duck>(1, &mut ms, |_, m| m.cap != 0 && kind(m.cap) == K);
    assert!(ms.is_empty(), "king left open: {t:?}");
    assert!(t.score > -MATE + 100, "{t:?}");
}

#[test]
fn hex_takes_a_hanging_queen() {
    // From Gliński's start, put a black queen where the white knight on d1 takes it.
    let mut p = hex_start();
    let g = p.geo.clone();
    let mut boards = vec![p.board_at(0, 0).unwrap().clone()];
    // The knight on d1 (x 3, y 1) jumps two up and one up-right: (3 + 1, 1 + 2 + 1) = e4? Find a
    // knight target that is empty and drop the queen there.
    let n_sq = g.idx(3, 1);
    let mut ms = Vec::new();
    p.piece_moves::<Hex>(0, 0, n_sq, &mut ms);
    let target = ms.iter().find(|m| m.cap == 0 && m.same_board()).map(|m| m.ts).expect("a knight move");
    boards[0].set(target as usize, piece(Q, 1));
    p = Pos::new(g, false, vec![(0, 0, -1, boards)]);
    let t = think::<Hex>(&p, 30000);
    let m = first_move(&t);
    assert_eq!(m.ts, target, "{t:?}");
    assert!(m.cap != 0);
}

#[test]
fn hex_start_has_51_moves() {
    let p = hex_start();
    let mut ms = Vec::new();
    p.seat_moves::<Hex>(0, &mut ms, |_, _| true);
    assert_eq!(ms.len(), 51);
}

/// A hex cell by name (hex/ruleset.js `at`).
fn hsq(g: &Geo, name: &str) -> usize {
    let x = b"abcdefghikl".iter().position(|&c| c == name.as_bytes()[0]).unwrap() as i32;
    let r: i32 = name[1..].parse().unwrap();
    g.idx(x, r - 1 + (x - 5).max(0) + 1)
}

#[test]
fn hex_finds_the_mate() {
    // White: Ki3, Qb1; Black: Kl1 (variants-hex.mjs). Qa1 mates, and a stalemate wins too.
    let g = hex_start().geo.clone();
    let mut b = Board::empty();
    b.sq[hsq(&g, "i3")] = piece(K, 0) | MOVED;
    b.sq[hsq(&g, "b1")] = piece(Q, 0) | MOVED;
    b.sq[hsq(&g, "l1")] = piece(K, 1) | MOVED;
    let p = Pos::new(g, false, vec![(0, 0, -1, vec![b])]);
    let t = think::<Hex>(&p, 50000);
    assert!(t.score > MATE - 100, "{t:?}");
    // Played by the rules: Black then has no legal turn and loses.
    let mut q = p.clone();
    for st in &t.turn {
        if let Step::Move(m) = st {
            std::mem::forget(q.apply::<Hex>(m));
        }
    }
    std::mem::forget(q.begin_turn::<Hex>());
    assert_eq!(q.over, Some(Some(0)), "{t:?}");
}
