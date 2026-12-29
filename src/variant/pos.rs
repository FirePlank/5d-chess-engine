//! Positions and rules of the rule variants (Atomic 5D, Duck 5D, Hex 5D), mirroring the site's
//! variant core (5d-chess-lab `static/js/variants/core/rules.js` and the variants' rulesets),
//! which is the source of truth: every function here names the JS function it follows.
//!
//! The model is the core's: two seats, board index `v` belongs to seat `v % 2`, one step in time
//! is two boards, timelines are numbered `l` (with `even` positions storing -0 as -1). A board is
//! a mailbox of up to [`MAXSQ`] squares (`y * w + x`), so the hexagonal board (11 x 13 with a mask
//! of 91 cells) fits as well as the square ones. Rule switches are the [`Rules`] trait's
//! constants: every function that depends on them is generic and monomorphised per variant.

use std::sync::Arc;

pub const MAXSQ: usize = 144;

// Piece codes: kind in bits 0-3, seat in bit 4, moved in bit 5. 0 is an empty square.
pub const P: u8 = 1;
pub const N: u8 = 2;
pub const B: u8 = 3;
pub const R: u8 = 4;
pub const Q: u8 = 5;
pub const K: u8 = 6;
pub const C: u8 = 7;
pub const U: u8 = 8;
pub const D: u8 = 9;
pub const S: u8 = 10;
pub const DUCK: u8 = 15;
pub const SEAT1: u8 = 0x10;
pub const MOVED: u8 = 0x20;
pub const LETTERS: &[u8; 11] = b".pnbrqkcuds";

#[inline(always)]
pub const fn kind(c: u8) -> u8 {
    c & 15
}
#[inline(always)]
pub const fn seat(c: u8) -> usize {
    ((c >> 4) & 1) as usize
}
#[inline(always)]
pub const fn moved(c: u8) -> bool {
    c & MOVED != 0
}
#[inline(always)]
pub const fn piece(k: u8, s: usize) -> u8 {
    k | if s == 1 { SEAT1 } else { 0 }
}
/// Whether a piece of seat `s` may capture `q` (the core's `capturable`): anyone's but its own;
/// never the duck.
#[inline(always)]
pub const fn capturable(s: usize, q: u8) -> bool {
    q != 0 && kind(q) != DUCK && seat(q) != s
}

/// What a game's stalemate (no legal turn) does (the ruleset's `stalemate`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stalemate {
    /// A draw (Atomic).
    Draw,
    /// The player without a legal turn wins (Duck).
    Win,
    /// The player without a legal turn is out, so the other wins (Hex: Gliński's 3/4).
    Out,
    /// The standard game's exiled-kings rule (Atomic, as the site's ruleset since 2026-12-15): a
    /// side whose royals on the latest boards are all on inactive timelines loses; if both or
    /// neither are, a draw.
    Exiled,
}

/// A rule variant: its switches as constants, so each one's code is compiled on its own.
pub trait Rules: Copy + Default + Send + Sync + 'static {
    const NAME: &'static str;
    /// Captures explode (Atomic 5D).
    const ATOMIC: bool = false;
    /// Each board a move creates gets a duck placement (Duck 5D).
    const DUCK: bool = false;
    /// The board's own geometry (Hex 5D: Gliński's vectors, hexagonal pawns, no castling).
    const HEX: bool = false;
    /// Check `'next'`: a turn may not leave a royal the next player can capture.
    const CHECK: bool = false;
    const STALEMATE: Stalemate;
    const CASTLING: bool = !Self::HEX;
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Atomic;
#[derive(Clone, Copy, Default, Debug)]
pub struct Duck;
#[derive(Clone, Copy, Default, Debug)]
pub struct Hex;
impl Rules for Atomic {
    const NAME: &'static str = "atomic";
    const ATOMIC: bool = true;
    const STALEMATE: Stalemate = Stalemate::Exiled;
}
impl Rules for Duck {
    const NAME: &'static str = "duck";
    const DUCK: bool = true;
    const STALEMATE: Stalemate = Stalemate::Win;
}
impl Rules for Hex {
    const NAME: &'static str = "hex";
    const HEX: bool = true;
    const CHECK: bool = true;
    const STALEMATE: Stalemate = Stalemate::Out;
}

pub type V4 = [i32; 4]; // dx, dy, dt (in rounds), dl

/// The board's shape and the pieces' vectors.
pub struct Geo {
    pub w: i32,
    pub h: i32,
    pub on: [bool; MAXSQ],
    pub promo: [[bool; MAXSQ]; 2],
    pub home: [[bool; MAXSQ]; 2],
    pub slides: [Vec<V4>; 16],
    pub leaps: [Vec<V4>; 16],
    /// Hex pawns' capture steps per seat.
    pub pawn_caps: [[(i32, i32); 2]; 2],
    /// Every cell's distance from the board's centre (in the board's own steps), for the eval.
    pub centre: [i32; MAXSQ],
    pub cells: usize,
    /// Gliński's vectors and pawns (Hex 5D).
    pub hex: bool,
}

impl Geo {
    #[inline(always)]
    pub fn on_xy(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.h && self.on[(y * self.w + x) as usize]
    }
    #[inline(always)]
    pub fn idx(&self, x: i32, y: i32) -> usize {
        (y * self.w + x) as usize
    }
    #[inline(always)]
    pub fn xy(&self, i: usize) -> (i32, i32) {
        let x = i as i32 % self.w;
        (x, i as i32 / self.w)
    }

    /// The square board's vectors (the core's ROOK, BISHOP, QUEEN, KNIGHT...); `promo` and `home`
    /// masks as given (standard pawns ignore `home`).
    pub fn new(w: i32, h: i32, on: [bool; MAXSQ], promo: [[bool; MAXSQ]; 2], home: [[bool; MAXSQ]; 2], hex: bool) -> Geo {
        let mut g = Geo {
            w,
            h,
            on,
            promo,
            home,
            slides: Default::default(),
            leaps: Default::default(),
            pawn_caps: [[(-1, 0), (1, 1)], [(1, 0), (-1, -1)]],
            centre: [0; MAXSQ],
            cells: 0,
            hex,
        };
        if hex {
            g.hex_vectors();
        } else {
            g.square_vectors();
        }
        g.cells = (0..(w * h) as usize).filter(|&i| on[i]).count();
        // Centre distance: the board's own king steps from the middle cell(s).
        let (cx, cy) = (w - 1, h - 1); // doubled coordinates of the centre
        for i in 0..(w * h) as usize {
            let (x, y) = g.xy(i);
            let (dx, dy) = ((2 * x - cx).abs(), (2 * y - cy).abs());
            g.centre[i] = if hex {
                // Hex lattice: up (0,1), up-right (1,1), down-right (1,0): distance of (dx, dy)
                // in doubled units, with the centre at f6 = (5, 6) exactly.
                let (ex, ey) = (x - 5, y - 6);
                if ex.signum() == ey.signum() { ex.abs().max(ey.abs()) } else { ex.abs() + ey.abs() }
            } else {
                (dx.max(dy) + 1) / 2
            };
        }
        g
    }

