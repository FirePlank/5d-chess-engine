//! Feature-based handcrafted evaluation: every term is an integer feature (white minus black
//! unless stated) and the evaluation is their weighted sum, so weights can be tuned on games.

use crate::core::bitboard::*;
use crate::core::board::Board;
use crate::core::check_position::CheckPosition;
use crate::core::state::State;

use super::chess::{self, BoardChess};

pub const NF: usize = 115;

/// The standard-chess terms are only worked out with at most this many active timelines (their
/// fade is zero beyond).
pub const CHESS_MAX_LINES: i32 = 1;

/// Whether the eval net sees the chess terms in its base score (a net trained for them) or the
/// search adds them after the net's correction (`split_chess`).
pub const CHESS_IN_NET: bool = true;

/// Feature indices.
pub mod fi {
    /// Material on active timelines' latest boards, by kind (see `KINDS`).
    pub const MAT_A: usize = 0;
    /// Material on inactive timelines' latest boards.
    pub const MAT_I: usize = 10;
    /// Centrality: knights, bishops, rooks, queens/princesses, unicorns/dragons/common kings.
    pub const CENT: usize = 20;
    pub const PAWN_ADV: usize = 25;
    /// Pawns one or two steps from promotion.
    pub const PAWN_NEAR: usize = 26;
    pub const KING_CENT: usize = 27;
    /// Timeline slots available to white minus black (each side may lead by one line).
    pub const TL_SLOTS: usize = 28;
    /// Same, times the fraction of queens/bishops left (x8).
    pub const TL_SLOTS_HEAVY: usize = 29;
    // King safety, as white's danger minus black's danger.
    pub const K_HOLES: usize = 30;
    pub const K_KNIGHTS: usize = 31;
    pub const K_OPEN_ORTH: usize = 32;
    pub const K_OPEN_DIAG: usize = 33;
    pub const K_SHIELD: usize = 34;
    pub const K_ZONE_ATT: usize = 35;
    // Mobility (pseudo-legal physical moves).
    pub const MOB_N: usize = 36;
    pub const MOB_B: usize = 37;
    pub const MOB_R: usize = 38;
    pub const MOB_Q: usize = 39;
    pub const MOB_K: usize = 40;
    /// Value (in pawns x10) of pieces attacked and undefended: white's minus black's.
    pub const HANGING: usize = 41;
    /// Boards where a royal is attacked: white's minus black's.
    pub const ROYAL_ATT: usize = 42;
    /// +1 when white is to move, -1 for black.
    pub const TEMPO: usize = 43;
    /// Number of active timelines (scales nothing by itself; lets other terms be normalized).
    pub const ACTIVE_LINES: usize = 44;
    /// Royal captures the opponent would have if the side to move passed (5D, any board),
    /// signed like the king-safety terms: white's danger minus black's.
    pub const CHECKS_5D: usize = 45;
    /// The superphysical ones among them.
    pub const SP_CHECKS: usize = 46;
    /// Boards the side to move must play on (+ for white, - for black).
    pub const MANDATORY: usize = 47;
    // Pawn structure, attackers near the enemy royal, development (white minus black).
    pub const PASSED: usize = 48;
    pub const DOUBLED: usize = 49;
    pub const ISOLATED: usize = 50;
    pub const KING_PROX: usize = 51;
    pub const UNDEVELOPED: usize = 52;
    /// Own non-pawn pieces on neighbouring timelines' latest boards within two squares of
    /// an enemy royal (they can strike across timelines).
    pub const KING_PROX_5D: usize = 53;
    /// Own queens within two squares of an enemy royal on its board.
    pub const QUEEN_PROX: usize = 54;
    /// 5D king danger (`si::TRAVEL_PAST` ..= `si::INACTIVE_ROYAL_ATT`), white's minus black's.
    pub const DANGER_5D: usize = 55;
    /// Travel landings (past and now) next to the opponent's royals that the side to move
    /// has (+ for white to move, - for black).
    pub const TRAVEL_STM: usize = 67;
    /// Timeline slots by initiative: each side's slots times the danger to the enemy royals
    /// (`royal_danger`), and the side to move's slots (+ for white to move, - for black).
    pub const TL_SLOTS_THREAT: usize = 68;
    pub const TL_SLOTS_STM: usize = 69;
    /// Time-travel exposure of the squares next to enemy royals (`ex::F7_WEAK` ..= `ex::KN_CHECKS`),
    /// white's minus black's.
    pub const F7: usize = 70;
    /// Always 0: the f7 sac table these terms came from is gone (the slots keep the weights'
    /// layout).
    pub const SAC_LINE: usize = 75;
    pub const SAC_CLOSE: usize = 76;
    pub const SAC_NOW: usize = 77;
    pub const SAC_NOW_STM: usize = 78;
    pub const SAC_OPEN: usize = 79;
    /// King safety board by board (`ex::ZONE_HOT` ..= `ex::K_FLIGHT`), white's danger minus
    /// black's.
    pub const KS: usize = 80;
    /// Timeline handling: lost timelines and boards to move (white's minus black's), and the
    /// attacks around the side to move's and its opponent's royals on the boards it must play on
    /// (+ for white to move, - for black).
    pub const TL: usize = 86;
    /// Defence: defended squares around own royals on boards where the enemy moves next and on
    /// every board, and travel landings next to own royals where the enemy moves next (white's
    /// minus black's).
    pub const DEF: usize = 90;
    /// Own royals that left a timeline: active boards without an own royal and the enemy pieces
    /// on them (white's minus black's).
    pub const KL: usize = 93;
    /// Standard-chess terms of the active boards (`chess`): material, piece-square tables, pawn
    /// structure, pieces, threats, king safety, mobility; white's minus black's, in centipawns of
    /// Peras' scale, faded with the number of active timelines (`FADE`).
    pub const CH: usize = 95;
    /// Piece counts (pawn, knight, bishop, rook, queen) faded with the same factor: weights
    /// that take the standard material values over from `MAT_A` on few timelines.
    pub const CH_MF: usize = 102;
    /// Fade factors by number of active timelines 1..8 (8: and more); weights only (the
    /// features are 0).
    pub const FADE: usize = 107;
    pub const END: usize = 115;
}

pub const FEATURE_NAMES: [&str; NF] = [
    "mat_a_pawn", "mat_a_brawn", "mat_a_knight", "mat_a_bishop", "mat_a_rook", "mat_a_queen", "mat_a_princess",
    "mat_a_unicorn", "mat_a_dragon", "mat_a_cking", "mat_i_pawn", "mat_i_brawn", "mat_i_knight", "mat_i_bishop",
    "mat_i_rook", "mat_i_queen", "mat_i_princess", "mat_i_unicorn", "mat_i_dragon", "mat_i_cking", "cent_knight",
    "cent_bishop", "cent_rook", "cent_queen", "cent_other", "pawn_adv", "pawn_near", "king_cent", "tl_slots",
    "tl_slots_heavy", "k_holes", "k_knights", "k_open_orth", "k_open_diag", "k_shield", "k_zone_att", "mob_knight",
    "mob_bishop", "mob_rook", "mob_queen", "mob_king", "hanging", "royal_att", "tempo", "active_lines",
    "checks_5d", "sp_checks", "mandatory", "passed", "doubled", "isolated", "king_prox", "undeveloped",
    "king_prox_5d", "queen_prox", "travel_past", "travel_now", "travel_backed", "weak_sq", "open_orth5",
    "open_diag5", "open_multi5", "king_off", "king_off_new", "low_flight", "exiled", "inactive_royal_att",
    "travel_stm", "tl_slots_threat", "tl_slots_stm", "f7_weak", "f7_open", "f7_qreach", "f7_broute", "kn_checks",
    "sac_line", "sac_close", "sac_now", "sac_now_stm", "sac_open", "zone_hot", "weak_hot", "dmax5", "zone_max",
    "k_def", "k_flight",
    "tl_lost", "to_move", "zone_mand_stm", "zone_mand_opp",
    "def_hot", "def_board", "travel_hot",
    "kingless", "kl_swarm",
    "ch_mat", "ch_psqt", "ch_pawn", "ch_piece", "ch_threat", "ch_king", "ch_mob",
    "chm_pawn", "chm_knight", "chm_bishop", "chm_rook", "chm_queen",
    "fade1", "fade2", "fade3", "fade4", "fade5", "fade6", "fade7", "fade8",
];

pub type Features = [i32; NF];
pub type Weights = [f32; NF];

/// Weights reproducing the previous handcrafted evaluation (no king safety or mobility).
pub fn default_weights() -> Weights {
    let mut w = [0f32; NF];
    let vals = [100.0, 150.0, 400.0, 450.0, 330.0, 1250.0, 900.0, 250.0, 150.0, 300.0];
    for k in 0..10 {
        w[fi::MAT_A + k] = vals[k];
        w[fi::MAT_I + k] = vals[k] * 0.5;
    }
    w[fi::CENT] = 8.0;
    w[fi::CENT + 1] = 5.0;
    w[fi::CENT + 2] = 2.0;
    w[fi::CENT + 3] = 2.0;
    w[fi::CENT + 4] = 2.0;
    w[fi::PAWN_ADV] = 6.0;
    w[fi::KING_CENT] = -4.0;
    w[fi::TL_SLOTS] = 30.0;
    w[fi::TEMPO] = 15.0;
    w
}

/// Weights used by the alpha-beta search with `use_hce` (Texel-tuned, see bin/tune.rs).
pub fn tuned_weights() -> Weights {
    weights_by_name(&[
        ("mat_a_pawn", 484.2),
        ("mat_a_brawn", 150.0),
        ("mat_a_knight", 845.5),
        ("mat_a_bishop", 1553.5),
        ("mat_a_rook", 944.9),
        ("mat_a_queen", 2464.5),
        ("mat_a_princess", 899.8),
        ("mat_a_unicorn", 250.0),
        ("mat_a_dragon", 150.0),
        ("mat_a_cking", 195.3),
        ("mat_i_pawn", -83.8),
        ("mat_i_brawn", 74.9),
        ("mat_i_knight", 219.3),
        ("mat_i_bishop", 630.7),
        ("mat_i_rook", 316.4),
        ("mat_i_queen", 1097.3),
        ("mat_i_princess", 450.0),
        ("mat_i_unicorn", 125.1),
        ("mat_i_dragon", 74.9),
        ("mat_i_cking", 150.0),
        ("cent_knight", 97.5),
        ("cent_bishop", -50.9),
        ("cent_rook", 52.0),
        ("cent_queen", -6.4),
        ("cent_other", 142.7),
        ("pawn_adv", -28.2),
        ("pawn_near", 302.0),
        ("king_cent", -123.6),
        ("tl_slots", 2332.7),
        ("tl_slots_heavy", -98.2),
        ("k_holes", -224.7),
        ("k_knights", 2526.0),
        ("k_open_orth", -511.5),
        ("k_open_diag", 31.5),
        ("k_shield", 624.7),
        ("k_zone_att", 234.0),
        ("mob_knight", 76.0),
        ("mob_bishop", 129.6),
        ("mob_rook", 106.9),
        ("mob_queen", 91.3),
        ("mob_king", 93.1),
        ("hanging", -15.6),
        ("royal_att", -2076.0),
        ("tempo", -106.2),
        ("active_lines", 142.2),
        ("checks_5d", 0.0),
        ("sp_checks", 0.0),
        ("mandatory", 278.9),
        ("passed", 64.0),
        ("doubled", -2.4),
        ("isolated", -29.8),
        ("king_prox", 972.7),
        ("undeveloped", -381.6),
        ("king_prox_5d", 84.5),
        ("queen_prox", -341.1),
        ("travel_past", 54.9),
        ("travel_now", 532.9),
        ("travel_backed", -567.5),
        ("weak_sq", 380.5),
        ("open_orth5", 0.0),
        ("open_diag5", -20.2),
        ("open_multi5", -20.5),
        ("king_off", -847.1),
        ("king_off_new", -1536.2),
        ("low_flight", 746.0),
        ("exiled", -11.8),
        ("inactive_royal_att", -4.4),
        ("travel_stm", 608.4),
        ("tl_slots_threat", 552.0),
        ("tl_slots_stm", -415.3),
        ("f7_weak", 26.4),
        ("f7_open", 62.9),
        ("f7_qreach", 248.4),
        ("f7_broute", -11.6),
        ("kn_checks", 296.2),
        // Unused: the features are always 0 (`fi::SAC_LINE`).
        ("sac_line", 600.0),
        ("sac_close", 100.0),
        ("sac_now", 0.0),
        ("sac_now_stm", 700.0),
        ("sac_open", 150.0),
        ("zone_hot", 460.2),
        ("weak_hot", -74.7),
        ("dmax5", -197.1),
        ("zone_max", -430.7),
        ("k_def", -15.5),
        ("k_flight", 226.9),
        ("tl_lost", -92.7),
        ("to_move", 372.2),
        ("zone_mand_stm", -20.4),
        ("zone_mand_opp", 732.9),
        ("def_hot", -76.5),
        ("def_board", -15.5),
        ("travel_hot", -129.1),
        ("kingless", -171.3),
        ("kl_swarm", -313.5),
        // Standard-chess terms (`chess`), fitted to Peras on single-timeline positions; the weights
        // scale their groups (Peras centipawns to internal units) and fade1..8 fade them with the number
        // of active timelines (beyond `CHESS_MAX_LINES` they are not worked out at all).
        ("ch_mat", 8.7),
        ("ch_psqt", 16.6),
        ("ch_pawn", 0.0),
        ("ch_piece", 0.0),
        ("ch_threat", 12.0),
        ("ch_king", 47.4),
        ("ch_mob", 15.2),
        ("chm_pawn", -740.5),
        ("chm_knight", -1181.9),
        ("chm_bishop", -1554.7),
        ("chm_rook", -1561.8),
        ("chm_queen", -1312.2),
        ("fade1", 1.000),
    ])
}

