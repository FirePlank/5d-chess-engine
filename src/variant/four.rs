//! 4-player 5D chess (the site's `variants/four` ruleset): Red, Blue, Yellow and Green on the
//! 4-player chess cross (14x14 without its 3x3 corners), free-for-all with points or Teams
//! (Red + Yellow against Blue + Green). Mirrors the site's variant core
//! (static/js/variants/core/rules.js) function by function for this ruleset, with the current
//! rules: king capture (`Pos::king_capture`; the site's earlier games: check 'all', no opponent
//! may be able to take your king before your next turn), each
//! seat's own timeline count in free-for-all, eliminated seats passing every board, royals lost
//! anywhere counting at once, mates credited to the latest checking mover.
//!
//! Model: the board at index v of a timeline belongs to seat v % 4; one step in time is a full
//! round (4 boards). Positions are mutated in place with an undo log, as `pos.rs`.

use std::cell::Cell;

pub const W: i32 = 14;
pub const H: i32 = 14;
pub const N: usize = (W * H) as usize;
/// Boards per step in time.
pub const T: i32 = 4;
pub const SEATS: usize = 4;
/// Timelines run from -LOFF to LOFF - 1.
pub const LOFF: i32 = 512;
/// Timelines as bits by l - lmin (2 * LOFF of them).
pub type Bits = [u64; (2 * LOFF as usize) / 64];
#[inline(always)]
fn bit(b: &Bits, i: i32) -> bool {
    i >= 0 && (i as usize) < b.len() * 64 && b[i as usize >> 6] >> (i & 63) & 1 != 0
}
#[inline(always)]
fn set_bit(b: &mut Bits, i: i32) {
    b[i as usize >> 6] |= 1 << (i & 63);
}
pub const NO_SQ: u8 = 255;
pub const MANY_KINGS: u8 = 254;

// Piece codes: kind (bits 0-2), seat (bits 3-4), moved, promoted.
pub const P: u8 = 1;
pub const NK: u8 = 2;
pub const B: u8 = 3;
pub const R: u8 = 4;
pub const Q: u8 = 5;
pub const K: u8 = 6;
pub const MOVED: u8 = 0x20;
pub const PROMO: u8 = 0x40;
pub const LETTERS: [u8; 7] = [b'.', b'p', b'n', b'b', b'r', b'q', b'k'];

#[inline(always)]
pub const fn kind(c: u8) -> u8 {
    c & 7
}
#[inline(always)]
pub const fn seat(c: u8) -> usize {
    ((c >> 3) & 3) as usize
}
#[inline(always)]
pub const fn moved(c: u8) -> bool {
    c & MOVED != 0
}
#[inline(always)]
pub const fn piece(k: u8, s: usize) -> u8 {
    k | ((s as u8) << 3)
}

/// Pawn directions per seat (Red up, Blue right, Yellow down, Green left).
pub const FWD: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];
/// A pawn's step through timelines, and the side new timelines go to.
pub const LDIR: [i32; 4] = [-1, 1, -1, 1];
pub const SIDE: [i32; 4] = [1, -1, 1, -1];
pub const TEAM: [usize; 4] = [0, 1, 0, 1];
/// FFA points per captured kind (a promoted queen: 1).
pub const VALUES: [i32; 7] = [0, 1, 3, 5, 5, 9, 20];
pub const KING_POINTS: i32 = 20;
pub const MATE_POINTS: i32 = 20;
pub const STALEMATE_POINTS: i32 = 20;
pub const MULTI_CHECK: [i32; 4] = [0, 0, 5, 20];

#[inline(always)]
pub fn on_xy(x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && x < W && y < H && !((x < 3 || x > 10) && (y < 3 || y > 10))
}
#[inline(always)]
pub fn idx(x: i32, y: i32) -> usize {
    (y * W + x) as usize
}
#[inline(always)]
pub fn xy(i: usize) -> (i32, i32) {
    ((i as i32) % W, (i as i32) / W)
}
#[inline(always)]
pub fn seat_of(v: i32) -> usize {
    v.rem_euclid(T) as usize
}

/// Movement vectors (x, y, t, l), t in rounds.
pub struct Vecs {
    pub rook: Vec<[i32; 4]>,
    pub bishop: Vec<[i32; 4]>,
    pub queen: Vec<[i32; 4]>,
    pub knight: Vec<[i32; 4]>,
}

pub fn vecs() -> &'static Vecs {
    static V: std::sync::OnceLock<Vecs> = std::sync::OnceLock::new();
    V.get_or_init(|| {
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
        let nz = |d: &[i32; 4]| d.iter().filter(|&&c| c != 0).count();
        let rook = all.iter().filter(|d| nz(d) == 1).copied().collect();
        let bishop = all.iter().filter(|d| nz(d) == 2).copied().collect();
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
        Vecs { rook, bishop, queen: all, knight }
    })
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}
#[inline(always)]
fn zob(i: usize, c: u8) -> u64 {
    if c == 0 { 0 } else { splitmix(((i as u64) << 8) | c as u64) }
}
fn place_hash(h: u64, l: i32, v: i32) -> u64 {
    splitmix(h ^ ((l as u64) << 40) ^ ((v as u64) << 8) ^ 0x4f0e)
}

#[derive(Clone)]
pub struct Board {
    pub sq: [u8; N],
    pub hash: u64,
    /// Each seat's king square (NO_SQ none, MANY_KINGS several), kept by `set` / `rehash`.
    pub kings: [u8; 4],
}

impl Board {
    pub fn empty() -> Board {
        Board { sq: [0; N], hash: 0, kings: [NO_SQ; 4] }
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
        for i in 0..N {
            self.hash ^= zob(i, self.sq[i]);
        }
        for t in 0..4 {
            self.find_king(t);
        }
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

/// The end of a game: the winners (a bit per seat; none: a draw) and why.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Over {
    pub winners: u8,
    pub draw: bool,
}

/// FFA points won on an inactive timeline, added once it is active (the core's sleeping points).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SleepPts {
    pub seat: u8,
    pub pts: i32,
    pub l: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Move {
    pub fl: i32,
    pub fv: i32,
    pub fs: u8,
    pub tl: i32,
    pub tv: i32,
    pub ts: u8,
    pub cap: u8,
    /// Castling: the rook's square and where it goes (NO_SQ: none).
    pub rook_from: u8,
    pub rook_to: u8,
}

impl Move {
    #[inline(always)]
    pub fn same_board(&self) -> bool {
        self.fl == self.tl && self.fv == self.tv
    }
}

#[derive(Clone)]
pub struct Pos {
    lines: Vec<Option<Line>>,
    pub lmin: i32,
    pub lmax: i32,
    /// Teams (Red + Yellow, Blue + Green); else free-for-all with points.
    pub teams: bool,
    /// King capture (the site's games from kingCaptureFrom): no check rule. Nothing is a check, a
    /// turn may leave a king to be taken, and a taken king puts its player out (as any royal).
    pub king_capture: bool,
    pub alive: [bool; 4],
    pub points: [i32; 4],
    pub out_order: [u8; 4],
    pub outs: u8,
    pub over: Option<Over>,
    pub sleeping: Vec<SleepPts>,
    pub hash: u64,
    /// The active timelines' cache: (lmin, lmax, alive) -> bits by l - lmin; dropped whenever a
    /// timeline is made or removed (its creator matters, not in the key).
    active_cache: Cell<(i64, Bits)>,
}

/// What a change appended or created, for `undo`.
pub struct Undo {
    appended: Vec<i32>,
    created: Option<i32>,
    lmin: i32,
    lmax: i32,
    alive: [bool; 4],
    points: [i32; 4],
    out_order: [u8; 4],
    outs: u8,
    over: Option<Over>,
    sleeping: Option<Vec<SleepPts>>,
    hash: u64,
}

/// A legal-turn search's answer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Legal {
    Found,
    None,
    Unknown,
}

pub const LEGAL_BUDGET: usize = 40000;

