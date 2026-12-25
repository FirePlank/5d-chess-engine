//! A board NNUE that gives the whole static evaluation (`docs/design/nnue_plan.md`, first model).
//!
//! Every timeline's latest board is encoded alone by a shared network: its pieces as sparse
//! features (kind x own/enemy x square, from one colour's view) summed into an accumulator, seen
//! from both colours, then compressed to a small board embedding. The embeddings are summed per
//! board role (must play, may play, opponent's, inactive) and a small head reads those sums, the
//! role counts and dense "bridge" inputs: the handcrafted evaluation's per-side counts
//! (`hce::Sides`, unweighted), which carry what history does to travel and royal danger until a
//! learned relation channel replaces them. The HCE score itself is not an input.
//!
//! Inference is integer and exact, so any evaluation order (SIMD or not, Rust or the trainer's
//! reference in scripts/nnue/train.py) gives the same score. Accumulators are i16 (`Model::
//! from_bytes` proves they cannot overflow), activations u8 in [0, 127] standing for [0, 1],
//! weights after the first layer i8 at scale 64. Boards are cached by contents with both views'
//! accumulators; a board missing from the cache is updated from its predecessor on the same
//! timeline (a move changes a few squares) when that one is cached.

use super::hce::{self, Sides};
use crate::core::bitboard::*;
use crate::core::board::Board;
use crate::core::multiverse::MoveList;
use crate::core::piece::*;
use crate::core::state::State;
use crate::core::vec4::Vec4;

/// Piece kinds with their own features (white-normalized `Piece`s, in index order).
const KINDS: [Piece; 12] = [KING_W, QUEEN_W, BISHOP_W, KNIGHT_W, ROOK_W, PAWN_W, UNICORN_W, DRAGON_W, BRAWN_W, PRINCESS_W, ROYAL_QUEEN_W, COMMON_KING_W];
/// Kinds whose unmoved flag (castling, double steps) is a feature of its own.
const UNMOVED: [Piece; 4] = [KING_W, ROOK_W, PAWN_W, BRAWN_W];
/// Board features: (kind, own/enemy, square), then (unmoved kind, own/enemy, square).
pub const NB: usize = KINDS.len() * 2 * 64 + UNMOVED.len() * 2 * 64;
/// Attack features: every piece a piece attacks or defends on its own board, as (attacker kind,
/// own/enemy, target kind, own/enemy, target square). The kinds are king, queen, bishop, knight,
/// rook and pawn, with the rare ones as the closest of these; unicorns and dragons, which attack
/// nothing on their own board, are left out (`Attacks`).
pub const NA: usize = 6 * 2 * 6 * 2 * 64;
/// Mobility features, stored after the attacks: every piece but pawns by how many squares it can go
/// to on its own board, as (kind, own/enemy, class of that count, square).
pub const NM: usize = 5 * 2 * 8 * 64;
/// The class of a number of squares: 0, 1, 2, 3-4, 5-6, 7-9, 10-13, 14 or more.
const MOBILITY: [u8; 28] = [0, 1, 2, 3, 3, 4, 4, 5, 5, 5, 6, 6, 6, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7];
/// Safety features, stored after those: every piece by its cheapest attacker (none, pawn, bishop or
/// knight, rook, queen, king) and its defence (none, by a piece, by a pawn) on its own board, as
/// (kind, own/enemy, attacker * 3 + defence, square).
pub const NS: usize = 6 * 2 * 18 * 64;
/// Check features, stored after those: every square a queen, bishop, knight or rook can go to and
/// check an enemy royal from, on its own board, as (kind, own/enemy, safe from capture, square).
pub const NC: usize = 4 * 2 * 2 * 64;
/// All rows of the attack table.
const NROWS: usize = NA + NM + NS + NC;
/// Board roles, the order of the pooled sums: the side to move's boards on the present (it
/// must play them), its other playable boards, the opponent's latest boards, inactive lines;
/// then the active lines' past boards, one or two half-turns back and three or four (where
/// time travel lands).
pub const ROLES: usize = 6;
pub const ROLE_MANDATORY: u8 = 0;
pub const ROLE_OPTIONAL: u8 = 1;
pub const ROLE_OPPONENT: u8 = 2;
pub const ROLE_INACTIVE: u8 = 3;
pub const ROLE_PAST_NEAR: u8 = 4;
pub const ROLE_PAST_FAR: u8 = 5;
/// Half-turns back the past boards go.
const PAST_BACK: i32 = 4;
/// The boards before a timeline's last one from which the last one's pieces check (`Walk`): 7 steps
/// back, the first of them from the last board.
const WALK_BACK: usize = 12;
/// Dense bridge inputs: both sides' `hce::Sides` counts (side to move first), then active and
/// inactive timelines, heavy pieces and mandatory boards.
pub const ND: usize = 2 * hce::si::COUNT + 2 * hce::ex::COUNT + 4;
/// Most features of one board from one view (64 squares, each a piece and an unmoved flag).
pub const MAX_BOARD_FEATURES: usize = 128;
/// Layer widths: accumulator (per view), board embedding, head.
pub const ACC: usize = 128;
pub const EMB: usize = 32;
pub const HIDDEN: usize = 32;
/// Cross checks (`cross_checks`): per role of an active timeline's latest board and side (own, enemy),
/// the landings that check a royal of another board where the piece can be captured, those where it
/// cannot, and the pieces that attack one already.
pub const NX: usize = 3 * 2 * 3;
/// Head inputs: pooled embeddings per role, role counts, dense inputs, cross checks (each count,
/// then whether there is any).
const INPUTS: usize = ROLES * EMB + ROLES + ND + 2 * NX;
/// Activation of 1.0, and the weight scale after the first layer (a shift of `SHIFT`).
pub const ONE: i32 = 127;
pub const SHIFT: u32 = 6;
/// The same for the head's hidden layer, whose inputs reach past `ONE` (pooled sums and counts),
/// so that a coarse weight's rounding would show in the score.
pub const HEAD_SHIFT: u32 = 8;
/// Fixed-point bits of the dense input scales and of the output scale.
pub const FIX: u32 = 16;
/// Boards back along a timeline a board missing from the cache looks for one to update from.
const UPDATE_BACK: usize = 6;

#[inline]
fn kind_index(k: Piece) -> Option<usize> {
    KINDS.iter().position(|&x| x == k)
}

/// The features of the piece on `sq` of board `b` (height `h`) from colour `view`'s side (true =
/// black): its own pieces first in colour, ranks counted from its own back rank. Writes 0, 1 or
/// 2 features (the piece, its unmoved flag) and returns the count.
#[inline]
fn square_features(b: &Board, h: i32, view: bool, sq: i32, out: &mut [u16; 2]) -> usize {
    let z = pmask(sq);
    if (b.white() | b.black()) & !b.wall() & z == 0 {
        return 0;
    }
    let kind = b.kind(sq);
    let Some(k) = kind_index(kind) else { return 0 };
    let rel = ((b.white() & z == 0) != view) as usize;
    let s = if view { (sq & 7) + 8 * (h - 1 - (sq >> 3)) } else { sq } as usize;
    out[0] = ((k * 2 + rel) * 64 + s) as u16;
    if b.umove() & z != 0
        && let Some(u) = UNMOVED.iter().position(|&x| x == kind) {
            out[1] = (KINDS.len() * 128 + (u * 2 + rel) * 64 + s) as u16;
            return 2;
        }
    1
}

/// Every feature of board `b` (height `h`) from colour `view`'s side. Returns the count written.
pub fn board_features(b: &Board, h: i32, view: bool, out: &mut [u16; MAX_BOARD_FEATURES]) -> usize {
    let mut n = 0;
    let mut f = [0u16; 2];
    for sq in marked_pos((b.white() | b.black()) & !b.wall()) {
        let k = square_features(b, h, view, sq, &mut f);
        out[n..n + k].copy_from_slice(&f[..k]);
        n += k;
    }
    n
}

/// Board feature `f` seen from the other colour's side, on a board of height `h`: own and enemy
/// swap and ranks count from the other back rank (`board_features` for the other view, feature
/// by feature).
#[inline]
pub fn other_view(f: u16, h: i32) -> u16 {
    let s = (f & 63) as i32;
    ((((f >> 6) ^ 1) << 6) as i32 + (s & 7) + 8 * (h - 1 - (s >> 3))) as u16
}

/// Link types between an active timeline's latest board and another board of the position:
/// timelines apart (0, 1, 2 or more) * 5 + how far back the other is on its own (0-4 half-turns).
pub const NL: usize = 3 * 5;
/// Active timelines past this many are not linked.
const MAX_LINKED: usize = 31;

/// Where active board `bi` is among the linked boards: (timeline's rank, half-turns back).
pub fn linked(s: &State, bi: &BoardInput) -> Option<(usize, usize)> {
    let r = (bi.l - s.get_active_range().0) as usize;
    if bi.role == ROLE_INACTIVE || r >= MAX_LINKED {
        return None;
    }
    let (t, c) = s.get_timeline_end(bi.l);
    Some((r, (2 * (t - bi.t) + c as i32 - bi.c as i32) as usize))
}

/// One board of a position the network sees (a latest board, or a past one of an active line).
pub struct BoardInput<'a> {
    pub board: &'a Board,
    pub role: u8,
    /// Where it is: timeline, turn and colour.
    pub l: i32,
    pub t: i32,
    pub c: bool,
}

/// The latest boards of `s` with their roles, in timeline order, then the active lines' past
/// boards up to `PAST_BACK` half-turns back.
pub fn boards(s: &State) -> impl Iterator<Item = BoardInput<'_>> {
    let present = s.get_present();
    let stm = present.1;
    let (amin, amax) = s.get_active_range();
    let (lo, hi) = s.get_lines_range();
    let latest = (lo..=hi).map(move |l| {
        let (t, c) = s.get_timeline_end(l);
        let role = if l < amin || l > amax {
            ROLE_INACTIVE
        } else if c != stm {
            ROLE_OPPONENT
        } else if (t, c) == present {
            ROLE_MANDATORY
        } else {
            ROLE_OPTIONAL
        };
        BoardInput { board: s.board(l, t, c), role, l, t, c }
    });
    let past = (amin..=amax).flat_map(move |l| {
        let mut tc = s.get_timeline_end(l);
        (1..=PAST_BACK).map_while(move |back| {
            tc = if tc.1 { (tc.0, false) } else { (tc.0 - 1, true) };
            let (t, c) = tc;
            let role = if back <= 2 { ROLE_PAST_NEAR } else { ROLE_PAST_FAR };
            s.get_board_ptr(l, t, c).map(|board| BoardInput { board, role, l, t, c })
        })
    });
    latest.chain(past)
}

/// The dense bridge inputs of `s` (side to move's view).
pub fn dense(sd: &Sides, s: &State) -> [i16; ND] {
    let stm = s.get_present().1 as usize;
    let (ns, ne) = (hce::si::COUNT, hce::ex::COUNT);
    let mut x = [0i32; ND];
    x[..ns].copy_from_slice(&sd.side[stm]);
    x[ns..2 * ns].copy_from_slice(&sd.side[1 - stm]);
    x[2 * ns..2 * ns + ne].copy_from_slice(&sd.extra[stm]);
    x[2 * ns + ne..2 * ns + 2 * ne].copy_from_slice(&sd.extra[1 - stm]);
    let g = &mut x[2 * ns + 2 * ne..];
    g[0] = sd.active;
    g[1] = sd.inactive;
    g[2] = sd.heavy;
    g[3] = sd.mandatory;
    x.map(|v| v.clamp(-32767, 32767) as i16)
}

