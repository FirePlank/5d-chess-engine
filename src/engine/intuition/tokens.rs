//! The intuition network's input: one token per piece of every timeline's last board, one per
//! square that changed on each of the `PAST` boards before it, and a position token; and the
//! features of each board move scored (its piece's token, the destination square and board).
//!
//! Everything is seen from the side to move: ranks are mirrored and timelines negated for
//! Black, so the mover always plays up the board and on the positive timelines it creates.

use crate::core::action::FullMove;
use crate::core::bitboard::{marked_pos, pmask};
use crate::core::board::Board;
use crate::core::multiverse::tc_to_v;
use crate::core::piece::*;
use crate::core::state::State;

/// Fields of a token: piece, unmoved flag, file, rank, timeline, time, board role.
pub const TOKEN_FIELDS: usize = 7;
/// Size of each field's vocabulary.
pub const FIELD_SIZES: [usize; TOKEN_FIELDS] = [27, 2, 8, 8, 21, 20, 6];
/// Half-turns before each timeline's last board whose changes are tokens.
pub const PAST: i32 = 4;

/// `PAST`, or INT_PAST for experiments (training exports with more history).
fn past() -> i32 {
    static P: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *P.get_or_init(|| std::env::var("INT_PAST").ok().and_then(|v| v.parse().ok()).unwrap_or(PAST))
}
pub const MAX_TOKENS: usize = 384;
/// Piece code of the position token.
pub const CLS: u8 = 26;
/// Piece code of a wall or an unknown piece.
pub const OTHER: u8 = 25;
/// Fields of a move: from token, destination token (`NO_TOKEN`: none), then file, rank,
/// timeline, time, piece there and board role of the destination.
pub const MOVE_FIELDS: usize = 6;
pub const NO_TOKEN: u16 = u16::MAX;

/// Board roles: the mover's boards it must move on, may move on, the opponent's boards, the
/// last boards of inactive timelines, earlier boards (changes only), and the position token.
pub const ROLE_MUST: u8 = 0;
pub const ROLE_MAY: u8 = 1;
pub const ROLE_THEIRS: u8 = 2;
pub const ROLE_INACTIVE: u8 = 3;
pub const ROLE_PAST: u8 = 4;
pub const ROLE_CLS: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveFeat {
    pub from: u16,
    pub dest: u16,
    pub f: [u8; MOVE_FIELDS],
}

#[derive(Clone, Debug, Default)]
pub struct Encoded {
    pub tokens: Vec<[u8; TOKEN_FIELDS]>,
    pub moves: Vec<MoveFeat>,
    /// Moves (by index into the input) that got no features: their piece's token was cut.
    pub dropped: Vec<usize>,
}

fn kind_index(p: Piece) -> u8 {
    match to_white(piece_name(p)) {
        PAWN_W => 0,
        KNIGHT_W => 1,
        BISHOP_W => 2,
        ROOK_W => 3,
        QUEEN_W => 4,
        KING_W => 5,
        UNICORN_W => 6,
        DRAGON_W => 7,
        BRAWN_W => 8,
        PRINCESS_W => 9,
        ROYAL_QUEEN_W => 10,
        COMMON_KING_W => 11,
        _ => 12,
    }
}

struct View {
    black: bool,
    present_v: i32,
}

impl View {
    /// Piece code: 0 empty, 1 + 2 * kind + (1 if the opponent's), `OTHER` a wall.
    fn piece(&self, b: &Board, sq: i32) -> (u8, u8) {
        let p = b.get_piece(sq);
        if p == NO_PIECE {
            return (0, 0);
        }
        if p == WALL_PIECE {
            return (OTHER, 0);
        }
        let k = kind_index(p);
        if k == 12 {
            return (OTHER, 0);
        }
        let theirs = piece_color(p) != self.black;
        let unmoved = (b.umove() & pmask(sq) != 0) as u8;
        (1 + 2 * k + theirs as u8, unmoved)
    }
    fn file(&self, sq: i32) -> u8 {
        (sq & 7) as u8
    }
    fn rank(&self, sq: i32) -> u8 {
        let y = sq >> 3;
        (if self.black { 7 - y } else { y }) as u8
    }
    fn line(&self, l: i32) -> u8 {
        ((if self.black { -l } else { l }).clamp(-10, 10) + 10) as u8
    }
    fn time(&self, t: i32, c: bool) -> u8 {
        ((tc_to_v(t, c) - self.present_v).clamp(-15, 4) + 15) as u8
    }
}