/// The files and the ranks at least 1, 2 and 3 squares in from the edges of a `w` x `h` board: a
/// square's centrality is how many of the six it is in.
#[inline]
fn inner(w: i32, h: i32) -> [Bitboard; 6] {
    std::array::from_fn(|i| {
        let (k, n) = ((i % 3) as i32 + 1, if i < 3 { w } else { h });
        match n - 2 * k {
            ..=0 => 0,
            m if i < 3 => A_FILE * (0xff >> (8 - m) << k),
            m => !0 >> (64 - 8 * m) << (8 * k),
        }
    })
}

/// The sum of the centrality of the squares of `b`.
#[inline]
fn centrality(b: Bitboard, inner: &[Bitboard; 6]) -> i32 {
    inner.iter().map(|m| (b & m).count_ones() as i32).sum()
}


/// Rays of `RAYS[dirs]` from `sq` that leave the board without meeting a piece of `own`.
pub(crate) fn open_rays(sq: i32, own: Bitboard, dirs: std::ops::Range<usize>, board: Bitboard) -> i32 {
    RAYS[dirs].iter().map(|r| (r[sq as usize] & board & own == 0) as i32).sum()
}

/// The squares beyond each square in the four orthogonal and the four diagonal directions.
static RAYS: [[Bitboard; 64]; 8] = {
    let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
    let mut t = [[0; 64]; 8];
    let mut i = 0;
    while i < 8 * 64 {
        let (dx, dy) = dirs[i / 64];
        let (mut x, mut y) = ((i % 8) as i32 + dx, (i % 64 / 8) as i32 + dy);
        while x >= 0 && y >= 0 && x < 8 && y < 8 {
            t[i / 64][i % 64] |= 1 << (x + 8 * y);
            x += dx;
            y += dy;
        }
        i += 1;
    }
    t
};

/// The squares of a `w` x `h` board.
#[inline]
fn board_squares(w: i32, h: i32) -> Bitboard {
    (A_FILE * (0xff >> (8 - w))) & (!0 >> (64 - 8 * h))
}

/// The ranks after `sq`'s (down the board if `down`).
#[inline]
fn ahead_rank(sq: i32, down: bool) -> Bitboard {
    let y = sq >> 3;
    if down { (1 << (8 * y)) - 1 } else { (!0 << (8 * y)) << 8 }
}

/// Every square further along its file (up for white, down for black) than one of `b`.
#[inline]
fn ahead_of(b: Bitboard, black: bool) -> Bitboard {
    if black {
        let b = b >> 8;
        let b = b | b >> 8;
        let b = b | b >> 16;
        b | b >> 32
    } else {
        let b = b << 8;
        let b = b | b << 8;
        let b = b | b << 16;
        b | b << 32
    }
}

pub fn kind_value10(b: &Board, sq: i32) -> i32 {
    let z = pmask(sq);
    if b.lpawn() & z != 0 {
        10
    } else if b.lknight() & z != 0 {
        40
    } else if b.lrook() & b.ldragon() & z != 0 {
        125
    } else if b.lrook() & b.lbishop() & z != 0 {
        90
    } else if b.lbishop() & z != 0 {
        45
    } else if b.lrook() & z != 0 {
        33
    } else if b.lking() & z != 0 && b.royal() & z == 0 {
        30
    } else if b.lunicorn() & z != 0 {
        25
    } else if b.ldragon() & z != 0 {
        15
    } else {
        0
    }
}

/// Attack map of one color's pieces on a board, with per-kind mobility counts.
pub(crate) struct Side {
    pub(crate) attacks: Bitboard,
    /// Squares attacked by pieces other than royals.
    pub(crate) attacks_nr: Bitboard,
    pub(crate) mob: [i32; 5],
}

pub(crate) fn side_attacks(b: &Board, c: bool) -> Side {
    let own = b.friendly(c);
    let mine = b.hostile(!c);
    let occ = b.occupied();
    let mut s = Side { attacks: 0, attacks_nr: 0, mob: [0; 5] };
    for sq in marked_pos(mine) {
        let z = pmask(sq);
        let a = if b.lpawn() & z != 0 {
            if c { black_pawn_attack(sq) } else { white_pawn_attack(sq) }
        } else if b.lknight() & z != 0 {
            let a = knight_attack(sq);
            s.mob[0] += (a & !own).count_ones() as i32;
            a
        } else if b.lking() & z != 0 {
            let a = king_attack(sq);
            s.mob[4] += (a & !own).count_ones() as i32;
            a
        } else {
            let r = b.lrook() & z != 0;
            let bi = b.lbishop() & z != 0;
            let mut a = 0;
            if r {
                a |= rook_attack(sq, occ);
            }
            if bi {
                a |= bishop_attack(sq, occ);
            }
            let m = (a & !own).count_ones() as i32;
            match (r, bi) {
                (true, true) => s.mob[3] += m,
                (true, false) => s.mob[2] += m,
                (false, true) => s.mob[1] += m,
                _ => {}
            }
            a
        };
        s.attacks |= a;
        if b.royal() & z == 0 {
            s.attacks_nr |= a;
        }
    }
    s
}

/// Per-side term indices of `Sides` (also the eval net's per-side inputs).
pub mod si {
    /// Pawn, brawn, knight, bishop, rook, queen, princess, unicorn, dragon, common king
    /// on active timelines' latest boards.
    pub const MAT_A: usize = 0;
    /// The same on inactive timelines.
    pub const MAT_I: usize = 10;
    /// Centrality sums: knights, bishops, rooks, queens/princesses, other leapers.
    pub const CENT: usize = 20;
    pub const PAWN_ADV: usize = 25;
    pub const PAWN_NEAR: usize = 26;
    pub const KING_CENT: usize = 27;
    /// Timeline slots this side can still use (0..4).
    pub const SLOTS: usize = 28;
    // King danger.
    pub const K_HOLES: usize = 29;
    pub const K_KNIGHTS: usize = 30;
    pub const K_OPEN_ORTH: usize = 31;
    pub const K_OPEN_DIAG: usize = 32;
    pub const K_SHIELD: usize = 33;
    pub const K_ZONE_ATT: usize = 34;
    /// Mobility: knights, bishops, rooks, queens, kings.
    pub const MOB: usize = 35;
    /// Value (pawns x10) of own pieces attacked and undefended.
    pub const HANGING: usize = 40;
    /// Boards where an own royal is attacked.
    pub const ROYAL_ATT: usize = 41;
    // 5D king danger (see `royal_5d`).
    /// Enemy time-travel landings onto past boards next to an own royal, on squares no other
    /// own piece defends (the f7 weakness of the f-sac).
    pub const TRAVEL_PAST: usize = 42;
    /// The same onto other timelines' latest boards (jumps without branching).
    pub const TRAVEL_NOW: usize = 43;
    /// Those landings (past or now) also covered by another enemy piece on the landing board
    /// ("defended travel": the royal cannot take the traveller).
    pub const TRAVEL_BACKED: usize = 44;
    /// Squares next to own royals on active boards that only the royal defends and the enemy
    /// attacks, physically or across time and timelines.
    pub const WEAK_SQ: usize = 45;
    /// Enemy sliders lined up on own royals through timelines or time, blocked by no own
    /// piece: orthogonals, diagonals, triagonals and quadragonals.
    pub const OPEN_ORTH5: usize = 46;
    pub const OPEN_DIAG5: usize = 47;
    pub const OPEN_MULTI5: usize = 48;
    /// Own royals on active boards off their home rank, and those on created timelines.
    pub const KING_OFF: usize = 49;
    pub const KING_OFF_NEW: usize = 50;
    /// Own royals on active boards with at most one safe square, under attack or with an
    /// attacked neighbour.
    pub const LOW_FLIGHT: usize = 51;
    /// Every own royal on an inactive timeline (loses a stalemate).
    pub const EXILED: usize = 52;
    /// Own royals on inactive timelines' latest boards under attack.
    pub const INACTIVE_ROYAL_ATT: usize = 53;
    pub const COUNT: usize = 54;
}

/// Per-side terms of a position from one pass over the timelines' latest boards; the
/// feature vector is (mostly) their white-minus-black difference.
pub struct Sides {
    /// [white, black]
    pub side: [[i32; si::COUNT]; 2],
    /// Queens, bishops and princesses on active boards.
    pub heavy: i32,
    pub active: i32,
    pub inactive: i32,
    /// Active boards the side to move must play on.
    pub mandatory: i32,
    /// Extra per-side terms (`ex`), not part of the eval net's inputs.
    pub extra: [[i32; ex::COUNT]; 2],
    /// Standard-chess group values (`chess::g`) of the active boards, per colour.
    pub chess: [[i32; chess::NG]; 2],
    /// Whether the chess terms were worked out (at most `CHESS_MAX_LINES` active timelines).
    pub chess_on: bool,
}

/// Extra per-side term indices of `Sides`.
pub mod ex {
    pub const PASSED: usize = 0;
    pub const DOUBLED: usize = 1;
    pub const ISOLATED: usize = 2;
    /// Own non-pawn pieces within two squares of an enemy royal.
    pub const KING_PROX: usize = 3;
    /// Own knights and bishops still on the back rank.
    pub const UNDEVELOPED: usize = 4;
    pub const KING_PROX_5D: usize = 5;
    pub const QUEEN_PROX: usize = 6;
    /// The f7 weakness of enemy royals on their home rank: squares only the royal defends,
    /// open lines from them towards this side, own queens on or reaching such a line, and
    /// own back-rank bishops whose file's pawn has moved.
    pub const F7_WEAK: usize = 7;
    pub const F7_OPEN: usize = 8;
    pub const F7_QREACH: usize = 9;
    pub const F7_BROUTE: usize = 10;
    /// Knight checks available against enemy royals (Nh3-g5+ in the f7 attack).
    pub const KN_CHECKS: usize = 11;
    /// Unused (`fi::SAC_LINE`): always 0.
    pub const SAC_LINE: usize = 12;
    pub const SAC_CLOSE: usize = 13;
    pub const SAC_NOW: usize = 14;
    pub const SAC_OPEN: usize = 15;
    // King safety board by board (dangers to this side's royals).
    /// Squares around own royals the enemy attacks, on boards where the enemy moves next.
    pub const ZONE_HOT: usize = 16;
    /// `si::WEAK_SQ` on boards where the enemy moves next.
    pub const WEAK_HOT: usize = 17;
    /// The most weak squares and travel landings around own royals on any one board (the
    /// worst board decides).
    pub const DMAX5: usize = 18;
    /// The most attacked squares around own royals on any one board.
    pub const ZONE_MAX: usize = 19;
    /// Squares around own royals that other own pieces defend.
    pub const K_DEF: usize = 20;
    /// Safe flight squares of own royals (at most 3 each).
    pub const K_FLIGHT: usize = 21;
    /// Timelines this side created that are inactive.
    pub const TL_LOST: usize = 22;
    /// Active boards where it is this side's turn.
    pub const TO_MOVE: usize = 23;
    /// Squares around this side's royals the enemy attacks, on the boards the side to move
    /// must play on.
    pub const ZONE_MAND: usize = 24;
    /// Squares around own royals that other own pieces defend (per board).
    pub const DEF_BOARD: usize = 25;
    /// `DEF_BOARD` on boards where the enemy moves next (where it can travel to next).
    pub const DEF_HOT: usize = 26;
    /// `si::TRAVEL_NOW` landings next to own royals on boards where the enemy moves next.
    pub const TRAVEL_HOT: usize = 27;
    /// Active boards without an own royal (the royal travelled off them).
    pub const KINGLESS: usize = 28;
    /// Enemy non-pawn pieces on those boards.
    pub const KL_SWARM: usize = 29;
    pub const COUNT: usize = 30;
}