    fn square_vectors(&mut self) {
        let mut all = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dt in -1..=1 {
                    for dl in -1..=1 {
                        if dx != 0 || dy != 0 || dt != 0 || dl != 0 {
                            all.push([dx, dy, dt, dl]);
                        }
                    }
                }
            }
        }
        let nz = |d: &V4| d.iter().filter(|&&c| c != 0).count();
        let by = |n: usize| all.iter().filter(|d| nz(d) == n).copied().collect::<Vec<_>>();
        let mut knight = Vec::new();
        for a in 0..4 {
            for b in 0..4 {
                if a == b {
                    continue;
                }
                for sa in [-2, 2] {
                    for sb in [-1, 1] {
                        let mut d = [0; 4];
                        d[a] = sa;
                        d[b] = sb;
                        knight.push(d);
                    }
                }
            }
        }
        self.slides[R as usize] = by(1);
        self.slides[B as usize] = by(2);
        self.slides[U as usize] = by(3);
        self.slides[D as usize] = by(4);
        self.slides[Q as usize] = all.clone();
        self.slides[S as usize] = by(1).into_iter().chain(by(2)).collect();
        self.leaps[N as usize] = knight;
        self.leaps[K as usize] = all.clone();
        self.leaps[C as usize] = all;
    }

    /// Gliński's vectors in 5D (hex/ruleset.js `geo`): weights edge 1, corner 2, T 1, L 1.
    fn hex_vectors(&mut self) {
        const ORTH: [(i32, i32); 6] = [(0, 1), (1, 1), (1, 0), (0, -1), (-1, -1), (-1, 0)];
        let diag: Vec<(i32, i32)> = (0..6).map(|i| (ORTH[i].0 + ORTH[(i + 1) % 6].0, ORTH[i].1 + ORTH[(i + 1) % 6].1)).collect();
        let mut all: Vec<(V4, i32)> = Vec::new();
        let mut sp: Vec<((i32, i32), i32)> = vec![((0, 0), 0)];
        sp.extend(ORTH.iter().map(|&d| (d, 1)));
        sp.extend(diag.iter().map(|&d| (d, 2)));
        for ((x, y), w) in sp {
            for dt in -1..=1 {
                for dl in -1..=1 {
                    let weight = w + i32::abs(dt) + i32::abs(dl);
                    if weight != 0 {
                        all.push(([x, y, dt, dl], weight));
                    }
                }
            }
        }
        let by = |f: &dyn Fn(i32) -> bool| all.iter().filter(|a| f(a.1)).map(|a| a.0).collect::<Vec<_>>();
        let mut axes: Vec<V4> = ORTH.iter().map(|&(x, y)| [x, y, 0, 0]).collect();
        axes.extend([[0, 0, 1, 0], [0, 0, -1, 0], [0, 0, 0, 1], [0, 0, 0, -1]]);
        let mut knight: Vec<V4> = Vec::new();
        for i in 0..axes.len() {
            for j in 0..axes.len() {
                let (a, b) = (axes[i], axes[j]);
                let (sa, sb) = (i < 6, j < 6);
                if i == j {
                    continue;
                }
                if sa && sb {
                    let diff = (j + 6 - i) % 6;
                    if diff != 1 && diff != 5 {
                        continue;
                    }
                } else if !sa && !sb && ((a[2] != 0 && b[2] != 0) || (a[3] != 0 && b[3] != 0)) {
                    continue;
                }
                let d = [2 * a[0] + b[0], 2 * a[1] + b[1], 2 * a[2] + b[2], 2 * a[3] + b[3]];
                if !knight.contains(&d) {
                    knight.push(d);
                }
            }
        }
        self.slides[R as usize] = by(&|w| w == 1);
        self.slides[B as usize] = by(&|w| w == 2);
        self.slides[U as usize] = by(&|w| w == 3);
        self.slides[D as usize] = by(&|w| w == 4);
        self.slides[Q as usize] = by(&|_| true);
        self.slides[S as usize] = by(&|w| w <= 2);
        self.leaps[N as usize] = knight;
        self.leaps[K as usize] = by(&|_| true);
        self.leaps[C as usize] = by(&|_| true);
    }
}

// ------------------------------------------------------------------ hashing

const fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

static ZOB: [u64; MAXSQ * 64] = {
    let mut t = [0u64; MAXSQ * 64];
    let mut i = 0;
    while i < MAXSQ * 64 {
        t[i] = if i % 64 == 0 { 0 } else { splitmix((i as u64).wrapping_mul(0x2545f4914f6cdd1d).wrapping_add(7)) };
        i += 1;
    }
    t
};

#[inline(always)]
fn zob(sq: usize, code: u8) -> u64 {
    ZOB[sq * 64 + (code & 63) as usize]
}

/// A board's place in the position's hash.
#[inline(always)]
fn place_hash(h: u64, l: i32, v: i32) -> u64 {
    splitmix(h ^ ((l as u64) << 40) ^ ((v as u64) << 8) ^ 0x51ed)
}

// ------------------------------------------------------------------ boards and positions

#[derive(Clone)]
pub struct Board {
    pub sq: [u8; MAXSQ],
    pub hash: u64,
    /// Each seat's king square: NO_SQ for none, MANY_KINGS for several (a king that travelled
    /// to a board with its own king); kept by `set` and `rehash`, for the royal-capture test.
    pub kings: [u8; 2],
}

impl Board {
    pub fn empty() -> Board {
        Board { sq: [0; MAXSQ], hash: 0, kings: [NO_SQ; 2] }
    }
    #[inline(always)]
    pub fn set(&mut self, i: usize, c: u8) {
        let old = self.sq[i];
        self.hash ^= zob(i, old) ^ zob(i, c);
        self.sq[i] = c;
        if old != 0 && kind(old) == K {
            self.find_king(seat(old));
        }
        if c != 0 && kind(c) == K {
            self.find_king(seat(c));
        }
    }
    fn find_king(&mut self, t: usize) {
        let mut k = NO_SQ;
        for (i, &q) in self.sq.iter().enumerate() {
            if q != 0 && kind(q) == K && seat(q) == t {
                if k != NO_SQ {
                    self.kings[t] = MANY_KINGS;
                    return;
                }
                k = i as u8;
            }
        }
        self.kings[t] = k;
    }
    pub fn rehash(&mut self) {
        self.hash = 0;
        for i in 0..MAXSQ {
            self.hash ^= zob(i, self.sq[i]);
        }
        self.find_king(0);
        self.find_king(1);
    }
}

#[derive(Clone)]
pub struct Line {
    pub start: i32,
    pub boards: Vec<Board>,
    pub creator: i8,
}

impl Line {
    #[inline(always)]
    pub fn end(&self) -> i32 {
        self.start + self.boards.len() as i32 - 1
    }
    #[inline(always)]
    pub fn last(&self) -> &Board {
        self.boards.last().unwrap()
    }
}

/// A royal lost on an inactive timeline, counted once it is active (the core's `sleepLoss`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sleep {
    pub seat: u8,
    pub by: u8,
    pub l: i32,
}