/// Tokens of `s` and the features of `moves` (board moves of the side to move).
pub fn encode(s: &State, moves: &[FullMove]) -> Encoded {
    let (present, player) = s.get_present();
    let view = View { black: player, present_v: tc_to_v(present, player) };
    let m = s.multiverse();
    let (l_min, l_max) = s.get_lines_range();
    let (a_min, a_max) = s.get_active_range();
    let mut enc = Encoded::default();
    let ntl = (l_max - l_min + 1).clamp(0, 20) as u8;
    enc.tokens.push([CLS, 0, 0, 0, ntl, ((a_max - a_min + 1).clamp(0, 19)) as u8, ROLE_CLS]);
    // Lines in order: active ones by distance from line 0, then inactive ones.
    let mut lines: Vec<i32> = (l_min..=l_max).collect();
    lines.sort_by_key(|&l| (!(a_min..=a_max).contains(&l), l.abs(), l));
    let role_of = |l: i32| -> u8 {
        let (t, c) = s.get_timeline_end(l);
        if !(a_min..=a_max).contains(&l) {
            ROLE_INACTIVE
        } else if c != player {
            ROLE_THEIRS
        } else if (t, c) == (present, player) {
            ROLE_MUST
        } else {
            ROLE_MAY
        }
    };
    // Token of each square of each line's last board: (line, sq) -> index.
    let mut last_tok: std::collections::HashMap<(i32, i32), u16> = std::collections::HashMap::new();
    for &l in &lines {
        let (t, c) = s.get_timeline_end(l);
        let b = m.board(l, t, c);
        let role = role_of(l);
        for sq in marked_pos(b.occupied()) {
            if enc.tokens.len() >= MAX_TOKENS {
                break;
            }
            let (p, u) = view.piece(b, sq);
            last_tok.insert((l, sq), enc.tokens.len() as u16);
            enc.tokens.push([p, u, view.file(sq), view.rank(sq), view.line(l), view.time(t, c), role]);
        }
    }
    // Earlier boards, most recent first: the squares that differ from the board after them.
    for back in 1..=past() {
        for &l in &lines {
            let end_v = tc_to_v(s.get_timeline_end(l).0, s.get_timeline_end(l).1);
            let v = end_v - back;
            let (t, c) = (v >> 1, v & 1 != 0);
            let (Some(b), Some(after)) = (m.get_board_ptr(l, t, c), m.get_board_ptr(l, (v + 1) >> 1, (v + 1) & 1 != 0)) else { continue };
            let diff = b.raw_bbs().iter().zip(after.raw_bbs().iter()).fold(0u64, |d, (x, y)| d | (x ^ y));
            for sq in marked_pos(diff) {
                if enc.tokens.len() >= MAX_TOKENS {
                    break;
                }
                let (p, u) = view.piece(b, sq);
                enc.tokens.push([p, u, view.file(sq), view.rank(sq), view.line(l), view.time(t, c), ROLE_PAST]);
            }
        }
    }
    for (i, mv) in moves.iter().enumerate() {
        let (f, to) = (mv.from, mv.to);
        let Some(&from) = last_tok.get(&(f.l(), f.xy())) else {
            enc.dropped.push(i);
            continue;
        };
        let (tl, tt) = (to.l(), to.t());
        let end = s.get_timeline_end(tl);
        // Same color as the mover's board: the destination board is (tt, player) of line tl.
        let on_last = end == (tt, player);
        let dest_board = m.get_board_ptr(tl, tt, player);
        let (p, _) = dest_board.map_or((0, 0), |b| view.piece(b, to.xy()));
        let dest = if on_last { last_tok.get(&(tl, to.xy())).copied().unwrap_or(NO_TOKEN) } else { NO_TOKEN };
        let role = if on_last { role_of(tl) } else { ROLE_PAST };
        enc.moves.push(MoveFeat { from, dest, f: [view.file(to.xy()), view.rank(to.xy()), view.line(tl), view.time(tt, player), p, role] });
    }
    enc
}
