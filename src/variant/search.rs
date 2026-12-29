//! Alpha-beta search of the rule variants, generic over the variant.
//!
//! A turn is searched step by step: each move (one depth each), each duck placement (free, but
//! only the best few by [`duck_scores`] are tried, as wakwak prunes its neutral ducks), and the
//! submit, which hands the position to the other seat with the score negated. The moves of a
//! turn follow findLegalTurn's order (the first timeline that must move, or a branch that moves
//! the present), so a turn's moves are not searched in every order; the transposition table
//! catches the rest. A partial turn that cannot be finished scores [`NONE`]; a turn start where
//! every way fails is the variant's stalemate or mate.

use super::eval::*;
use super::pos::*;
use super::step_json;
use crate::obj;
use crate::web::json::Json;
use std::marker::PhantomData;
use std::time::{Duration, Instant};

pub const MATE: i32 = 30000;
pub const INF: i32 = 31000;
/// A partial turn that cannot be completed (worse than any score).
pub const NONE: i32 = -32000;
const MAXPLY: usize = 120;
const MATE_BOUND: i32 = MATE - 1000;
/// Root aspiration window (centipawns), doubled on every fail.
const ASP_WINDOW: i32 = 40;
/// Reverse futility margin per depth step (centipawns).
const RFP_MARGIN: i32 = 120;
/// Static values stay well inside the mate scores (many timelines add up).
const EVAL_MAX: i32 = 20000;

#[derive(Clone, Copy, Default)]
struct Tte {
    key: u64,
    step: u64,
    score: i32,
    depth: i16,
    bound: u8,
}
const EXACT: u8 = 1;
const LOWER: u8 = 2;
const UPPER: u8 = 3;

/// 5DUCI `stop` for a running `vsearch` (the native engine; the browser stops it by its clock).
pub static VSTOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A step as one word (for the hash table and killers).
pub fn pack(st: &Step) -> u64 {
    match *st {
        Step::Submit => 1,
        Step::Place(l, v, i) => (2u64 << 62) | ((((l + 256) & 511) as u64) << 30) | (((v & 0xfffff) as u64) << 8) | i as u64,
        Step::Move(m) => {
            (3u64 << 62)
                | (((m.fl + 256) & 511) as u64)
                | (((m.fv & 8191) as u64) << 9)
                | ((m.fs as u64) << 22)
                | ((((m.tl + 256) & 511) as u64) << 30)
                | (((m.tv & 8191) as u64) << 39)
                | ((m.ts as u64) << 52)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub depth: i32,
    pub nodes: u64,
    pub movetime: Option<Duration>,
    /// Kairos's levels 1 to 8 (8: full strength).
    pub level: u8,
    /// MultiPV: how many best turns (each by its first step) to search and report.
    pub multipv: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { depth: 64, nodes: 0, movetime: Some(Duration::from_millis(1000)), level: 8, multipv: 1 }
    }
}

/// A search's answer: the turn to play, its score for the mover, the line after it.
#[derive(Clone, Debug, Default)]
pub struct Thought {
    pub turn: Vec<Step>,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub pv: Vec<Step>,
    pub millis: u64,
    /// MultiPV: every line of the last finished depth, best first (score, steps).
    pub lines: Vec<(i32, Vec<Step>)>,
}

/// One finished depth, for progress reports.
pub struct Iter<'a> {
    pub depth: i32,
    pub nodes: u64,
    pub millis: u64,
    pub lines: &'a [(i32, Vec<Step>)],
}

pub struct Search<RU: Rules> {
    pub p: Pos,
    tt: Vec<Tte>,
    pub nodes: u64,
    lim_nodes: u64,
    deadline: Option<Instant>,
    pub stopped: bool,
    /// A root step of the running depth scored above its window (see `think`).
    raised: bool,
    killers: Vec<[u64; 2]>,
    history: Vec<i32>,
    pv: Vec<Vec<Step>>,
    /// Kairos's levels (super::skill): percent of the multiverse terms understood, and extra
    /// plies a move to another board costs.
    understanding: i32,
    travel_red: i32,
    vals: [i32; 16],
    /// MultiPV: first steps the root skips (the lines found already at this depth).
    excluded: Vec<u64>,
    /// Royal-capture answers by position (check variants: `can_submit`, `in_check_fast`
    /// test every piece's captures, most of the search's time): (key, answer).
    royal: Vec<(u64, bool)>,
    _r: PhantomData<RU>,
}

fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

