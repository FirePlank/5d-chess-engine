//! Kairos's search for 4-player 5D chess.
//!
//! Teams: two sides that alternate every turn (Red, Blue, Yellow, Green), so plain negamax over
//! turn steps, as the 2-player variants' search (src/variant/search.rs).
//!
//! Free-for-all: Best-Reply Search+ (Schadd & Winands' BRS, improved by Esser, Gras, Winands
//! et al.; it beat paranoid and max^n search in their multi-player games): the root seat
//! against the others as one minimizing side, but between two of the root's turns only one
//! opponent searches its turn; the others play a cheap turn (the first legal one in move-order:
//! captures of the root's pieces first), which costs no depth. The opponent to search is chosen
//! by the tree itself: each opponent turn may search, or play cheap and leave the reply to a
//! later opponent; the last opponent before the root searches if none has. `paranoid: true`
//! searches every opponent's turn instead.
//!
//! The evaluation (for the root's side): material on every timeline's latest board (inactive
//! ones half), king cover and enemy pieces near the king, and in free-for-all each seat's
//! standing (points + material) against the opponents', the leader weighted most.

use super::four::*;
use crate::obj;
use crate::web::json::Json;
use std::time::{Duration, Instant};

pub const MATE: i32 = 30000;
pub const INF: i32 = 31000;
const MATE_BOUND: i32 = MATE - 1000;
/// A partial turn that cannot be completed.
const NONE: i32 = -32000;
const MAXPLY: usize = 160;
/// Centipawns per piece kind (the king's material is not counted).
const VAL: [i32; 7] = [0, 100, 300, 330, 500, 950, 0];
/// FFA: centipawns per point.
const POINT_CP: i32 = 60;
const RFP_MARGIN: i32 = 150;
/// The parameters Kairos plays with (Params::parse).
/// Measured with `ktools v4match` (50 ms a turn) against the first version ("old"): Teams
/// 0.89 of the points (tl=400,avg,tlast,tred=2), free-for-all 0.71 of the placement points with
/// hang=50 (+159 +- 22 Elo over 60 games).
pub const DEFAULT_PARAMS: &str = "tl=400,avg=1,tlast=1,tred=2,hang=50";
/// The legal-turn finder's time to finish the search's line, and to find a turn from the start
/// when the line ends nowhere legal (it answers far sooner but in rare positions).
const FINISH_TIME: Duration = Duration::from_millis(100);
const FALLBACK_TIME: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Default)]
struct Tte {
    key: u64,
    step: u64,
    score: i32,
    depth: i16,
    bound: u8,
}
const EXACT: u8 = 0;
const LOWER: u8 = 1;
const UPPER: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Move(Move),
    Submit,
    /// FFA: the opponent to move plays its cheap turn (BRS+).
    Cheap,
}

fn pack(st: &Step) -> u64 {
    match st {
        Step::Submit => 1,
        Step::Cheap => 2,
        Step::Move(m) => {
            (((m.fl + 512) as u64) << 52) ^ (((m.fv + 4096) as u64) << 36) ^ ((m.fs as u64) << 28) ^ (((m.tl + 512) as u64) << 18) ^ (((m.tv + 4096) as u64 & 0x3fff) << 8) ^ m.ts as u64 ^ 0x10_0000_0000_0000
        }
    }
}

fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// The search's switches and weights (`ktools v4match` plays two sets against each other).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Centipawns a seat pays for each active timeline it created (more boards to move and guard).
    pub tl_cost: i32,
    /// Material as the mean over timelines (else the sum: a new timeline counts a whole army).
    pub avg: bool,
    /// Moves to other boards that capture nothing go after the quiet moves on the board.
    pub travel_last: bool,
    /// Extra plies of reduction for those moves.
    pub travel_red: i32,
    /// Percent of a piece's value lost when an opponent attacks it on its board and nothing of
    /// its side guards it (three opponents move before its owner again).
    pub hang: i32,
    /// `ktools v4match` only: the level the side plays at ("lv=3"; the site sends skillLevel).
    pub level: u8,
}

impl Default for Params {
    fn default() -> Params {
        Params { tl_cost: 0, avg: false, travel_last: false, travel_red: 0, hang: 0, level: 8 }
    }
}

impl Params {
    /// "old", or comma-separated `tl=150,avg=1,tlast=1,tred=1` over the defaults.
    pub fn parse(spec: &str) -> Params {
        let mut p = Params::default();
        if spec == "old" || spec.is_empty() {
            return p;
        }
        for kv in spec.split(',') {
            let (k, v) = kv.split_once('=').unwrap_or((kv, "1"));
            let n: i32 = v.parse().unwrap_or(0);
            match k {
                "tl" => p.tl_cost = n,
                "avg" => p.avg = n != 0,
                "tlast" => p.travel_last = n != 0,
                "tred" => p.travel_red = n,
                "hang" => p.hang = n,
                "lv" => p.level = n.clamp(1, 8) as u8,
                _ => eprintln!("unknown parameter {k}"),
            }
        }
        p
    }
}

pub struct Limits {
    pub params: Params,
    pub depth: i32,
    pub nodes: u64,
    pub movetime: Option<Duration>,
    pub level: u8,
    pub paranoid: bool,
    /// Lines to report (analysis, level 8): the best turn and the next best, each with another first step.
    pub multipv: usize,
}

#[derive(Default, Clone)]
pub struct Thought {
    pub turn: Vec<Move>,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
    pub millis: u64,
    pub pv: Vec<String>,
}

