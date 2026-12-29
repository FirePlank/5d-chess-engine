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
//! Free-for-all at level 8 plays by Monte Carlo tree search instead (Search::mcts): max^n over
//! the seats' own values, which beat BRS+ (Teams and levels 1 to 7 keep the alpha-beta).
//!
//! King capture games are searched by the check rule (Search::think): a turn that leaves the
//! king to an opponent moving first is not played, and a seat with no other turn is mated.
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
const MATE_BOUND: i32 = MATE - 4000;
/// A won or lost game's distance in a mate score: whole turns (`TURN` each) before the steps of
/// the last one, so a shorter mate is one in fewer turns and the turns are read back for #N.
const TURN: i32 = 32;
/// A partial turn that cannot be completed.
const NONE: i32 = -32000;
const MAXPLY: usize = 160;
/// Centipawns per piece kind (the king's material is not counted).
const VAL: [i32; 7] = [0, 100, 300, 330, 500, 950, 0];
/// FFA: centipawns per point (fit: 0.045 logit a point against 0.10 a pawn).
const POINT_CP: i32 = 40;
// Fitted to game results (2026-12-16; `ktools v4data` self-play, 1500 Teams and 80 FFA games,
// scripts/four_eval_fit/comp.py): king safety decides 4-player games far more than material.
// In logit per unit (FFA pawn 0.10, Teams pawn 0.03): an own piece by the king FFA 0.16 / Teams
// 0.18 (was 10 cp), the king's square attacked 0.86 / 1.15, an opponent colour on the king's
// zone 0.29 (Teams), a timeline of one's own FFA 0.18 (400 cp was twice the fit), a hanging
// piece attacked by the board's owner 1.8x its value (FFA; was 0.5x), by a later opponent
// before its owner 3.3x, when its owner moves first 0.4x. The constants take about half of
// the fitted king terms. Against the hand-set eval: +122 +- 31 Elo (Teams +209, FFA +53,
// 160 pairs at 100 ms), then the larger king/hang terms +16 +- 28.
// Round 2 (2026-12-16; 1077 FFA games at 1500 nodes and 100 turns at most, 1500 Teams games,
// scripts/four_eval_fit/fit2.py, logit per unit, FFA a point 0.076 = 40 cp): a king attacked by
// an opponent that moves before its seat from the current mover on FFA 5.9 / Teams 2.3, the
// mover's own king attacked 1.1 / 0.47, by one moving after it 0.6 / 0.22 (one flat 500 cp
// was); an own piece by the king 0.30 / 0.13; FFA: a square next to the king neither held nor
// attacked (in the open) 0.24, a square attacked (mobility) 0.025, a timeline 0.15, material ~0
// beside points and mobility. FFA takes about half of the fitted terms. Teams keeps round 1's
// terms (flat 500 / 80, the enemies-near-king terms): the order-aware Teams versions measured
// -13 +- 51 and -9 +- 49 (100 ms), -41 +- 56 (500 ms); larger FFA terms (king 2000/550/250,
// mobility 14, open 120) with smaller
// hanging terms 50/120/0 -3 +- 30 (500 ms). These against round 1: FFA +19.3 +- 17.3 Elo
// (171 pairs at 500 ms; Teams plays the same games as before at fixed nodes).
// Round 3 (2026-12-17, king capture; 1100 FFA games and 1597 Teams games of `ktools v4data` at
// 1500 nodes, 1 s, 100 turns, fit2.py / select.py on top of the eval's terms): a king standing
// a rank up from its back rank costs FFA 1.3 / Teams 0.76 logit (the best new term in both),
// a Teams king attacked by the seat just before it 0.85; FFA king attacks fit at about 4x the
// eval (before 7.1, the mover 1.7, after 1.5 logit, 1 logit ~ 950 cp of the eval), hanging
// pieces at about half and material at 0.2 of it. Teams: king rank 400 + previous seat 400
// +102.5 +- 36.7 Elo (150 pairs, 500 ms), 800/800 +92.5 +- 36.9, + king_before 1000 -4.6 +- 28.8,
// the full fit (also threats, mobility, own hanging pieces) -6.9 +- 35.0. FFA: king rank 600
// +27.9 +- 16.5 (150 pairs), with the larger king / smaller hanging terms below +32 over the
// base and +22.0 +- 18.9 over rank alone (150 pairs each, vs bcdea34). All against 62b8cad
// (doomed kings), `vsprt ffa,teams` 300 pairs at 500 ms: +23.2 +- 19.1 Elo (FFA +6.9 +- 16.0,
// Teams +39.5 +- 34.9, 150 pairs each). Partner coordination, elimination proximity (attacked on
// several boards, no flight square), threats on the next seat's king and Teams material by
// phase gained < 0.0003 held-out loss each and are not in the eval.
// Opening (2026-12-17): FFA seats pushed their edge pawns (next to the rooks) first. The open
// term charged 110 for any central pawn step in front of the king and for moving the queen or
// the bishop beside it (their square, empty, was "open"); no term rewarded development. Open
// squares with an own pawn one step ahead no longer count, and a moved knight or bishop gets
// 30 (FFA; Teams 30 measured -4.6 +- 34.8, 150 pairs; FFA 60 -9.7 +- 17.5): FFA +13.7 +- 11.6
// Elo (300 pairs at 500 ms vs daf3f72); knights come out first.
/// King safety and mobility (centipawns), Teams and free-for-all.
struct KingW {
    /// Per own piece next to the king (at most 4).
    cover: i32,
    /// Per living opponent's piece within 2 of the king (pawns 1, others 2).
    enemies: i32,
    /// Per (opponents' colours among those pieces) squared.
    colors2: i32,
    /// The king's square attacked by a living opponent (the largest applies): one that moves
    /// before the king's seat from the current mover on, the king's seat moves now, or after it.
    king_before: i32,
    king_mover: i32,
    king_after: i32,
    /// Per living opponent attacking the king's square or a neighbour, by the same order.
    zone_before: i32,
    zone_mover: i32,
    zone_after: i32,
    /// Per square a seat attacks on an active board.
    mobility: i32,
    /// Per square next to the king that no own piece holds and no opponent attacks (in the open),
    /// unless an own pawn stands one step ahead of it (a pawn pushed one step still shelters).
    open: i32,
    /// Per timeline of its own (active).
    timeline: i32,
    /// Per rank the king stands from its back rank.
    rank: i32,
    /// The king's square attacked by the seat just before it in the seats' order (s+3).
    king_prev: i32,
    /// Per knight or bishop moved from its square (developed).
    develop: i32,
}
const KING_TEAMS: KingW = KingW { cover: 100, enemies: 12, colors2: 15, king_before: 500, king_mover: 500, king_after: 500, zone_before: 80, zone_mover: 80, zone_after: 80, mobility: 0, open: 0, timeline: 400, rank: 400, king_prev: 400, develop: 0 };
const KING_FFA: KingW = KingW { cover: 140, enemies: 0, colors2: 0, king_before: 3000, king_mover: 1000, king_after: 700, zone_before: 100, zone_mover: 30, zone_after: 70, mobility: 10, open: 110, timeline: 50, rank: 600, king_prev: 0, develop: 30 };
/// FFA hanging pieces, percent of the value at hang=50: the board's owner attacks it, another
/// attacker moves before its owner, its owner moves first.
const HANG_NOW: i32 = 60;
const HANG_BEFORE: i32 = 120;
const HANG_AFTER: i32 = 0;
const RFP_MARGIN: i32 = 150;
/// King capture: a seat whose king an opponent takes off the present before it can move there
/// (`Pos::doomed`), all but out. The check rule the search plays by passes only the present's
/// boards, so it sees no mate there; the seat only delays it with travels moving the present back.
const DOOMED: i32 = 10000;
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
    /// No longer read by the eval: KingW::timeline (Teams 400, FFA 80).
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
    /// Turns played from the root on the line searched (mate scores count them).
    turns: u32,
    /// The check rule's view of king capture (`Pos::safe`) for this search (`think`).
    view: bool,
    /// Seats on the line searched that had no turn the check rule allows: they play every turn.
    free: u8,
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
            turns: 0,
            view: false,
            free: 0,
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
        let mover = p.to_move();
        let w = if p.teams { &KING_TEAMS } else { &KING_FFA };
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
                    if moved(c) {
                        v += w.develop;
                    }
                }
                side[s] += v;
            }
            // Attack maps of the active boards (king zones, hanging pieces).
            let att = if active { Some(attack_maps(b)) } else { None };
            let hits = |a: &[[u64; 4]; 4], t: usize, i: usize| a[t][i >> 6] >> (i & 63) & 1 != 0;
            for s in 0..4 {
                let ks = b.kings[s];
                if ks >= MANY_KINGS {
                    continue;
                }
                let (kx, ky) = xy(ks as usize);
                let rank = match s {
                    0 => ky,
                    1 => kx,
                    2 => 13 - ky,
                    _ => 13 - kx,
                };
                side[s] -= rank * w.rank;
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
                let nc = colors.count_ones() as i32;
                side[s] += cover.min(4) * w.cover - enemies * w.enemies - nc * nc * w.colors2;
                // The opponents (living) that attack the king's square or its neighbours, by when
                // they move: before the king's seat from here (they take first), the king's seat
                // is the mover (it answers now), or after it.
                if let Some(a) = &att {
                    let os = (s + 4 - mover) % 4;
                    let mut pen = 0;
                    let mut kpen = 0;
                    for t in 0..4 {
                        if t == s || p.partners(s, t) || !p.alive[t] {
                            continue;
                        }
                        let (zw, kw) = if (t + 4 - mover) % 4 < os {
                            (w.zone_before, w.king_before)
                        } else if os == 0 {
                            (w.zone_mover, w.king_mover)
                        } else {
                            (w.zone_after, w.king_after)
                        };
                        let mut z = false;
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                if on_xy(kx + dx, ky + dy) && hits(a, t, idx(kx + dx, ky + dy)) {
                                    z = true;
                                    if dx == 0 && dy == 0 {
                                        kpen = kpen.max(kw);
                                    }
                                }
                            }
                        }
                        if z {
                            pen += zw;
                        }
                    }
                    // In the open: neighbours that are neither held nor attacked.
                    let mut open = 0;
                    if w.open > 0 {
                        for dy in -1..=1 {
                            for dx in -1..=1 {
                                if (dx == 0 && dy == 0) || !on_xy(kx + dx, ky + dy) {
                                    continue;
                                }
                                let j = idx(kx + dx, ky + dy);
                                let q = b.sq[j];
                                if q != 0 && (seat(q) == s || p.partners(s, seat(q))) {
                                    continue;
                                }
                                let (fx, fy) = FWD[s];
                                let (ax, ay) = (kx + dx + fx, ky + dy + fy);
                                if q == 0 && on_xy(ax, ay) && b.sq[idx(ax, ay)] & 0x1f == piece(P, s) {
                                    continue;
                                }
                                if !(0..4).any(|t| t != s && !p.partners(s, t) && p.alive[t] && hits(a, t, j)) {
                                    open += 1;
                                }
                            }
                        }
                    }
                    let prev = (s + 3) % 4;
                    if w.king_prev != 0 && !p.partners(s, prev) && p.alive[prev] && hits(a, prev, ks as usize) {
                        side[s] -= w.king_prev;
                    }
                    side[s] -= pen + kpen + open * w.open;
                }
            }
            // Mobility: the squares each seat attacks on the active boards.
            if let (Some(a), true) = (&att, w.mobility > 0) {
                for s in 0..4 {
                    side[s] += (a[s][0].count_ones() + a[s][1].count_ones() + a[s][2].count_ones() + a[s][3].count_ones()) as i32 * w.mobility;
                }
            }
            // (Free-for-all only: in Teams it lost, -241 Elo at a flat 50%, -39 Elo for the
            // attackers before its side only.)
            if let (true, false, Some(att)) = (self.pp.hang > 0, p.teams, &att) {
                let owner = seat_of(line.end());
                for i in 0..N {
                    let c = b.sq[i];
                    if c == 0 || kind(c) == K {
                        continue;
                    }
                    let s = seat(c);
                    if hits(att, s, i) {
                        continue;
                    }
                    // The first to move on this board of its attackers and its own side (from the
                    // board's owner on): an attacker that moves before its owner can fix it costs
                    // most, one after least.
                    if !(0..4).any(|t| t != s && p.alive[t] && hits(att, t, i)) {
                        continue;
                    }
                    let mut pct = HANG_AFTER;
                    for o in 0..4 {
                        let t = (owner + o) % 4;
                        if t == s {
                            break;
                        }
                        if p.alive[t] && hits(att, t, i) {
                            pct = if o == 0 { HANG_NOW } else { HANG_BEFORE };
                            break;
                        }
                    }
                    side[s] -= VAL[kind(c) as usize] * pct * self.pp.hang / 5000;
                }
            }
            for s in 0..4 {
                sc[s] += side[s] * wt;
            }
        }
        let div = if self.pp.avg { wsum.max(1) } else { 2 };
        // (Free-for-all: half; its fit to game results, 2026-12-16.)
        let tl = w.timeline;
        for (s, v) in sc.iter_mut().enumerate() {
            *v = *v / div - tl * own[s] * self.understanding / 100;
            if p.safe && p.alive[s] && p.doomed(s) != 0 {
                *v -= DOOMED;
            }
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
        if win { MATE - self.dist(ply) } else { -(MATE - self.dist(ply)) }
    }

    /// A mate's distance from the root: the turns played to it, then its steps (at most TURN - 1).
    fn dist(&self, ply: usize) -> i32 {
        self.turns as i32 * TURN + (ply as i32).min(TURN - 1)
    }

    // ------------------------------------------------------------------ the tree

    fn key(&self, mover: usize, brs: u8) -> u64 {
        let mut k = self.p.hash ^ mix(mover as u64 + 11) ^ mix(0xb7 + brs as u64) ^ mix(0x5afe + self.free as u64);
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

    /// `negamax_at` with the check rule's view set for `mover` (`view`, not a seat in `free`) and
    /// the caller's restored after: each node searches by its own mover's view.
    #[allow(clippy::too_many_arguments)]
    fn negamax(&mut self, depth: i32, alpha: i32, beta: i32, mover: usize, ply: usize, turn_start: bool, brs: u8, searched: bool) -> i32 {
        let was = self.p.safe;
        self.p.safe = self.view && self.free >> mover & 1 == 0;
        let v = self.negamax_at(depth, alpha, beta, mover, ply, turn_start, brs, searched);
        self.p.safe = was;
        v
    }

    #[allow(clippy::too_many_arguments)]
    fn negamax_at(&mut self, depth: i32, mut alpha: i32, beta: i32, mover: usize, ply: usize, turn_start: bool, brs: u8, searched: bool) -> i32 {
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
            s.turns += 1;
            let v = if flip { -s.negamax(depth, -b, -a, next, ply + 1, true, brs, false) } else { s.negamax(depth, a, b, next, ply + 1, true, brs, false) };
            s.turns -= 1;
            v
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
        // By the check rule (`safe`) every turn of this seat leaves a royal to be taken: it plays
        // its turns as the rules allow (all of them) and the opponents take what they can, so
        // its best defence and the capture itself are searched (the mate counts to there). Only
        // a seat with no move at all is stuck (stalemate).
        if self.p.safe && self.free >> mover & 1 == 0 {
            self.p.safe = false;
            let mut path = Vec::new();
            let any = self.p.find_turn(mover, LEGAL_BUDGET, None, &mut path) != Legal::None;
            self.p.safe = true;
            if any {
                self.free |= 1 << mover;
                let v = self.negamax(depth, alpha, beta, mover, ply, true, brs, false);
                self.free &= !(1 << mover);
                return v;
            }
        }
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
    /// `qsearch_at` with the check rule's view set for `mover` (`view`, not a seat in `free`) and
    /// the caller's restored after: each node searches by its own mover's view.
    #[allow(clippy::too_many_arguments)]
    fn qsearch(&mut self, alpha: i32, beta: i32, mover: usize, ply: usize, qd: u32, turn_start: bool, brs: u8, searched: bool) -> i32 {
        let was = self.p.safe;
        self.p.safe = self.view && self.free >> mover & 1 == 0;
        let v = self.qsearch_at(alpha, beta, mover, ply, qd, turn_start, brs, searched);
        self.p.safe = was;
        v
    }

    #[allow(clippy::too_many_arguments)]
    fn qsearch_at(&mut self, mut alpha: i32, beta: i32, mover: usize, ply: usize, qd: u32, turn_start: bool, brs: u8, searched: bool) -> i32 {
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
                return -(MATE - self.dist(ply + 1));
            }
            let (next, u) = self.next_turn();
            let flip = self.side(next) != sd;
            let nb = self.brs_after(next, brs, searched);
            self.turns += 1;
            let v = if self.p.over.is_some() {
                self.terminal(sd, ply)
            } else if flip {
                -self.qsearch(-beta, -alpha, next, ply + 1, qd + 1, true, nb, false)
            } else {
                self.qsearch(alpha, beta, next, ply + 1, qd + 1, true, nb, false)
            };
            self.turns -= 1;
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

    /// The search looks at king capture by the check rule (`Pos::safe`): a turn that leaves a
    /// royal to an opponent moving before the seat's next turn is not played, and a seat without
    /// another loses its king to the first opponent that can take it (that many turns on: the
    /// mate's distance counts to the capture). Far fewer turns to search (+85.5 +- 10.9 Elo,
    /// Teams +168, four_kc_checkrule). Only a root seat without such a turn searches every turn.
    pub fn think(&mut self, lim: &Limits, info: &mut dyn FnMut(i32, u64, u64, &[(i32, Vec<String>)])) -> Thought {
        if self.p.over.is_none() {
            let mover = self.p.to_move();
            self.view = true;
            self.p.safe = true;
            // Timed: with hundreds of timelines the untimed check ran 21 s and still did not know.
            let limit = lim.movetime.map_or(Duration::from_secs(1), |d| d / 4).max(Duration::from_millis(20));
            let mut path = Vec::new();
            if self.p.find_turn(mover, LEGAL_BUDGET, Some(Instant::now() + limit), &mut path) != Legal::None {
                let t = self.think_rules(lim, info);
                if !t.turn.is_empty() {
                    self.view = false;
                    self.p.safe = false;
                    return t;
                }
                self.tt.iter_mut().for_each(|e| *e = Tte::default());
            }
            self.view = false;
            self.p.safe = false;
        }
        self.think_rules(lim, info)
    }

    fn think_rules(&mut self, lim: &Limits, info: &mut dyn FnMut(i32, u64, u64, &[(i32, Vec<String>)])) -> Thought {
        let t0 = Instant::now();
        let mover = self.p.to_move();
        self.root = mover;
        self.paranoid = lim.paranoid;
        self.pp = lim.params;
        let level = lim.level.clamp(1, 8);
        // Levels 1 to 7 (super::skill, as standard 5D's): limited depth and nodes, part of the
        // timeline terms understood, and a few candidate turns to sample a plausible one from.
        let skill = (level < 8).then(|| super::skill::config(level));
        if skill.is_none() && !self.p.teams {
            return self.mcts(lim, info, t0);
        }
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
        // Teams: the score shown is the mean of the last two depths. A depth ending on the root
        // team's step scores high and the next one low (the start: +1.7, 0, +1.7, 0, ...); a tempo
        // term in the eval removes that but lost 29 Elo, so only what is shown is smoothed.
        let mut prev: Option<i32> = None;
        for d in 1..=max_depth {
            self.lim_nodes = if have { lim_nodes } else { 0 };
            let v = self.negamax(d, -INF, INF, mover, 0, true, 0, false);
            if self.stopped && have {
                // The clock ran out inside this depth: the best turn it had found (it starts with
                // the last depth's).
                if skill.is_none() && !self.pv[0].is_empty() {
                    best_pv = self.pv[0].clone();
                }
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
            let shift = match prev {
                Some(p) if self.p.teams && v.abs() < MATE_BOUND && p.abs() < MATE_BOUND => (p - v) / 2,
                _ => 0,
            };
            prev = Some(v);
            best.score += shift;
            let text: Vec<(i32, Vec<String>)> = lines.iter().map(|(v, pv)| (if v.abs() < MATE_BOUND { *v + shift } else { *v }, self.pv_text(pv))).collect();
            info(d, self.nodes, t0.elapsed().as_millis() as u64, &text);
            if self.stopped || (v.abs() >= MATE_BOUND && (MATE - v.abs()) % TURN < TURN - 1 && d >= (MATE - v.abs()) % TURN + 1) {
                break;
            }
            // (Levels 1 to 7 need time for the candidates after it.)
            if let Some(mt) = lim.movetime.filter(|_| skill.is_some()) {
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
        best.turn = self.line_turn(&best_pv, mover);
        best.nodes = self.nodes;
        best.millis = t0.elapsed().as_millis() as u64;
        best
    }

    /// The turn a line plays: its moves up to its submit, finished by a legal path if short.
    fn line_turn(&mut self, best_pv: &[Step], mover: usize) -> Vec<Move> {
        let mut turn = Vec::new();
        let mut us = Vec::new();
        for st in best_pv {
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
        turn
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

// ---------------------------------------------------------------------- Monte Carlo tree search

/// A node of the Monte Carlo tree: the step that led to it, and what its chooser knows.
#[derive(Clone, Copy)]
struct MNode {
    step: MStep,
    prior: f32,
    n: u32,
    /// Each seat's summed value (0 to 1) over the node's visits.
    w: [f32; 4],
    kids: u32,
    nkids: u32,
    /// The seat that chooses the next step here.
    actor: u8,
    /// The node starts a turn (after a submit or a stuck seat).
    start: bool,
    state: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MStep {
    Move(Move),
    Submit,
    /// The seat has no legal turn: out (checkmate or stalemate).
    Stuck,
}

const M_NEW: u8 = 0;
const M_OPEN: u8 = 1;
const M_END: u8 = 2;
const M_DEAD: u8 = 3;
/// Centipawns per unit of the value's logit.
const M_SCALE: f32 = 400.0;
const M_CPUCT: f32 = 1.4;
/// First-play urgency: an unvisited step counts as its parent's value less this.
const M_FPU: f32 = 0.15;
/// The most tree nodes (a power of two, so the vector's doubling stops there: about 256 MB).
/// A long analysis fills it in a few seconds (30 s took 4 GB, more than the browser's memory);
/// past it leaves are evaluated without being expanded.
const M_MAX_NODES: usize = 1 << (usize::BITS - 1 - ((256usize << 20) / std::mem::size_of::<MNode>()).leading_zeros());

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

impl Search {
    /// Each seat's value (0 to 1): the game's result, or the evaluation squashed. Teams: the
    /// team's material and safety against the other's; free-for-all: each seat's standing
    /// (points + material) against the others' mean and best (eval's root term for every seat).
    fn mvalue(&self) -> [f32; 4] {
        let p = &self.p;
        if let Some(o) = p.over {
            if p.teams {
                let v0 = if o.draw { 0.5 } else if o.winners & 0b0101 != 0 { 1.0 } else { 0.0 };
                return [v0, 1.0 - v0, v0, 1.0 - v0];
            }
            let mut v = [0.0; 4];
            for (place, &s) in p.ranking().iter().enumerate() {
                v[s] = (3 - place) as f32 / 3.0;
            }
            return v;
        }
        let t = self.seat_terms();
        if p.teams {
            let v0 = sigmoid((t[0] + t[2] - t[1] - t[3]) as f32 / M_SCALE);
            return [v0, 1.0 - v0, v0, 1.0 - v0];
        }
        let stand = |s: usize| p.points[s] * POINT_CP + if p.alive[s] { t[s] } else { 0 };
        let st = [stand(0), stand(1), stand(2), stand(3)];
        let mut v = [0.0; 4];
        for s in 0..4 {
            let (mut sum, mut best) = (0, i32::MIN);
            for o in 0..4 {
                if o != s {
                    sum += st[o];
                    best = best.max(st[o]);
                }
            }
            let mut e = st[s] - (sum / 3 + best) / 2;
            if !p.alive[s] {
                e -= 20000;
            }
            v[s] = sigmoid(e as f32 / M_SCALE);
        }
        v
    }

    fn mstep_apply(&mut self, st: &MStep, actor: usize) -> Undo {
        match st {
            MStep::Move(m) => self.p.apply(m),
            MStep::Submit => self.p.start_turn(),
            MStep::Stuck => self.p.stuck(actor),
        }
    }

    /// The steps of the chooser `a` here with their priors (summing to 1).
    fn mkids(&mut self, a: usize, out: &mut Vec<(MStep, f32)>) {
        out.clear();
        let mut ms = Vec::new();
        let mut logits = Vec::new();
        if self.p.to_move() == a {
            let Some(first) = self.p.first_must(a) else { return };
            self.p.candidates(a, first, &mut ms, false);
            self.p.shifts(a, Some(first), &mut ms);
        } else {
            if self.p.can_submit(a) {
                out.push((MStep::Submit, 0.0));
                logits.push(4.0f32);
            }
            self.p.seat_moves(a, &mut ms, |_, _| true);
        }
        for m in ms {
            let l = if m.cap != 0 {
                let v = if kind(m.cap) == K { 2500 } else { VAL[kind(m.cap) as usize] };
                1.5 + v as f32 / 250.0
            } else {
                let pc = self.p.board_at(m.fl, m.fv).map(|b| b.sq[m.fs as usize]).unwrap_or(0);
                let h = self.history[(seat(pc) * 8 + kind(pc) as usize) * N + m.ts as usize];
                (h as f32 / 4096.0).min(1.0) - if m.same_board() { 0.0 } else { 1.5 }
            };
            out.push((MStep::Move(m), 0.0));
            logits.push(l);
        }
        let mx = logits.iter().cloned().fold(f32::MIN, f32::max);
        let mut sum = 0.0;
        for l in logits.iter_mut() {
            *l = (*l - mx).exp();
            sum += *l;
        }
        for (o, l) in out.iter_mut().zip(logits) {
            o.1 = l / sum;
        }
    }

    /// Expands node `i` (the position is its own): its steps, or a result. Returns the value
    /// of its first visit, or None if the node has no legal continuation (dead).
    fn mexpand(&mut self, tree: &mut Vec<MNode>, i: usize, buf: &mut Vec<(MStep, f32)>) -> Option<[f32; 4]> {
        let a = tree[i].actor as usize;
        if self.p.over.is_some() || (!self.p.teams && !self.p.alive[a] && tree[i].start) {
            tree[i].state = M_END;
            return Some(self.mvalue());
        }
        self.mkids(a, buf);
        if buf.is_empty() {
            if !tree[i].start {
                tree[i].state = M_DEAD;
                return None;
            }
            buf.push((MStep::Stuck, 1.0));
        }
        if tree.len() + buf.len() > M_MAX_NODES {
            return Some(self.mvalue());
        }
        let base = tree.len() as u32;
        for &(st, pr) in buf.iter() {
            let (actor, start) = match st {
                MStep::Move(_) => (a as u8, false),
                _ => (0, true),
            };
            tree.push(MNode { step: st, prior: pr, n: 0, w: [0.0; 4], kids: 0, nkids: 0, actor, start, state: M_NEW });
        }
        tree[i].kids = base;
        tree[i].nkids = buf.len() as u32;
        tree[i].state = M_OPEN;
        Some(self.mvalue())
    }

    fn mselect(tree: &[MNode], i: usize) -> Option<usize> {
        let nd = &tree[i];
        let a = nd.actor as usize;
        let sq = (nd.n.max(1) as f32).sqrt();
        let pq = if nd.n > 0 { nd.w[a] / nd.n as f32 } else { 0.5 };
        let mut best = None;
        let mut bv = f32::MIN;
        for c in nd.kids as usize..(nd.kids + nd.nkids) as usize {
            let k = &tree[c];
            if k.state == M_DEAD {
                continue;
            }
            let q = if k.n > 0 { k.w[a] / k.n as f32 } else { pq - M_FPU };
            let u = q + M_CPUCT * k.prior * sq / (1.0 + k.n as f32);
            if u > bv {
                bv = u;
                best = Some(c);
            }
        }
        best
    }

    /// One playout: down the tree by PUCT (each chooser by its own value), a new node's
    /// evaluation, and the values backed up. Dead nodes (no legal way to finish the turn) are
    /// taken out with what they added to their ancestors.
    /// Returns the playout's depth in the tree (its steps from the root).
    fn miter(&mut self, tree: &mut Vec<MNode>, buf: &mut Vec<(MStep, f32)>) -> u64 {
        let mut path = vec![0usize];
        let mut us: Vec<Undo> = Vec::new();
        let mut cur = 0;
        let v = loop {
            match tree[cur].state {
                M_END => break Some(self.mvalue()),
                M_NEW => break self.mexpand(tree, cur, buf),
                _ => {}
            }
            match Self::mselect(tree, cur) {
                None => {
                    // Every step leads nowhere legal: at a turn's start the seat is stuck.
                    if tree[cur].start {
                        if tree.len() >= M_MAX_NODES {
                            break Some(self.mvalue());
                        }
                        let base = tree.len() as u32;
                        tree.push(MNode { step: MStep::Stuck, prior: 1.0, n: 0, w: [0.0; 4], kids: 0, nkids: 0, actor: 0, start: true, state: M_NEW });
                        tree[cur].kids = base;
                        tree[cur].nkids = 1;
                        continue;
                    }
                    tree[cur].state = M_DEAD;
                    break None;
                }
                Some(c) => {
                    let actor = tree[cur].actor as usize;
                    let st = tree[c].step;
                    us.push(self.mstep_apply(&st, actor));
                    if tree[c].start && tree[c].state == M_NEW {
                        tree[c].actor = if self.p.over.is_some() { actor as u8 } else { self.p.to_move() as u8 };
                    }
                    path.push(c);
                    cur = c;
                }
            }
        };
        self.nodes += 1;
        match v {
            _ if self.stopped => {}
            Some(v) => {
                for &i in &path {
                    let nd = &mut tree[i];
                    nd.n += 1;
                    for s in 0..4 {
                        nd.w[s] += v[s];
                    }
                }
            }
            None => {
                // Take the dead node's visits back out of its ancestors.
                let dead = *path.last().unwrap();
                let (dn, dw) = (tree[dead].n, tree[dead].w);
                for &i in &path[..path.len() - 1] {
                    let nd = &mut tree[i];
                    nd.n -= dn;
                    for s in 0..4 {
                        nd.w[s] -= dw[s];
                    }
                }
                if dead == 0 {
                    tree[0].state = M_DEAD;
                }
            }
        }
        self.p.undo_many(us);
        path.len() as u64 - 1
    }

    /// The tree's line from node `i`: the most visited living child each step.
    fn mline(tree: &[MNode], mut i: usize, max: usize) -> Vec<Step> {
        let mut line = Vec::new();
        while line.len() < max && tree[i].state == M_OPEN {
            let nd = &tree[i];
            let Some(c) = (nd.kids as usize..(nd.kids + nd.nkids) as usize).filter(|&c| tree[c].state != M_DEAD && tree[c].n > 0).max_by_key(|&c| tree[c].n) else { break };
            line.push(match tree[c].step {
                MStep::Move(m) => Step::Move(m),
                MStep::Submit => Step::Submit,
                MStep::Stuck => Step::Cheap,
            });
            i = c;
        }
        line
    }

    fn mscore(nd: &MNode, s: usize) -> i32 {
        let q = (nd.w[s] / nd.n.max(1) as f32).clamp(0.0005, 0.9995);
        let cp = (M_SCALE * (q / (1.0 - q)).ln()) as i32;
        cp.clamp(-MATE_BOUND + 1, MATE_BOUND - 1)
    }

    /// The root's best `multipv` steps (most visited first), each with its line and score.
    fn mlines(&self, tree: &[MNode], mover: usize, multipv: usize) -> Vec<(i32, Vec<Step>)> {
        let root = &tree[0];
        let mut kids: Vec<usize> = if root.state == M_OPEN { (root.kids as usize..(root.kids + root.nkids) as usize).filter(|&c| tree[c].state != M_DEAD && tree[c].n > 0).collect() } else { Vec::new() };
        kids.sort_by_key(|&c| std::cmp::Reverse(tree[c].n));
        let mut lines: Vec<(i32, Vec<Step>)> = Vec::new();
        for &c in kids.iter().take(multipv.max(1)) {
            let mut line = vec![match tree[c].step {
                MStep::Move(m) => Step::Move(m),
                MStep::Submit => Step::Submit,
                MStep::Stuck => Step::Cheap,
            }];
            line.extend(Self::mline(tree, c, 40));
            lines.push((Self::mscore(&tree[c], mover), line));
        }
        lines
    }

    /// Free-for-all at level 8: Monte Carlo tree search over steps (moves, submits, stuck
    /// seats), max^n style: every seat steers by its own value (PUCT, priors from captures and
    /// history), leaves valued by the static evaluation (a captures search at the leaves lost).
    /// Steps that lead nowhere legal are found dead and taken out with their visits.
    fn mcts(&mut self, lim: &Limits, info: &mut dyn FnMut(i32, u64, u64, &[(i32, Vec<String>)]), t0: Instant) -> Thought {
        let mover = self.root;
        self.understanding = 100;
        self.skill_tred = 0;
        self.nodes = 0;
        self.stopped = false;
        let deadline = lim.movetime.map(|d| t0 + d.mul_f64(0.92));
        self.deadline = deadline;
        let mut tree: Vec<MNode> = Vec::with_capacity(1 << 16);
        tree.push(MNode { step: MStep::Submit, prior: 1.0, n: 0, w: [0.0; 4], kids: 0, nkids: 0, actor: mover as u8, start: true, state: M_NEW });
        let mut buf = Vec::new();
        // The lines so far, every half second at first and then less often (an analysis shows them
        // while it runs).
        let mut next_info = Duration::from_millis(500);
        // The depth reported (as Lc0's, which the best line's length is not: it shrinks while the
        // visits spread out): the playouts' average depth in the tree since the last report, never
        // below the depth reported before.
        let (mut depth_sum, mut since) = (0u64, (0u64, 0u64));
        let mut depth = 1;
        let mut report_depth = |sum: u64, nodes: u64, depth: &mut i32| {
            let (s0, n0) = std::mem::replace(&mut since, (sum, nodes));
            if nodes > n0 {
                *depth = (*depth).max(((sum - s0) as f64 / (nodes - n0) as f64).round() as i32);
            }
            *depth
        };
        loop {
            depth_sum += self.miter(&mut tree, &mut buf);
            if tree[0].state == M_DEAD || tree[0].state == M_END {
                break;
            }
            if self.stopped || self.nodes & 7 == 0 {
                if super::search::VSTOP.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let now = Instant::now();
                if let Some(d) = deadline {
                    if now >= d {
                        break;
                    }
                }
                if now - t0 >= next_info {
                    next_info = (next_info * 2).min(next_info + Duration::from_secs(2));
                    let lines = self.mlines(&tree, mover, lim.multipv);
                    if !lines.is_empty() {
                        let text: Vec<(i32, Vec<String>)> = lines.iter().map(|(v, pv)| (*v, self.pv_text(pv))).collect();
                        info(report_depth(depth_sum, self.nodes, &mut depth).min(lim.depth.max(1)), self.nodes, t0.elapsed().as_millis() as u64, &text);
                    }
                }
            }
            if lim.nodes > 0 && self.nodes >= lim.nodes {
                break;
            }
            // A depth limit (an analysis's target depth) stops the search once the playouts reach
            // it on average, so the depth shown never passes the one asked for.
            if self.nodes & 4095 == 0 && report_depth(depth_sum, self.nodes, &mut depth) >= lim.depth {
                break;
            }
        }
        let mut best = Thought::default();
        let lines = self.mlines(&tree, mover, lim.multipv);
        report_depth(depth_sum, self.nodes, &mut depth);
        depth = depth.min(lim.depth.max(1));
        if let Some((v, _)) = lines.first() {
            best.score = *v;
            let text: Vec<(i32, Vec<String>)> = lines.iter().map(|(v, pv)| (*v, self.pv_text(pv))).collect();
            info(depth, self.nodes, t0.elapsed().as_millis() as u64, &text);
        }
        let best_pv = lines.first().map(|l| l.1.clone()).unwrap_or_default();
        best.depth = depth;
        best.pv = self.pv_text(&best_pv);
        best.turn = self.line_turn(&best_pv, mover);
        best.nodes = self.nodes;
        best.millis = t0.elapsed().as_millis() as u64;
        best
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
    let (alive, teams) = (p.alive, p.teams);
    let mut s = Search::new(p.clone(), mb);
    let mut last: Vec<Json> = Vec::new();
    let t = s.think(&lim, &mut |d, nodes, ms, lines| {
        let nps = if ms > 0 { nodes * 1000 / ms } else { 0 };
        let v = lines[0].0;
        let arr = lines.iter().map(|(v, pv)| obj![("score", (*v).clamp(-MATE, MATE)), ("mate", mate_json(*v, mover, alive, teams)), ("pv", pv_turns(pv))]).collect();
        last = arr;
        let o = obj![("depth", d), ("score", v), ("nodes", nodes as f64), ("nps", nps as f64), ("time", ms as f64), ("seat", mover as i32), ("lines", Json::Arr(last.clone()))];
        info(&format!("vinfo {}", o));
    });
    // The best line as played (a level below 8 may pick another), then the other lines of the last depth.
    let mut lines = vec![obj![("score", t.score.clamp(-MATE, MATE)), ("mate", mate_json(t.score, mover, alive, teams)), ("pv", pv_turns(&t.pv))]];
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

/// A won or lost game's score as #N: the winning side's turns to the king's capture, the
/// capturing turn included (Blue's bishop that leaves a king to be taken by Green next is #2: the
/// bishop, then Green; by Blue itself a round later, #3). The score counts the turns played
/// before the capture (`TURN` each); seats move in order from `mover`, skipping the dead. The
/// winners: the side to move's team (Teams) or itself (free-for-all) for a won score, the others
/// for a lost one. Signed for the side to move; null for any other score.
fn mate_json(v: i32, mover: usize, alive: [bool; 4], teams: bool) -> Json {
    if v.abs() < MATE_BOUND {
        return Json::Null;
    }
    let turns = (MATE - v.abs()) / TURN;
    let ours = |s: usize| if teams { TEAM[s] == TEAM[mover] } else { s == mover };
    let mut n = 0;
    let mut s = mover;
    for _ in 0..=turns {
        if ours(s) == (v > 0) {
            n += 1;
        }
        s = (1..=4).map(|k| (s + k) % 4).find(|&x| alive[x]).unwrap_or(s);
    }
    let n = n.max(1);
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
        let lim = Limits { params: Params::parse(&std::env::var("V4PARAMS").unwrap_or(DEFAULT_PARAMS.into())), depth: std::env::var("V4DEPTH").ok().and_then(|s| s.parse().ok()).unwrap_or(64), nodes: 0, movetime: Some(Duration::from_millis(mt)), level: 8, paranoid: para.contains(&mover), multipv: std::env::var("V4MULTIPV").ok().and_then(|s| s.parse().ok()).unwrap_or(1) };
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
        let mut text = Vec::new();
        for m in &t.turn {
            // (L)TV piece from-to, files a-n and ranks 1-14 as the site shows them.
            let sq = |s: u8| {
                let (x, y) = xy(s as usize);
                format!("{}{}", (b'a' + x as u8) as char, y + 1)
            };
            let c = p.line(m.fl).and_then(|l| l.boards.get((m.fv - l.start) as usize)).map_or(0, |b| b.sq[m.fs as usize]);
            text.push(format!("({}T{}){}{}{}", m.fl, m.fv, b" PNBRQK"[kind(c) as usize] as char, sq(m.fs), sq(m.ts)));
            std::mem::forget(p.apply(m));
        }
        if !p.can_submit(mover) {
            eprintln!("turn {turn}: seat {mover} played a turn that may not be submitted");
            break;
        }
        std::mem::forget(p.submit(mover));
        eprintln!("turn {turn} seat {mover}: {} depth {} score {} lines {} points {:?} alive {:?}", text.join(" "), t.depth, t.score, p.line_ids().count(), p.points, p.alive);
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

// ---------------------------------------------------------------------- eval-fit data (v4data)

/// Features per seat for `ktools v4data` (the eval fit): see `data_cli`.
/// (48..=50: active boards with the seat's king attacked by seat s+1..s+3, counted; 51/52: the
/// king's neighbours attacked by its partner / itself; 53: active boards with the king attacked and
/// no free neighbour; 54: active boards with its king.)
pub const NF: usize = 56;

/// Each seat's raw eval features at a turn start (timelines weighted as seat_terms with avg:
/// active 2, inactive 1, over the weights' sum).
pub fn seat_features(p: &Pos) -> [[f32; NF]; 4] {
    let mut f = [[0f32; NF]; 4];
    let mut wsum = 0f32;
    let mover = p.to_move();
    for l in p.lmin..=p.lmax {
        let Some(line) = p.line(l) else { continue };
        let active = p.is_active(l);
        let wt = if active { 2f32 } else { 1f32 };
        wsum += wt;
        if line.creator >= 0 {
            f[line.creator as usize][if active { 13 } else { 39 }] += 1.0;
        }
        let b = line.last();
        let owner = seat_of(line.end());
        if active {
            f[owner][38] += 1.0;
        }
        let mut g = [[0f32; NF]; 4];
        let att = attack_maps(b);
        let hits = |t: usize, i: usize| att[t][i >> 6] >> (i & 63) & 1 != 0;
        let mut pfile = [[0u8; 14]; 4];
        for i in 0..N {
            let c = b.sq[i];
            if c == 0 {
                continue;
            }
            let s = seat(c);
            let k = kind(c);
            let (x, y) = xy(i);
            if (1..=5).contains(&k) {
                g[s][k as usize - 1] += 1.0;
            }
            if k == P {
                let adv = match s {
                    0 => y,
                    1 => x,
                    2 => 13 - y,
                    _ => 13 - x,
                } - 1;
                g[s][5] += adv.max(0) as f32;
            } else if k == NK || k == B {
                g[s][6] += (12 - ((2 * x - 13).abs() + (2 * y - 13).abs()) / 2) as f32;
            }
            // Forward/sideways coordinates of the seat: rank (from its back rank), file.
            let (rank, file) = match s {
                0 => (y, x),
                1 => (x, y),
                2 => (13 - y, x),
                _ => (13 - x, y),
            };
            if k == K {
                g[s][30] += rank as f32;
                continue;
            }
            g[s][45] += VAL[k as usize] as f32 / 100.0;
            if k != P {
                if moved(c) {
                    g[s][25] += 1.0;
                }
                if (4..=9).contains(&x) && (4..=9).contains(&y) {
                    g[s][26] += 1.0;
                }
            } else {
                if rank >= 6 {
                    g[s][29] += 1.0;
                }
                pfile[s][file as usize] += 1;
            }
            // Hanging: attacked by a living opponent, guarded by nothing of its side.
            let mut guard = hits(s, i);
            for t in 0..4 {
                if t != s && p.partners(s, t) {
                    guard |= hits(t, i);
                }
            }
            if guard {
                continue;
            }
            let v = VAL[k as usize] as f32 / 100.0;
            // Who of the attackers moves on this board before s does (from the board's owner on).
            let mut first: Option<usize> = None;
            let mut any = false;
            for o in 0..4 {
                let t = (owner + o) % 4;
                if t == s {
                    if first.is_none() {
                        first = Some(99);
                    }
                    continue;
                }
                if !p.alive[t] || p.partners(s, t) || !hits(t, i) {
                    continue;
                }
                any = true;
                if first.is_none() {
                    first = Some(o);
                }
                // Threat credit: the first attacker in order.
                if first == Some(o) {
                    g[t][12] += v;
                }
            }
            if any && active {
                match first {
                    Some(0) => g[s][20] += v,
                    Some(99) => g[s][22] += v,
                    _ => g[s][21] += v,
                }
            }
        }
        for s in 0..4 {
            let mut n = 0u32;
            for w in 0..4 {
                n += att[s][w].count_ones();
            }
            g[s][16] = n as f32 / 10.0;
            // Mobility: attacked squares not holding own pieces.
            let mut m = 0u32;
            for i in 0..N {
                if hits(s, i) && (b.sq[i] == 0 || seat(b.sq[i]) != s) {
                    m += 1;
                }
            }
            g[s][24] = m as f32 / 10.0;
            for fl in 0..14 {
                let n = pfile[s][fl];
                if n > 1 {
                    g[s][27] += (n - 1) as f32;
                }
                if n > 0 && (fl == 0 || pfile[s][fl - 1] == 0) && (fl == 13 || pfile[s][fl + 1] == 0) {
                    g[s][28] += n as f32;
                }
            }
            let ks = b.kings[s];
            if ks >= MANY_KINGS {
                continue;
            }
            let (kx, ky) = xy(ks as usize);
            let mut cover = 0;
            let mut enemies = 0;
            let mut colors = 0u8;
            let mut zcol = 0u8;
            let mut zn = 0;
            let mut esc = 0;
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if !on_xy(kx + dx, ky + dy) {
                        continue;
                    }
                    let j = idx(kx + dx, ky + dy);
                    if dx.abs() <= 1 && dy.abs() <= 1 {
                        let mut hit = false;
                        for t in 0..4 {
                            if t != s && !p.partners(s, t) && p.alive[t] && hits(t, j) {
                                zcol |= 1 << t;
                                zn += 1;
                                hit = true;
                            }
                        }
                        let q = b.sq[j];
                        if (dx != 0 || dy != 0) && !hit && (q == 0 || (seat(q) != s && !p.partners(s, seat(q)))) {
                            g[s][43] += 1.0;
                            esc += 1;
                        }
                        if dx != 0 || dy != 0 {
                            // The zone held by the partner's attacks / the seat's own.
                            if (0..4).any(|t| t != s && p.partners(s, t) && p.alive[t] && hits(t, j)) {
                                g[s][51] += 1.0;
                            }
                            if hits(s, j) {
                                g[s][52] += 1.0;
                            }
                        }
                    }
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let q = b.sq[j];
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
            let nc = colors.count_ones() as f32;
            g[s][7] = cover.min(4) as f32;
            g[s][8] = enemies as f32;
            g[s][9] = nc * nc;
            g[s][10] = nc;
            g[s][17] = zcol.count_ones() as f32;
            g[s][18] = zn as f32;
            let ki = ks as usize;
            g[s][19] = (0..4).any(|t| t != s && !p.partners(s, t) && p.alive[t] && hits(t, ki)) as i32 as f32;
            // By turn order after s: the zone / the king's square attacked by seat s+k.
            for kk in 1..4 {
                let t = (s + kk) % 4;
                if p.partners(s, t) || !p.alive[t] {
                    continue;
                }
                if (zcol >> t) & 1 != 0 {
                    g[s][30 + kk] += 1.0;
                }
                if hits(t, ki) {
                    g[s][33 + kk] += 1.0;
                    if active {
                        f[s][42] += 1.0;
                        f[s][47 + kk] += 1.0;
                    }
                }
            }
            if active {
                f[s][54] += 1.0;
                if g[s][19] > 0.0 && esc == 0 {
                    f[s][53] += 1.0;
                }
            }
            // Attack weight: opponents' pieces within 2 of the king (pawns 1, minors 2, rook 3, queen 5).
            for dy in -2..=2 {
                for dx in -2..=2 {
                    if on_xy(kx + dx, ky + dy) {
                        let q = b.sq[idx(kx + dx, ky + dy)];
                        if q != 0 && seat(q) != s && !p.partners(s, seat(q)) && p.alive[seat(q)] {
                            g[s][44] += [0., 1., 2., 2., 3., 5., 1.][kind(q) as usize];
                        }
                    }
                }
            }
        }
        for s in 0..4 {
            for j in 0..NF {
                if !matches!(j, 13 | 38 | 39 | 42 | 48..=50 | 53 | 54) {
                    f[s][j] += g[s][j] * wt;
                }
            }
        }
    }
    for s in 0..4 {
        for j in 0..NF {
            if !matches!(j, 13 | 38 | 39 | 42 | 48..=50 | 53 | 54) {
                f[s][j] /= wsum.max(1.0);
            }
        }
        f[s][14] = p.points[s] as f32;
        f[s][15] = p.alive[s] as i32 as f32;
        // Turn order: 0 the mover, 1 the next, ...
        f[s][23] = ((s + 4 - mover) % 4) as f32;
    }
    f
}

/// `ktools v4data <ffa|teams> <games> <nodes> <seed> <out.bin> [threads] [max turns] [max ms a turn]`: self-play games of
/// Kairos (default parameters, `nodes` +-25% a turn, 4 to 9 random seat turns first, 160 turns
/// at most by default); at each later turn start one record of float32: game, turn, mover, active
/// timelines, the seats' features (4 x NF, seat_features), then the outcome: each seat's
/// placement points (3/2/1/0; Teams 1/0.5/0 for its team), final points, game length.
pub fn data_cli(args: &[String]) {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    let teams = args[0] == "teams";
    let games: usize = args[1].parse().expect("games");
    let nodes: u64 = args[2].parse().expect("nodes");
    let seed: u64 = args[3].parse().expect("seed");
    let out = Mutex::new(std::io::BufWriter::new(std::fs::File::create(&args[4]).expect("out")));
    let threads: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(8);
    let max_turns: usize = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(160);
    let max_ms: u64 = args.get(7).and_then(|s| s.parse().ok()).unwrap_or(5000);
    let next = AtomicUsize::new(0);
    let recs = AtomicUsize::new(0);
    let t0 = Instant::now();
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let g = next.fetch_add(1, Ordering::SeqCst);
                if g >= games {
                    break;
                }
                let mut rng = (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (g as u64 + 1).wrapping_mul(104_729)) | 1;
                let mut rnd = |n: usize| {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    (rng % n.max(1) as u64) as usize
                };
                let mut p = Pos::start(teams);
                let open = 4 + rnd(6);
                let mut rows: Vec<Vec<f32>> = Vec::new();
                let mut turns = 0;
                while p.over.is_none() && turns < max_turns && p.lmax - p.lmin < 2 * LOFF - 40 {
                    let mover = p.to_move();
                    let turn = if turns < open {
                        let mut order = |_: &Pos, ms: &mut Vec<Move>| {
                            for i in (1..ms.len()).rev() {
                                ms.swap(i, rnd(i + 1));
                            }
                        };
                        p.legal_path(mover, 3000, &mut order).unwrap_or_default()
                    } else {
                        let f = seat_features(&p);
                        let mut row = vec![g as f32, turns as f32, mover as f32, p.line_ids().filter(|&l| p.is_active(l)).count() as f32];
                        for s in 0..4 {
                            row.extend_from_slice(&f[s]);
                        }
                        rows.push(row);
                        let n = nodes * (75 + rnd(51) as u64) / 100;
                        let mut s = Search::new(p.clone(), 8);
                        let lim = Limits { params: Params::parse(DEFAULT_PARAMS), depth: 64, nodes: n, movetime: Some(Duration::from_millis(max_ms)), level: 8, paranoid: false, multipv: 1 };
                        s.think(&lim, &mut |_, _, _, _| {}).turn
                    };
                    if turn.is_empty() {
                        std::mem::forget(p.stuck(mover));
                    } else {
                        for m in &turn {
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
                let mut res = [0f32; 4];
                if teams {
                    for s in 0..4 {
                        res[s] = match p.over {
                            Some(o) if !o.draw => (o.winners >> s & 1) as f32,
                            _ => 0.5,
                        };
                    }
                } else {
                    for (place, &s) in p.ranking().iter().enumerate() {
                        res[s] = (3 - place) as f32;
                    }
                }
                let mut buf = Vec::new();
                for r in &rows {
                    for v in r.iter().chain(res.iter()).chain(p.points.iter().map(|&x| x as f32).collect::<Vec<_>>().iter()).chain([turns as f32].iter()) {
                        buf.extend_from_slice(&v.to_le_bytes());
                    }
                }
                recs.fetch_add(rows.len(), Ordering::SeqCst);
                let mut o = out.lock().unwrap();
                let _ = o.write_all(&buf);
                let _ = o.flush();
                if g % 20 == 0 {
                    eprintln!("game {g}: {turns} turns, points {:?} alive {:?} over {:?}, {} records, {:.0} s", p.points, p.alive, p.over, recs.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
                }
            });
        }
    });
    eprintln!("v4data: {} records in {:.0} s", recs.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
}

/// Whole-board records: `vdata four <games> <nodes> <seed> <dir> <threads> <max seconds>` (even seeds Teams, odd free-for-all).
pub fn board_data_cli(args: &[String]) {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    let games: usize = args[1].parse().expect("games");
    let nodes: u64 = args[2].parse().expect("nodes");
    let seed: u64 = args[3].parse().expect("seed");
    let teams = seed % 2 == 0;
    let _ = std::fs::create_dir_all(&args[4]);
    let out = Mutex::new(std::io::BufWriter::new(std::fs::File::create(format!("{}/vdata_{}_{seed}.bin", args[4], if teams { "teams" } else { "ffa" })).expect("out")));
    let threads: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(8);
    let max_s: u64 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);
    let max_turns: usize = 160;
    let max_ms: u64 = 400;
    let next = AtomicUsize::new(0);
    let recs = AtomicUsize::new(0);
    let t0 = Instant::now();
    // One position's record: [boards, teams, mover, alive, points 4 x u16, terms 4 x i32, score i32, results 4, turn u16, 0 0, game u32], boards.
    let record = |p: &Pos, mover: usize, turns: usize, g: usize| -> Vec<u8> {
        let sr = Search::new(p.clone(), 1);
        let st = sr.seat_terms();
        // [boards, teams, mover, alive, points 4 x u16, terms 4 x i32, score i32, turn u16, results 4, final points.., game u32]
        let mut row = vec![0u8, teams as u8, mover as u8, (0..4).fold(0, |m, s| m | (p.alive[s] as u8) << s)];
        for s in 0..4 {
            row.extend_from_slice(&(p.points[s].clamp(0, 65535) as u16).to_le_bytes());
        }
        for s in 0..4 {
            row.extend_from_slice(&st[s].to_le_bytes());
        }
        row.extend_from_slice(&[0; 4]);
        row.extend_from_slice(&[0; 4]);
        row.extend_from_slice(&(turns as u16).to_le_bytes());
        row.extend_from_slice(&[0; 2]);
        row.extend_from_slice(&(g as u32).to_le_bytes());
        for l in p.lmin..=p.lmax {
            let Some(line) = p.line(l) else { continue };
            row[0] += 1;
            row.push(seat_of(line.end()) as u8 | (p.is_active(l) as u8) << 2);
            row.extend_from_slice(&line.last().sq[..N]);
        }
        row
    };
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                if max_s > 0 && t0.elapsed().as_secs() >= max_s {
                    break;
                }
                let g = next.fetch_add(1, Ordering::SeqCst);
                if g >= games {
                    break;
                }
                let mut rng = (seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (g as u64 + 1).wrapping_mul(104_729)) | 1;
                let mut rnd = |n: usize| {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    (rng % n.max(1) as u64) as usize
                };
                let mut p = Pos::start(teams);
                let open = 4 + rnd(6);
                let mut rows: Vec<Vec<u8>> = Vec::new();
                let mut turns = 0;
                let mut last = (0usize, 0i32);
                while p.over.is_none() && turns < max_turns && p.lmax - p.lmin < 12 {
                    let mover = p.to_move();
                    let turn = if turns < open {
                        let mut order = |_: &Pos, ms: &mut Vec<Move>| {
                            for i in (1..ms.len()).rev() {
                                ms.swap(i, rnd(i + 1));
                            }
                        };
                        p.legal_path(mover, 3000, &mut order).unwrap_or_default()
                    } else {
                        rows.push(record(&p, mover, turns, g));
                        let n = nodes * (75 + rnd(51) as u64) / 100;
                        let mut s = Search::new(p.clone(), 8);
                        let lim = Limits { params: Params::parse(DEFAULT_PARAMS), depth: 64, nodes: n, movetime: Some(Duration::from_millis(max_ms)), level: 8, paranoid: false, multipv: 1 };
                        let t = s.think(&lim, &mut |_, _, _, _| {});
                        rows.last_mut().unwrap()[28..32].copy_from_slice(&t.score.to_le_bytes());
                        last = (mover, t.score);
                        // The same position after a random turn, scored by a search of its own (no result: 255).
                        let mut q = p.clone();
                        let mut order = |_: &Pos, ms: &mut Vec<Move>| {
                            for i in (1..ms.len()).rev() {
                                ms.swap(i, rnd(i + 1));
                            }
                        };
                        if let Some(path) = q.legal_path(mover, 3000, &mut order) {
                            for m in &path {
                                std::mem::forget(q.apply(m));
                            }
                            if q.over.is_none() && q.can_submit(mover) {
                                std::mem::forget(q.submit(mover));
                                if q.over.is_none() {
                                    let mv = q.to_move();
                                    let mut row = record(&q, mv, turns + 1, g);
                                    let mut s = Search::new(q.clone(), 8);
                                    row[28..32].copy_from_slice(&s.think(&lim, &mut |_, _, _, _| {}).score.to_le_bytes());
                                    row[32..36].fill(255);
                                    rows.push(row);
                                }
                            }
                        }
                        t.turn
                    };
                    if turn.is_empty() {
                        std::mem::forget(p.stuck(mover));
                    } else {
                        for m in &turn {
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
                let mut res = [0f32; 4];
                if teams {
                    for s in 0..4 {
                        res[s] = match p.over {
                            Some(o) if !o.draw => (o.winners >> s & 1) as f32,
                            None if last.1.abs() >= 400 => ((TEAM[s] == TEAM[last.0]) == (last.1 > 0)) as i32 as f32,
                            _ => 0.5,
                        };
                    }
                } else {
                    for (place, &s) in p.ranking().iter().enumerate() {
                        res[s] = (3 - place) as f32;
                    }
                }
                let mut buf = Vec::new();
                for r in &mut rows {
                    for q in 0..if r[32] == 255 { 0 } else { 4 } {
                        r[32 + q] = (res[q] * if teams { 2.0 } else { 1.0 }) as u8;
                    }
                    buf.extend_from_slice(r);
                }
                recs.fetch_add(rows.len(), Ordering::SeqCst);
                let mut o = out.lock().unwrap();
                let _ = o.write_all(&buf);
                let _ = o.flush();
                if g % 200 == 0 {
                    eprintln!("game {g}: {turns} turns, points {:?} alive {:?} over {:?}, {} records, {:.0} s", p.points, p.alive, p.over, recs.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
                }
            });
        }
    });
    eprintln!("vdata four: {} records in {:.0} s", recs.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
}