impl<RU: Rules> Search<RU> {
    pub fn new(p: Pos, tt_mb: usize) -> Self {
        let n = ((tt_mb.max(1) << 20) / std::mem::size_of::<Tte>()).next_power_of_two() / 2;
        Search {
            p,
            tt: vec![Tte::default(); n.max(1024)],
            nodes: 0,
            lim_nodes: 0,
            deadline: None,
            stopped: false,
            raised: false,
            killers: vec![[0; 2]; MAXPLY + 2],
            history: vec![0; 2 * 16 * MAXSQ],
            pv: vec![Vec::new(); MAXPLY + 2],
            understanding: 100,
            travel_red: 0,
            vals: values::<RU>(),
            excluded: Vec::new(),
            royal: if RU::CHECK { vec![(0, false); 1 << 16] } else { Vec::new() },
            _r: PhantomData,
        }
    }

    fn key(&self, mover: usize) -> u64 {
        let mut k = self.p.hash ^ mix(mover as u64 + 11);
        for &(l, v) in &self.p.pending {
            k ^= mix(((l as u64) << 32) ^ v as u64 ^ 0xd1ce);
        }
        if !self.p.sleeping.is_empty() {
            k ^= mix(self.p.sleeping.len() as u64 ^ 0x5eef);
        }
        k
    }

    /// `p.can_submit(s)`, remembered by position.
    fn can_submit(&mut self, s: usize) -> bool {
        let p = &self.p;
        if !RU::CHECK || p.over.is_some() || !p.pending.is_empty() || p.to_move() == s {
            return p.can_submit::<RU>(s);
        }
        let key = self.key(s) ^ 0x5b_d1e9_955a_2b3f;
        let slot = (key as usize) & (self.royal.len() - 1);
        if self.royal[slot].0 == key {
            return self.royal[slot].1;
        }
        let r = self.p.can_submit::<RU>(s);
        self.royal[slot] = (key, r);
        r
    }

    /// `p.in_check_fast(s)`, remembered by position.
    fn in_check(&mut self, s: usize) -> bool {
        if !RU::CHECK || self.p.over.is_some() {
            return false;
        }
        let key = self.key(s) ^ 0x1c4e_c7a3_0f6d_8b21;
        let slot = (key as usize) & (self.royal.len() - 1);
        if self.royal[slot].0 == key {
            return self.royal[slot].1;
        }
        let r = self.p.in_check_fast::<RU>(s);
        self.royal[slot] = (key, r);
        r
    }

    fn eval(&self, mover: usize) -> i32 {
        super::eval::eval_skill::<RU>(&self.p, mover, self.understanding).clamp(-EVAL_MAX, EVAL_MAX)
    }

    fn terminal(&self, mover: usize, ply: usize) -> i32 {
        match self.p.over {
            Some(Some(w)) => {
                if w as usize == mover {
                    MATE - ply as i32
                } else {
                    -(MATE - ply as i32)
                }
            }
            _ => 0,
        }
    }

    /// A turn start without a legal turn: the variant's stalemate (or Hex's mate).
    fn no_turn(&self, mover: usize, ply: usize) -> i32 {
        match RU::STALEMATE {
            Stalemate::Draw => 0,
            Stalemate::Win => MATE - ply as i32,
            Stalemate::Out => -(MATE - ply as i32),
            Stalemate::Exiled => match (self.p.exiled(mover), self.p.exiled(1 - mover)) {
                (true, false) => -(MATE - ply as i32),
                (false, true) => MATE - ply as i32,
                _ => 0,
            },
        }
    }

    #[inline]
    fn check_time(&mut self) {
        if self.nodes & 1023 == 0 {
            if VSTOP.load(std::sync::atomic::Ordering::Relaxed) {
                self.stopped = true;
            }
            if self.lim_nodes > 0 && self.nodes >= self.lim_nodes {
                self.stopped = true;
            }
            if let Some(d) = self.deadline {
                if Instant::now() >= d {
                    self.stopped = true;
                }
            }
        }
    }

    fn move_score(&self, m: &Move, ply: usize, code: u64) -> i32 {
        let b = self.p.board_at(m.fl, m.fv).unwrap();
        let pc = b.sq[m.fs as usize];
        if m.cap != 0 {
            if RU::ATOMIC {
                let g = atomic_gain::<RU>(&self.p, m, &self.vals);
                if g >= 10000 {
                    return 1 << 29;
                }
                return if g >= 0 { (1 << 24) + g } else { (1 << 12) + g };
            }
            if kind(m.cap) == K {
                return 1 << 29;
            }
            return (1 << 24) + 16 * order_value(&self.vals, m.cap) - order_value(&self.vals, pc) / 16;
        }
        if self.killers[ply][0] == code || self.killers[ply][1] == code {
            return 1 << 22;
        }
        let promo = if kind(pc) == P && self.p.geo.promo[seat(pc)][m.ts as usize] { 1 << 23 } else { 0 };
        promo + self.history[(seat(pc) * 16 + kind(pc) as usize) * MAXSQ + m.ts as usize]
    }

