//! Experimental root allocation. Collect the last successful aspiration pass at
//! each depth through depth four. All training and inference use this same path.
use super::{AlphaBeta, MATE, MoveSeq, State, mover_victim, piece_value};
use crate::core::bitboard::{king_attack, marked_pos, pmask};
use crate::core::piece::*;
use std::collections::HashMap;
use std::sync::OnceLock;

type Root = (i32, MoveSeq);
pub const N: usize = 40;
const D: usize = 4;
pub type Features = [i32; N];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Off,
    Early,
    Extend,
    Paired,
    Protect,
    Balance,
    Tail,
    Scout,
    Verify,
    Selective,
    Fast,
    Travel,
    Dual,
    #[default]
    Plan,
    Focus,
    Deepen,
    // Benchmark control. Use the same gate but spend the extra ply on the runner-up.
    Runner,
}

pub const THRESHOLD: f32 = 0.12;
const SELECTIVE_THRESHOLD: f32 = 0.40;

impl Mode {
    fn selective(self) -> bool {
        matches!(
            self,
            Self::Selective | Self::Fast | Self::Travel | Self::Dual | Self::Plan | Self::Focus
        )
    }

    fn proposes_setup(self, s: &State, act: &MoveSeq, safe: bool, check: bool) -> bool {
        match self {
            Self::Travel => safe && future_check(s, act),
            Self::Dual => dual_threat(s, act, false, 1),
            Self::Focus => {
                let m = &act[0];
                dual_threat(s, act, check, 2)
                    || (safe
                        && m.from.tl() == m.to.tl()
                        && mover_victim(s, m) == (QUEEN_W, NO_PIECE)
                        && queen_route(s, m.from.l(), m.from.t(), m.to.xy(), 2, true))
            }
            Self::Plan => {
                let from = act[0].from;
                dual_threat(s, act, check, 1)
                    || (safe
                        && future_check(s, act)
                        && !queen_line(s, from.l(), from.t(), from.xy(), 1))
            }
            _ => false,
        }
    }
}
// Log odds that the extra ply helps on positions where it changes agreement.
// 0.2 is about 55%. This replaces the teacher-move probability threshold.
const GATE_MARGIN: f64 = 0.2;

#[derive(Default)]
pub struct Allocation {
    pub mode: Mode,
    pub threshold: Option<f32>,
    pub collect: bool,
    pub rows: Vec<(MoveSeq, Features)>,
    pub hint: Option<MoveSeq>,
    pub probability: f32,
}

// Embedded sklearn histogram trees. All inputs are integers, so floor(split)
// implements the original <= comparison without rounding thresholds in f32.
enum Node {
    Split(u8, i32, u8, u8),
    Leaf(f32),
}

struct Model {
    base: f32,
    trees: Vec<Vec<Node>>,
    min_prefix: Vec<f32>,
}

