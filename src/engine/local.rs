//! Single-board tactics: pending captures at a quiescent leaf, resolved board by board.
//! Each board gets its own capture search and stand-pat, and the gains are summed, which is
//! far cheaper than enumerating multi-board turns.

use crate::core::bitboard::*;
use crate::core::board::Board;
use crate::core::hypercuboid::has_physical_check;
use crate::core::piece::*;

/// Capture plies searched per board.
const LOCAL_DEPTH: i32 = 6;
const ROYAL_VALUE: i32 = 20_000;

/// Piece values (eval units), indexed by white-normalized piece code.
pub type Values = [i32; 128];

/// Best material gain `c` can force on `b` (c to move) with captures and promotions only,
/// both sides free to stop at any point; never negative.
pub fn capture_gain(b: &Board, c: bool, height: i32, vals: &Values) -> i32 {
    best_capture(b, c, height, vals).0
}

/// `capture_gain` and the capture or promotion that starts it (its squares), if it gains.
pub fn best_capture(b: &Board, c: bool, height: i32, vals: &Values) -> (i32, Option<(u8, u8)>) {
    let mut first = None;
    let gain = search(b, c, 0, i32::MAX / 2, LOCAL_DEPTH, height, vals, &mut first);
    (gain, first)
}

/// `first`: set to the best capture's squares.
#[allow(clippy::too_many_arguments)]
fn search(b: &Board, c: bool, alpha: i32, beta: i32, depth: i32, height: i32, vals: &Values, first: &mut Option<(u8, u8)>) -> i32 {
    if depth == 0 || beta <= 0 {
        return 0;
    }
    let mut alpha = alpha.max(0);
    let mine = b.hostile(!c);
    let theirs = b.hostile(c);
    let occ = b.occupied();
    let last_rank = if c { 0 } else { height - 1 };
    // (ordering key, from, to, gain, promotes)
    let mut moves = [const { std::mem::MaybeUninit::<(i32, i32, i32, i32, bool)>::uninit() }; 64];
    let mut n = 0;
    for from in marked_pos(mine) {
        let z = pmask(from);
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
        if targets == 0 {
            continue;
        }
        let mover = b.kind(from);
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
            moves[n].write((gain * 16 - vals[mover as usize] / 16, from, to, gain, promotes));
            n += 1;
        }
    }
    // SAFETY: the first `n` are written.
    let moves = unsafe { &mut *(&mut moves[..n] as *mut [_] as *mut [(i32, i32, i32, i32, bool)]) };
    moves.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    let mut best = 0;
    for &(_, from, to, gain, promotes) in moves.iter() {
        // (The reply never gains less than nothing, so this one gains no more than it takes.)
        if gain <= alpha {
            continue;
        }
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
        let v = gain - search(&nb, !c, gain - beta, gain - alpha, depth - 1, height, vals, &mut None);
        if v > best {
            best = v;
            *first = Some((from as u8, to as u8));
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

/// Piece values for a lone active 8x8 timeline, where the evaluation's material is mostly the
/// chess terms' (`hce` ch_mat on the fitted chess table, mid- and endgame averaged, and chm_*)
/// rather than the 5D weights alone (which value a rook below a bishop and a knight at a third).
pub fn values_lone(w: &super::hce::Weights) -> Values {
    use super::hce::fi;
    let mut v = values_from(&w[fi::MAT_A..fi::MAT_A + 10]);
    let fade = w[fi::FADE];
    for (j, (k, p)) in [(0, PAWN_W), (2, KNIGHT_W), (3, BISHOP_W), (4, ROOK_W), (5, QUEEN_W)].into_iter().enumerate() {
        let tab = super::chess_tab::TAB[super::chess::t::MAT + j];
        let cp = (tab[0] as f32 + tab[1] as f32) / 16.0;
        let x = w[fi::MAT_A + k] + fade * (w[fi::CH_MF + j] + w[fi::CH + super::chess::g::MAT] * cp);
        v[p as usize] = (x.round() as i32).max(100);
    }
    v
}
