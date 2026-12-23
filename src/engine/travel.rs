//! Which travels give check, as inputs of the network: counted for all pieces of a kind at once,
//! without making a move. Turns are half-turns `2t + c`.

use super::nnue::{jumps, Four, Targets, Walk, DIAGONAL, STRAIGHT};
use crate::core::{bitboard::*, board::Board, state::State};

/// Per side (the side to move, the other): the pieces that check when both sides pass, the
/// travels to a latest board and to a past one whose piece then checks a royal of another board,
/// the travels to past boards that leave another check on the new timeline, and those boards.
/// The other side's are those after a pass.
pub const NT: usize = 2 * 5;
/// Fewer active timelines have none of this.
pub const MIN_LINES: i32 = 3;

/// The kinds counted apart: queen, bishop, knight, rook (in the order of `Zones`).
type Kinds = [Bitboard; 4];

#[inline]
fn kinds(b: &Board, c: bool) -> Kinds {
    let (r, bi, on) = (b.lrook(), b.lbishop(), b.friendly(c) & !b.wall());
    [r & bi & on, bi & !r & on, b.lknight() & on, r & !bi & on]
}

#[inline]
fn any(k: &Kinds, zone: &Kinds) -> bool {
    k.iter().zip(zone).any(|(k, z)| k & z != 0)
}

/// A timeline as the side `c` finds it, the other having passed where it is that side's turn.
struct Line<'a> {
    start: i32,
    /// The last board's half-turn: as it is, for `c` to play from, and once both have passed.
    real: i32,
    now: i32,
    passed: i32,
    boards: &'a [Board],
}

impl Line<'_> {
    /// The board at half-turn `v`, at most `end`.
    #[inline]
    fn at(&self, v: i32, end: i32) -> Option<&Board> {
        if v < self.start || v > end { None } else { Some(&self.boards[(v.min(self.real) - self.start) as usize]) }
    }
}

struct View<'a> {
    lines: Vec<Line<'a>>,
    seen: Vec<Landing>,
    c: bool,
}

/// What a travel to a board leads to.
struct Landing {
    line: i32,
    v: i32,
    latest: bool,
    /// Where a piece of each kind checks from.
    zone: Kinds,
    /// Another piece checks.
    more: bool,
}