/// Relation features, from the moves through time or across timelines of the pieces on every
/// latest board (by the side whose turn it is there):
/// - reaching an enemy royal's square or one next to it: (side to move's / opponent's piece,
///   kind, direction from the royal (0: onto it), landing board (latest of its timeline, or
///   past by 0, 1, 2, 3+ turns), captures, square defended by a non-royal);
/// - capturing a piece: (side, kind, victim kind, landing board, defended).
pub const NR_ROYAL: usize = 2 * 12 * 9 * 5 * 2 * 2;
pub const NR: usize = NR_ROYAL + 2 * 12 * 12 * 5 * 2;
/// Most relation features of a position (more are left out).
pub const MAX_RELATIONS: usize = 4096;

/// The relation features of `s` (see `NR`), appended to `out`.
pub fn relation_features(s: &State, out: &mut Vec<u16>) {
    let m = s.multiverse();
    let stm = s.get_present().1;
    let (lo, hi) = s.get_lines_range();
    let mut ml = MoveList::new();
    for l in lo..=hi {
        let (t, c) = s.get_timeline_end(l);
        // The pieces of the side whose turn it is on this board.
        let b = s.board(l, t, c);
        let side = (c != stm) as usize;
        for sq in marked_pos(b.hostile(!c) & !b.wall()) {
            let Some(k) = kind_index(b.kind(sq)) else { continue };
            ml.clear();
            m.gen_superphysical_moves(Vec4::from_xy(sq, Vec4::new(0, 0, t, l)), c, &mut ml);
            for &(q, bb) in &ml {
                let Some(tb) = s.get_board_ptr(q.l(), q.t(), c) else { continue };
                let royals = tb.royal() & tb.hostile(c);
                let mut zone = royals;
                for r in marked_pos(royals) {
                    zone |= king_attack(r);
                }
                let defenders = tb.hostile(c) & !tb.royal();
                let (hits, caps) = (bb & zone, bb & defenders);
                if hits | caps == 0 {
                    continue;
                }
                let class = if (q.t(), c) == s.get_timeline_end(q.l()) { 0 } else { 1 + (t - q.t()).clamp(0, 3) as usize };
                for dst in marked_pos(caps) {
                    let Some(v) = kind_index(tb.kind(dst)) else { continue };
                    let def = (tb.attacks_to(dst) & defenders != 0) as usize;
                    if out.len() < MAX_RELATIONS {
                        out.push((NR_ROYAL + (((side * 12 + k) * 12 + v) * 5 + class) * 2 + def) as u16);
                    }
                }
                for dst in marked_pos(hits) {
                    let cap = (tb.hostile(c) & !tb.royal() & pmask(dst) != 0) as usize;
                    let def = (tb.attacks_to(dst) & defenders != 0) as usize;
                    for r in marked_pos(royals & (king_attack(dst) | pmask(dst))) {
                        let (dx, mut dy) = ((dst & 7) - (r & 7), (dst >> 3) - (r >> 3));
                        if c {
                            dy = -dy;
                        }
                        let dir = if (dx, dy) == (0, 0) { 0 } else { 1 + [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].iter().position(|&d| d == (dx, dy)).unwrap() };
                        if out.len() < MAX_RELATIONS {
                            out.push(((((side * 12 + k) * 9 + dir) * 5 + class) * 4 + cap * 2 + def) as u16);
                        }
                    }
                }
            }
        }
    }
}

/// Threat features of a board from colour `view`'s side (an export-only probe, `ktools nnuedata`
/// NNUE_THREATS): for each of the view's own royals and each square of it and its 8 neighbours,
/// every enemy piece attacking that square on this board: (attacker kind, direction from the
/// royal in the view's orientation (0: onto it), square defended by an own non-royal, royal rank
/// class (back rank, second, further)).
pub const NT: usize = 12 * 9 * 2 * 3;

/// The threat features (see `NT`) of board `b` (height `h`) for `view`, appended to `out`.
pub fn threat_features(b: &Board, h: i32, view: bool, out: &mut Vec<u16>) {
    let wall = b.wall();
    let own = b.friendly(view) & !wall;
    let enemy = b.hostile(view);
    for r in marked_pos(b.royal() & own) {
        let rank = if view { h - 1 - (r >> 3) } else { r >> 3 };
        let rc = rank.clamp(0, 2) as usize;
        for d in marked_pos((king_attack(r) | pmask(r)) & !wall) {
            let att = b.attacks_to(d);
            let hits = att & enemy;
            if hits == 0 {
                continue;
            }
            let (dx, mut dy) = ((d & 7) - (r & 7), (d >> 3) - (r >> 3));
            if view {
                dy = -dy;
            }
            let dir = if (dx, dy) == (0, 0) { 0 } else { 1 + [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].iter().position(|&x| x == (dx, dy)).unwrap() };
            let def = (att & own & !b.royal() != 0) as usize;
            for a in marked_pos(hits) {
                let Some(k) = kind_index(b.kind(a)) else { continue };
                out.push((((k * 9 + dir) * 2 + def) * 3 + rc) as u16);
            }
        }
    }
}

/// A board with these features from white's view (unmoved flags and walls left out).
fn board_of(feats: &[u16]) -> Board {
    let mut b = Board::default();
    for &f in feats.iter().filter(|&&f| (f as usize) < KINDS.len() * 128) {
        let k = KINDS[f as usize >> 7];
        b.set_piece((f & 63) as i32, if f >> 6 & 1 == 0 { k } else { to_black(k) });
    }
    b
}

/// What attacks what on one board (`NA`).
struct Attacks {
    all: Bitboard,
    /// The pieces that attack and are targets.
    pieces: Bitboard,
    /// The bits of `code`.
    planes: [Bitboard; 4],
    white: Bitboard,
    royal: Bitboard,
    /// By attack kind: common kings as kings, princesses and royal queens as queens, brawns as pawns.
    kinds: [Bitboard; 6],
}

impl Attacks {
    #[inline]
    fn of(b: &Board) -> Attacks {
        let (r, bi) = (b.lrook(), b.lbishop());
        let kinds = [b.lking(), r & bi, bi & !r, b.lknight(), r & !bi, b.lpawn()];
        Attacks {
            all: b.occupied(),
            pieces: kinds.iter().fold(0, |m, k| m | k) & !b.wall(),
            white: b.white(),
            royal: b.royal() & !b.wall(),
            planes: [b.black(), kinds[1] | kinds[3] | kinds[5], kinds[2] | kinds[3], kinds[4] | kinds[5]],
            kinds,
        }
    }

    /// The squares the piece on `sq` reaches by physical moves on this board, up to and including
    /// the first occupied one of each line.
    #[inline]
    fn reach(&self, sq: i32) -> Bitboard {
        match self.code(sq) {
            0 | 1 => king_attack(sq),
            2 | 3 => rook_attack(sq, self.all) | bishop_attack(sq, self.all),
            4 | 5 => bishop_attack(sq, self.all),
            6 | 7 => knight_attack(sq),
            8 | 9 => rook_attack(sq, self.all),
            10 => white_pawn_attack(sq),
            _ => black_pawn_attack(sq),
        }
    }

    /// Kind * 2 + black of the piece on `sq`.
    #[inline]
    fn code(&self, sq: i32) -> usize {
        self.planes.iter().enumerate().map(|(i, p)| (p >> sq & 1) as usize * (1 << i)).sum()
    }

    /// The mobility class of the piece on `sq`, which reaches `reach`.
    #[inline]
    fn mobility(&self, sq: i32, reach: Bitboard) -> usize {
        let own = if self.planes[0] & pmask(sq) != 0 { self.planes[0] } else { self.white };
        MOBILITY[(reach & !own).count_ones() as usize] as usize
    }

    /// Appends to `out` the feature of the piece on `sq` having mobility class `class`.
    #[inline]
    fn push_mobility(&self, m: &Model, sq: i32, class: usize, h: i32, out: &mut Rows) {
        let a = self.code(sq);
        if a >= 10 {
            return;
        }
        let at = [sq, (sq & 7) + 8 * (h - 1 - (sq >> 3))];
        for v in 0..2 {
            let f = NA + ((a ^ v) * 8 + class) * 64 + at[v] as usize;
            m.fetch(f);
            out.f[v][out.n] = f as u16;
        }
        out.n += 1;
    }

    /// The squares pawns attack, the rest empty.
    #[inline]
    fn cover(&self) -> Cover {
        let (w, b) = (self.kinds[5] & self.pieces & self.white, self.kinds[5] & self.pieces & self.planes[0]);
        let mut c = [[0; 2]; 6];
        c[5] = [(w & !A_FILE) << 7 | (w & !H_FILE) << 9, (b & !A_FILE) >> 9 | (b & !H_FILE) >> 7];
        c
    }

    /// The bits of each piece's safety class: 3 of its cheapest attacker, 2 of its defence.
    #[inline]
    fn safety(&self, c: &Cover) -> [Bitboard; 5] {
        let (w, b) = (self.white, self.planes[0]);
        // Attacked by the other side, defended by its own.
        let foe = |k: usize| c[k][1] & w | c[k][0] & b;
        let own = |k: usize| c[k][0] & w | c[k][1] & b;
        let mut left = !0;
        let mut first = |x: Bitboard| {
            let x = x & left;
            left &= !x;
            x
        };
        let (pawn, minor, rook) = (first(foe(5)), first(foe(2) | foe(3)), first(foe(4)));
        let (queen, king) = (first(foe(1)), first(foe(0)));
        let by_pawn = own(5);
        let by_piece = own(0) | own(1) | own(2) | own(3) | own(4);
        [pawn | rook | king, minor | rook, queen | king, by_piece & !by_pawn, by_pawn]
    }

    /// Appends to `out` the safety features (classes `s`) of the pieces on `at`.
    #[inline]
    fn push_safety(&self, m: &Model, at: Bitboard, s: &[Bitboard; 5], h: i32, out: &mut Rows) {
        for sq in marked_pos(self.pieces & at) {
            let bit = |i: usize| (s[i] >> sq & 1) as usize;
            let class = (bit(0) + 2 * bit(1) + 4 * bit(2)) * 3 + bit(3) + 2 * bit(4);
            let a = self.code(sq);
            let at = [sq, (sq & 7) + 8 * (h - 1 - (sq >> 3))];
            for v in 0..2 {
                let f = NA + NM + ((a ^ v) * 18 + class) * 64 + at[v] as usize;
                m.fetch(f);
                out.f[v][out.n] = f as u16;
            }
            out.n += 1;
        }
    }

    /// The squares of the check features, and what the board's pieces can do to other boards.
    #[inline]
    fn checks(&self, c: &Cover) -> (Checks, Moves) {
        let side = [self.white, self.planes[0]];
        let mut out = [0; 16];
        let mut moves = Moves::default();
        for s in 0..2 {
            let (mut diag, mut orth, mut jump) = (0, 0, 0);
            for k in marked_pos(self.royal & side[1 - s]) {
                diag |= bishop_attack(k, self.all);
                orth |= rook_attack(k, self.all);
                jump |= knight_attack(k);
            }
            let foe = c.iter().fold(0, |m, x| m | x[1 - s]);
            moves.foe[s] = foe;
            for (k, z) in [diag | orth, diag, jump, orth].into_iter().enumerate() {
                moves.quiet[s][k] = c[k + 1][s] & !z & !side[s];
                let x = c[k + 1][s] & z & !side[s];
                out[(k * 2 + s) * 2] = x & foe;
                out[(k * 2 + s) * 2 + 1] = x & !foe;
            }
        }
        (out, moves)
    }

    /// Appends to `out` the check features on the squares `now` has and `was` has not.
    #[inline]
    fn push_checks(m: &Model, now: &Checks, was: &Checks, h: i32, out: &mut Rows) {
        for (i, (x, y)) in now.iter().zip(was).enumerate() {
            for sq in marked_pos(x & !y) {
                let at = [sq, (sq & 7) + 8 * (h - 1 - (sq >> 3))];
                for v in 0..2 {
                    let f = NA + NM + NS + (i ^ v * 2) * 64 + at[v] as usize;
                    m.fetch(f);
                    out.f[v][out.n] = f as u16;
                }
                out.n += 1;
            }
        }
    }