    /// The children of a node with their order scores, best first.
    /// `caps`: quiescence out of check, which plays only captures: only they are generated.
    fn children(&mut self, mover: usize, depth: i32, ply: usize, tt_step: u64, qs: bool, caps: bool) -> Vec<(Step, i32)> {
        let mut out: Vec<(Step, i32)> = Vec::new();
        if !self.p.pending.is_empty() {
            let mut opts = Vec::new();
            self.p.place_options(&mut opts);
            let mut sc = Vec::new();
            duck_scores::<RU>(&self.p, mover, &opts, &mut sc);
            for (o, s) in opts.iter().zip(sc.iter()) {
                let st = Step::Place(o.0, o.1, o.2);
                let bonus = if pack(&st) == tt_step { 1 << 28 } else { 0 };
                out.push((st, s + bonus));
            }
            out.sort_by(|a, b| b.1.cmp(&a.1));
            let keep = if qs { 1 } else if depth >= 4 { 8 } else if depth >= 2 { 5 } else { 3 };
            out.truncate(keep);
            return out;
        }
        let mut ms = Vec::new();
        if self.p.to_move() == mover {
            let Some(first) = self.p.first_must(mover) else { return out };
            self.p.candidates_f::<RU>(mover, first, &mut ms, caps);
            if !qs {
                self.p.shifts::<RU>(mover, Some(first), &mut ms);
            }
        } else {
            if self.can_submit(mover) {
                let bonus = if tt_step == 1 || tt_step == 0 { 1 << 30 } else { 1 << 28 };
                out.push((Step::Submit, bonus));
            }
            if qs {
                return out;
            }
            let quiet_ok = depth >= 3 || out.is_empty();
            self.p.seat_moves::<RU>(mover, &mut ms, |_, m| quiet_ok || m.cap != 0);
        }
        for m in ms {
            let st = Step::Move(m);
            let code = pack(&st);
            let s = if code == tt_step { 1 << 30 } else { self.move_score(&m, ply, code) };
            out.push((st, s));
        }
        out.sort_by(|a, b| b.1.cmp(&a.1));
        out
    }

    fn play(&mut self, st: &Step) -> Undo {
        match *st {
            Step::Move(m) => self.p.apply::<RU>(&m),
            Step::Place(l, v, i) => self.p.place(l, v, i),
            Step::Submit => self.p.start_turn(),
        }
    }

    fn mover_after(&self, st: &Step, mover: usize) -> usize {
        match st {
            Step::Submit => {
                if self.p.over.is_some() {
                    1 - mover
                } else {
                    self.p.to_move()
                }
            }
            _ => mover,
        }
    }