impl View<'_> {
    #[inline]
    fn board(&self, l: i32, v: i32, end: impl Fn(&Line) -> i32) -> Option<&Board> {
        let line = self.lines.get(l as usize)?;
        line.at(v, end(line))
    }

    /// Where a piece of `c` on timeline `l` at half-turn `v` checks royals of other boards from, by
    /// kind, the timelines ending at `end`.
    fn zone(&self, l: i32, v: i32, end: impl Fn(&Line) -> i32 + Copy) -> Kinds {
        let e = !self.c as usize;
        let see = |dl: i32, dv: i32| self.board(l + dl, v + dv, end).map(Targets::of);
        let (mut rook, mut bishop, mut knight) = (0, 0, 0);
        let (mut straight, mut turned, mut diagonal, mut jump) = (Four::all(0), Four::all(0), Four::all(0), Four::all(0));
        for (dl, dv) in [(0, -2), (-1, 0), (1, 0), (-1, -2), (-1, 2), (1, -2), (1, 2)] {
            let mut t = [Targets::NONE; 7];
            let (mut n, mut royals) = (0, 0);
            while n < 7 {
                let Some(x) = see(dl * (n as i32 + 1), dv * (n as i32 + 1)) else { break };
                royals |= x.royals[e];
                t[n] = x;
                n += 1;
            }
            if royals == 0 {
                continue;
            }
            let x = t[..n].iter().rev().fold(Walk::none(), |w, t| w.over(t, e));
            diagonal = diagonal.or(x.diagonal);
            if dl != 0 && dv != 0 {
                bishop |= x.still;
                turned = turned.or(x.straight);
            } else {
                rook |= x.still;
                straight = straight.or(x.straight);
                jump = jump.or(jumps([&t[0], &t[1]], e));
            }
        }
        for (dl, dv) in LEAPS {
            knight |= see(dl, dv).map_or(0, |t| t.royals[e]);
        }
        bishop |= straight.union();
        [rook | bishop | turned.or(diagonal).union(), bishop, knight | jump.union(), rook]
    }

    /// Whether a piece of `c` checks a royal on `b`, put on the missing timeline `l` at half-turn `v`.
    fn attacked(&self, b: &Board, l: i32, v: i32, end: impl Fn(&Line) -> i32 + Copy) -> bool {
        let (e, own) = (!self.c as usize, Targets::of(b));
        if own.royals[e] == 0 {
            return false;
        }
        for (i, line) in self.lines.iter().enumerate() {
            let (dl, at) = (i as i32 - l, end(line));
            let (far, dv) = (dl.abs(), at - v);
            if dl == 0 || line.start > line.real || (at & 1 != 0) != self.c {
                continue;
            }
            let from = kinds(line.at(at, at).unwrap(), self.c);
            if far == 1 && dv.abs() == 4 || far == 2 && dv.abs() == 2 {
                if from[2] & own.royals[e] != 0 {
                    return true;
                }
            } else if dv == 0 || dv.abs() == 2 * far {
                // From the royal's board towards the piece's.
                let mut w = Walk::none().over(&own, e);
                for k in 1..far {
                    let t = self.board(l + dl.signum() * k, v + dv / far * k, end).map_or(Targets::NONE, Targets::of);
                    w = w.over(&t, e);
                }
                let (flat, moved) = (dv == 0, w.straight.union());
                let zone = [w.still | moved | w.diagonal.union(), if flat { moved } else { w.still }, 0, if flat { w.still } else { 0 }];
                let jump = match far {
                    1 if flat => jumps([&own, &Targets::NONE], e).union(),
                    2 if flat => jumps([&Targets::NONE, &own], e).union(),
                    _ => 0,
                };
                if any(&from, &zone) || from[2] & jump != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn count(&mut self, present: i32, new: Option<i32>, other: bool, out: &mut [i32]) {
        let mut seen = std::mem::take(&mut self.seen);
        seen.clear();
        let base = |l: &Line| l.now;
        let passed = |l: &Line| l.passed;
        // The latest boards first: what stands there checks as it is.
        for (i, line) in self.lines.iter().enumerate() {
            if line.start > line.real || (line.passed & 1 != 0) != self.c {
                continue;
            }
            let zone = self.zone(i as i32, line.passed, passed);
            let b = line.at(line.passed, line.passed).unwrap();
            out[0] += kinds(b, self.c).iter().zip(&zone).map(|(k, z)| (k & z).count_ones() as i32).sum::<i32>();
            out[0] += has_physical_check(b, !self.c) as i32;
            if line.passed != line.now + 1 {
                // (Ahead of the present the other side need not answer there.)
                let zone = if line.passed == line.now { [0; 4] } else { zone };
                seen.push(Landing { line: i as i32, v: line.now, latest: true, zone, more: false });
            }
        }
        let already = other && out[0] > 0;
        let mut land = |l: i32, v: i32, there: &Board, to: Kinds, rest: Bitboard| {
            if to.iter().fold(rest, |a, b| a | b) == 0 {
                return;
            }
            let i = match seen.iter().position(|x| x.line == l && x.v == v) {
                Some(i) => i,
                None => {
                    if self.lines[l as usize].now == v {
                        return;
                    }
                    let Some(new) = new else { return };
                    // Before the present, the other timelines stay as they are.
                    let back = v < present;
                    let end = |l: &Line| if back { l.now } else { l.passed };
                    let zone = self.zone(new, v + 2, end);
                    let more = back && already || any(&kinds(there, self.c), &zone) || self.attacked(there, new, v + 2, end);
                    out[4] += more as i32;
                    seen.push(Landing { line: l, v, latest: false, zone, more });
                    seen.len() - 1
                }
            };
            let x = &seen[i];
            out[1 + !x.latest as usize] += to.iter().zip(&x.zone).map(|(t, z)| (t & z).count_ones() as i32).sum::<i32>();
            if x.more {
                out[3] += to.iter().fold(rest.count_ones() as i32, |a, t| a + t.count_ones() as i32);
            }
        };
        for (i, line) in self.lines.iter().enumerate() {
            if line.start > line.real || (line.now & 1 != 0) != self.c {
                continue;
            }
            let (l, v) = (i as i32, line.now);
            let b = line.at(v, v).unwrap();
            let [queen, bishop, knight, rook] = kinds(b, self.c);
            let king = b.lking() & b.friendly(self.c) & !b.wall();
            for (dl, dv) in [(0, -2), (-1, 0), (1, 0), (-1, -2), (-1, 2), (1, -2), (1, 2)] {
                let flat = dl == 0 || dv == 0;
                let (mut qs, mut others) = (queen, if flat { rook } else { bishop });
                let (mut qr, mut qb, mut br) = (Four::all(queen), Four::all(queen), Four::all(if flat { bishop } else { 0 }));
                for k in 1..8 {
                    let Some(to) = self.board(l + dl * k, v + dv * k, base) else { break };
                    let (free, own) = (!to.occupied(), to.friendly(self.c));
                    (qr, qb, br) = (qr.step(&STRAIGHT), qb.step(&DIAGONAL), br.step(&STRAIGHT));
                    let straight = br.union();
                    let q = (qs | qr.or(qb).union()) & !own;
                    let mut near = [q, if flat { straight } else { others } & !own, 0, if flat { others & !own } else { 0 }];
                    if flat && k == 1 {
                        near[2] = Four::all(knight).step(&STRAIGHT).step(&STRAIGHT).union() & !own;
                    } else if flat && k == 2 {
                        near[2] = Four::all(knight).step(&STRAIGHT).union() & !own;
                    }
                    let kings = if k == 1 { king_spread(king) & !own } else { 0 };
                    land(l + dl * k, v + dv * k, to, near, kings);
                    qs &= free;
                    others &= free;
                    let block = Four::all(!free);
                    (qr, qb, br) = (qr.less(block), qb.less(block), br.less(block));
                    if (k > 1 || !flat || knight == 0) && qs | others | qr.or(qb).or(br).union() == 0 {
                        break;
                    }
                }
            }
            for (dl, dv) in LEAPS {
                if let Some(to) = self.board(l + dl, v + dv, base) {
                    land(l + dl, v + dv, to, [0, 0, knight & !to.friendly(self.c), 0], 0);
                }
            }
        }
        self.seen = seen;
    }
}

/// A knight's leaps that stay on their square.
const LEAPS: [(i32, i32); 8] = [(1, 4), (2, 2), (1, -4), (-2, 2), (-1, 4), (2, -2), (-1, -4), (-2, -2)];

#[inline]
fn king_spread(r: Bitboard) -> Bitboard {
    let h = r | shift_east(r) | shift_west(r);
    h | shift_north(h) | shift_south(h)
}

use crate::core::hypercuboid::has_physical_check;

/// The inputs `NT` of `s`.
pub fn travel_checks(s: &State) -> [i32; NT] {
    let mut out = [0; NT];
    let (amin, amax) = s.get_active_range();
    if amax - amin + 1 < MIN_LINES {
        return out;
    }
    let (t, stm) = s.get_present();
    let present = 2 * t + stm as i32;
    let (lo, hi) = s.get_lines_range();
    // Room for a new timeline at either end.
    let lines = (lo - 1..=hi + 1)
        .map(|l| {
            if l < lo || l > hi {
                return Line { start: i32::MAX, real: i32::MIN, now: i32::MIN, passed: i32::MIN, boards: &[] };
            }
            let line = s.multiverse().timeline(l);
            Line { start: line.start, real: line.end(), now: 0, passed: 0, boards: &line.boards }
        })
        .collect();
    let mut view = View { lines, seen: Vec::with_capacity(32), c: stm };
    for k in 0..2 {
        view.c = stm ^ (k == 1);
        for (l, line) in (lo - 1..).zip(&mut view.lines).filter(|(_, line)| line.start <= line.real) {
            let active = (amin..=amax).contains(&l);
            line.now = line.real + (k == 1 && active && line.real == present) as i32;
            line.passed = if active && line.now <= present + k + 1 { present + k + 2 } else { line.now };
        }
        let new = if view.c { lo - 1 } else { hi + 1 };
        let active = new.abs() <= if new > 0 { -lo } else { hi } + 1;
        view.count(present + k, active.then_some(new - lo + 1), k == 1, &mut out[k as usize * NT / 2..][..NT / 2]);
    }
    out
}
