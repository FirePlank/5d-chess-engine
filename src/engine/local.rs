//! Single-board tactics: pending captures at a quiescent leaf, resolved board by board.
//! Each board gets its own capture search and stand-pat, and the gains are summed, which is
//! far cheaper than enumerating multi-board turns.

use crate::core::bitboard::*;
use crate::core::board::Board;
use crate::core::hypercuboid::has_physical_check;
use crate::core::multiverse::MoveList;
use crate::core::piece::*;
use crate::core::state::State;
use crate::core::vec4::Vec4;

/// Capture plies searched per board.
const LOCAL_DEPTH: i32 = 6;
const ROYAL_VALUE: i32 = 20_000;

/// Piece values (eval units), indexed by white-normalized piece code.
pub type Values = [i32; 128];

/// Best material gain `c` can force on `b` (c to move) with captures and promotions only,
/// both sides free to stop at any point; never negative.
pub fn capture_gain(b: &Board, c: bool, height: i32, vals: &Values) -> i32 {
    search(b, c, 0, i32::MAX / 2, LOCAL_DEPTH, height, vals)
}

fn search(b: &Board, c: bool, alpha: i32, beta: i32, depth: i32, height: i32, vals: &Values) -> i32 {
    if depth == 0 || beta <= 0 {
        return 0;
    }
    let mut alpha = alpha.max(0);
    let mine = b.hostile(!c);
    let theirs = b.hostile(c);
    let occ = b.occupied();
    let last_rank = if c { 0 } else { height - 1 };
    // (ordering key, from, to, gain, promotes)
    let mut moves: [(i32, i32, i32, i32, bool); 64] = [(0, 0, 0, 0, false); 64];
    let mut n = 0;
    for from in marked_pos(mine) {
        let z = pmask(from);
        let mover = b.kind(from);
        let pawn = b.lpawn() & z != 0;
        let mut att = 0;
        if pawn {
            att |= if c { black_pawn_attack(from) } else { white_pawn_attack(from) };
        }
        if b.lknight() & z != 0 {
            att |= knight_attack(from);
        }
        if b.lking() & z != 0 {
            att |= king_attack(from);
        }
        if b.lrook() & z != 0 {
            att |= rook_attack(from, occ);
        }
        if b.lbishop() & z != 0 {
            att |= bishop_attack(from, occ);
        }
        let mut targets = att & theirs;
        if pawn {
            // Quiet promotions.
            let push = if c { shift_south(z) } else { shift_north(z) } & !occ;
            if push != 0 && (bb_get_pos(push) >> 3) == last_rank {
                targets |= push;
            }
        }
        for to in marked_pos(targets) {
            if n == moves.len() {
                break;
            }
            let victim = if b.royal() & pmask(to) != 0 { ROYAL_VALUE } else { vals[b.kind(to) as usize] };
            if victim == ROYAL_VALUE {
                // The opponent left a royal en prise on this board.
                return ROYAL_VALUE;
            }
            let promotes = pawn && (to >> 3) == last_rank;
            let gain = victim + if promotes { vals[QUEEN_W as usize] - vals[mover as usize] } else { 0 };
            moves[n] = (gain * 16 - vals[mover as usize] / 16, from, to, gain, promotes);
            n += 1;
        }
    }
    let moves = &mut moves[..n];
    moves.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut best = 0;
    for &(_, from, to, gain, promotes) in moves.iter() {
        let mut nb = *b;
        if promotes {
            nb.clear_square(from);
            nb.set_piece(to, if c { to_black(QUEEN_W) } else { QUEEN_W });
        } else {
            nb.transfer(from, to);
        }
        if has_physical_check(&nb, c) {
            continue;
        }
        let v = gain - search(&nb, !c, gain - beta, gain - alpha, depth - 1, height, vals);
        if v > best {
            best = v;
            if v > alpha {
                alpha = v;
                if v >= beta {
                    break;
                }
            }
        }
    }
    best
}

/// Captures still pending at a quiescent leaf for the side to move: every board it must play
/// resolves its own captures (`capture_gain`), or one piece jumps to another timeline's latest
/// board and captures there, which uses up the moves on both boards.
pub fn leaf_gain(s: &State, vals: &Values) -> i32 {
    let present = s.get_present();
    let height = s.get_board_size().1;
    let (amin, amax) = s.get_active_range();
    let board_gain = |l: i32| {
        let (t, c) = s.get_timeline_end(l);
        if l >= amin && l <= amax && (t, c) == present { capture_gain(s.board(l, t, c), c, height, vals) } else { 0 }
    };
    let mut gain = 0;
    for l in amin..=amax {
        gain += board_gain(l);
    }
    if let Some((from, to, v)) = best_jump_capture(s, vals) {
        gain = gain.max(gain - board_gain(from) - board_gain(to) + v);
    }
    gain
}

/// The side to move's best capture by a piece jumping between two timelines' latest boards it
/// plays (no new timeline): (from line, to line, gain), the gain being the victim's value less
/// the mover's when the arrival square is attacked on the target board.
pub fn best_jump_capture(s: &State, vals: &Values) -> Option<(i32, i32, i32)> {
    let c = s.get_present().1;
    let (lo, hi) = s.get_lines_range();
    if (lo..=hi).filter(|&l| s.get_timeline_end(l).1 == c).count() < 2 {
        return None;
    }
    let mut ml = MoveList::new();
    let mut best: Option<(i32, i32, i32)> = None;
    for l in lo..=hi {
        let (t, col) = s.get_timeline_end(l);
        if col != c {
            continue;
        }
        let b = s.board(l, t, c);
        for sq in marked_pos(b.hostile(!c) & !b.wall()) {
            ml.clear();
            s.multiverse().gen_superphysical_moves(Vec4::from_xy(sq, Vec4::new(0, 0, t, l)), c, &mut ml);
            for &(q, bb) in ml.iter() {
                if q.l() == l || s.get_timeline_end(q.l()) != (q.t(), c) {
                    continue;
                }
                let tb = s.board(q.l(), q.t(), c);
                for to in marked_pos(bb & tb.hostile(c) & !tb.royal()) {
                    let victim = vals[tb.kind(to) as usize];
                    let attacked = tb.attacks_to(to) & !pmask(to) & tb.hostile(c) != 0;
                    let gain = victim - if attacked { vals[b.kind(sq) as usize] } else { 0 };
                    if gain > best.map_or(0, |x| x.2) {
                        best = Some((l, q.l(), gain));
                    }
                }
            }
        }
    }
    best
}

/// Piece values for `capture_gain` from the evaluation's material weights on active boards
/// (pawn, brawn, knight, bishop, rook, queen, princess, unicorn, dragon, common king).
pub fn values_from(material: &[f32]) -> Values {
    let mut v = [0i32; 128];
    let kinds = [PAWN_W, BRAWN_W, KNIGHT_W, BISHOP_W, ROOK_W, QUEEN_W, PRINCESS_W, UNICORN_W, DRAGON_W, COMMON_KING_W];
    for (k, &p) in kinds.iter().enumerate() {
        // A piece is never worth less than a pawn in an exchange.
        v[p as usize] = (material[k].round() as i32).max(100);
    }
    v[KING_W as usize] = ROYAL_VALUE;
    v[ROYAL_QUEEN_W as usize] = ROYAL_VALUE;
    v
}