    fn negamax(&mut self, depth: i32, mut alpha: i32, beta: i32, mover: usize, ply: usize, turn_start: bool) -> i32 {
        self.nodes += 1;
        self.check_time();
        if self.stopped {
            return 0;
        }
        self.pv[ply].clear();
        if self.p.over.is_some() {
            return self.terminal(mover, ply);
        }
        if ply >= MAXPLY {
            return self.eval(mover);
        }
        let mut depth = depth;
        let in_check = RU::CHECK && turn_start && self.in_check(mover);
        if in_check {
            depth += 1;
        }
        if depth <= 0 {
            return self.qsearch(alpha, beta, mover, ply, 0, turn_start);
        }
        let key = self.key(mover);
        let slot = (key as usize) & (self.tt.len() - 1);
        let e = self.tt[slot];
        let mut tt_step = 0;
        if e.key == key {
            tt_step = e.step;
            if ply > 0 && e.depth as i32 >= depth {
                let s = e.score;
                if e.bound == EXACT || (e.bound == LOWER && s >= beta) || (e.bound == UPPER && s <= alpha) {
                    return s;
                }
            }
        }
        // Reverse futility: at a turn start far enough above beta that a few steps won't bring
        // it back, the static value stands. Not in Duck chess (no check: a static value says
        // little about the open lines a duck can't cover).
        if !RU::DUCK && ply > 0 && turn_start && !in_check && beta - alpha == 1 && depth <= 4 && beta.abs() < MATE_BOUND {
            let e = self.eval(mover);
            if e - RFP_MARGIN * depth >= beta {
                return e;
            }
        }
        let mut kids = self.children(mover, depth, ply, tt_step, false, false);
        if ply == 0 && !self.excluded.is_empty() {
            let ex = &self.excluded;
            kids.retain(|(st, _)| !ex.contains(&pack(st)));
            if kids.is_empty() {
                return NONE;
            }
        }
        if kids.is_empty() {
            return if turn_start { self.no_turn(mover, ply) } else { NONE };
        }
        let alpha0 = alpha;
        let pv_node = beta > alpha + 1;
        let mut best = NONE;
        let mut best_code = 0;
        for (i, (st, _)) in kids.iter().enumerate() {
            let quiet = match st {
                Step::Move(m) => m.cap == 0,
                _ => false,
            };
            let cost = match st {
                // Weaker levels reason less far through a move to another board.
                Step::Move(m) => 1 + if m.same_board() { 0 } else { self.travel_red },
                _ => 0,
            };
            let u = self.play(st);
            let next = self.mover_after(st, mover);
            // Principal variation search: the first step with the full window, the rest with a
            // null window first, searched again in full only when one beats alpha.
            let v = if let Step::Submit = st {
                if i == 0 || !pv_node {
                    -self.negamax(depth, -beta, -alpha, next, ply + 1, true)
                } else {
                    let mut v = -self.negamax(depth, -alpha - 1, -alpha, next, ply + 1, true);
                    if v > alpha && v < beta && !self.stopped {
                        v = -self.negamax(depth, -beta, -alpha, next, ply + 1, true);
                    }
                    v
                }
            } else if i == 0 {
                self.negamax(depth - cost, alpha, beta, next, ply + 1, false)
            } else {
                // Late quiet moves first at a reduced depth.
                let mut r = 0;
                if quiet && depth >= 3 && i >= 3 && !in_check {
                    r = if i >= 8 { 2 } else { 1 };
                }
                let mut v = self.negamax(depth - cost - r, alpha, alpha + 1, next, ply + 1, false);
                if r > 0 && v > alpha && v != NONE && !self.stopped {
                    v = self.negamax(depth - cost, alpha, alpha + 1, next, ply + 1, false);
                }
                if pv_node && v > alpha && v < beta && v != NONE && !self.stopped {
                    v = self.negamax(depth - cost, alpha, beta, next, ply + 1, false);
                }
                v
            };
            self.p.undo(u);
            if self.stopped {
                return 0;
            }
            if v == NONE {
                continue;
            }
            if v > best {
                best = v;
                best_code = pack(st);
                let tail = std::mem::take(&mut self.pv[ply + 1]);
                let mut line = Vec::with_capacity(tail.len() + 1);
                line.push(*st);
                line.extend_from_slice(&tail);
                self.pv[ply] = line;
                self.pv[ply + 1] = tail;
                if v > alpha {
                    alpha = v;
                    self.raised |= ply == 0;
                    if alpha >= beta {
                        if let Step::Move(m) = st {
                            if m.cap == 0 {
                                let k = &mut self.killers[ply];
                                if k[0] != best_code {
                                    k[1] = k[0];
                                    k[0] = best_code;
                                }
                                let pc = self.p.board_at(m.fl, m.fv).map(|b| b.sq[m.fs as usize]).unwrap_or(0);
                                let h = &mut self.history[(seat(pc) * 16 + kind(pc) as usize) * MAXSQ + m.ts as usize];
                                *h = (*h + depth * depth).min(1 << 20);
                            }
                        }
                        break;
                    }
                }
            }
        }
        if best == NONE {
            return if turn_start { self.no_turn(mover, ply) } else { NONE };
        }
        let bound = if best >= beta { LOWER } else if best > alpha0 { EXACT } else { UPPER };
        self.tt[slot] = Tte { key, step: best_code, score: best, depth: depth as i16, bound };
        best
    }

    /// Captures until quiet. Mid-turn, the static value stands for the quiet rest of the turn;
    /// once the turn may be submitted, the submit's value (the other seat's quiescence) stands.
    fn qsearch(&mut self, alpha: i32, beta: i32, mover: usize, ply: usize, qd: u32, turn_start: bool) -> i32 {
        self.qsearch_caps(alpha, beta, mover, ply, qd, turn_start, 0)
    }