    /// Adds `reach`, that of the piece on `sq` (not a pawn), to `c`.
    #[inline]
    fn covers(&self, sq: i32, reach: Bitboard, c: &mut Cover) {
        let a = self.code(sq);
        if a < 10 {
            c[a >> 1][a & 1] |= reach;
        }
    }

    /// Appends to `out` the features of the attacks from `from` on `hits`, by view.
    #[inline]
    fn push(&self, m: &Model, from: i32, hits: Bitboard, h: i32, out: &mut Rows) {
        if hits == 0 {
            return;
        }
        let a = self.code(from);
        for to in marked_pos(hits) {
            let t = self.code(to);
            let sq = [to, (to & 7) + 8 * (h - 1 - (to >> 3))];
            for v in 0..2 {
                let f = ((a ^ v) * 12 + (t ^ v)) * 64 + sq[v] as usize;
                m.fetch(f);
                out.f[v][out.n] = f as u16;
            }
            out.n += 1;
        }
    }
}

/// The squares attacked by kind of the attacker (as `Attacks::kinds`) and side (white, black).
type Cover = [[Bitboard; 2]; 6];
/// The squares of the check features by (kind, own/enemy, safe).
type Checks = [Bitboard; 16];

/// What one board's queens, bishops, knights and rooks (in this order) can do to other boards, by
/// side (white, black): the squares they can go to without checking a royal of this board, and
/// all squares the other side attacks.
#[derive(Clone, Copy, Default)]
struct Moves {
    quiet: [[Bitboard; 4]; 2],
    foe: [Bitboard; 2],
}

/// What a board is to pieces of other boards: its royals by side (white, black) and its occupied
/// squares.
#[derive(Clone, Copy)]
struct Targets {
    royals: [Bitboard; 2],
    all: Bitboard,
}

impl Targets {
    /// A missing board: nothing to attack, nothing passes.
    const NONE: Targets = Targets { royals: [0; 2], all: !0 };

    #[inline]
    fn of(b: &Board) -> Targets {
        let royals = b.royal() & !b.wall();
        Targets { royals: [royals & b.white(), royals & b.black()], all: b.occupied() }
    }
}

/// One active timeline as `cross_checks` sees it.
#[derive(Clone, Copy)]
struct Line {
    role: usize,
    /// Half-turns its latest board is after the present, as its role tells.
    end: i32,
    moves: Moves,
    /// Where the pieces of `moves` are.
    at: [[Bitboard; 4]; 2],
    /// Its boards by half-turns back.
    boards: [Targets; 1 + PAST_BACK as usize],
    /// `Walk::back` of its past.
    past: [Walk; 2],
}

impl Line {
    /// The line with latest board `b`, whose moves are `moves`, its past still missing.
    #[inline]
    fn new(role: u8, b: &Board, moves: &Moves) -> Line {
        let mut boards = [Targets::NONE; 1 + PAST_BACK as usize];
        boards[0] = Targets::of(b);
        let (r, bi, on) = (b.lrook(), b.lbishop(), !b.wall());
        let kinds = [r & bi, bi & !r, b.lknight(), r & !bi];
        let at = [b.white() & on, b.black() & on].map(|side| kinds.map(|k| k & side));
        Line { role: role as usize, end: [0, 2, 1][role as usize], moves: *moves, at, boards, past: [Walk::none(); 2] }
    }

    /// The half-turn a piece of side `s` (0 the side to move) that moves now attacks from, both
    /// sides having gone on.
    #[inline]
    fn turn(&self, s: usize) -> i32 {
        self.end + 2 + (self.end as usize % 2 != s) as i32
    }
}

