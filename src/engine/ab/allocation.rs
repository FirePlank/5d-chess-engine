//! Learned root allocation. Collect the last successful aspiration pass at each depth through
//! depth four, then give an alternative the model rates as underestimated the full PV window.
use super::{AlphaBeta, FullMove, MATE, MoveSeq, State, mover_victim, piece_value};
use crate::core::bitboard::{king_attack, marked_pos, pmask};
use crate::core::piece::*;
use std::collections::HashMap;
use std::sync::OnceLock;

type Root = (i32, MoveSeq);
const N: usize = 45;
const D: usize = 4;
type Features = [i32; N];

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

    /// The model's probability. With `SCREEN`, 0 once even the best remaining trees cannot
    /// lift it to the 0.40 verification threshold.
    fn probability<const SCREEN: bool>(&self, x: &Features) -> f32 {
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
    /// The verified alternative and the last depth it is verified at.
    selected: Option<(MoveSeq, i32)>,
    pass: Vec<Pass>,
    history: HashMap<MoveSeq, History>,
}

impl Tracker {
    pub(super) fn new(roots: &[Root], eligible: bool) -> Self {
        let active = eligible && roots.len() >= 6;
        Self {
            active,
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
        let lead = &roots[order[0]].1;
        let leader = self.history[lead];
        let check = root.has_phantom_check();
        let mut best_p = 0.0;
        let mut setup: Option<(&MoveSeq, f32)> = None;
        for &k in &order[1..] {
            let act = &roots[k].1;
            let h = self.history[act];
            let f = features(root, act, lead, h, leader, roots.len() as i32, check);
            let p = Model::misses().probability::<true>(&f);
            if p >= 0.40 && p > best_p {
                best_p = p;
                self.selected = Some((act.clone(), 8));
            }
            if best_p == 0.0 && setup_move(root, &key_move(root, act, lead), f[10] == 0, h.check) {
                let p = Model::misses().probability::<false>(&f);
                if setup.is_none_or(|(_, old)| p > old) {
                    setup = Some((act, p));
                }
            }
        }
        // No alternative the model trusts: verify the likeliest attacking setup instead, for
        // longer, since its point lies further ahead.
        if self.selected.is_none() {
            self.selected = setup.map(|(act, _)| (act.clone(), 16));
        }
    }

    pub(super) fn prioritize(
        &self,
        roots: &mut [Root],
        depth: i32,
        score: i32,
        widened: bool,
    ) -> Option<MoveSeq> {
        let (hint, last) = self.selected.as_ref()?;
        if widened || score.abs() >= MATE - 1000 || !(5..=*last).contains(&depth) {
            return None;
        }
        // Keep the incumbent first, including on an interrupted iteration.
        // Normal PVS verifies any improvement. Never override an aspiration retry.
        let i = roots.iter().position(|r| &r.1 == hint)?;
        if i == 0 {
            return None;
        }
        roots[1..=i].rotate_right(1);
        // A fail-high rotates roots before a retry. The full window belongs
        // to the same action throughout this depth, regardless of its index.
        Some(hint.clone())
    }
}

// A quiet attacking setup the model cannot judge: a bishop move that joins a queen travel
// check, or a queen move lining up a future travel capture next to an earlier king that it
// does not already have.
fn setup_move(s: &State, m: &FullMove, safe: bool, check: bool) -> bool {
    let from = m.from;
    dual_threat(s, m, check, 1)
        || (safe && future_check(s, m) && !queen_line(s, from.l(), from.t(), from.xy(), 1))
}

// The move that tells an action apart from the leader: of its moves the leader does not
// play, the biggest capture, then a travel (the first move of a one-move action).
fn key_move(s: &State, a: &MoveSeq, lead: &MoveSeq) -> FullMove {
    a.iter()
        .copied()
        .filter(|m| !lead.contains(m))
        .max_by_key(|m| (piece_value(mover_victim(s, m).1), (m.from.tl() != m.to.tl()) as i32))
        .unwrap_or(a[0])
}

// A quiet queen setup may attack an earlier, more exposed king via a future
// time capture. Unknown intervening boards are optimistic. Only search can
// establish whether the route survives the opponent's reply.
fn future_check(s: &State, m: &FullMove) -> bool {
    if m.from.tl() != m.to.tl() || mover_victim(s, m) != (QUEEN_W, NO_PIECE) {
        return false;
    }
    queen_line(s, m.from.l(), m.from.t(), m.to.xy(), 2)
}

// Can a single reply stop both a direct bishop threat to an earlier
// royal and an independent queen travel check? Let PV search decide.
fn dual_threat(s: &State, m: &FullMove, checking: bool, delay: i32) -> bool {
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

fn features(
    s: &State,
    a: &MoveSeq,
    lead: &MoveSeq,
    h: History,
    b: History,
    n: i32,
    check: bool,
) -> Features {
    let m = &key_move(s, a, lead);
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
    let (lmin, lmax) = s.get_lines_range();
    f[40..].copy_from_slice(&[
        a.len() as i32,
        a.iter().filter(|m| !lead.contains(m)).count() as i32,
        a.iter().map(|m| piece_value(mover_victim(s, m).1)).sum(),
        a.iter().filter(|m| m.from.tl() != m.to.tl()).count() as i32,
        lmax - lmin + 1,
    ]);
    f
}