    /// `caps`: captures the mover made this turn in quiescence (two at most, or captures on
    /// several timelines' boards would multiply).
    #[allow(clippy::too_many_arguments)]
    fn qsearch_caps(&mut self, mut alpha: i32, beta: i32, mover: usize, ply: usize, qd: u32, turn_start: bool, caps: u32) -> i32 {
        self.nodes += 1;
        self.check_time();
        if self.stopped {
            return 0;
        }
        self.pv[ply].clear();
        if self.p.over.is_some() {
            return self.terminal(mover, ply);
        }
        if ply >= MAXPLY || qd > 16 {
            return self.eval(mover);
        }
        if !self.p.pending.is_empty() {
            let kids = self.children(mover, 0, ply, 0, true, false);
            let Some((st, _)) = kids.first().copied() else { return NONE };
            let u = self.play(&st);
            let v = self.qsearch_caps(alpha, beta, mover, ply + 1, qd, false, caps);
            self.p.undo(u);
            return v;
        }
        if self.p.to_move() != mover {
            if RU::CHECK && !self.can_submit(mover) {
                // The royal is left to be taken.
                return -(MATE - ply as i32 - 1);
            }
            let u = self.p.start_turn();
            let next = if self.p.over.is_some() { 1 - mover } else { self.p.to_move() };
            let v = -self.qsearch(-beta, -alpha, next, ply + 1, qd + 1, true);
            self.p.undo(u);
            return v;
        }
        let in_check = RU::CHECK && turn_start && self.in_check(mover);
        let mut best = NONE;
        if !in_check {
            best = self.eval(mover);
            if best >= beta {
                return best;
            }
            if best > alpha {
                alpha = best;
            }
        }
        if caps >= 2 && !in_check {
            return best;
        }
        let kids = self.children(mover, 0, ply, 0, true, !in_check);
        for (st, sc) in kids {
            let Step::Move(m) = st else { continue };
            if !in_check && (m.cap == 0 || sc < (1 << 20)) {
                continue; // quiet, or a losing capture
            }
            let u = self.play(&st);
            let v = self.qsearch_caps(alpha, beta, mover, ply + 1, qd + 1, false, caps + 1);
            self.p.undo(u);
            if self.stopped {
                return 0;
            }
            if v == NONE {
                continue;
            }
            if v > best {
                best = v;
                if v > alpha {
                    alpha = v;
                    if alpha >= beta {
                        break;
                    }
                }
            }
        }
        if best == NONE && !in_check {
            return self.eval(mover);
        }
        if best == NONE {
            // In check with no evasion found here: a mate unless the full search finds one.
            return -(MATE - ply as i32 - 2);
        }
        best
    }