/// Four bitboards, one per direction of a shift left, then right, and what stays on the board:
/// north, south, east, west, or the diagonals.
#[derive(Clone, Copy)]
struct Four(#[cfg(target_feature = "avx2")] std::arch::x86_64::__m256i, #[cfg(not(target_feature = "avx2"))] [Bitboard; 4]);

const STRAIGHT: ([u64; 4], [u64; 4], [Bitboard; 4]) = ([8, 0, 1, 0], [0, 8, 0, 1], [!0, !0, !A_FILE, !H_FILE]);
const DIAGONAL: ([u64; 4], [u64; 4], [Bitboard; 4]) = ([9, 7, 0, 0], [0, 0, 9, 7], [!A_FILE, !H_FILE, !H_FILE, !A_FILE]);

// (The compiler makes one direction after another of the portable code.)
#[cfg(target_feature = "avx2")]
impl Four {
    #[inline(always)]
    fn load(x: &[u64; 4]) -> Four {
        // SAFETY: AVX2 is enabled at compile time (as below); 32 readable bytes.
        Four(unsafe { std::arch::x86_64::_mm256_loadu_si256(x.as_ptr().cast()) })
    }
    #[inline(always)]
    fn all(x: Bitboard) -> Four {
        Four(unsafe { std::arch::x86_64::_mm256_set1_epi64x(x as i64) })
    }
    #[inline(always)]
    fn or(self, o: Four) -> Four {
        Four(unsafe { std::arch::x86_64::_mm256_or_si256(self.0, o.0) })
    }
    /// `self` without `o`.
    #[inline(always)]
    fn less(self, o: Four) -> Four {
        Four(unsafe { std::arch::x86_64::_mm256_andnot_si256(o.0, self.0) })
    }
    #[inline(always)]
    fn step(self, by: &([u64; 4], [u64; 4], [Bitboard; 4])) -> Four {
        use std::arch::x86_64::*;
        let (l, r, on) = (Four::load(&by.0), Four::load(&by.1), Four::load(&by.2));
        Four(unsafe { _mm256_and_si256(_mm256_srlv_epi64(_mm256_sllv_epi64(self.0, l.0), r.0), on.0) })
    }
    #[inline(always)]
    fn union(self) -> Bitboard {
        // SAFETY: both are 32 plain bytes.
        let x: [u64; 4] = unsafe { std::mem::transmute(self.0) };
        x[0] | x[1] | x[2] | x[3]
    }
}

#[cfg(not(target_feature = "avx2"))]
impl Four {
    #[inline(always)]
    fn all(x: Bitboard) -> Four {
        Four([x; 4])
    }
    #[inline(always)]
    fn or(self, o: Four) -> Four {
        Four(std::array::from_fn(|i| self.0[i] | o.0[i]))
    }
    /// `self` without `o`.
    #[inline(always)]
    fn less(self, o: Four) -> Four {
        Four(std::array::from_fn(|i| self.0[i] & !o.0[i]))
    }
    #[inline(always)]
    fn step(self, by: &([u64; 4], [u64; 4], [Bitboard; 4])) -> Four {
        Four(std::array::from_fn(|i| self.0[i] << by.0[i] >> by.1[i] & by.2[i]))
    }
    #[inline(always)]
    fn union(self) -> Bitboard {
        self.0[0] | self.0[1] | self.0[2] | self.0[3]
    }
}

/// Where pieces attack the royals on the boards in one direction through time and timelines, over
/// the empty squares of those between: `still` without moving on the board, `straight` and
/// `diagonal` moving.
#[derive(Clone, Copy)]
struct Walk {
    still: Bitboard,
    straight: Four,
    diagonal: Four,
}

impl Walk {
    #[inline(always)]
    fn none() -> Walk {
        Walk { still: 0, straight: Four::all(0), diagonal: Four::all(0) }
    }

    /// The walk with the board `t` in front of its boards, for the royals of colour `c` (0 white).
    #[inline(always)]
    fn over(self, t: &Targets, c: usize) -> Walk {
        let (k, o) = (Four::all(t.royals[c]), Four::all(t.all));
        Walk {
            still: t.royals[c] | self.still & !t.all,
            straight: self.straight.less(o).or(k).step(&STRAIGHT),
            diagonal: self.diagonal.less(o).or(k).step(&DIAGONAL),
        }
    }

    /// Along the boards `t`, the nearest first.
    #[inline(always)]
    fn of(t: [&Targets; 3], c: usize) -> Walk {
        Walk::none().over(t[2], c).over(t[1], c).over(t[0], c)
    }

    /// Back in time from a timeline's last board, that one still missing: for the side to move on it
    /// (`c`), then for the other. `past`: the boards before it, the last one first.
    fn back(past: &[Targets], c: usize) -> [Walk; 2] {
        [(1, 1 - c), (0, c)].map(|(from, royals)| {
            let (mut w, n) = (Walk::none(), past.len());
            (from..n).step_by(2).rev().for_each(|i| w = w.over(&past[i], royals));
            w
        })
    }
}

/// The up to `WALK_BACK` boards of timeline `l` before its last one, the last one first.
fn past_of(s: &State, l: i32) -> [Targets; WALK_BACK] {
    let mut past = [Targets::NONE; WALK_BACK];
    let (t, c) = s.get_timeline_end(l);
    let v = 2 * t + c as i32;
    let n = s.multiverse().keys_before_end(l, WALK_BACK).len() as i32;
    for (back, b) in (1..=n).zip(&mut past) {
        *b = Targets::of(s.board(l, (v - back) >> 1, (v - back) & 1 != 0));
    }
    past
}

/// The squares a knight attacks the royals of colour `c` from, on the nearest two boards in one direction.
#[inline(always)]
fn jumps(t: [&Targets; 2], c: usize) -> Four {
    Four::all(t[0].royals[c]).step(&STRAIGHT).or(Four::all(t[1].royals[c])).step(&STRAIGHT)
}

/// The cross checks (see `NX`) of `lines`, the active timelines in order, for side to move `stm`:
/// how the pieces on their latest boards attack royals of other boards, at most 7 steps back
/// on their own timeline and 3 through others.
fn cross_checks(lines: &[Line], stm: bool) -> [i32; NX] {
    let mut out = [0; NX];
    for (i, line) in lines.iter().enumerate() {
        for s in 0..2 {
            let c = s ^ stm as usize;
            // Back along its own timeline, where the side has just been or is to move.
            let other = (line.end as usize % 2 != s) as usize;
            let own = line.past[other].over(&line.boards[0], 1 - c);
            // (`turned`: `straight` where a bishop cannot go.)
            let (mut rook, mut bishop, mut knight) = (own.still, 0, 0);
            let (mut straight, mut turned, mut diagonal, mut jump) = (own.straight, Four::all(0), own.diagonal, jumps([&line.boards[0], &line.boards[2 - other]], 1 - c));
            if lines.len() > 1 {
                let v = line.turn(s);
                // The timelines 1 to 3 below and above: their boards, and how many half-turns the
                // latest and the side's own turn on them are after this one's.
                let side = |d: i32| [1, 2, 3].map(|q| match lines.get((i as i32 + d * q) as usize) {
                    Some(m) => (&m.boards, m.end - v, m.turn(s) - v),
                    None => (&[Targets::NONE; 1 + PAST_BACK as usize], 0, -99),
                });
                let near = [side(-1), side(1)];
                // The board `dl` timelines and `dw` half-turns away.
                let at = |dl: i32, dw: i32| -> &Targets {
                    let (boards, end, turn) = near[(dl > 0) as usize][dl.unsigned_abs() as usize - 1];
                    if dw > turn { &Targets::NONE } else { boards.get((end - dw).max(0) as usize).unwrap_or(&Targets::NONE) }
                };
                for (dl, dt) in [(-1, -1), (-1, 0), (-1, 1), (1, -1), (1, 0), (1, 1)] {
                    let t = [1, 2, 3].map(|q| at(dl * q, 2 * dt * q));
                    if t[0].royals[1 - c] | t[1].royals[1 - c] | t[2].royals[1 - c] == 0 {
                        continue;
                    }
                    let x = Walk::of(t, 1 - c);
                    diagonal = diagonal.or(x.diagonal);
                    if dt != 0 {
                        bishop |= x.still;
                        turned = turned.or(x.straight);
                    } else {
                        rook |= x.still;
                        straight = straight.or(x.straight);
                        jump = jump.or(jumps([t[0], t[1]], 1 - c));
                    }
                }
                for (dl, dt) in [(1, 2), (1, -2), (-1, 2), (-1, -2), (2, 1), (2, -1), (-2, 1), (-2, -1)] {
                    knight |= at(dl, 2 * dt).royals[1 - c];
                }
            }
            bishop |= straight.union();
            knight |= jump.union();
            let queen = rook | bishop | turned.or(diagonal).union();
            let (m, o) = (&line.moves, &mut out[line.role * 6 + s * 3..][..3]);
            for (k, z) in [queen, bishop, knight, rook].into_iter().enumerate() {
                o[0] += (m.quiet[c][k] & z & m.foe[c]).count_ones() as i32;
                o[1] += (m.quiet[c][k] & z & !m.foe[c]).count_ones() as i32;
                o[2] += (line.at[c][k] & z).count_ones() as i32;
            }
        }
    }
    out
}

/// The features of `Attacks` by view: a board has at most 64 attackers with 8 targets each, and
/// each piece one mobility and one safety feature; the checks (at most 8 * 64) are far fewer.
struct Rows {
    n: usize,
    f: [[u16; 1152]; 2],
}

impl Rows {
    const NONE: Rows = Rows { n: 0, f: [[0; 1152]; 2] };
}

/// The features (`square_features`) of a board's changed squares by view.
struct Squares {
    n: usize,
    f: [[u16; MAX_BOARD_FEATURES]; 2],
}

impl Squares {
    const NONE: Squares = Squares { n: 0, f: [[0; MAX_BOARD_FEATURES]; 2] };

    /// The features of `b` (height `h`) on the squares `at`.
    fn set(&mut self, b: &Board, h: i32, at: Bitboard) {
        self.n = 0;
        let mut f = [0u16; 2];
        for sq in marked_pos(at) {
            // (As many for either view.)
            let mut k = 0;
            for v in 0..2 {
                k = square_features(b, h, v == 1, sq, &mut f);
                self.f[v][self.n..self.n + k].copy_from_slice(&f[..k]);
            }
            self.n += k;
        }
    }
}

const MAGIC: &[u8; 8] = b"KNNUE014";
/// The file's header after `MAGIC` (as u32), which has to match.
const LAYOUT: [usize; 12] = [NB, NROWS, ACC, EMB, ROLES, ND, HIDDEN, NR, 0, 1, BUCKETS, NL];
pub const BUCKETS: usize = 4;

/// The head for a position with dense inputs `d`: by active timelines, 1, 2, 3-4, 5 or more.
#[inline]
fn bucket(d: &[i16; ND]) -> usize {
    match d[2 * hce::si::COUNT + 2 * hce::ex::COUNT] {
        ..=1 => 0,
        2 => 1,
        3 | 4 => 2,
        _ => 3,
    }
}

static EMBEDDED: std::sync::OnceLock<Option<std::sync::Arc<Model>>> = std::sync::OnceLock::new();

/// The network built into the engine (data/kairos.nnue): its evaluation unless `EvalFile` says
/// otherwise.
pub fn embedded() -> Option<std::sync::Arc<Model>> {
    EMBEDDED.get_or_init(|| Model::from_bytes(include_bytes!("../../data/kairos.nnue")).ok().map(std::sync::Arc::new)).clone()
}

/// A trained, quantized network (`scripts/nnue/train.py --out`).
pub struct Model {
    /// [NB][acc] at scale `ONE`, and its bias.
    ft_w: Vec<i16>,
    ft_b: Vec<i16>,
    /// [NA][acc], added to the same accumulators.
    att_w: Vec<i8>,
    /// [2 * acc][emb] (input-major) at scale 64; bias at `ONE` * 64.
    l2_w: Vec<i8>,
    l2_b: Vec<i32>,
    /// What a board's embedding adds to that of a latest board linked to it, before the clamp, by
    /// link type: [NL][emb][emb] and [NL][emb], scaled as `l2_w` and `l2_b`.
    link_w: Vec<i8>,
    link_b: Vec<i32>,
    /// `link_w` as `l2_c`.
    link_c: Vec<i8>,
    /// Dense input i's activation is (d * dense_m[i]) >> FIX (rounded), at scale `ONE`.
    dense_m: Vec<i32>,
    /// `BUCKETS` heads, one after another in each of the arrays below.
    /// [head inputs][hidden] (input-major) at scale 1 << `HEAD_SHIFT`; bias at `ONE` times that.
    head_w: Vec<i16>,
    head_b: Vec<i32>,
    /// Output weights at scale 64 and bias at `ONE` * 64; the score is (out * out_q) >> FIX.
    out_w: Vec<i32>,
    out_b: Vec<i32>,
    out_q: i32,
    /// `l2_w` by groups of 4 inputs: [input / 4][emb][4] (one `maddubs` group per output).
    l2_c: Vec<i8>,
    /// `head_w` by pairs of inputs: [input / 2][hidden][2] (one `madd` pair per output).
    head_p: Vec<i16>,
}

/// Adds an embedding (`row` clamped) to a role's pool.
#[inline]
fn pool(sum: &mut [i32], row: &[i16]) {
    for (s, &x) in sum.iter_mut().zip(row) {
        *s += x.clamp(0, ONE as i16) as i32;
    }
}

/// The same for a sum of an embedding and what the board was told, at `1 << SHIFT` times its scale.
#[inline]
fn pool_told(sum: &mut [i32], told: &[i32]) {
    for (s, &x) in sum.iter_mut().zip(told) {
        *s += (x >> SHIFT).clamp(0, ONE);
    }
}

/// `told += row` at that scale.
#[inline]
fn add_row(told: &mut [i32], row: &[i16]) {
    for (s, &x) in told.iter_mut().zip(row) {
        *s += (x as i32) << SHIFT;
    }
}

/// `sum += row`.
#[inline]
fn add(sum: &mut [i32], row: &[i32]) {
    for (s, &x) in sum.iter_mut().zip(row) {
        *s += x;
    }
}

/// `sum -= row`.
#[inline]
fn sub(sum: &mut [i32], row: &[i32]) {
    for (s, &x) in sum.iter_mut().zip(row) {
        *s -= x;
    }
}

/// `w` ([k][inputs][outputs], input-major) by groups of 4 inputs: [k][inputs / 4][outputs][4].
fn by_4_inputs(w: &[i8], inputs: usize, outputs: usize) -> Vec<i8> {
    let mut c = vec![0; w.len()];
    for (w, c) in w.chunks_exact(inputs * outputs).zip(c.chunks_exact_mut(inputs * outputs)) {
        for i in 0..inputs {
            for j in 0..outputs {
                c[((i / 4) * outputs + j) * 4 + i % 4] = w[i * outputs + j];
            }
        }
    }
    c
}

/// Rounded arithmetic shift right.
#[inline]
fn shr_round(x: i64, bits: u32) -> i64 {
    (x + (1 << (bits - 1))) >> bits
}

impl Model {
    pub fn from_bytes(bytes: &[u8]) -> Result<Model, String> {
        if bytes.len() < 56 || bytes[..8] != *MAGIC {
            return Err("not a kairos NNUE file (KNNUE014)".into());
        }
        let have: Vec<usize> = bytes[8..56].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()) as usize).collect();
        if have != LAYOUT {
            return Err(format!("layout {:?} differs from the engine's {:?}", have, LAYOUT));
        }
        let mut at = 56;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let r = bytes.get(at..at + n).ok_or("truncated NNUE file")?;
            at += n;
            Ok(r)
        };
        let i16s = |b: &[u8]| b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>();
        let i32s = |b: &[u8]| b.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>();
        let i8s = |b: &[u8]| b.iter().map(|&x| x as i8).collect::<Vec<_>>();
        let ft_w = i16s(take(2 * NB * ACC)?);
        let ft_b = i16s(take(2 * ACC)?);
        let att_w = i8s(take(NROWS * ACC)?);
        let l2_w = i8s(take(2 * ACC * EMB)?);
        let l2_b = i32s(take(4 * EMB)?);
        let link_w = i8s(take(NL * EMB * EMB)?);
        let link_b = i32s(take(4 * NL * EMB)?);
        let dense_m = i32s(take(4 * ND)?);
        let head_w = i16s(take(2 * BUCKETS * INPUTS * HIDDEN)?);
        let head_b = i32s(take(4 * BUCKETS * HIDDEN)?);
        let out_w = i32s(take(4 * BUCKETS * HIDDEN)?);
        let out_b = i32s(take(4 * BUCKETS)?);
        let out_q = i32s(take(4)?)[0];
        if at != bytes.len() {
            return Err("trailing data in NNUE file".into());
        }
        // No head sum can leave i32, whatever its (i16) INPUTS.
        for k in 0..BUCKETS * HIDDEN {
            let w = &head_w[k / HIDDEN * INPUTS * HIDDEN..][..INPUTS * HIDDEN];
            let bound = (head_b[k] as i64).abs() + 32767 * w.iter().skip(k % HIDDEN).step_by(HIDDEN).map(|&x| (x as i64).abs()).sum::<i64>();
            if bound > i32::MAX as i64 {
                return Err(format!("head unit {} can reach {}, past i32", k, bound));
            }
        }
        // No accumulator can leave i16: the bias plus the largest weights of a full board.
        for j in 0..ACC {
            let mut col: Vec<i32> = (0..NB).map(|f| (ft_w[f * ACC + j] as i32).abs()).collect();
            col.sort_unstable_by(|a, b| b.cmp(a));
            let bound = (ft_b[j] as i32).abs() + col[..MAX_BOARD_FEATURES].iter().sum::<i32>();
            if bound > i16::MAX as i32 {
                return Err(format!("accumulator {} can reach {}, past i16", j, bound));
            }
        }
        Ok(Model { ft_w, ft_b, att_w, l2_w, l2_b, link_w, link_b, link_c: Vec::new(), dense_m, head_w, head_b, out_w, out_b, out_q, l2_c: Vec::new(), head_p: Vec::new() }.with_layouts())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        for v in LAYOUT {
            b.extend_from_slice(&(v as u32).to_le_bytes());
        }
        self.ft_w.iter().chain(&self.ft_b).for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        self.att_w.iter().chain(&self.l2_w).for_each(|x| b.push(*x as u8));
        self.l2_b.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        self.link_w.iter().for_each(|x| b.push(*x as u8));
        self.link_b.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        self.dense_m.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        self.head_w.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        self.head_b.iter().chain(&self.out_w).chain(&self.out_b).chain([&self.out_q]).for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        b
    }

    /// A model with pseudo-random weights (tests and the speed-cost measurement).
    pub fn random(seed: u64) -> Model {
        let mut z = seed;
        let mut r = move |lo: i32, hi: i32| -> i32 {
            z = z.wrapping_add(0x9e3779b97f4a7c15);
            let mut x = z;
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
            lo + ((x >> 33) % (hi - lo + 1) as u64) as i32
        };
        Model {
            ft_w: (0..NB * ACC).map(|_| r(-24, 24) as i16).collect(),
            ft_b: (0..ACC).map(|_| r(-40, 80) as i16).collect(),
            att_w: (0..NROWS * ACC).map(|_| r(-9, 9) as i8).collect(),
            l2_w: (0..2 * ACC * EMB).map(|_| r(-40, 40) as i8).collect(),
            l2_b: (0..EMB).map(|_| r(-2000, 4000)).collect(),
            link_w: (0..NL * EMB * EMB).map(|_| r(-12, 12) as i8).collect(),
            link_b: (0..NL * EMB).map(|_| r(-900, 900)).collect(),
            link_c: Vec::new(),
            dense_m: (0..ND).map(|_| r(1000, 300000)).collect(),
            head_w: (0..BUCKETS * INPUTS * HIDDEN).map(|_| r(-120, 120) as i16).collect(),
            head_b: (0..BUCKETS * HIDDEN).map(|_| r(-8000, 16000)).collect(),
            out_w: (0..BUCKETS * HIDDEN).map(|_| r(-200, 200)).collect(),
            out_b: vec![0; BUCKETS],
            out_q: 1 << 14,
            l2_c: Vec::new(),
            head_p: Vec::new(),
        }
        .with_layouts()
    }

    /// The kernels' weight layouts (`l2_c`, `head_p`) from the file's.
    fn with_layouts(mut self) -> Model {
        let hd = HIDDEN;
        self.l2_c = by_4_inputs(&self.l2_w, 2 * ACC, EMB);
        self.link_c = by_4_inputs(&self.link_w, EMB, EMB);
        self.head_p = vec![0; self.head_w.len()];
        let size = INPUTS * hd;
        for k in 0..BUCKETS {
            for i in 0..INPUTS {
                for j in 0..hd {
                    self.head_p[k * size + ((i / 2) * hd + j) * 2 + i % 2] = self.head_w[k * size + i * hd + j];
                }
            }
        }
        self
    }

    /// `acc` from scratch: the bias plus the rows of `feats`.
    fn refresh(&self, feats: &[u16], acc: &mut [i16]) {
        acc.copy_from_slice(&self.ft_b);
        for &f in feats {
            self.add_row(f, acc);
        }
    }

    #[inline]
    fn add_row(&self, f: u16, acc: &mut [i16]) {
        let row = &self.ft_w[f as usize * ACC..(f as usize + 1) * ACC];
        for (a, w) in acc.iter_mut().zip(row) {
            *a = a.wrapping_add(*w);
        }
    }

    #[cfg(not(target_feature = "avx2"))]
    #[inline]
    fn sub_row(&self, f: u16, acc: &mut [i16]) {
        let row = &self.ft_w[f as usize * ACC..(f as usize + 1) * ACC];
        for (a, w) in acc.iter_mut().zip(row) {
            *a = a.wrapping_sub(*w);
        }
    }

    /// Both views' accumulators of `b` (white's view, then black's) from scratch.
    fn refresh_board(&self, b: &Board, h: i32, acc: &mut [i16]) -> Moves {
        let mut f = [0u16; MAX_BOARD_FEATURES];
        for v in 0..2 {
            let n = board_features(b, h, v == 1, &mut f);
            self.refresh(&f[..n], &mut acc[v * ACC..(v + 1) * ACC]);
        }
        self.add_attacks(b, h, acc)
    }

    /// Adds every attack on `b` to both views' accumulators.
    fn add_attacks(&self, b: &Board, h: i32, acc: &mut [i16]) -> Moves {
        let (on, mut rows) = (Attacks::of(b), Rows::NONE);
        let mut cover = on.cover();
        for sq in marked_pos(on.pieces) {
            let reach = on.reach(sq);
            on.covers(sq, reach, &mut cover);
            on.push(self, sq, reach & on.pieces, h, &mut rows);
            on.push_mobility(self, sq, on.mobility(sq, reach), h, &mut rows);
        }
        on.push_safety(self, !0, &on.safety(&cover), h, &mut rows);
        let (checks, moves) = on.checks(&cover);
        Attacks::push_checks(self, &checks, &[0; 16], h, &mut rows);
        self.attack_rows(&rows, acc);
        moves
    }

    /// Brings attack row `f`, needed soon, into the cache.
    #[inline(always)]
    fn fetch(&self, f: usize) {
        #[cfg(target_arch = "x86_64")]
        // SAFETY: a prefetch reads nothing the program sees, whatever the address.
        unsafe {
            use std::arch::x86_64::*;
            let row = self.att_w.as_ptr().wrapping_add(f * ACC);
            _mm_prefetch::<_MM_HINT_T0>(row);
            _mm_prefetch::<_MM_HINT_T0>(row.wrapping_add(64));
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = f;
    }

    /// Adds the attack rows `new` to both views' accumulators.
    fn attack_rows(&self, new: &Rows, acc: &mut [i16]) {
        let row = |f: u16| self.att_w[f as usize * ACC..][..ACC].iter();
        for (v, a) in acc.chunks_exact_mut(ACC).enumerate() {
            for &f in &new.f[v][..new.n] {
                a.iter_mut().zip(row(f)).for_each(|(a, &w)| *a = a.wrapping_add(w as i16));
            }
        }
    }

    /// Both views' accumulators of `b` into place `to` of `accs`, from those of `prev` at `from`: the
    /// squares whose contents differ lose their old features and gain the new ones.
    fn update_board(&self, prev: &Board, b: &Board, h: i32, (accs, from, to): (&mut [i16], usize, usize), [gone, come]: &mut [Squares; 2], [old, new]: &mut [Rows; 2]) -> Moves {
        let (pa, ba) = (prev.raw_bbs(), b.raw_bbs());
        let changed = pa.iter().zip(&ba).fold(0, |m, (x, y)| m | (x ^ y));
        gone.set(prev, h, changed);
        come.set(b, h, changed);
        // The attacks that came or went, or whose attacker or target changed: only those of
        // pieces that changed, or that reach a changed square (a line opens or closes on one).
        let (was, now) = (Attacks::of(prev), Attacks::of(b));
        (old.n, new.n) = (0, 0);
        let (mut was_cover, mut now_cover) = (was.cover(), now.cover());
        for sq in marked_pos(was.pieces & changed) {
            let reach = was.reach(sq);
            was.covers(sq, reach, &mut was_cover);
            was.push(self, sq, reach & was.pieces, h, old);
            was.push_mobility(self, sq, was.mobility(sq, reach), h, old);
        }
        for sq in marked_pos(now.pieces & changed) {
            let reach = now.reach(sq);
            now.covers(sq, reach, &mut now_cover);
            now.push(self, sq, reach & now.pieces, h, new);
            now.push_mobility(self, sq, now.mobility(sq, reach), h, new);
        }
        // (Of the others, pawns by the changed squares they attack.)
        let mut near = 0;
        for sq in marked_pos(changed) {
            near |= king_attack(sq);
        }
        for sq in marked_pos(now.pieces & !changed & (!now.kinds[5] | near)) {
            let reach = now.reach(sq);
            now.covers(sq, reach, &mut now_cover);
            if reach & changed == 0 {
                was.covers(sq, reach, &mut was_cover);
            } else {
                let was_reach = was.reach(sq);
                was.covers(sq, was_reach, &mut was_cover);
                let (was_on, now_on) = (was_reach & was.pieces, reach & now.pieces);
                let kept = was_on & now_on & !changed;
                was.push(self, sq, was_on & !kept, h, old);
                now.push(self, sq, now_on & !kept, h, new);
                let (a, b) = (was.mobility(sq, was_reach), now.mobility(sq, reach));
                if a != b {
                    was.push_mobility(self, sq, a, h, old);
                    now.push_mobility(self, sq, b, h, new);
                }
            }
        }
        let (a, b) = (was.safety(&was_cover), now.safety(&now_cover));
        let moved = a.iter().zip(&b).fold(changed, |m, (x, y)| m | (x ^ y));
        was.push_safety(self, moved, &a, h, old);
        now.push_safety(self, moved, &b, h, new);
        let ((a, _), (b, moves)) = (was.checks(&was_cover), now.checks(&now_cover));
        Attacks::push_checks(self, &a, &b, h, old);
        Attacks::push_checks(self, &b, &a, h, new);
        for v in 0..2 {
            let (from, to) = ((2 * from + v) * ACC, (2 * to + v) * ACC);
            self.turn(accs, from, to, [&come.f[v][..come.n], &gone.f[v][..gone.n]], [&new.f[v][..new.n], &old.f[v][..old.n]]);
        }
        moves
    }

    /// The accumulator at `to` of `accs`: that at `from` with the board rows and the attack rows
    /// added that come first in `squares` and `attacks`, and those that come second taken away.
    #[inline]
    fn turn(&self, accs: &mut [i16], from: usize, to: usize, squares: [&[u16]; 2], attacks: [&[u16]; 2]) {
        #[cfg(target_feature = "avx2")]
        {
            const N: usize = ACC / 16;
            assert!(from + ACC <= accs.len() && to + ACC <= accs.len());
            // SAFETY: AVX2 is enabled at compile time; the slices taken below hold whole rows. The
            // accumulator stays in registers from its first row to its last.
            unsafe {
                use std::arch::x86_64::*;
                let mut a: [__m256i; N] = std::array::from_fn(|k| _mm256_loadu_si256(accs.as_ptr().add(from + 16 * k).cast()));
                for (i, list) in squares.into_iter().enumerate() {
                    for &f in list {
                        let row = self.ft_w[f as usize * ACC..][..ACC].as_ptr();
                        for (k, a) in a.iter_mut().enumerate() {
                            let w = _mm256_loadu_si256(row.add(16 * k).cast());
                            *a = if i == 0 { _mm256_add_epi16(*a, w) } else { _mm256_sub_epi16(*a, w) };
                        }
                    }
                }
                for (i, list) in attacks.into_iter().enumerate() {
                    for &f in list {
                        let row = self.att_w[f as usize * ACC..][..ACC].as_ptr();
                        for (k, a) in a.iter_mut().enumerate() {
                            let w = _mm256_cvtepi8_epi16(_mm_loadu_si128(row.add(16 * k).cast()));
                            *a = if i == 0 { _mm256_add_epi16(*a, w) } else { _mm256_sub_epi16(*a, w) };
                        }
                    }
                }
                for (k, &a) in a.iter().enumerate() {
                    _mm256_storeu_si256(accs.as_mut_ptr().add(to + 16 * k).cast(), a);
                }
            }
        }
        #[cfg(not(target_feature = "avx2"))]
        {
            accs.copy_within(from..from + ACC, to);
            let acc = &mut accs[to..to + ACC];
            squares[0].iter().for_each(|&f| self.add_row(f, acc));
            squares[1].iter().for_each(|&f| self.sub_row(f, acc));
            let row = |f: u16| self.att_w[f as usize * ACC..][..ACC].iter();
            for &f in attacks[0] {
                acc.iter_mut().zip(row(f)).for_each(|(a, &w)| *a = a.wrapping_add(w as i16));
            }
            for &f in attacks[1] {
                acc.iter_mut().zip(row(f)).for_each(|(a, &w)| *a = a.wrapping_sub(w as i16));
            }
        }
    }

    /// The embedding of a board for side to move `stm`, before the clamp, from its accumulators
    /// `acc` (both views, white's first).
    fn embed(&self, acc: &[i16], stm: bool, out: &mut [i16]) {
        let (own, other) = if stm { (&acc[ACC..2 * ACC], &acc[..ACC]) } else { (&acc[..ACC], &acc[ACC..2 * ACC]) };
        let mut a = [0u8; 2 * ACC];
        for (x, &v) in a[..ACC].iter_mut().zip(own) {
            *x = v.clamp(0, ONE as i16) as u8;
        }
        for (x, &v) in a[ACC..].iter_mut().zip(other) {
            *x = v.clamp(0, ONE as i16) as u8;
        }
        let mut sum = [0i32; EMB];
        sum.copy_from_slice(&self.l2_b);
        kernels::chunks4(&a, &self.l2_c, &mut sum);
        for (o, x) in out.iter_mut().zip(sum) {
            *o = (x >> SHIFT).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
    }

    /// Adds what the board with embedding `row` tells a latest board linked to it by `kind` (at
    /// the embedding's scale << `SHIFT`).
    #[inline]
    fn tell(&self, row: &[i16], kind: usize, sum: &mut [i32]) {
        let mut a = [0u8; EMB];
        for (o, &x) in a.iter_mut().zip(row) {
            *o = x.clamp(0, ONE as i16) as u8;
        }
        let size = EMB * EMB;
        add(sum, &self.link_b[kind * EMB..(kind + 1) * EMB]);
        kernels::chunks4(&a, &self.link_c[kind * size..(kind + 1) * size], sum);
    }

    /// The score from the pooled embeddings `pooled` (per role), the role counts, the dense inputs
    /// and the cross checks.
    fn head(&self, pooled: &[i32], counts: &[i32; ROLES], d: &[i16; ND], cross: &[i32; NX]) -> i32 {
        let _prof = crate::misc::prof::scope(22);
        let mut x = [0i16; INPUTS];
        let x = &mut x[..INPUTS];
        for (o, &p) in x.iter_mut().zip(pooled) {
            *o = p.min(i16::MAX as i32) as i16;
        }
        let base = ROLES * EMB;
        for (r, &n) in counts.iter().enumerate() {
            x[base + r] = (n * ONE).min(i16::MAX as i32) as i16;
        }
        // (d * m + half) >> FIX in 32 bits: with m = hi << FIX | lo, d * hi leaves the shift whole.
        for ((o, &v), &m) in x[base + ROLES..].iter_mut().zip(d).zip(&self.dense_m) {
            let v = v as i32;
            *o = (v * (m >> FIX) + ((v * (m & 0xffff) + (1 << (FIX - 1))) >> FIX)).clamp(-32767, 32767) as i16;
        }
        for (i, &c) in cross.iter().enumerate() {
            x[base + ROLES + ND + i] = (c.min(15) * 32) as i16;
            x[base + ROLES + ND + NX + i] = (c > 0) as i16 * ONE as i16;
        }
        let k = if BUCKETS == 1 { 0 } else { bucket(d) };
        let (hd, size) = (HIDDEN, x.len() * HIDDEN);
        let mut sum = [0i32; HIDDEN];
        let sum = &mut sum[..hd];
        sum.copy_from_slice(&self.head_b[k * hd..(k + 1) * hd]);
        kernels::pairs(x, &self.head_p[k * size..(k + 1) * size], sum);
        let mut out = self.out_b[k] as i64;
        for (&s, &w) in sum.iter().zip(&self.out_w[k * hd..(k + 1) * hd]) {
            out += (s >> HEAD_SHIFT).clamp(0, ONE) as i64 * w as i64;
        }
        shr_round(out * self.out_q as i64, FIX) as i32
    }


    /// The cross checks of `s` as `evaluate` counts them (for the label tool).
    pub fn cross_of(&self, s: &State, sd: &Sides, cache: &mut Cache) -> [i32; NX] {
        self.evaluate(s, sd, cache);
        cross_checks(&cache.lines, s.get_present().1)
    }

    /// The evaluation of `s` for the side to move, in internal units (not clamped). `sd`: the
    /// handcrafted counts.
    pub fn evaluate(&self, s: &State, sd: &Sides, cache: &mut Cache) -> i32 {
        let stm = s.get_present().1;
        let h = s.get_board_size().1;
        let mut pooled = [0i32; ROLES * EMB];
        let pooled = &mut pooled[..ROLES * EMB];
        let mut counts = [0i32; ROLES];
        let cross;
        {
            let _prof = crate::misc::prof::scope(20);
            let (lo, hi) = s.get_active_range();
            let active = (hi - lo + 1) as usize;
            let lines = active.min(MAX_LINKED);
            let e = EMB;
            // Per linked timeline, its latest board's role and 3 rows: that board's embedding and
            // what its past tells it, and what the timeline tells one next to it and one further
            // away.
            let mut roles = [0u8; MAX_LINKED];
            let mut work = std::mem::take(&mut cache.work);
            work.clear();
            work.resize(lines * 3 * e, 0);
            let mut seen = std::mem::take(&mut cache.lines);
            seen.clear();
            let (l0, l1) = s.get_lines_range();
            for bi in boards(s).take((l1 - l0 + 1) as usize) {
                let r = bi.role as usize;
                counts[r] += 1;
                let i = cache.board(self, s, bi.board, (bi.l, bi.t, bi.c), h, stm);
                let k = (bi.l - lo) as usize;
                if bi.role == ROLE_INACTIVE || k >= lines {
                    pool(&mut pooled[r * e..(r + 1) * e], cache.row(i, stm));
                    continue;
                }
                roles[k] = bi.role;
                seen.push(Line::new(bi.role, bi.board, &cache.slots[i].moves));
                // (Copied now: a later board may take the slot over.)
                add_row(&mut work[k * 3 * e..][..e], cache.row(i, stm));
                for d in 1..lines.min(3) {
                    self.tell(cache.row(i, stm), d * 5, &mut work[(k * 3 + d) * e..][..e]);
                }
            }
            for k in 0..active {
                let ((pools, told), past, walks) = cache.history(self, s, lo + k as i32, h, stm, if k < lines { lines.min(3) } else { 0 });
                let n = past.len();
                let near = n.min(2);
                counts[ROLE_PAST_NEAR as usize] += near as i32;
                counts[ROLE_PAST_FAR as usize] += (n - near) as i32;
                for (p, &x) in pooled[ROLE_PAST_NEAR as usize * e..][..2 * e].iter_mut().zip(pools) {
                    *p += x as i32;
                }
                if k < lines {
                    seen[k].boards[1..][..past.len()].copy_from_slice(past);
                    seen[k].past = *walks;
                    let n = lines.min(3) * e;
                    add(&mut work[k * 3 * e..][..n], &told[..n]);
                }
            }
            // Each hears every other timeline: all of them as if far, less itself and its two
            // neighbours, which it hears as near.
            let mut far = [0i32; EMB];
            if lines > 2 {
                work.chunks_exact(e).skip(2).step_by(3).for_each(|w| add(&mut far[..e], w));
            }
            for k in 0..lines {
                let mut sum = [0i32; EMB];
                let sum = &mut sum[..e];
                let at = |j: usize, row: usize| &work[(j * 3 + row) * e..][..e];
                sum.copy_from_slice(at(k, 0));
                if lines > 2 {
                    add(sum, &far);
                    sub(sum, at(k, 2));
                }
                for j in [k.wrapping_sub(1), k + 1] {
                    if j < lines {
                        add(sum, at(j, 1));
                        if lines > 2 {
                            sub(sum, at(j, 2));
                        }
                    }
                }
                pool_told(&mut pooled[roles[k] as usize * e..][..e], sum);
            }
            cache.work = work;
            cross = cross_checks(&seen, stm);
            cache.lines = seen;
        }
        self.head(pooled, &counts, &dense(sd, s), &cross)
    }

    /// The evaluation from exported features (`ktools nnuedata`): each latest board's role and
    /// features from the side to move's view and the other's, and the dense inputs. `at`: each
    /// board as `linked` gives it. `past`: every board before the last one of each active
    /// timeline, the last one first, seen by the side to move, for the checks from boards further
    /// back than the exported ones (left out without it).
    pub fn evaluate_features(&self, h: i32, boards: &[(u8, &[u16], &[u16])], at: &[Option<(usize, usize)>], d: &[i16; ND], past: Option<&[Vec<Board>]>) -> i32 {
        let mut pooled = vec![0i32; ROLES * EMB];
        let mut counts = [0i32; ROLES];
        let mut acc = vec![0i16; 2 * ACC];
        let mut row = vec![0i16; EMB];
        let mut told = vec![vec![0i32; EMB]; boards.len()];
        let mut lines: Vec<Line> = Vec::new();
        for (i, &(role, own, other)) in boards.iter().enumerate() {
            // As stored for a white side to move: its view first.
            self.refresh(own, &mut acc[..ACC]);
            self.refresh(other, &mut acc[ACC..]);
            let board = board_of(own);
            let moves = self.add_attacks(&board, h, &mut acc);
            self.embed(&acc, false, &mut row);
            add_row(&mut told[i], &row);
            let Some((k, back)) = at[i] else { continue };
            if back == 0 {
                lines.push(Line::new(role, &board, &moves));
            }
            lines[k].boards[back] = Targets::of(&board);
            for (j, to) in at.iter().enumerate() {
                if let Some((q, 0)) = *to && j != i {
                    self.tell(&row, q.abs_diff(k).min(2) * 5 + back, &mut told[j]);
                }
            }
        }
        for (k, line) in lines.iter_mut().enumerate() {
            let past = past.map_or(line.boards[1..].to_vec(), |p| p[k].iter().take(WALK_BACK).map(Targets::of).collect());
            line.past = Walk::back(&past, line.end as usize % 2);
        }
        for (&(role, ..), told) in boards.iter().zip(&told) {
            let r = role as usize;
            pool_told(&mut pooled[r * EMB..(r + 1) * EMB], told);
            counts[r] += 1;
        }
        self.head(&pooled, &counts, d, &cross_checks(&lines, false))
    }
}

/// What `Cache` keeps of a board besides its accumulators.
#[derive(Clone)]
struct Slot {
    moves: Moves,
    /// The embedding (before the clamp) for white and for black to move.
    rows: [[i16; EMB]; 2],
}

/// The up to `PAST_BACK` boards before a timeline's last one, taken together (positions of a
/// branch share them). (In one place, as they are read together.)
#[derive(Clone)]
struct Past {
    /// A hash of their keys, the side to move and which rows of `told` are computed; 0 for none.
    tag: u64,
    /// The boards, the last one first.
    targets: [Targets; PAST_BACK as usize],
    /// The pooled embeddings of the near and of the far ones.
    pools: [i16; 2 * EMB],
    /// What they tell linked boards 0, 1 and 2 or more timelines away.
    told: [i32; 3 * EMB],
    /// `Walk::back` of the up to `WALK_BACK` boards before the last one.
    walks: [Walk; 2],
}

/// Boards by key (direct-mapped; a hit is a full key match): both views' accumulators and,
/// once asked for, the embedding for each side to move.
pub struct Cache {
    /// Per slot, its board's `key`, the lowest bits flags (bit 0: in use; bits 1, 2: embedding for
    /// white, black to move computed).
    keys: Vec<u64>,
    slots: Vec<Slot>,
    accs: Vec<i16>,
    pasts: Vec<Past>,
    /// Scratch for `Model::update_board`.
    rows_scratch: Box<[Rows; 2]>,
    squares: Box<[Squares; 2]>,
    /// Scratch for the linked timelines' rows.
    work: Vec<i32>,
    lines: Vec<Line>,
}

impl Cache {
    const BITS: u32 = 13;
    const PAST_BITS: u32 = 11;
    const FLAGS: u64 = 7;

    pub fn new() -> Cache {
        Cache { keys: Vec::new(), slots: Vec::new(), accs: Vec::new(), pasts: Vec::new(), rows_scratch: Box::new([Rows::NONE; 2]), squares: Box::new([Squares::NONE; 2]), work: Vec::new(), lines: Vec::new() }
    }

    /// Forget every entry (another model, or a new one).
    pub fn clear(&mut self) {
        self.keys.fill(0);
        self.pasts.iter_mut().for_each(|p| p.tag = 0);
    }

    /// The key of the board at (`l`, `t`, `c`) of `s`, of height `h`, without flags, and its slot.
    #[inline]
    fn key(s: &State, l: i32, t: i32, c: bool, h: i32) -> (u64, usize) {
        let k = s.multiverse().key_of(l, t, c).wrapping_add(h as u64).wrapping_mul(0x9e3779b97f4a7c15);
        (k & !Self::FLAGS, (k >> (64 - Self::BITS)) as usize)
    }

    /// Whether slot `i` holds the board with `key` `k`.
    #[inline]
    fn holds(&self, i: usize, k: u64) -> bool {
        let e = self.keys[i];
        e & !Self::FLAGS == k && e & 1 != 0
    }

    /// The embedding of slot `i` for side to move `stm`.
    #[inline]
    fn row(&self, i: usize, stm: bool) -> &[i16] {
        &self.slots[i].rows[stm as usize]
    }

    /// The `pools` and `told` rows of timeline `l`'s past, and the boards they hold. `links`: how
    /// many of the rows for linked boards (0, 1, 2 or more timelines away) are needed.
    fn history(&mut self, m: &Model, s: &State, l: i32, h: i32, stm: bool, links: usize) -> ((&[i16], &[i32]), &[Targets], &[Walk; 2]) {
        let keys = s.multiverse().keys_before_end(l, WALK_BACK);
        let n = keys.len().min(PAST_BACK as usize);
        let (t, c) = s.get_timeline_end(l);
        let kind = (h as u64) << 4 | (c as u64) << 3 | (stm as u64) << 2 | links as u64;
        let tag = keys.iter().fold(kind + 1, |a, k| (a ^ k).wrapping_mul(0x9e3779b97f4a7c15).rotate_left(29)) | 1;
        let i = (tag >> (64 - Self::PAST_BITS)) as usize;
        let e = EMB;
        if self.pasts[i].tag != tag {
            let mut pools = [0i32; 2 * EMB];
            let mut told = [0i32; 3 * EMB];
            let past = past_of(s, l);
            let wc = c;
            let (mut t, mut c) = (t, c);
            for back in 1..=n {
                (t, c) = if c { (t, false) } else { (t - 1, true) };
                let j = self.board(m, s, s.board(l, t, c), (l, t, c), h, stm);
                pool(&mut pools[(back > 2) as usize * e..][..e], self.row(j, stm));
                for d in 0..links {
                    m.tell(self.row(j, stm), d * 5 + back, &mut told[d * e..(d + 1) * e]);
                }
            }
            let p = &mut self.pasts[i];
            p.tag = tag;
            p.targets.copy_from_slice(&past[..PAST_BACK as usize]);
            p.pools = pools.map(|x| x as i16);
            p.told = told;
            p.walks = Walk::back(&past, wc as usize);
        }
        let p = &self.pasts[i];
        ((&p.pools, &p.told), &p.targets[..n], &p.walks)
    }

    /// The slot holding board `b` of `s`, at (`l`, `t`, `c`) (boards of height `h`), its row for side to move
    /// `stm` computed. Another board of the position may take it over.
    fn board(&mut self, m: &Model, s: &State, b: &Board, (l, t, c): (i32, i32, bool), h: i32, stm: bool) -> usize {
        let n = 1usize << Self::BITS;
        if self.keys.is_empty() {
            self.keys = vec![0; n];
            self.slots = vec![Slot { moves: Moves::default(), rows: [[0; EMB]; 2] }; n];
            self.pasts = vec![Past { tag: 0, targets: [Targets::NONE; PAST_BACK as usize], pools: [0; 2 * EMB], told: [0; 3 * EMB], walks: [Walk::none(); 2] }; 1 << Self::PAST_BITS];
            self.accs = vec![0; n * 2 * ACC];
        }
        let (key, i) = Self::key(s, l, t, c, h);
        if !self.holds(i, key) {
            let _prof = crate::misc::prof::scope(21);
            let _ft = crate::misc::prof::scope(24);
            // From the nearest earlier board of its timeline that is cached (only leaves are
            // evaluated, so the one just before often is not): boards a few moves apart
            // differ on a few squares.
            let (mut from, (mut t, mut c)) = (None, (t, c));
            for _ in 0..UPDATE_BACK {
                (t, c) = if c { (t, false) } else { (t - 1, true) };
                let Some(p) = s.get_board_ptr(l, t, c) else { break };
                let (k, j) = Self::key(s, l, t, c, h);
                if self.holds(j, k) {
                    from = Some((p, j));
                    break;
                }
            }
            self.slots[i].moves = match from {
                Some((p, j)) => m.update_board(p, b, h, (&mut self.accs, j, i), &mut self.squares, &mut self.rows_scratch),
                None => m.refresh_board(b, h, &mut self.accs[i * 2 * ACC..(i + 1) * 2 * ACC]),
            };
            self.keys[i] = key | 1;
        }
        let bit = 2u64 << stm as u32;
        if self.keys[i] & bit == 0 {
            let _l2 = crate::misc::prof::scope(25);
            m.embed(&self.accs[i * 2 * ACC..(i + 1) * 2 * ACC], stm, &mut self.slots[i].rows[stm as usize]);
            self.keys[i] |= bit;
        }
        i
    }
}

impl Default for Cache {
    fn default() -> Self {
        Cache::new()
    }
}

/// The two sparse affine kernels, exact in any order: with AVX2 (`maddubs`/`madd`, as
/// Stockfish's sparse layer), with wasm SIMD (`i32x4.dot_i16x8_s`, for the browser) or portable.
#[allow(clippy::needless_range_loop)] // registers indexed alongside pointer offsets
mod kernels {
    /// `sum[j] += Σ a[i] * w[i][j]` over groups of 4 inputs (`w` as `Model::l2_c`), skipping
    /// groups of zeros. a[i] <= 127 and |w| <= 128, so the `maddubs` pairs cannot saturate.
    #[inline]
    pub fn chunks4(a: &[u8], w: &[i8], sum: &mut [i32]) {
        #[cfg(target_feature = "avx2")]
        {
            // SAFETY: AVX2 is enabled at compile time; the slices hold whole groups.
            unsafe {
                match sum.len() {
                    8 => chunks4_avx2::<1>(a, w, sum),
                    16 => chunks4_avx2::<2>(a, w, sum),
                    24 => chunks4_avx2::<3>(a, w, sum),
                    32 => chunks4_avx2::<4>(a, w, sum),
                    40 => chunks4_avx2::<5>(a, w, sum),
                    48 => chunks4_avx2::<6>(a, w, sum),
                    56 => chunks4_avx2::<7>(a, w, sum),
                    _ => chunks4_avx2::<8>(a, w, sum),
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        match sum.len() {
            8 => chunks4_wasm::<2>(a, w, sum),
            16 => chunks4_wasm::<4>(a, w, sum),
            24 => chunks4_wasm::<6>(a, w, sum),
            32 => chunks4_wasm::<8>(a, w, sum),
            40 => chunks4_wasm::<10>(a, w, sum),
            48 => chunks4_wasm::<12>(a, w, sum),
            56 => chunks4_wasm::<14>(a, w, sum),
            _ => chunks4_wasm::<16>(a, w, sum),
        }
        #[cfg(not(any(target_feature = "avx2", all(target_arch = "wasm32", target_feature = "simd128"))))]
        chunks4_scalar(a, w, sum)
    }

    #[allow(dead_code)]
    pub fn chunks4_scalar(a: &[u8], w: &[i8], sum: &mut [i32]) {
        let e = sum.len();
        for (c, x) in a.chunks_exact(4).enumerate() {
            if u32::from_le_bytes([x[0], x[1], x[2], x[3]]) == 0 {
                continue;
            }
            let g = &w[c * e * 4..(c + 1) * e * 4];
            for (j, s) in sum.iter_mut().enumerate() {
                *s += (0..4).map(|k| x[k] as i32 * g[j * 4 + k] as i32).sum::<i32>();
            }
        }
    }

    #[cfg(target_feature = "avx2")]
    #[target_feature(enable = "avx2")]
    unsafe fn chunks4_avx2<const N: usize>(a: &[u8], w: &[i8], sum: &mut [i32]) {
        // SAFETY: the caller guarantees AVX2 and whole groups; every pointer stays in its slice.
        unsafe {
            use std::arch::x86_64::*;
            let e = sum.len();
            let ones = _mm256_set1_epi16(1);
            let mut acc = [_mm256_setzero_si256(); N];
            let group = |c: usize, acc: &mut [__m256i; N]| {
                let xv = _mm256_set1_epi32((a.as_ptr().add(4 * c) as *const i32).read_unaligned());
                let g = w.as_ptr().add(c * e * 4) as *const __m256i;
                for k in 0..N {
                    let p = _mm256_maddubs_epi16(xv, _mm256_loadu_si256(g.add(k)));
                    acc[k] = _mm256_add_epi32(acc[k], _mm256_madd_epi16(p, ones));
                }
            };
            if a.len() <= 64 {
                (0..a.len() / 4).for_each(|c| group(c, &mut acc));
            } else {
                // The non-zero groups first, without branching on each (zeros come and go
                // unpredictably), then only those in order.
                for (b, x) in a.chunks_exact(32).enumerate() {
                    let v = _mm256_loadu_si256(x.as_ptr().cast());
                    let mut nz = !_mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpeq_epi32(v, _mm256_setzero_si256()))) as u32 & 0xff;
                    while nz != 0 {
                        group(8 * b + nz.trailing_zeros() as usize, &mut acc);
                        nz &= nz - 1;
                    }
                }
            }
            for k in 0..N {
                let s = _mm256_loadu_si256(sum.as_ptr().add(8 * k) as *const __m256i);
                _mm256_storeu_si256(sum.as_mut_ptr().add(8 * k) as *mut __m256i, _mm256_add_epi32(s, acc[k]));
            }
        }
    }

    /// `sum[j] += Σ x[i] * w[i][j]` over pairs of inputs (`w` as `Model::head_p`), skipping
    /// pairs of zeros. No sum can leave i32 (`Model::from_bytes` checks the weights).
    #[inline]
    pub fn pairs(x: &[i16], w: &[i16], sum: &mut [i32]) {
        #[cfg(target_feature = "avx2")]
        {
            // SAFETY: AVX2 is enabled at compile time; the slices hold whole pairs.
            unsafe {
                match sum.len() {
                    8 => pairs_avx2::<1>(x, w, sum),
                    16 => pairs_avx2::<2>(x, w, sum),
                    24 => pairs_avx2::<3>(x, w, sum),
                    32 => pairs_avx2::<4>(x, w, sum),
                    40 => pairs_avx2::<5>(x, w, sum),
                    48 => pairs_avx2::<6>(x, w, sum),
                    56 => pairs_avx2::<7>(x, w, sum),
                    _ => pairs_avx2::<8>(x, w, sum),
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        match sum.len() {
            8 => pairs_wasm::<2>(x, w, sum),
            16 => pairs_wasm::<4>(x, w, sum),
            24 => pairs_wasm::<6>(x, w, sum),
            32 => pairs_wasm::<8>(x, w, sum),
            40 => pairs_wasm::<10>(x, w, sum),
            48 => pairs_wasm::<12>(x, w, sum),
            56 => pairs_wasm::<14>(x, w, sum),
            _ => pairs_wasm::<16>(x, w, sum),
        }
        #[cfg(not(any(target_feature = "avx2", all(target_arch = "wasm32", target_feature = "simd128"))))]
        pairs_scalar(x, w, sum)
    }

    #[allow(dead_code)]
    pub fn pairs_scalar(x: &[i16], w: &[i16], sum: &mut [i32]) {
        let h = sum.len();
        for (p, v) in x.chunks_exact(2).enumerate() {
            if v[0] == 0 && v[1] == 0 {
                continue;
            }
            let g = &w[p * h * 2..(p + 1) * h * 2];
            for (j, s) in sum.iter_mut().enumerate() {
                *s += v[0] as i32 * g[2 * j] as i32 + v[1] as i32 * g[2 * j + 1] as i32;
            }
        }
    }

    #[cfg(target_feature = "avx2")]
    #[target_feature(enable = "avx2")]
    unsafe fn pairs_avx2<const N: usize>(x: &[i16], w: &[i16], sum: &mut [i32]) {
        // SAFETY: the caller guarantees AVX2 and whole groups; every pointer stays in its slice.
        unsafe {
            use std::arch::x86_64::*;
            let h = sum.len();
            let mut acc = [_mm256_setzero_si256(); N];
            // The non-zero pairs, found 8 at a time.
            let pairs = x.len() / 2;
            for b in (0..pairs).step_by(8) {
                let mut nz = if b + 8 <= pairs {
                    let v = _mm256_loadu_si256(x.as_ptr().add(2 * b) as *const __m256i);
                    !_mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpeq_epi32(v, _mm256_setzero_si256()))) as u32 & 0xff
                } else {
                    (1 << (pairs - b)) - 1
                };
                while nz != 0 {
                    let p = b + nz.trailing_zeros() as usize;
                    nz &= nz - 1;
                    let xv = _mm256_set1_epi32((x.as_ptr().add(2 * p) as *const i32).read_unaligned());
                    let g = w.as_ptr().add(p * h * 2) as *const __m256i;
                    for k in 0..N {
                        acc[k] = _mm256_add_epi32(acc[k], _mm256_madd_epi16(xv, _mm256_loadu_si256(g.add(k))));
                    }
                }
            }
            for k in 0..N {
                let s = _mm256_loadu_si256(sum.as_ptr().add(8 * k) as *const __m256i);
                _mm256_storeu_si256(sum.as_mut_ptr().add(8 * k) as *mut __m256i, _mm256_add_epi32(s, acc[k]));
            }
        }
    }
    /// `chunks4` with wasm SIMD, `N` blocks of 4 outputs. A block's 16 weight bytes hold 4
    /// inputs for each of its outputs: widened to i16 and dotted with the inputs twice over,
    /// each half gives every output's two input pairs in adjacent lanes, added at the end.
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    fn chunks4_wasm<const N: usize>(a: &[u8], w: &[i8], sum: &mut [i32]) {
        use core::arch::wasm32::*;
        let e = sum.len();
        assert!(e == 4 * N && w.len() >= a.len() / 4 * e * 4);
        let mut lo = [i32x4_splat(0); N];
        let mut hi = [i32x4_splat(0); N];
        for (c, x) in a.chunks_exact(4).enumerate() {
            if u32::from_le_bytes([x[0], x[1], x[2], x[3]]) == 0 {
                continue;
            }
            let (x0, x1, x2, x3) = (x[0] as u16, x[1] as u16, x[2] as u16, x[3] as u16);
            let xv = u16x8(x0, x1, x2, x3, x0, x1, x2, x3);
            let g = &w[c * e * 4..(c + 1) * e * 4];
            for k in 0..N {
                // SAFETY: 16 bytes at 16 * k lie in `g` (4 * N outputs of 4 bytes each).
                let wv = unsafe { (g.as_ptr().add(16 * k) as *const v128).read_unaligned() };
                lo[k] = i32x4_add(lo[k], i32x4_dot_i16x8(xv, i16x8_extend_low_i8x16(wv)));
                hi[k] = i32x4_add(hi[k], i32x4_dot_i16x8(xv, i16x8_extend_high_i8x16(wv)));
            }
        }
        for k in 0..N {
            let t = i32x4_add(i32x4_shuffle::<0, 2, 4, 6>(lo[k], hi[k]), i32x4_shuffle::<1, 3, 5, 7>(lo[k], hi[k]));
            for (j, s) in sum[4 * k..4 * k + 4].iter_mut().enumerate() {
                *s += match j {
                    0 => i32x4_extract_lane::<0>(t),
                    1 => i32x4_extract_lane::<1>(t),
                    2 => i32x4_extract_lane::<2>(t),
                    _ => i32x4_extract_lane::<3>(t),
                };
            }
        }
    }

    /// `pairs` with wasm SIMD, `N` blocks of 4 outputs (8 weights: each output's pair).
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    fn pairs_wasm<const N: usize>(x: &[i16], w: &[i16], sum: &mut [i32]) {
        use core::arch::wasm32::*;
        let h = sum.len();
        assert!(h == 4 * N && w.len() >= x.len() / 2 * h * 2);
        let mut acc = [i32x4_splat(0); N];
        for (p, v) in x.chunks_exact(2).enumerate() {
            let both = (v[0] as u16 as u32) | (v[1] as u16 as u32) << 16;
            if both == 0 {
                continue;
            }
            let xv = u32x4_splat(both);
            let g = &w[p * h * 2..(p + 1) * h * 2];
            for k in 0..N {
                // SAFETY: 8 weights at 8 * k lie in `g` (4 * N outputs of 2 weights each).
                let wv = unsafe { (g.as_ptr().add(8 * k) as *const v128).read_unaligned() };
                acc[k] = i32x4_add(acc[k], i32x4_dot_i16x8(xv, wv));
            }
        }
        for k in 0..N {
            let t = acc[k];
            for (j, s) in sum[4 * k..4 * k + 4].iter_mut().enumerate() {
                *s += match j {
                    0 => i32x4_extract_lane::<0>(t),
                    1 => i32x4_extract_lane::<1>(t),
                    2 => i32x4_extract_lane::<2>(t),
                    _ => i32x4_extract_lane::<3>(t),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::variants::{apply_uci_moves, position_from_uci};

    fn start() -> State {
        position_from_uci("startpos").expect("start position")
    }

    #[test]
    fn the_built_in_network_loads() {
        Model::from_bytes(include_bytes!("../../data/kairos.nnue")).map(|_| ()).unwrap();
    }

    #[test]
    fn file_round_trip() {
        let m = Model::random(7);
        let b = m.to_bytes();
        let m2 = Model::from_bytes(&b).unwrap();
        assert_eq!(m2.to_bytes(), b);
        assert!(Model::from_bytes(&b[..b.len() - 4]).is_err());
    }

    #[test]
    fn other_view_is_the_other_colours_features() {
        let mut s = start();
        let line = "(0T1)e2e3 (0T1)g8f6 (0T2)g1f3 (0T2)e7e6 (0T3)c2c3 (0T3)b8c6 (0T4)d1b3 (0T4)f6g4 (0T5)b3(0T1)f7 (1T1)e8f7";
        for mv in line.split(' ') {
            apply_uci_moves(&mut s, &format!("{} submit", mv)).unwrap();
            let h = s.get_board_size().1;
            for bi in boards(&s) {
                for view in [false, true] {
                    let (mut a, mut b) = ([0u16; MAX_BOARD_FEATURES], [0u16; MAX_BOARD_FEATURES]);
                    let (n, m) = (board_features(bi.board, h, view, &mut a), board_features(bi.board, h, !view, &mut b));
                    let mut mapped: Vec<u16> = a[..n].iter().map(|&f| other_view(f, h)).collect();
                    let mut direct = b[..m].to_vec();
                    mapped.sort();
                    direct.sort();
                    assert_eq!(mapped, direct, "after {}", mv);
                }
            }
        }
    }

    #[test]
    fn views_mirror_the_start_position() {
        // The standard start position looks the same from both sides.
        let s = start();
        let (t, c) = s.get_timeline_end(0);
        let b = s.board(0, t, c);
        let h = s.get_board_size().1;
        let (mut w, mut k) = ([0u16; MAX_BOARD_FEATURES], [0u16; MAX_BOARD_FEATURES]);
        let (nw, nk) = (board_features(b, h, false, &mut w), board_features(b, h, true, &mut k));
        assert_eq!(nw, nk);
        let (mut w, mut k) = (w[..nw].to_vec(), k[..nk].to_vec());
        w.sort();
        k.sort();
        assert_eq!(w, k);
    }

    /// The reference: every board refreshed from its features, no cache.
    fn reference(m: &Model, s: &State, sd: &Sides) -> i32 {
        let h = s.get_board_size().1;
        let stm = s.get_present().1;
        let feats: Vec<(u8, Vec<u16>, Vec<u16>)> = boards(s)
            .map(|bi| {
                let (mut own, mut other) = ([0u16; MAX_BOARD_FEATURES], [0u16; MAX_BOARD_FEATURES]);
                let n = board_features(bi.board, h, stm, &mut own);
                let k = board_features(bi.board, h, !stm, &mut other);
                (bi.role, own[..n].to_vec(), other[..k].to_vec())
            })
            .collect();
        let refs: Vec<(u8, &[u16], &[u16])> = feats.iter().map(|(r, o, t)| (*r, &o[..], &t[..])).collect();
        let at: Vec<_> = boards(s).map(|bi| linked(s, &bi)).collect();
        let (a, z) = s.get_active_range();
        let past: Vec<Vec<Board>> = (a..=z)
            .map(|l| {
                let (t, c) = s.get_timeline_end(l);
                let v = 2 * t + c as i32;
                let boards = (1..).map_while(|back| s.get_board_ptr(l, (v - back) >> 1, (v - back) & 1 != 0));
                boards.map(|b| { let mut f = [0u16; MAX_BOARD_FEATURES]; let n = board_features(b, h, stm, &mut f); board_of(&f[..n]) }).collect()
            })
            .collect();
        m.evaluate_features(h, &refs, &at, &dense(sd, s), Some(&past))
    }

    #[test]
    fn kernels_match_scalar() {
        let m = Model::random(11);
        let mut z = 5u32;
        let mut r = move || {
            z = z.wrapping_mul(1664525).wrapping_add(1013904223);
            z >> 8
        };
        for _ in 0..200 {
            let a: Vec<u8> = (0..2 * ACC).map(|_| if r() % 3 == 0 { 0 } else { (r() % 128) as u8 }).collect();
            let (mut s1, mut s2) = (vec![7i32; 32], vec![7i32; 32]);
            kernels::chunks4(&a, &m.l2_c, &mut s1);
            kernels::chunks4_scalar(&a, &m.l2_c, &mut s2);
            assert_eq!(s1, s2);
            let x: Vec<i16> = (0..INPUTS).map(|_| if r() % 2 == 0 { 0 } else { (r() % 65535) as i32 - 32767 } as i16).collect();
            let (mut s1, mut s2) = (vec![-3i32; 32], vec![-3i32; 32]);
            kernels::pairs(&x, &m.head_p, &mut s1);
            kernels::pairs_scalar(&x, &m.head_p, &mut s2);
            assert_eq!(s1, s2);
        }
    }

    #[test]
    fn cached_and_incremental_match_the_reference() {
        let m = Model::random(3);
        let mut s = start();
        let mut cache = Cache::new();
        // Captures, a travel that creates a timeline (5.Qb3>>x(0T1)f7+) and moves on both lines.
        let line = "(0T1)e2e3 (0T1)g8f6 (0T2)g1f3 (0T2)e7e6 (0T3)c2c3 (0T3)b8c6 (0T4)d1b3 (0T4)f6g4 (0T5)b3(0T1)f7 (1T1)e8f7 (1T2)g1h3 (1T2)g7g6 (1T3)e2e3 (1T3)a7a6 (1T4)h3g5 (1T4)f7e8";
        for mv in line.split(' ') {
            apply_uci_moves(&mut s, &format!("{} submit", mv)).unwrap();
            let sd = hce::sides(&s);
            let a = m.evaluate(&s, &sd, &mut cache);
            assert_eq!(a, m.evaluate(&s, &sd, &mut Cache::new()), "after {}", mv);
            assert_eq!(a, reference(&m, &s, &sd), "after {}", mv);
        }
        // Up to 15 timelines.
        for line in include_str!("../../data/bench_timeline.g").lines().filter(|l| l.starts_with("G ")) {
            let s = crate::core::perft::parse_g_line(line).unwrap();
            let sd = hce::sides(&s);
            let a = m.evaluate(&s, &sd, &mut cache);
            assert_eq!(a, m.evaluate(&s, &sd, &mut cache), "again: {}", line);
            assert_eq!(a, reference(&m, &s, &sd), "{}", line);
        }
    }
}