/// Squares within king distance 2.
#[inline]
fn ring2(sq: i32) -> Bitboard {
    let r1 = king_attack(sq) | pmask(sq);
    let r = r1 | shift_north(r1) | shift_south(r1);
    r | shift_east(r) | shift_west(r)
}

fn board_extra(b: &Board, extra: &mut [[i32; ex::COUNT]; 2], w: i32, h: i32, att_nr: [Bitboard; 2]) {
    let colors = [b.white() & !b.black(), b.black() & !b.white()];
    let occ = b.occupied();
    let board = board_squares(w, h);
    let free = board & !occ;
    for c in 0..2 {
        let (me, them) = (colors[c], colors[1 - c]);
        let (own_p, their_p) = (b.lpawn() & me, b.lpawn() & them);
        let f = &mut extra[c];
        let sides = |x: Bitboard| shift_west(x) | shift_east(x);
        let front = ahead_of(their_p, c == 0);
        f[ex::PASSED] += (own_p & !(front | sides(front))).count_ones() as i32;
        f[ex::DOUBLED] += (own_p & ahead_of(own_p, c == 0)).count_ones() as i32;
        let files = own_p | ahead_of(own_p, false) | ahead_of(own_p, true);
        f[ex::ISOLATED] += (own_p & !sides(files)).count_ones() as i32;
        let pieces = me & !b.lpawn() & !b.royal();
        for k in marked_pos(b.royal() & them) {
            let r = ring2(k);
            f[ex::KING_PROX] += (r & pieces).count_ones() as i32;
            f[ex::QUEEN_PROX] += (r & b.queen() & me).count_ones() as i32;
        }
        let back = if c == 0 { 0xff } else { 0xffu64 << (8 * (h - 1)) };
        f[ex::UNDEVELOPED] += ((b.knight() | b.bishop()) & me & back).count_ones() as i32;
        // Squares around own royals other own pieces defend: `ex::K_DEF` and `ex::DEF_BOARD`
        // count the same thing (both are tuned weights and NNUE inputs, so both stay).
        let k_def: i32 = marked_pos(b.royal() & me).map(|k| (king_attack(k) & att_nr[c]).count_ones() as i32).sum();
        f[ex::K_DEF] += k_def;
        f[ex::DEF_BOARD] += k_def;
        if b.royal() & me == 0 {
            f[ex::KINGLESS] += 1;
            f[ex::KL_SWARM] += (them & !b.lpawn() & !b.royal()).count_ones() as i32;
        }
        let royals = b.royal() & them;
        if royals == 0 {
            continue;
        }
        let queens = b.queen() & me;
        let mut qreach = queens;
        for q in marked_pos(queens) {
            qreach |= rook_attack(q, occ) | bishop_attack(q, occ);
        }
        let mut kn_to = 0;
        for n in marked_pos(b.knight() & me) {
            kn_to |= knight_attack(n);
        }
        kn_to &= !me;
        let (home, dy) = if c == 0 { (h - 1, -1) } else { (0, 1) };
        let front_rank = 0xffu64 << (8 * (home + dy));
        let bishops = b.lbishop() & !b.lrook() & me;
        let my_back = if c == 0 { 0 } else { h - 1 };
        for k in marked_pos(royals) {
            f[ex::KN_CHECKS] += (kn_to & knight_attack(k)).count_ones() as i32;
            if k >> 3 != home {
                continue;
            }
            let weak = king_attack(k) & front_rank & !att_nr[1 - c] & !(occ & !(b.lpawn() & them));
            f[ex::F7_WEAK] += weak.count_ones() as i32;
            // Lines from it towards this side whose first two squares are empty.
            let up = |x: Bitboard| (if c == 0 { shift_south(x) } else { shift_north(x) }) & free;
            let (l, r) = (up(shift_west(weak)), up(shift_east(weak)));
            f[ex::F7_OPEN] += (up(up(weak)).count_ones() + up(shift_west(l)).count_ones() + up(shift_east(r)).count_ones()) as i32;
            for sq in marked_pos(weak) {
                let lines = (rook_attack(sq, occ) | bishop_attack(sq, occ)) & ahead_rank(sq, c == 0) & board;
                f[ex::F7_QREACH] += (lines & queens != 0 || lines & qreach & !occ != 0) as i32;
            }
            // The bishop's route back in time up the file is open once the pawn in front
            // of it has moved (the past boards' squares are what matter, not this one's).
            let routes = bishops >> (8 * my_back) & !((b.lpawn() & me) >> (8 * (my_back - dy)));
            f[ex::F7_BROUTE] += (weak >> (8 * (home + dy)) & routes & 0xff).count_ones() as i32;
        }
    }
}

/// Per-side terms of one active board.
fn board_sides(b: &Board, side: &mut [[i32; si::COUNT]; 2], w: i32, h: i32) -> [Side; 2] {
    let colors = [b.white() & !b.black(), b.black() & !b.white()];
    let kinds = [
        b.pawn(),
        b.brawn(),
        b.knight(),
        b.bishop(),
        b.rook(),
        b.queen(),
        b.princess(),
        b.unicorn(),
        b.dragon(),
        b.common_king(),
    ];
    for c in 0..2 {
        for k in 0..10 {
            side[c][si::MAT_A + k] += (kinds[k] & colors[c]).count_ones() as i32;
        }
    }
    let groups = [b.knight(), b.bishop(), b.rook(), b.queen() | b.princess(), b.unicorn() | b.dragon() | b.common_king()];
    let att = [side_attacks(b, false), side_attacks(b, true)];
    let (inner, board) = (inner(w, h), board_squares(w, h));
    for c in 0..2 {
        let (me, them) = (colors[c], colors[1 - c]);
        let f = &mut side[c];
        for (g, bb) in groups.iter().enumerate() {
            f[si::CENT + g] += centrality(bb & me, &inner);
        }
        // Pawns at least `k` ranks from their own side.
        let past = |k: i32| (b.lpawn() & me & if c == 1 { !0 >> (64 - 8 * (h - k)) } else { !0 << (8 * k) }).count_ones() as i32;
        f[si::PAWN_ADV] += (2..h).map(past).sum::<i32>();
        f[si::PAWN_NEAR] += past(h - 3);
        for k in 0..5 {
            f[si::MOB + k] += att[c].mob[k];
        }
        let (my_att, their_att) = (att[c].attacks, att[1 - c].attacks);
        let own = b.friendly(c == 1);
        for k in marked_pos(b.royal() & me) {
            f[si::KING_CENT] += centrality(pmask(k), &inner);
            let zone = king_attack(k);
            f[si::K_HOLES] += (zone & !b.occupied()).count_ones() as i32;
            f[si::K_KNIGHTS] += (knight_attack(k) & b.knight() & them).count_ones() as i32;
            f[si::K_OPEN_ORTH] += open_rays(k, own, 0..4, board);
            f[si::K_OPEN_DIAG] += open_rays(k, own, 4..8, board);
            let fwd = if c == 1 { shift_south(pmask(k)) } else { shift_north(pmask(k)) };
            f[si::K_SHIELD] += ((fwd | shift_west(fwd) | shift_east(fwd)) & b.lpawn() & me).count_ones() as i32;
            f[si::K_ZONE_ATT] += (zone & their_att).count_ones() as i32;
            if their_att & pmask(k) != 0 {
                f[si::ROYAL_ATT] += 1;
            }
        }
        for sq in marked_pos(me & !b.royal() & their_att & !my_att) {
            f[si::HANGING] += kind_value10(b, sq);
        }
    }
    att
}

/// One board's contribution to `Sides` while its timeline is active (its material counts are
/// also what it contributes while inactive).
#[derive(Clone, Copy)]
pub struct BoardTerms {
    // (Small counts: 16 bits halve what a cached board takes.)
    side: [[i16; si::COUNT]; 2],
    extra: [[i16; ex::COUNT]; 2],
    heavy: i32,
    /// Squares each color attacks: all pieces, and pieces other than royals.
    att: [Bitboard; 2],
    att_nr: [Bitboard; 2],
}

impl BoardTerms {
    const ZERO: BoardTerms = BoardTerms {
        side: [[0; si::COUNT]; 2],
        extra: [[0; ex::COUNT]; 2],
        heavy: 0,
        att: [0; 2],
        att_nr: [0; 2],
    };
}

pub fn board_terms(b: &Board, w: i32, h: i32) -> BoardTerms {
    let mut t = BoardTerms::ZERO;
    let (mut side, mut extra) = ([[0i32; si::COUNT]; 2], [[0i32; ex::COUNT]; 2]);
    let att = board_sides(b, &mut side, w, h);
    t.att = [att[0].attacks, att[1].attacks];
    t.att_nr = [att[0].attacks_nr, att[1].attacks_nr];
    board_extra(b, &mut extra, w, h, t.att_nr);
    let narrow = |x: i32| {
        debug_assert!(x as i16 as i32 == x);
        x as i16
    };
    t.side = side.map(|f| f.map(narrow));
    t.extra = extra.map(|f| f.map(narrow));
    t.heavy = (b.queen() | b.bishop() | b.princess()).count_ones() as i32;
    t
}

/// Where `sides` gets each board's terms.
pub trait TermSource {
    /// (`key`: the board's `board_key`, which places it in a cache.)
    fn terms(&mut self, b: &Board, key: u64, w: i32, h: i32) -> &BoardTerms;
    /// Memoized `past_line` results by `past_key`.
    fn past_get(&mut self, _key: u64) -> Option<[i32; 2]> {
        None
    }
    fn past_put(&mut self, _key: u64, _v: [i32; 2]) {}
    /// The terms of board `b` and, when `chess`, its standard-chess terms
    /// (`chess::board_chess`), memoized where the terms are.
    fn terms_chess(&mut self, b: &Board, key: u64, w: i32, h: i32, chess: bool) -> (Option<BoardChess>, &BoardTerms) {
        let bc = chess.then(|| chess::board_chess(b, w, h));
        (bc, self.terms(b, key, w, h))
    }
}

/// Terms computed on every request.
struct Direct(BoardTerms);
impl TermSource for Direct {
    fn terms(&mut self, b: &Board, _key: u64, w: i32, h: i32) -> &BoardTerms {
        self.0 = board_terms(b, w, h);
        &self.0
    }
}

/// Board terms memoized by board (direct-mapped; a hit is a full key match).
pub struct TermCache {
    size: (i32, i32),
    /// Each slot's `board_key` with the lowest bit set; 0 for none.
    keys: Vec<u64>,
    slots: Vec<BoardTerms>,
    /// Each slot's standard-chess terms, once asked for (`chess`).
    chess: Vec<Option<BoardChess>>,
    past: Vec<(u64, [i32; 2])>,
    /// Material and mobility by board key.
    light: Vec<(u64, LightTerms)>,
}

