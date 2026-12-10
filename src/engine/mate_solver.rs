//! Forced checkmates by checks, by depth-first proof-number search (df-pn): the attacker plays
//! only actions that give check, the defender answers, and every line ends in a position the
//! exact escape search finds mated. Proof numbers send the search to where the defender has
//! the fewest answers.
//!
//! In 5D an action is a check (or an evasion) plus moves on every other board the side to move
//! must play, so both sides have thousands of actions that differ only in those other moves. By
//! default an action counts by its critical part (see `critical_attack`, `critical_defence`):
//! the first action of each part in the search's order stands for all of them, and the defender
//! only plays on boards it must play. That makes a mate found a strong hint, not a proof.
//! `exact` instead enumerates every legal defence (a defending node with more than `AND_CAP`
//! is given up), so a mate it finds is proven; checks the attacker does not try only make either
//! mode miss mates.

use super::*;
use crate::core::check_position::CheckPosition;
use std::collections::{HashMap, HashSet};

/// Most actions a defending node expands to; a node with more is given up.
const AND_CAP: usize = 2048;
/// Most distinct checks an attacking node expands to.
const OR_CAP: usize = 64;
/// Most actions a node takes from its cursor while looking for distinct critical parts.
const RAW_CAP: usize = 16384;
/// Moves kept on each board a check does not touch, when the defender's actions are listed.
const FILLER_MOVES: usize = 2;
/// Hypercuboids one mate test's escape search may take.
const MATE_TEST_STEPS: u32 = 4096;
/// Proof and disproof numbers this large are infinite.
const INF: u32 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Solved {
    /// The attacker mates within the moves asked (a proof only when exact).
    Mate,
    /// None within the moves asked among the checks tried (never a proof that none exists).
    NotFound,
    /// Out of budget.
    Unknown,
}

#[derive(Default, Clone, Debug)]
pub struct SolverStats {
    /// Nodes expanded.
    pub nodes: u64,
    /// Defending nodes given up for having more than `AND_CAP` actions.
    pub and_capped: u64,
    /// Attacking nodes that stopped at `OR_CAP` checks or `RAW_CAP` actions.
    pub or_capped: u64,
    /// Mate tests whose escape search ran out.
    pub unknown_tests: u64,
}

/// A node of the search: its proof and disproof numbers and, once expanded, its children
/// (action, child position's hash).
struct Node {
    pn: u32,
    dn: u32,
    children: Option<Vec<(MoveSeq, u64)>>,
}

/// Nodes by (position hash, attacker moves left).
type Table = HashMap<(u64, u32), Node>;

struct Solver {
    table: Table,
    stats: SolverStats,
    max_nodes: u64,
    deadline: Option<Instant>,
    exact: bool,
}

impl Solver {
    fn over(&self) -> bool {
        self.stats.nodes >= self.max_nodes || self.deadline.is_some_and(|d| Instant::now() >= d) || interrupted()
    }

    /// (pn, dn) of a node, (1, 1) when never seen.
    fn get(&self, key: (u64, u32)) -> (u32, u32) {
        self.table.get(&key).map_or((1, 1), |n| (n.pn, n.dn))
    }

    fn set_terminal(&mut self, key: (u64, u32), proven: bool) {
        let (pn, dn) = if proven { (0, INF) } else { (INF, 0) };
        let n = self.table.entry(key).or_insert(Node { pn, dn, children: None });
        (n.pn, n.dn) = (pn, dn);
    }
}

/// The lines of the checks on the side to move in `s`: the checked royals' and the checking
/// pieces'.
fn check_lines(s: &State) -> (Vec<i32>, Vec<i32>) {
    let stm = s.get_present().1;
    let (mut royal, mut checker) = (Vec::new(), Vec::new());
    for m in CheckPosition::for_phantom(s).checks(!stm, true) {
        if !royal.contains(&m.to.l()) {
            royal.push(m.to.l());
        }
        if !checker.contains(&m.from.l()) {
            checker.push(m.from.l());
        }
    }
    (royal, checker)
}

/// The critical part of the check `act` (`captures`: which of its moves capture), with the
/// check's lines `royal` and `checker`: its captures and its moves from or onto those lines.
fn critical_attack(act: &MoveSeq, captures: &[bool], royal: &[i32], checker: &[i32]) -> Vec<FullMove> {
    let on = |l: i32| royal.contains(&l) || checker.contains(&l);
    act.iter().zip(captures).filter(|(m, c)| **c || on(m.from.l()) || on(m.to.l())).map(|(m, _)| *m).collect()
}