    /// A legal way to finish the current turn of `mover` (findLegalTurn's search), or None.
    /// Forward checking as the core's: with check, a move that does not branch and leaves a
    /// royal the next player can take is cut at once (boards never change, so it stays), unless
    /// the turn may take a royal itself.
    fn legal_path(&mut self, mover: usize, out: &mut Vec<Step>, nodes: &mut usize, cut_ok: bool) -> bool {
        *nodes += 1;
        if *nodes > 400_000 {
            return false;
        }
        if self.p.over.is_some() {
            return self.p.alive[mover];
        }
        if !self.p.pending.is_empty() {
            let kids = self.children(mover, 2, 0, 0, false, false);
            for (st, _) in kids {
                let u = self.play(&st);
                out.push(st);
                if self.legal_path(mover, out, nodes, cut_ok) {
                    self.p.undo(u);
                    return true;
                }
                out.pop();
                self.p.undo(u);
            }
            return false;
        }
        if self.p.to_move() != mover && self.can_submit(mover) {
            return true;
        }
        let mut ms = Vec::new();
        if self.p.to_move() == mover {
            let Some(mut first) = self.p.first_must(mover) else { return false };
            if RU::CHECK && cut_ok {
                // Forward checking (the core's cut path): every timeline that must move, by its
                // moves that leave no royal to take; the one with the fewest goes first, and one
                // with none fails at once.
                let mut best: Option<(i32, Vec<Move>)> = None;
                for l in self.p.must(mover) {
                    let mut c = Vec::new();
                    self.p.candidates::<RU>(mover, l, &mut c);
                    let lines = self.p.line_ids().count();
                    c.retain(|m| {
                        let u = self.p.apply::<RU>(m);
                        let bad = self.p.line_ids().count() == lines && self.p.over.is_none() && self.p.pending.is_empty() && self.p.royal_capture::<RU>(1 - mover, mover).is_some();
                        self.p.undo(u);
                        !bad
                    });
                    *nodes += 1;
                    if c.is_empty() {
                        best = None;
                        first = i32::MIN;
                        break;
                    }
                    if best.as_ref().is_none_or(|b| c.len() < b.1.len()) {
                        best = Some((l, c));
                    }
                }
                if let Some((l, c)) = best {
                    first = l;
                    ms = c;
                }
                if first == i32::MIN {
                    // A timeline with no safe move: only a branch that moves the present helps
                    // (from any board, the first's included: the core's `shifts(s, null)`).
                    self.p.shifts::<RU>(mover, None, &mut ms);
                } else {
                    self.p.shifts::<RU>(mover, Some(first), &mut ms);
                }
            } else {
                self.p.candidates::<RU>(mover, first, &mut ms);
                self.p.shifts::<RU>(mover, Some(first), &mut ms);
            }
        } else {
            // The turn can't be submitted (a royal left to take): as the core, only a royal
            // capture of the turn's own can still save it (it may end the game).
            self.p.seat_moves::<RU>(mover, &mut ms, |p, m| m.cap != 0 && kind(m.cap) == K && p.alive[seat(m.cap)]);
        }
        // Good moves first (the search's order), so the turn found is a sensible one.
        let mut scored: Vec<(Move, i32)> = ms.into_iter().map(|m| { let c = pack(&Step::Move(m)); (m, self.move_score(&m, 0, c)) }).collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1));
        let lines = self.p.line_ids().count();
        for (m, _) in scored {
            let st = Step::Move(m);
            let u = self.play(&st);
            let branched = self.p.line_ids().count() != lines;
            if RU::CHECK && cut_ok && !branched && self.p.over.is_none() && self.p.pending.is_empty() && self.p.royal_capture::<RU>(1 - mover, mover).is_some() {
                self.p.undo(u);
                continue;
            }
            out.push(st);
            if self.legal_path(mover, out, nodes, cut_ok && !branched) {
                self.p.undo(u);
                return true;
            }
            out.pop();
            self.p.undo(u);
        }
        false
    }

    /// Debugging: whether `legal_path` finds a turn from here (and how many steps).
    pub fn debug_legal(&mut self, cut_ok: bool) -> (bool, usize, usize) {
        let mover = self.p.to_move();
        let mut path = Vec::new();
        let mut n = 0;
        let ok = self.legal_path(mover, &mut path, &mut n, cut_ok);
        (ok, path.len(), n)
    }

    /// Whether the turn played so far may be submitted now.
    fn turn_done(&self, mover: usize) -> bool {
        self.p.over.is_some() || (self.p.pending.is_empty() && self.p.to_move() != mover && self.p.can_submit::<RU>(mover))
    }

    /// The best turn of the seat to move.
    pub fn think(&mut self, lim: &Limits, info: &mut dyn FnMut(&Iter)) -> Thought {
        let t0 = Instant::now();
        let mover = self.p.to_move();
        let level = lim.level.clamp(1, 8);
        // Levels 1 to 7 (super::skill, as standard 5D's): limited depth and nodes, part of the
        // multiverse understood, and a few candidate turns to sample a plausible one from.
        let skill = (level < 8).then(|| super::skill::config(level));
        self.understanding = skill.map_or(100, |c| c.understanding);
        self.travel_red = skill.map_or(0, |c| c.travel_reduction);
        let max_depth = skill.map_or(lim.depth, |c| lim.depth.min(c.depth)).max(1);
        let lim_nodes = match skill {
            Some(c) if lim.nodes == 0 || lim.nodes > c.nodes => c.nodes,
            _ => lim.nodes,
        };
        let multipv = skill.map_or(lim.multipv, |c| lim.multipv.max(c.candidates));
        self.deadline = lim.movetime.map(|d| t0 + d);
        self.stopped = false;
        self.nodes = 0;
        let mut best = Thought::default();
        let mut have = false;
        for d in 1..=max_depth {
            // Depth 1 always finishes (only the clock stops it): its line is the turn's base.
            self.lim_nodes = if have { lim_nodes } else { 0 };
            self.excluded.clear();
            // Aspiration: a window around the last depth's score, widened on a fail.
            let mut v;
            self.raised = false;
            if have && d >= 4 && best.score.abs() < MATE_BOUND {
                let mut w = ASP_WINDOW;
                let (mut lo, mut hi) = (best.score - w, best.score + w);
                loop {
                    v = self.negamax(d, lo, hi, mover, 0, true);
                    if self.stopped {
                        break;
                    }
                    w *= 2;
                    self.raised = false;
                    if v <= lo && lo > -INF {
                        lo = (v - w).max(-INF);
                    } else if v >= hi && hi < INF {
                        hi = (v + w).min(INF);
                    } else {
                        break;
                    }
                    if w > 1000 {
                        lo = -INF;
                        hi = INF;
                    }
                }
            } else {
                v = self.negamax(d, -INF, INF, mover, 0, true);
            }
            if self.stopped && have {
                // The clock ran out inside this depth: the best turn it had found so far.
                if skill.is_none() && self.raised && !self.pv[0].is_empty() {
                    best.pv = self.pv[0].clone();
                }
                break;
            }
            if self.pv[0].is_empty() && have {
                break;
            }
            best.pv = self.pv[0].clone();
            best.score = v;
            best.depth = d;
            have = true;
            let mut lines = vec![(v, best.pv.clone())];
            // MultiPV: the next best turns, each without the first steps found before it.
            while lines.len() < multipv.max(1) && !self.stopped {
                let Some(first) = lines.last().and_then(|l| l.1.first()).copied() else { break };
                self.excluded.push(pack(&first));
                let v2 = self.negamax(d, -INF, INF, mover, 0, true);
                if self.stopped || v2 == NONE || self.pv[0].is_empty() {
                    break;
                }
                lines.push((v2, self.pv[0].clone()));
            }
            self.excluded.clear();
            best.lines = lines;
            let ms = t0.elapsed().as_millis() as u64;
            info(&Iter { depth: d, nodes: self.nodes, millis: ms, lines: &best.lines });
            if self.stopped {
                break;
            }
            if v.abs() >= MATE_BOUND && d as i32 >= (MATE - v.abs()) + 1 {
                break;
            }
        }
        // Levels 1 to 7: a plausible turn among the candidates, not always the best.
        if skill.is_some() && best.lines.len() > 1 {
            let mut risks = Vec::with_capacity(best.lines.len());
            let vals = self.vals;
            for (_, pv) in &best.lines {
                let before = super::skill::material(&self.p, &vals, 2);
                let mut undos = Vec::new();
                for st in pv {
                    match st {
                        Step::Submit => break,
                        st => undos.push(self.play(st)),
                    }
                    if self.p.over.is_some() {
                        break;
                    }
                }
                let after = super::skill::material(&self.p, &vals, 2);
                let won = (before[1 - mover] - after[1 - mover]) - (before[mover] - after[mover]);
                let risk = if self.p.over.is_some() { 0 } else { super::skill::material_risk::<RU>(&mut self.p, mover) };
                while let Some(u) = undos.pop() {
                    self.p.undo(u);
                }
                risks.push((risk - won).max(0));
            }
            let scores: Vec<i32> = best.lines.iter().map(|l| l.0).collect();
            if let Some(k) = super::skill::pick(&scores, &risks, level, MATE_BOUND, super::skill::seed(self.p.hash)) {
                best.pv = best.lines[k].1.clone();
                best.score = best.lines[k].0;
            }
        }
        let lines0 = self.p.line_ids().count();
        // The turn: the line's steps up to its submit, finished if the line stops short.
        let mut turn = Vec::new();
        let mut undos = Vec::new();
        for st in best.pv.iter() {
            if let Step::Submit = st {
                break;
            }
            turn.push(*st);
            undos.push(self.play(st));
        }
        let saved_deadline = self.deadline;
        let mut guard = 0;
        while !self.turn_done(mover) && guard < 64 {
            guard += 1;
            // A short search of the rest of the turn.
            self.stopped = false;
            self.deadline = Some(Instant::now() + Duration::from_millis(200));
            self.lim_nodes = 0;
            let v = self.negamax(2, -INF, INF, mover, 0, false);
            let next = self.pv[0].first().copied();
            match next {
                Some(st) if v != NONE && !matches!(st, Step::Submit) => {
                    turn.push(st);
                    undos.push(self.play(&st));
                }
                _ => {
                    let mut path = Vec::new();
                    let mut n = 0;
                    let mut kills = Vec::new();
                    self.p.seat_moves::<RU>(mover, &mut kills, |_, m| m.cap != 0 && kind(m.cap) == K);
                    let cut_ok = kills.is_empty() && self.p.line_ids().count() == lines0 && self.p.alive.iter().all(|&a| a);
                    if self.legal_path(mover, &mut path, &mut n, cut_ok) {
                        for st in path {
                            turn.push(st);
                            undos.push(self.play(&st));
                        }
                    }
                    break;
                }
            }
        }
        let mut done = self.turn_done(mover);
        while let Some(u) = undos.pop() {
            self.p.undo(u);
        }
        if !done {
            // The line led where the turn can't be finished: a legal turn from its start.
            let mut path = Vec::new();
            let mut n = 0;
            let mut kills = Vec::new();
            self.p.seat_moves::<RU>(mover, &mut kills, |_, m| m.cap != 0 && kind(m.cap) == K);
            let cut_ok = kills.is_empty() && self.p.alive.iter().all(|&a| a);
            done = self.legal_path(mover, &mut path, &mut n, cut_ok);
            turn = path;
        }
        self.deadline = saved_deadline;
        if !done {
            turn.clear();
        }
        best.turn = turn;
        best.nodes = self.nodes;
        best.millis = t0.elapsed().as_millis() as u64;
        best
    }
}