/// What `sides_light` reads off a board, for [white, black]: material (as `si::MAT_A`), then on
/// active timelines mobility, piece placement (`si::CENT` to `si::KING_CENT`) and `LIGHT_EXTRA`.
type LightTerms = [[u8; LIGHT]; 2];
const LIGHT: usize = 10 + 5 + 8 + LIGHT_EXTRA.len();
const LIGHT_EXTRA: [usize; 6] = [ex::PASSED, ex::DOUBLED, ex::ISOLATED, ex::UNDEVELOPED, ex::KINGLESS, ex::KL_SWARM];

/// As `board_sides` and `board_extra` count them.
fn light_terms(b: &Board, w: i32, h: i32) -> LightTerms {
    let colors = [b.white() & !b.black(), b.black() & !b.white()];
    let kinds = [b.pawn(), b.brawn(), b.knight(), b.bishop(), b.rook(), b.queen(), b.princess(), b.unicorn(), b.dragon(), b.common_king()];
    let groups = [b.knight(), b.bishop(), b.rook(), b.queen() | b.princess(), b.unicorn() | b.dragon() | b.common_king()];
    let inner = inner(w, h);
    let sides = |x: Bitboard| shift_west(x) | shift_east(x);
    let mut t = [[0u8; LIGHT]; 2];
    for c in 0..2 {
        let (me, them) = (colors[c], colors[1 - c]);
        let count = |x: Bitboard| x.count_ones() as i32;
        let small = |x: i32| x.min(255) as u8;
        let f = &mut t[c];
        for k in 0..10 {
            f[k] = small(count(kinds[k] & me));
        }
        let mob = side_attacks(b, c == 1).mob;
        for k in 0..5 {
            f[10 + k] = small(mob[k]);
        }
        for (g, bb) in groups.iter().enumerate() {
            f[15 + g] = small(centrality(bb & me, &inner));
        }
        let (own_p, their_p) = (b.lpawn() & me, b.lpawn() & them);
        let past = |k: i32| count(own_p & if c == 1 { !0 >> (64 - 8 * (h - k)) } else { !0 << (8 * k) });
        f[20] = small((2..h).map(past).sum());
        f[21] = small(past(h - 3));
        f[22] = small(centrality(b.royal() & me, &inner));
        let front = ahead_of(their_p, c == 0);
        f[23] = small(count(own_p & !(front | sides(front))));
        f[24] = small(count(own_p & ahead_of(own_p, c == 0)));
        let files = own_p | ahead_of(own_p, false) | ahead_of(own_p, true);
        f[25] = small(count(own_p & !sides(files)));
        let back = if c == 0 { 0xff } else { 0xffu64 << (8 * (h - 1)) };
        f[26] = small(count((b.knight() | b.bishop()) & me & back));
        if b.royal() & me == 0 {
            f[27] = 1;
            f[28] = small(count(them & !b.lpawn() & !b.royal()));
        }
    }
    t
}

impl Default for TermCache {
    fn default() -> Self {
        TermCache {
            size: (0, 0),
            keys: vec![0; 1 << 12],
            slots: vec![BoardTerms::ZERO; 1 << 12],
            chess: vec![None; 1 << 12],
            past: vec![(0, [0; 2]); 1 << 14],
            light: vec![(0, [[0; LIGHT]; 2]); 1 << 12],
        }
    }
}

impl TermCache {
    /// The slot of the board with `board_key` `key`.
    #[inline]
    fn slot(&self, key: u64) -> usize {
        (key.wrapping_mul(0x9e3779b97f4a7c15) >> 52) as usize & (self.slots.len() - 1)
    }

    /// Empties the cache for boards of another size.
    fn resize(&mut self, w: i32, h: i32) {
        self.size = (w, h);
        self.keys.fill(0);
        self.light.fill((0, [[0; LIGHT]; 2]));
    }

    /// The slot holding board `b`'s terms, computed into it if it held something else.
    #[inline]
    fn fill(&mut self, b: &Board, key: u64, w: i32, h: i32) -> usize {
        if self.size != (w, h) {
            self.resize(w, h);
        }
        let i = self.slot(key);
        if self.keys[i] != key | 1 {
            self.keys[i] = key | 1;
            self.slots[i] = board_terms(b, w, h);
            self.chess[i] = None;
        }
        i
    }
}

impl TermSource for TermCache {
    #[inline]
    fn past_get(&mut self, key: u64) -> Option<[i32; 2]> {
        let e = &self.past[(key >> 50) as usize];
        if e.0 == key && key != 0 { Some(e.1) } else { None }
    }
    #[inline]
    fn past_put(&mut self, key: u64, v: [i32; 2]) {
        self.past[(key >> 50) as usize] = (key, v);
    }
    #[inline]
    fn terms(&mut self, b: &Board, key: u64, w: i32, h: i32) -> &BoardTerms {
        let i = self.fill(b, key, w, h);
        &self.slots[i]
    }
    #[inline]
    fn terms_chess(&mut self, b: &Board, key: u64, w: i32, h: i32, chess: bool) -> (Option<BoardChess>, &BoardTerms) {
        let i = self.fill(b, key, w, h);
        let bc = chess.then(|| *self.chess[i].get_or_insert_with(|| chess::board_chess(b, w, h)));
        (bc, &self.slots[i])
    }
}

pub fn sides(s: &State) -> Sides {
    sides_with(s, &mut Direct(BoardTerms::ZERO), true)
}

/// The counts of `s` the network reads (`nnue::dense`), the rest zero: material, mobility, piece
/// placement, pawns, timelines, travel slots, boards to play, exiled royals. The others (king
/// shelter, weak squares, dangers through time) took a tenth of the time.
pub fn sides_light(s: &State, cache: &mut TermCache) -> Sides {
    let mut sd = Sides { side: [[0; si::COUNT]; 2], heavy: 0, active: 0, inactive: 0, mandatory: 0, extra: [[0; ex::COUNT]; 2], chess: [[0; chess::NG]; 2], chess_on: false };
    let ((lo, hi), (amin, amax), present) = (s.get_lines_range(), s.get_active_range(), s.get_present());
    let (l0, l1) = s.get_initial_lines_range();
    let (w, h) = s.get_board_size();
    if cache.size != (w, h) {
        cache.resize(w, h);
    }
    // Royals by colour: on active timelines' latest boards, on any.
    let (mut on, mut any) = ([0u64; 2], [0u64; 2]);
    for l in lo..=hi {
        let (t, c) = s.get_timeline_end(l);
        let b = s.board(l, t, c);
        let royals = [b.royal() & b.white(), b.royal() & b.black()];
        any = [any[0] | royals[0], any[1] | royals[1]];
        let key = s.multiverse().key_of(l, t, c);
        let e = &mut cache.light[(key.wrapping_mul(0x9e3779b97f4a7c15) >> 52) as usize];
        if e.0 != key || key == 0 {
            *e = (key, light_terms(b, w, h));
        }
        let active = (amin..=amax).contains(&l);
        for d in 0..2 {
            let m = if active { si::MAT_A } else { si::MAT_I };
            for k in 0..10 {
                sd.side[d][m + k] += e.1[d][k] as i32;
            }
            if active {
                for k in 0..5 {
                    sd.side[d][si::MOB + k] += e.1[d][10 + k] as i32;
                }
                for k in 0..8 {
                    sd.side[d][si::CENT + k] += e.1[d][15 + k] as i32;
                }
                for (k, x) in LIGHT_EXTRA.iter().enumerate() {
                    sd.extra[d][*x] += e.1[d][23 + k] as i32;
                }
            }
        }
        if active {
            on = [on[0] | royals[0], on[1] | royals[1]];
            sd.active += 1;
            sd.heavy += (b.queen() | b.bishop() | b.princess()).count_ones() as i32;
            sd.mandatory += ((t, c) == present) as i32;
            sd.extra[c as usize][ex::TO_MOVE] += 1;
        } else {
            sd.inactive += 1;
            if l > l1 {
                sd.extra[0][ex::TL_LOST] += 1;
            } else if l < l0 {
                sd.extra[1][ex::TL_LOST] += 1;
            }
        }
    }
    let made = (hi - l1) - (l0 - lo);
    for c in 0..2 {
        sd.side[c][si::SLOTS] = (1 + if c == 0 { -made } else { made }).clamp(0, 4);
        sd.side[c][si::EXILED] = (any[c] != 0 && on[c] == 0) as i32;
    }
    sd
}

/// The counts of `s`; the standard-chess terms (only the handcrafted score reads them) if `chess`.
pub fn sides_with(s: &State, src: &mut impl TermSource, chess: bool) -> Sides {
    let mut sd = Sides {
        side: [[0; si::COUNT]; 2],
        heavy: 0,
        active: 0,
        inactive: 0,
        mandatory: 0,
        extra: [[0; ex::COUNT]; 2],
        chess: [[0; chess::NG]; 2],
        chess_on: false,
    };
    let (l_min, l_max) = s.get_lines_range();
    let (amin, amax) = s.get_active_range();
    let (w, h) = s.get_board_size();
    let present = s.get_present();
    let (il_min, il_max) = s.get_initial_lines_range();
    let mut atts = [[0u64; 4]; ATT_LINES];
    // Each line's white and black pieces other than pawns and royals (`KING_PROX_5D` below).
    let mut officers = [[0u64; 2]; ATT_LINES];
    let officers_of = |b: &Board| {
        let p = !(b.lpawn() | b.royal());
        [b.white() & !b.black() & p, b.black() & !b.white() & p]
    };
    let chess_on = chess && amax - amin < CHESS_MAX_LINES;
    sd.chess_on = chess_on;
    for l in l_min..=l_max {
        let (t, c) = s.get_timeline_end(l);
        let b = s.board(l, t, c);
        let active = l >= amin && l <= amax;
        let (bc, bt) = src.terms_chess(b, s.multiverse().key_of(l, t, c), w, h, active && chess_on);
        if let Some(a) = atts.get_mut((l - l_min) as usize) {
            *a = [bt.att[0], bt.att[1], bt.att_nr[0], bt.att_nr[1]];
            officers[(l - l_min) as usize] = officers_of(b);
        }
        if active {
            for c in 0..2 {
                for i in 0..si::COUNT {
                    sd.side[c][i] += bt.side[c][i] as i32;
                }
                for i in 0..ex::COUNT {
                    sd.extra[c][i] += bt.extra[c][i] as i32;
                }
            }
            if let Some(bc) = bc {
                for d in 0..2 {
                    for k in 0..chess::NG {
                        sd.chess[d][k] += bc.v[d][k];
                    }
                    // Threats count more for the colour that moves on the board.
                    sd.chess[d][chess::g::THREAT] += bc.thr[d][(c as usize != d) as usize];
                }
            }
            sd.heavy += bt.heavy;
            sd.active += 1;
            sd.mandatory += ((t, c) == present) as i32;
            for d in 0..2 {
                if c as usize != d {
                    sd.extra[d][ex::DEF_HOT] += bt.extra[d][ex::DEF_BOARD] as i32;
                }
            }
            sd.extra[c as usize][ex::TO_MOVE] += 1;
            if (t, c) == present {
                for d in 0..2 {
                    sd.extra[d][ex::ZONE_MAND] += bt.side[d][si::K_ZONE_ATT] as i32;
                }
            }
            for d in 0..2 {
                let z = bt.side[d][si::K_ZONE_ATT] as i32;
                if c as usize != d {
                    sd.extra[d][ex::ZONE_HOT] += z;
                }
                sd.extra[d][ex::ZONE_MAX] = sd.extra[d][ex::ZONE_MAX].max(z);
            }
        } else {
            for c in 0..2 {
                for k in 0..10 {
                    sd.side[c][si::MAT_I + k] += bt.side[c][si::MAT_A + k] as i32;
                }
            }
            sd.inactive += 1;
            if l > il_max {
                sd.extra[0][ex::TL_LOST] += 1;
            } else if l < il_min {
                sd.extra[1][ex::TL_LOST] += 1;
            }
        }
    }
    // Pieces on neighbouring timelines near each active royal.
    for l in amin..=amax {
        if l_min == l_max {
            break;
        }
        let (t, c) = s.get_timeline_end(l);
        let b = s.board(l, t, c);
        for col in 0..2usize {
            let mine = if col == 0 { b.white() & !b.black() } else { b.black() & !b.white() };
            for k in marked_pos(b.royal() & mine) {
                let r = ring2(k);
                for l2 in (l - 2).max(l_min)..=(l + 2).min(l_max) {
                    if l2 == l {
                        continue;
                    }
                    let enemy = match officers.get((l2 - l_min) as usize) {
                        Some(o) => o[1 - col],
                        None => {
                            let (t2, c2) = s.get_timeline_end(l2);
                            officers_of(s.board(l2, t2, c2))[1 - col]
                        }
                    };
                    sd.extra[1 - col][ex::KING_PROX_5D] += (r & enemy).count_ones() as i32;
                }
            }
        }
    }
    royal_5d(s, &mut sd, src, &atts);
    let (l0_min, l0_max) = s.get_initial_lines_range();
    let white_created = l_max - l0_max;
    let black_created = l0_min - l_min;
    sd.side[0][si::SLOTS] = (1 + black_created - white_created).clamp(0, 4);
    sd.side[1][si::SLOTS] = (1 + white_created - black_created).clamp(0, 4);
    sd
}