/// The critical part of the defence `act` (in `s`, before it is made) against checks on the
/// lines `royal` from the lines `checker`: its moves on a royal's line, onto a checker's line,
/// and its captures or travels from a checker's line (the rest of the action does not touch the
/// check).
fn critical_defence(s: &State, act: &MoveSeq, royal: &[i32], checker: &[i32]) -> Vec<FullMove> {
    act.iter()
        .filter(|m| {
            royal.contains(&m.from.l()) || royal.contains(&m.to.l()) || checker.contains(&m.to.l())
                || (checker.contains(&m.from.l()) && (m.from.tl() != m.to.tl() || mover_victim(s, m).1 != NO_PIECE))
        })
        .copied()
        .collect()
}

impl AlphaBeta {
    /// A checkmate the side to move forces within `moves` of its actions, each giving check,
    /// searched within `max_nodes` expanded nodes and `max_ms`. Returns the result and, for a
    /// mate, its first action.
    pub fn solve_mate(&mut self, s: &State, moves: u32, max_nodes: u64, max_ms: Option<u64>, exact: bool) -> (Solved, Option<MoveSeq>, SolverStats) {
        let deadline = max_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
        let sv = self.run_solver(s, moves, max_nodes, deadline, exact);
        let key = (s.hash(), moves);
        let (pn, dn) = sv.get(key);
        let r = if pn == 0 {
            Solved::Mate
        } else if dn == 0 {
            Solved::NotFound
        } else {
            Solved::Unknown
        };
        let first = (r == Solved::Mate)
            .then(|| sv.table.get(&key).and_then(|n| n.children.as_ref()).and_then(|c| c.iter().find(|ch| sv.get((ch.1, moves - 1)).0 == 0)).map(|ch| ch.0.clone()))
            .flatten();
        (r, first, sv.stats)
    }

    /// `solve_mate` (in the default mode, until interrupted, `max_nodes` or `deadline`), with the attacker's
    /// action at every attacking node of the mate's tree: (position hash, action), each one
    /// for the search to try first there.
    pub(super) fn solve_mate_hints(&mut self, s: &State, moves: u32, max_nodes: u64, deadline: Option<Instant>) -> (Solved, Vec<(u64, MoveSeq)>) {
        let sv = self.run_solver(s, moves, max_nodes, deadline, false);
        let key = (s.hash(), moves);
        if sv.get(key).0 != 0 {
            return (Solved::NotFound, Vec::new());
        }
        let mut hints = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![key];
        while let Some(k) = stack.pop() {
            if !seen.insert(k) {
                continue;
            }
            let Some((act, ck)) = sv.table.get(&k).and_then(|n| n.children.as_ref()).and_then(|c| c.iter().find(|ch| sv.get((ch.1, k.1 - 1)).0 == 0)) else {
                continue;
            };
            hints.push((k.0, act.clone()));
            // The defences of the proven child, each an attacking node again.
            if let Some(defences) = sv.table.get(&(*ck, k.1 - 1)).and_then(|n| n.children.as_ref()) {
                stack.extend(defences.iter().map(|d| (d.1, k.1 - 1)));
            }
        }
        (Solved::Mate, hints)
    }

    fn run_solver(&mut self, s: &State, moves: u32, max_nodes: u64, deadline: Option<Instant>, exact: bool) -> Solver {
        let mut work = s.clone();
        work.enable_undo();
        let mut sv = Solver { table: HashMap::new(), stats: SolverStats::default(), max_nodes, deadline, exact };
        self.mid(&mut sv, &mut work, moves, true, INF, INF);
        sv
    }