pub struct Search {
    pub p: Pos,
    root: usize,
    paranoid: bool,
    pp: Params,
    tt: Vec<Tte>,
    pub nodes: u64,
    lim_nodes: u64,
    deadline: Option<Instant>,
    stopped: bool,
    killers: Vec<[u64; 2]>,
    history: Vec<i32>,
    pv: Vec<Vec<Step>>,
    /// Kairos's levels (super::skill): percent of the timeline terms understood, extra plies a
    /// move to another board costs, and root moves skipped (the candidates found already).
    understanding: i32,
    skill_tred: i32,
    excluded: Vec<Move>,
}

impl Search {
    pub fn new(p: Pos, tt_mb: usize) -> Search {
        let n = ((tt_mb.max(1) << 20) / std::mem::size_of::<Tte>()).next_power_of_two() / 2;
        let root = p.to_move();
        Search {
            p,
            root,
            paranoid: false,
            pp: Params::default(),
            tt: vec![Tte::default(); n.max(1024)],
            nodes: 0,
            lim_nodes: 0,
            deadline: None,
            stopped: false,
            killers: vec![[0; 2]; MAXPLY + 2],
            history: vec![0; 4 * 8 * N],
            pv: vec![Vec::new(); MAXPLY + 2],
            understanding: 100,
            skill_tred: 0,
            excluded: Vec::new(),
        }
    }

    /// The side a seat plays for: Teams its team; FFA the root (0) or the others (1).
    #[inline]
    fn side(&self, s: usize) -> usize {
        if self.p.teams { TEAM[s] } else if s == self.root { 0 } else { 1 }
    }