// ------------------------------------------------------------------ 5D royal danger

/// Half-turn from which color `c`'s pieces on a line ending at `end` move next: the latest
/// board's when it is `c`'s turn there, else the one after (`Geo::at` stands in for it with
/// the latest board, as if the opponent passed).
#[inline(always)]
fn src_v(end: i32, c: bool) -> i32 {
    if (end & 1 != 0) == c { end } else { end + 1 }
}

struct Geo<'a> {
    m: &'a crate::core::multiverse::Multiverse,
    lo: i32,
    hi: i32,
}

impl<'a> Geo<'a> {
    #[inline(always)]
    fn end(&self, l: i32) -> i32 {
        self.m.timeline_end_v(l)
    }
    /// Board of line `l` at half-turn `v`; one past the end is the latest board.
    #[inline(always)]
    fn at(&self, l: i32, v: i32) -> Option<&'a Board> {
        if l < self.lo || l > self.hi {
            return None;
        }
        let tl = self.m.timeline(l);
        let k = v - tl.start;
        let n = tl.boards.len() as i32;
        if k < 0 || k > n {
            None
        } else if k == n {
            tl.boards.last()
        } else {
            Some(&tl.boards[k as usize])
        }
    }
}

#[inline(always)]
fn shift_xy(b: Bitboard, dx: i32, dy: i32) -> Bitboard {
    let b = match dx {
        1 => shift_east(b),
        -1 => shift_west(b),
        2 => shift_east(shift_east(b)),
        -2 => shift_west(shift_west(b)),
        _ => b,
    };
    match dy {
        1 => b << 8,
        -1 => b >> 8,
        2 => b << 16,
        -2 => b >> 16,
        _ => b,
    }
}

const XY9: [(i32, i32); 9] = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

/// One square step as (mask, shift): the squares that may move, then the bit shift.
type Step = (Bitboard, i32);

const fn step_of(dx: i32, dy: i32) -> Step {
    let m = if dx > 0 { !H_FILE } else if dx < 0 { !A_FILE } else { !0 };
    (m, dx + 8 * dy)
}

/// `XY9` as steps, and their reverses.
const STEP9: [Step; 9] = {
    let mut a = [(0, 0); 9];
    let mut i = 0;
    while i < 9 {
        a[i] = step_of(XY9[i].0, XY9[i].1);
        i += 1;
    }
    a
};
const BACK9: [Step; 9] = {
    let mut a = [(0, 0); 9];
    let mut i = 0;
    while i < 9 {
        a[i] = step_of(-XY9[i].0, -XY9[i].1);
        i += 1;
    }
    a
};

#[inline(always)]
fn step(b: Bitboard, (m, s): Step) -> Bitboard {
    if s >= 0 { (b & m) << s } else { (b & m) >> -s }
}

/// A step `d` squares at once in direction (dx, dy) (dx, dy in -1..=1).
const fn step_n(dx: i32, dy: i32, d: i32) -> Step {
    let mut edge = 0;
    let mut i = 0;
    while i < d {
        edge |= if dx > 0 { H_FILE >> i } else { A_FILE << i };
        i += 1;
    }
    let m = if dx != 0 { !edge } else { !0 };
    (m, d * (dx + 8 * dy))
}

/// `BACK9`'s directions as steps of 1, 2 and 4 squares, for `fill`.
const BACK_FILL: [[Step; 3]; 9] = {
    let mut a = [[(0, 0); 3]; 9];
    let mut i = 0;
    while i < 9 {
        let (dx, dy) = (-XY9[i].0, -XY9[i].1);
        a[i] = [step_n(dx, dy, 1), step_n(dx, dy, 2), step_n(dx, dy, 4)];
        i += 1;
    }
    a
};

/// `b` and the squares up to seven steps from it in one direction (`BACK_FILL`'s).
#[inline(always)]
fn fill(b: Bitboard, st: [Step; 3]) -> Bitboard {
    let b = b | step(b, st[0]);
    let b = b | step(b, st[1]);
    b | step(b, st[2])
}


/// Knight leaps (dx, dy, dt) into the past of the same timeline (dt < 0, turns).
const KN_PAST: [(i32, i32, i32); 8] =
    [(2, 0, -1), (-2, 0, -1), (0, 2, -1), (0, -2, -1), (1, 0, -2), (-1, 0, -2), (0, 1, -2), (0, -1, -2)];