/// The end of a game: `Some(seat)` wins, `None` a draw.
pub type Over = Option<u8>;

/// Timelines run from -LOFF to LOFF - 1.
pub const LOFF: i32 = 256;

#[derive(Clone)]
pub struct Pos {
    pub geo: Arc<Geo>,
    lines: Vec<Option<Line>>,
    pub lmin: i32,
    pub lmax: i32,
    pub even: bool,
    pub alive: [bool; 2],
    pub over: Option<Over>,
    pub sleeping: Vec<Sleep>,
    /// Duck placements asked for: (l, v) of each board, the first to be placed first.
    pub pending: Vec<(i32, i32)>,
    /// Atomic: a branching capture spares kings (games from 2026-12-13 on).
    pub branch_spares: bool,
    /// Atomic (proposed shield rule): a capture on a created timeline's first board spares kings.
    pub young_spares: bool,
    /// Atomic: the blast is a plus (the capture square and its 4 orthogonal neighbours), not 3x3.
    pub plus_blast: bool,
    /// Games created before kings taken on inactive timelines counted at once: such a loss waits
    /// ("sleeping") until its timeline is active. Off: a king taken anywhere ends the game.
    pub royals_sleep: bool,
    pub hash: u64,
}

/// A move: from (fl, fv, fs) to (tl, tv, ts), squares as indices.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Move {
    pub fl: i32,
    pub fv: i32,
    pub fs: u8,
    pub tl: i32,
    pub tv: i32,
    pub ts: u8,
    /// The piece captured (0: none).
    pub cap: u8,
    /// En passant: the square of the pawn taken (255: none).
    pub ep: u8,
    /// Castling: the rook's square and where it goes (255: none).
    pub rook_from: u8,
    pub rook_to: u8,
}

pub const NO_SQ: u8 = 255;
/// Board::kings: several kings of the seat on the board.
pub const MANY_KINGS: u8 = 254;

impl Move {
    #[inline(always)]
    pub fn same_board(&self) -> bool {
        self.fl == self.tl && self.fv == self.tv
    }
}

/// One step of a turn: a move, a duck placement, or the submit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Move(Move),
    Place(i32, i32, u8),
    Submit,
}

/// What `apply`, `place` and `submit` changed, for `undo`.
pub struct Undo {
    appended: [i32; 2],
    n_appended: u8,
    created: Option<i32>,
    replaced: Option<(i32, Board)>,
    lmin: i32,
    lmax: i32,
    alive: [bool; 2],
    over: Option<Over>,
    sleeping: Option<Vec<Sleep>>,
    pending: Option<Vec<(i32, i32)>>,
    hash: u64,
}

impl Undo {
    fn new(p: &Pos) -> Undo {
        Undo {
            appended: [0; 2],
            n_appended: 0,
            created: None,
            replaced: None,
            lmin: p.lmin,
            lmax: p.lmax,
            alive: p.alive,
            over: p.over,
            sleeping: if p.sleeping.is_empty() { None } else { Some(p.sleeping.clone()) },
            pending: if p.pending.is_empty() { None } else { Some(p.pending.clone()) },
            hash: p.hash,
        }
    }
}

#[inline(always)]
pub const fn seat_of(v: i32) -> usize {
    (v & 1) as usize
}
/// Pawn direction in y, timeline direction (`ldir`) and branch side of each seat.
pub const FWD: [i32; 2] = [1, -1];
pub const LDIR: [i32; 2] = [-1, 1];

impl Pos {
    /// A position from its timelines: (l, start, creator, boards).
    pub fn new(geo: Arc<Geo>, even: bool, lines: Vec<(i32, i32, i8, Vec<Board>)>) -> Pos {
        let mut p = Pos {
            geo,
            lines: vec![None; 2 * LOFF as usize],
            lmin: i32::MAX,
            lmax: i32::MIN,
            even,
            alive: [true; 2],
            over: None,
            sleeping: Vec::new(),
            pending: Vec::new(),
            branch_spares: true,
            young_spares: false,
            plus_blast: false,
            royals_sleep: false,
            hash: 0,
        };
        for (l, start, creator, mut boards) in lines {
            for b in boards.iter_mut() {
                b.rehash();
            }
            p.lmin = p.lmin.min(l);
            p.lmax = p.lmax.max(l);
            p.lines[(l + LOFF) as usize] = Some(Line { start, boards, creator });
        }
        p.rehash();
        p
    }

    pub fn rehash(&mut self) {
        let mut h = 0;
        for l in self.lmin..=self.lmax {
            if let Some(line) = self.line(l) {
                for (j, b) in line.boards.iter().enumerate() {
                    h ^= place_hash(b.hash, l, line.start + j as i32);
                }
            }
        }
        self.hash = h;
    }