    /// df-pn's multiple iterative deepening: search the node of `s` (`or`: the attacker to
    /// move, with `r` moves left) until its proof number reaches `thpn` or its disproof number
    /// `thdn`.
    fn mid(&mut self, sv: &mut Solver, s: &mut State, r: u32, or: bool, thpn: u32, thdn: u32) {
        let key = (s.hash(), r);
        match sv.table.get(&key) {
            Some(n) if n.pn == 0 || n.dn == 0 => return,
            Some(n) if n.children.is_some() => {}
            _ => {
                if sv.over() {
                    return;
                }
                sv.stats.nodes += 1;
                let children = if or { self.expand_attack(sv, s, r) } else { self.expand_defence(sv, s, r) };
                match children {
                    Some(c) => {
                        sv.table.insert(key, Node { pn: 1, dn: 1, children: Some(c) });
                    }
                    None => return,
                }
            }
        }
        // An attacking node's children are defending nodes with a move fewer.
        let child_r = if or { r - 1 } else { r };
        loop {
            let (pn, dn, best, second) = {
                let children = sv.table[&key].children.as_ref().expect("expanded");
                let (mut sum, mut best, mut best_v, mut second) = (0u32, 0usize, INF, INF);
                for (i, ch) in children.iter().enumerate() {
                    let (cpn, cdn) = sv.get((ch.1, child_r));
                    // An attacking node is proven by its easiest child and disproven by all; a
                    // defending node the other way round.
                    let (v, w) = if or { (cpn, cdn) } else { (cdn, cpn) };
                    sum = sum.saturating_add(w).min(INF);
                    if v < best_v {
                        second = best_v;
                        best_v = v;
                        best = i;
                    } else if v < second {
                        second = v;
                    }
                }
                if or { (best_v, sum, best, second) } else { (sum, best_v, best, second) }
            };
            {
                let n = sv.table.get_mut(&key).expect("expanded");
                (n.pn, n.dn) = (pn, dn);
            }
            if pn >= thpn || dn >= thdn || pn == 0 || dn == 0 || sv.over() {
                return;
            }
            let (act, ck) = sv.table[&key].children.as_ref().expect("expanded")[best].clone();
            let (cpn, cdn) = sv.get((ck, child_r));
            let (cthpn, cthdn) = if or {
                (thpn.min(second.saturating_add(1)), (thdn as u64 - dn as u64 + cdn as u64).min(INF as u64) as u32)
            } else {
                ((thpn as u64 - pn as u64 + cpn as u64).min(INF as u64) as u32, thdn.min(second.saturating_add(1)))
            };
            let mark = Self::make(s, &act);
            self.mid(sv, s, child_r, !or, cthpn, cthdn);
            s.unmake(mark);
        }
    }

    /// The checks of the attacker to move in `s` with `r` moves left, one per critical part,
    /// in the search's order; checks that mate (or after which no move is left) are settled
    /// at once. None when the node is settled itself (no check to try).
    fn expand_attack(&mut self, sv: &mut Solver, s: &mut State, r: u32) -> Option<Vec<(MoveSeq, u64)>> {
        let key = (s.hash(), r);
        if r == 0 {
            sv.set_terminal(key, false);
            return None;
        }
        let (mut info, ss) = HcInfo::build_hc(s);
        info.materialize_branch(s);
        let mut scratch = OrderScratch::default();
        let space = self.checking_space(s, &info, &ss, &mut scratch, ROOT_CHECKING_SCAN_STEPS);
        let mut cursor = BestFirstCursor::default();
        // The ordering of the whole checking space; then each of its hypercuboids (one checking
        // entry each) gives its first legal action in that order: the check with the best
        // moves on the other boards, without enumerating their combinations.
        let hcs = space.hcs.clone();
        self.start_actions(s, &info, &mut cursor, &mut scratch, space, false);
        let mut seen: HashSet<Vec<FullMove>> = HashSet::new();
        let mut tried: HashSet<MoveSeq> = HashSet::new();
        let mut children = Vec::new();
        for hc in hcs {
            if children.len() >= OR_CAP {
                sv.stats.or_capped += 1;
                break;
            }
            cursor.restart(&info, SearchSpace::from_vec(vec![hc]));
            let Some(act) = cursor.next(&info, s) else { continue };
            if !tried.insert(act.clone()) {
                continue;
            }
            let captures: Vec<bool> = act.iter().map(|m| mover_victim(s, m).1 != NO_PIECE).collect();
            let mark = Self::make(s, &act);
            if !self.in_check(s) {
                s.unmake(mark);
                continue;
            }
            if !sv.exact {
                let (royal, checker) = check_lines(s);
                if !seen.insert(critical_attack(&act, &captures, &royal, &checker)) {
                    s.unmake(mark);
                    continue;
                }
            }
            let ck = s.hash();
            match self.mate_status(s, MATE_TEST_STEPS, sv.deadline) {
                Evasion::No => sv.set_terminal((ck, r - 1), true),
                Evasion::Unknown => {
                    sv.stats.unknown_tests += 1;
                    sv.set_terminal((ck, r - 1), false);
                }
                Evasion::Yes if r == 1 => sv.set_terminal((ck, r - 1), false),
                Evasion::Yes => {}
            }
            s.unmake(mark);
            children.push((act, ck));
            if sv.get((ck, r - 1)).0 == 0 {
                // A mate in one: nothing else is needed here.
                break;
            }
        }
        if children.is_empty() {
            sv.set_terminal(key, false);
            return None;
        }
        Some(children)
    }