/// The `vsearch` command: `{variant, state, movetime?, nodes?, depth?, skillLevel?, hashMb?}`
/// → `{turn: [step records], score, mate?, depth, nodes, time, pv: [[turn]...]}`; the score is
/// for the seat to move, in centipawns.
/// A line (steps with submits) as records, turn by turn, played on a copy of `base`.
fn line_json<RU: Rules>(base: &Pos, pv: &[Step]) -> Json {
    let mut q = base.clone();
    let mut turns: Vec<Json> = Vec::new();
    let mut cur: Vec<Json> = Vec::new();
    for st in pv.iter() {
        if let Step::Submit = st {
            turns.push(Json::Arr(std::mem::take(&mut cur)));
            std::mem::forget(q.start_turn());
            if q.over.is_some() {
                break;
            }
            continue;
        }
        cur.push(step_json(&q, st));
        let u = match *st {
            Step::Move(m) => q.apply::<RU>(&m),
            Step::Place(l, v, i) => q.place(l, v, i),
            Step::Submit => unreachable!(),
        };
        std::mem::forget(u);
        if q.over.is_some() {
            break;
        }
    }
    if !cur.is_empty() {
        turns.push(Json::Arr(cur));
    }
    Json::Arr(turns)
}

/// A score for the mover: centipawns, and turns to mate (the mover's, signed) on a mate.
fn mate_json(score: i32, pv: &[Step]) -> Json {
    if score.abs() < MATE_BOUND {
        return Json::Null;
    }
    let plies = MATE - score.abs();
    let turns_to = pv.iter().take(plies.max(0) as usize).filter(|s| matches!(s, Step::Submit)).count() as i32 / 2 + 1;
    Json::from(if score > 0 { turns_to } else { -turns_to })
}