impl Model {
    fn get() -> &'static Self {
        static MODEL: OnceLock<Model> = OnceLock::new();
        MODEL.get_or_init(|| Self::parse(include_str!("../../../data/allocation.txt")))
    }

    fn misses() -> &'static Self {
        static MODEL: OnceLock<Model> = OnceLock::new();
        MODEL.get_or_init(|| Self::parse(include_str!("../../../data/allocation_misses.txt")))
    }

    fn parse(text: &str) -> Self {
        let mut fields = text.split_whitespace();
        let mut token = || fields.next().expect("truncated allocation model");
        assert_eq!(token(), "KALLOC1");
        assert_eq!(token().parse::<usize>().unwrap(), N);
        let nt: usize = token().parse().unwrap();
        let base = token().parse().unwrap();
        let mut trees = Vec::new();
        for _ in 0..nt {
            let count: usize = token().parse().unwrap();
            assert!(count <= 256);
            let mut tree = Vec::with_capacity(count);
            for i in 0..count {
                tree.push(match token() {
                    "L" => Node::Leaf(token().parse().unwrap()),
                    "S" => {
                        let feature: usize = token().parse().unwrap();
                        let cutoff = token().parse().unwrap();
                        let left: usize = token().parse().unwrap();
                        let right: usize = token().parse().unwrap();
                        assert!(
                            feature < N && left > i && right > i && left < count && right < count
                        );
                        Node::Split(feature as u8, cutoff, left as u8, right as u8)
                    }
                    _ => panic!("invalid allocation node"),
                });
            }
            assert!(!tree.is_empty());
            trees.push(tree);
        }
        assert!(fields.next().is_none());
        // Reverse the best possible remaining additions. Round outwards
        // at each step. A score below -0.5 has sigmoid below 0.38, safely
        // short of the 0.40 verification threshold.
        let mut min_prefix = vec![-0.5_f32; nt];
        for i in (1..nt).rev() {
            let upper = trees[i]
                .iter()
                .filter_map(|n| match n {
                    Node::Leaf(v) => Some(*v),
                    _ => None,
                })
                .reduce(f32::max)
                .unwrap();
            min_prefix[i - 1] = (min_prefix[i].next_down() - upper).next_down();
        }
        Self {
            base,
            trees,
            min_prefix,
        }
    }

    fn probability(&self, x: &Features) -> f32 {
        self.evaluate::<false>(x)
    }

    fn evaluate<const SCREEN: bool>(&self, x: &Features) -> f32 {
        let mut sum = self.base;
        for (i, tree) in self.trees.iter().enumerate() {
            let mut at = 0;
            loop {
                match tree[at] {
                    Node::Leaf(v) => {
                        sum += v;
                        break;
                    }
                    Node::Split(k, cut, left, right) => {
                        at = if x[k as usize] <= cut { left } else { right } as usize;
                    }
                }
            }
            if SCREEN && sum < self.min_prefix[i] {
                return 0.0;
            }
        }
        1.0 / (1.0 + (-sum).exp())
    }
}