/// Knight leaps that can land on another timeline's latest board: (dl, dt) and the square
/// steps that go with it.
/// (dl, dt, square steps) of a knight leap.
type Leap = (i32, i32, &'static [(i32, i32)]);
const KN_NOW: [Leap; 8] = [
    (1, 0, &[(2, 0), (-2, 0), (0, 2), (0, -2)]),
    (-1, 0, &[(2, 0), (-2, 0), (0, 2), (0, -2)]),
    (2, 0, &[(1, 0), (-1, 0), (0, 1), (0, -1)]),
    (-2, 0, &[(1, 0), (-1, 0), (0, 1), (0, -1)]),
    (1, -2, &[(0, 0)]),
    (-1, -2, &[(0, 0)]),
    (2, -1, &[(0, 0)]),
    (-2, -1, &[(0, 0)]),
];

/// Squares at king distance at most one from `r`.
#[inline(always)]
fn spread1(r: Bitboard) -> Bitboard {
    let h = r | shift_east(r) | shift_west(r);
    h | shift_north(h) | shift_south(h)
}

/// Squares next to enemy royals on line `l`'s past boards where attacker `c` can land:
/// [undefended by other enemy pieces, and of those, also covered by `c`].
/// Landings from other timelines are ignored.
fn past_line(g: &Geo, l: i32, c: bool) -> [i32; 2] {
    let mut past = [0i32; 2];
    // The latest board (`at(l, src_v(end, c))`) and the past boards before it.
    let tl = g.m.timeline(l);
    let Some(b0) = tl.boards.last() else { return past };
    let vs = src_v(tl.end(), c);
    let mine = b0.hostile(!c);
    // The line's past boards and the landing squares next to an enemy royal on them.
    let mut boards: [&Board; 8] = [b0; 8];
    let mut zone = [0u64; 8];
    let mut hits = [0u64; 8];
    let mut n = 0;
    let mut zones = 0;
    while n < 8 {
        let k = vs - 2 * (n as i32 + 1) - tl.start;
        if k < 0 {
            break;
        }
        let b = &tl.boards[k as usize];
        boards[n] = b;
        let r = b.royal() & b.hostile(c);
        zone[n] = spread1(r) & !r & !b.friendly(c);
        zones |= zone[n];
        n += 1;
    }
    if zones == 0 {
        return past;
    }
    let comp = [b0.lrook() & mine, b0.lbishop() & mine, b0.lunicorn() & mine];
    if comp.iter().any(|&x| x != 0) {
        for (j, &(sx, sy)) in XY9.iter().enumerate() {
            let mut pos = comp[(sx != 0) as usize + (sy != 0) as usize];
            // Only pieces on the line back from some zone square can land on one.
            if pos & fill(zones, BACK_FILL[j]) == 0 {
                continue;
            }
            let st = STEP9[j];
            for k in 0..n {
                pos = step(pos, st);
                if pos == 0 {
                    break;
                }
                hits[k] |= pos & zone[k];
                pos &= !boards[k].occupied();
            }
        }
    }
    let kn = b0.lknight() & mine;
    if kn != 0 {
        for &(dx, dy, dt) in &KN_PAST {
            let k = (-dt - 1) as usize;
            if k < n {
                hits[k] |= shift_xy(kn, dx, dy) & zone[k];
            }
        }
    }
    // Squares no other enemy piece defends, and those `c` also covers there.
    for k in 0..n {
        if hits[k] != 0 {
            let weak = hits[k] & !side_attacks(boards[k], !c).attacks_nr;
            if weak != 0 {
                past[0] += weak.count_ones() as i32;
                past[1] += (weak & side_attacks(boards[k], c).attacks).count_ones() as i32;
            }
        }
    }
    past
}

/// Identity of everything `past_line(g, l, c)` reads: `c`'s movers on the latest board and the
/// past boards they reach (so a move by the other color there leaves it unchanged).
fn past_key(g: &Geo, l: i32, c: bool) -> u64 {
    #[inline(always)]
    fn mix(h: u64, x: u64) -> u64 {
        let h = (h ^ x).wrapping_mul(0xbf58476d1ce4e5b9);
        h ^ h >> 31
    }
    let tl = g.m.timeline(l);
    let Some(b0) = tl.boards.last() else { return 0 };
    let mine = b0.hostile(!c);
    let mut k = mix(0x9e3779b97f4a7c15 ^ c as u64, b0.lrook() & mine);
    k = mix(k, b0.lbishop() & mine);
    k = mix(k, b0.lunicorn() & mine);
    k = mix(k, b0.lknight() & mine);
    // Board keys already depend on the line and half-turn, so XOR combines them safely.
    let vs = src_v(tl.end(), c);
    let keys = tl.keys();
    let mut i = vs - 2 - tl.start;
    let last = vs - 16 - tl.start;
    let mut p = 0;
    while i >= 0 && i >= last {
        p ^= keys[i as usize];
        i -= 2;
    }
    mix(k, p)
}

/// Lines whose latest boards' attack maps `sides_with` keeps for `royal_5d` (the terms of
/// further lines are looked up again).
const ATT_LINES: usize = 32;

/// `t` stepped back m + 1 times along each `XY9` direction j (m = 0..3): where a slider
/// stands that reaches `t` in m + 1 steps of j (`royal_5d`'s filter).
#[inline]
fn rays_from(t: Bitboard) -> [[Bitboard; 9]; 3] {
    let mut out = [[t; 9]; 3];
    let mut s = [t; 9];
    for o in out.iter_mut() {
        for (sj, &d) in s.iter_mut().zip(BACK9.iter()).skip(1) {
            *sj = step(*sj, d);
        }
        *o = s;
    }
    out
}

/// 5D danger terms of each side's royals (`si::TRAVEL_PAST` ..= `si::INACTIVE_ROYAL_ATT`).
fn royal_5d(s: &State, sd: &mut Sides, src: &mut impl TermSource, atts: &[[Bitboard; 4]; ATT_LINES]) {
    let (lo, hi) = s.get_lines_range();
    let (amin, amax) = s.get_active_range();
    let (l0_min, l0_max) = s.get_initial_lines_range();
    let (w, h) = s.get_board_size();
    let g = Geo { m: s.multiverse(), lo, hi };
    // Time travel into the past: walk every source line's pieces backwards.
    let mut past = [[0i32; 2]; 2];
    for l in lo..=hi {
        for (ci, pc) in past.iter_mut().enumerate() {
            let c = ci == 1;
            let key = past_key(&g, l, c);
            let p = match src.past_get(key) {
                Some(p) => p,
                None => {
                    let p = past_line(&g, l, c);
                    src.past_put(key, p);
                    p
                }
            };
            pc[0] += p[0];
            pc[1] += p[1];
        }
    }
    for (ci, pc) in past.iter().enumerate() {
        let f = &mut sd.side[1 - ci];
        f[si::TRAVEL_PAST] += pc[0];
        f[si::TRAVEL_BACKED] += pc[1];
    }
    // Latest boards: lines to the enemy royals and landings next to them.
    let mut royals_active = [false; 2];
    let mut royals_any = [false; 2];
    for l2 in lo..=hi {
        let tl2 = g.m.timeline(l2);
        let end2 = tl2.end();
        let b2 = tl2.boards.last().unwrap();
        // Royals of the side under attack from each attacker color.
        let rs = [b2.royal() & b2.hostile(false), b2.royal() & b2.hostile(true)];
        if rs[0] | rs[1] == 0 {
            continue;
        }
        let at4 = match atts.get((l2 - lo) as usize) {
            Some(a) => *a,
            None => {
                let t = src.terms(b2, tl2.keys().last().copied().unwrap_or(0), w, h);
                [t.att[0], t.att[1], t.att_nr[0], t.att_nr[1]]
            }
        };
        if l2 < amin || l2 > amax {
            for ci in 0..2 {
                if rs[ci] != 0 {
                    royals_any[ci] = true;
                    sd.side[1 - ci][si::INACTIVE_ROYAL_ATT] += (rs[ci] & at4[ci]).count_ones() as i32;
                }
            }
            continue;
        }
        // The latest boards of the lines up to three away (by offset + 3) and their last
        // half-turns.
        let (omin, omax) = ((lo - l2).max(-3), (hi - l2).min(3));
        let mut nb: [Option<(i32, &Board)>; 7] = [None; 7];
        for o in omin..=omax {
            if o != 0 {
                let tl = g.m.timeline(l2 + o);
                nb[(o + 3) as usize] = tl.boards.last().map(|b| (tl.end(), b));
            }
        }
        for ci in 0..2 {
            let r = rs[ci];
            if r == 0 {
                continue;
            }
            royals_any[ci] = true;
            royals_active[ci] = true;
            let c = ci == 1;
            let d = 1 - ci;
            let v2 = src_v(end2, c);
            let (att_c, def_nr) = (at4[ci], at4[2 + d]);
            let zone = spread1(r) & !r & !b2.wall();
            let land = zone & !b2.friendly(c);
            let mut sp = 0u64;
            let mut now = [0i32; 2];
            let mut open = [0i32; 3];
            let mut count_landing = |t: Bitboard, sp: &mut Bitboard| {
                *sp |= t;
                let weak = t & !def_nr;
                now[0] += weak.count_ones() as i32;
                now[1] += (weak & att_c).count_ones() as i32;
            };
            // Each line up to three away whose latest board `c` moves from at the right
            // half-turn: its knights' landings, and whether its sliders can reach `land | r` at
            // all (ignoring blockers; the walks below run only in directions where one can).
            let tgt = land | r;
            // Per direction below, the `XY9` steps (bits) to walk.
            let mut walk = [0u16; 4];
            let mut rays = None;
            for o in omin..=omax {
                let Some((end1, b1)) = nb[(o + 3) as usize] else { continue };
                let m = o.abs();
                // Half-turns from `v2` to where `c`'s pieces there move from.
                let dv = src_v(end1, c) - v2;
                let slide = dv == 0 || dv == 2 * m;
                let leap = m <= 2 && (dv == 0 || dv == 6 - 2 * m);
                if !slide && !leap {
                    continue;
                }
                let mine = b1.hostile(!c);
                let rays = rays.get_or_insert_with(|| rays_from(tgt));
                if slide {
                    // Sliders by axis count, from the time / timeline axes on.
                    let st = (dv != 0) as usize;
                    let kinds = [b1.lrook() & mine, b1.lbishop() & mine, b1.lunicorn() & mine, b1.ldragon() & mine];
                    let ray = &rays[m as usize - 1];
                    let mut bits = 0u16;
                    for (j, &(sx, sy)) in XY9.iter().enumerate() {
                        let a = kinds[st + (sx != 0) as usize + (sy != 0) as usize];
                        bits |= ((ray[j] & a != 0) as u16) << j;
                    }
                    // Index into the (sl, st) directions below, where l1 = l2 - m * sl.
                    walk[(o < 0) as usize + 2 * st] |= bits;
                }
                if leap {
                    let kn = b1.lknight() & mine;
                    // `KN_NOW`'s leaps for this line and half-turn: two squares, one square, or
                    // none (`dv != 0`); knights landing on `land` stand among `from`.
                    let orth = |m: usize| rays[m][1] | rays[m][2] | rays[m][3] | rays[m][4];
                    let (from, leaps) = if dv != 0 {
                        (tgt, KN_NOW[4].2)
                    } else if m == 1 {
                        (orth(1), KN_NOW[0].2)
                    } else {
                        (orth(0), KN_NOW[2].2)
                    };
                    if kn & from != 0 {
                        for &(dx, dy) in leaps {
                            let t = shift_xy(kn, dx, dy) & land;
                            if t != 0 {
                                count_landing(t, &mut sp);
                            }
                        }
                    }
                }
            }
            for (di, &(sl, st)) in [(-1i32, 0i32), (1, 0), (-1, -1), (1, -1)].iter().enumerate() {
                if walk[di] == 0 {
                    continue;
                }
                // Boards up to three timelines out from the target in this (timeline, time)
                // direction: blockers and the attacker's movable pieces by axis count.
                let mut occ = [0u64; 3];
                let mut block = [0u64; 3];
                let mut att = [[0u64; 4]; 3];
                let mut n = 0;
                let mut reg = land | r;
                let mut near = 0;
                while n < 3 {
                    let i = n as i32 + 1;
                    let (l1, v1) = (l2 - i * sl, v2 - 2 * i * st);
                    let Some(b1) = g.at(l1, v1) else { break };
                    occ[n] = b1.occupied();
                    block[n] = b1.friendly(!c);
                    reg = spread1(reg);
                    if v1 == src_v(g.end(l1), c) {
                        let mine = b1.hostile(!c);
                        att[n] = [b1.lrook() & mine, b1.lbishop() & mine, b1.lunicorn() & mine, b1.ldragon() & mine];
                        near |= (att[n][0] | att[n][1] | att[n][2] | att[n][3]) & reg;
                    }
                    n += 1;
                }
                if near == 0 {
                    continue;
                }
                let mut any = [0u64; 4];
                for a in &att[..n] {
                    for j in 0..4 {
                        any[j] |= a[j];
                    }
                }
                for (j, &(sx, sy)) in XY9.iter().enumerate() {
                    let axes = (sl != 0) as usize + (st != 0) as usize + (sx != 0) as usize + (sy != 0) as usize;
                    if any[axes - 1] == 0 || walk[di] & 1 << j == 0 {
                        continue;
                    }
                    let (fwd, back) = (STEP9[j], BACK9[j]);
                    // Walk outward from the target towards where an attacker would stand.
                    let mut cand = land;
                    let mut xr = r;
                    for k in 0..n {
                        cand = step(cand, back);
                        xr = step(xr, back);
                        if cand | xr == 0 {
                            break;
                        }
                        let a = att[k][axes - 1];
                        if a != 0 {
                            let hc = cand & a;
                            if hc != 0 {
                                let mut t = hc;
                                for _ in 0..=k {
                                    t = step(t, fwd);
                                }
                                count_landing(t, &mut sp);
                            }
                            let hx = xr & a;
                            if hx != 0 {
                                open[axes.min(3) - 1] += hx.count_ones() as i32;
                                xr &= !hx;
                            }
                        }
                        cand &= !occ[k];
                        xr &= !block[k];
                    }
                }
            }
            let f = &mut sd.side[d];
            f[si::TRAVEL_NOW] += now[0];
            let hot = v2 == end2;
            if hot {
                sd.extra[d][ex::TRAVEL_HOT] += now[0];
            }
            f[si::TRAVEL_BACKED] += now[1];
            f[si::OPEN_ORTH5] += open[0];
            f[si::OPEN_DIAG5] += open[1];
            f[si::OPEN_MULTI5] += open[2];
            let hit = att_c | sp;
            let weak = (zone & !def_nr & hit).count_ones() as i32;
            f[si::WEAK_SQ] += weak;
            let e = &mut sd.extra[d];
            if hot {
                e[ex::WEAK_HOT] += weak;
            }
            e[ex::DMAX5] = e[ex::DMAX5].max(weak + now[0]);
            let home = if d == 0 { 0 } else { h - 1 };
            let created = l2 < l0_min || l2 > l0_max;
            for k in marked_pos(r) {
                if k >> 3 != home {
                    f[si::KING_OFF] += 1;
                    f[si::KING_OFF_NEW] += created as i32;
                }
                let near = king_attack(k);
                let flight = near & !b2.friendly(d == 1) & !hit;
                f[si::LOW_FLIGHT] += (flight.count_ones() <= 1 && (near | pmask(k)) & hit != 0) as i32;
                sd.extra[d][ex::K_FLIGHT] += flight.count_ones().min(3) as i32;
            }
        }
    }
    for ci in 0..2 {
        sd.side[1 - ci][si::EXILED] = (royals_any[ci] && !royals_active[ci]) as i32;
    }
}

pub fn features(s: &State) -> Features {
    features_with(s, true)
}

/// Features; the 5D check scan (`CHECKS_5D`, `SP_CHECKS`) only when `checks`.
pub fn features_with(s: &State, checks: bool) -> Features {
    features_from(&sides(s), s, checks)
}

pub fn features_from(sd: &Sides, s: &State, checks: bool) -> Features {
    let mut f = [0i32; NF];
    let d = |i: usize| sd.side[0][i] - sd.side[1][i];
    for k in 0..10 {
        f[fi::MAT_A + k] = d(si::MAT_A + k);
        f[fi::MAT_I + k] = d(si::MAT_I + k);
    }
    for g in 0..5 {
        f[fi::CENT + g] = d(si::CENT + g);
        f[fi::MOB_N + g] = d(si::MOB + g);
    }
    for k in 0..chess::NG {
        f[fi::CH + k] = sd.chess[0][k] - sd.chess[1][k];
    }
    if sd.chess_on {
        for (j, k) in [0usize, 2, 3, 4, 5].into_iter().enumerate() {
            f[fi::CH_MF + j] = f[fi::MAT_A + k];
        }
    }
    f[fi::PAWN_ADV] = d(si::PAWN_ADV);
    f[fi::PAWN_NEAR] = d(si::PAWN_NEAR);
    f[fi::KING_CENT] = d(si::KING_CENT);
    f[fi::K_HOLES] = d(si::K_HOLES);
    f[fi::K_KNIGHTS] = d(si::K_KNIGHTS);
    f[fi::K_OPEN_ORTH] = d(si::K_OPEN_ORTH);
    f[fi::K_OPEN_DIAG] = d(si::K_OPEN_DIAG);
    f[fi::K_SHIELD] = d(si::K_SHIELD);
    f[fi::K_ZONE_ATT] = d(si::K_ZONE_ATT);
    f[fi::HANGING] = d(si::HANGING);
    f[fi::ROYAL_ATT] = d(si::ROYAL_ATT);
    let slots = d(si::SLOTS);
    let full = 6 * sd.active.max(1);
    f[fi::TL_SLOTS] = slots;
    f[fi::TL_SLOTS_HEAVY] = slots * 8 * sd.heavy.min(full) / full;
    f[fi::TEMPO] = if s.get_present().1 { -1 } else { 1 };
    f[fi::ACTIVE_LINES] = sd.active;
    let stm = s.get_present().1;
    let sign = if stm { -1 } else { 1 };
    if checks {
        let checks = CheckPosition::for_phantom(s).checks(!stm, true);
        f[fi::CHECKS_5D] = sign * checks.len().min(8) as i32;
        f[fi::SP_CHECKS] = sign * checks.iter().filter(|m| m.from.tl() != m.to.tl()).count().min(8) as i32;
    }
    f[fi::MANDATORY] = sign * sd.mandatory;
    let e = |i: usize| sd.extra[0][i] - sd.extra[1][i];
    f[fi::PASSED] = e(ex::PASSED);
    f[fi::DOUBLED] = e(ex::DOUBLED);
    f[fi::ISOLATED] = e(ex::ISOLATED);
    f[fi::KING_PROX] = e(ex::KING_PROX);
    f[fi::UNDEVELOPED] = e(ex::UNDEVELOPED);
    f[fi::KING_PROX_5D] = e(ex::KING_PROX_5D);
    f[fi::QUEEN_PROX] = e(ex::QUEEN_PROX);
    for k in 0..=ex::KN_CHECKS - ex::F7_WEAK {
        f[fi::F7 + k] = e(ex::F7_WEAK + k);
    }
    for k in 0..=ex::K_FLIGHT - ex::ZONE_HOT {
        f[fi::KS + k] = e(ex::ZONE_HOT + k);
    }
    f[fi::TL] = e(ex::TL_LOST);
    f[fi::TL + 1] = e(ex::TO_MOVE);
    f[fi::TL + 2] = sign * sd.extra[stm as usize][ex::ZONE_MAND];
    f[fi::TL + 3] = sign * sd.extra[1 - stm as usize][ex::ZONE_MAND];
    f[fi::DEF] = e(ex::DEF_HOT);
    f[fi::DEF + 1] = e(ex::DEF_BOARD);
    f[fi::DEF + 2] = e(ex::TRAVEL_HOT);
    f[fi::KL] = e(ex::KINGLESS);
    f[fi::KL + 1] = e(ex::KL_SWARM);
    for k in 0..=si::INACTIVE_ROYAL_ATT - si::TRAVEL_PAST {
        f[fi::DANGER_5D + k] = d(si::TRAVEL_PAST + k);
    }
    let opp = sd.side[1 - stm as usize];
    f[fi::TRAVEL_STM] = sign * (opp[si::TRAVEL_PAST] + opp[si::TRAVEL_NOW]);
    let sl = [sd.side[0][si::SLOTS], sd.side[1][si::SLOTS]];
    let dg = [royal_danger(&sd.side[0]), royal_danger(&sd.side[1])];
    f[fi::TL_SLOTS_THREAT] = sl[0] * dg[1] - sl[1] * dg[0];
    f[fi::TL_SLOTS_STM] = sign * sl[stm as usize];
    f
}

const DANGER_CAP: i32 = 6;

/// How much a side's royals are under attack (0..DANGER_CAP): attacked, travel landings next
/// to them, weak squares, few flight squares, off the home rank.
#[inline]
fn royal_danger(f: &[i32; si::COUNT]) -> i32 {
    (f[si::ROYAL_ATT] + f[si::TRAVEL_PAST] + f[si::TRAVEL_NOW] + f[si::WEAK_SQ] + f[si::LOW_FLIGHT] + f[si::KING_OFF]).min(DANGER_CAP)
}

/// Move the standard-chess terms (`fi::CH` ..) out of `f` into the returned vector (with the
/// number of active timelines, for `score_chess`): the search adds their score after the eval
/// net's correction, which never saw them.
pub fn split_chess(f: &mut Features) -> Features {
    let mut s = [0i32; NF];
    for i in fi::CH..fi::END {
        s[i] = std::mem::take(&mut f[i]);
    }
    s[fi::ACTIVE_LINES] = f[fi::ACTIVE_LINES];
    s
}

/// Weights from (feature name, value) pairs; unnamed features get zero.
pub fn weights_by_name(pairs: &[(&str, f32)]) -> Weights {
    let mut w = [0f32; NF];
    for (n, v) in pairs {
        if let Some(i) = FEATURE_NAMES.iter().position(|x| x == n) {
            w[i] = *v;
        }
    }
    w
}

/// Evaluation in centipawns from the side to move's perspective.
pub fn evaluate(s: &State, w: &Weights) -> i32 {
    let mut f = features_with(s, needs_checks(w));
    if !CHESS_IN_NET {
        let _ = split_chess(&mut f);
    }
    score(&f, w, s.get_present().1)
}

/// Whether the weights use the 5D check scan.
#[inline]
pub fn needs_checks(w: &Weights) -> bool {
    w[fi::CHECKS_5D] != 0.0 || w[fi::SP_CHECKS] != 0.0
}

/// Weighted sum of the features, white's view: the chess terms are faded with the number of
/// active timelines.
#[inline]
pub fn linear(f: &Features, w: &Weights) -> f32 {
    let mut acc = 0f32;
    for i in 0..fi::CH {
        acc += w[i] * f[i] as f32;
    }
    acc + chess_linear(f, w)
}

/// The faded chess part of `linear`.
#[inline]
pub fn chess_linear(f: &Features, w: &Weights) -> f32 {
    let mut ch = 0f32;
    for i in fi::CH..fi::FADE {
        ch += w[i] * f[i] as f32;
    }
    ch * w[fi::FADE + (f[fi::ACTIVE_LINES].clamp(1, 8) - 1) as usize]
}

/// Weighted sum of features, from the side to move's view.
#[inline]
pub fn score(f: &Features, w: &Weights, black_to_move: bool) -> i32 {
    let white = linear(f, w).round() as i32;
    if black_to_move { -white } else { white }
}

/// `score` of a vector from `split_chess`: only its chess terms.
#[inline]
pub fn score_chess(f: &Features, w: &Weights, black_to_move: bool) -> i32 {
    let white = chess_linear(f, w).round() as i32;
    if black_to_move { -white } else { white }
}

#[cfg(test)]
mod light_tests {
    use super::*;

    /// `sides_light`'s counts are those of `sides`, on up to 15 timelines, with kingless boards and
    /// a cache used before; the rest are zero.
    #[test]
    fn sides_light_matches_sides() {
        let mut cache = TermCache::default();
        let lines = include_str!("../../data/bench_timeline.g").lines().chain(include_str!("../../data/bench.g").lines());
        let mut checked = 0;
        for line in lines.filter(|l| l.starts_with("G ")) {
            let Ok(s) = crate::core::perft::parse_g_line(line) else { continue };
            let full = sides(&s);
            for _ in 0..2 {
                let light = sides_light(&s, &mut cache);
                assert_eq!((light.heavy, light.active, light.inactive, light.mandatory), (full.heavy, full.active, full.inactive, full.mandatory), "{}", line);
                for c in 0..2 {
                    for i in 0..si::COUNT {
                        let read = i < si::K_HOLES || (si::MOB..si::HANGING).contains(&i) || i == si::EXILED;
                        assert_eq!(light.side[c][i], if read { full.side[c][i] } else { 0 }, "side {} {}: {}", c, i, line);
                    }
                    for i in 0..ex::COUNT {
                        let read = LIGHT_EXTRA.contains(&i) || i == ex::TL_LOST || i == ex::TO_MOVE;
                        assert_eq!(light.extra[c][i], if read { full.extra[c][i] } else { 0 }, "extra {} {}: {}", c, i, line);
                    }
                }
            }
            checked += 1;
        }
        assert!(checked > 20);
    }
}

#[cfg(test)]
mod royal_tests {
    use super::*;
    use crate::core::hypercuboid::HcInfo;

    /// `past_line` as it was before its fast paths.
    fn past_line_ref(g: &Geo, l: i32, c: bool) -> [i32; 2] {
        let mut past = [0i32; 2];
        let vs = src_v(g.end(l), c);
        let Some(b0) = g.at(l, vs) else { return past };
        let mine = b0.hostile(!c);
        // The line's past boards and the landing squares next to an enemy royal on them.
        let mut boards: [&Board; 8] = [b0; 8];
        let mut zone = [0u64; 8];
        let mut hits = [0u64; 8];
        let mut n = 0;
        while n < 8 {
            let Some(b) = g.at(l, vs - 2 * (n as i32 + 1)) else { break };
            boards[n] = b;
            let r = b.royal() & b.hostile(c);
            zone[n] = spread1(r) & !r & !b.friendly(c);
            n += 1;
        }
        let comp = [b0.lrook() & mine, b0.lbishop() & mine, b0.lunicorn() & mine];
        if comp.iter().any(|&x| x != 0) {
            for (j, &(sx, sy)) in XY9.iter().enumerate() {
                let mut pos = comp[(sx != 0) as usize + (sy != 0) as usize];
                let st = STEP9[j];
                for k in 0..n {
                    pos = step(pos, st);
                    if pos == 0 {
                        break;
                    }
                    hits[k] |= pos & zone[k];
                    pos &= !boards[k].occupied();
                }
            }
        }
        let kn = b0.lknight() & mine;
        if kn != 0 {
            for &(dx, dy, dt) in &KN_PAST {
                let k = (-dt - 1) as usize;
                if k < n {
                    hits[k] |= shift_xy(kn, dx, dy) & zone[k];
                }
            }
        }
        // Squares no other enemy piece defends, and those `c` also covers there.
        for k in 0..n {
            if hits[k] != 0 {
                let weak = hits[k] & !side_attacks(boards[k], !c).attacks_nr;
                if weak != 0 {
                    past[0] += weak.count_ones() as i32;
                    past[1] += (weak & side_attacks(boards[k], c).attacks).count_ones() as i32;
                }
            }
        }
        past
    }

    /// The past-travel memo `royal_5d` had before (per color), for timing the reference.
    struct OldPast(Vec<(u64, [i32; 2])>);

    impl OldPast {
        fn new() -> OldPast {
            OldPast(vec![(0, [0; 2]); 1 << 14])
        }
    }

    /// `past_key` as it was (one color).
    fn past_key_ref(g: &Geo, l: i32, c: bool) -> u64 {
        let tl = g.m.timeline(l);
        let end = g.end(l);
        let vs = src_v(end, c);
        let mut k = 0;
        for &x in &tl.keys()[((vs - 16 - tl.start).max(0)) as usize..] {
            k ^= x;
        }
        k ^= ((vs as u64) << 1 | c as u64).wrapping_mul(0xd6e8feb86659fd93);
        k ^ k >> 29
    }

    /// `royal_5d` as it was before its fast paths: the reference the tests compare against
    /// (with the old past memo when `old` is given).
    fn royal_5d_ref(
        s: &State,
        sd: &mut Sides,
        src: &mut impl TermSource,
        atts: &[[Bitboard; 4]; ATT_LINES],
        mut old: Option<&mut OldPast>,
    ) {
        let (lo, hi) = s.get_lines_range();
        let (amin, amax) = s.get_active_range();
        let (l0_min, l0_max) = s.get_initial_lines_range();
        let (w, h) = s.get_board_size();
        let g = Geo { m: s.multiverse(), lo, hi };
        for ci in 0..2 {
            let c = ci == 1;
            let d = 1 - ci;
            // Time travel into the past: walk every source line's pieces backwards.
            let mut past = [0i32; 2];
            for l in lo..=hi {
                let p = match old.as_deref_mut() {
                    Some(o) => {
                        let key = past_key_ref(&g, l, c);
                        let e = &mut o.0[(key >> 50) as usize];
                        if e.0 == key && key != 0 {
                            e.1
                        } else {
                            let p = past_line_ref(&g, l, c);
                            *e = (key, p);
                            p
                        }
                    }
                    None => past_line_ref(&g, l, c),
                };
                past[0] += p[0];
                past[1] += p[1];
            }
            let f = &mut sd.side[d];
            f[si::TRAVEL_PAST] += past[0];
            f[si::TRAVEL_BACKED] += past[1];
            // Latest boards: lines to the enemy royals and landings next to them.
            let mut royals_active = false;
            let mut royals_any = false;
            for l2 in lo..=hi {
                let v2 = src_v(g.end(l2), c);
                let b2 = g.at(l2, v2).unwrap();
                let r = b2.royal() & b2.hostile(c);
                if r == 0 {
                    continue;
                }
                royals_any = true;
                let (att_c, def_nr) = match atts.get((l2 - lo) as usize) {
                    Some(a) => (a[ci], a[2 + d]),
                    None => {
                        let t = src.terms(b2, g.m.timeline(l2).keys().last().copied().unwrap_or(0), w, h);
                        (t.att[ci], t.att_nr[d])
                    }
                };
                if l2 < amin || l2 > amax {
                    sd.side[d][si::INACTIVE_ROYAL_ATT] += (r & att_c).count_ones() as i32;
                    continue;
                }
                royals_active = true;
                let zone = spread1(r) & !r & !b2.wall();
                let land = zone & !b2.friendly(c);
                let mut sp = 0u64;
                let mut now = [0i32; 2];
                let mut open = [0i32; 3];
                let mut count_landing = |t: Bitboard, sp: &mut Bitboard| {
                    *sp |= t;
                    let weak = t & !def_nr;
                    now[0] += weak.count_ones() as i32;
                    now[1] += (weak & att_c).count_ones() as i32;
                };
                for &(sl, st) in &[(-1i32, 0i32), (1, 0), (-1, -1), (1, -1)] {
                    // Boards up to three timelines out from the target in this (timeline, time)
                    // direction: blockers and the attacker's movable pieces by axis count.
                    let mut occ = [0u64; 3];
                    let mut block = [0u64; 3];
                    let mut att = [[0u64; 4]; 3];
                    let mut n = 0;
                    let mut reg = land | r;
                    let mut near = 0;
                    while n < 3 {
                        let i = n as i32 + 1;
                        let (l1, v1) = (l2 - i * sl, v2 - 2 * i * st);
                        let Some(b1) = g.at(l1, v1) else { break };
                        occ[n] = b1.occupied();
                        block[n] = b1.friendly(!c);
                        reg = spread1(reg);
                        if v1 == src_v(g.end(l1), c) {
                            let mine = b1.hostile(!c);
                            att[n] = [b1.lrook() & mine, b1.lbishop() & mine, b1.lunicorn() & mine, b1.ldragon() & mine];
                            near |= (att[n][0] | att[n][1] | att[n][2] | att[n][3]) & reg;
                        }
                        n += 1;
                    }
                    if near == 0 {
                        continue;
                    }
                    let mut any = [0u64; 4];
                    for a in &att[..n] {
                        for j in 0..4 {
                            any[j] |= a[j];
                        }
                    }
                    for (j, &(sx, sy)) in XY9.iter().enumerate() {
                        let axes = (sl != 0) as usize + (st != 0) as usize + (sx != 0) as usize + (sy != 0) as usize;
                        if any[axes - 1] == 0 {
                            continue;
                        }
                        let (fwd, back) = (STEP9[j], BACK9[j]);
                        // Walk outward from the target towards where an attacker would stand.
                        let mut cand = land;
                        let mut xr = r;
                        for k in 0..n {
                            cand = step(cand, back);
                            xr = step(xr, back);
                            if cand | xr == 0 {
                                break;
                            }
                            let a = att[k][axes - 1];
                            if a != 0 {
                                let hc = cand & a;
                                if hc != 0 {
                                    let mut t = hc;
                                    for _ in 0..=k {
                                        t = step(t, fwd);
                                    }
                                    count_landing(t, &mut sp);
                                }
                                let hx = xr & a;
                                if hx != 0 {
                                    open[axes.min(3) - 1] += hx.count_ones() as i32;
                                    xr &= !hx;
                                }
                            }
                            cand &= !occ[k];
                            xr &= !block[k];
                        }
                    }
                }
                for &(dl, dt, leaps) in &KN_NOW {
                    let (l1, v1) = (l2 - dl, v2 - 2 * dt);
                    let Some(b1) = g.at(l1, v1) else { continue };
                    if v1 != src_v(g.end(l1), c) {
                        continue;
                    }
                    let kn = b1.lknight() & b1.hostile(!c);
                    if kn == 0 {
                        continue;
                    }
                    for &(dx, dy) in leaps {
                        let t = shift_xy(kn, dx, dy) & land;
                        if t != 0 {
                            count_landing(t, &mut sp);
                        }
                    }
                }
                let f = &mut sd.side[d];
                f[si::TRAVEL_NOW] += now[0];
                if src_v(g.end(l2), c) == g.end(l2) {
                    sd.extra[d][ex::TRAVEL_HOT] += now[0];
                }
                f[si::TRAVEL_BACKED] += now[1];
                f[si::OPEN_ORTH5] += open[0];
                f[si::OPEN_DIAG5] += open[1];
                f[si::OPEN_MULTI5] += open[2];
                let hit = att_c | sp;
                let weak = (zone & !def_nr & hit).count_ones() as i32;
                f[si::WEAK_SQ] += weak;
                let e = &mut sd.extra[d];
                if src_v(g.end(l2), c) == g.end(l2) {
                    e[ex::WEAK_HOT] += weak;
                }
                e[ex::DMAX5] = e[ex::DMAX5].max(weak + now[0]);
                let home = if d == 0 { 0 } else { h - 1 };
                let created = l2 < l0_min || l2 > l0_max;
                for k in marked_pos(r) {
                    if k >> 3 != home {
                        f[si::KING_OFF] += 1;
                        f[si::KING_OFF_NEW] += created as i32;
                    }
                    let near = king_attack(k);
                    let flight = near & !b2.friendly(d == 1) & !hit;
                    f[si::LOW_FLIGHT] += (flight.count_ones() <= 1 && (near | pmask(k)) & hit != 0) as i32;
                    sd.extra[d][ex::K_FLIGHT] += flight.count_ones().min(3) as i32;
                }
            }
            sd.side[d][si::EXILED] = (royals_any && !royals_active) as i32;
        }
    }

    /// Positions to compare on: a sample of `games/allpos.g` (when present), each with its
    /// null-move position and, on at most two timelines (where actions are quick to list),
    /// some of its children (as the search evaluates them).
    fn positions(step: usize, kids: usize) -> Vec<State> {
        let Ok(text) = std::fs::read_to_string("games/allpos.g") else { return Vec::new() };
        let mut out = Vec::new();
        for line in text.lines().filter(|l| l.starts_with("G ")).step_by(step) {
            let Ok(s) = crate::core::perft::parse_g_line(line) else { continue };
            if kids > 0 {
                let (lo, hi) = s.get_lines_range();
                if hi - lo < 2 {
                    let (w, ss) = HcInfo::build_hc(&s);
                    for mv in w.search(&s, ss).take(kids) {
                        let mut t = s.clone();
                        for (i, &m) in mv.iter().enumerate() {
                            t.apply_promo::<true>(m, mv.promo(i));
                        }
                        t.submit::<true>();
                        out.push(t);
                    }
                }
                let mut t = s.clone();
                t.make_null();
                out.push(t);
            }
            out.push(s);
        }
        out
    }

    fn atts_of(s: &State, src: &mut impl TermSource) -> [[Bitboard; 4]; ATT_LINES] {
        let (l_min, l_max) = s.get_lines_range();
        let (w, h) = s.get_board_size();
        let mut atts = [[0u64; 4]; ATT_LINES];
        for l in l_min..=l_max {
            let (t, c) = s.get_timeline_end(l);
            let bt = src.terms(s.board(l, t, c), s.multiverse().key_of(l, t, c), w, h);
            if let Some(a) = atts.get_mut((l - l_min) as usize) {
                *a = [bt.att[0], bt.att[1], bt.att_nr[0], bt.att_nr[1]];
            }
        }
        atts
    }

    fn zero() -> Sides {
        Sides { side: [[0; si::COUNT]; 2], heavy: 0, active: 0, inactive: 0, mandatory: 0, extra: [[0; ex::COUNT]; 2], chess: [[0; chess::NG]; 2], chess_on: false }
    }

    #[test]
    fn royal_5d_matches_reference() {
        let ps = positions(2, 8);
        if ps.is_empty() {
            eprintln!("games/allpos.g not found: skipped");
            return;
        }
        let mut cache = TermCache::default();
        let mut cache_ref = TermCache::default();
        let mut old = OldPast::new();
        let mut nonzero = [0usize; si::INACTIVE_ROYAL_ATT - si::TRAVEL_PAST + 1];
        for (i, s) in ps.iter().enumerate() {
            let atts = atts_of(s, &mut cache);
            let (mut a, mut b, mut c) = (zero(), zero(), zero());
            royal_5d(s, &mut a, &mut cache, &atts);
            royal_5d_ref(s, &mut b, &mut cache_ref, &atts, None);
            royal_5d(s, &mut c, &mut Direct(BoardTerms::ZERO), &atts);
            assert!(a.side == b.side && a.extra == b.extra && b.side == c.side && b.extra == c.extra, "position {i}");
            let mut e = zero();
            royal_5d_ref(s, &mut e, &mut cache_ref, &atts, Some(&mut old));
            assert!(e.side == b.side && e.extra == b.extra, "position {i}");
            for (k, n) in nonzero.iter_mut().enumerate() {
                *n += (b.side[0][si::TRAVEL_PAST + k] | b.side[1][si::TRAVEL_PAST + k] != 0) as usize;
            }
        }
        // How many positions exercise each term (`si::TRAVEL_PAST` ..= `si::INACTIVE_ROYAL_ATT`).
        eprintln!("{} positions agree; nonzero per term: {:?}", ps.len(), nonzero);
    }

    /// `cargo test --release royal_5d_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn royal_5d_speed() {
        let ps = positions(2, 0);
        let mut cache = TermCache::default();
        let mut old = OldPast::new();
        let atts: Vec<_> = ps.iter().map(|s| atts_of(s, &mut cache)).collect();
        let lines = |s: &State| {
            let (lo, hi) = s.get_lines_range();
            (hi - lo + 1) as usize
        };
        // Modes: 0/1 reference/new with the past cache warm, 2/3 without it.
        let modes: Vec<usize> = std::env::var("ROYAL_MODES")
            .unwrap_or("0,1,2,3".into())
            .split(',')
            .map(|x| x.trim().parse().unwrap())
            .collect();
        // Line counts in a search (abbench, bench_ab.g) per bucket 1..=8.
        let weight = [364.0, 114.0, 30.0, 46.0, 1.0, 122.0, 10.0, 1.5];
        let mut wsum = vec![0f64; modes.len()];
        for bucket in [1usize, 2, 3, 4, 5, 6, 7, 8] {
            let idx: Vec<usize> = (0..ps.len()).filter(|&i| lines(&ps[i]).min(8) == bucket).collect();
            if idx.is_empty() {
                continue;
            }
            let mut best = vec![f64::MAX; modes.len()];
            for _round in 0..5 {
                for (mi, &which) in modes.iter().enumerate() {
                    // Each position several times in a row: in search the state is in cache.
                    let reps: usize = std::env::var("ROYAL_REPS").ok().and_then(|x| x.parse().ok()).unwrap_or(8);
                    let mut sink = 0i64;
                    let t = std::time::Instant::now();
                    for &i in &idx {
                        for _ in 0..reps {
                            let mut sd = zero();
                            match which {
                                0 => royal_5d_ref(&ps[i], &mut sd, &mut cache, &atts[i], Some(&mut old)),
                                2 => royal_5d_ref(&ps[i], &mut sd, &mut Direct(BoardTerms::ZERO), &atts[i], None),
                                3 => royal_5d(&ps[i], &mut sd, &mut Direct(BoardTerms::ZERO), &atts[i]),
                                _ => royal_5d(&ps[i], &mut sd, &mut cache, &atts[i]),
                            }
                            sink += sd.side[0][si::WEAK_SQ] as i64;
                        }
                    }
                    best[mi] = best[mi].min(t.elapsed().as_nanos() as f64 / (reps * idx.len()) as f64);
                    std::hint::black_box(sink);
                }
            }
            for mi in 0..modes.len() {
                wsum[mi] += weight[bucket - 1] * best[mi];
            }
            eprintln!("lines {bucket}: {:>6} pos | {:?}", idx.len(), best.iter().map(|x| *x as i32).collect::<Vec<_>>());
        }
        let wt: f64 = weight.iter().sum();
        eprintln!("search-weighted  | {:?} (modes {:?})", wsum.iter().map(|x| (x / wt) as i32).collect::<Vec<_>>(), modes);
    }
}