    #[inline(always)]
    pub fn line(&self, l: i32) -> Option<&Line> {
        if !(-LOFF..LOFF).contains(&l) {
            return None;
        }
        self.lines[(l + LOFF) as usize].as_ref()
    }
    #[inline(always)]
    fn line_mut(&mut self, l: i32) -> &mut Line {
        self.lines[(l + LOFF) as usize].as_mut().unwrap()
    }
    /// The timelines' numbers, lowest first.
    pub fn line_ids(&self) -> impl Iterator<Item = i32> + '_ {
        (self.lmin..=self.lmax).filter(|&l| self.line(l).is_some())
    }
    #[inline(always)]
    pub fn board_at(&self, l: i32, v: i32) -> Option<&Board> {
        let line = self.line(l)?;
        if v < line.start {
            return None;
        }
        line.boards.get((v - line.start) as usize)
    }
    /// The core's `at`: None off the multiverse, else the square's code.
    #[inline(always)]
    fn at(&self, l: i32, v: i32, x: i32, y: i32) -> Option<u8> {
        if !self.geo.on_xy(x, y) {
            return None;
        }
        self.board_at(l, v).map(|b| b.sq[self.geo.idx(x, y)])
    }
    #[inline(always)]
    pub fn line_end(&self, l: i32) -> i32 {
        self.line(l).map(|x| x.end()).unwrap_or(i32::MIN)
    }

    // ------------------------------------------------------------------ the present

    /// The active timelines' range (the core's `rangeOf`).
    pub fn active_range_of(lmin: i32, lmax: i32, even: bool) -> (i32, i32) {
        if even {
            let (p, n) = (lmax, -lmin - 1);
            (-1 - n.min(p + 1), p.min(n + 1))
        } else {
            let (p, n) = (lmax, -lmin);
            (-(n.min(p + 1)), p.min(n + 1))
        }
    }
    #[inline(always)]
    pub fn active_range(&self) -> (i32, i32) {
        Self::active_range_of(self.lmin, self.lmax, self.even)
    }
    #[inline(always)]
    pub fn is_active(&self, l: i32) -> bool {
        let (a, b) = self.active_range();
        l >= a && l <= b && self.line(l).is_some()
    }
    /// The present: the earliest latest board among the active timelines.
    pub fn present_v(&self) -> i32 {
        let (a, b) = self.active_range();
        let mut p = i32::MAX;
        for l in a.max(self.lmin)..=b.min(self.lmax) {
            if let Some(line) = self.line(l) {
                p = p.min(line.end());
            }
        }
        p
    }
    #[inline(always)]
    pub fn to_move(&self) -> usize {
        seat_of(self.present_v())
    }
    /// Timelines `seat` must move on now (the present's, active), lowest first.
    pub fn must(&self, seat: usize) -> Vec<i32> {
        let pv = self.present_v();
        self.line_ids().filter(|&l| {
            let e = self.line_end(l);
            seat_of(e) == seat && e == pv && self.is_active(l)
        }).collect()
    }
    pub fn first_must(&self, seat: usize) -> Option<i32> {
        let pv = self.present_v();
        self.line_ids().find(|&l| {
            let e = self.line_end(l);
            seat_of(e) == seat && e == pv && self.is_active(l)
        })
    }
    /// Timelines whose latest board is `seat`'s but need not move.
    pub fn may(&self, seat: usize) -> Vec<i32> {
        let pv = self.present_v();
        self.line_ids().filter(|&l| {
            let e = self.line_end(l);
            seat_of(e) == seat && !(e == pv && self.is_active(l))
        }).collect()
    }

    // ------------------------------------------------------------------ moves

    /// The moves of the piece at (l, v, i) (the core's `pieceMoves`), before the variant's filter.
    pub fn piece_moves<RU: Rules>(&self, l: i32, v: i32, i: usize, out: &mut Vec<Move>) {
        let Some(b) = self.board_at(l, v) else { return };
        let pc = b.sq[i];
        if pc == 0 || kind(pc) == DUCK {
            return;
        }
        let s = seat(pc);
        let g = &*self.geo;
        let (x, y) = g.xy(i);
        let k = kind(pc);
        let mk = |tl: i32, tv: i32, tx: i32, ty: i32, cap: u8| Move {
            fl: l,
            fv: v,
            fs: i as u8,
            tl,
            tv,
            ts: g.idx(tx, ty) as u8,
            cap,
            ep: NO_SQ,
            rook_from: NO_SQ,
            rook_to: NO_SQ,
        };
        if k == P {
            let fy = FWD[s];
            if RU::HEX {
                if self.at(l, v, x, y + fy) == Some(0) {
                    out.push(mk(l, v, x, y + fy, 0));
                    if g.home[s][i] && self.at(l, v, x, y + 2 * fy) == Some(0) {
                        out.push(mk(l, v, x, y + 2 * fy, 0));
                    }
                }
                for (cx, cy) in g.pawn_caps[s] {
                    if let Some(q) = self.at(l, v, x + cx, y + cy) {
                        if capturable(s, q) {
                            out.push(mk(l, v, x + cx, y + cy, q));
                        }
                    }
                }
                if let Some(prev) = self.board_at(l, v - 1) {
                    for (cx, cy) in g.pawn_caps[s] {
                        let (tx, ty) = (x + cx, y + cy);
                        if self.at(l, v, tx, ty) != Some(0) {
                            continue;
                        }
                        let e = 1 - s;
                        let ey = FWD[e];
                        let (ax, ay, ox, oy) = (tx, ty + ey, tx, ty - ey);
                        let Some(q) = self.at(l, v, ax, ay) else { continue };
                        if q == 0 || kind(q) != P || seat(q) != e || !g.on_xy(ox, oy) {
                            continue;
                        }
                        let po = prev.sq[g.idx(ox, oy)];
                        let pq = prev.sq[g.idx(ax, ay)];
                        if po == 0 || kind(po) != P || seat(po) != e || pq != 0 || prev.sq[g.idx(tx, ty)] != 0 || self.at(l, v, ox, oy) != Some(0) {
                            continue;
                        }
                        let mut m = mk(l, v, tx, ty, q);
                        m.ep = g.idx(ax, ay) as u8;
                        out.push(m);
                    }
                }
            } else {
                if self.at(l, v, x, y + fy) == Some(0) {
                    out.push(mk(l, v, x, y + fy, 0));
                    if !moved(pc) && self.at(l, v, x, y + 2 * fy) == Some(0) {
                        out.push(mk(l, v, x, y + 2 * fy, 0));
                    }
                }
                for side in [-1, 1] {
                    if let Some(q) = self.at(l, v, x + side, y + fy) {
                        if capturable(s, q) {
                            out.push(mk(l, v, x + side, y + fy, q));
                        }
                    }
                }
                if let Some(prev) = self.board_at(l, v - 1) {
                    for side in [-1, 1] {
                        let (ax, ay) = (x + side, y);
                        let Some(q) = self.at(l, v, ax, ay) else { continue };
                        if q == 0 || kind(q) != P || !capturable(s, q) {
                            continue;
                        }
                        let (tx, ty, ox, oy) = (ax, ay + fy, ax, ay + 2 * fy);
                        if !g.on_xy(ox, oy) || self.at(l, v, tx, ty) != Some(0) || self.at(l, v, ox, oy) != Some(0) {
                            continue;
                        }
                        let (pq, pt, po) = (prev.sq[g.idx(ax, ay)], prev.sq[g.idx(tx, ty)], prev.sq[g.idx(ox, oy)]);
                        if pq != 0 || pt != 0 || po == 0 || kind(po) != P || moved(po) || seat(po) != seat(q) {
                            continue;
                        }
                        let mut m = mk(l, v, tx, ty, q);
                        m.ep = g.idx(ax, ay) as u8;
                        out.push(m);
                    }
                }
            }
            // Through timelines: one forward (two if unmoved, through an empty square),
            // captures one forward and one step in time.
            let dl = LDIR[s];
            if self.at(l + dl, v, x, y) == Some(0) {
                out.push(mk(l + dl, v, x, y, 0));
                if !moved(pc) && self.at(l + 2 * dl, v, x, y) == Some(0) {
                    out.push(mk(l + 2 * dl, v, x, y, 0));
                }
            }
            for dt in [-1, 1] {
                if let Some(q) = self.at(l + dl, v + 2 * dt, x, y) {
                    if capturable(s, q) {
                        out.push(mk(l + dl, v + 2 * dt, x, y, q));
                    }
                }
            }
            return;
        }
        let leaps = &g.leaps[k as usize];
        if !leaps.is_empty() {
            for &[dx, dy, dt, dl] in leaps {
                match self.at(l + dl, v + 2 * dt, x + dx, y + dy) {
                    None => {}
                    Some(0) => out.push(mk(l + dl, v + 2 * dt, x + dx, y + dy, 0)),
                    Some(q) => {
                        if capturable(s, q) {
                            out.push(mk(l + dl, v + 2 * dt, x + dx, y + dy, q))
                        }
                    }
                }
            }
            if RU::CASTLING && k == K && !moved(pc) {
                self.castles(b, l, v, x, y, s, out);
            }
            return;
        }
        for &[dx, dy, dt, dl] in &g.slides[k as usize] {
            let mut j = 1;
            loop {
                let (tl, tv, tx, ty) = (l + dl * j, v + 2 * dt * j, x + dx * j, y + dy * j);
                match self.at(tl, tv, tx, ty) {
                    None => break,
                    Some(0) => out.push(mk(tl, tv, tx, ty, 0)),
                    Some(q) => {
                        if capturable(s, q) {
                            out.push(mk(tl, tv, tx, ty, q));
                        }
                        break;
                    }
                }
                j += 1;
            }
        }
    }

    /// Castling along the back line (the core's `castles`; no check test: these variants have
    /// no check where they castle).
    fn castles(&self, b: &Board, l: i32, v: i32, x: i32, y: i32, s: usize, out: &mut Vec<Move>) {
        let g = &*self.geo;
        for d in [-1, 1] {
            let mut i = 1;
            loop {
                let cx = x + d * i;
                if !g.on_xy(cx, y) {
                    i = 0;
                    break;
                }
                if b.sq[g.idx(cx, y)] != 0 {
                    break;
                }
                i += 1;
            }
            if i < 2 {
                continue;
            }
            let rook = b.sq[g.idx(x + d * i, y)];
            if rook == 0 || kind(rook) != R || seat(rook) != s || moved(rook) {
                continue;
            }
            out.push(Move {
                fl: l,
                fv: v,
                fs: g.idx(x, y) as u8,
                tl: l,
                tv: v,
                ts: g.idx(x + 2 * d, y) as u8,
                cap: 0,
                ep: NO_SQ,
                rook_from: g.idx(x + d * i, y) as u8,
                rook_to: g.idx(x + d, y) as u8,
            });
        }
    }

    /// Whether a move lands on a board that isn't its timeline's latest (it branches).
    #[inline(always)]
    pub fn branches(&self, m: &Move) -> bool {
        self.line_end(m.tl) != m.tv
    }

    /// Atomic: whether capture `m`'s blast spares kings (and it may not take one): it branches,
    /// or (the shield rule) it lands on the first board of a timeline a move created.
    #[inline]
    pub fn spares_kings(&self, m: &Move) -> bool {
        (self.branch_spares && self.branches(m))
            || (self.young_spares && self.line(m.tl).is_some_and(|l| l.creator >= 0 && l.start == m.tv))
    }

    /// The variant's filter (the ruleset's `filterMove`): Atomic's kings never capture, and no
    /// capture may blow up the mover's own king.
    #[inline]
    pub fn allowed<RU: Rules>(&self, m: &Move) -> bool {
        if !RU::ATOMIC || m.cap == 0 {
            return true;
        }
        let pc = self.board_at(m.fl, m.fv).unwrap().sq[m.fs as usize];
        if kind(pc) == K {
            return false;
        }
        if self.spares_kings(m) {
            return kind(m.cap) != K;
        }
        let g = &*self.geo;
        let target = self.board_at(m.tl, m.tv).unwrap();
        let (x2, y2) = g.xy(m.ts as usize);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if (dx == 0 && dy == 0) || !g.on_xy(x2 + dx, y2 + dy) || (self.plus_blast && dx != 0 && dy != 0) {
                    continue;
                }
                let q = target.sq[g.idx(x2 + dx, y2 + dy)];
                if q != 0 && kind(q) == K && seat(q) == seat(pc) {
                    return false;
                }
            }
        }
        true
    }

    /// Every allowed move of `seat` from its latest boards (the core's `seatMoves`), each passed
    /// to `f` (which returns whether to keep it).
    pub fn seat_moves<RU: Rules>(&self, s: usize, out: &mut Vec<Move>, mut keep: impl FnMut(&Pos, &Move) -> bool) {
        if !self.alive[s] || self.over.is_some() || !self.pending.is_empty() {
            return;
        }
        let mut buf = Vec::new();
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            if seat_of(e) != s {
                continue;
            }
            let b = line.last();
            for i in 0..(self.geo.w * self.geo.h) as usize {
                let pc = b.sq[i];
                if pc == 0 || kind(pc) == DUCK || seat(pc) != s {
                    continue;
                }
                buf.clear();
                self.piece_moves::<RU>(l, e, i, &mut buf);
                for m in buf.iter() {
                    if self.allowed::<RU>(m) && keep(self, m) {
                        out.push(*m);
                    }
                }
            }
        }
    }

    /// The moves of the pieces on one latest board (allowed ones).
    pub fn board_moves<RU: Rules>(&self, l: i32, out: &mut Vec<Move>) {
        self.board_moves_f::<RU>(l, out, false);
    }

    /// `board_moves`, only captures with `caps` (quiescence), in the same order.
    pub fn board_moves_f<RU: Rules>(&self, l: i32, out: &mut Vec<Move>, caps: bool) {
        let Some(line) = self.line(l) else { return };
        let e = line.end();
        let s = seat_of(e);
        let b = line.last();
        for i in 0..(self.geo.w * self.geo.h) as usize {
            let pc = b.sq[i];
            if pc == 0 || kind(pc) == DUCK || seat(pc) != s {
                continue;
            }
            let n0 = out.len();
            self.piece_moves::<RU>(l, e, i, out);
            // In place, keeping the order (the captures' order doesn't depend on `caps`).
            let mut w = n0;
            for j in n0..out.len() {
                let m = out[j];
                if (!caps || m.cap != 0) && self.allowed::<RU>(&m) {
                    out[w] = m;
                    w += 1;
                }
            }
            out.truncate(w);
        }
    }

    /// The moves that make timeline `l`'s one move: from its latest board, or onto it from
    /// another board (findLegalTurn's `candidates`).
    pub fn candidates<RU: Rules>(&self, s: usize, l: i32, out: &mut Vec<Move>) {
        self.candidates_f::<RU>(s, l, out, false);
    }

    /// `candidates`, only captures with `caps` (quiescence), in the same order.
    pub fn candidates_f<RU: Rules>(&self, s: usize, l: i32, out: &mut Vec<Move>, caps: bool) {
        let v = self.line_end(l);
        if !self.alive[s] || self.over.is_some() || !self.pending.is_empty() {
            return;
        }
        // From the board itself, then onto it from the seat's other latest boards.
        self.board_moves_f::<RU>(l, out, caps);
        let mut buf = Vec::new();
        for l2 in self.lmin..=self.lmax {
            if l2 == l {
                continue;
            }
            let Some(line) = self.line(l2) else { continue };
            if seat_of(line.end()) != s {
                continue;
            }
            buf.clear();
            self.board_moves_f::<RU>(l2, &mut buf, caps);
            out.extend(buf.iter().filter(|m| m.tl == l && m.tv == v));
        }
    }

    /// Branches from boards other than `skip`'s that move the present back (findLegalTurn's
    /// `shifts`): a turn need not move on a timeline that had to move.
    pub fn shifts<RU: Rules>(&self, s: usize, skip: Option<i32>, out: &mut Vec<Move>) {
        let pv = self.present_v();
        let nl = if s == 0 { self.lmax + 1 } else { self.lmin - 1 };
        let (lmin, lmax) = (self.lmin.min(nl), self.lmax.max(nl));
        let (a, b) = Self::active_range_of(lmin, lmax, self.even);
        let mut others = i32::MAX;
        for l in a.max(self.lmin)..=b.min(self.lmax) {
            if let Some(line) = self.line(l) {
                others = others.min(line.end());
            }
        }
        let nl_active = nl >= a && nl <= b;
        if others == pv && !nl_active {
            return;
        }
        self.seat_moves::<RU>(s, out, |p, m| {
            Some(m.fl) != skip && !m.same_board() && p.line_end(m.tl) != m.tv && (others != pv || m.tv + 1 < pv)
        });
    }

    // ------------------------------------------------------------------ making moves

    fn append(&mut self, l: i32, b: Board, u: &mut Undo) {
        let line = self.line_mut(l);
        let v = line.start + line.boards.len() as i32;
        line.boards.push(b);
        let h = line.boards.last().unwrap().hash;
        self.hash ^= place_hash(h, l, v);
        u.appended[u.n_appended as usize] = l;
        u.n_appended += 1;
    }

    /// The position after move `m` by the seat to move on its board (the core's `applyMove`,
    /// with the variant's `onCapture` and `afterMove`).
    pub fn apply<RU: Rules>(&mut self, m: &Move) -> Undo {
        let mut u = Undo::new(self);
        let g = self.geo.clone();
        let src = self.board_at(m.fl, m.fv).unwrap().clone();
        let pc = src.sq[m.fs as usize];
        let s = seat(pc);
        let mut mv = pc | MOVED;
        if kind(mv) == P && g.promo[s][m.ts as usize] {
            mv = (mv & !15) | Q;
        }
        // Castling never captures (on a small board the king's square may be its own rook's).
        let cap = if m.rook_from != NO_SQ {
            0
        } else if m.ep != NO_SQ {
            self.board_at(m.tl, m.tv).unwrap().sq[m.ep as usize]
        } else {
            self.board_at(m.tl, m.tv).unwrap().sq[m.ts as usize]
        };
        let last_l;
        let mut kills = 0u8; // Atomic: seats whose kings the blast killed (a bit each)
        if m.same_board() {
            let mut nb = src;
            if m.rook_from != NO_SQ {
                let rook = nb.sq[m.rook_from as usize];
                nb.set(m.rook_to as usize, rook | MOVED);
                nb.set(m.rook_from as usize, 0);
            }
            if m.ep != NO_SQ {
                nb.set(m.ep as usize, 0);
            }
            nb.set(m.fs as usize, 0);
            nb.set(m.ts as usize, mv);
            last_l = m.fl;
            if RU::ATOMIC && cap != 0 {
                // The shield: a capture on a young timeline's first board spares kings.
                let spare = self.young_spares && self.spares_kings(m);
                kills = self.explode(&mut nb, m, spare);
            }
            self.append(m.fl, nb, &mut u);
        } else {
            let on_end = self.line_end(m.tl) == m.tv;
            let mut arr = self.board_at(m.tl, m.tv).unwrap().clone();
            let mut dep = src;
            dep.set(m.fs as usize, 0);
            self.append(m.fl, dep, &mut u);
            arr.set(m.ts as usize, mv);
            if on_end {
                last_l = m.tl;
                if RU::ATOMIC && cap != 0 {
                    let spare = self.young_spares && self.spares_kings(m);
                    kills = self.explode(&mut arr, m, spare);
                }
                self.append(m.tl, arr, &mut u);
            } else {
                let nl = if s == 0 { self.lmax + 1 } else { self.lmin - 1 };
                if nl > 0 {
                    self.lmax = nl;
                } else {
                    self.lmin = nl;
                }
                last_l = nl;
                self.lines[(nl + LOFF) as usize] = Some(Line { start: m.tv + 1, boards: Vec::new(), creator: s as i8 });
                u.created = Some(nl);
                if RU::ATOMIC && cap != 0 {
                    let spare = self.branch_spares;
                    kills = self.explode(&mut arr, m, spare);
                }
                // Appended without counting it in `appended` (the whole line goes on undo).
                let line = self.line_mut(nl);
                line.boards.push(arr);
                let h = line.boards[0].hash;
                self.hash ^= place_hash(h, nl, m.tv + 1);
            }
        }
        if RU::ATOMIC && kills != 0 {
            // The kings the blast killed, once the boards stand (killRoyal sees the new timeline).
            for ks in 0..2 {
                if kills & (1 << ks) != 0 && ks != s {
                    self.kill_royal(ks, s, Some(last_l));
                }
            }
        }
        if cap != 0 {
            self.capture(s, cap, last_l);
        }
        if RU::DUCK && self.over.is_none() {
            for j in 0..u.n_appended as usize {
                let l = u.appended[j];
                self.pending.push((l, self.line_end(l)));
            }
            if let Some(nl) = u.created {
                self.pending.push((nl, self.line_end(nl)));
            }
        }
        self.wake_losses();
        u
    }

    /// Atomic's explosion on the board the capture created (atomic/ruleset.js `onCapture`): the
    /// capture square and its neighbours lose every piece but neighbouring pawns; a branching
    /// capture (`spare`) spares kings. Returns the seats whose kings died (a bit each).
    fn explode(&self, b: &mut Board, m: &Move, spare: bool) -> u8 {
        let plus = self.plus_blast;
        let g = &*self.geo;
        let (x, y) = g.xy(m.ts as usize);
        let mut kills = 0u8;
        for dx in -1..=1 {
            for dy in -1..=1 {
                if !g.on_xy(x + dx, y + dy) || (plus && dx != 0 && dy != 0) {
                    continue;
                }
                let i = g.idx(x + dx, y + dy);
                let q = b.sq[i];
                let centre = dx == 0 && dy == 0;
                if q == 0 || kind(q) == DUCK || (!centre && kind(q) == P) || (spare && kind(q) == K) {
                    continue;
                }
                b.set(i, 0);
                if kind(q) == K {
                    kills |= 1 << seat(q);
                }
            }
        }
        kills
    }

    /// The core's `killRoyal`: out (and the game over), or sleeping on an inactive timeline.
    fn kill_royal(&mut self, s: usize, by: usize, l: Option<i32>) {
        if !self.alive[s] || self.over.is_some() {
            return;
        }
        if let Some(l) = l {
            if self.royals_sleep && !self.is_active(l) {
                self.sleeping.push(Sleep { seat: s as u8, by: by as u8, l });
                return;
            }
        }
        self.sleeping.retain(|d| d.seat != s as u8);
        self.eliminate(s);
    }

    fn eliminate(&mut self, s: usize) {
        if !self.alive[s] {
            return;
        }
        self.alive[s] = false;
        // Two players: the last standing wins (checkLastStanding).
        if self.over.is_none() {
            let left: Vec<usize> = (0..2).filter(|&t| self.alive[t]).collect();
            if left.len() <= 1 {
                self.over = Some(left.first().map(|&t| t as u8));
            }
        }
    }

    /// The core's `capture`: a king taken is out (or sleeping on an inactive timeline).
    fn capture(&mut self, s: usize, cap: u8, l: i32) {
        if kind(cap) != K {
            return;
        }
        let cs = seat(cap);
        if !self.alive[cs] {
            return;
        }
        if self.royals_sleep && !self.is_active(l) {
            self.sleeping.push(Sleep { seat: cs as u8, by: s as u8, l });
            return;
        }
        self.eliminate(cs);
    }

    /// Royals lost on timelines that are active now (the core's `wakeLosses`).
    fn wake_losses(&mut self) {
        if self.sleeping.is_empty() {
            return;
        }
        let now: Vec<Sleep> = self.sleeping.iter().filter(|d| self.is_active(d.l)).copied().collect();
        if now.is_empty() {
            return;
        }
        let rest: Vec<Sleep> = self.sleeping.iter().filter(|d| !self.is_active(d.l)).copied().collect();
        self.sleeping = rest;
        for d in now {
            self.kill_royal(d.seat as usize, d.by as usize, None);
        }
    }

    /// Duck placements of the first pending board: its empty squares.
    pub fn place_options(&self, out: &mut Vec<(i32, i32, u8)>) {
        let Some(&(l, v)) = self.pending.first() else { return };
        let Some(b) = self.board_at(l, v) else { return };
        for i in 0..(self.geo.w * self.geo.h) as usize {
            if b.sq[i] == 0 && self.geo.on[i] {
                out.push((l, v, i as u8));
            }
        }
    }

    /// The first pending board's duck moved to square `i` (duck/ruleset.js `place`).
    pub fn place(&mut self, l: i32, v: i32, i: u8) -> Undo {
        let mut u = Undo::new(self);
        let line = self.line_mut(l);
        let old = line.boards.last().unwrap().clone();
        let mut nb = old.clone();
        for j in 0..MAXSQ {
            if nb.sq[j] != 0 && kind(nb.sq[j]) == DUCK {
                nb.set(j, 0);
            }
        }
        nb.set(i as usize, DUCK);
        let (oh, nh) = (old.hash, nb.hash);
        *line.boards.last_mut().unwrap() = nb;
        let _ = v;
        let e = self.line_end(l);
        self.hash ^= place_hash(oh, l, e) ^ place_hash(nh, l, e);
        u.replaced = Some((l, old));
        self.pending.remove(0);
        u
    }

    pub fn undo(&mut self, u: Undo) {
        if let Some((l, b)) = u.replaced {
            *self.line_mut(l).boards.last_mut().unwrap() = b;
        }
        if let Some(nl) = u.created {
            self.lines[(nl + LOFF) as usize] = None;
        }
        for j in (0..u.n_appended as usize).rev() {
            self.line_mut(u.appended[j]).boards.pop();
        }
        self.lmin = u.lmin;
        self.lmax = u.lmax;
        self.alive = u.alive;
        self.over = u.over;
        self.sleeping = u.sleeping.unwrap_or_default();
        self.pending = u.pending.unwrap_or_default();
        self.hash = u.hash;
    }

    // ------------------------------------------------------------------ check and turns

    /// Whether a piece of `a` on its latest boards can capture a royal of `d` on a board where
    /// `a` is to move (the core's `royalCapture`, by the attackers' captures).
    pub fn royal_capture<RU: Rules>(&self, a: usize, d: usize) -> Option<Move> {
        if !self.alive[a] || self.over.is_some() {
            return None;
        }
        // Any royal of `d` on a board of `a`'s at all?
        let mut any = false;
        'outer: for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            for (j, b) in line.boards.iter().enumerate() {
                if seat_of(line.start + j as i32) != a {
                    continue;
                }
                if b.sq.iter().any(|&q| q != 0 && kind(q) == K && seat(q) == d) {
                    any = true;
                    break 'outer;
                }
            }
        }
        if !any {
            return None;
        }
        let mut buf = Vec::new();
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            if seat_of(e) != a {
                continue;
            }
            let b = line.last();
            for i in 0..(self.geo.w * self.geo.h) as usize {
                let pc = b.sq[i];
                if pc == 0 || kind(pc) == DUCK || seat(pc) != a {
                    continue;
                }
                if !self.hits_royal::<RU>(l, e, i, d) {
                    continue;
                }
                buf.clear();
                self.piece_moves::<RU>(l, e, i, &mut buf);
                if let Some(m) = buf.iter().find(|m| m.cap != 0 && kind(m.cap) == K && seat(m.cap) == d && m.ep == NO_SQ) {
                    return Some(*m);
                }
            }
        }
        None
    }

    /// Whether the piece on (l, v, i) can capture a royal of `d` (piece_moves' captures without
    /// building the moves; en passant never takes a royal). A slide along its own board is only
    /// walked when it points at that board's king; leaps and other slides compare each target
    /// square with the target board's king square.
    fn hits_royal<RU: Rules>(&self, l: i32, v: i32, i: usize, d: usize) -> bool {
        let Some(b) = self.board_at(l, v) else { return false };
        let pc = b.sq[i];
        let s = seat(pc);
        if s == d {
            return false;
        }
        let g = &*self.geo;
        let (x, y) = g.xy(i);
        let k = kind(pc);
        // A king of `d` on board (tl, tv) at (tx, ty)?
        let king_at = |tl: i32, tv: i32, tx: i32, ty: i32| -> bool {
            matches!(self.at(tl, tv, tx, ty), Some(q) if q != 0 && kind(q) == K && seat(q) == d)
        };
        if k == P {
            let fy = FWD[s];
            if RU::HEX {
                if g.pawn_caps[s].iter().any(|&(cx, cy)| king_at(l, v, x + cx, y + cy)) {
                    return true;
                }
            } else if king_at(l, v, x - 1, y + fy) || king_at(l, v, x + 1, y + fy) {
                return true;
            }
            let dl = LDIR[s];
            return king_at(l + dl, v - 2, x, y) || king_at(l + dl, v + 2, x, y);
        }
        let leaps = &g.leaps[k as usize];
        if !leaps.is_empty() {
            return leaps.iter().any(|&[dx, dy, dt, dl]| king_at(l + dl, v + 2 * dt, x + dx, y + dy));
        }
        let own = b.kings[d];
        let (kx, ky) = if own < MANY_KINGS { g.xy(own as usize) } else { (0, 0) };
        for &[dx, dy, dt, dl] in &g.slides[k as usize] {
            if dt == 0 && dl == 0 && own != MANY_KINGS {
                // Along its own board: only towards the king there.
                if own == NO_SQ {
                    continue;
                }
                let (ex, ey) = (kx - x, ky - y);
                let j = if dx != 0 { ex / dx } else { ey / dy };
                if j <= 0 || ex != dx * j || ey != dy * j {
                    continue;
                }
                if (1..j).all(|t| self.at(l, v, x + dx * t, y + dy * t) == Some(0)) {
                    return true;
                }
                continue;
            }
            let mut j = 1;
            loop {
                let (tl, tv, tx, ty) = (l + dl * j, v + 2 * dt * j, x + dx * j, y + dy * j);
                match self.at(tl, tv, tx, ty) {
                    None => break,
                    Some(0) => {}
                    Some(q) => {
                        if kind(q) == K && seat(q) == d {
                            return true;
                        }
                        break;
                    }
                }
                j += 1;
            }
        }
        false
    }

    /// A royal capture against `s` once it submits (the core's `nextCaptures`, check 'next').
    pub fn next_captures<RU: Rules>(&self, s: usize) -> Option<Move> {
        if !RU::CHECK || self.over.is_some() {
            return None;
        }
        let next = self.to_move();
        if next == s {
            return None;
        }
        self.royal_capture::<RU>(next, s)
    }

    /// Whether the turn so far may be submitted (the core's `submitStatus`).
    pub fn can_submit<RU: Rules>(&self, s: usize) -> bool {
        if self.over.is_some() {
            return true;
        }
        if !self.pending.is_empty() || self.to_move() == s {
            return false;
        }
        self.next_captures::<RU>(s).is_none()
    }

    /// The start of the next turn (the core's `beginTurn` after `submitTurn`): sleeping losses
    /// that woke, then a player without a legal turn is mated or stalemated.
    pub fn begin_turn<RU: Rules>(&mut self) -> Undo {
        let u = Undo::new(self);
        self.wake_losses();
        if self.over.is_some() {
            return u;
        }
        let s = self.to_move();
        if self.find_legal_turn::<RU>(s, LEGAL_BUDGET) == Legal::None {
            self.no_legal_turn::<RU>(s);
        }
        u
    }

    /// The next turn's start for the search: only the sleeping losses that woke (the search
    /// finds a missing legal turn itself).
    pub fn start_turn(&mut self) -> Undo {
        let u = Undo::new(self);
        self.wake_losses();
        u
    }

    /// `in_check` without copying the position: the present's boards passed in place, then
    /// taken back.
    pub fn in_check_fast<RU: Rules>(&mut self, s: usize) -> bool {
        if !RU::CHECK || self.over.is_some() {
            return false;
        }
        let pv = self.present_v();
        let (a, b) = self.active_range();
        let mut passed = [0i32; 64];
        let mut n = 0;
        for l in a.max(self.lmin)..=b.min(self.lmax) {
            if self.line(l).is_some() && self.line_end(l) == pv && n < 64 {
                let nb = self.line(l).unwrap().last().clone();
                self.line_mut(l).boards.push(nb);
                passed[n] = l;
                n += 1;
            }
        }
        let r = self.next_captures::<RU>(s).is_some();
        for &l in &passed[..n] {
            self.line_mut(l).boards.pop();
        }
        r
    }

    /// The end for a player without a legal turn.
    pub fn no_legal_turn<RU: Rules>(&mut self, s: usize) {
        let in_check = RU::CHECK && self.in_check::<RU>(s);
        if in_check {
            self.eliminate(s);
            return;
        }
        match RU::STALEMATE {
            Stalemate::Win => self.over = Some(Some(s as u8)),
            Stalemate::Draw => {
                self.alive[s] = false;
                self.over = Some(None);
            }
            Stalemate::Out => self.eliminate(s),
            Stalemate::Exiled => {
                let (e0, e1) = (self.exiled(0), self.exiled(1));
                self.over = Some(if e0 != e1 { Some(if e0 { 1 } else { 0 }) } else { None });
            }
        }
    }

    /// Whether `s` has royals on the latest boards but none on an active timeline's (the core's
    /// `exiled`).
    pub fn exiled(&self, s: usize) -> bool {
        let mut any = false;
        for l in self.line_ids() {
            let b = self.line(l).unwrap().last();
            if !b.sq.iter().any(|&c| c != 0 && kind(c) == K && seat(c) == s) {
                continue;
            }
            if self.is_active(l) {
                return false;
            }
            any = true;
        }
        any
    }

    /// Whether `s` is in check at the start of its turn: if it passed, the next player could take a royal.
    pub fn in_check<RU: Rules>(&self, s: usize) -> bool {
        if !RU::CHECK {
            return false;
        }
        let mut p = self.clone();
        let pv = p.present_v();
        let (a, b) = p.active_range();
        for l in a.max(p.lmin)..=b.min(p.lmax) {
            if p.line(l).is_some() && p.line_end(l) == pv {
                let nb = p.line(l).unwrap().last().clone();
                p.line_mut(l).boards.push(nb);
            }
        }
        p.next_captures::<RU>(s).is_some()
    }

    /// Whether `s` (to move) has a legal turn (the core's `findLegalTurn`, without its
    /// forward-checking cut, whose result is the same): Some, None, or Unknown past `budget`.
    pub fn find_legal_turn<RU: Rules>(&mut self, s: usize, budget: usize) -> Legal {
        let can_kill = RU::CHECK && self.has_royal_capture::<RU>(s);
        let mut nodes = 0usize;
        match self.legal_rec::<RU>(s, can_kill, &mut nodes, budget) {
            Ok(true) => Legal::Some,
            Ok(false) => Legal::None,
            Err(()) => Legal::Unknown,
        }
    }

    /// Whether `s` has any royal capture now (findLegalTurn's `canKill`).
    fn has_royal_capture<RU: Rules>(&self, s: usize) -> bool {
        let mut v = Vec::new();
        self.seat_moves::<RU>(s, &mut v, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat(m.cap)]);
        !v.is_empty()
    }

    fn legal_rec<RU: Rules>(&mut self, s: usize, can_kill: bool, nodes: &mut usize, budget: usize) -> Result<bool, ()> {
        *nodes += 1;
        if *nodes > budget {
            return Err(());
        }
        if self.over.is_some() {
            return Ok(self.alive[s]);
        }
        if !self.pending.is_empty() {
            let mut opts = Vec::new();
            self.place_options(&mut opts);
            for &(l, v, i) in opts.iter().take(3) {
                let u = self.place(l, v, i);
                let r = self.legal_rec::<RU>(s, can_kill, nodes, budget);
                self.undo(u);
                if r? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if self.to_move() != s {
            if self.next_captures::<RU>(s).is_none() {
                return Ok(true);
            }
            if !can_kill {
                return Ok(false);
            }
            let mut ms = Vec::new();
            self.seat_moves::<RU>(s, &mut ms, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat(m.cap)]);
            for m in ms {
                let u = self.apply::<RU>(&m);
                let r = self.legal_rec::<RU>(s, can_kill, nodes, budget);
                self.undo(u);
                if r? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let Some(first) = self.first_must(s) else { return Ok(false) };
        let mut ms = Vec::new();
        self.candidates::<RU>(s, first, &mut ms);
        for m in ms {
            let u = self.apply::<RU>(&m);
            let r = self.legal_rec::<RU>(s, can_kill, nodes, budget);
            self.undo(u);
            if r? {
                return Ok(true);
            }
        }
        let mut sh = Vec::new();
        self.shifts::<RU>(s, Some(first), &mut sh);
        for m in sh {
            let u = self.apply::<RU>(&m);
            let r = self.legal_rec::<RU>(s, can_kill, nodes, budget);
            self.undo(u);
            if r? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// findLegalTurn's answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Legal {
    Some,
    None,
    Unknown,
}

/// The core's SEARCH_BUDGET: past it a legal turn is assumed.
pub const LEGAL_BUDGET: usize = 40000;