/// Linear model fitted on pairs of cold searches with and without the
/// extension. Inputs stop at depth four, before either arm intervenes.
fn benefit(p: f32, x: &Features, leader: &Features) -> f64 {
    static WEIGHTS: OnceLock<[f64; 19]> = OnceLock::new();
    let weights = WEIGHTS.get_or_init(|| {
        include_str!("../../../data/allocation_gate.txt")
            .split_whitespace()
            .map(|w| w.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .expect("allocation gate needs intercept and 18 terms")
    });
    let log = |v: i32| f64::from(v).ln_1p();
    let features = [
        1.0,
        f64::from(p),
        log(x[0]),
        log(x[16].abs()),
        log(x[17].abs()),
        f64::from(x[19]),
        log(x[18]),
        log(x[37]),
        log(x[36]),
        log(x[35]),
        log(x[32]),
        f64::from(x[7]),
        (x[3] > 0) as u8 as f64,
        f64::from(x[4]),
        (leader[3] > 0) as u8 as f64,
        f64::from(leader[7]),
        f64::from(leader[4]),
        [20, 25, 30].iter().filter(|&&i| x[i] == 0).count() as f64,
        log(x[31]),
    ];
    features.iter().zip(weights).map(|(f, w)| f * w).sum()
}

impl Allocation {
    pub(super) fn reset(&mut self) {
        self.rows.clear();
        self.hint = None;
        self.probability = 0.0;
    }
}

#[derive(Default, Clone, Copy)]
struct Pass {
    nodes: i32,
    check: bool,
    fail_low: bool,
}

#[derive(Default, Clone, Copy)]
struct History {
    rank: [i32; D],
    gap: [i32; D],
    nodes: [i32; D],
    score: [i32; D],
    fail_low: [i32; D],
    check: bool,
}

#[derive(Default)]
pub(super) struct Tracker {
    active: bool,
    policy: Mode,
    priorities: HashMap<MoveSeq, i32>,
    selected: Option<(MoveSeq, Mode)>,
    pass: Vec<Pass>,
    history: HashMap<MoveSeq, History>,
}

impl Tracker {
    pub(super) fn new(a: &Allocation, roots: &[Root], eligible: bool) -> Self {
        let active = eligible
            && (a.collect || a.mode != Mode::Off)
            && (6..=192).contains(&roots.len())
            && roots.iter().all(|r| r.1.len() == 1);
        Self {
            active,
            policy: a.mode,
            ..Self::default()
        }
    }

    pub(super) fn begin_pass(&mut self) {
        self.pass.clear();
    }

    pub(super) fn record(&mut self, child: &State, nodes: u64, fail_low: bool) {
        if self.active {
            self.pass.push(Pass {
                nodes: nodes.min(i32::MAX as u64) as i32,
                fail_low,
                check: self.history.is_empty() && child.has_phantom_check(),
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish(
        &mut self,
        alloc: &mut Allocation,
        root: &State,
        roots: &[Root],
        scores: &[i32],
        order: &[usize],
        depth: i32,
        skip: bool,
    ) {
        if !self.active {
            return;
        }
        if skip
            || scores.len() != roots.len()
            || scores[order[0]].abs() >= MATE - 1000
            || self.pass.len() != roots.len()
            || depth as usize > D
        {
            self.active = false;
            return;
        }
        let best = scores[order[0]];
        let d = depth as usize - 1;
        for (rank, &k) in order.iter().enumerate() {
            let item = &roots[k].1;
            let h = self.history.entry(item.clone()).or_default();
            h.gap[d] = best - scores[k];
            h.rank[d] = rank as i32;
            h.score[d] = scores[k];
            h.nodes[d] = self.pass[k].nodes;
            h.fail_low[d] = self.pass[k].fail_low as i32;
            if d == 0 {
                h.check = self.pass[k].check
            }
        }
        if d + 1 < D {
            return;
        }
        self.active = false;
        let leader = self.history[&roots[order[0]].1];
        let check = root.has_phantom_check();
        let mut pick = None;
        let mut setup = None;
        let mut candidates = Vec::new();
        let mut leader_features = [0; N];
        for (rank, &k) in order.iter().enumerate() {
            let act = &roots[k].1;
            let h = self.history[act];
            let f = features(root, act, h, leader, roots.len() as i32, check);
            if alloc.collect {
                alloc.rows.push((act.clone(), f));
            }
            if rank == 0 {
                leader_features = f;
            }
            if rank != 0 && alloc.mode != Mode::Off {
                let model = if alloc.mode.selective()
                    || matches!(alloc.mode, Mode::Scout | Mode::Verify | Mode::Deepen)
                {
                    Model::misses()
                } else {
                    Model::get()
                };
                let p = if alloc.mode == Mode::Fast {
                    model.evaluate::<true>(&f)
                } else {
                    model.probability(&f)
                };
                if matches!(alloc.mode, Mode::Protect | Mode::Balance | Mode::Tail) {
                    candidates.push((k, p));
                }
                if alloc.mode.proposes_setup(root, act, f[10] == 0, h.check)
                    && setup.is_none_or(|(_, old)| p > old)
                {
                    setup = Some((k, p));
                }
                if p > alloc.probability {
                    alloc.probability = p;
                    pick = Some((k, f));
                }
            }
        }
        if !candidates.is_empty() {
            candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (i, (k, p)) in candidates.into_iter().enumerate() {
                let delta = if i < 4 && p >= 0.025 && self.policy != Mode::Tail {
                    -1
                } else if p < 0.005 && self.policy != Mode::Protect {
                    1
                } else {
                    continue;
                };
                self.priorities.insert(roots[k].1.clone(), delta);
            }
            return;
        }
        if let Some((k, p)) = setup.filter(|_| alloc.probability < SELECTIVE_THRESHOLD) {
            let act = roots[k].1.clone();
            alloc.probability = p;
            alloc.hint = Some(act.clone());
            self.selected = Some((
                act,
                if matches!(alloc.mode, Mode::Plan | Mode::Focus) {
                    Mode::Plan
                } else {
                    Mode::Travel
                },
            ));
            return;
        }
        if let Some((k, f)) = pick {
            let use_hint = if alloc.mode == Mode::Paired {
                benefit(alloc.probability, &f, &leader_features) >= GATE_MARGIN
            } else if alloc.mode.selective() {
                alloc.probability >= SELECTIVE_THRESHOLD
            } else {
                alloc.probability >= alloc.threshold.unwrap_or(THRESHOLD)
            };
            if !use_hint {
                return;
            }
            let idx = if alloc.mode == Mode::Runner {
                order[1]
            } else {
                k
            };
            let act = roots[idx].1.clone();
            alloc.hint = Some(act.clone());
            self.selected = Some((
                act,
                if matches!(
                    alloc.mode,
                    Mode::Travel | Mode::Dual | Mode::Plan | Mode::Focus
                ) {
                    Mode::Selective
                } else {
                    alloc.mode
                },
            ));
        }
    }

    // Adjust the initial null-window probe only. Improvements always get
    // the engine's full-depth verification. Preserve early moves and checks.
    pub(super) fn reduction(&self, act: &MoveSeq, depth: i32, index: usize, r: i32) -> i32 {
        if self.priorities.is_empty() || index < 6 || !(5..=10).contains(&depth) {
            return r;
        }
        let delta = self.priorities.get(act).copied().unwrap_or_default();
        if delta > 0 && index < 12 {
            return r;
        }
        (r + delta).clamp(0, depth - 2)
    }

    pub(super) fn full_window(&self) -> bool {
        self.policy == Mode::Verify || self.policy.selective()
    }

    pub(super) fn extend_plan(&self) -> bool {
        matches!(&self.selected, Some((_, Mode::Plan)))
    }

    pub(super) fn prioritize(
        &self,
        roots: &mut [Root],
        depth: i32,
        score: i32,
        widened: bool,
    ) -> Option<MoveSeq> {
        let (hint, mode) = self.selected.as_ref()?;
        let last = match mode {
            Mode::Plan => 16,
            Mode::Travel => 12,
            _ => 8,
        };
        if widened || score.abs() >= MATE - 1000 || !(5..=last).contains(&depth) {
            return None;
        }
        // Keep the incumbent first, including on an interrupted iteration.
        // Normal PVS verifies any improvement. Never override an aspiration retry.
        let i = roots.iter().position(|r| &r.1 == hint)?;
        if i == 0 {
            return None;
        }
        roots[1..=i].rotate_right(1);
        // A fail-high rotates roots before a retry. The extra ply belongs
        // to the same action throughout this depth, regardless of its index.
        (!matches!(mode, Mode::Early | Mode::Scout)).then(|| hint.clone())
    }
}

// A quiet queen setup may attack an earlier, more exposed king via a future
// time capture. Unknown intervening boards are optimistic. Only search can
// establish whether the route survives the opponent's reply.
fn future_check(s: &State, a: &MoveSeq) -> bool {
    let m = &a[0];
    if m.from.tl() != m.to.tl() || mover_victim(s, m) != (QUEEN_W, NO_PIECE) {
        return false;
    }
    queen_line(s, m.from.l(), m.from.t(), m.to.xy(), 2)
}

// Can a single reply stop both a direct bishop threat to an earlier
// royal and an independent queen travel check? Let PV search decide.
fn dual_threat(s: &State, a: &MoveSeq, checking: bool, delay: i32) -> bool {
    let m = &a[0];
    if m.from.tl() != m.to.tl() || mover_victim(s, m) != (BISHOP_W, NO_PIECE) {
        return false;
    }
    let (l, t, c) = (m.from.l(), m.from.t(), s.get_present().1);
    let now = s.board(l, t, c);
    let queens = now.queen() & now.hostile(!c);
    if queens == 0 {
        return false;
    }
    if checking {
        return marked_pos(queens).any(|sq| queen_line(s, l, t, sq, delay));
    }
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        for step in 1..=7 {
            let (x, y) = (m.to.x() + dx * step, m.to.y() + dy * step);
            if !(0..8).contains(&x) || !(0..8).contains(&y) {
                break;
            }
            let Some(b) = s.get_board_ptr(l, t + 1 - step, c) else {
                break;
            };
            let mask = pmask(8 * y + x);
            if b.occupied() & mask == 0 {
                continue;
            }
            if b.royal() & b.hostile(c) & mask != 0 {
                return marked_pos(queens).any(|sq| queen_line(s, l, t, sq, delay));
            }
            break;
        }
    }
    false
}

fn queen_line(s: &State, l: i32, t: i32, from: i32, max_delay: i32) -> bool {
    queen_route(s, l, t, from, max_delay, false)
}

fn queen_route(s: &State, l: i32, t: i32, from: i32, max_delay: i32, undefended: bool) -> bool {
    use crate::core::bitboard::queen_attack;
    let c = s.get_present().1;
    let now = s.board(l, t, c);
    let current = now.royal() & now.hostile(c);
    for delay in 1..=max_delay {
        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            for step in delay..=7 {
                let (x, y) = ((from & 7) + dx * step, (from >> 3) + dy * step);
                if !(0..8).contains(&x) || !(0..8).contains(&y) {
                    break;
                }
                let Some(b) = s.get_board_ptr(l, t + delay - step, c) else {
                    break;
                };
                let sq = 8 * y + x;
                let mask = pmask(sq);
                if b.occupied() & mask == 0 {
                    continue;
                }
                let king = b.royal() & b.hostile(c) & !current;
                if king != 0
                    && mask & b.hostile(c) & !b.royal() != 0
                    && queen_attack(sq, b.occupied()) & king != 0
                    && (!undefended || b.attacks_to(sq) & b.hostile(c) == 0)
                {
                    return true;
                }
                break;
            }
        }
    }
    false
}

// Prospective travel captures near past royals after one or two of our turns.
// Occupancy on future boards is unknown, so this is a geometric feature only.
fn routes(s: &State, l: i32, turn: i32, c: bool, sq: i32, kind: Piece) -> i32 {
    let dirs: &[(i32, i32)] = match kind {
        BISHOP_W => &[(1, 0), (-1, 0), (0, 1), (0, -1)],
        QUEEN_W => &[
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
            (0, 0),
        ],
        ROOK_W => &[(0, 0)],
        _ => return 0,
    };
    let mut hits = 0;
    for &(dx, dy) in dirs {
        for step in 1..=8 {
            let (x, y) = ((sq & 7) + step * dx, (sq >> 3) + step * dy);
            if !(0..8).contains(&x) || !(0..8).contains(&y) {
                break;
            }
            let Some(b) = s.get_board_ptr(l, turn - step, c) else {
                continue;
            };
            let mask = pmask(8 * y + x);
            if b.occupied() & mask == 0 {
                continue;
            }
            if b.hostile(c) & mask != 0
                && marked_pos(b.royal() & b.hostile(c)).any(|r| king_attack(r) & mask != 0)
            {
                hits += 1
            }
            break;
        }
    }
    hits
}

fn features(s: &State, a: &MoveSeq, h: History, b: History, n: i32, check: bool) -> Features {
    let m = &a[0];
    let (p, v) = mover_victim(s, m);
    let c = s.get_present().1;
    let (l, t) = (m.from.l(), m.from.t());
    let board = s.board(m.to.l(), m.to.t(), c);
    let dst = m.to.xy();
    let travel = m.from.tl() != m.to.tl();
    let attackers = board.attacks_to(dst);
    let enemy = board.hostile(c);
    let own = board.hostile(!c);
    let king_dist = marked_pos(board.royal() & enemy)
        .map(|k| ((k & 7) - m.to.x()).abs().max(((k >> 3) - m.to.y()).abs()))
        .min()
        .unwrap_or(9);
    let r = if travel {
        [0; 3]
    } else {
        [0, 1, 2].map(|i| routes(s, l, t + i, c, if i == 0 { m.from.xy() } else { dst }, p))
    };
    let mut f = [0; N];
    // Fail lows are bounds. Only use the gaps and changes as search evidence.
    f[..20].copy_from_slice(&[
        n,
        check as i32,
        piece_value(p),
        piece_value(v),
        travel as i32,
        (m.to.l() - l).abs(),
        t - m.to.t(),
        h.check as i32,
        (!AlphaBeta::king_pressure(s, a).is_empty()) as i32,
        king_dist,
        (attackers & enemy).count_ones() as i32,
        (attackers & own).count_ones() as i32,
        s.board(l, t, c).is_under_attack(m.from.xy(), c) as i32,
        r[0],
        r[1],
        r[2],
        b.score[3],
        b.score[3] - b.score[1],
        b.nodes[3],
        b.rank.iter().filter(|&&i| i == 0).count() as i32,
    ]);
    for d in 0..D {
        let j = 20 + 5 * d;
        f[j..j + 5].copy_from_slice(&[
            h.rank[d],
            h.gap[d],
            h.nodes[d],
            h.fail_low[d],
            h.score[d] - h.score[0],
        ]);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::action::{Action, FullMove};
    use crate::engine::{Limits, OptionValue};

    #[test]
    fn london_travel_routes_are_detected_from_position_only() {
        let suite =
            crate::misc::tactics::parse(include_str!("../../../data/attack_suite.g")).unwrap();
        let act = |s| MoveSeq::from(&[FullMove::parse(s).unwrap()][..]);
        for (index, lan) in [(2, "(0T12)f3h3"), (7, "(0T13)f3h3")] {
            let s = &suite[index].state;
            assert!(future_check(s, &act(lan)));
            assert!(!dual_threat(s, &act(lan), false, 1));
        }
        let s = &suite[3].state;
        let bishop = act("(0T13)f4b8");
        assert!(dual_threat(s, &bishop, false, 1));
        assert!(!future_check(s, &bishop));
    }

    #[test]
    fn screening_keeps_every_eligible_score() {
        let model = Model::misses();
        for n in -40..=200 {
            let mut x = [n; N];
            for i in 0..N {
                x[i] = if n % 2 == 0 { 0 } else { n * i as i32 };
                let full = model.probability(&x);
                let screened = model.evaluate::<true>(&x);
                assert!(full == screened || (screened == 0.0 && full < SELECTIVE_THRESHOLD));
            }
        }
    }

    #[test]
    #[ignore = "needs local teacher rows generated by allocbench"]
    fn screen_parity_and_cost() {
        use std::io::BufRead;
        let file = std::fs::File::open("target/alloc/train.rows").unwrap();
        let rows: Vec<Features> = std::io::BufReader::new(file)
            .lines()
            .map(|line| {
                line.unwrap()
                    .split('\t')
                    .skip(3)
                    .map(|x| x.parse().unwrap())
                    .collect::<Vec<i32>>()
                    .try_into()
                    .unwrap()
            })
            .collect();
        let model = Model::misses();
        let mut count = 0;
        for x in &rows {
            let p = model.probability(x);
            let q = model.evaluate::<true>(x);
            assert!(p == q || (q == 0.0 && p < 0.4));
            count += usize::from(q == 0.0);
        }
        eprintln!("{} exits on {} candidates", count, rows.len());
        for fast in [false, true, true, false] {
            let start = std::time::Instant::now();
            for x in &rows {
                std::hint::black_box(if fast {
                    model.evaluate::<true>(x)
                } else {
                    model.probability(x)
                });
            }
            eprintln!("screen={fast} {:?}", start.elapsed());
        }
    }

    #[test]
    fn exported_forest_matches_sklearn() {
        // Candidate d8e7 from a validation position, using the Python predictor.
        let x = [
            43, 0, 1250, 0, 0, 0, 0, 0, 0, 6, 0, 2, 0, 1, 1, 0, -5159, 1259, 224, 3, 2, 711, 1, 1,
            0, 1, 684, 1, 1, 0, 2, 2055, 1, 1, 0, 1, 59, 2, 1, 1884,
        ];
        assert!((Model::get().probability(&x) - 0.0994898358).abs() < 1e-6);
        assert!((Model::misses().probability(&x) - 0.106524407).abs() < 1e-6);
    }

    #[test]
    fn paired_gate_matches_sklearn() {
        let leader = [
            46, 0, 1250, 0, 0, 0, 0, 0, 1, 5, 0, 1, 0, 0, 1, 1, 3075, -2053, 389, 4, 0, 0, 2, 0, 0,
            0, 0, 84, 0, -138, 0, 0, 191, 0, -628, 0, 0, 389, 0, -2191,
        ];
        let x = [
            46, 0, 1250, 0, 0, 0, 0, 0, 0, 6, 0, 2, 0, 0, 0, 0, 3075, -2053, 389, 4, 2, 2452, 1, 1,
            0, 2, 2314, 1, 1, 0, 2, 1824, 1, 1, 0, 1, 40, 1, 1, 221,
        ];
        assert!((benefit(Model::get().probability(&x), &x, &leader) - 0.358633504).abs() < 1e-6);
    }

    #[test]
    fn keeps_incumbent_and_only_promotes_the_selected_action() {
        let act = |s| MoveSeq::from(&[FullMove::parse(s).unwrap()][..]);
        let mut roots = vec![
            (0, act("(0T1)e2e4")),
            (0, act("(0T1)b1c3")),
            (0, act("(0T1)d2d4")),
        ];
        let normal = roots.clone();
        let mut t = Tracker {
            selected: Some((roots[2].1.clone(), Mode::Extend)),
            ..Default::default()
        };
        for (d, v, widened) in [
            (4, 10, false),
            (9, 10, false),
            (5, MATE - 2, false),
            (6, 0, true),
        ] {
            assert_eq!(t.prioritize(&mut roots, d, v, widened), None);
            assert_eq!(roots, normal);
        }
        let bonus = t.prioritize(&mut roots, 5, 0, false);
        assert_eq!(roots[0], normal[0]);
        assert_eq!(roots[1], normal[2]);
        assert_eq!(roots[2], normal[1]);
        roots.swap(0, 1);
        assert_eq!(bonus.as_ref(), Some(&roots[0].1));
        assert_ne!(bonus.as_ref(), Some(&roots[1].1));
        assert_eq!(t.prioritize(&mut roots, 6, 0, false), None);
        t.selected = Some((normal[1].1.clone(), Mode::Early));
        assert_eq!(t.prioritize(&mut roots, 6, 0, false), None);
        assert_eq!(roots[1], normal[1]);
    }

    #[test]
    fn telemetry_preserves_search_and_multipv_bypasses_allocation() {
        let suite =
            crate::misc::tactics::parse(include_str!("../../../data/attack_suite.g")).unwrap();
        let s = &suite[3].state;
        let search = |e: &mut AlphaBeta| {
            let a = e
                .find_best_move(
                    s,
                    &Limits {
                        nodes: Some(20000),
                        ..Default::default()
                    },
                    &false.into(),
                    &mut |_| {},
                )
                .unwrap();
            (a, e.last_score(), e.last_search_nodes())
        };
        let mut baseline = AlphaBeta::new();
        assert_eq!(baseline.allocation.mode, Mode::Off);
        let mut experiment = AlphaBeta::new();
        experiment.allocation.collect = true;
        let (a, v, n) = search(&mut baseline);
        let (b, w, m) = search(&mut experiment);
        assert!(a == b && v == w && n == m);
        assert!(!experiment.allocation.rows.is_empty());
        assert!(experiment.set_option("LearnedAllocation", &OptionValue::parse("selective")));
        assert_eq!(experiment.allocation.mode, Mode::Selective);
        assert!(experiment.set_option("LearnedAllocation", &OptionValue::parse("fast")));
        assert_eq!(experiment.allocation.mode, Mode::Fast);
        assert!(experiment.set_option("LearnedAllocation", &OptionValue::parse("plan")));
        assert_eq!(experiment.allocation.mode, Mode::Plan);
        assert!(experiment.set_option("LearnedAllocation", &OptionValue::parse("paired")));
        assert_eq!(experiment.allocation.mode, Mode::Paired);
        assert!(experiment.set_option("LearnedAllocation", &OptionValue::parse("extend")));
        experiment.new_game();
        let _ = search(&mut experiment);
        let hint = experiment.allocation.hint.as_ref().unwrap();
        let action = Action::from_seq(hint, s);
        assert!(crate::web::tree::play_action(s, action.moves()).is_ok());
        experiment.set_option("MultiPV", &OptionValue::Int(2));
        let _ = search(&mut experiment);
        assert!(experiment.allocation.hint.is_none() && experiment.allocation.rows.is_empty());
    }
}