impl Pos {
    /// The start position (ruleset.setup()): each army R N B Q K B N R from its owner's left.
    pub fn start(teams: bool) -> Pos {
        const ARMY: [u8; 8] = [R, NK, B, Q, K, B, NK, R];
        let mut b = Board::empty();
        for i in 0..8 {
            let a = ARMY[i];
            b.sq[idx(3 + i as i32, 0)] = piece(a, 0);
            b.sq[idx(3 + i as i32, 1)] = piece(P, 0);
            b.sq[idx(0, 10 - i as i32)] = piece(a, 1);
            b.sq[idx(1, 10 - i as i32)] = piece(P, 1);
            b.sq[idx(10 - i as i32, 13)] = piece(a, 2);
            b.sq[idx(10 - i as i32, 12)] = piece(P, 2);
            b.sq[idx(13, 3 + i as i32)] = piece(a, 3);
            b.sq[idx(12, 3 + i as i32)] = piece(P, 3);
        }
        // The current rules: king capture (self-play, matches and tools start new games).
        let mut p = Pos::new(teams, vec![(0, 0, -1, vec![b])]);
        p.king_capture = true;
        p
    }

    pub fn new(teams: bool, lines: Vec<(i32, i32, i8, Vec<Board>)>) -> Pos {
        let mut p = Pos {
            lines: vec![None; 2 * LOFF as usize],
            lmin: i32::MAX,
            lmax: i32::MIN,
            teams,
            king_capture: false,
            alive: [true; 4],
            points: [0; 4],
            out_order: [0; 4],
            outs: 0,
            over: None,
            sleeping: Vec::new(),
            hash: 0,
            active_cache: Cell::new((i64::MIN, [0; (2 * LOFF as usize) / 64])),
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
    pub fn scoring(&self) -> bool {
        !self.teams
    }
    #[inline(always)]
    pub fn partners(&self, a: usize, b: usize) -> bool {
        self.teams && TEAM[a] == TEAM[b]
    }
    /// Whether seat `s` may capture piece `q`: anyone's but its own and its partner's.
    #[inline(always)]
    pub fn capturable(&self, s: usize, q: u8) -> bool {
        q != 0 && seat(q) != s && !self.partners(s, seat(q))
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
    #[inline(always)]
    pub fn at(&self, l: i32, v: i32, x: i32, y: i32) -> Option<u8> {
        if !on_xy(x, y) {
            return None;
        }
        self.board_at(l, v).map(|b| b.sq[idx(x, y)])
    }
    #[inline(always)]
    pub fn line_end(&self, l: i32) -> i32 {
        self.line(l).map(|x| x.end()).unwrap_or(i32::MIN)
    }

    // ------------------------------------------------------------------ the present

    fn range_of(lmin: i32, lmax: i32) -> (i32, i32) {
        let (p, n) = (lmax, -lmin);
        (-n.min(p + 1), p.min(n + 1))
    }

    /// The active timelines as bits by l - lmin (`extra`: a timeline (l, creator) as if made).
    fn active_set(&self, extra: Option<(i32, usize)>) -> (i32, Bits) {
        let lmin = extra.map_or(self.lmin, |e| self.lmin.min(e.0));
        let lmax = extra.map_or(self.lmax, |e| self.lmax.max(e.0));
        let mut bits: Bits = [0; (2 * LOFF as usize) / 64];
        let exists = |l: i32| self.line(l).is_some() || extra.is_some_and(|e| e.0 == l);
        if self.teams {
            let (a, b) = Self::range_of(lmin, lmax);
            for l in a..=b {
                if exists(l) {
                    set_bit(&mut bits, l - lmin);
                }
            }
            return (lmin, bits);
        }
        // By seat: a seat's own k-th timeline is active while k is at most the fewest any other
        // living seat has made, plus one; the timelines the game starts with always are.
        let mut count = [0i32; 4];
        let creator = |l: i32| -> i32 {
            if let Some(e) = extra.filter(|e| e.0 == l) {
                return e.1 as i32;
            }
            self.line(l).map_or(-2, |x| x.creator as i32)
        };
        for l in lmin..=lmax {
            let c = creator(l);
            if c >= 0 {
                count[c as usize] += 1;
            } else if c == -1 {
                set_bit(&mut bits, l - lmin);
            }
        }
        for c in 0..4 {
            if count[c] == 0 {
                continue;
            }
            let mut fewest = i32::MAX;
            for t in 0..4 {
                if t != c && self.alive[t] {
                    fewest = fewest.min(count[t]);
                }
            }
            // In the order made: away from 0 on the seat's side.
            let mut i = 0;
            let ls: Box<dyn Iterator<Item = i32>> = if SIDE[c] > 0 { Box::new(0..=lmax) } else { Box::new((lmin..=0).rev()) };
            for l in ls {
                if l >= lmin && creator(l) == c as i32 {
                    i += 1;
                    if fewest == i32::MAX || i <= fewest + 1 {
                        set_bit(&mut bits, l - lmin);
                    }
                }
            }
        }
        (lmin, bits)
    }

    fn active_bits(&self) -> Bits {
        let key = ((self.lmin as i64) << 40) ^ ((self.lmax as i64) << 8) ^ (self.alive.iter().enumerate().map(|(i, &a)| (a as i64) << i).sum::<i64>());
        let c = self.active_cache.get();
        if c.0 == key {
            // (Tests check every cache hit.)
            if cfg!(test) {
                assert!(c.1 == self.active_set(None).1, "stale active cache");
            }
            return c.1;
        }
        let bits = self.active_set(None).1;
        self.active_cache.set((key, bits));
        bits
    }

    /// Drop the active cache: a timeline was made or removed (who made it decides activity, and
    /// the key, lmin, lmax and alive, can't tell seat 0's new timeline from seat 2's).
    #[inline]
    fn forget_active(&self) {
        let c = self.active_cache.get();
        self.active_cache.set((i64::MIN, c.1));
    }

    #[inline]
    pub fn is_active(&self, l: i32) -> bool {
        l >= self.lmin && l <= self.lmax && bit(&self.active_bits(), l - self.lmin)
    }

    /// The present: the earliest latest board among the active timelines.
    pub fn present_v(&self) -> i32 {
        let bits = self.active_bits();
        let mut p = i32::MAX;
        for l in self.lmin..=self.lmax {
            if bit(&bits, l - self.lmin) {
                p = p.min(self.line_end(l));
            }
        }
        p
    }

    /// The seat to move: the present's owner.
    #[inline]
    pub fn to_move(&self) -> usize {
        seat_of(self.present_v())
    }

    /// Timelines `seat` must play (latest board its own, at the present, active).
    pub fn must(&self, s: usize) -> Vec<i32> {
        let pv = self.present_v();
        self.line_ids().filter(|&l| {
            let e = self.line_end(l);
            seat_of(e) == s && e == pv && self.is_active(l)
        }).collect()
    }
    pub fn may(&self, s: usize) -> Vec<i32> {
        let pv = self.present_v();
        self.line_ids().filter(|&l| {
            let e = self.line_end(l);
            seat_of(e) == s && !(e == pv && self.is_active(l))
        }).collect()
    }
    pub fn first_must(&self, s: usize) -> Option<i32> {
        let pv = self.present_v();
        self.line_ids().find(|&l| {
            let e = self.line_end(l);
            seat_of(e) == s && e == pv && self.is_active(l)
        })
    }

    // ------------------------------------------------------------------ moves

    /// The moves of the piece on (l, v, i) (its seat to move on that board); `proj`: no castling.
    pub fn piece_moves(&self, l: i32, v: i32, i: usize, proj: bool, out: &mut Vec<Move>) {
        let Some(b) = self.board_at(l, v) else { return };
        let pc = b.sq[i];
        if pc == 0 {
            return;
        }
        let s = seat(pc);
        let (x, y) = xy(i);
        let mk = |tl: i32, tv: i32, tx: i32, ty: i32, cap: u8| Move { fl: l, fv: v, fs: i as u8, tl, tv, ts: idx(tx, ty) as u8, cap, rook_from: NO_SQ, rook_to: NO_SQ };
        let k = kind(pc);
        if k == P {
            let (fx, fy) = FWD[s];
            if self.at(l, v, x + fx, y + fy) == Some(0) {
                out.push(mk(l, v, x + fx, y + fy, 0));
                if !moved(pc) && self.at(l, v, x + 2 * fx, y + 2 * fy) == Some(0) {
                    out.push(mk(l, v, x + 2 * fx, y + 2 * fy, 0));
                }
            }
            for side in [-1, 1] {
                let (cx, cy) = (x + fx + if fx == 0 { side } else { 0 }, y + fy + if fy == 0 { side } else { 0 });
                if let Some(q) = self.at(l, v, cx, cy) {
                    if self.capturable(s, q) {
                        out.push(mk(l, v, cx, cy, q));
                    }
                }
            }
            let dl = LDIR[s];
            if self.at(l + dl, v, x, y) == Some(0) {
                out.push(mk(l + dl, v, x, y, 0));
            }
            for dt in [-1, 1] {
                if let Some(q) = self.at(l + dl, v + T * dt, x, y) {
                    if self.capturable(s, q) {
                        out.push(mk(l + dl, v + T * dt, x, y, q));
                    }
                }
            }
            return;
        }
        let vs = vecs();
        if k == NK || k == K {
            let list = if k == NK { &vs.knight } else { &vs.queen };
            for &[dx, dy, dt, dl] in list {
                match self.at(l + dl, v + T * dt, x + dx, y + dy) {
                    None => {}
                    Some(0) => out.push(mk(l + dl, v + T * dt, x + dx, y + dy, 0)),
                    Some(q) => {
                        if self.capturable(s, q) {
                            out.push(mk(l + dl, v + T * dt, x + dx, y + dy, q));
                        }
                    }
                }
            }
            if k == K && !moved(pc) && !proj {
                self.castles(b, l, v, x, y, s, out);
            }
            return;
        }
        let list = match k {
            R => &vs.rook,
            B => &vs.bishop,
            _ => &vs.queen,
        };
        for &[dx, dy, dt, dl] in list {
            let mut j = 1;
            loop {
                let (tl, tv, tx, ty) = (l + dl * j, v + T * dt * j, x + dx * j, y + dy * j);
                match self.at(tl, tv, tx, ty) {
                    None => break,
                    Some(0) => out.push(mk(tl, tv, tx, ty, 0)),
                    Some(q) => {
                        if self.capturable(s, q) {
                            out.push(mk(tl, tv, tx, ty, q));
                        }
                        break;
                    }
                }
                j += 1;
            }
        }
    }

    /// Castling along the back line (the core's `castles`, with its attacked-squares test).
    #[allow(clippy::too_many_arguments)]
    fn castles(&self, b: &Board, l: i32, v: i32, x: i32, y: i32, s: usize, out: &mut Vec<Move>) {
        let along_x = FWD[s].0 == 0;
        for d in [-1, 1] {
            let mut i = 1;
            loop {
                let (cx, cy) = if along_x { (x + d * i, y) } else { (x, y + d * i) };
                if !on_xy(cx, cy) {
                    i = 0;
                    break;
                }
                if b.sq[idx(cx, cy)] != 0 {
                    break;
                }
                i += 1;
            }
            if i < 2 {
                continue;
            }
            let (rx, ry) = if along_x { (x + d * i, y) } else { (x, y + d * i) };
            let rook = b.sq[idx(rx, ry)];
            if rook == 0 || kind(rook) != R || seat(rook) != s || moved(rook) {
                continue;
            }
            let safe = (0..=2).all(|j| {
                let (sx, sy) = if along_x { (x + d * j, y) } else { (x, y + d * j) };
                !self.square_attacked(b, sx, sy, s)
            });
            if !safe {
                continue;
            }
            let (kx, ky) = if along_x { (x + 2 * d, y) } else { (x, y + 2 * d) };
            let (tx, ty) = if along_x { (x + d, y) } else { (x, y + d) };
            out.push(Move { fl: l, fv: v, fs: idx(x, y) as u8, tl: l, tv: v, ts: idx(kx, ky) as u8, cap: 0, rook_from: idx(rx, ry) as u8, rook_to: idx(tx, ty) as u8 });
        }
    }

    /// Whether (x, y) of board `b` is attacked on that board by a living opponent of `s`.
    pub fn square_attacked(&self, b: &Board, x: i32, y: i32, s: usize) -> bool {
        for i in 0..N {
            let pc = b.sq[i];
            if pc == 0 || !self.alive[seat(pc)] || !self.capturable(seat(pc), piece(K, s)) {
                continue;
            }
            let (px, py) = xy(i);
            if attacks_on_board(b, pc, px, py, x, y) {
                return true;
            }
        }
        false
    }

    /// Every move of `s` from its latest boards that `keep` accepts.
    pub fn seat_moves(&self, s: usize, out: &mut Vec<Move>, mut keep: impl FnMut(&Pos, &Move) -> bool) {
        if !self.alive[s] || self.over.is_some() {
            return;
        }
        let mut buf = Vec::new();
        // Timelines are kept from -LOFF to LOFF - 1: past that a seat's branches are not made (a
        // game near the limit has hundreds of timelines; the search crashed making one more).
        let nl = if SIDE[s] > 0 { self.lmax + 1 } else { self.lmin - 1 };
        let can_branch = (-LOFF..LOFF).contains(&nl);
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            if seat_of(e) != s {
                continue;
            }
            let b = line.last();
            for i in 0..N {
                let pc = b.sq[i];
                if pc == 0 || seat(pc) != s {
                    continue;
                }
                buf.clear();
                self.piece_moves(l, e, i, false, &mut buf);
                for m in buf.iter() {
                    if (can_branch || m.same_board() || self.line_end(m.tl) == m.tv) && keep(self, m) {
                        out.push(*m);
                    }
                }
            }
        }
    }

    /// The moves that make timeline `l`'s one move: from its latest board, or onto it.
    pub fn candidates(&self, s: usize, l: i32, out: &mut Vec<Move>, caps: bool) {
        let v = self.line_end(l);
        self.seat_moves(s, out, |_, m| ((m.fl == l && m.fv == v) || (m.tl == l && m.tv == v)) && (!caps || m.cap != 0));
    }

    /// Branches from boards other than `skip`'s that move the present back (the core's `shifts`).
    pub fn shifts(&self, s: usize, skip: Option<i32>, out: &mut Vec<Move>) {
        let pv = self.present_v();
        let nl = if SIDE[s] > 0 { self.lmax + 1 } else { self.lmin - 1 };
        let (amin, bits) = self.active_set(Some((nl, s)));
        let mut others = i32::MAX;
        for j in 0..(2 * LOFF) {
            if bit(&bits, j) {
                let l = amin + j;
                if self.line(l).is_some() {
                    others = others.min(self.line_end(l));
                }
            }
        }
        let nl_active = bit(&bits, nl - amin);
        if others == pv && !nl_active {
            return;
        }
        self.seat_moves(s, out, |p, m| Some(m.fl) != skip && !m.same_board() && p.line_end(m.tl) != m.tv && (others != pv || m.tv + 1 < pv));
    }

    // ------------------------------------------------------------------ making moves

    fn undo_rec(&self) -> Undo {
        Undo {
            appended: Vec::new(),
            created: None,
            lmin: self.lmin,
            lmax: self.lmax,
            alive: self.alive,
            points: self.points,
            out_order: self.out_order,
            outs: self.outs,
            over: self.over,
            sleeping: if self.sleeping.is_empty() { None } else { Some(self.sleeping.clone()) },
            hash: self.hash,
        }
    }

    fn append(&mut self, l: i32, b: Board, u: &mut Undo) {
        let line = self.line_mut(l);
        let v = line.start + line.boards.len() as i32;
        let h = b.hash;
        line.boards.push(b);
        self.hash ^= place_hash(h, l, v);
        u.appended.push(l);
    }

    /// The position after move `m` (the core's `applyMove`).
    pub fn apply(&mut self, m: &Move) -> Undo {
        let mut u = self.undo_rec();
        let src = self.board_at(m.fl, m.fv).unwrap().clone();
        let pc = src.sq[m.fs as usize];
        let s = seat(pc);
        let mut mv = pc | MOVED;
        let (tx, ty) = xy(m.ts as usize);
        if kind(mv) == P && promotes(s, tx, ty, self.teams) {
            mv = (mv & !7) | Q | PROMO;
        }
        let cap = if m.rook_from != NO_SQ { 0 } else { self.board_at(m.tl, m.tv).unwrap().sq[m.ts as usize] };
        let last_l;
        if m.same_board() {
            let mut nb = src;
            if m.rook_from != NO_SQ {
                let rook = nb.sq[m.rook_from as usize];
                nb.set(m.rook_to as usize, rook | MOVED);
                nb.set(m.rook_from as usize, 0);
            }
            nb.set(m.fs as usize, 0);
            nb.set(m.ts as usize, mv);
            last_l = m.fl;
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
                self.append(m.tl, arr, &mut u);
            } else {
                let nl = if SIDE[s] > 0 { self.lmax + 1 } else { self.lmin - 1 };
                if nl > 0 {
                    self.lmax = nl;
                } else {
                    self.lmin = nl;
                }
                last_l = nl;
                let h = arr.hash;
                self.lines[(nl + LOFF) as usize] = Some(Line { start: m.tv + 1, boards: vec![arr], creator: s as i8 });
                // (The active cache's key holds no creators: a seat's timeline may replace another's.)
                self.forget_active();
                self.hash ^= place_hash(h, nl, m.tv + 1);
                u.created = Some(nl);
            }
        }
        if cap != 0 {
            self.capture(s, cap, last_l);
        }
        self.wake_losses();
        u
    }

    pub fn undo(&mut self, u: Undo) {
        if let Some(nl) = u.created {
            self.lines[(nl + LOFF) as usize] = None;
            self.forget_active();
        }
        for &l in u.appended.iter().rev() {
            self.line_mut(l).boards.pop();
        }
        self.lmin = u.lmin;
        self.lmax = u.lmax;
        self.alive = u.alive;
        self.points = u.points;
        self.out_order = u.out_order;
        self.outs = u.outs;
        self.over = u.over;
        self.sleeping = u.sleeping.unwrap_or_default();
        self.hash = u.hash;
    }

    /// Several changes as one undo (the boards appended in order).
    fn undo_all(&mut self, us: Vec<Undo>) {
        for u in us.into_iter().rev() {
            self.undo(u);
        }
    }

    fn eliminate(&mut self, s: usize) {
        if !self.alive[s] {
            return;
        }
        self.alive[s] = false;
        self.outs += 1;
        self.out_order[s] = self.outs;
    }

    fn end_teams(&mut self, win_team: Option<usize>) {
        if self.over.is_some() {
            return;
        }
        self.over = Some(match win_team {
            Some(t) => Over { winners: (0..4).filter(|&s| TEAM[s] == t).fold(0, |a, s| a | 1 << s), draw: false },
            None => Over { winners: 0, draw: true },
        });
    }

    /// Seats by standing: points (FFA), then alive, then later out.
    pub fn ranking(&self) -> [usize; 4] {
        let mut r = [0, 1, 2, 3];
        r.sort_by(|&a, &b| {
            let pa = if self.scoring() { self.points[a] } else { 0 };
            let pb = if self.scoring() { self.points[b] } else { 0 };
            pb.cmp(&pa).then((self.alive[b] as i32).cmp(&(self.alive[a] as i32))).then(self.out_order[b].cmp(&self.out_order[a]))
        });
        r
    }

    fn check_last_standing(&mut self) {
        if self.over.is_some() || self.teams {
            return;
        }
        if self.alive.iter().filter(|&&a| a).count() <= 1 {
            let r = self.ranking();
            self.over = Some(Over { winners: 1 << r[0], draw: false });
        }
    }

    fn capture(&mut self, s: usize, cap: u8, l: i32) {
        let cs = seat(cap);
        let live = self.alive[cs];
        if kind(cap) == K {
            if !live {
                return;
            }
            if self.scoring() {
                self.points[s] += KING_POINTS;
            }
            self.eliminate(cs);
            if self.teams {
                self.end_teams(Some(TEAM[s]));
            } else {
                self.check_last_standing();
            }
            return;
        }
        if live && self.scoring() {
            let pts = if cap & PROMO != 0 { 1 } else { VALUES[kind(cap) as usize] };
            if self.is_active(l) {
                self.points[s] += pts;
            } else {
                self.sleeping.push(SleepPts { seat: s as u8, pts, l });
            }
        }
    }

    fn wake_losses(&mut self) {
        if self.sleeping.is_empty() {
            return;
        }
        let mut keep = Vec::new();
        let now: Vec<SleepPts> = std::mem::take(&mut self.sleeping);
        for d in now {
            if self.is_active(d.l) {
                self.points[d.seat as usize] += d.pts;
            } else {
                keep.push(d);
            }
        }
        self.sleeping = keep;
    }

    /// Pass the present's boards (an eliminated seat's, or a phantom pass).
    fn pass_present(&mut self, u: &mut Undo) {
        let pv = self.present_v();
        let ls: Vec<i32> = self.line_ids().filter(|&l| self.is_active(l) && self.line_end(l) == pv).collect();
        for l in ls {
            let nb = self.line(l).unwrap().last().clone();
            self.append(l, nb, u);
        }
    }

    /// Every timeline whose latest board is an eliminated seat's passes it on to the next living
    /// seat (the core's `skipDead`).
    fn skip_dead(&mut self, u: &mut Undo) {
        if self.over.is_some() || !self.alive.iter().any(|&a| a) || self.alive.iter().all(|&a| a) {
            return;
        }
        for l in self.lmin..=self.lmax {
            if self.line(l).is_none() {
                continue;
            }
            for _ in 0..4 {
                if self.alive[seat_of(self.line_end(l))] {
                    break;
                }
                let nb = self.line(l).unwrap().last().clone();
                self.append(l, nb, u);
            }
        }
    }

    // ------------------------------------------------------------------ check and turns

    /// Whether the piece on (l, v, i) can capture a royal of `d`.
    fn hits_royal(&self, l: i32, v: i32, i: usize, d: usize) -> bool {
        let Some(b) = self.board_at(l, v) else { return false };
        let pc = b.sq[i];
        let s = seat(pc);
        if s == d || !self.capturable(s, piece(K, d)) {
            return false;
        }
        let (x, y) = xy(i);
        let king_at = |tl: i32, tv: i32, tx: i32, ty: i32| matches!(self.at(tl, tv, tx, ty), Some(q) if q != 0 && kind(q) == K && seat(q) == d);
        let k = kind(pc);
        let vs = vecs();
        match k {
            P => {
                let (fx, fy) = FWD[s];
                for side in [-1, 1] {
                    let (cx, cy) = (x + fx + if fx == 0 { side } else { 0 }, y + fy + if fy == 0 { side } else { 0 });
                    if king_at(l, v, cx, cy) {
                        return true;
                    }
                }
                let dl = LDIR[s];
                king_at(l + dl, v - T, x, y) || king_at(l + dl, v + T, x, y)
            }
            NK => vs.knight.iter().any(|&[dx, dy, dt, dl]| king_at(l + dl, v + T * dt, x + dx, y + dy)),
            K => vs.queen.iter().any(|&[dx, dy, dt, dl]| king_at(l + dl, v + T * dt, x + dx, y + dy)),
            _ => {
                let list = match k {
                    R => &vs.rook,
                    B => &vs.bishop,
                    _ => &vs.queen,
                };
                let own = b.kings[d];
                let (kx, ky) = if own < MANY_KINGS { xy(own as usize) } else { (0, 0) };
                for &[dx, dy, dt, dl] in list {
                    if dt == 0 && dl == 0 && own != MANY_KINGS {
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
                        match self.at(l + dl * j, v + T * dt * j, x + dx * j, y + dy * j) {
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
        }
    }

    /// A move by `a` (on its latest boards) that captures a royal of `d`.
    pub fn royal_capture(&self, a: usize, d: usize) -> bool {
        if !self.alive[a] || self.over.is_some() {
            return false;
        }
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            if seat_of(e) != a {
                continue;
            }
            let b = line.last();
            for i in 0..N {
                let pc = b.sq[i];
                if pc != 0 && seat(pc) == a && self.hits_royal(l, e, i, d) {
                    return true;
                }
            }
        }
        false
    }

    /// The opponents that could take a royal of `seat` once it submits (check 'all'): each in
    /// turn before `seat` moves again, from their latest boards, the present's passed on by the
    /// players before them. A bit per checking seat (all of them with `all`, else the first).
    fn next_captures(&mut self, seat: usize, all: bool) -> u8 {
        self.next_captures_into(seat, all, None)
    }

    /// As `next_captures`, also listing every royal capture's (from, to) timelines in `spans`.
    fn next_captures_into(&mut self, seat: usize, all: bool, mut spans: Option<&mut Vec<(i32, i32)>>) -> u8 {
        if self.over.is_some() || self.king_capture {
            return 0;
        }
        let mut us = Vec::new();
        let mut u = self.undo_rec();
        self.skip_dead(&mut u);
        us.push(u);
        let mut found = 0u8;
        if self.over.is_none() {
            for k in 1..SEATS {
                let a = self.to_move();
                if a == seat {
                    break;
                }
                if self.alive[a] && !self.partners(a, seat) {
                    if let Some(sp) = spans.as_deref_mut() {
                        let n = sp.len();
                        self.royal_spans(a, seat, sp);
                        if sp.len() > n {
                            found |= 1 << a;
                        }
                    } else if self.royal_capture(a, seat) {
                        found |= 1 << a;
                        if !all {
                            break;
                        }
                    }
                }
                if k == SEATS - 1 {
                    break;
                }
                let mut u = self.undo_rec();
                self.pass_present(&mut u);
                self.skip_dead(&mut u);
                us.push(u);
                if self.over.is_some() {
                    break;
                }
            }
        }
        self.undo_all(us);
        found
    }

    /// Every royal capture of `d` by `a` from its latest boards, as (from, to) timelines.
    fn royal_spans(&self, a: usize, d: usize, out: &mut Vec<(i32, i32)>) {
        if !self.alive[a] || self.over.is_some() {
            return;
        }
        let mut buf = Vec::new();
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            if seat_of(e) != a {
                continue;
            }
            let b = line.last();
            for i in 0..N {
                let pc = b.sq[i];
                if pc == 0 || seat(pc) != a || !self.hits_royal(l, e, i, d) {
                    continue;
                }
                buf.clear();
                self.piece_moves(l, e, i, true, &mut buf);
                for m in &buf {
                    if m.cap != 0 && kind(m.cap) == K && seat(m.cap) == d {
                        out.push((m.fl, m.tl));
                    }
                }
            }
        }
    }

    /// The opponents that will take a king of `x` on a timeline off the present (its latest
    /// board ahead of the present, or inactive), moving there before `x` or its partner can,
    /// from the board's owner on (an inactive board waits for its owner: only the owner's own).
    /// The check rule passes only the present's boards: a king left on such a board, or a
    /// travel that moves the present back away from it, only delays the capture. As bits; the
    /// board's own attacks (the boards passed on are its copies).
    pub fn doomed(&self, x: usize) -> u8 {
        let mut found = 0u8;
        if self.over.is_some() {
            return 0;
        }
        let pv = self.present_v();
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let bd = line.last();
            let ks = bd.kings[x];
            if ks == NO_SQ {
                continue;
            }
            let e = line.end();
            let active = self.is_active(l);
            if e == pv && active {
                continue;
            }
            let b = seat_of(e);
            let mut seats = 0u8;
            for k in 0..SEATS {
                let a = (b + k) % SEATS;
                if a == x || (k > 0 && !active) || (self.alive[a] && self.partners(a, x)) {
                    break;
                }
                if self.alive[a] {
                    seats |= 1 << a;
                }
            }
            if seats & !found == 0 {
                continue;
            }
            for i in 0..N {
                let pc = bd.sq[i];
                if pc == 0 || seats >> seat(pc) & 1 == 0 || found >> seat(pc) & 1 != 0 {
                    continue;
                }
                let (px, py) = xy(i);
                let hit = |k: usize| {
                    let (kx, ky) = xy(k);
                    attacks_on_board(bd, pc, px, py, kx, ky)
                };
                let takes = if ks < MANY_KINGS { hit(ks as usize) } else { (0..N).any(|k| bd.sq[k] != 0 && kind(bd.sq[k]) == K && seat(bd.sq[k]) == x && hit(k)) };
                if takes {
                    found |= 1 << seat(pc);
                }
            }
        }
        found
    }

    /// Whether `seat` is in check at its turn's start (if it passed, an opponent could take a royal).
    pub fn in_check(&mut self, seat: usize) -> bool {
        let mut u = self.undo_rec();
        self.pass_present(&mut u);
        let r = self.next_captures(seat, false) != 0;
        self.undo(u);
        r
    }

    /// Who checkmated `seat`: of the opponents checking its king, the latest to move.
    fn mate_credit(&mut self, seat: usize) -> usize {
        let mut u = self.undo_rec();
        self.pass_present(&mut u);
        let by = self.next_captures(seat, true);
        self.undo(u);
        for k in 1..SEATS {
            let a = (seat + SEATS - k) % SEATS;
            if by >> a & 1 != 0 {
                return a;
            }
        }
        (seat + 1) % SEATS
    }

    /// Whether the turn so far (in which `s` moves) may be submitted.
    pub fn can_submit(&mut self, s: usize) -> bool {
        if self.over.is_some() {
            return true;
        }
        if self.to_move() == s {
            return false;
        }
        self.next_captures(s, false) == 0
    }

    /// Search for a legal turn of `seat` (where it is to move): the core's `findLegalTurn`, node
    /// for node (its answer, a turn, none or unknown past the budget, decides eliminations).
    pub fn find_legal_turn(&mut self, seat: usize, budget: usize) -> Legal {
        let mut path = Vec::new();
        let mut order = |_: &Pos, _: &mut Vec<Move>| {};
        self.turn_search(seat, budget, None, &mut order, &mut path)
    }

    /// A legal turn of `seat` (where it is to move), its moves in order, each board's moves tried
    /// in `order`'s order: the search's cheap turns and its fallback.
    pub fn legal_path(&mut self, seat: usize, budget: usize, order: &mut dyn FnMut(&Pos, &mut Vec<Move>)) -> Option<Vec<Move>> {
        let mut path = Vec::new();
        if self.turn_search(seat, budget, None, order, &mut path) == Legal::Found { Some(path) } else { None }
    }

    fn turn_search(&mut self, seat: usize, budget: usize, deadline: Option<std::time::Instant>, order: &mut dyn FnMut(&Pos, &mut Vec<Move>), path: &mut Vec<Move>) -> Legal {
        let next_seat = (seat + 1) % SEATS;
        let can_kill = {
            let mut ms = Vec::new();
            self.seat_moves(seat, &mut ms, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat_of_piece(m.cap)]);
            !ms.is_empty()
        };
        let cut_ok = !self.king_capture && !can_kill && self.alive[next_seat] && !self.partners(seat, next_seat);
        let all_checks = cut_ok && self.over.is_none() && self.in_check(seat);
        let mut cx = Cx { seat, next_seat, can_kill, cut_ok, all_checks, budget: budget.min(QUICK_BUDGET), deadline, nodes: 0 };
        if cut_ok {
            if let Ok(true) = self.turn_rec(&mut cx, false, None, true, order, path) {
                return Legal::Found;
            }
            path.clear();
        }
        cx.nodes = 0;
        cx.budget = budget;
        match self.turn_rec(&mut cx, false, None, false, order, path) {
            Ok(true) => Legal::Found,
            Ok(false) => Legal::None,
            Err(()) => {
                path.clear();
                Legal::Unknown
            }
        }
    }

    /// The moves that make timeline `l`'s one move, each with whether it lands on a latest board.
    fn cands(&self, seat: usize, l: i32) -> Vec<(Move, bool)> {
        let mut ms = Vec::new();
        self.candidates(seat, l, &mut ms, false);
        ms.into_iter().map(|m| (m, self.line_end(m.tl) == m.tv)).collect()
    }

    /// Whether a move found earlier in the turn is still possible: its boards are still latest.
    fn still_valid(&self, m: &Move, on_end: bool) -> bool {
        self.line_end(m.fl) == m.fv && (!on_end || self.line_end(m.tl) == m.tv)
    }

    fn ordered(&self, mut cs: Vec<(Move, bool)>, order: &mut dyn FnMut(&Pos, &mut Vec<Move>)) -> Vec<(Move, bool)> {
        let mut ms: Vec<Move> = cs.iter().map(|c| c.0).collect();
        order(self, &mut ms);
        let mut out = Vec::with_capacity(cs.len());
        for m in ms {
            if let Some(i) = cs.iter().position(|c| c.0 == m) {
                out.push(cs.swap_remove(i));
            }
        }
        out
    }

    /// The timelines on the paths of the checks `seat` faces if it stopped now (the core's
    /// `checkLines`), or None if some check's path has no timeline `seat` can still change.
    fn check_lines(&mut self, seat: usize) -> Option<Vec<i32>> {
        let mut u = self.undo_rec();
        self.pass_present(&mut u);
        let mut spans = Vec::new();
        self.next_captures_into(seat, true, Some(&mut spans));
        self.undo(u);
        let mut focus = Vec::new();
        for (a, b) in spans {
            let mut open = false;
            for l in a.min(b)..=a.max(b) {
                if self.line(l).is_some() && seat_of(self.line_end(l)) == seat {
                    open = true;
                    if !focus.contains(&l) {
                        focus.push(l);
                    }
                }
            }
            if !open {
                return None;
            }
        }
        Some(focus)
    }

    /// Apply, count a node, and whether the move hands the next player a royal (the cut).
    fn try_cut(&mut self, cx: &mut Cx, m: &Move) -> Result<(Undo, bool, bool), ()> {
        let lines = self.line_count();
        let u = self.apply(m);
        cx.nodes += 1;
        if cx.out() {
            self.undo(u);
            return Err(());
        }
        let branches = self.line_count() != lines;
        let cut = !self.king_capture && !branches && self.over.is_none() && self.royal_capture(cx.next_seat, cx.seat);
        Ok((u, branches, cut))
    }

    fn line_count(&self) -> usize {
        (self.lmin..=self.lmax).filter(|&l| self.line(l).is_some()).count()
    }

    #[allow(clippy::type_complexity)]
    fn turn_rec(&mut self, cx: &mut Cx, branched: bool, pools: Option<&[(i32, Vec<(Move, bool)>)]>, quick: bool, order: &mut dyn FnMut(&Pos, &mut Vec<Move>), path: &mut Vec<Move>) -> Result<bool, ()> {
        cx.nodes += 1;
        if cx.out() {
            return Err(());
        }
        let seat = cx.seat;
        if self.over.is_some() {
            return Ok(self.alive[seat]);
        }
        if self.to_move() != seat {
            if self.next_captures(seat, false) == 0 {
                return Ok(true);
            }
            if !cx.can_kill {
                return Ok(false);
            }
            // A royal capture elsewhere may remove the checking player.
            let mut ms = Vec::new();
            self.seat_moves(seat, &mut ms, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat_of_piece(m.cap)]);
            order(self, &mut ms);
            for m in ms {
                if self.descend(cx, &m, true, None, quick, order, path)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let must = self.must(seat);
        let Some(&m0) = must.first() else { return Ok(false) };
        if !cx.cut_ok || (branched && !quick) {
            let cs = self.cands(seat, m0);
            for (m, _) in self.ordered(cs, order) {
                if self.descend(cx, &m, true, None, quick, order, path)? {
                    return Ok(true);
                }
            }
            return if quick { Ok(false) } else { self.shifts_rec(cx, Some(m0), order, path) };
        }
        if quick {
            // One timeline's moves, each checked only when tried.
            let focus = if cx.all_checks { self.check_lines(seat) } else { None };
            if cx.all_checks && focus.is_none() {
                return Ok(false);
            }
            let first = focus.as_ref().and_then(|f| must.iter().copied().find(|l| f.contains(l))).unwrap_or(m0);
            let cs = self.cands(seat, first);
            for (m, _) in self.ordered(cs, order) {
                let (u, branches, cut) = self.try_cut(cx, &m)?;
                if cut {
                    self.undo(u);
                    continue;
                }
                path.push(m);
                let r = self.turn_rec(cx, branches, None, true, order, path);
                self.undo(u);
                match r {
                    Ok(true) => return Ok(true),
                    Ok(false) => {
                        path.pop();
                    }
                    Err(()) => return Err(()),
                }
            }
            return Ok(false);
        }
        // Forward checking: every must-move timeline's moves that do not hand the next player a
        // royal; the timeline with the fewest goes first, and one with none fails at once.
        let mut next: Vec<(i32, Vec<(Move, bool)>)> = Vec::new();
        let mut best: Option<usize> = None;
        let mut branch_of: Vec<Vec<bool>> = Vec::new();
        for &l in &must {
            let pool: Vec<(Move, bool)> = match pools.and_then(|ps| ps.iter().find(|x| x.0 == l)) {
                Some((_, ps)) => ps.iter().filter(|c| self.still_valid(&c.0, c.1)).copied().collect(),
                None => self.cands(seat, l),
            };
            let mut ok = Vec::new();
            let mut br = Vec::new();
            for c in pool {
                let (u, branches, cut) = self.try_cut(cx, &c.0)?;
                self.undo(u);
                if cut {
                    continue;
                }
                ok.push(c);
                br.push(branches);
            }
            if ok.is_empty() {
                return self.shifts_rec(cx, None, order, path);
            }
            if best.is_none_or(|b| ok.len() < next[b].1.len()) {
                best = Some(next.len());
            }
            next.push((l, ok));
            branch_of.push(br);
        }
        let b = best.unwrap();
        let best_line = next[b].0;
        let items: Vec<(Move, bool)> = next[b].1.clone();
        let brs = branch_of[b].clone();
        for (m, _) in self.ordered(items.clone(), order) {
            let i = items.iter().position(|c| c.0 == m).unwrap();
            let u = self.apply(&m);
            path.push(m);
            let r = self.turn_rec(cx, brs[i], Some(&next), false, order, path);
            self.undo(u);
            match r {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    path.pop();
                }
                Err(()) => return Err(()),
            }
        }
        self.shifts_rec(cx, Some(best_line), order, path)
    }

    #[allow(clippy::too_many_arguments)]
    fn descend(&mut self, cx: &mut Cx, m: &Move, branched: bool, pools: Option<&[(i32, Vec<(Move, bool)>)]>, quick: bool, order: &mut dyn FnMut(&Pos, &mut Vec<Move>), path: &mut Vec<Move>) -> Result<bool, ()> {
        let u = self.apply(m);
        path.push(*m);
        let r = self.turn_rec(cx, branched, pools, quick, order, path);
        self.undo(u);
        if r != Ok(true) {
            path.pop();
        }
        r
    }

    /// The branches that move the present back (tried after the turns through `skip`'s board).
    fn shifts_rec(&mut self, cx: &mut Cx, skip: Option<i32>, order: &mut dyn FnMut(&Pos, &mut Vec<Move>), path: &mut Vec<Move>) -> Result<bool, ()> {
        let mut sh = Vec::new();
        self.shifts(cx.seat, skip, &mut sh);
        order(self, &mut sh);
        for m in sh {
            if self.descend(cx, &m, true, None, false, order, path)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The bot's legal-turn finder (the core's `findLegalTurn` decides eliminations; this only
    /// has to find a turn fast, or show there is none): `seat`'s turn, its moves in order.
    /// Found, None, or Unknown past `budget` nodes or `deadline`.
    ///
    /// A check that, if `seat` stopped now, runs only across timelines it can no longer move
    /// stays to the end of the turn: those boards are final, and without a branch the boards
    /// passed before each opponent moves are too. So a position with one is dead, and the turn
    /// moves first the timelines of the check with the fewest left to move, each move's results
    /// tried in order of the checks they leave. Failed positions are remembered by hash.
    /// (A branch can change which boards are passed; the rule is kept after one all the same.)
    /// With a royal capture available (the checking player may be removed), the core's search.
    pub fn find_turn(&mut self, seat: usize, budget: usize, deadline: Option<std::time::Instant>, path: &mut Vec<Move>) -> Legal {
        path.clear();
        if self.over.is_some() || self.to_move() != seat {
            return if self.over.is_some() || self.can_submit(seat) { Legal::Found } else { Legal::None };
        }
        let can_kill = {
            let mut ms = Vec::new();
            self.seat_moves(seat, &mut ms, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat_of_piece(m.cap)]);
            !ms.is_empty()
        };
        if can_kill {
            let mut order = |_: &Pos, _: &mut Vec<Move>| {};
            return self.turn_search(seat, budget, deadline, &mut order, path);
        }
        // The core's search first, briefly (its quick pass and order find most turns at once).
        if self.turn_search(seat, PREPASS_BUDGET, deadline, &mut |_: &Pos, _: &mut Vec<Move>| {}, path) == Legal::Found {
            return Legal::Found;
        }
        path.clear();
        let mut fx = Fx { seat, budget, deadline, nodes: 0, clock_at: 0, failed: std::collections::HashSet::new() };
        let Some((checks, _)) = self.open_checks(seat) else { return Legal::None };
        match self.fx_rec(&mut fx, checks, path) {
            Ok(true) => Legal::Found,
            Ok(false) => {
                path.clear();
                Legal::None
            }
            Err(()) => {
                path.clear();
                Legal::Unknown
            }
        }
    }

    /// The checks `seat` faces if it stopped now, each as the timelines it must still move that
    /// can change it: those on its path, or linked by a move to one of its own timelines on the
    /// path that it need not move; empty if only a branch can change it. None if some check has
    /// none and no branch can change it either (`branches_neutral`): it stays. With it, whether
    /// some check stays but for a branch.
    fn open_checks(&mut self, seat: usize) -> Option<(Vec<Vec<i32>>, bool)> {
        let mut u = self.undo_rec();
        self.pass_present(&mut u);
        let mut spans = Vec::new();
        self.next_captures_into(seat, true, Some(&mut spans));
        self.undo(u);
        let must = self.must(seat);
        let mut links: Option<Vec<(i32, i32)>> = None;
        let mut shifts: Option<Vec<i32>> = None;
        let mut out: Vec<Vec<i32>> = Vec::new();
        let mut dead = false;
        let mut neutral: Option<bool> = None;
        let k = must.len() + 1;
        let mut stays = |p: &Self| -> bool {
            // Unless a branch can change which boards are passed (then only branches are tried).
            dead = true;
            *neutral.get_or_insert_with(|| p.branches_neutral(seat, k))
        };
        for (a, b) in spans {
            let (a, b) = (a.min(b), a.max(b));
            let mut open: Vec<i32> = must.iter().copied().filter(|&l| a <= l && l <= b).collect();
            if open.is_empty() {
                let may: Vec<i32> = (a..=b).filter(|&l| self.line(l).is_some() && seat_of(self.line_end(l)) == seat).collect();
                if may.is_empty() {
                    if stays(self) {
                        return None;
                    }
                    // (Only a branch can change it.)
                    if !out.contains(&open) {
                        out.push(open);
                    }
                    continue;
                }
                // Its own timelines it need not move change only by a move to or from one it must.
                let ls = links.get_or_insert_with(|| {
                    let mut ms = Vec::new();
                    self.seat_moves(seat, &mut ms, |p, m| !m.same_board() && p.line_end(m.tl) == m.tv && (must.contains(&m.fl) != must.contains(&m.tl)));
                    ms.iter().map(|m| if must.contains(&m.fl) { (m.tl, m.fl) } else { (m.fl, m.tl) }).collect()
                });
                for &(m, l) in ls.iter() {
                    if may.contains(&m) && !open.contains(&l) {
                        open.push(l);
                    }
                }
                if open.is_empty() {
                    let sh = shifts.get_or_insert_with(|| {
                        let mut ms = Vec::new();
                        self.shifts(seat, None, &mut ms);
                        ms.iter().map(|m| m.fl).collect()
                    });
                    if !sh.iter().any(|l| may.contains(l)) && stays(self) {
                        return None;
                    }
                }
            }
            if !out.contains(&open) {
                out.push(open);
            }
        }
        Some((out, dead))
    }

    /// Whether up to `k` branches by `seat` (its next new timelines) leave every check of a
    /// position as it is: the new timelines are not active (an active one could move the present
    /// back, any time later in the turn), and every timeline they make active ends after the
    /// present, so it only gains passed boards (more pieces that attack, never fewer; no board on
    /// any path changes) and none becomes one `seat` must move. A new timeline lies beyond every
    /// other, on no path.
    fn branches_neutral(&self, seat: usize, k: usize) -> bool {
        let pv = self.present_v();
        let side = SIDE[seat];
        if self.teams {
            let (a, b) = Self::range_of(self.lmin, self.lmax);
            for j in 1..=k as i32 {
                let (lmin, lmax) = if side > 0 { (self.lmin, self.lmax + j) } else { (self.lmin - j, self.lmax) };
                let (a2, b2) = Self::range_of(lmin, lmax);
                let nl = if side > 0 { lmax } else { lmin };
                if (a2..=b2).contains(&nl) {
                    return false;
                }
                if self.line_ids().any(|l| !(a..=b).contains(&l) && (a2..=b2).contains(&l) && self.line_end(l) <= pv) {
                    return false;
                }
            }
            return true;
        }
        let mut count = [0i32; 4];
        let mut made: [Vec<i32>; 4] = Default::default();
        for c in 0..4 {
            let ls: Box<dyn Iterator<Item = i32>> = if SIDE[c] > 0 { Box::new(0..=self.lmax) } else { Box::new((self.lmin..=0).rev()) };
            for l in ls {
                if self.line(l).is_some_and(|x| x.creator == c as i8) {
                    made[c].push(l);
                    count[c] += 1;
                }
            }
        }
        let fewest = |cnt: &[i32; 4], c: usize| (0..4).filter(|&t| t != c && self.alive[t]).map(|t| cnt[t]).min();
        if fewest(&count, seat).is_none_or(|f| count[seat] + 1 <= f + 1) {
            return false;
        }
        // A seat's i-th timeline is active while i <= fewest + 1 (every one without a fewest).
        let act = |f: Option<i32>, c: usize| f.map_or(count[c], |f| (f + 1).min(count[c]).max(0)) as usize;
        for j in 1..=k as i32 {
            let mut c2 = count;
            c2[seat] += j;
            for c in 0..4 {
                if c == seat {
                    continue;
                }
                let (a1, a2) = (act(fewest(&count, c), c), act(fewest(&c2, c), c));
                if a2 > a1 && made[c][a1..a2].iter().any(|&l| self.line_end(l) <= pv) {
                    return false;
                }
            }
        }
        true
    }

    fn fx_rec(&mut self, fx: &mut Fx, checks: Vec<Vec<i32>>, path: &mut Vec<Move>) -> Result<bool, ()> {
        fx.nodes += 1;
        if fx.out() {
            return Err(());
        }
        let seat = fx.seat;
        let must = self.must(seat);
        if must.is_empty() || fx.failed.contains(&self.hash) {
            return Ok(false);
        }
        // The branches that move the present and end the turn at once first (each a leaf). A
        // check only a branch can change: the other branches that move the present next. Then the
        // moves of one timeline of the check with the fewest timelines left to move, the one of
        // them with the fewest moves left (one with none: only the branches that move the present).
        let shift_only = checks.iter().any(|c| c.is_empty());
        if self.fx_shifts(fx, None, !shift_only, path)? {
            return Ok(true);
        }
        let mut line = None;
        let mut kids: Vec<(usize, Move, Vec<Vec<i32>>)> = Vec::new();
        let set: &[i32] = checks.iter().filter(|c| !c.is_empty()).min_by_key(|c| c.len()).map_or(&must[..1], |c| &c[..]);
        for &l in set {
            let mut ms = Vec::new();
            self.candidates(seat, l, &mut ms, false);
            let mut ks = Vec::new();
            if self.fx_kids(fx, ms, &mut ks, path)? {
                return Ok(true);
            }
            if line.is_none() || ks.len() < kids.len() {
                line = Some(l);
                kids = ks;
            }
            if kids.is_empty() {
                break;
            }
        }
        // (Ties: captures first, the bigger first.)
        kids.sort_by_key(|k| (k.0, std::cmp::Reverse(if k.1.cap == 0 { 0 } else { VALUES[kind(k.1.cap) as usize] + 1 })));
        for (_, m, c) in kids {
            let u = self.apply(&m);
            path.push(m);
            let r = self.fx_rec(fx, c, path);
            self.undo(u);
            match r {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    path.pop();
                }
                Err(()) => return Err(()),
            }
        }
        if !shift_only && self.fx_shifts(fx, line, false, path)? {
            return Ok(true);
        }
        fx.failed.insert(self.hash);
        Ok(false)
    }

    /// The finder's children: each move applied, a turn it ends checked (true: found, the move
    /// pushed), else its result scored by the checks it leaves into `kids` (dead ones dropped).
    fn fx_kids(&mut self, fx: &mut Fx, ms: Vec<Move>, kids: &mut Vec<(usize, Move, Vec<Vec<i32>>)>, path: &mut Vec<Move>) -> Result<bool, ()> {
        let seat = fx.seat;
        for m in ms {
            fx.nodes += 1;
            if fx.out() {
                return Err(());
            }
            let u = self.apply(&m);
            if self.over.is_some() || self.to_move() != seat {
                let ok = if self.over.is_some() { self.alive[seat] } else { self.next_captures(seat, false) == 0 };
                self.undo(u);
                if ok {
                    path.push(m);
                    return Ok(true);
                }
                continue;
            }
            let c = if fx.failed.contains(&self.hash) { None } else { self.open_checks(seat) };
            self.undo(u);
            if let Some((c, dead)) = c {
                kids.push((c.len() + if dead { 1000 } else { 0 }, m, c));
            }
        }
        Ok(false)
    }

    /// The finder's branches that move the present back, from boards other than `skip`'s.
    /// (`leaves`: only those that end the turn, each checked as it is.)
    fn fx_shifts(&mut self, fx: &mut Fx, skip: Option<i32>, leaves: bool, path: &mut Vec<Move>) -> Result<bool, ()> {
        let seat = fx.seat;
        let mut sh = Vec::new();
        self.shifts(seat, skip, &mut sh);
        // Those that end the turn first (each a leaf), then the rest by the checks they leave.
        let mut rest: Vec<(usize, Move, Vec<Vec<i32>>)> = Vec::new();
        for m in sh {
            fx.nodes += 1;
            if fx.out() {
                return Err(());
            }
            let u = self.apply(&m);
            if self.over.is_some() || self.to_move() != seat {
                let ok = if self.over.is_some() { self.alive[seat] } else { self.next_captures(seat, false) == 0 };
                self.undo(u);
                if ok {
                    path.push(m);
                    return Ok(true);
                }
                continue;
            }
            if leaves {
                self.undo(u);
                continue;
            }
            let c = if fx.failed.contains(&self.hash) { None } else { self.open_checks(seat) };
            self.undo(u);
            if let Some((c, dead)) = c {
                rest.push((c.len() + if dead { 1000 } else { 0 }, m, c));
            }
        }
        rest.sort_by_key(|k| k.0);
        for (_, m, c) in rest {
            let u = self.apply(&m);
            path.push(m);
            let r = self.fx_rec(fx, c, path);
            self.undo(u);
            match r {
                Ok(true) => return Ok(true),
                Ok(false) => {
                    path.pop();
                }
                Err(()) => return Err(()),
            }
        }
        Ok(false)
    }

    /// The search's turn start: sleeping points that woke and eliminated seats' boards passed
    /// (a missing legal turn is found by the search itself).
    pub fn start_turn(&mut self) -> Undo {
        let mut u = self.undo_rec();
        self.wake_losses();
        self.skip_dead(&mut u);
        u
    }

    /// The search's end of a seat without a legal turn: out (checkmate or stalemate) and the
    /// boards passed on to the next living seat.
    pub fn stuck(&mut self, s: usize) -> Undo {
        let mut u = self.undo_rec();
        self.no_legal_turn(s);
        self.skip_dead(&mut u);
        u
    }

    /// Start the turn of the present's owner (the core's `beginTurn`): sleeping points that woke,
    /// eliminated seats' boards passed, and a player without a legal turn out at once.
    pub fn begin_turn(&mut self) -> Vec<Undo> {
        let mut us = Vec::new();
        let mut u = self.undo_rec();
        self.wake_losses();
        for _ in 0..2 * SEATS {
            self.skip_dead(&mut u);
            if self.over.is_some() {
                break;
            }
            let s = self.to_move();
            if self.find_legal_turn(s, LEGAL_BUDGET) != Legal::None {
                break;
            }
            self.no_legal_turn(s);
            if self.over.is_some() {
                break;
            }
            us.push(u);
            u = self.undo_rec();
        }
        us.push(u);
        us
    }

    /// The end of a seat without a legal turn: checkmate (out, its mater scores) or stalemate (out
    /// with 20 points; in Teams the game is drawn).
    pub fn no_legal_turn(&mut self, s: usize) {
        if self.in_check(s) {
            let by = self.mate_credit(s);
            self.eliminate(s);
            if self.teams {
                self.end_teams(Some(TEAM[by]));
                return;
            }
            self.points[by] += MATE_POINTS;
        } else {
            self.eliminate(s);
            if self.teams {
                self.over = Some(Over { winners: 0, draw: true });
                return;
            }
            self.points[s] += STALEMATE_POINTS;
        }
        self.check_last_standing();
    }

    /// The seats whose living kings `s`'s pieces attack from every latest board (whoever's turn).
    pub fn projected_hits(&self, s: usize) -> u8 {
        let mut hit = 0u8;
        if !self.alive[s] {
            return 0;
        }
        for l in self.lmin..=self.lmax {
            let Some(line) = self.line(l) else { continue };
            let e = line.end();
            let b = line.last();
            for i in 0..N {
                let pc = b.sq[i];
                if pc == 0 || seat(pc) != s {
                    continue;
                }
                // Every king the piece attacks (a fork counts each), as the core's kingsAttacked.
                for d in 0..4 {
                    if d != s && self.alive[d] && hit >> d & 1 == 0 && self.hits_royal(l, e, i, d) {
                        hit |= 1 << d;
                    }
                }
            }
        }
        hit
    }

    /// Submit `s`'s turn (the core's `submitTurn`): points for attacking several kings, then the
    /// next turn begins.
    pub fn submit(&mut self, s: usize) -> Vec<Undo> {
        let mut u = self.undo_rec();
        if self.over.is_none() && self.scoring() {
            let n = self.projected_hits(s).count_ones() as usize;
            self.points[s] += MULTI_CHECK[n.min(3)];
        }
        let mut us = vec![std::mem::replace(&mut u, self.undo_rec())];
        us.extend(self.begin_turn());
        us
    }

    pub fn undo_many(&mut self, us: Vec<Undo>) {
        self.undo_all(us);
    }
}

/// A legal-turn search's facts and node count.
struct Cx {
    seat: usize,
    next_seat: usize,
    can_kill: bool,
    cut_ok: bool,
    all_checks: bool,
    budget: usize,
    /// The bot's finder only (the core's search has none).
    deadline: Option<std::time::Instant>,
    nodes: usize,
}

impl Cx {
    /// Past the budget, or (every 64 nodes) the deadline.
    fn out(&self) -> bool {
        self.nodes > self.budget || (self.nodes & 63 == 0 && self.deadline.is_some_and(|d| std::time::Instant::now() >= d))
    }
}

/// The core's QUICK_BUDGET: the quick pass's nodes.
const QUICK_BUDGET: usize = 200;

#[inline(always)]
fn seat_of_piece(c: u8) -> usize {
    seat(c)
}

/// As chess.com's: the 8th rank from the seat's side in free-for-all, the 11th in Teams.
pub fn promotes(s: usize, x: i32, y: i32, teams: bool) -> bool {
    let r = if teams { 11 } else { 8 };
    match s {
        0 => y == r - 1,
        1 => x == r - 1,
        2 => y == 14 - r,
        _ => x == 14 - r,
    }
}

/// Whether `pc` at (px, py) attacks (x, y) on board `b` (spatially).
fn attacks_on_board(b: &Board, pc: u8, px: i32, py: i32, x: i32, y: i32) -> bool {
    let (dx, dy) = (x - px, y - py);
    if dx == 0 && dy == 0 {
        return false;
    }
    let (ax, ay) = (dx.abs(), dy.abs());
    match kind(pc) {
        P => {
            let (fx, fy) = FWD[seat(pc)];
            if fx == 0 { dy == fy && ax == 1 } else { dx == fx && ay == 1 }
        }
        NK => (ax == 1 && ay == 2) || (ax == 2 && ay == 1),
        K => ax <= 1 && ay <= 1,
        k => {
            let straight = ax == 0 || ay == 0;
            let diag = ax == ay;
            if k == R && !straight || k == B && !diag || k == Q && !straight && !diag {
                return false;
            }
            let (sx, sy) = (dx.signum(), dy.signum());
            (1..ax.max(ay)).all(|i| b.sq[idx(px + sx * i, py + sy * i)] == 0)
        }
    }
}

/// The core-search nodes the bot's finder tries first.
const PREPASS_BUDGET: usize = 2000;

/// The bot's legal-turn finder's state.
struct Fx {
    seat: usize,
    budget: usize,
    deadline: Option<std::time::Instant>,
    nodes: usize,
    /// The node count at which the clock is read next.
    clock_at: usize,
    failed: std::collections::HashSet<u64>,
}

impl Fx {
    fn out(&mut self) -> bool {
        if self.nodes > self.budget {
            return true;
        }
        if self.nodes >= self.clock_at {
            self.clock_at = self.nodes + 32;
            return self.deadline.is_some_and(|d| std::time::Instant::now() >= d);
        }
        false
    }
}