fn lines_json<RU: Rules>(base: &Pos, lines: &[(i32, Vec<Step>)]) -> Json {
    Json::Arr(lines.iter().map(|(v, pv)| obj![("score", (*v).clamp(-MATE, MATE)), ("mate", mate_json(*v, pv)), ("pv", line_json::<RU>(base, pv))]).collect())
}

/// The `vsearch` command: `{variant, state, movetime?, nodes?, depth?, skillLevel?, multiPV?,
/// hashMb?}` → `{turn: [step records], score, mate?, depth, nodes, time, seat, pv: [[turn]...],
/// lines: [{score, mate, pv}]}`; scores are for the seat to move (`seat`), in centipawns. Each
/// finished depth is reported as an info line `vinfo {depth, nodes, time, seat, lines}`.
pub fn search_json<RU: Rules>(p: &mut Pos, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
    if p.over.is_some() {
        return Err("the game is over".into());
    }
    let lim = Limits {
        depth: j.get("depth").int().map(|d| d as i32).unwrap_or(64).clamp(1, 64),
        nodes: j.get("nodes").int().map(|n| n as u64).unwrap_or(0),
        movetime: Some(Duration::from_millis(j.get("movetime").int().unwrap_or(1000).clamp(1, 86_400_000) as u64)),
        level: j.get("skillLevel").int().unwrap_or(8).clamp(1, 8) as u8,
        multipv: j.get("multiPV").int().unwrap_or(1).clamp(1, 8) as usize,
    };
    let mb = j.get("hashMb").int().unwrap_or(16).clamp(1, 1024) as usize;
    let mover = p.to_move();
    let mut s = Search::<RU>::new(p.clone(), mb);
    let base = p.clone();
    let t = s.think(&lim, &mut |it: &Iter| {
        let nps = if it.millis > 0 { it.nodes * 1000 / it.millis } else { 0 };
        let o = obj![("depth", it.depth), ("nodes", it.nodes as f64), ("nps", nps as f64), ("time", it.millis as f64), ("seat", mover as i32), ("lines", lines_json::<RU>(&base, it.lines))];
        info(&format!("vinfo {}", o));
    });
    let turn: Vec<Json> = t.turn.iter().map(|st| step_json(&base, st)).collect();
    Ok(obj![
        ("turn", Json::Arr(turn)),
        ("score", t.score.clamp(-MATE, MATE)),
        ("mate", mate_json(t.score, &t.pv)),
        ("depth", t.depth),
        ("nodes", t.nodes as f64),
        ("time", t.millis as f64),
        ("seat", mover as i32),
        ("pv", line_json::<RU>(&base, &t.pv)),
        ("lines", lines_json::<RU>(&base, &t.lines)),
    ])
}