    fn check_time(&mut self) {
        if self.nodes & 511 == 0 {
            if super::search::VSTOP.load(std::sync::atomic::Ordering::Relaxed) {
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

    // ------------------------------------------------------------------ evaluation

    /// Material and king safety of each seat (centipawns), from its living pieces.
    fn seat_terms(&self) -> [i32; 4] {
        let p = &self.p;
        let mut sc = [0i32; 4];
        let mut wsum = 0;
        let mut own = [0i32; 4];
        for l in p.lmin..=p.lmax {
            let Some(line) = p.line(l) else { continue };
            let active = p.is_active(l);
            let wt = if active { 2 } else { 1 };
            wsum += wt;
            if active && line.creator >= 0 {
                own[line.creator as usize] += 1;
            }
            let b = line.last();
            let mut side = [0i32; 4];
            for i in 0..N {
                let c = b.sq[i];
                if c == 0 {
                    continue;
                }
                let s = seat(c);
                let k = kind(c);
                let mut v = VAL[k as usize];
                if k == P {
                    // Progress towards the promotion rank (the board's middle in FFA).
                    let (x, y) = xy(i);
                    let adv = match s {
                        0 => y,
                        1 => x,
                        2 => 13 - y,
                        _ => 13 - x,
                    } - 1;
                    v += adv.max(0) * 6;
                } else if k == NK || k == B {
                    // Out of the corner arms: towards the centre.
                    let (x, y) = xy(i);
                    v += 12 - ((2 * x - 13).abs() + (2 * y - 13).abs()) / 2;
                }
                side[s] += v;
            }
            for s in 0..4 {
                let ks = b.kings[s];
                if ks >= MANY_KINGS {
                    continue;
                }
                let (kx, ky) = xy(ks as usize);
                let mut cover = 0;
                let mut enemies = 0;
                let mut colors = 0u8;
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        if (dx == 0 && dy == 0) || !on_xy(kx + dx, ky + dy) {
                            continue;
                        }
                        let q = b.sq[idx(kx + dx, ky + dy)];
                        if q == 0 {
                            continue;
                        }
                        let t = seat(q);
                        if t == s || p.partners(s, t) {
                            if dx.abs() <= 1 && dy.abs() <= 1 {
                                cover += 1;
                            }
                        } else if p.alive[t] {
                            enemies += if kind(q) == P { 1 } else { 2 };
                            colors |= 1 << t;
                        }
                    }
                }
                // Several colours near one king is the 4-player danger.
                let nc = colors.count_ones() as i32;
                side[s] += cover.min(4) * 10 - enemies * 12 - nc * nc * 15;
            }
            // (Free-for-all only: in Teams it lost, -241 Elo, where depth matters more.)
            if self.pp.hang > 0 && active && !p.teams {
                let att = attack_maps(b);
                for i in 0..N {
                    let c = b.sq[i];
                    if c == 0 || kind(c) == K {
                        continue;
                    }
                    let s = seat(c);
                    let (w, bt) = (i >> 6, 1u64 << (i & 63));
                    let mut hit = false;
                    let mut guard = att[s][w] & bt != 0;
                    for t in 0..4 {
                        if t == s || !p.alive[t] {
                            continue;
                        }
                        if p.partners(s, t) {
                            guard |= att[t][w] & bt != 0;
                        } else if att[t][w] & bt != 0 {
                            hit = true;
                        }
                    }
                    if hit && !guard {
                        side[s] -= VAL[kind(c) as usize] * self.pp.hang / 100;
                    }
                }
            }
            for s in 0..4 {
                sc[s] += side[s] * wt;
            }
        }
        let div = if self.pp.avg { wsum.max(1) } else { 2 };
        for (s, v) in sc.iter_mut().enumerate() {
            *v = *v / div - self.pp.tl_cost * own[s] * self.understanding / 100;
        }
        sc
    }

    /// The value for side `sd` (centipawns).
    fn eval(&self, sd: usize) -> i32 {
        let p = &self.p;
        let t = self.seat_terms();
        let v = if p.teams {
            let a = t[0] + t[2];
            let b = t[1] + t[3];
            if sd == 0 { a - b } else { b - a }
        } else {
            // Each seat's standing: points + material (only points once out); the root's against
            // the opponents', their mean and their best.
            let stand = |s: usize| p.points[s] * POINT_CP + if p.alive[s] { t[s] } else { 0 };
            let r = self.root;
            let mut sum = 0;
            let mut best = i32::MIN;
            for s in 0..4 {
                if s != r {
                    let x = stand(s);
                    sum += x;
                    best = best.max(x);
                }
            }
            let mut e = stand(r) - (sum / 3 + best) / 2;
            if !p.alive[r] {
                e -= 20000;
            }
            if sd == 0 { e } else { -e }
        };
        v.clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }

    /// A finished game's value for side `sd`.
    fn terminal(&self, sd: usize, ply: usize) -> i32 {
        let o = self.p.over.unwrap();
        if o.draw {
            return 0;
        }
        let win = if self.p.teams { (0..4).any(|s| o.winners >> s & 1 != 0 && TEAM[s] == sd) } else { (o.winners >> self.root & 1 != 0) == (sd == 0) };
        if win { MATE - ply as i32 } else { -(MATE - ply as i32) }
    }

    // ------------------------------------------------------------------ the tree

    fn key(&self, mover: usize, brs: u8) -> u64 {
        let mut k = self.p.hash ^ mix(mover as u64 + 11) ^ mix(0xb7 + brs as u64);
        if !self.p.teams {
            for s in 0..4 {
                k ^= mix(((s as u64) << 32) ^ (self.p.points[s] as u64) ^ 0x9071);
            }
        }
        k
    }

    fn move_score(&self, m: &Move, ply: usize, code: u64) -> i32 {
        if m.cap != 0 {
            let bonus = if !self.p.teams && seat(m.cap) == self.root { 200 } else { 0 };
            let v = if kind(m.cap) == K { 20000 } else { VAL[kind(m.cap) as usize] };
            return (1 << 20) + v * 8 + bonus;
        }
        if self.killers[ply][0] == code || self.killers[ply][1] == code {
            return 1 << 19;
        }
        let pc = self.p.board_at(m.fl, m.fv).map(|b| b.sq[m.fs as usize]).unwrap_or(0);
        let h = self.history[(seat(pc) * 8 + kind(pc) as usize) * N + m.ts as usize];
        if self.pp.travel_last && !m.same_board() { h - (1 << 18) } else { h }
    }

    /// The steps of the node, best first.
    fn children(&mut self, mover: usize, depth: i32, ply: usize, tt_step: u64, caps: bool) -> Vec<(Step, i32)> {
        let mut out = Vec::new();
        let mut ms = Vec::new();
        if self.p.to_move() == mover {
            let Some(first) = self.p.first_must(mover) else { return out };
            self.p.candidates(mover, first, &mut ms, caps);
            if !caps {
                self.p.shifts(mover, Some(first), &mut ms);
            }
        } else {
            if self.p.can_submit(mover) {
                out.push((Step::Submit, if tt_step == 1 || tt_step == 0 { 1 << 30 } else { 1 << 28 }));
            }
            if caps {
                return out;
            }
            let quiet_ok = depth >= 3 || out.is_empty();
            self.p.seat_moves(mover, &mut ms, |_, m| quiet_ok || m.cap != 0);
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

    /// FFA: plays `mover`'s cheap turn (BRS+): the first legal turn in move order (captures of
    /// the root's pieces first). The undos, or None if it has no legal turn.
    fn play_cheap(&mut self, mover: usize) -> Option<Vec<Undo>> {
        let root = self.root;
        let tlast = self.pp.travel_last;
        let mut order = |p: &Pos, ms: &mut Vec<Move>| {
            ms.sort_by_key(|m| {
                if m.cap == 0 {
                    if tlast && !m.same_board() { 1 } else { 0 }
                } else {
                    -(if kind(m.cap) == K { 20000 } else { VAL[kind(m.cap) as usize] } + if seat(m.cap) == root { 1000 } else { 0 })
                }
            });
            let _ = p;
        };
        let path = self.p.legal_path(mover, 300, &mut order)?;
        let mut us = Vec::new();
        for m in &path {
            us.push(self.p.apply(m));
        }
        Some(us)
    }

    /// The next turn begins (after a submit or a cheap turn): who moves, and the undo.
    fn next_turn(&mut self) -> (usize, Undo) {
        let u = self.p.start_turn();
        let next = if self.p.over.is_some() { self.root } else { self.p.to_move() };
        (next, u)
    }

    /// BRS+ state after the turn of `mover` with state `brs` ends: 0 the root's turn next (no
    /// opponent searched yet), 1 an opponent has searched this round.
    fn brs_after(&self, next: usize, brs: u8, searched: bool) -> u8 {
        if self.p.teams || next == self.root { 0 } else if searched { 1 } else { brs }
    }

    /// Whether an opponent at a turn start must search (BRS+): none has this round and every
    /// later living seat before the root is... (the last opponent before the root).
    fn last_opponent(&self, mover: usize) -> bool {
        let mut s = (mover + 1) % 4;
        while s != self.root {
            if self.p.alive[s] {
                return false;
            }
            s = (s + 1) % 4;
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn negamax(&mut self, depth: i32, mut alpha: i32, beta: i32, mover: usize, ply: usize, turn_start: bool, brs: u8, searched: bool) -> i32 {
        self.nodes += 1;
        self.check_time();
        if self.stopped {
            return 0;
        }
        self.pv[ply].clear();
        let sd = self.side(mover);
        if self.p.over.is_some() {
            return self.terminal(sd, ply);
        }
        if ply >= MAXPLY {
            return self.eval(sd);
        }
        if !self.p.teams && !self.p.alive[self.root] {
            return self.eval(sd);
        }
        // FFA, BRS+: an opponent's turn start that does not search plays its cheap turn.
        let ffa_opp = !self.p.teams && !self.paranoid && mover != self.root;
        if ffa_opp && turn_start && brs == 1 {
            return self.cheap_child(depth, alpha, beta, mover, ply, brs);
        }
        let mut depth = depth;
        let in_check = turn_start && depth > 0 && self.p.in_check(mover);
        if in_check {
            depth += 1;
        }
        if depth <= 0 {
            return self.qsearch(alpha, beta, mover, ply, 0, turn_start, brs, searched);
        }
        let key = self.key(mover, brs | (searched as u8) << 1);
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
        if ply > 0 && turn_start && !in_check && beta - alpha == 1 && depth <= 2 && beta.abs() < MATE_BOUND {
            let ev = self.eval(sd);
            if ev - RFP_MARGIN * depth >= beta {
                return ev;
            }
        }
        let mut kids = self.children(mover, depth, ply, tt_step, false);
        if ply == 0 && !self.excluded.is_empty() {
            let ex = &self.excluded;
            kids.retain(|(st, _)| !matches!(st, Step::Move(m) if ex.contains(m)));
            if kids.is_empty() {
                return NONE;
            }
        }
        // BRS+: an opponent that may leave the reply to a later one can also play cheap.
        if ffa_opp && turn_start && brs == 0 && !self.last_opponent(mover) {
            kids.push((Step::Cheap, if tt_step == 2 { 1 << 30 } else { 1 << 18 }));
            kids.sort_by(|a, b| b.1.cmp(&a.1));
        }
        if kids.is_empty() {
            return if turn_start { self.stuck_child(depth, alpha, beta, mover, ply, brs) } else { NONE };
        }
        let alpha0 = alpha;
        let pv_node = beta > alpha + 1;
        let mut best = NONE;
        let mut best_code = 0;
        let mut legal = false;
        for (i, (st, _)) in kids.iter().enumerate() {
            let v = match st {
                Step::Cheap => {
                    legal = true;
                    self.cheap_child(depth, alpha, beta, mover, ply, brs)
                }
                Step::Submit => {
                    let (next, u) = self.next_turn();
                    let nb = self.brs_after(next, brs, ffa_opp);
                    let flip = self.side(next) != sd;
                    let v = self.child(depth, alpha, beta, next, ply, flip, nb, i == 0 || !pv_node);
                    self.p.undo(u);
                    v
                }
                Step::Move(m) => {
                    let u = self.p.apply(m);
                    // Weaker levels reason less far through a move to another board.
                    let depth = if m.same_board() { depth } else { (depth - self.skill_tred).max(1) };
                    let mut r = if m.cap == 0 && depth >= 3 && i >= 3 && !in_check { if i >= 8 { 2 } else { 1 } } else { 0 };
                    if m.cap == 0 && !m.same_board() && depth >= 2 && i >= 1 && !in_check {
                        r = (r + self.pp.travel_red).min(depth - 1);
                    }
                    let v = if i == 0 {
                        self.negamax(depth - 1, alpha, beta, mover, ply + 1, false, brs, searched || ffa_opp)
                    } else {
                        let mut v = self.negamax(depth - 1 - r, alpha, alpha + 1, mover, ply + 1, false, brs, searched || ffa_opp);
                        if r > 0 && v > alpha && v != NONE && !self.stopped {
                            v = self.negamax(depth - 1, alpha, alpha + 1, mover, ply + 1, false, brs, searched || ffa_opp);
                        }
                        if pv_node && v > alpha && v < beta && v != NONE && !self.stopped {
                            v = self.negamax(depth - 1, alpha, beta, mover, ply + 1, false, brs, searched || ffa_opp);
                        }
                        v
                    };
                    self.p.undo(u);
                    v
                }
            };
            if self.stopped {
                return 0;
            }
            if v == NONE {
                continue;
            }
            legal = true;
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
                    if alpha >= beta {
                        if let Step::Move(m) = st {
                            if m.cap == 0 {
                                let k = &mut self.killers[ply];
                                if k[0] != best_code {
                                    k[1] = k[0];
                                    k[0] = best_code;
                                }
                                let pc = self.p.board_at(m.fl, m.fv).map(|b| b.sq[m.fs as usize]).unwrap_or(0);
                                let h = &mut self.history[(seat(pc) * 8 + kind(pc) as usize) * N + m.ts as usize];
                                *h = (*h + depth * depth).min(1 << 18);
                            }
                        }
                        break;
                    }
                }
            }
        }
        if !legal || best == NONE {
            return if turn_start { self.stuck_child(depth, alpha0, beta, mover, ply, brs) } else { NONE };
        }
        let bound = if best >= beta { LOWER } else if best > alpha0 { EXACT } else { UPPER };
        self.tt[slot] = Tte { key, step: best_code, score: best, depth: depth as i16, bound };
        best
    }

    /// The child after a turn ends: `next` moves, with the score negated across sides; PVS's
    /// null window for later children (`full`: the first child, or not a PV node).
    #[allow(clippy::too_many_arguments)]
    fn child(&mut self, depth: i32, alpha: i32, beta: i32, next: usize, ply: usize, flip: bool, brs: u8, full: bool) -> i32 {
        let run = |s: &mut Search, a: i32, b: i32| -> i32 {
            if flip { -s.negamax(depth, -b, -a, next, ply + 1, true, brs, false) } else { s.negamax(depth, a, b, next, ply + 1, true, brs, false) }
        };
        if full {
            return run(self, alpha, beta);
        }
        let mut v = run(self, alpha, alpha + 1);
        if v > alpha && v < beta && !self.stopped {
            v = run(self, alpha, beta);
        }
        v
    }

    /// An opponent's cheap turn (BRS+): no depth spent.
    fn cheap_child(&mut self, depth: i32, alpha: i32, beta: i32, mover: usize, ply: usize, brs: u8) -> i32 {
        let sd = self.side(mover);
        let Some(us) = self.play_cheap(mover) else {
            return self.stuck_child(depth, alpha, beta, mover, ply, brs);
        };
        let (next, u) = self.next_turn();
        let nb = self.brs_after(next, brs, false);
        let flip = self.side(next) != sd;
        let v = self.child(depth, alpha, beta, next, ply, flip, nb, true);
        self.p.undo(u);
        self.p.undo_many(us);
        v
    }

    /// A turn start without a legal turn: the seat is out (checkmate or stalemate), and the game
    /// goes on with the next living seat (or ends).
    fn stuck_child(&mut self, depth: i32, alpha: i32, beta: i32, mover: usize, ply: usize, brs: u8) -> i32 {
        let sd = self.side(mover);
        let u = self.p.stuck(mover);
        let v = if self.p.over.is_some() {
            self.terminal(sd, ply)
        } else if !self.p.teams && !self.p.alive[self.root] {
            self.eval(sd)
        } else {
            let next = self.p.to_move();
            let nb = self.brs_after(next, brs, false);
            let flip = self.side(next) != sd;
            self.child(depth, alpha, beta, next, ply, flip, nb, true)
        };
        self.p.undo(u);
        v
    }

    /// Captures until quiet (a static value stands for the quiet rest of a turn).
    #[allow(clippy::too_many_arguments)]
    fn qsearch(&mut self, mut alpha: i32, beta: i32, mover: usize, ply: usize, qd: u32, turn_start: bool, brs: u8, searched: bool) -> i32 {
        self.nodes += 1;
        self.check_time();
        if self.stopped {
            return 0;
        }
        self.pv[ply].clear();
        let sd = self.side(mover);
        if self.p.over.is_some() {
            return self.terminal(sd, ply);
        }
        if ply >= MAXPLY || qd > 8 || (!self.p.teams && !self.p.alive[self.root]) {
            return self.eval(sd);
        }
        if self.p.to_move() != mover {
            if !self.p.can_submit(mover) {
                return -(MATE - ply as i32 - 1);
            }
            let (next, u) = self.next_turn();
            let flip = self.side(next) != sd;
            let nb = self.brs_after(next, brs, searched);
            let v = if self.p.over.is_some() {
                self.terminal(sd, ply)
            } else if flip {
                -self.qsearch(-beta, -alpha, next, ply + 1, qd + 1, true, nb, false)
            } else {
                self.qsearch(alpha, beta, next, ply + 1, qd + 1, true, nb, false)
            };
            self.p.undo(u);
            return v;
        }
        let mut best = self.eval(sd);
        if best >= beta {
            return best;
        }
        if best > alpha {
            alpha = best;
        }
        let kids = self.children(mover, 0, ply, 0, true);
        for (st, _) in kids {
            let Step::Move(m) = st else { continue };
            let u = self.p.apply(&m);
            let v = self.qsearch(alpha, beta, mover, ply + 1, qd + 1, false, brs, searched);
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
        let _ = turn_start;
        best
    }

    pub fn think(&mut self, lim: &Limits, info: &mut dyn FnMut(i32, u64, u64, &[(i32, Vec<String>)])) -> Thought {
        let t0 = Instant::now();
        let mover = self.p.to_move();
        self.root = mover;
        self.paranoid = lim.paranoid;
        self.pp = lim.params;
        let level = lim.level.clamp(1, 8);
        // Levels 1 to 7 (super::skill, as standard 5D's): limited depth and nodes, part of the
        // timeline terms understood, and a few candidate turns to sample a plausible one from.
        let skill = (level < 8).then(|| super::skill::config(level));
        self.understanding = skill.map_or(100, |c| c.understanding);
        self.skill_tred = skill.map_or(0, |c| c.travel_reduction);
        self.excluded.clear();
        let max_depth = skill.map_or(lim.depth, |c| lim.depth.min(c.depth)).max(1);
        let lim_nodes = match skill {
            Some(c) if lim.nodes == 0 || lim.nodes > c.nodes => c.nodes,
            _ => lim.nodes,
        };
        self.deadline = lim.movetime.map(|d| t0 + d);
        self.stopped = false;
        self.nodes = 0;
        let mut best = Thought::default();
        let mut best_pv: Vec<Step> = Vec::new();
        let mut have = false;
        for d in 1..=max_depth {
            self.lim_nodes = if have { lim_nodes } else { 0 };
            let v = self.negamax(d, -INF, INF, mover, 0, true, 0, false);
            if self.stopped && have {
                break;
            }
            if self.pv[0].is_empty() && have {
                break;
            }
            best_pv = self.pv[0].clone();
            best.score = v;
            best.depth = d;
            have = true;
            let mut lines = vec![(v, best_pv.clone())];
            // MultiPV (analysis): the next best turns, each without the first steps found before it.
            if skill.is_none() && lim.multipv > 1 {
                let mut last = best_pv.first().copied();
                while lines.len() < lim.multipv && !self.stopped {
                    let Some(Step::Move(first)) = last else { break };
                    self.excluded.push(first);
                    let v2 = self.negamax(d, -INF, INF, mover, 0, true, 0, false);
                    if self.stopped || v2 == NONE || self.pv[0].is_empty() {
                        break;
                    }
                    last = self.pv[0].first().copied();
                    lines.push((v2, self.pv[0].clone()));
                }
                // (A search cut by the clock ends the deepening below; its unfinished line is left out.)
                self.excluded.clear();
                // Each search sees its own tree: a later line can score above the first. Best first
                // (stable), and the best is the turn played.
                lines.sort_by_key(|l| -l.0);
                best_pv = lines[0].1.clone();
                best.score = lines[0].0;
            }
            let v = best.score;
            let text: Vec<(i32, Vec<String>)> = lines.iter().map(|(v, pv)| (*v, self.pv_text(pv))).collect();
            info(d, self.nodes, t0.elapsed().as_millis() as u64, &text);
            if self.stopped || (v.abs() >= MATE_BOUND && d >= MATE - v.abs() + 1) {
                break;
            }
            if let Some(mt) = lim.movetime {
                if t0.elapsed() * 2 > mt {
                    break;
                }
            }
        }
        // Levels 1 to 7: the next best first moves at the last depth, and a plausible one of them.
        if let Some(c) = skill {
            if have && !self.stopped {
                let mut lines = vec![(best.score, best_pv.clone())];
                self.stopped = false;
                while lines.len() < c.candidates {
                    let Some(Step::Move(first)) = lines.last().and_then(|l| l.1.first()).copied() else { break };
                    self.excluded.push(first);
                    self.lim_nodes = lim_nodes.saturating_mul(2);
                    let v = self.negamax(best.depth, -INF, INF, mover, 0, true, 0, false);
                    if self.stopped || v == NONE || self.pv[0].is_empty() {
                        break;
                    }
                    lines.push((v, self.pv[0].clone()));
                }
                self.excluded.clear();
                self.stopped = false;
                let scores: Vec<i32> = lines.iter().map(|l| l.0).collect();
                let risks = vec![0; lines.len()];
                if let Some(k) = super::skill::pick(&scores, &risks, level, MATE_BOUND, super::skill::seed(self.p.hash)) {
                    best.score = lines[k].0;
                    best_pv = lines[k].1.clone();
                }
            }
        }
        best.pv = self.pv_text(&best_pv);
        // The turn: the line's moves up to its submit, finished by a legal path if short.
        let mut turn = Vec::new();
        let mut us = Vec::new();
        for st in &best_pv {
            match st {
                Step::Move(m) => {
                    turn.push(*m);
                    us.push(self.p.apply(m));
                }
                _ => break,
            }
        }
        let done = self.p.to_move() != mover && self.p.can_submit(mover);
        if !done {
            // Finished by the legal-turn finder; if the line led nowhere legal, a legal turn from
            // the start (any legal turn beats none). The core's search at the turn start may have
            // run out of nodes in a position with none: the finder mostly shows that at once, and
            // past its time the seat plays no turn (out, as the site rules a stuck seat).
            let mut rest = Vec::new();
            let t1 = Instant::now();
            if self.p.find_turn(mover, usize::MAX, Some(t1 + FINISH_TIME), &mut rest) == Legal::Found {
                turn.extend(rest);
            } else {
                self.p.undo_many(us);
                us = Vec::new();
                let mut path = Vec::new();
                turn = if self.p.find_turn(mover, usize::MAX, Some(Instant::now() + FALLBACK_TIME), &mut path) == Legal::Found { path } else { Vec::new() };
            }
        }
        self.p.undo_many(us);
        best.turn = turn;
        best.nodes = self.nodes;
        best.millis = t0.elapsed().as_millis() as u64;
        best
    }

    fn pv_text(&self, pv: &[Step]) -> Vec<String> {
        pv.iter()
            .map(|st| match st {
                Step::Submit => "submit".to_string(),
                Step::Cheap => "cheap".to_string(),
                Step::Move(m) => {
                    let (x, y) = xy(m.fs as usize);
                    let (x2, y2) = xy(m.ts as usize);
                    format!("{},{},{},{}>{},{},{},{}", m.fl, m.fv, x, y, m.tl, m.tv, x2, y2)
                }
            })
            .collect()
    }
}

/// `vsearch` for 4-player 5D: `{variant: "four", state, movetime?, nodes?, depth?, skillLevel?,
/// hashMb?, paranoid?}` -> `{turn: [step records], score, depth, nodes, time, seat}`.
pub fn search_json(p: &mut Pos, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
    if p.over.is_some() {
        return Err("the game is over".into());
    }
    let lim = Limits {
        params: Params::parse(j.get("params").str().unwrap_or(DEFAULT_PARAMS)),
        depth: j.get("depth").int().map(|d| d as i32).unwrap_or(64).clamp(1, 64),
        nodes: j.get("nodes").int().map(|n| n as u64).unwrap_or(0),
        movetime: Some(Duration::from_millis(j.get("movetime").int().unwrap_or(1000).clamp(1, 86_400_000) as u64)),
        level: j.get("skillLevel").int().unwrap_or(8).clamp(1, 8) as u8,
        paranoid: j.get("paranoid").bool() == Some(true),
        multipv: j.get("multiPV").int().unwrap_or(1).clamp(1, 8) as usize,
    };
    let mb = j.get("hashMb").int().unwrap_or(16).clamp(1, 1024) as usize;
    let mover = p.to_move();
    let mut s = Search::new(p.clone(), mb);
    let mut last: Vec<Json> = Vec::new();
    let t = s.think(&lim, &mut |d, nodes, ms, lines| {
        let nps = if ms > 0 { nodes * 1000 / ms } else { 0 };
        let v = lines[0].0;
        let arr = lines.iter().map(|(v, pv)| obj![("score", (*v).clamp(-MATE, MATE)), ("mate", mate_json(*v, pv)), ("pv", pv_turns(pv))]).collect();
        last = arr;
        let o = obj![("depth", d), ("score", v), ("nodes", nodes as f64), ("nps", nps as f64), ("time", ms as f64), ("seat", mover as i32), ("lines", Json::Arr(last.clone()))];
        info(&format!("vinfo {}", o));
    });
    // The best line as played (a level below 8 may pick another), then the other lines of the last depth.
    let mut lines = vec![obj![("score", t.score.clamp(-MATE, MATE)), ("mate", mate_json(t.score, &t.pv)), ("pv", pv_turns(&t.pv))]];
    lines.extend(last.into_iter().skip(1));
    Ok(obj![
        ("turn", Json::Arr(t.turn.iter().map(super::four_api::step_json).collect())),
        ("score", t.score.clamp(-MATE, MATE)),
        ("depth", t.depth),
        ("nodes", t.nodes as f64),
        ("time", t.millis as f64),
        ("seat", mover as i32),
        ("lines", Json::Arr(lines)),
    ])
}

/// A won or lost game's score as the turns its line plays to the end (each player's turn is one;
/// the score's own distance counts steps, two or more a turn), signed for the side to move (the
/// analysis board shows it as #N); null for any other score.
fn mate_json(v: i32, pv: &[String]) -> Json {
    if v.abs() < MATE_BOUND {
        return Json::Null;
    }
    let n = (pv.iter().filter(|s| s.as_str() == "submit" || s.as_str() == "cheap").count() as i32).max(1);
    Json::from(if v > 0 { n } else { -n })
}

/// A search line (pv_text's steps) as the analysis board reads it: turns of step records, up to
/// the first opponent turn Best-Reply Search played cheaply (not searched, so not shown).
fn pv_turns(pv: &[String]) -> Json {
    let mut turns = Vec::new();
    let mut cur = Vec::new();
    for st in pv {
        match st.as_str() {
            "submit" => turns.push(Json::Arr(std::mem::take(&mut cur))),
            "cheap" => break,
            m => {
                let n: Vec<i64> = m.split(['>', ',']).filter_map(|x| x.parse().ok()).collect();
                if n.len() != 8 {
                    break;
                }
                cur.push(Json::Arr(n.into_iter().map(|x| Json::from(x as i32)).collect()));
            }
        }
    }
    if !cur.is_empty() {
        turns.push(Json::Arr(cur));
    }
    Json::Arr(turns)
}

/// `ktools v4 think|play <ffa|teams> [movetime-ms] [turns] [paranoid-seats]`: a search from the
/// start, or a game of Kairos against itself (seats in `paranoid-seats`, e.g. "02", use paranoid
/// search), printing each turn.
pub fn cli(args: &[String]) {
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("ffa");
    let mt: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let turns: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(400);
    let para: Vec<usize> = args.get(4).map(|s| s.bytes().map(|b| (b - b'0') as usize).collect()).unwrap_or_default();
    let mut p = Pos::start(mode == "teams");
    let think = args.first().map(|s| s.as_str()) == Some("think");
    for turn in 0..turns {
        if p.over.is_some() {
            break;
        }
        let mover = p.to_move();
        let mut s = Search::new(p.clone(), 32);
        let lim = Limits { params: Params::parse(&std::env::var("V4PARAMS").unwrap_or(DEFAULT_PARAMS.into())), depth: 64, nodes: 0, movetime: Some(Duration::from_millis(mt)), level: 8, paranoid: para.contains(&mover), multipv: std::env::var("V4MULTIPV").ok().and_then(|s| s.parse().ok()).unwrap_or(1) };
        let t = s.think(&lim, &mut |d, n, ms, lines| {
            if think || std::env::var("V4INFO").is_ok() {
                for (v, pv) in lines {
                    eprintln!("  depth {d} score {v} nodes {n} time {ms} pv {}", pv.iter().take(8).cloned().collect::<Vec<_>>().join(" "));
                }
            }
        });
        if think {
            eprintln!("turn: {} moves, nodes {}, nps {}", t.turn.len(), t.nodes, t.nodes * 1000 / t.millis.max(1));
            return;
        }
        if t.turn.is_empty() {
            // Past the core's legal-turn budget at the turn's start: mated or stalemated now.
            std::mem::forget(p.stuck(mover));
            eprintln!("turn {turn} seat {mover}: no legal turn, out; points {:?} alive {:?}", p.points, p.alive);
            continue;
        }
        for m in &t.turn {
            std::mem::forget(p.apply(m));
        }
        if !p.can_submit(mover) {
            eprintln!("turn {turn}: seat {mover} played a turn that may not be submitted");
            break;
        }
        std::mem::forget(p.submit(mover));
        eprintln!("turn {turn} seat {mover}: {} moves depth {} score {} lines {} points {:?} alive {:?}", t.turn.len(), t.depth, t.score, p.line_ids().count(), p.points, p.alive);
    }
    eprintln!("over {:?} points {:?} alive {:?}", p.over, p.points, p.alive);
}

/// `ktools v4json <file>`: run one JSON command (as the site sends it) and print its answer.
pub fn json_cli(args: &[String]) {
    let text = std::fs::read_to_string(&args[0]).expect("read");
    let j = Json::parse(&text).expect("json");
    let t0 = Instant::now();
    let r = super::four_api::command(j.get("cmd").str().unwrap_or(""), &j, &mut |s| eprintln!("{s}"));
    let out = match r {
        Ok(v) => v.to_string(),
        Err(e) => format!("error: {e}"),
    };
    println!("{}", &out[..out.len().min(2000)]);
    eprintln!("{} ms", t0.elapsed().as_millis());
}

/// `ktools v4match <games> <ms> <ffa|teams|both> <A> <B> [threads]`: Kairos with parameters A
/// (Params::parse) against B in 4-player games. Free-for-all: A on two opposite seats, B on the
/// others, swapped every game; placements score 3/2/1/0 and A's share is its seats' points / 6.
/// Teams: A one team, B the other. Games end at 160 turns (ranking by points, Teams a draw).
pub fn match_cli(args: &[String]) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    let games: usize = args.first().and_then(|x| x.parse().ok()).unwrap_or(100);
    let ms: u64 = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(100);
    let mode = args.get(2).cloned().unwrap_or("both".into());
    let a = Params::parse(args.get(3).map(|x| x.as_str()).unwrap_or("old"));
    let b = Params::parse(args.get(4).map(|x| x.as_str()).unwrap_or("old"));
    let threads: usize = args.get(5).and_then(|x| x.parse().ok()).unwrap_or(8);
    eprintln!("A {a:?}\nB {b:?}");
    let next = Arc::new(AtomicUsize::new(0));
    let res: Arc<Mutex<Vec<(bool, f64)>>> = Arc::new(Mutex::new(Vec::new()));
    let mut hs = Vec::new();
    for _ in 0..threads {
        let (next, res, mode) = (next.clone(), res.clone(), mode.clone());
        hs.push(std::thread::spawn(move || loop {
            let g = next.fetch_add(1, Ordering::Relaxed);
            if g >= games {
                break;
            }
            let teams = match mode.as_str() {
                "teams" => true,
                "ffa" => false,
                _ => g % 4 >= 2,
            };
            let a_seats = if g % 2 == 0 { [0, 2] } else { [1, 3] };
            let mut p = Pos::start(teams);
            let mut turns = 0;
            while p.over.is_none() && turns < 160 && p.lmax - p.lmin < 2 * LOFF - 40 {
                let mover = p.to_move();
                let pp = if a_seats.contains(&mover) { a } else { b };
                let mut s = Search::new(p.clone(), 8);
                let lim = Limits { params: pp, depth: 64, nodes: 0, movetime: Some(Duration::from_millis(ms)), level: pp.level, paranoid: false, multipv: 1 };
                let t = s.think(&lim, &mut |_, _, _, _| {});
                if t.turn.is_empty() {
                    std::mem::forget(p.stuck(mover));
                } else {
                    for m in &t.turn {
                        std::mem::forget(p.apply(m));
                    }
                    if !p.can_submit(mover) {
                        std::mem::forget(p.stuck(mover));
                    } else {
                        std::mem::forget(p.submit(mover));
                    }
                }
                turns += 1;
            }
            let score = if teams {
                match p.over {
                    Some(o) if !o.draw => {
                        if a_seats.iter().any(|&s| o.winners >> s & 1 != 0) { 1.0 } else { 0.0 }
                    }
                    _ => 0.5,
                }
            } else {
                let r = p.ranking();
                let mut pts = 0.0;
                for (place, &s) in r.iter().enumerate() {
                    if a_seats.contains(&s) {
                        pts += (3 - place) as f64;
                    }
                }
                pts / 6.0
            };
            let mut v = res.lock().unwrap();
            v.push((teams, score));
            let n = v.len();
            let mean = v.iter().map(|x| x.1).sum::<f64>() / n as f64;
            let var = v.iter().map(|x| (x.1 - mean).powi(2)).sum::<f64>() / n.max(2) as f64;
            let se = (var / n as f64).sqrt();
            let elo = |x: f64| -400.0 * (1.0 / x.clamp(0.001, 0.999) - 1.0).log10();
            if n % 10 == 0 || n == games {
                let ffa: Vec<f64> = v.iter().filter(|x| !x.0).map(|x| x.1).collect();
                let tm: Vec<f64> = v.iter().filter(|x| x.0).map(|x| x.1).collect();
                let m = |x: &Vec<f64>| if x.is_empty() { f64::NAN } else { x.iter().sum::<f64>() / x.len() as f64 };
                eprintln!("{n} games: A {:.3} ({:+.0} +- {:.0} Elo) ffa {:.3} ({}) teams {:.3} ({}) [last: {} turns, {} timelines]", mean, elo(mean), elo(mean + 2.0 * se) - elo(mean), m(&ffa), ffa.len(), m(&tm), tm.len(), turns, p.line_ids().count());
            }
        }));
    }
    for h in hs {
        let _ = h.join();
    }
}

/// Each seat's attacked squares on board `b` (spatial moves only), as bits by square.
fn attack_maps(b: &Board) -> [[u64; 4]; 4] {
    let mut att = [[0u64; 4]; 4];
    let mark = |att: &mut [[u64; 4]; 4], s: usize, x: i32, y: i32| {
        let i = idx(x, y);
        att[s][i >> 6] |= 1 << (i & 63);
    };
    for i in 0..N {
        let c = b.sq[i];
        if c == 0 {
            continue;
        }
        let s = seat(c);
        let (x, y) = xy(i);
        match kind(c) {
            P => {
                let (fx, fy) = FWD[s];
                for side in [-1, 1] {
                    let (cx, cy) = (x + fx + if fx == 0 { side } else { 0 }, y + fy + if fy == 0 { side } else { 0 });
                    if on_xy(cx, cy) {
                        mark(&mut att, s, cx, cy);
                    }
                }
            }
            NK => {
                for (dx, dy) in [(1, 2), (2, 1), (-1, 2), (-2, 1), (1, -2), (2, -1), (-1, -2), (-2, -1)] {
                    if on_xy(x + dx, y + dy) {
                        mark(&mut att, s, x + dx, y + dy);
                    }
                }
            }
            K => {
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if (dx != 0 || dy != 0) && on_xy(x + dx, y + dy) {
                            mark(&mut att, s, x + dx, y + dy);
                        }
                    }
                }
            }
            k => {
                const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
                let dirs: &[(i32, i32)] = match k {
                    R => &DIRS[..4],
                    B => &DIRS[4..],
                    _ => &DIRS,
                };
                for &(dx, dy) in dirs {
                    let (mut cx, mut cy) = (x + dx, y + dy);
                    while on_xy(cx, cy) {
                        mark(&mut att, s, cx, cy);
                        if b.sq[idx(cx, cy)] != 0 {
                            break;
                        }
                        cx += dx;
                        cy += dy;
                    }
                }
            }
        }
    }
    att
}