    /// The defences of the side to move in `s` (in check) against `r` more attacker moves:
    /// one action per critical part on the boards that must be played (every legal action when
    /// exact). None when the node is given up.
    fn expand_defence(&mut self, sv: &mut Solver, s: &mut State, r: u32) -> Option<Vec<(MoveSeq, u64)>> {
        let key = (s.hash(), r);
        let acts: Vec<MoveSeq> = {
            let (mut info, ss) = HcInfo::build_hc(s);
            if sv.exact {
                info.search(s, ss).take(AND_CAP + 1).collect()
            } else {
                let (royal, checker) = check_lines(s);
                let space = Self::without_future(s, &info, &ss);
                info.materialize_branch(s);
                let mut scratch = OrderScratch::default();
                let mut cursor = BestFirstCursor::default();
                self.start_actions(s, &info, &mut cursor, &mut scratch, SearchSpace::from_vec(space.hcs.clone()), false);
                // Boards the check does not touch keep their best `FILLER_MOVES` moves (all of
                // them when that leaves no legal defence).
                let fba = info.first_branch_axis();
                let involved: Vec<usize> = royal.iter().chain(&checker).filter_map(|&l| info.line_to_axis(l)).collect();
                let keep: Vec<Option<IntegerSet>> = {
                    let (orders, _) = cursor.ordering_mut();
                    (0..fba)
                        .map(|a| {
                            (!involved.contains(&a) && !orders.axis(a).is_empty()).then(|| {
                                let mut k = IntegerSet::new();
                                for &i in orders.axis(a).iter().take(FILLER_MOVES) {
                                    k.insert(i);
                                }
                                k
                            })
                        })
                        .collect()
                };
                let narrow: Vec<Hc> = space
                    .hcs
                    .iter()
                    .map(|hc| {
                        let mut h = hc.clone();
                        for (a, k) in keep.iter().enumerate() {
                            if let Some(k) = k {
                                let mut x = IntegerSet::from_bits(&h[a]);
                                x.and_assign(k);
                                if !x.is_empty() {
                                    h[a].assign(&x);
                                }
                            }
                        }
                        h
                    })
                    .collect();
                let mut acts = Vec::new();
                for sp in [narrow, space.hcs] {
                    cursor.restart(&info, SearchSpace::from_vec(sp));
                    let mut seen: HashSet<Vec<FullMove>> = HashSet::new();
                    let mut raw = 0usize;
                    while let Some(d) = cursor.next(&info, s) {
                        raw += 1;
                        if raw > RAW_CAP || acts.len() > AND_CAP {
                            break;
                        }
                        if seen.insert(critical_defence(s, &d, &royal, &checker)) {
                            acts.push(d);
                        }
                    }
                    if raw > RAW_CAP {
                        acts.resize(AND_CAP + 1, MoveSeq::new());
                    }
                    if !acts.is_empty() {
                        break;
                    }
                }
                acts
            }
        };
        // Too wide, or an interrupted enumeration that may have left actions out: given up.
        if acts.len() > AND_CAP || acts.is_empty() || interrupted() {
            if acts.len() > AND_CAP {
                sv.stats.and_capped += 1;
            }
            sv.set_terminal(key, false);
            return None;
        }
        let mut children = Vec::with_capacity(acts.len());
        for d in acts {
            let mark = Self::make(s, &d);
            let ck = s.hash();
            s.unmake(mark);
            children.push((d, ck));
        }
        Some(children)
    }
}

/// Attacker moves the root probe looks for.
const ROOT_SOLVE_MOVES: u32 = 4;
/// Most solver nodes the root probe expands.
const ROOT_SOLVE_NODES: u64 = 20_000;
/// Share (1/n) of the move's planned time the root probe may take, and its cap (ms).
const ROOT_SOLVE_DIV: u64 = 10;
const ROOT_SOLVE_CAP_MS: u64 = 300;

impl AlphaBeta {
    /// Root mate probe: a forced mate by checks for the side to move, within a slice of the
    /// move's time. The mate's attacking actions go into the table (as actions only) and its
    /// first action is returned to lead the root order; the search itself proves or refutes it
    /// (the solver leaves defences out, so its mate is a hint).
    pub(super) fn root_mate_solve(&mut self, root: &State, plan: Option<&TimePlan>) -> Option<MoveSeq> {
        let p = plan?;
        let ms = (p.optimum / ROOT_SOLVE_DIV).min(ROOT_SOLVE_CAP_MS);
        if ms == 0 {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(ms);
        let (r, hints) = self.solve_mate_hints(root, ROOT_SOLVE_MOVES, ROOT_SOLVE_NODES, Some(deadline));
        if r != Solved::Mate || interrupted() {
            return None;
        }
        let key = root.hash();
        let first = hints.iter().find(|h| h.0 == key).map(|h| h.1.clone());
        for (k, act) in &hints {
            self.tt.store(*k, 0, Bound::Lower, -super::INF, false, act, true, false);
        }
        first
    }
}
