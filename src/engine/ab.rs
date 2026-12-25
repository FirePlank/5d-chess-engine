//! Alpha-beta engine: iterative-deepening PVS over complete actions.
//! Actions are generated lazily, best-first, by the hypercuboid search; checks come first.
//! Quiescence searches captures and promotions, with one quiet filler move per board.

use super::hce;
use super::time::TimePlan;
use super::{Limits, OptionValue};
use crate::core::action::{Action, FullMove, MoveSeq};
use crate::core::bitboard::{marked_pos, pmask, Bitboard};
use crate::core::board::Board;
use crate::core::check_position::{CheckBuf, CheckPosition, SpReach};
use crate::core::hypercuboid::{has_physical_check, interrupt_bounded, interrupt_mark, interrupt_off, interrupt_on, interrupted, plays_wasted_move, BestFirstCursor, Entry, HcCursor, HcInfo, NeedBranch};
use crate::misc::geometry::{Hc, Point, Slice};
use crate::core::multiverse::{active_range_for, next_turn};
use crate::core::piece::*;
use crate::core::state::promotion_rank;
use crate::core::state::{Mark, State};
use crate::misc::geometry::SearchSpace;
use crate::misc::integer_set::{Index, IntegerSet};
use crate::misc::ordering::{AxisOrders, HcOrdering};
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which root actions a restricted search may play (`AlphaBeta::set_root_require`): every move
/// of `moves`, and, if `from` is given, one more move from one of its squares.
#[derive(Clone, Debug, Default)]
pub struct RootRequire {
    pub moves: Vec<FullMove>,
    pub from: Option<Vec<crate::core::vec4::Vec4>>,
}

impl RootRequire {
    pub fn allows(&self, act: &MoveSeq) -> bool {
        self.moves.iter().all(|m| act.iter().any(|a| a == m))
            && self.from.as_ref().is_none_or(|sq| act.iter().any(|a| !self.moves.contains(a) && sq.contains(&a.from)))
    }
}

pub const MATE: i32 = 30000;

/// Diagnostics (`ktools matescan` with MREGION_VERIFY): every region `no_mate_region` returns
/// is checked on up to `REGION_VERIFY_POINTS` of its legal actions, its fact tested directly.
pub static REGION_VERIFY: AtomicBool = AtomicBool::new(false);
/// Regions returned, actions checked, actions breaking their region's fact.
pub static REGION_STATS: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
const REGION_VERIFY_POINTS: usize = 2000;
/// Diagnostics (`ktools abbench` with THREAT_AUDIT): the static threat map against the null
/// move's. Counts: nodes, nodes with a null threat, nodes with a static threat, null threat
/// squares, of those in the static map, nodes with only a static threat, nodes with a big
/// (400+) null threat, nodes with a big static threat.
pub static THREAT_AUDIT: AtomicBool = AtomicBool::new(false);
pub static THREAT_STATS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// The squares on which two boards differ (any piece, color or unmoved flag).
fn board_diff(a: &Board, b: &Board) -> Bitboard {
    a.raw_bbs().iter().zip(b.raw_bbs().iter()).fold(0, |d, (x, y)| d | (x ^ y))
}


pub const INF: i32 = 32000;
const MAX_PLY: usize = 128;

/// The search for actions with a wasted move at a node lost to a mate gives up after
/// generating this many times the action cap.
const WASTED_GEN: usize = 4;

/// Actions searched at non-PV nodes by remaining depth (index = depth); from one more ply on the
/// cap doubles with each ply: a late action is left out only near the leaves, and a node far from
/// them no longer goes through tens of thousands of actions.
const LMP: [usize; 5] = [0, 20, 32, 44, 56];
/// Multiplier for the PV-node action cap.
const PV_CAP_MULT: usize = 4;
/// Root actions considered.
const ROOT_CAP: usize = 1000;
/// Actions generated (and sorted by action score) at a time at interior nodes: the first
/// batch holds one action and each next one twice as many, up to this.
const BATCH: usize = 12;
const QDEPTH: i32 = 2;
const QCAP: usize = 3;
const QCAP_LAST: usize = 2;
/// Slots of `AlphaBeta::gain_memo`, log2.
const GAIN_MEMO_BITS: u32 = 12;
/// Slots of `AlphaBeta::mated_memo`, log2.
const MATED_MEMO_BITS: u32 = 14;
/// Slots of `AlphaBeta::lone_memo`, log2.
const LONE_MEMO_BITS: u32 = 14;
/// Quiescence's sacrifice travels (first level, where the side to move has an f-sac signature
/// travel): actions looked at in node order, and searched.
const QT_GEN: usize = 8;
const QT_CAP: usize = 1;
/// Ordering bonus of a quiet move of a piece the null move's refutation captures.
const NULL_THREAT_ESCAPE: i32 = 2000;
/// Internal iterative reduction: nodes of this depth or more without a TT action lose a ply.
const IIR_DEPTH: i32 = 4;
/// Singular extension: depth from which the TT action is tested, and the margin per depth.
const SING_DEPTH: i32 = 4;
const SING_MARGIN: i32 = 100;
/// Singular extensions a line may take. Uncapped, they chained along the single-board plies
/// after an f7 sac (nearly half the TT actions there test singular) and carried a depth-10
/// search to ply 16, past the point where both timelines must be played again: that depth never
/// finished (20M nodes), while capped it ends in under 1M nodes and sees the attack (+1.6).
const SING_LINE_CAP: u8 = 3;
const LMR_MIN_DEPTH: i32 = 3;
const LMR_MIN_INDEX: usize = 4;
/// Board-rank pruning (`board_ranks`): from this many actions searched, a quiet action that
/// plays two or more boards and gives no check is skipped at non-PV nodes when the ranks of
/// its moves in their boards' orders sum to this much per board or more. (Measured at
/// many-timeline nodes: such actions are four in ten of those searched there and give 0.3% of
/// their cutoffs.)
const BOARD_RANK_MIN_INDEX: usize = 12;
const RANK_PER_BOARD: u32 = 7;
/// A combination of moves on several boards whose every move, played alone with the best moves
/// elsewhere (in the star, see `AlphaBeta::star`), scored this far below alpha is reduced a
/// ply more.
const COMBO_MARGIN: i32 = RFP_MARGIN;
/// Late root actions (by the previous iteration's order) are searched shallower from this
/// index on, and re-searched at full depth if they beat alpha.
const ROOT_LMR_MIN_INDEX: usize = 6;
/// Moves kept on a board an action creating a timeline activates (`future_parts`).
const ACTIVATED_MOVES: usize = 4;
/// Mate-threat extensions (a pass gets mated) along one line, at most.
const THREAT_EXT_MAX: u8 = 2;
/// Ordering weight of such a move: its score divided by this (a tie-break).
const FILLER_DIV: i32 = 64;
/// Hypercuboids per checking travel in the root's mate-in-one probes. Root pre-search work is
/// bounded by counts, not time, so it is the same on any machine and for any `movetime`.
const ROOT_PROBE_STEPS: u32 = 2048;
/// Root mate-in-one scan budget: the first `ROOT_SCAN_ACTIONS` actions are always tried; the
/// rest (up to `ROOT_SCAN_MORE_ACTIONS`) only within a time share: 1/`ROOT_SCAN_MORE_DIV` of the
/// optimum time capped at `ROOT_SCAN_MORE_CAP_MS` in a game, `ROOT_SCAN_ANALYSIS_MS` in analysis.
const ROOT_SCAN_ACTIONS: usize = 1024;
const ROOT_SCAN_MORE_STEPS: u32 = 1 << 18;
const ROOT_SCAN_MORE_ACTIONS: usize = 1 << 15;
const ROOT_SCAN_MORE_DIV: u64 = 12;
const ROOT_SCAN_MORE_CAP_MS: u64 = 100;
const ROOT_SCAN_ANALYSIS_MS: u64 = 1000;
/// Hypercuboids an escape search that ran out of its quick budget (`TRAVEL_MATE_STEPS`) may go
/// on to at the root: a mate has no escape, so proving it takes the whole space of them.
const MATE_RECHECK_STEPS: u32 = 4096;
/// Hypercuboids an escape search takes between looks at the clock once a deadline applies.
const MATE_CHUNK_STEPS: u32 = 256;
/// Escapes found last, replayed (checked for legality) before a new escape search is built:
/// the replies to a scan's checks are mostly the same few actions.
const ESCAPE_MEMO: usize = 16;
/// Hypercuboids `near_escape` searches around one remembered escape.
const NEAR_ESCAPE_STEPS: u32 = 8;
/// Remembered escapes `near_escape` searches around before the full escape search, at most.
const NEAR_ESCAPE_TRIES: usize = 3;
/// Positions whose escape search result is remembered (see `MateMemo`) before it is cleared.
const MATE_MEMO_CAP: usize = 1 << 18;
/// A root action's region (`no_mate_region`) is looked for only when at least two of its axes
/// play a physical move with this many alternatives (a smaller region costs more than it saves).
const REGION_MIN_MOVES: usize = 4;
const ROOT_CHECKING_SCAN_STEPS: u32 = 512;
const ROOT_CHECKING_SCAN_ACTIONS: usize = 64;
/// Hypercuboids to the first root action in the space without moves on optional boards (past
/// them the whole space is enumerated instead), and to the rest of the root actions.
const ROOT_FIRST_STEPS: u32 = 1 << 16;
const ROOT_GEN_STEPS: u32 = 1 << 20;
/// Root actions with a move on an optional board tried for a checkmate in one.
const ROOT_FUTURE_MATE_PROBE: usize = 16;
/// Root actions with a move on an optional board added when every root action loses to a
/// mate (interior nodes take up to their action cap).
const ROOT_WIDEN_CAP: usize = 512;
/// Interior nodes up to this ply (the root is 0) look for a checkmate in one by a checking
/// travel the node would search late or never (`travel_mate`).
const TRAVEL_MATE_PLY: usize = 2;
/// Hypercuboids the search for an evasion of such a check may look at (proving a mate takes
/// hundreds with many timelines; past this the check counts as no mate).
const TRAVEL_MATE_STEPS: u32 = 1024;
/// Legal completions (moves on the other boards the side to move must play) tried with each
/// checking travel of `travel_mate`. Of the mates it finds, 84% come with the first completion
/// and 98.5% within three, while every completion costs an evasion search (`is_mate`).
const TRAVEL_MATE_COMPLETIONS: usize = 3;
/// The same at the root, which has the time for more.
const ROOT_TRAVEL_MATE_COMPLETIONS: usize = 512;
/// Hypercuboids the cursor may take on a capturing travel (`optional_travels`) before it gives
/// it up (when most of its combinations with the other boards' moves are illegal, finding one
/// can take thousands).
const TRAVEL_CAPTURE_STEPS: u32 = 16;
/// Lone checking capture travels a capped node searches after its cap (`lone_check_captures`).
const LONE_CHECKS: usize = 4;
/// Hypercuboids the cursors may take between two nodes of a search with a node limit before it
/// ends as if out of nodes (`interrupt_bounded`). Searches take at most a few thousand; a node
/// with many timelines can take millions finding no legal action, which no node count stops.
const NODE_GAP_STEPS: u32 = 1 << 16;
/// Aspiration windows: from ASP_MIN_DEPTH the root searches [prev - w, prev + w], w starting at
/// ASP_WINDOW and multiplied by ASP_FAIL_MULT on each fail; past ASP_MAX_WINDOW or
/// ASP_MAX_TRIES tries, a full-window search.
const ASP_MIN_DEPTH: i32 = 2;
const ASP_WINDOW: i32 = 750;
const ASP_FAIL_MULT: i32 = 2;
const ASP_MAX_WINDOW: i32 = ASP_WINDOW * 1000 / 60;
const ASP_MAX_TRIES: i32 = 4;
/// A root action that beats the ones searched before it in an unfinished depth is reported at
/// once ("lowerbound": the rest may beat it) once the search has run this long, as Stockfish
/// reports its fail highs: the depth where a better action shows up is the slowest of all, and
/// the last depth's line would stand on screen until it ends. Shorter searches print only
/// completed depths.
const BOUND_INFO_MS: u128 = 1000;

/// Late move reduction for the `index`-th action at `depth`: 1 + ln(depth) ln(index) / 3.
#[inline]
fn lmr(depth: i32, index: usize) -> i32 {
    (1.0 + (depth.max(1) as f32).ln() * (index.max(1) as f32).ln() / 3.0) as i32
}
/// Ordering bonus of a checking semimove (above every capture).
const CHECK_BONUS: i32 = 30_000;
/// A search whose chosen root action took more than this share of an iteration's nodes, with
/// the best action stable, starts no next depth past this share of the usual time.
const ROOT_EFFORT_HIGH: f64 = 0.9;
const ROOT_EFFORT_SCALE: f64 = 0.75;
/// Reverse futility pruning: at non-PV nodes up to this depth, return the static eval when
/// it beats beta by RFP_MARGIN per ply.
const RFP_DEPTH: i32 = 2;
/// ProbCut's margin over beta (Stockfish's ~187 cp in this evaluation's units).
/// Razoring margin below alpha: base plus per depth squared (Stockfish's scale).
const RAZOR_BASE: i32 = 5600;
const RAZOR_SQ: i32 = 3200;
const PROBCUT_MARGIN: i32 = 2000;
/// Quiet-action futility margin: base plus per reduced ply (Stockfish's scale).
const FUT_BASE: i32 = 480;
const FUT_PER_PLY: i32 = 1200;
const RFP_MARGIN: i32 = 200;
/// Null move (a pass, i.e. a phantom turn): at non-PV nodes from this depth, when the static
/// eval is at least beta, search the pass with depth reduced by NMP_R + depth / NMP_DIV.
const NMP_MIN_DEPTH: i32 = 2;
const NMP_R: i32 = 2;
const NMP_DIV: i32 = 4;
/// A null move search that fails low by less than this: a real move likely holds beta, and the
/// node is searched a ply shallower (Stockfish).
const NMP_NEAR: i32 = 1000;
const DEFAULT_HASH_MB: usize = 64;
/// The evaluation's divisor when only kings can move. Kings alone can still mate across
/// timelines (a travel onto a king left in check), but those mates are found by the search and
/// are not divided; only the static terms' claims of a winning position are.
const NO_MATERIAL_DIV: i32 = 16;
/// The search watches for the draw by repetition (`docs/repetition_rule.md`) only when the
/// game's own last positions already go this many times round a loop.
const REP_WATCH: usize = 3;
/// `present_behind`: what holding the present costs and how much less per turn it is behind
/// (100 = 4800).
const BEHIND_COST: i32 = 2160;
const BEHIND_TURN: i32 = 192;
/// Static evaluations are kept within +-EVAL_MAX, well clear of mate scores.
const EVAL_MAX: i32 = 20000;
/// History entries stay within plus or minus this (gravity, `on_cutoff`).
const HISTORY_MAX: i32 = 16384;
/// Low-ply history (Stockfish's): plies 1 to this, the most expensive nodes, also keep a
/// history of their own, cleared each search, that orders their quiet semimoves with weight
/// 4 / (ply + 1).
const LOW_PLIES: usize = 3;
/// Continuation history: weights (/1024) of the 1-ply (opponent's last action) and 2-ply (own
/// previous action) follow-ups, and the divisor that brings them to butterfly-history units.
const CONT_WEIGHTS: [i32; 2] = [1024, 712];
const CONT_DIV: i32 = 8;
/// Follow-up keys: 16 piece slots x 64 board-local squares.
const KEY_BITS: usize = 10;
/// No continuation-history row.
const NO_ROW: u32 = u32::MAX;
const NO_CONT: [u32; 2] = [NO_ROW; 2];
/// No follow-up key: no previous action (the root's parent, a null move).
const NO_KEY: u16 = u16::MAX;

/// How far the search for a checkmate in one goes (`MateVerify` option, `MateVerify::Auto` by
/// default): in a game a share of the move's time, in an analysis a few seconds.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MateVerify {
    /// A game: the first `ROOT_SCAN_ACTIONS` actions, then 1/12 of the optimum time (at most
    /// 100 ms). An analysis (no clock): `ROOT_SCAN_ANALYSIS_MS`.
    #[default]
    Auto,
    /// Deterministic diagnostics: `ROOT_SCAN_ACTIONS` actions, `ROOT_SCAN_MORE_STEPS`
    /// hypercuboids per enumeration, and `MATE_RECHECK_STEPS` per escape recheck.
    /// No local wall-clock deadline; the search's stop flag and overall deadline still apply.
    Counted,
    /// That many milliseconds past the counted part (in a game at most a quarter of the optimum).
    Millis(u64),
    /// Every legal action, however long it takes (in a game: a quarter of the optimum).
    Exhaustive,
}

impl MateVerify {
    /// From an option value: `auto`, `exhaustive`, milliseconds, or the integer coding
    /// (0 auto, negative exhaustive, positive milliseconds).
    pub fn from_option(v: &OptionValue) -> Option<MateVerify> {
        match v {
            OptionValue::Str(s) if s.eq_ignore_ascii_case("auto") => Some(MateVerify::Auto),
            OptionValue::Str(s) if s.eq_ignore_ascii_case("counted") => Some(MateVerify::Counted),
            OptionValue::Str(s) if s.eq_ignore_ascii_case("exhaustive") => Some(MateVerify::Exhaustive),
            OptionValue::Str(s) => s.trim().parse::<i64>().ok().map(Self::from_int),
            OptionValue::Int(n) => Some(Self::from_int(*n)),
            OptionValue::Float(f) if f.is_finite() => Some(Self::from_int(*f as i64)),
            _ => None,
        }
    }

    fn from_int(n: i64) -> MateVerify {
        match n {
            0 => MateVerify::Auto,
            n if n < 0 => MateVerify::Exhaustive,
            n => MateVerify::Millis(n as u64),
        }
    }
}

/// What a scan of the legal actions for a checkmate in one may do.
#[derive(Clone, Copy, Debug)]
struct MateBudget {
    /// The first this many actions are tried whatever the time.
    free: usize,
    /// Most actions tried.
    actions: usize,
    /// Hypercuboids each of the two enumerations may look at.
    steps: u32,
    /// Past `free` actions the scan goes on only until then.
    deadline: Option<Instant>,
}

/// How a scan ended.
#[derive(Debug)]
enum ScanEnd {
    Found(MoveSeq),
    /// Every legal action was tried and each is proven no mate: there is no checkmate in one.
    Exhausted,
    /// The budget ran out after `tried` distinct actions, `unresolved` of them checks whose
    /// escape search ran out too (possible mates).
    OutOfBudget { tried: usize, unresolved: usize },
}

/// Hashes of `u64` position keys (already uniformly distributed) as they are.
#[derive(Default, Clone, Copy)]
struct KeyHasher(u64);

impl std::hash::Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u64 keys")
    }
    fn write_u64(&mut self, k: u64) {
        self.0 = k;
    }
}

type KeyBuild = std::hash::BuildHasherDefault<KeyHasher>;

/// The actions a node has already searched or set aside (`pre_tried`): a list, indexed by a
/// hash of the moves once it is long (a node enumerating its whole action space sets aside
/// hundreds of travels, and each action generated after them was compared with every one).
#[derive(Default)]
struct Tried {
    list: Vec<MoveSeq>,
    /// Move hashes of `list`, once it is longer than `TRIED_SCAN`.
    keys: std::collections::HashSet<u64, KeyBuild>,
}

/// Lengths of `Tried` searched by a plain scan.
const TRIED_SCAN: usize = 16;

impl Tried {
    fn key(a: &MoveSeq) -> u64 {
        let mut h = 0x9e3779b97f4a7c15u64;
        for m in a.iter() {
            h = (h ^ ((m.from.0 as u64) << 32 | m.to.0 as u64)).wrapping_mul(0xbf58476d1ce4e5b9);
            h ^= h >> 31;
        }
        h
    }
    fn push(&mut self, a: MoveSeq) {
        if self.list.len() >= TRIED_SCAN {
            if self.keys.is_empty() {
                self.keys.extend(self.list.iter().map(Self::key));
            }
            self.keys.insert(Self::key(&a));
        }
        self.list.push(a);
    }
    fn contains(&self, a: &MoveSeq) -> bool {
        if self.list.len() > TRIED_SCAN && !self.keys.contains(&Self::key(a)) {
            return false;
        }
        self.list.contains(a)
    }
}

/// State shared by a node's mate-in-one scans: positions already reached (skipped when seen
/// again) and checks whose escape search ran out (retried with larger budgets).
#[derive(Default)]
struct ScanMemo {
    seen: std::collections::HashSet<u64, KeyBuild>,
    pending: Vec<MoveSeq>,
}

/// Whether the side to move has a legal action, as far as the hypercuboids looked at show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Evasion {
    Yes,
    No,
    /// The budget ran out before one was found.
    Unknown,
}

/// Escape search results by position (`State::hash`): proven ones, and the budget a search
/// that ran out had (a smaller one would run out too), so the same check met again (the
/// probes, the scans, the next iteration's interior nodes) costs a lookup.
#[derive(Default)]
struct MateMemo {
    map: std::collections::HashMap<u64, (Evasion, u32), KeyBuild>,
}

impl MateMemo {
    fn get(&self, key: u64, steps: u32) -> Option<Evasion> {
        match self.map.get(&key) {
            Some(&(Evasion::Unknown, tried)) if tried >= steps => Some(Evasion::Unknown),
            Some(&(Evasion::Unknown, _)) | None => None,
            Some(&(e, _)) => Some(e),
        }
    }
    fn put(&mut self, key: u64, e: Evasion, steps: u32) {
        if self.map.len() >= MATE_MEMO_CAP {
            self.map.clear();
        }
        self.map.insert(key, (e, steps));
    }
}

/// `travel_mate` results of interior nodes by position (and whether its checking travels were
/// asked for), for this search: each iteration reaches the same nodes near the root again.
#[derive(Default)]
struct TravelMemo {
    map: std::collections::HashMap<u64, (Option<MoveSeq>, Vec<MoveSeq>), KeyBuild>,
}

/// Positions a travel memo holds before it starts over.
/// (priority, departure axis, departure coordinate, arrival axis, arrival coordinate)
type OptionalTravel = (i32, usize, Index, usize, Index);

#[derive(Default)]
struct OptionalTravelBufs {
    optional: Vec<usize>,
    captures: Vec<OptionalTravel>,
    quiet: Vec<OptionalTravel>,
    /// (hypercuboid of the search space, its optional axes that cannot pass)
    bases: Vec<(usize, u64)>,
    front: Vec<Hc>,
}

/// Hypercuboids a quiescence evasion search spends looking for the next distinct defence.
const DEFENCE_STEPS: u32 = 64;

/// The clock's instability factor where most root actions are mated but not the best.
/// The clock's instability factor when the root is in check at two moves in a row.
const CHECK_STREAK_TIME: f64 = 1.3;
/// The clock's instability factor while the best root action creates a timeline.
const BRANCH_TIME: f64 = 1.2;

/// History per ply of late-move reduction (see `stat` in `negamax`).
const HIST_LMR_DIV: i32 = 10_000;

/// SEE pruning of quiet actions: the exchange loss allowed per squared ply of reduced depth,
/// and at least (see `negamax`).
const SEE_QUIET: i32 = 30;
const SEE_QUIET_MIN: i32 = 100;

/// Capture history below which a new capture set is reduced a ply (see `negamax`).
const CAP_LMR: i32 = 4000;
/// Capture history per ply of late-move reduction of a repeated capture set.
const CAP_HIST_LMR_DIV: i32 = 5000;

const NARROW_TIME: f64 = 1.7;

const TRAVEL_MEMO_CAP: usize = 1 << 14;

impl TravelMemo {
    fn key(hash: u64, checks: bool) -> u64 {
        hash ^ if checks { 0x9e37_79b9_7f4a_7c15 } else { 0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Bound {
    /// An unused slot.
    Empty = 0,
    Exact,
    Lower,
    Upper,
}

/// All-zero bytes are an empty entry.
struct TtEntry {
    key: u64,
    depth: i16,
    bound: Bound,
    /// A mate `score` is proven (see `AlphaBeta::proven`).
    proven: bool,
    /// The search that last wrote it (`TtTable::new_search`), for replacement.
    generation: u8,
    /// The position was searched as a PV node, or its entry said so (Stockfish's ttPv).
    was_pv: bool,
    score: i32,
    action: MoveSeq,
}

/// Slots per bucket: a position may sit in any slot of its bucket, and a store replaces the
/// bucket's least valuable entry (shallow, or from an older search), so the deep entries of
/// the lines a search keeps returning to survive the many shallow ones that pass through
/// (several threads write several times as many). As in HydroChess and Stockfish: an entry
/// a probe uses becomes current again, and a store of the same position keeps a much deeper
/// bound of this search (whose mate bounds decay a ply each time, so a stale one gives way).
const TT_BUCKET: usize = 4;

/// One table slot: an entry and its lock. All-zero bytes are an empty, unlocked slot.
struct TtSlot {
    /// Held while the entry is read or written, since actions may live on the heap (see
    /// `acquire`).
    lock: AtomicBool,
    entry: UnsafeCell<TtEntry>,
}

impl TtSlot {
    /// Take the slot's lock, waiting for another thread to let go of it (it is held only to
    /// copy one entry): a probe or store skipping a held slot could miss the position or put a
    /// second entry for it in the bucket.
    #[inline]
    fn acquire(&self) {
        while self.lock.swap(true, Ordering::Acquire) {
            std::hint::spin_loop();
        }
    }
}

/// The transposition table, shared by every search thread: zero-allocated, so creating or
/// clearing it costs nothing until slots are used.
struct TtTable {
    slots: Vec<TtSlot>,
    /// Some stored action spilled to the heap (entries then need dropping one by one).
    spilled: AtomicBool,
    /// Counts searches (`new_search`): stamped on the entries they write.
    generation: std::sync::atomic::AtomicU8,
    /// With several threads: see `FailLow`.
    fail_lows: std::sync::OnceLock<Vec<FailLow>>,
    /// With several threads: the late actions being searched now (`busy_key`). A thread coming to
    /// one puts it off until its other actions are done, and then takes its result from
    /// `fail_lows` (after Tom Kerrigan's simplified ABDADA). Else all walk the tree alike.
    busy: std::sync::OnceLock<Vec<std::sync::atomic::AtomicU64>>,
    /// With several threads: the deepest iteration one of them finished in this search, and its
    /// result. The others drop theirs of that depth and go on from it: with each finishing every
    /// depth alone, their trees drifted apart (4 threads searched twice the nodes of one).
    done_depth: std::sync::atomic::AtomicI32,
    done: std::sync::Mutex<Option<FinishedDepth>>,
}

/// The root's state after a finished iteration (see `TtTable::done`).
#[derive(Clone)]
struct FinishedDepth {
    /// Best first, with their `scores`.
    roots: Vec<(i32, MoveSeq)>,
    scores: Vec<i32>,
    roots_complete: bool,
    root_widened: bool,
    lost_widened: bool,
    best: (i32, MoveSeq, bool),
    pv: Vec<MoveSeq>,
    /// The share of its nodes the best action took (for the clock).
    effort: f64,
}

/// Slots of `TtTable::busy`, log2.
const BUSY_BITS: u32 = 15;

/// The key of action `act` searched to `depth` from the position `key`.
fn busy_key(key: u64, act: &MoveSeq, depth: i32) -> u64 {
    (key ^ Tried::key(act).rotate_left(23) ^ depth as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1
}

/// A fail low another thread may use: a node's that left actions unsearched (the action cap,
/// pruning; the table proper does not keep those, as one thread's own later visits must not trust
/// them), or a single action's (`busy_key`). Another thread would leave out the same actions, so
/// it takes the result instead of repeating the work. Lock-free: `key` is stored xored with
/// `data`, so a torn entry never matches.
#[derive(Default)]
struct FailLow {
    key: std::sync::atomic::AtomicU64,
    /// Score, depth, thread and generation, from the lowest bits up (32, 8, 16 and 8 bits).
    data: std::sync::atomic::AtomicU64,
}

/// Slots of `TtTable::fail_lows`, log2 (16 MB).
const FAIL_LOW_BITS: u32 = 20;

// SAFETY: an entry is only accessed by the thread holding its slot's lock.
unsafe impl Sync for TtTable {}
unsafe impl Send for TtTable {}

impl TtTable {
    fn new(mb: usize) -> Self {
        Self::with_len(((mb << 20) / 64).next_power_of_two())
    }

    /// An empty table of `n` slots (at least one bucket's worth), or, when that much can't be
    /// had, the largest half, quarter... of it that can: the browser build (wasm32) can make no
    /// block of 2 GB or more, nor grow past its memory's maximum, and a Hash it couldn't
    /// allocate used to panic the engine. Halving keeps the length a power of two (the bucket mask).
    fn with_len(n: usize) -> Self {
        let mut n = n.max(TT_BUCKET);
        loop {
            if let Ok(layout) = std::alloc::Layout::array::<TtSlot>(n) {
                // SAFETY: an all-zero `TtSlot` is valid (unlocked, empty bound, empty inline
                // action), and the block is allocated with the layout `Vec` uses for this capacity.
                let p = unsafe { std::alloc::alloc_zeroed(layout) as *mut TtSlot };
                if !p.is_null() {
                    let slots = unsafe { Vec::from_raw_parts(p, n, n) };
                    return TtTable { slots, spilled: AtomicBool::new(false), generation: std::sync::atomic::AtomicU8::new(0), fail_lows: std::sync::OnceLock::new(), busy: std::sync::OnceLock::new(), done_depth: Default::default(), done: Default::default() };
                }
                if n <= TT_BUCKET {
                    std::alloc::handle_alloc_error(layout);
                }
            }
            n /= 2;
        }
    }

    fn len(&self) -> usize {
        self.slots.len()
    }

    /// A new search starts: entries written before it count as older when replacing.
    fn new_search(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// A search with several threads starts.
    fn start_sharing(&self) {
        self.done_depth.store(0, Ordering::Relaxed);
        *self.done.lock().expect("no thread panics holding it") = None;
        self.fail_lows.get_or_init(|| (0..1usize << FAIL_LOW_BITS).map(|_| FailLow::default()).collect());
        self.busy.get_or_init(|| (0..1usize << BUSY_BITS).map(|_| Default::default()).collect());
    }

    #[inline]
    fn is_busy(&self, k: u64) -> bool {
        self.busy.get().is_some_and(|b| b[(k >> (64 - BUSY_BITS)) as usize].load(Ordering::Relaxed) == k)
    }

    /// Marks the action `k` as being searched, or (`on` false) as done.
    #[inline]
    fn set_busy(&self, k: u64, on: bool) {
        if let Some(b) = self.busy.get() {
            let e = &b[(k >> (64 - BUSY_BITS)) as usize];
            if on {
                e.store(k, Ordering::Relaxed);
            } else if e.load(Ordering::Relaxed) == k {
                e.store(0, Ordering::Relaxed);
            }
        }
    }

    /// The score another thread's capped search of `key` to `depth` or deeper failed low with.
    #[inline]
    fn fail_low(&self, key: u64, depth: i32, thread: usize) -> Option<i32> {
        let e = &self.fail_lows.get()?[(key >> (64 - FAIL_LOW_BITS)) as usize];
        let d = e.data.load(Ordering::Relaxed);
        let fresh = (d >> 32) as i8 as i32 >= depth && (d >> 40) as u16 as usize != thread && (d >> 56) as u8 == self.generation.load(Ordering::Relaxed);
        (fresh && e.key.load(Ordering::Relaxed) ^ d == key).then_some(d as u32 as i32)
    }

    #[inline]
    fn store_fail_low(&self, key: u64, depth: i32, score: i32, thread: usize) {
        if let Some(t) = self.fail_lows.get() {
            let d = score as u32 as u64 | (depth as u8 as u64) << 32 | (thread as u16 as u64) << 40 | (self.generation.load(Ordering::Relaxed) as u64) << 56;
            let e = &t[(key >> (64 - FAIL_LOW_BITS)) as usize];
            e.key.store(key ^ d, Ordering::Relaxed);
            e.data.store(d, Ordering::Relaxed);
        }
    }

    /// The stored score of `key` when it refutes a node searched to `depth` with `beta`.
    #[inline]
    fn cutoff(&self, key: u64, depth: i32, beta: i32) -> Option<i32> {
        self.probe(key, |e| (e.depth as i32 >= depth && matches!(e.bound, Bound::Lower | Bound::Exact) && e.score >= beta && e.score.abs() < MATE - 1000).then_some(e.score)).flatten()
    }

    /// The score above `alpha`, with its action, that a search of `key` to `depth` or deeper
    /// already reached.
    fn raised(&self, key: u64, depth: i32, alpha: i32) -> Option<(i32, MoveSeq)> {
        self.probe(key, |e| {
            let holds = e.depth as i32 >= depth && matches!(e.bound, Bound::Lower | Bound::Exact) && e.score > alpha && e.score.abs() < MATE - 1000;
            (holds && !e.action.is_empty()).then(|| (e.score, e.action.clone()))
        })
        .flatten()
    }

    /// The slots of `key`'s bucket.
    #[inline]
    fn bucket(&self, key: u64) -> &[TtSlot] {
        let first = (key as usize) & (self.slots.len() / TT_BUCKET - 1);
        &self.slots[first * TT_BUCKET..(first + 1) * TT_BUCKET]
    }

    /// Run `f` on the entry for `key` under its slot's lock: None when no slot of its bucket
    /// holds the position (or the one that does is locked by another thread).
    #[inline]
    fn probe<R>(&self, key: u64, f: impl FnOnce(&TtEntry) -> R) -> Option<R> {
        let mut f = Some(f);
        for slot in self.bucket(key) {
            slot.acquire();
            // SAFETY: the lock gives this thread exclusive access to the entry.
            let e = unsafe { &mut *slot.entry.get() };
            let r = if e.bound != Bound::Empty && e.key == key {
                e.generation = self.generation.load(Ordering::Relaxed);
                f.take().map(|f| f(e))
            } else {
                None
            };
            slot.lock.store(false, Ordering::Release);
            if r.is_some() {
                return r;
            }
        }
        None
    }

    /// Store `action` in an entry: a heap block an earlier long action left is freed when this
    /// one fits inline, or the table's memory grew past Hash by a block per slot that ever held
    /// a long action (every slot, over a long many-timeline analysis).
    #[inline]
    fn set_action(dst: &mut MoveSeq, action: &MoveSeq) {
        if dst.spilled() && action.len() <= crate::core::action::SEQ_INLINE {
            *dst = MoveSeq::new();
        }
        dst.assign_seq(action);
    }

    fn store(&self, key: u64, depth: i32, bound: Bound, score: i32, proven: bool, action: &MoveSeq, was_pv: bool) {
        let generation = self.generation.load(Ordering::Relaxed);
        let bucket = self.bucket(key);
        // The slot holding the position if any, else the least valuable: empty first, then the
        // shallowest counting each search of age as `TT_AGE_PLIES` plies.
        let (mut target, mut target_value, mut same) = (None, i32::MAX, false);
        for (i, slot) in bucket.iter().enumerate() {
            slot.acquire();
            // SAFETY: the lock gives this thread exclusive access to the entry.
            let e = unsafe { &*slot.entry.get() };
            let value = if e.bound == Bound::Empty {
                i32::MIN
            } else {
                // A search of age costs 8 plies, as in Stockfish and Apeiron; a proven mate of
                // this search is worth more than any depth (an older one ages like the rest).
                let age = generation.wrapping_sub(e.generation) as i32;
                e.depth as i32 + 3 - 8 * age + if age == 0 && e.proven && e.score.abs() >= MATE - 1000 { 1000 } else { 0 }
            };
            let hit = e.bound != Bound::Empty && e.key == key;
            slot.lock.store(false, Ordering::Release);
            if hit {
                (target, same) = (Some(i), true);
                break;
            }
            if value < target_value {
                (target, target_value) = (Some(i), value);
            }
        }
        let Some(i) = target else { return };
        let slot = &bucket[i];
        slot.acquire();
        // SAFETY: the lock gives this thread exclusive access to the entry.
        let e = unsafe { &mut *slot.entry.get() };
        // The same position keeps a much deeper bound of this search unless this one is exact;
        // it takes the new action, and a kept mate bound loses a ply.
        let keep = same && e.key == key && e.generation == generation && bound != Bound::Exact && !proven && depth <= e.depth as i32 - 4;
        // A proven mate of the position stays until another proof replaces it: an unproven
        // result, however deep, may only have missed the line.
        let proof_kept = same && e.key == key && e.proven && e.score.abs() >= MATE - 1000 && !proven;
        if proof_kept {
        } else if keep {
            e.was_pv |= was_pv;
            Self::set_action(&mut e.action, action);
            if e.action.spilled() && !self.spilled.load(Ordering::Relaxed) {
                self.spilled.store(true, Ordering::Relaxed);
            }
            if e.depth >= 5 && e.bound != Bound::Exact && e.score.abs() >= MATE - 1000 {
                e.depth -= 1;
            }
        } else {
            e.key = key;
            e.depth = depth as i16;
            e.bound = bound;
            e.proven = proven;
            e.generation = generation;
            e.was_pv = was_pv;
            e.score = score;
            Self::set_action(&mut e.action, action);
            if e.action.spilled() && !self.spilled.load(Ordering::Relaxed) {
                self.spilled.store(true, Ordering::Relaxed);
            }
        }
        slot.lock.store(false, Ordering::Release);
    }
}

impl Drop for TtTable {
    fn drop(&mut self) {
        if !*self.spilled.get_mut() {
            // SAFETY: no entry owns heap memory, so nothing is leaked by skipping their drops.
            unsafe { self.slots.set_len(0) };
        }
    }
}

/// Search nodes of one helper thread, published for the main thread's node count. Each
/// sits on its own cache lines, so publishing never bounces a line between threads.
#[repr(align(128))]
#[derive(Default)]
struct NodeCounter(AtomicU64);

/// Where the main thread's last search left its root, for a search with `Limits::resume` of
/// the same position (as Apeiron's analysis resumes a deeper search).
#[derive(Clone)]
struct SearchResume {
    hash: u64,
    /// Root actions, best first, as the last completed iteration ordered them.
    roots: Vec<(i32, MoveSeq)>,
    roots_complete: bool,
    completed_depth: i32,
    best: MoveSeq,
    score: i32,
    proven: bool,
    /// The line of `best` (the triangular PV, see `iterate`).
    pv: Vec<MoveSeq>,
    /// `MultiPV` of that search, and its lines (empty at 1).
    multipv: usize,
    lines: Vec<PvLine>,
}

/// One MultiPV line: an exact root score and its line (the root action first).
type PvLine = (i32, Vec<MoveSeq>);

/// One depth of the MultiPV root search (`AlphaBeta::multipv_pass`).
struct MultiPass {
    /// The best exact score, its action and whether a mate score is proven.
    best: Option<(i32, MoveSeq, bool)>,
    best_pv: Vec<MoveSeq>,
    /// Every root score is proven (and the roots are complete).
    all_proven: bool,
    /// Each searched action's score, in root order.
    scores: Vec<i32>,
    /// The best `MultiPV` exact lines, best first.
    lines: Vec<PvLine>,
}

/// One thread's search result, for the vote between threads.
#[derive(Clone, Debug)]
struct ThreadResult {
    best: MoveSeq,
    score: i32,
    /// A mate `score` is proven (see `AlphaBeta::proven`).
    proven: bool,
    /// Deepest iteration the thread finished (0: none, and then it does not vote).
    completed_depth: i32,
    /// Principal variation of `best` (the search's own, from the triangular PV table).
    pv: Vec<MoveSeq>,
    pv_len: usize,
    nodes: u64,
    thread_id: usize,
    /// With `MultiPV` above 1: the lines of the last completed depth, best first (else empty).
    lines: Vec<PvLine>,
}

/// Picks the thread result to play by Stockfish-style voting, weighted by score and depth.
/// The fastest proven mate wins outright; a loss is never switched to; threads that finished
/// no iteration do not vote.
fn select_best_thread(results: &[ThreadResult]) -> usize {
    let finished = |r: &ThreadResult| r.completed_depth > 0;
    let proven_win = |r: &ThreadResult| r.proven && r.score > MATE - 1000;
    let is_loss = |v: i32| v < -(MATE - 1000);
    let min_score = results.iter().filter(|r| finished(r)).map(|r| r.score).min().unwrap_or(0);
    // Every thread has a say of 14 centipawns (48 internal units each) before its score counts:
    // with next to none, one thread's too hopeful score outvotes all the others.
    let value = |r: &ThreadResult| (r.score - min_score + 14 * 48) as i64 * r.completed_depth as i64;
    let vote = |m: &MoveSeq| -> i64 { results.iter().filter(|r| finished(r) && r.best == *m).map(value).sum() };
    // Prefer threads with a non-truncated PV on exact vote ties.
    let with_pv = |r: &ThreadResult| value(r) * (r.pv_len > 2) as i64;
    // With no finished thread at all, the main thread's fallback action stands.
    let mut best_idx = results.iter().position(|r| r.thread_id == 0).unwrap_or(0);
    for (i, r) in results.iter().enumerate() {
        let best = &results[best_idx];
        if !finished(r) {
            continue;
        }
        if !finished(best) {
            best_idx = i;
            continue;
        }
        let (best_vote, new_vote) = (vote(&best.best), vote(&r.best));
        if proven_win(best) {
            if proven_win(r) && r.score > best.score {
                best_idx = i;
            }
        } else if is_loss(best.score) {
            if r.score > best.score {
                best_idx = i;
            }
        } else if proven_win(r) || (!is_loss(r.score) && (new_vote > best_vote || (new_vote == best_vote && with_pv(r) > with_pv(best)))) {
            best_idx = i;
        }
    }
    best_idx
}

const KNOWN_EVAL: u8 = 1;
const KNOWN_CHECK: u8 = 2;
const IN_CHECK: u8 = 4;
const KNOWN_BITS: u32 = 16;

#[derive(Clone, Copy, Default)]
struct KnownSlot {
    key: u64,
    eval: i32,
    flags: u8,
}

/// Static evaluation and in-check status by position hash (direct-mapped; a hit is a full
/// key match, as in the transposition table).
struct KnownCache {
    slots: Vec<KnownSlot>,
}

impl KnownCache {
    fn new() -> Self {
        KnownCache { slots: vec![KnownSlot::default(); 1 << KNOWN_BITS] }
    }

    #[inline(always)]
    fn slot(&self, key: u64) -> usize {
        (key >> (64 - KNOWN_BITS)) as usize
    }

    /// Update slot `i` for `key` (starting it afresh when it held another position).
    #[inline(always)]
    fn store(&mut self, i: usize, key: u64, f: impl FnOnce(&mut KnownSlot)) {
        let e = &mut self.slots[i];
        if e.key != key || e.flags == 0 {
            *e = KnownSlot { key, eval: 0, flags: 0 };
        }
        f(e);
    }

    fn clear(&mut self) {
        self.slots.fill(KnownSlot::default());
    }
}

pub struct AlphaBeta {
    /// Static ordering scores of boards' physical moves, by `HcInfo::phys_tag` (see
    /// `PhysStatic`).
    phys_static: std::cell::RefCell<Vec<PhysStaticSlot>>,
    hce: hce::Weights,
    /// Exchange values for the per-board capture search at quiescent leaves.
    local_vals: super::local::Values,
    /// The same on a lone active 8x8 timeline (`local::values_lone`).
    local_vals1: super::local::Values,
    /// Shared with the helper threads.
    tt: Arc<TtTable>,
    history: Vec<i32>,
    killers: Vec<[Option<MoveSeq>; 2]>,
    /// Per ply, the last action that cut with a mate score: a mating attack recurs across
    /// sibling subtrees (it ignores the other boards' moves), and two ordinary cutoffs push it
    /// out of the killers.
    mate_killers: Vec<Option<MoveSeq>>,
    /// The semimove of the last cutting action per exact board (`board_key` of the board it
    /// left), see `board_reply`.
    board_cuts: Vec<(u64, FullMove)>,
    /// The move that cut on the entry's board before `board_cuts`' (valid while its key matches).
    board_cuts2: Vec<FullMove>,
    /// Per ply: the last evasion that failed high in quiescence (tried before building).
    qkillers: Vec<Option<MoveSeq>>,
    /// The quiescence killer before `qkillers`' one (another action), per ply.
    qkillers2: Vec<Option<MoveSeq>>,
    nodes: u64,
    deadline: Option<Instant>,
    node_limit: Option<u64>,
    aborted: bool,
    stop_ptr: *const AtomicBool,
    /// Whether the mate score the last `negamax`/`qsearch` returned is a proven forced mate
    /// (nothing pruned on the losing side). Only meaningful for mate scores; never steers search.
    proven: bool,
    /// Singular-extension search: the TT action it excludes and the key of its node.
    excluded: Option<MoveSeq>,
    excl_key: u64,
    /// The ply right after a null move (no second null move there).
    null_child: usize,
    /// The semimoves of the quiet actions searched at each ply's node so far (penalized when
    /// another action cuts; see `TriedQuiets`).
    quiets: Vec<TriedQuiets>,
    /// Capture history (indexed as `history`): how often a capture cut, for ordering captures.
    cap_history: Vec<i32>,
    /// The butterfly history's half for the node being searched: 1 << 17 in check (evasions
    /// learn apart from ordinary moves), else 0. Set on entry, restored on return.
    hist_chk: usize,
    /// The node's ply if it has a low-ply history, else 0. Set and restored as `hist_chk`.
    low_ply: usize,
    /// The low-ply histories, each indexed as `history` without `hist_chk`'s bits.
    low_history: Vec<i32>,
    /// Continuation history: by follow-up (1 or 2 plies back), side to move, the follow-up
    /// key of that earlier action and the follow-up key of a quiet semimove.
    cont_history: Vec<i16>,
    /// Per ply: the follow-up key (`action_key`) of the action searched from that ply.
    prev_keys: Vec<u16>,
    /// Per ply: the butterfly-history slots of the quiet action searched from that ply (empty
    /// for a tactical one, a null move or the root's parent), rewarded when its reply fails low.
    prior_quiet: Vec<Vec<usize>>,
    /// Per ply: the late-move reduction the node is being searched with (0: none).
    hind_r: Vec<i32>,
    /// Per ply: the history score (`stat` of the main loop) of the quiet action that led to
    /// the node, 0 after anything else (Stockfish's `(ss - 1)->statScore`).
    parent_stat: Vec<i32>,
    /// Per ply: the node's ttPv flag (a fail-low child inherits it).
    pv_flag: Vec<bool>,
    /// Per ply: the node's static evaluation, when it reduces late actions (else `i32::MIN`).
    node_eval: Vec<i32>,
    /// Timelines in the multiverse at each ply's node (`lines_at[ply - 1]` is the parent's).
    lines_at: Vec<i32>,
    /// The capture-history slots of the tactical actions searched at each ply's node so far, with
    /// how many times (penalized when another one cuts; see `TriedCaptures`).
    tacticals: Vec<TriedCaptures>,
    /// Per-node buffers, reused down the recursion.
    #[allow(clippy::vec_box)] // popped and pushed per node: moving a pointer, not the buffers
    bufs: Vec<Box<NodeBufs>>,
    /// Evaluation terms of recently seen boards.
    terms: Box<hce::TermCache>,
    /// The iteration being searched, which ends when another thread finishes it (several
    /// threads, one line; else past any depth), and whether that ended it.
    shared_depth: i32,
    overtaken: bool,
    /// Whether the position the next `negamax` call searches is in check, when known.
    known_check: Option<bool>,
    /// Calls of `check_abort` (see there).
    clock_skips: u32,
    /// Static evaluations and in-check status of recently seen positions.
    known: KnownCache,
    /// `local::best_capture` of recently seen boards, by their `board_key` (direct-mapped; a
    /// hit is a full key match).
    gain_memo: Vec<(u64, i32, Option<(u8, u8)>)>,
    /// Positions in check with no legal action, proven by the evasion search (the proof is
    /// the same every time: they are mated again without building the evasions).
    mated_memo: Vec<u64>,
    /// `lone_mate`'s line storage.
    lone_buf: CheckBuf,
    /// Positions without a `lone_mate` (as `mated_memo`).
    lone_memo: Vec<u64>,
    /// The board NNUE that replaces the handcrafted evaluation at full strength (`EvalFile`),
    /// and its board embeddings.
    nnue: Option<Arc<super::nnue::Model>>,
    nnue_cache: Box<super::nnue::Cache>,
    /// The network's share of the evaluation in percent (`EvalBlend`), the handcrafted
    /// evaluation the rest.
    nnue_blend: i32,
    /// The score (internal units, side to move) of the last `find_best_move`.
    last_score: i32,
    /// Whether that score, a mate score, is proven (see `proven`).
    last_proven: bool,
    /// The main thread's last search, for a resumed one.
    resume: Option<SearchResume>,
    /// The checking moves of each root action that gives check with other moves beside them
    /// (an interior node's `check_part`): from the root's generation, shared with the helpers.
    root_checks: Arc<std::collections::HashMap<MoveSeq, Vec<FullMove>>>,
    /// Search threads (`Threads`), this one included.
    threads: usize,
    /// `MultiPV`: root lines searched exactly and reported (1: the plain search).
    multipv: usize,
    /// `OwnBook`: play a book action (`book::Book::theory`) without searching when the root
    /// is a book position with one.
    own_book: bool,
    /// Root actions playing any of these moves are not searched (`set_root_exclude`).
    root_exclude: Vec<FullMove>,
    /// Only root actions this allows are searched (`set_root_require`).
    root_require: Option<RootRequire>,
    /// How far the search for a checkmate in one goes (`MateVerify`).
    mate_verify: MateVerify,
    /// Hypercuboids an escape search that ran out of `TRAVEL_MATE_STEPS` may go on to (0: none;
    /// the root's search sets it for its probes, see `is_mate`).
    mate_recheck: u32,
    /// Escapes found last, most recent first (see `ESCAPE_MEMO`).
    escapes: Vec<MoveSeq>,
    /// Escape search results by position.
    mate_memo: MateMemo,
    travel_memo: TravelMemo,
    /// `optional_travels`' buffers (kept for their storage).
    ot: OptionalTravelBufs,
    /// The last clock search's score (the side to move's view, no mate): where this move's
    /// falling-score factor starts.
    prev_move_score: Option<i32>,
    /// The root was in check at the main thread's previous move (see `iterate`'s clock).
    prev_root_check: bool,
    /// Checking sacrifice travels extended on the line to each ply (see `sac_ext`).
    sac_exts: Vec<u8>,
    /// Singular extensions on the line to each ply (see `SING_LINE_CAP`).
    sing_exts: Vec<u8>,
    skill_level: u8,
    /// `SacBot` (testing): play an f-sac signature travel (`sac::signature_travels`) whenever
    /// one is legal, without a search: the opponent of the sac gauntlet.
    sac_bot: bool,
    /// Lazy SMP helper threads (started by the first search that needs them).
    helpers: Vec<Helper>,
    /// Nodes of the helpers in the last search.
    helper_nodes: u64,
    /// Helpers whose results the last search collected.
    helper_results: usize,
    /// 0 for the main thread; helpers count from 1.
    thread_id: usize,
    /// This search runs on several threads, which split the work (see `TtTable::busy`).
    smp: bool,
    /// A helper publishes its node count here (null for the main thread).
    nodes_out: *const AtomicU64,
    /// Triangular PV table: `pv_rows[ply][..pv_lens[ply]]` is the best line from the node at
    /// `ply`. Each node clears its row on entry; only PV nodes fill it.
    pv_rows: Vec<Vec<MoveSeq>>,
    pv_lens: Vec<usize>,
    /// Per ply of the line being searched: 1 where that node was extended for a mate threat.
    threat_ext: Vec<u8>,
    /// Fail highs at each ply since the parent's move loop began (Stockfish's `cutoffCnt`).
    cutoff_cnt: Vec<u32>,
    /// `State::repetition_key` of the game's positions (oldest first) followed by those of the
    /// current search path, for the draw by repetition (`docs/repetition_rule.md`). Empty unless
    /// the game is already in a loop (`REP_WATCH`), and then the search does no repetition work.
    rep: Vec<u64>,
}

// The raw stop and node-count pointers are only dereferenced during a search, while what
// they point to is alive.
unsafe impl Send for AlphaBeta {}

impl Default for AlphaBeta {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn mate_to_tt(score: i32, ply: usize) -> i32 {
    if score > MATE - 1000 {
        score + ply as i32
    } else if score < -MATE + 1000 {
        score - ply as i32
    } else {
        score
    }
}
#[inline]
fn mate_from_tt(score: i32, ply: usize) -> i32 {
    if score > MATE - 1000 {
        score - ply as i32
    } else if score < -MATE + 1000 {
        score + ply as i32
    } else {
        score
    }
}

/// Whether `v` is a mating score (the side to move mates).
#[inline]
fn mating(v: i32) -> bool {
    v > MATE - 1000
}

/// Whether a node's `best` score is a proven mate: a mating score when the reply giving it is
/// (`best_proven`), a mated score when every legal action was searched and every reply's
/// mating score is proven (`all_proven`).
#[inline]
fn mate_proven(best: i32, best_proven: bool, all_proven: bool) -> bool {
    if mating(best) {
        best_proven
    } else {
        best < -MATE + 1000 && all_proven
    }
}

/// Static piece values for capture ordering (MVV-LVA).
#[inline]
fn piece_value(pc: Piece) -> i32 {
    match pc {
        PAWN_W => 100,
        BRAWN_W => 150,
        KNIGHT_W => 400,
        BISHOP_W => 450,
        ROOK_W => 330,
        QUEEN_W => 1250,
        PRINCESS_W => 900,
        UNICORN_W => 250,
        DRAGON_W => 150,
        COMMON_KING_W => 300,
        KING_W | ROYAL_QUEEN_W => 2000,
        _ => 0,
    }
}

/// (moving piece, captured piece), white-normalized; matches `moved_piece`/`captured_piece`.
#[inline]
/// The lines of the checks on the side to move in `s`: the checked royals' and the checking
/// pieces'.
fn check_lines(s: &State) -> Vec<i32> {
    let stm = s.get_present().1;
    let mut lines = Vec::new();
    for m in CheckPosition::for_phantom(s).checks(!stm, true) {
        for l in [m.to.l(), m.from.l()] {
            if !lines.contains(&l) {
                lines.push(l);
            }
        }
    }
    lines
}

/// Entries a node's tried semimoves or capture slots grow to before duplicates are merged.
const TRIED_COMPACT: usize = 4096;

/// The semimoves of a node's searched quiet actions, for the malus of a later cutoff. Only
/// which semimoves were tried counts, so duplicates are merged as the list grows: a node at
/// high depth (no action cap) can search millions of actions, and keeping each one grew the
/// list, whose capacity stays, to tens of megabytes per ply and thread. (The length at which
/// to merge next.)
#[derive(Clone, Default)]
struct TriedQuiets(Vec<FullMove>, usize);

impl TriedQuiets {
    fn push(&mut self, act: &MoveSeq) {
        self.0.extend_from_slice(act);
        if self.0.len() >= self.1.max(TRIED_COMPACT) {
            self.compact();
            self.1 = 2 * self.0.len();
        }
    }

    /// Each semimove once.
    fn compact(&mut self) {
        self.0.sort_unstable();
        self.0.dedup();
    }
}

/// Capture-history slots of a node's searched tactical actions, each with how many times
/// (merged as in `TriedQuiets`).
#[derive(Clone, Default)]
struct TriedCaptures(Vec<(usize, u32)>, usize);

impl TriedCaptures {
    fn push(&mut self, i: usize) {
        self.0.push((i, 1));
        if self.0.len() >= self.1.max(TRIED_COMPACT) {
            self.compact();
            self.1 = 2 * self.0.len();
        }
    }

    /// Merge the entries of the same slot.
    fn compact(&mut self) {
        self.0.sort_unstable_by_key(|e| e.0);
        let mut out = 0;
        for k in 0..self.0.len() {
            if out > 0 && self.0[out - 1].0 == self.0[k].0 {
                self.0[out - 1].1 += self.0[k].1;
            } else {
                self.0[out] = self.0[k];
                out += 1;
            }
        }
        self.0.truncate(out);
    }
}

fn mover_victim(s: &State, m: &FullMove) -> (Piece, Piece) {
    let player = s.get_present().1;
    let src = s.board(m.from.l(), m.from.t(), player);
    let mover = src.kind(m.from.xy());
    let victim = if m.from.tl() == m.to.tl() {
        if mover == KING_W && (m.from.x() - m.to.x()).abs() > 1 {
            NO_PIECE
        } else {
            let d = src.kind(m.to.xy());
            if d == NO_PIECE && (mover == PAWN_W || mover == BRAWN_W) && m.from.x() != m.to.x() {
                src.kind(ppos(m.to.x(), m.from.y()))
            } else {
                d
            }
        }
    } else {
        s.board(m.to.l(), m.to.t(), player).kind(m.to.xy())
    };
    (mover, victim)
}

/// The side to move's pieces (royals aside) that stand to lose material on its playable boards,
/// as (timeline, square, material at stake): attacked and undefended, or attacked by a cheaper
/// piece (board-local attacks only).
fn static_threats(s: &State, out: &mut Vec<(i32, i32, i32)>) {
    let present = s.get_present();
    let player = present.1;
    let (amin, amax) = s.get_active_range();
    for l in amin..=amax {
        let (t, c) = s.get_timeline_end(l);
        if (t, c) != present {
            continue;
        }
        let b = s.board(l, t, c);
        for sq in marked_pos(b.hostile(!player) & !b.royal()) {
            let loss = exchange_loss(b, sq, player, piece_value(b.kind(sq)));
            if loss > 0 {
                out.push((l, sq, loss));
            }
        }
    }
}

/// Material the moved piece stands to lose on its result board: all of it when attacked and
/// undefended, otherwise what the cheapest attacker gains by taking it.
#[inline]
fn exchange_loss(b: &Board, to: i32, player: bool, mover_value: i32) -> i32 {
    let att = b.attacks_to(to) & !pmask(to);
    let enemy = att & b.hostile(player);
    if enemy == 0 {
        return 0;
    }
    if att & b.hostile(!player) == 0 {
        return mover_value;
    }
    let least = marked_pos(enemy).map(|sq| piece_value(b.kind(sq))).min().unwrap_or(0);
    (mover_value - least).max(0)
}

#[inline]
/// History slot of a move by `black` (or white) of piece kind `mover` (colour-normalized).
fn history_index_of(mover: Piece, m: &FullMove, black: bool) -> usize {
    let pc = mover as usize;
    let d = m.to - m.from;
    let k = (pc * 64 + m.to.xy() as usize) * 16 + (((d.t() + 2).clamp(0, 3)) * 4 + (d.l().signum() + 1)) as usize;
    (k & 0xffff) | (black as usize) << 16
}

/// The capture history's index of `mover` taking `victim` with `m` (Stockfish keys it by the
/// captured piece: the same square on another board holds another victim).
fn cap_index_of(mover: Piece, victim: Piece, m: &FullMove, black: bool) -> usize {
    let travel = (m.from.tl() != m.to.tl()) as usize;
    let k = (((mover as usize * 64 + m.to.xy() as usize) * 16 + piece_slot(victim)) * 2) + travel;
    (k & 0xffff) | (black as usize) << 16
}

fn cap_index(s: &State, m: &FullMove) -> usize {
    let (mover, victim) = mover_victim(s, m);
    cap_index_of(mover, victim, m, s.get_present().1)
}

fn history_index(s: &State, m: &FullMove) -> usize {
    history_index_of(mover_victim(s, m).0, m, s.get_present().1)
}

/// Piece slot (1..=12; 0 for none) for the follow-up keys.
#[inline]
fn piece_slot(pc: Piece) -> usize {
    match pc {
        PAWN_W => 1,
        BRAWN_W => 2,
        KNIGHT_W => 3,
        BISHOP_W => 4,
        ROOK_W => 5,
        QUEEN_W => 6,
        PRINCESS_W => 7,
        UNICORN_W => 8,
        DRAGON_W => 9,
        COMMON_KING_W => 10,
        KING_W => 11,
        ROYAL_QUEEN_W => 12,
        _ => 0,
    }
}

/// Follow-up key of a semimove: the moved piece and its board-local destination (the board
/// itself is left out, so the key stays meaningful as the present moves on).
#[inline]
fn follow_key(mover: Piece, m: &FullMove) -> u16 {
    ((piece_slot(mover) << 6) | m.to.xy() as usize) as u16
}

/// Follow-up key of an action of `s`: its main semimove's (its most valuable capture, else
/// its first travel, else its first semimove).
fn action_key(s: &State, act: &MoveSeq) -> u16 {
    let mut best: Option<(i32, u16)> = None;
    for m in act {
        let (mover, victim) = mover_victim(s, m);
        let rank = if victim != NO_PIECE { 2 + piece_value(victim) } else { (m.from.tl() != m.to.tl()) as i32 };
        if best.is_none_or(|b| rank > b.0) {
            best = Some((rank, follow_key(mover, m)));
        }
    }
    best.map_or(NO_KEY, |b| b.1)
}

/// `action_key` of a remembered action, which may not be legal in `s` (`NO_KEY` when `s`
/// lacks its boards).
fn remembered_key(s: &State, act: &MoveSeq) -> u16 {
    let player = s.get_present().1;
    if act.iter().any(|m| s.get_board_ptr(m.from.l(), m.from.t(), player).is_none() || s.get_board_ptr(m.to.l(), m.to.t(), player).is_none()) {
        return NO_KEY;
    }
    action_key(s, act)
}

/// Whether a semimove gives check: anything on its result board attacking an enemy royal
/// physically, or the moved piece itself attacking one across time or timelines (discovered
/// superphysical checks are not looked for).
struct CheckDetector<'a> {
    info: &'a HcInfo,
    s: &'a State,
    checks: Option<CheckPosition<'a>>,
    buf: CheckBuf,
    /// Superphysical reach from the next board of each line with physical moves.
    reach: Vec<(i32, SpReach)>,
    /// The same from a new line's board at a half-turn: (line, half-turn), for travels creating
    /// a timeline.
    branch_reach: Vec<((i32, i32), SpReach)>,
}

impl<'a> CheckDetector<'a> {
    fn new(info: &'a HcInfo, s: &'a State, scratch: &mut OrderScratch) -> Self {
        let mut reach = std::mem::take(&mut scratch.reach);
        reach.clear();
        let mut branch_reach = std::mem::take(&mut scratch.branch_reach);
        branch_reach.clear();
        CheckDetector { info, s, checks: None, buf: std::mem::take(&mut scratch.checks), reach, branch_reach }
    }

    /// Give the buffers back to `scratch`.
    fn finish(self, scratch: &mut OrderScratch) {
        scratch.checks = match self.checks {
            Some(c) => c.into_buf(),
            None => self.buf,
        };
        scratch.reach = self.reach;
        scratch.branch_reach = self.branch_reach;
    }

    /// `gives_check` of a physical move past its own board: the moved piece's superphysical
    /// reach from its line's next board.
    fn reach_check(&mut self, axis: usize, coord: Index) -> bool {
        let info: &'a HcInfo = self.info;
        let Some(mb) = info.get_move_boards(axis, coord) else { return false };
        let s: &'a State = self.s;
        if self.checks.is_none() {
            self.checks = Some(CheckPosition::for_move_candidates_in(s, std::mem::take(&mut self.buf)));
        }
        let checks = self.checks.as_mut().unwrap();
        let player = s.get_present().1;
        let mv = mb.mv;
        let at = next_turn((mv.to.t(), player));
        let l = mv.to.l();
        let i = match self.reach.iter().position(|r| r.0 == l) {
            Some(i) => i,
            None => {
                self.reach.push((l, checks.sp_reach(l, 2 * at.0 + at.1 as i32 + 1)));
                self.reach.len() - 1
            }
        };
        self.reach[i].1.attacks(mb.result, mv.to.xy())
    }

    fn gives_check(&mut self, axis: usize, coord: Index) -> bool {
        let info: &'a HcInfo = self.info;
        let Some(mb) = info.get_move_boards(axis, coord) else { return false };
        let s: &'a State = self.s;
        let defender = !s.get_present().1;
        if has_physical_check(mb.result, defender) || mb.departure.map(|d| has_physical_check(d, defender)).unwrap_or(false)
        {
            return true;
        }
        if self.checks.is_none() {
            self.checks = Some(CheckPosition::for_move_candidates_in(s, std::mem::take(&mut self.buf)));
        }
        let checks = self.checks.as_mut().unwrap();
        let player = s.get_present().1;
        let mv = mb.mv;
        let at = next_turn((mv.to.t(), player));
        if mb.departure.is_none() {
            // A physical move: only the moved piece's reach from its line's next board counts,
            // and that board's surroundings are the same for every move on the line.
            let l = mv.to.l();
            let i = match self.reach.iter().position(|r| r.0 == l) {
                Some(i) => i,
                None => {
                    self.reach.push((l, checks.sp_reach(l, 2 * at.0 + at.1 as i32 + 1)));
                    self.reach.len() - 1
                }
            };
            return self.reach[i].1.attacks(mb.result, mv.to.xy());
        }
        // A travel: the moved piece's reach from the arrival's next board, as for a physical move:
        // its line's (shared with the physical moves there), or for a travel creating a timeline
        // the new line's at its half-turn. The departure's new board is left out, so a check
        // only through that board (a ray running on into it) is not seen: ordering only, at a
        // fraction of the full overlay scan's cost (travel_check_reach, +4.3 +/- 3.7).
        let (l, v) = (mv.new_position(s).l(), 2 * at.0 + at.1 as i32 + 1);
        {
            let reach = if l == mv.to.l() {
                let i = match self.reach.iter().position(|r| r.0 == l) {
                    Some(i) => i,
                    None => {
                        self.reach.push((l, checks.sp_reach(l, v)));
                        self.reach.len() - 1
                    }
                };
                &self.reach[i].1
            } else {
                let i = match self.branch_reach.iter().position(|r| r.0 == (l, v)) {
                    Some(i) => i,
                    None => {
                        self.branch_reach.push(((l, v), checks.sp_reach(l, v)));
                        self.branch_reach.len() - 1
                    }
                };
                &self.branch_reach[i].1
            };
            reach.attacks(mb.result, mv.to.xy())
        }
    }
}

/// The part of a physical move's ordering score that depends on its board alone (see
/// `AlphaBeta::coord_score`): kept per board, so that a board met again needs only its moves'
/// history values and superphysical checks.
#[derive(Clone, Copy)]
struct PhysStatic {
    /// Score without the history value and the check bonus.
    base: i32,
    history: u32,
    /// `follow_key` of the move.
    follow: u16,
    capture: bool,
    /// Gives check on its own board.
    physical_check: bool,
}

#[derive(Default)]
struct PhysStaticSlot {
    tag: (u64, u64),
    moves: Vec<PhysStatic>,
}

/// Slots of `AlphaBeta::phys_static`.
const PHYS_STATIC_SLOTS: usize = 1024;

/// Scratch of `node_ordering`.
#[derive(Default)]
struct OrderScratch {
    sort: Vec<u64>,
    checks: CheckBuf,
    reach: Vec<(i32, SpReach)>,
    branch_reach: Vec<((i32, i32), SpReach)>,
    /// History values of the branch coordinates, by coordinate, as they were when the
    /// node was ordered (the branch axes may be scored later).
    branch_history: Vec<i32>,
    /// The node's continuation-history rows (`NO_CONT`: none).
    cont: [u32; 2],
    /// (line, square) of the side to move's pieces the null move's refutation captures.
    threat: Vec<(i32, i32, i32)>,
    /// Existing axes `start_actions` left unscored: every hypercuboid it started on holds a
    /// single coordinate there (boards the side to move need not play, at interior nodes).
    /// `order_skipped` scores them once a wider space needs them.
    skipped: Vec<bool>,
    /// `node_ordering` leaves the `skipped` axes out.
    skip: bool,
}

/// How `node_ordering` treats the branch axes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BranchOrder {
    /// Score and order them now.
    Now,
    /// Only score the null coordinate and record the history values the rest need.
    Defer,
    /// Score and order them with the recorded history values.
    Recorded,
}

/// Buffers of one search node, reused by later nodes at the same recursion depth.
#[derive(Default)]
struct NodeBufs {
    info: HcInfo,
    cursor: BestFirstCursor,
    evasions: HcCursor,
    order: OrderScratch,
    /// Coordinate scores of the evasion ordering (unused by its cursor).
    evasion_scores: Vec<Vec<i32>>,
}

impl AlphaBeta {
    pub fn new() -> Self {
        Self::with_tt(Arc::new(TtTable::new(DEFAULT_HASH_MB)))
    }

    fn with_tt(tt: Arc<TtTable>) -> Self {
        let hce = hce::tuned_weights();
        AlphaBeta {
            local_vals: super::local::values_from(&hce[hce::fi::MAT_A..hce::fi::MAT_A + 10]),
            local_vals1: super::local::values_lone(&hce),
            hce,
            tt,
            history: vec![0; 8 << 16],
            hist_chk: 0,
            low_ply: 0,
            low_history: vec![0; LOW_PLIES << 17],
            killers: vec![[None, None]; MAX_PLY + 1],
            mate_killers: vec![None; MAX_PLY + 1],
            board_cuts: vec![(0, FullMove { from: crate::core::vec4::Vec4(0), to: crate::core::vec4::Vec4(0) }); BOARD_CUTS],
            board_cuts2: vec![FullMove { from: crate::core::vec4::Vec4(0), to: crate::core::vec4::Vec4(0) }; BOARD_CUTS],
            qkillers: vec![None; MAX_PLY + 1],
            qkillers2: vec![None; MAX_PLY + 1],
            nodes: 0,
            deadline: None,
            node_limit: None,
            aborted: false,
            stop_ptr: std::ptr::null(),
            proven: false,
            excluded: None,
            excl_key: 0,
            null_child: usize::MAX,
            quiets: vec![TriedQuiets::default(); MAX_PLY + 1],
            cap_history: vec![0; 2 << 16],
            cont_history: vec![0; 4 << (2 * KEY_BITS)],
            prev_keys: vec![NO_KEY; MAX_PLY + 2],
            prior_quiet: vec![Vec::new(); MAX_PLY + 2],
            hind_r: vec![0; MAX_PLY + 3],
            parent_stat: vec![0; MAX_PLY + 3],
            pv_flag: vec![false; MAX_PLY + 3],
            node_eval: vec![i32::MIN; MAX_PLY + 3],
            lines_at: vec![0; MAX_PLY + 3],
            tacticals: vec![TriedCaptures::default(); MAX_PLY + 1],
            bufs: Vec::new(),
            terms: Box::default(),
            phys_static: std::cell::RefCell::new(Vec::new()),
            shared_depth: i32::MAX,
            overtaken: false,
            known_check: None,
            clock_skips: 0,
            known: KnownCache::new(),
            gain_memo: vec![(0, 0, None); 1 << GAIN_MEMO_BITS],
            mated_memo: vec![0; 1 << MATED_MEMO_BITS],
            lone_buf: CheckBuf::default(),
            lone_memo: vec![0; 1 << LONE_MEMO_BITS],
            nnue: super::nnue::embedded(),
            nnue_cache: Box::default(),
            nnue_blend: 100,
            last_score: 0,
            last_proven: false,
            resume: None,
            root_checks: Arc::default(),
            threads: 1,
            multipv: 1,
            own_book: false,
            root_exclude: Vec::new(),
            root_require: None,
            mate_verify: MateVerify::Auto,
            mate_recheck: 0,
            escapes: Vec::new(),
            mate_memo: MateMemo::default(),
            travel_memo: TravelMemo::default(),
            ot: OptionalTravelBufs::default(),
            prev_move_score: None,
            prev_root_check: false,
            sac_exts: vec![0; MAX_PLY + 2],
            sing_exts: vec![0; MAX_PLY + 2],
            skill_level: 8,
            sac_bot: false,
            helpers: Vec::new(),
            helper_nodes: 0,
            helper_results: 0,
            thread_id: 0,
            smp: false,
            nodes_out: std::ptr::null(),
            pv_rows: vec![Vec::new(); MAX_PLY + 2],
            pv_lens: vec![0; MAX_PLY + 2],
            threat_ext: vec![0; MAX_PLY + 2],
            cutoff_cnt: vec![0; MAX_PLY + 3],
            rep: Vec::new(),
        }
    }

    #[inline]
    /// The static evaluation (side to move's view), for analysis tools.
    pub fn eval_of(&mut self, s: &State) -> i32 {
        self.static_eval(s)
    }

    fn static_eval(&mut self, s: &State) -> i32 {
        let _prof = crate::misc::prof::scope(9);
        let key = s.hash();
        let i = self.known.slot(key);
        let e = self.known.slots[i];
        if e.key == key && e.flags & KNOWN_EVAL != 0 {
            return e.eval;
        }
        // The network's share of the evaluation (`EvalBlend`), at full strength with one loaded.
        let blend = if self.skill_level == 8 && self.nnue.is_some() { self.nnue_blend } else { 0 };
        // The handcrafted counts, which both evaluations read.
        let sd = hce::sides_with(s, &mut *self.terms, blend < 100);
        let nn = match &self.nnue {
            Some(m) if blend > 0 => Some(m.evaluate(s, &sd, &mut self.nnue_cache).clamp(-EVAL_MAX, EVAL_MAX)),
            _ => None,
        };
        let v = match nn {
            Some(n) if blend == 100 => n,
            n => {
                let h = self.handcrafted(s, &sd);
                n.map_or(h, |n| (h * (100 - blend) + n * blend) / 100)
            }
        };
        let v = v + Self::present_behind(s);
        let v = if Self::movable_material(s) { v } else { v / NO_MATERIAL_DIV };
        self.known.store(i, key, |e| {
            e.eval = v;
            e.flags |= KNOWN_EVAL;
        });
        v
    }

    /// What the evaluation misses while the present is behind the newest boards, for the side to
    /// move: the side whose timeline holds the present (it travelled back) does worse than
    /// scored, the less so the further back it went. By game results against the engine's own
    /// scores, in games where it was also made to travel more often (100 = 75% of the points):
    /// -55 at 1-2 turns, -42 at 3-5, -10 at 6-9. Travels of 15 turns and more did better than
    /// scored, but a bonus for them only brings on worse ones.
    fn present_behind(s: &State) -> i32 {
        let (present, c) = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (mut newest, mut holds) = (present, 0);
        for l in amin..=amax {
            let end = s.get_timeline_end(l);
            newest = newest.max(end.0);
            if end == (present, c) {
                holds += l.signum();
            }
        }
        let own = if c { -holds.signum() } else { holds.signum() };
        own * (BEHIND_TURN * (newest - present) - BEHIND_COST).min(0)
    }

    /// Whether a piece other than a king can still move: one on a timeline's latest board,
    /// unless that board is the opponent's to play on an inactive timeline (the opponent need
    /// never play it, so the piece stays where it is). Without such a piece only kings move,
    /// and the evaluation's timeline and king terms claim wins that cannot be forced.
    fn movable_material(s: &State) -> bool {
        let (lmin, lmax) = s.get_lines_range();
        let (amin, amax) = s.get_active_range();
        for l in lmin..=lmax {
            let (t, c) = s.get_timeline_end(l);
            let Some(b) = s.get_board_ptr(l, t, c) else { continue };
            let walls = b.white() & b.black();
            let pieces = (b.white() | b.black()) & !walls & !b.king();
            if pieces == 0 {
                continue;
            }
            let mover = if c { b.black() } else { b.white() } & !walls;
            if pieces & mover != 0 || (amin..=amax).contains(&l) {
                return true;
            }
        }
        false
    }

    /// The handcrafted and network evaluations of `s` (side to move's view) before the blend,
    /// for fitting `EvalBlend` offline (`ktools blendfit`).
    pub fn eval_parts(&mut self, s: &State) -> (i32, Option<i32>) {
        let sd = hce::sides_with(s, &mut *self.terms, true);
        let nn = self.nnue.as_ref().map(|m| m.evaluate(s, &sd, &mut self.nnue_cache).clamp(-EVAL_MAX, EVAL_MAX));
        (self.handcrafted(s, &sd), nn)
    }

    /// The handcrafted evaluation (with the residual net and the chess terms) of `s`, side to
    /// move's view, from its counts `sd`.
    fn handcrafted(&self, s: &State, sd: &hce::Sides) -> i32 {
        let mut f = hce::features_from(sd, s, hce::needs_checks(&self.hce));
        let spatial = if self.skill_level < 8 { Some(super::skill::spatial_score(&f, &self.hce, s.get_present().1)) } else { None };
        let chess = if hce::CHESS_IN_NET { [0; hce::NF] } else { hce::split_chess(&mut f) };
        let base = hce::score(&f, &self.hce, s.get_present().1);
        let v = match super::evalnet::embedded() {
            Some(net) => base + net.residual(&super::evalnet::inputs_from(sd, s, base)),
            None => base,
        };
        let v = v + hce::score_chess(&chess, &self.hce, s.get_present().1);
        let v = spatial.map_or(v, |local| super::skill::blend(local, v, self.skill_level));
        // Terms add up over every board, so with many timelines the sum can reach the mate
        // range (where it would be taken for a mate score).
        v.clamp(-EVAL_MAX, EVAL_MAX)
    }

    /// Whether the side to move is in check (royal captures threatened if it passed).
    fn in_check(&mut self, s: &State) -> bool {
        let _prof = crate::misc::prof::scope(10);
        let key = s.hash();
        let i = self.known.slot(key);
        let e = self.known.slots[i];
        if e.key == key && e.flags & KNOWN_CHECK != 0 {
            return e.flags & IN_CHECK != 0;
        }
        let c = s.has_phantom_check();
        self.known.store(i, key, |e| e.flags |= KNOWN_CHECK | if c { IN_CHECK } else { 0 });
        c
    }

    #[inline]
    fn tt_store(&self, key: u64, depth: i32, bound: Bound, score: i32, proven: bool, action: &MoveSeq, was_pv: bool) {
        if key == self.excl_key && self.excluded.is_some() {
            return;
        }
        self.tt.store(key, depth, bound, score, proven, action, was_pv);
    }

    fn check_abort(&mut self) -> bool {
        if self.aborted {
            return true;
        }
        if !self.nodes_out.is_null() {
            // SAFETY: a helper's counter outlives its search (see `Helper::spawn`).
            unsafe { (*self.nodes_out).store(self.nodes, Ordering::Relaxed) };
        }
        // Nodes cost tens of microseconds, so reading the clock every node is free; not in
        // WebAssembly, where each read calls into JavaScript.
        self.clock_skips = self.clock_skips.wrapping_add(1);
        let clock = !cfg!(target_arch = "wasm32") || self.clock_skips.is_multiple_of(16);
        let stop = unsafe { &*self.stop_ptr };
        if interrupt_mark()
            || stop.load(Ordering::Relaxed)
            || clock && self.deadline.map(|d| Instant::now() >= d).unwrap_or(false)
            || self.node_limit.map(|n| self.nodes >= n).unwrap_or(false)
        {
            self.aborted = true;
        } else if self.smp && self.tt.done_depth.load(Ordering::Relaxed) >= self.shared_depth {
            self.overtaken = true;
            self.aborted = true;
        }
        self.aborted
    }

    /// Ordering score of one HC coordinate.
    /// Ordering score of one HC coordinate; `history` overrides the history table's value.
    /// The board-only part of a physical coordinate's `coord_score`.
    fn phys_static(s: &State, info: &HcInfo, n: usize, i: Index) -> PhysStatic {
        let Entry::Physical { m, b, mover, victim, .. } = info.entry(n, i) else { unreachable!("physical coordinate") };
        let (mover, victim) = (*mover, *victim);
        let mut base = -10 * exchange_loss(b, m.to.xy(), s.get_present().1, piece_value(mover));
        if victim != NO_PIECE {
            base += 10_000 + 10 * piece_value(victim) - piece_value(mover) / 10;
        }
        if (mover == PAWN_W || mover == BRAWN_W) && m.to.y() == promotion_rank(s.get_board_size().1, s.get_present().1) {
            base += 9000;
        }
        if mover == KING_W || mover == COMMON_KING_W {
            base -= 200;
        }
        // (A capture's slot is its capture-history index, see `cap_index_of`.)
        let history = if victim != NO_PIECE { cap_index_of(mover, victim, m, s.get_present().1) } else { history_index_of(mover, m, s.get_present().1) };
        PhysStatic { base, history: history as u32, follow: follow_key(mover, m), capture: victim != NO_PIECE, physical_check: has_physical_check(b, !s.get_present().1) }
    }

    /// Quiet ordering value of a quiet semimove: its butterfly history plus its continuation
    /// history under the node's rows `cont`.
    #[inline]
    fn quiet_value(&self, mover: Piece, m: &FullMove, black: bool, cont: [u32; 2]) -> i32 {
        self.history[history_index_of(mover, m, black) | self.hist_chk] + self.cont_score(cont, follow_key(mover, m))
    }

    /// The low-ply history's part in the ordering of the quiet semimove of history slot `i`.
    #[inline]
    fn low_value(&self, i: usize) -> i32 {
        if self.low_ply == 0 { 0 } else { self.low_history[(self.low_ply - 1) << 17 | i] * 4 / (self.low_ply as i32 + 1) }
    }

    /// `quiet_value` as the ordering reads it, with the low-ply history.
    #[inline]
    fn order_value(&self, mover: Piece, m: &FullMove, black: bool, cont: [u32; 2]) -> i32 {
        self.quiet_value(mover, m, black, cont) + self.low_value(history_index_of(mover, m, black))
    }

    /// Weighted continuation history of the semimove with follow-up key `key`.
    #[inline]
    fn cont_score(&self, cont: [u32; 2], key: u16) -> i32 {
        let mut sc = 0;
        for (k, &row) in cont.iter().enumerate() {
            if row != NO_ROW {
                sc += self.cont_history[row as usize | key as usize] as i32 * CONT_WEIGHTS[k];
            }
        }
        sc / (1024 * CONT_DIV)
    }

    /// Continuation-history rows of a node at `ply` of `s`: the follow-ups of the actions 1
    /// and 2 plies back.
    fn cont_rows(&self, s: &State, ply: usize) -> [u32; 2] {
        let side = s.get_present().1 as usize;
        let mut rows = NO_CONT;
        for (k, row) in rows.iter_mut().enumerate() {
            if let Some(p) = ply.checked_sub(k + 1) {
                let key = self.prev_keys[p];
                if key != NO_KEY {
                    *row = ((((k << 1 | side) << KEY_BITS) | key as usize) << KEY_BITS) as u32;
                }
            }
        }
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn coord_score(&self, s: &State, info: &HcInfo, n: usize, i: Index, checks: &mut Option<CheckDetector>, history: Option<i32>, cont: [u32; 2], threat: &[(i32, i32, i32)]) -> i32 {
        match info.entry(n, i) {
            Entry::Null => -5,
            Entry::Departing { .. } => 0,
            Entry::Physical { m, b, mover, victim, .. } | Entry::Arriving { m, b, mover, victim, .. } => {
                let (mover, victim) = (*mover, *victim);
                // Per-board exchange check on the result board: moves that hang the moved
                // piece sink on their board, so best-first combinations avoid them.
                let mut sc = -10 * exchange_loss(b, m.to.xy(), s.get_present().1, piece_value(mover));
                if victim != NO_PIECE {
                    sc += 10_000 + 10 * piece_value(victim) - piece_value(mover) / 10 + self.cap_history[cap_index_of(mover, victim, m, s.get_present().1)] / 4;
                } else {
                    sc += history.unwrap_or_else(|| self.order_value(mover, m, s.get_present().1, cont)) / 3;
                    // Moving a piece the null move showed under attack (Stockfish's old threat
                    // move, Lunar's threat history): the defence is on those boards.
                    // (Scaled by the threatened piece: a queen under attack more than a pawn.)
                    if let Some(&(_, _, v)) = threat.iter().find(|&&(l, xy, _)| (l, xy) == (m.from.l(), m.from.xy())) {
                        sc += NULL_THREAT_ESCAPE / 2 + v * NULL_THREAT_ESCAPE / 600;
                    }
                }
                if (mover == PAWN_W || mover == BRAWN_W) && m.to.y() == promotion_rank(s.get_board_size().1, s.get_present().1) {
                    sc += 9000;
                }
                if m.from.tl() != m.to.tl() && victim == NO_PIECE {
                    sc -= 150;
                }
                let check = checks.as_mut().map(|c| c.gives_check(n, i)).unwrap_or(false);
                if check {
                    sc += CHECK_BONUS;
                }
                // The lowest bit tells a checking semimove (see `check_part`).
                (sc & !1) | check as i32
            }
        }
    }

    /// Node ordering into `orders` (per axis, coordinates best first) and `scores` (per axis,
    /// each coordinate's score) of the axes in `axes`; checking semimoves are detected (and go
    /// first) when `checks`.
    #[allow(clippy::too_many_arguments)]
    fn node_ordering(
        &self,
        s: &State,
        info: &HcInfo,
        checks: bool,
        scratch: &mut OrderScratch,
        orders: &mut AxisOrders,
        scores: &mut Vec<Vec<i32>>,
        axes: std::ops::Range<usize>,
        branch: BranchOrder,
    ) {
        let _prof = crate::misc::prof::scope(6);
        let u = info.get_universe();
        // Branch axes share entries: they are scored once and share the first one's lists.
        let fba = info.first_branch_axis();
        let dim = u.dimension().min(fba + 1);
        orders.shared = fba;
        let AxisOrders { lists: orders, splits, .. } = orders;
        if orders.len() < dim {
            orders.resize_with(dim, Vec::new);
        }
        if splits.len() < dim {
            splits.resize_with(dim, Default::default);
        }
        if scores.len() < dim {
            scores.resize_with(dim, Vec::new);
        }
        let cont = scratch.cont;
        let threat = std::mem::take(&mut scratch.threat);
        let mut detector = if checks { Some(CheckDetector::new(info, s, scratch)) } else { None };
        // A move on a board an action creating a timeline activates is mostly filler beside the
        // timeline's creation: its score only breaks ties, so the action ranks by its travel.
        let activated: Vec<usize> = Self::activated_lines(s).into_iter().filter_map(|l| info.line_to_axis(l)).collect();
        for n in axes.start..axes.end.min(dim) {
            let filler = activated.contains(&n);
            let sc = &mut scores[n];
            sc.clear();
            if scratch.skip && n < fba && scratch.skipped.get(n).copied().unwrap_or(false) {
                // A single coordinate in every hypercuboid: its order is never read, and its
                // score adds the same to every bound of a class.
                sc.resize(u[n].max().map(|i| i as usize + 1).unwrap_or(0), 0);
                orders[n].clear();
                splits[n].valid = false;
                continue;
            }
            if n == fba && branch == BranchOrder::Defer {
                // Only the null coordinate is scored (all a branch axis restricted to it
                // needs); the history values the others will need are recorded as of now.
                let hist = &mut scratch.branch_history;
                hist.clear();
                hist.resize(u[n].max().map(|i| i as usize + 1).unwrap_or(0), 0);
                for i in u[n].iter() {
                    if let Some((m, mover)) = info.branch_arrival(i) {
                        hist[i as usize] = self.order_value(mover, &m, s.get_present().1, cont);
                    }
                }
                sc.push(self.coord_score(s, info, n, 0, &mut detector, None, cont, &threat));
                continue;
            }
            sc.resize(u[n].max().map(|i| i as usize + 1).unwrap_or(0), 0);
            // The physical moves' board-only parts, kept per board (see `PhysStatic`).
            let mut cache = self.phys_static.borrow_mut();
            let statics: Option<&[PhysStatic]> = if n < fba {
                if cache.is_empty() {
                    cache.resize_with(PHYS_STATIC_SLOTS, PhysStaticSlot::default);
                }
                let tag = info.phys_tag(n);
                let fj = info.first_jump(n);
                let slot = &mut cache[tag.0 as usize % PHYS_STATIC_SLOTS];
                if slot.tag != tag || slot.moves.len() != fj.saturating_sub(1) {
                    slot.tag = tag;
                    slot.moves.clear();
                    slot.moves.extend((1..fj).map(|i| Self::phys_static(s, info, n, i as Index)));
                }
                Some(&slot.moves)
            } else {
                None
            };
            // Sort keys: score descending, then coordinate ascending.
            let v = &mut scratch.sort;
            v.clear();
            for i in u[n].iter() {
                let recorded = if n == fba && branch == BranchOrder::Recorded { Some(scratch.branch_history[i as usize]) } else { None };
                let score = match statics {
                    Some(st) if i >= 1 && (i as usize) <= st.len() => {
                        let p = st[i as usize - 1];
                        let mut sc = p.base;
                        if !p.capture {
                            sc += (self.history[p.history as usize | self.hist_chk] + self.cont_score(cont, p.follow) + self.low_value(p.history as usize)) / 3;
                        } else {
                            sc += self.cap_history[p.history as usize] / 4;
                        }
                        let check = detector.as_mut().is_some_and(|d| p.physical_check || d.reach_check(n, i));
                        if check {
                            sc += CHECK_BONUS;
                        }
                        (sc & !1) | check as i32
                    }
                    _ => self.coord_score(s, info, n, i, &mut detector, recorded, cont, &threat),
                };
                let score = if filler && i != 0 { (score / FILLER_DIV & !1) | (score & 1) } else { score };
                sc[i as usize] = score;
                v.push(((!((score as u32) ^ 0x8000_0000) as u64) << 32) | i as u64);
            }
            v.sort_unstable();
            let o = &mut orders[n];
            o.clear();
            o.extend(v.iter().map(|&k| k as u32 as Index));
            info.split_order(n, o, &mut splits[n]);
        }
        if let Some(d) = detector {
            d.finish(scratch);
        }
        scratch.threat = threat;
    }

    /// Per-axis order of a node's coordinates (diagnostics).
    pub fn ordering(&self, s: &State, info: &HcInfo) -> HcOrdering {
        let mut orders = AxisOrders::default();
        self.node_ordering(s, info, true, &mut OrderScratch::default(), &mut orders, &mut Vec::new(), 0..usize::MAX, BranchOrder::Now);
        HcOrdering::Precomputed(orders)
    }

    /// The axes of the boards the side to move doesn't have to play (ahead of the present, or on
    /// inactive timelines), and those of them an action creating a timeline makes playable: an
    /// inactive line the new one activates, ending on the side to move's turn at or before the
    /// present (it must then be played).
    /// The inactive lines an action creating a timeline activates whose last board is the side
    /// to move's, at or before the present (it must then be played too).
    fn activated_lines(s: &State) -> Vec<i32> {
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (lo, hi) = s.get_lines_range();
        if amin == lo && amax == hi {
            return Vec::new();
        }
        let nl = s.new_line();
        let (na, nb) = active_range_for(s.multiverse().layout(), lo.min(nl), hi.max(nl));
        (lo..=hi)
            .filter(|&l| (l < amin || l > amax) && l >= na && l <= nb)
            .filter(|&l| {
                let e = s.get_timeline_end(l);
                e <= present && e.1 == present.1
            })
            .collect()
    }

    fn optional_axes(s: &State, info: &HcInfo) -> (Vec<usize>, Vec<usize>) {
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (lo, hi) = s.get_lines_range();
        let nl = s.new_line();
        let (na, nb) = active_range_for(s.multiverse().layout(), lo.min(nl), hi.max(nl));
        let has_branch = info.first_branch_axis() < info.dimension();
        let (mut optional, mut activated) = (Vec::new(), Vec::new());
        for l in lo..=hi {
            let active = l >= amin && l <= amax;
            if active && s.get_timeline_end(l) == present {
                continue;
            }
            let Some(n) = info.line_to_axis(l) else { continue };
            optional.push(n);
            if has_branch && !active && l >= na && l <= nb && s.get_timeline_end(l) <= present {
                activated.push(n);
            }
        }
        (optional, activated)
    }

    /// `hc` split by whether it creates a timeline (when some board can be activated), each part
    /// with the optional axes it leaves out and, on a creating part, the moves kept on each board
    /// it activates: the `ACTIVATED_MOVES` best by the board-only order (captures and checks
    /// first, hanging moves last), any other entry (a travel) too. The board's move is mostly
    /// filler beside the timeline's creation; its other moves are only searched where the
    /// left-out moves are (`future_only`).
    #[allow(clippy::type_complexity)]
    fn future_parts<'a>(s: &State, info: &HcInfo, hc: &Hc, optional: &'a [usize], activated: &[usize], rest: &'a [usize]) -> Vec<(Hc, &'a [usize], Vec<(usize, IntegerSet)>)> {
        let fba = info.first_branch_axis();
        if activated.is_empty() || !hc[fba].has_other_than(0) {
            return vec![(hc.clone(), optional, Vec::new())];
        }
        let mut branching = hc.clone();
        let mut parts = Vec::new();
        if hc[fba].contains(0) {
            let mut quiet = hc.clone();
            quiet[fba].assign_singleton(0);
            parts.push((quiet, optional, Vec::new()));
            branching[fba].erase(0);
        }
        let mut keep = Vec::new();
        for &n in activated {
            let mut scored: Vec<(i32, Index)> = hc[n]
                .iter()
                .filter(|&i| matches!(info.entry(n, i), Entry::Physical { .. }))
                .map(|i| {
                    let p = Self::phys_static(s, info, n, i);
                    (p.base + if p.physical_check { CHECK_BONUS } else { 0 }, i)
                })
                .collect();
            if scored.len() <= ACTIVATED_MOVES {
                continue;
            }
            scored.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let mut k = IntegerSet::from_bits(&hc[n]);
            for &(_, i) in &scored[ACTIVATED_MOVES..] {
                k.erase(i);
            }
            keep.push((n, k));
        }
        parts.push((branching, rest, keep));
        parts
    }

    /// Moves on boards the side to move doesn't have to play (ahead of the present, or on
    /// inactive timelines) are left out: only the null coordinate stay on those axes. An action
    /// creating a timeline keeps its best moves on a board it makes playable (`future_parts`).
    fn without_future(s: &State, info: &HcInfo, ss: &SearchSpace) -> SearchSpace {
        let (optional, activated) = Self::optional_axes(s, info);
        if optional.is_empty() {
            return ss.clone();
        }
        let rest: Vec<usize> = optional.iter().copied().filter(|n| !activated.contains(n)).collect();
        let mut out = SearchSpace::default();
        let fba = info.first_branch_axis();
        for hc in &ss.hcs {
            // (`future_parts`' lone part, without its vector: the usual case.)
            if activated.is_empty() || !hc[fba].has_other_than(0) {
                if optional.iter().all(|&n| hc[n].contains(0)) {
                    let mut h = hc.clone();
                    for &n in &optional {
                        h[n].assign_singleton(0);
                    }
                    out.hcs.push(h);
                }
                continue;
            }
            'part: for (mut h, opt, keep) in Self::future_parts(s, info, hc, &optional, &activated, &rest) {
                for &n in opt {
                    if !h[n].contains(0) {
                        continue 'part;
                    }
                    h[n].assign_singleton(0);
                }
                for (n, k) in &keep {
                    h[*n].assign(k);
                }
                out.hcs.push(h);
            }
        }
        out
    }

    /// The points of `ss` that `without_future` leaves out: actions with a move on a board the
    /// side to move need not play, or with a move left out on a board a creating action
    /// activates. Disjoint hypercuboids: the k-th optional axis played, the optional axes before
    /// it not; then, those all passing, the k-th activated axis on a left-out move, the ones
    /// before it on kept moves.
    fn future_only(s: &State, info: &HcInfo, ss: &SearchSpace) -> SearchSpace {
        let (optional, activated) = Self::optional_axes(s, info);
        let rest: Vec<usize> = optional.iter().copied().filter(|n| !activated.contains(n)).collect();
        let mut out = SearchSpace::default();
        for hc in &ss.hcs {
            'part: for (hc, opt, keep) in Self::future_parts(s, info, hc, &optional, &activated, &rest) {
                for (k, &n) in opt.iter().enumerate() {
                    if !hc[n].has_other_than(0) {
                        continue;
                    }
                    if opt[..k].iter().any(|&p| !hc[p].contains(0)) {
                        continue 'part;
                    }
                    let mut h = hc.clone();
                    for &p in &opt[..k] {
                        h[p].assign_singleton(0);
                    }
                    h[n].erase(0);
                    out.hcs.push(h);
                }
                if opt.iter().any(|&p| !hc[p].contains(0)) {
                    continue;
                }
                for (k, (n, kept)) in keep.iter().enumerate() {
                    let mut h = hc.clone();
                    for &p in opt {
                        h[p].assign_singleton(0);
                    }
                    for (q, kq) in &keep[..k] {
                        h[*q].assign(kq);
                    }
                    h[*n].minus(kept);
                    out.hcs.push(h);
                }
            }
        }
        out
    }

    /// Finds a mate in one by a checking travel the normal ordering reaches late or never
    /// (branching, or touching optional boards). A check with no evasion within
    /// `TRAVEL_MATE_STEPS` hypercuboids is a mate; travels tried are pushed to `checks`.
    #[allow(clippy::too_many_arguments)]
    fn travel_mate(&mut self, s: &mut State, info: &mut HcInfo, ss: &SearchSpace, scratch: &mut OrderScratch, mut checks: Option<&mut Vec<MoveSeq>>, mut captures: Option<&mut Vec<MoveSeq>>, completions: usize, steps: Option<u32>) -> Option<MoveSeq> {
        let dim = info.dimension();
        let fba = info.first_branch_axis();
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (lo, hi) = s.get_lines_range();
        let optional: Vec<usize> = (lo..=hi)
            .filter(|&l| !(l >= amin && l <= amax && s.get_timeline_end(l) == present))
            .filter_map(|l| info.line_to_axis(l))
            .collect();
        if fba >= dim && optional.is_empty() {
            return None;
        }
        let mandatory: Vec<usize> = (0..fba).filter(|n| !optional.contains(n)).collect();
        let nl = s.new_line();
        let (na, nb) = active_range_for(s.multiverse().layout(), lo.min(nl), hi.max(nl));
        let moves_back = |m: &FullMove| nl >= na && nl <= nb && (m.to.t(), present.1) <= present;
        // (departure axis, departure coordinate, arrival axis, arrival coordinate)
        let mut travels: Vec<(usize, Index, usize, Index)> = Vec::new();
        let u = info.get_universe();
        // Branch axes share their entries: the first one stands for all.
        for n in 0..dim.min(fba + 1) {
            let wanted = n >= fba || optional.contains(&n);
            for i in u[n].iter() {
                let (m, dep, fa) = if n < fba {
                    let Entry::Arriving { m, idx, fa, .. } = info.entry(n, i) else { continue };
                    (*m, *idx, *fa as usize)
                } else {
                    let Some(b) = info.branch_departure(i) else { continue };
                    b
                };
                // Every travel onto an existing board (a jump between two boards that must be
                // played too: its departure scores nothing in the node order, which sinks the
                // action far past the node's cap), and the branching ones as before.
                if n < fba || (wanted || optional.contains(&fa)) && (moves_back(&m) || mandatory.iter().all(|&a| a == fa || a == n)) {
                    travels.push((fa, dep, n, i));
                }
            }
        }
        if travels.is_empty() {
            return None;
        }
        info.materialize_branch(s);
        let info: &HcInfo = info;
        // With `captures` asked for (the root), capturing travels are kept too: one moving the
        // present back is an action alone, which the root's enumeration reaches only after every
        // action creating no timeline. They get one legal completion each and no mate test.
        let capture: Vec<bool> = travels
            .iter()
            .map(|&(_, _, n, i)| {
                captures.is_some()
                    && match if n < fba { if let Entry::Arriving { m, .. } = info.entry(n, i) { Some(*m) } else { None } } else { info.branch_departure(i).map(|b| b.0) } {
                        Some(m) => mover_victim(s, &m).1 != NO_PIECE,
                        None => false,
                    }
            })
            .collect();
        let mut det = CheckDetector::new(info, s, scratch);
        let kept: Vec<((usize, Index, usize, Index), bool)> = travels
            .iter()
            .zip(&capture)
            .filter_map(|(&t, &c)| {
                let check = det.gives_check(t.2, t.3);
                (check || c).then_some((t, check))
            })
            .collect();
        det.finish(scratch);
        // One cursor for every travel: the node order depends on the node alone (not on the
        // travel's space), so it is computed once and each travel only restarts the cursor.
        let mut probe = BestFirstCursor::default();
        let mut ordered = false;
        for &((fa, dep, n, i), check) in &kept {
            // The travel plus a few legal moves on the other required boards. Search every
            // hypercuboid holding it: legal completions need not lie in the first.
            let mut space = Vec::new();
            for hc in ss.hcs.iter().filter(|hc| {
                hc[fa].contains(dep) && hc[n].contains(i) && (0..dim).all(|a| a == fa || a == n || mandatory.contains(&a) || hc[a].contains(0))
            }) {
                let mut h: Hc = hc.clone();
                for a in 0..dim {
                    // (A branching travel can activate a line whose board must then be played
                    // too, so the other playable boards keep their moves; extra branches do not.)
                    if a != fa && a != n && a >= fba {
                        h[a].assign_singleton(0);
                    }
                }
                h[fa].assign_singleton(dep);
                h[n].assign_singleton(i);
                space.push(h);
            }
            if space.is_empty() {
                continue;
            }
            // Best first (checks, then captures): the helper moves of a mate are usually
            // captures or blocks, which the natural order reaches last.
            if ordered {
                probe.forget();
                probe.set_branch_pending(false);
                probe.restart(info, SearchSpace::from_vec(space));
            } else {
                // Every branch axis is a single coordinate in every travel's space (the other
                // branches are null): only those coordinates' scores are ever read, so only
                // they are scored (the branch order lists its coordinates naturally).
                let needed: Vec<Index> = kept.iter().filter(|t| t.0.2 >= fba).map(|t| t.0.3).collect();
                self.start_travel_probe(s, info, &mut probe, scratch, SearchSpace::from_vec(space), &needed);
                ordered = true;
            }
            probe.set_budget(steps);
            if !check {
                if let (Some(c), Some(act)) = (captures.as_deref_mut(), probe.next(info, s)) {
                    c.push(act);
                }
                continue;
            }
            for k in 0..completions {
                if interrupted() {
                    return None;
                }
                let Some(act) = probe.next(info, s) else { break };
                if k == 0
                    && let Some(c) = checks.as_deref_mut() {
                        c.push(act.clone());
                    }
                let mark = Self::make(s, &act);
                let mate = self.is_mate(s);
                s.unmake(mark);
                if mate {
                    return Some(act);
                }
            }
        }
        None
    }

    /// Quiescence's checking travels: of the first `QT_GEN` actions in node order (checks come
    /// first), at most `QT_CAP` that move a piece across time or timelines and give check, each
    /// answered by the evasion search. The best score when one beats `alpha`, else None.
    fn q_sac_travels(&mut self, s: &mut State, ply: usize, mut alpha: i32, beta: i32, qd: i32) -> Option<i32> {
        let mut nb = self.bufs.pop().unwrap_or_default();
        nb.order.cont = NO_CONT;
        let ss = nb.info.rebuild(s, true);
        let first = Self::without_future(s, &nb.info, &ss);
        {
            let NodeBufs { info, cursor, order, .. } = &mut *nb;
            self.start_actions(s, info, cursor, order, first, true);
        }
        let mut best: Option<i32> = None;
        let (mut generated, mut tried) = (0, 0);
        while generated < QT_GEN && tried < QT_CAP {
            let next = {
                let NodeBufs { info, cursor, order, .. } = &mut *nb;
                cursor.next_with(info, s, &mut |o, sc| self.branch_order(s, info, order, o, sc))
            };
            let act = match next {
                Err(NeedBranch) => {
                    nb.info.materialize_branch(s);
                    continue;
                }
                Ok(None) => {
                    if interrupted() {
                        self.aborted = true;
                    }
                    break;
                }
                Ok(Some(act)) => act,
            };
            generated += 1;
            if !act.iter().any(|m| m.from.tl() != m.to.tl()) {
                continue;
            }
            let mark = Self::make(s, &act);
            if !self.in_check(s) {
                s.unmake(mark);
                continue;
            }
            tried += 1;
            let v = -self.qsearch(s, ply + 1, -beta, -alpha, qd - 1, Some(true));
            s.unmake(mark);
            if self.aborted {
                break;
            }
            if v > alpha {
                alpha = v;
                best = Some(v);
                self.pv_update(ply, &act);
                if v >= beta {
                    break;
                }
            }
        }
        self.bufs.push(nb);
        // (A quiet node claims no proof, as without these travels.)
        self.proven = false;
        if self.aborted { None } else { best }
    }

    /// Finds a mate in one by a lone travel (every other board passing). Each candidate is
    /// tried exactly, since the check detector misses checks from other timelines.
    fn lone_travel_mate(&mut self, s: &mut State, info: &HcInfo) -> Option<MoveSeq> {
        let dim = info.dimension();
        let fba = info.first_branch_axis();
        let u = info.get_universe();
        let mut tried: Vec<FullMove> = Vec::new();
        // Branch axes share their entries: the first one stands for all.
        for n in 0..dim.min(fba + 1) {
            for i in u[n].iter() {
                let m = if n < fba {
                    let Entry::Arriving { m, .. } = info.entry(n, i) else { continue };
                    *m
                } else {
                    let Some((m, _, _)) = info.branch_departure(i) else { continue };
                    m
                };
                if tried.contains(&m) {
                    continue;
                }
                tried.push(m);
                let mut act = MoveSeq::new();
                act.push(m);
                if interrupted() {
                    return None;
                }
                if !Self::is_legal(s, &act) {
                    continue;
                }
                let mark = Self::make(s, &act);
                let mate = self.is_mate(s);
                s.unmake(mark);
                if mate && !interrupted() {
                    return Some(act);
                }
            }
        }
        None
    }

    /// The lone actions of `s` made of one travel that creates a timeline and gives check, and
    /// captures or checks a royal on the board it lands on (captures first, most valuable victim
    /// first; at most `LONE_CHECKS`), leaving out `tried` and `seen`.
    fn lone_check_captures(&mut self, s: &mut State, info: &HcInfo, tried: &Tried, seen: &[MoveSeq]) -> Vec<MoveSeq> {
        let fba = info.first_branch_axis();
        let mut out = Vec::new();
        if fba >= info.dimension() {
            return out;
        }
        let mut caps: Vec<(i32, FullMove)> = Vec::new();
        let player = s.get_present().1;
        for i in info.get_universe()[fba].iter() {
            let Some((m, _, _)) = info.branch_departure(i) else { continue };
            let (mover, victim) = mover_victim(s, &m);
            // Captures by victim value, then quiet travels checking a royal on the board they land on.
            let value = if victim != NO_PIECE {
                piece_value(victim)
            } else if Self::lands_checking(s, &m, mover, player) {
                0
            } else {
                continue;
            };
            if !caps.iter().any(|c| c.1 == m) {
                caps.push((value, m));
            }
        }
        caps.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, m) in caps {
            let mut act = MoveSeq::new();
            act.push(m);
            if tried.contains(&act) || seen.iter().any(|a| a[0] == m) {
                continue;
            }
            let Some(mark) = Self::make_checked(s, &act) else { continue };
            let check = self.in_check(s);
            s.unmake(mark);
            if check {
                out.push(act);
                if out.len() >= LONE_CHECKS {
                    break;
                }
            }
        }
        out
    }

    /// A checkmate by one travel played alone (not in `tried`) that creates a timeline and moves
    /// the present back, giving check across time or timelines from its new board or onto it: the
    /// mates `travel_mate` misses, at a cost of about 1% of the time.
    fn lone_mate(&mut self, s: &mut State, info: &HcInfo, tried: &Tried) -> Option<MoveSeq> {
        let fba = info.first_branch_axis();
        if fba >= info.dimension() {
            return None;
        }
        let (present, player) = s.get_present();
        let (lo, hi) = s.get_lines_range();
        let nl = s.new_line();
        let (na, nb) = active_range_for(s.multiverse().layout(), lo.min(nl), hi.max(nl));
        if nl < na || nl > nb {
            return None;
        }
        let key = s.hash() | 1;
        let slot = (key >> (64 - LONE_MEMO_BITS)) as usize;
        if self.lone_memo[slot] == key {
            return None;
        }
        // Each board travelled to with every piece arriving there on it (another copy where two
        // kinds arrive on one square): a check with one of them is a check with all.
        let mut boards: Vec<(crate::core::vec4::Vec4, Board)> = Vec::new();
        let mut travels: Vec<(usize, FullMove, Piece)> = Vec::new();
        for i in info.get_universe()[fba].iter() {
            let Some((m, mover)) = info.branch_arrival(i) else { continue };
            if m.to.t() >= present {
                continue;
            }
            let mover = if player { to_black(mover) } else { mover };
            let (to, xy, b) = (m.to.tl(), m.to.xy(), s.board(m.to.l(), m.to.t(), player));
            let k = boards.iter().position(|x| x.0 == to && [b.get_piece(xy), mover].contains(&x.1.get_piece(xy))).unwrap_or_else(|| {
                boards.push((to, *b));
                boards.len() - 1
            });
            boards[k].1 = boards[k].1.replace_piece(xy, mover);
            travels.push((k, m, mover));
        }
        let mut checks = CheckPosition::with_range_in(s, lo.min(nl), hi.max(nl), std::mem::take(&mut self.lone_buf));
        let gives: Vec<bool> = boards.iter().map(|(to, b)| checks.new_line_check(nl, (to.t() + 1, player), b)).collect();
        travels.retain(|&(k, m, mover)| {
            gives[k] && checks.new_line_check(nl, (m.to.t() + 1, player), &s.board(m.to.l(), m.to.t(), player).replace_piece(m.to.xy(), mover))
        });
        self.lone_buf = checks.into_buf();
        for (_, m, _) in travels {
            let mut act = MoveSeq::new();
            act.push(m);
            let Some(mark) = Self::make_checked(s, &act) else { continue };
            let mate = self.in_check(s) && !tried.contains(&act) && self.is_mate(s);
            s.unmake(mark);
            if mate {
                return Some(act);
            }
        }
        if !interrupted() {
            self.lone_memo[slot] = key;
        }
        None
    }

    /// Whether the piece `mover` of `player` travelling by `m` attacks an enemy royal on the
    /// board it lands on (a direct check there; pawns left out).
    fn lands_checking(s: &State, m: &FullMove, mover: Piece, player: bool) -> bool {
        use crate::core::bitboard::{bishop_attack, king_attack, knight_attack, queen_attack, rook_attack};
        let tb = s.board(m.to.l(), m.to.t(), player);
        let royals = tb.royal() & tb.hostile(player);
        if royals == 0 {
            return false;
        }
        let (t, occ) = (m.to.xy(), tb.occupied());
        let att = match mover {
            QUEEN_W | PRINCESS_W => queen_attack(t, occ),
            BISHOP_W => bishop_attack(t, occ),
            ROOK_W => rook_attack(t, occ),
            KNIGHT_W => knight_attack(t),
            KING_W | COMMON_KING_W => king_attack(t),
            _ => 0,
        };
        att & royals != 0
    }

    /// Travels touching an optional board (left out by `without_future`) that create no
    /// timeline, each its own hypercuboid: captures appended to `first` (searched first, best
    /// victim first), quiet ones from an optional board inserted at its front (searched last).
    /// Returns how many capturing hypercuboids were appended.
    fn optional_travels(&mut self, s: &State, info: &HcInfo, ss: &SearchSpace, first: &mut SearchSpace) -> usize {
        let mut b = std::mem::take(&mut self.ot);
        let k = Self::optional_travels_with(&mut b, s, info, ss, first);
        self.ot = b;
        k
    }

    fn optional_travels_with(b: &mut OptionalTravelBufs, s: &State, info: &HcInfo, ss: &SearchSpace, first: &mut SearchSpace) -> usize {
        let dim = info.dimension();
        let fba = info.first_branch_axis();
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (lo, hi) = s.get_lines_range();
        let OptionalTravelBufs { optional, captures, quiet, bases, front } = b;
        optional.clear();
        optional.extend((lo..=hi).filter(|&l| !(l >= amin && l <= amax && s.get_timeline_end(l) == present)).filter_map(|l| info.line_to_axis(l)));
        if optional.is_empty() || fba > 64 {
            return 0;
        }
        captures.clear();
        quiet.clear();
        let u = info.get_universe();
        for n in 0..fba {
            let wanted = optional.contains(&n);
            for i in u[n].iter() {
                let Entry::Arriving { idx, fa, victim, .. } = info.entry(n, i) else { continue };
                let fa = *fa as usize;
                if *victim != NO_PIECE {
                    if wanted || optional.contains(&fa) {
                        captures.push((piece_value(*victim), fa, *idx, n, i));
                    }
                } else if !wanted && optional.contains(&fa) {
                    quiet.push((0, fa, *idx, n, i));
                }
            }
        }
        if captures.is_empty() && quiet.is_empty() {
            return 0;
        }
        // Per hypercuboid of `ss` with every branch axis able to pass: the optional axes that
        // cannot pass (bit per axis).
        bases.clear();
        bases.extend(
            ss.hcs
                .iter()
                .enumerate()
                .filter(|(_, hc)| (fba..dim).all(|b| hc[b].contains(0)))
                .map(|(k, hc)| (k, optional.iter().filter(|&&p| !hc[p].contains(0)).fold(0u64, |m, &p| m | 1 << p))),
        );
        let optional = &*optional;
        let bases = &*bases;
        let lone = |&(_, fa, dep, n, i): &OptionalTravel, out: &mut Vec<Hc>| {
            for &(k, stuck) in bases {
                let hc = &ss.hcs[k];
                if stuck & !(1 << fa | 1 << n) != 0 || !hc[fa].contains(dep) || !hc[n].contains(i) {
                    continue;
                }
                let mut h: Hc = hc.clone();
                for &p in optional {
                    h[p].assign_singleton(0);
                }
                for b in fba..dim {
                    h[b].assign_singleton(0);
                }
                h[fa].assign_singleton(dep);
                h[n].assign_singleton(i);
                out.push(h);
            }
        };
        front.clear();
        for t in quiet.iter() {
            lone(t, front);
        }
        first.hcs.splice(0..0, front.drain(..));
        // The last hypercuboid comes first.
        captures.sort_by_key(|t| t.0);
        let k = first.hcs.len();
        for t in captures.iter() {
            lone(t, &mut first.hcs);
        }
        first.hcs.len() - k
    }

    /// Whether the action `cursor` just found is a capturing travel's (its class is one of the
    /// first `travels`, see `optional_travels`): a travel is searched in one action, so the
    /// rest of its class is dropped.
    fn travel_class(cursor: &mut BestFirstCursor, travels: usize) -> bool {
        let class = cursor.last_class();
        if class as usize >= travels {
            return false;
        }
        cursor.drop_class(class);
        true
    }

    /// Whether the side to move has a legal action within `steps` hypercuboids (searched in
    /// `MATE_CHUNK_STEPS` chunks until `deadline`), and the hypercuboids used. The action found
    /// is remembered for `replay_escape`.
    fn evasion(&mut self, s: &State, steps: u32, deadline: Option<Instant>) -> (Evasion, u32) {
        let mut nb = self.bufs.pop().unwrap_or_default();
        nb.order.cont = NO_CONT;
        let r = {
            let NodeBufs { info, evasions, .. } = &mut *nb;
            // Branch entries are built only once a hypercuboid needs them: an escape is mostly
            // found before any (building them took half of each escape search).
            let ss = info.rebuild(s, true);
            // Mostly a remembered escape with one board's move changed (see `near_escape`): its
            // search takes a few hypercuboids where the full one takes dozens. Any legal action
            // answers the question the same way; only which escape is remembered differs.
            let mut tries = 0;
            if let Some(act) = self.escapes.iter().find_map(|e| (tries < NEAR_ESCAPE_TRIES).then(|| Self::near_escape(info, s, evasions, e, &mut tries)).flatten()) {
                self.escapes.retain(|e| *e != act);
                self.escapes.insert(0, act);
                self.escapes.truncate(ESCAPE_MEMO);
                evasions.budget = u32::MAX;
                self.bufs.push(nb);
                return (Evasion::Yes, 0);
            }
            evasions.ss = ss;
            evasions.forget();
            evasions.order = HcOrdering::Natural;
            evasions.branch_pending = false;
            evasions.regions = true;
            let mut left = steps;
            let r = loop {
                let chunk = if deadline.is_some() { left.min(MATE_CHUNK_STEPS) } else { left };
                evasions.budget = chunk;
                let next = loop {
                    match evasions.next_with(info, s, &mut |_| {}) {
                        Ok(a) => break a,
                        Err(NeedBranch) => {
                            info.materialize_branch(s);
                            // (The hypercuboid that asked for them is taken again: its step
                            // is not counted twice.)
                            evasions.budget += 1;
                            evasions.steps_left += 1;
                        }
                    }
                };
                if let Some(act) = next {
                    self.escapes.retain(|e| *e != act);
                    self.escapes.insert(0, act);
                    self.escapes.truncate(ESCAPE_MEMO);
                    break Evasion::Yes;
                }
                if interrupted() {
                    break Evasion::Unknown;
                }
                if evasions.budget > 0 {
                    break Evasion::No;
                }
                left -= chunk;
                if left == 0 || deadline.is_some_and(|d| Instant::now() >= d) {
                    break Evasion::Unknown;
                }
            };
            evasions.budget = u32::MAX;
            (r, steps - left)
        };
        self.bufs.push(nb);
        r
    }

    /// A legal action that plays `escape`'s moves on every board but one, the one board where
    /// its move is no longer among the moves (a sibling position's escape whose board changed),
    /// found within `NEAR_ESCAPE_STEPS` hypercuboids; none when more boards changed or it
    /// travels. Leaves `cursor` forgotten.
    fn near_escape(info: &HcInfo, s: &State, cursor: &mut HcCursor, escape: &MoveSeq, tries: &mut usize) -> Option<MoveSeq> {
        let fba = info.first_branch_axis();
        if fba > 64 {
            return None;
        }
        let u = info.get_universe();
        // (axis, coordinate) of each move found, and the axis of the one not found.
        let mut coords: Vec<(usize, Index)> = Vec::with_capacity(escape.len());
        let mut free = None;
        for (k, &m) in escape.iter().enumerate() {
            if m.from.tl() != m.to.tl() {
                return None;
            }
            let n = info.line_to_axis(m.from.l()).filter(|&n| n < fba)?;
            let promo = escape.promo(k);
            match u[n].iter().find(|&i| matches!(info.entry(n, i), Entry::Physical { m: e, promo: p, .. } if *e == m && *p == promo)) {
                Some(i) => coords.push((n, i)),
                None if free.is_none() => free = Some(n),
                None => return None,
            }
        }
        let free = free?;
        let fixed = coords.iter().fold(1u64 << free, |f, &(n, _)| f | 1 << n);
        if (0..u.dimension()).any(|n| (n >= fba || fixed >> n & 1 == 0) && !u[n].contains(0)) {
            return None;
        }
        let mut hc = u.clone();
        for n in 0..u.dimension() {
            if n >= fba || fixed >> n & 1 == 0 {
                hc[n].assign_singleton(0);
            }
        }
        for &(n, i) in &coords {
            hc[n].assign_singleton(i);
        }
        *tries += 1;
        cursor.ss = SearchSpace::from_vec(vec![hc]);
        cursor.forget();
        cursor.order = HcOrdering::Natural;
        cursor.branch_pending = false;
        cursor.regions = true;
        cursor.budget = NEAR_ESCAPE_STEPS;
        let found = cursor.next_with(info, s, &mut |_| {}).ok().flatten();
        cursor.forget();
        found
    }

    /// Whether `act` is a legal action of the side to move in `s` (any legal action: wasted
    /// moves or not), played and taken back.
    fn is_legal(s: &mut State, act: &MoveSeq) -> bool {
        let player = s.get_present().1;
        let mark = s.mark();
        let mut ok = true;
        for (i, &m) in act.iter().enumerate() {
            if s.get_board_ptr(m.from.l(), m.from.t(), player).is_none()
                || s.get_timeline_end(m.from.l()) != (m.from.t(), player)
                || s.get_board_ptr(m.to.l(), m.to.t(), player).is_none()
                || !s.apply_promo::<false>(m, act.promo(i))
            {
                ok = false;
                break;
            }
        }
        let ok = ok && s.submit::<false>() && !s.royal_capturable(s.get_present().1);
        s.unmake(mark);
        ok
    }

    /// One of the escapes found last (`escapes`) that is legal in `s` too (moved to the front):
    /// an exact refutation of the check, without building the escape search. The replies to
    /// the checks of one scan are mostly the same few actions.
    fn replay_escape(&mut self, s: &mut State) -> bool {
        let _prof = crate::misc::prof::scope(11);
        for i in 0..self.escapes.len() {
            if Self::is_legal(s, &self.escapes[i]) {
                let e = self.escapes.remove(i);
                self.escapes.insert(0, e);
                return true;
            }
        }
        false
    }

    /// Whether the side to move is checkmated: `No` escape is a proven mate, `Yes` an escape (or
    /// no check), `Unknown` a search that ran out of `steps` or `deadline`. Uses `mate_memo`.
    fn mate_status(&mut self, s: &mut State, steps: u32, deadline: Option<Instant>) -> Evasion {
        if !self.in_check(s) {
            return Evasion::Yes;
        }
        let key = s.hash();
        if let Some(e) = self.mate_memo.get(key, steps) {
            return e;
        }
        let (e, spent) = if self.replay_escape(s) { (Evasion::Yes, 0) } else { self.evasion(s, steps, deadline) };
        // An interrupted search proves nothing about a larger budget.
        if e != Evasion::Unknown || !interrupted() {
            self.mate_memo.put(key, e, spent);
        }
        e
    }

    /// Whether the side to move is checkmated, searching `TRAVEL_MATE_STEPS` (or `mate_recheck`
    /// if larger) hypercuboids for an escape. A search that runs out counts as an escape.
    fn is_mate(&mut self, s: &mut State) -> bool {
        self.mate_status(s, TRAVEL_MATE_STEPS.max(self.mate_recheck), None) == Evasion::No
    }

    /// Finds a mate in one by a checking travel back from an optional board (which
    /// `without_future` leaves out), trying the first `ROOT_FUTURE_MATE_PROBE` actions of each
    /// within `ROOT_PROBE_STEPS` hypercuboids.
    fn future_mate_in_one(&mut self, s: &mut State, info: &HcInfo, ss: &SearchSpace, scratch: &mut OrderScratch) -> Option<MoveSeq> {
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        let (lo, hi) = s.get_lines_range();
        let optional: Vec<usize> = (lo..=hi)
            .filter(|&l| !(l >= amin && l <= amax && s.get_timeline_end(l) == present))
            .filter_map(|l| info.line_to_axis(l))
            .collect();
        if optional.is_empty() {
            return None;
        }
        // Checking travels from optional boards: departure (axis, coordinate) and, unless the
        // travel branches off a new timeline, arrival (axis, coordinate).
        let fba = info.first_branch_axis();
        let mut travels = Vec::new();
        let mut det = CheckDetector::new(info, s, scratch);
        let u = info.get_universe();
        // Branch axes share their entries: the first one stands for all.
        for n in 0..info.dimension().min(fba + 1) {
            for i in u[n].iter() {
                if let Entry::Arriving { idx, fa, .. } = info.entry(n, i) {
                    let t = (*fa as usize, *idx, if n < fba { Some((n, i)) } else { None });
                    if optional.contains(&t.0) && !travels.contains(&t) && det.gives_check(n, i) {
                        travels.push(t);
                    }
                }
            }
        }
        det.finish(scratch);
        let mut cursor = BestFirstCursor::default();
        for (k, &(fa, idx, arrival)) in travels.iter().enumerate() {
            let mut space = SearchSpace::default();
            for hc in &ss.hcs {
                if !hc[fa].contains(idx)
                    || optional.iter().any(|&p| p != fa && !hc[p].contains(0))
                    || arrival.is_some_and(|(n, i)| !hc[n].contains(i))
                {
                    continue;
                }
                let mut h = hc.clone();
                for &p in &optional {
                    h[p].assign_singleton(if p == fa { idx } else { 0 });
                }
                if let Some((n, i)) = arrival {
                    h[n].assign_singleton(i);
                }
                space.hcs.push(h);
            }
            if k == 0 {
                self.start_actions(s, info, &mut cursor, scratch, space, false);
            } else {
                cursor.restart(info, space);
            }
            cursor.set_budget(Some(ROOT_PROBE_STEPS));
            for _ in 0..ROOT_FUTURE_MATE_PROBE {
                let act = cursor.next(info, s);
                // An interrupted enumeration finds no action, mate or not.
                if interrupted() {
                    return None;
                }
                let Some(act) = act else { break };
                let mark = Self::make(s, &act);
                let mate = self.is_mate(s);
                s.unmake(mark);
                if mate && !interrupted() {
                    return Some(act);
                }
            }
        }
        None
    }

    /// The sub-space of `ss` whose actions contain a checking entry or any travel, where most
    /// mates in one are. All travels are included since the detector misses cross-timeline checks.
    /// Only its last hypercuboids are built: a cursor bounded to `steps` hypercuboids, which
    /// takes them from the back, does not reach the others (they number checking entries times
    /// hypercuboids, times branch axes for travels: 187k of them, 721 MB, at a root of 1029
    /// actions). Only a natural cursor's problems, which may drop whole hypercuboids without
    /// a step, can make it run out early: the quick scan then ends sooner, the full one follows.
    fn checking_space(&mut self, s: &State, info: &HcInfo, ss: &SearchSpace, scratch: &mut OrderScratch, steps: u32) -> SearchSpace {
        let dim = info.dimension();
        let fba = info.first_branch_axis();
        let mut checking: Vec<(usize, Index)> = Vec::new();
        {
            let mut det = CheckDetector::new(info, s, scratch);
            let u = info.get_universe();
            for n in 0..dim.min(fba + 1) {
                for i in u[n].iter() {
                    if n >= fba || matches!(info.entry(n, i), Entry::Arriving { .. }) || det.gives_check(n, i) {
                        checking.push((n, i));
                    }
                }
            }
            det.finish(scratch);
        }
        // Built back to front: one more nonempty hypercuboid than the cursor can take, so that
        // it never runs out of them either.
        let mut space = SearchSpace::default();
        let mut left = steps as usize + 1;
        let mut add = |hc: &Hc, n: usize, i: Index| {
            let mut h = hc.clone();
            h[n].assign_singleton(i);
            if !h.is_empty() {
                left -= 1;
            }
            space.hcs.push(h);
            left == 0
        };
        'build: for &(n, i) in checking.iter().rev() {
            for hc in ss.hcs.iter().rev() {
                if n < fba {
                    if hc[n].contains(i) && add(hc, n, i) {
                        break 'build;
                    }
                } else {
                    for b in (fba..dim).rev() {
                        if hc[b].contains(i) && add(hc, b, i) {
                            break 'build;
                        }
                    }
                }
            }
        }
        space.hcs.reverse();
        space
    }

    /// A checkmate in one among the legal actions of `s`: first the actions containing a
    /// precomputed checking entry or a travel (most mates, found at once), then every action,
    /// as far as `budget` goes.
    fn root_mate_scan(&mut self, s: &mut State, info: &mut HcInfo, ss: &SearchSpace, scratch: &mut OrderScratch, budget: &MateBudget) -> ScanEnd {
        info.materialize_branch(s);
        let info: &HcInfo = info;
        let space = self.checking_space(s, info, ss, scratch, ROOT_CHECKING_SCAN_STEPS);
        // The actions the quick scan tried are not tried again, its unresolved checks are.
        let mut memo = ScanMemo::default();
        if !space.hcs.is_empty() {
            let quick = MateBudget { free: ROOT_CHECKING_SCAN_ACTIONS, actions: ROOT_CHECKING_SCAN_ACTIONS, steps: ROOT_CHECKING_SCAN_STEPS, deadline: None };
            if let found @ ScanEnd::Found(_) = self.scan_for_mate(s, info, scratch, space, &quick, &mut memo) {
                return found;
            }
            if interrupted() {
                return ScanEnd::OutOfBudget { tried: memo.seen.len(), unresolved: memo.pending.len() };
            }
        }
        // Then every legal action: the checking entries are not a sure necessary condition (a mate
        // can come from a discovered check, or from one the detector does not flag because it
        // only exists with the other boards' moves played).
        self.scan_for_mate(s, info, scratch, SearchSpace::from_vec(ss.hcs.clone()), budget, &mut memo)
    }

    /// Finds the first mating action of `space` within `budget`, alternating a best-first and a
    /// natural-order enumeration and skipping positions in `memo`. An exhausted space proves no
    /// mate, once the unresolved checks in `memo.pending` are resolved.
    fn scan_for_mate(&mut self, s: &mut State, info: &HcInfo, scratch: &mut OrderScratch, space: SearchSpace, budget: &MateBudget, memo: &mut ScanMemo) -> ScanEnd {
        let mut natural = HcCursor::new(SearchSpace::from_vec(space.hcs.clone()), HcOrdering::Natural);
        natural.budget = budget.steps;
        let mut best_first = BestFirstCursor::default();
        self.start_actions(s, info, &mut best_first, scratch, space, false);
        best_first.set_budget(Some(budget.steps));
        let (mut natural_over, mut best_over) = (false, false);
        let (mut turn, mut tried) = (0usize, 0usize);
        let recheck = TRAVEL_MATE_STEPS.max(self.mate_recheck);
        let out = |tried: usize, memo: &ScanMemo| ScanEnd::OutOfBudget { tried, unresolved: memo.pending.len() };
        while !(natural_over && best_over) {
            // Past the free actions the clock is looked at before each one (and inside its
            // escape search).
            let deadline = budget.deadline.filter(|_| tried >= budget.free);
            if tried >= budget.actions || deadline.is_some_and(|d| Instant::now() >= d) {
                return out(tried, memo);
            }
            turn += 1;
            let use_natural = (turn % 2 == 0 && !natural_over) || best_over;
            let act = if use_natural { natural.next(info, s) } else { best_first.next(info, s) };
            if interrupted() {
                return out(tried, memo);
            }
            let Some(act) = act else {
                // No action left in that enumeration: its space is done, or its hypercuboids are.
                if use_natural {
                    if natural.budget > 0 {
                        return self.resolve_pending(s, budget, tried, memo);
                    }
                    natural_over = true;
                } else {
                    if !best_first.budget_spent() {
                        return self.resolve_pending(s, budget, tried, memo);
                    }
                    best_over = true;
                }
                continue;
            };
            let mark = Self::make(s, &act);
            if !memo.seen.insert(s.hash()) {
                s.unmake(mark);
                continue;
            }
            tried += 1;
            let status = self.mate_status(s, recheck, deadline);
            // What makes the action no mate, to rule out the region around it: no check, or a
            // legal escape (the one just found or replayed, when it still is). Past the free
            // actions only: the free part is bounded by counts, and the time the region takes is
            // paid back by the actions it skips only within a time share.
            let refuted = match status {
                _ if deadline.is_none() => None,
                Evasion::Yes if !self.in_check(s) => Some(None),
                Evasion::Yes => self.escapes.iter().position(|e| Self::is_legal(s, e)).map(|i| Some(self.escapes[i].clone())),
                _ => None,
            };
            s.unmake(mark);
            if let Some(escape) = refuted {
                let pt = if use_natural { natural.last_point() } else { best_first.last_point() }.clone();
                if let Some(region) = self.no_mate_region(s, info, &pt, &act, escape.as_ref()) {
                    natural.exclude(region.clone());
                    best_first.exclude(region);
                }
            }
            match status {
                Evasion::No if !interrupted() => return ScanEnd::Found(act),
                Evasion::Unknown if !interrupted() => memo.pending.push(act),
                _ => {}
            }
        }
        out(tried, memo)
    }

    /// A region around non-mating root action `act` (no check, or `escape` legal) with no mate.
    /// It is the product of per-axis physical moves that keep that fact, over axes whose changed
    /// squares cannot share a ray from a royal or escape source (so they cannot interact).
    fn no_mate_region(&mut self, s: &mut State, info: &HcInfo, pt: &Point, act: &MoveSeq, escape: Option<&MoveSeq>) -> Option<Slice> {
        let fba = info.first_branch_axis();
        if fba > 64 {
            return None;
        }
        // Worth the cost (a few dozen positions played) only when the region can be large:
        // at least two axes playing a physical move with a few alternatives each.
        let u = info.get_universe();
        let wide = (0..fba)
            .filter(|&y| {
                matches!(info.entry(y, pt[y]), Entry::Physical { .. })
                    && u[y].iter().filter(|&e| matches!(info.entry(y, e), Entry::Physical { .. })).count() >= REGION_MIN_MOVES
            })
            .count();
        if wide < 2 {
            return None;
        }
        // A castling escape's legality also depends on the squares its king passes (origins this
        // does not track): an escape with a move along a rank of two or more squares is left
        // alone.
        if escape.is_some_and(|d| d.iter().any(|m| m.from.tl() == m.to.tl() && m.from.y() == m.to.y() && (m.to.x() - m.from.x()).abs() > 1)) {
            return None;
        }
        let player = s.get_present().1;
        // (axis, the moves that keep the fact, squares where they change the board, line,
        // half-turn of the board the move adds)
        let mut cands: Vec<(usize, IntegerSet, Bitboard, i32, i32)> = Vec::new();
        for y in 0..fba {
            let Entry::Physical { m: ma, b: ba, .. } = info.entry(y, pt[y]) else { continue };
            let (ma, ba) = (*ma, *ba);
            // The action with this move replaced in place: a later move may travel onto the
            // board it leaves (a branch only once it is played).
            let Some(at) = act.iter().position(|&m| m == ma) else { continue };
            let mark = s.mark();
            for (i, &m) in act[..at].iter().enumerate() {
                s.apply_promo::<true>(m, act.promo(i));
            }
            let others = s.mark();
            let mut set = IntegerSet::singleton(pt[y]);
            let mut diff: Bitboard = 0;
            for e in u[y].iter() {
                let Entry::Physical { m, b, victim, .. } = info.entry(y, e) else { continue };
                if e == pt[y] || *victim == KING_W || *victim == ROYAL_QUEEN_W {
                    continue;
                }
                let (m, b) = (*m, *b);
                s.apply_move::<true>(m);
                for &m in &act[at + 1..] {
                    s.apply_move::<true>(m);
                }
                s.submit::<true>();
                let holds = match escape {
                    None => !s.has_phantom_check(),
                    Some(d) => Self::is_legal(s, d),
                };
                s.unmake(others);
                if holds {
                    set.insert(e);
                    diff |= board_diff(&b, &ba);
                }
            }
            s.unmake(mark);
            if set.len() > 1 {
                cands.push((y, set, diff, ma.from.l(), 2 * ma.from.t() + player as i32 + 1));
            }
        }
        if cands.is_empty() {
            return None;
        }
        // Two candidates interact when a changed square of each lies on one ray from an origin
        // (a royal, or an escape move's source). Changed squares lie on half-turns v and v + 1;
        // squares on different lines share a ray only when every nonzero offset equals k.
        let mark = s.mark();
        for (i, &m) in act.iter().enumerate() {
            s.apply_promo::<true>(m, act.promo(i));
        }
        s.submit::<true>();
        if let Some(d) = escape {
            for (i, &m) in d.iter().enumerate() {
                s.apply_promo::<true>(m, d.promo(i));
            }
            s.submit::<true>();
        }
        let defender = !player;
        let (size_x, size_y) = s.get_board_size();
        let (lo, hi) = s.get_lines_range();
        let sources: Vec<(i32, i32, i32, i32)> = escape
            .map(|d| d.iter().map(|m| (m.from.x(), m.from.y(), m.from.l(), 2 * m.from.t() + defender as i32)).collect())
            .unwrap_or_default();
        // Whether the board at (l, w) exists (or is the phantom copy of a line's last board),
        // and whether an origin stands on (x, y) of it.
        let origin_at = |s: &State, x: i32, y: i32, l: i32, w: i32| -> Option<bool> {
            if l < lo || l > hi {
                return None;
            }
            let b = s.get_board_ptr(l, w >> 1, w & 1 != 0).or_else(|| {
                let p = w - 1;
                let end = s.get_timeline_end(l);
                (2 * end.0 + end.1 as i32 == p).then(|| s.get_board_ptr(l, p >> 1, p & 1 != 0)).flatten()
            })?;
            let royal = b.royal() & if defender { b.black() } else { b.white() } & !b.wall() & pmask(y * 8 + x) != 0;
            Some(royal || sources.contains(&(x, y, l, w)))
        };
        // An origin on the line through (x, y, l, w) with step (sx, sy, sl, st) (st in whole
        // turns), past the point (walking `dir` = -1 from it backwards, or +1 forwards).
        let origin_on = |s: &State, (x, y, l, w): (i32, i32, i32, i32), (sx, sy, sl, st): (i32, i32, i32, i32), dir: i32| -> bool {
            let (mut x, mut y, mut l, mut w) = (x, y, l, w);
            loop {
                x += dir * sx;
                y += dir * sy;
                l += dir * sl;
                w += dir * 2 * st;
                if x < 0 || y < 0 || x >= size_x || y >= size_y {
                    return false;
                }
                match origin_at(s, x, y, l, w) {
                    None => return false,
                    Some(true) => return true,
                    Some(false) => {}
                }
            }
        };
        let mut conflicts = vec![0u64; cands.len()];
        for i in 0..cands.len() {
            for j in i + 1..cands.len() {
                let (ci, cj) = (&cands[i], &cands[j]);
                let k = (cj.3 - ci.3).abs();
                let sl = (cj.3 - ci.3).signum();
                let mut hit = false;
                'pairs: for wi in [ci.4, ci.4 + 1] {
                    for wj in [cj.4, cj.4 + 1] {
                        if (wj - wi) % 2 != 0 {
                            continue;
                        }
                        let dt = (wj - wi) / 2;
                        if dt != 0 && dt.abs() != k {
                            continue;
                        }
                        let st = dt.signum();
                        for p in marked_pos(ci.2) {
                            let (x1, y1) = (p & 7, p >> 3);
                            for sx in -1..=1 {
                                for sy in -1..=1 {
                                    let (x2, y2) = (x1 + sx * k, y1 + sy * k);
                                    if x2 < 0 || y2 < 0 || x2 >= 8 || y2 >= 8 || cj.2 & pmask(y2 * 8 + x2) == 0 {
                                        continue;
                                    }
                                    let step = (sx, sy, sl, st);
                                    if origin_on(s, (x1, y1, ci.3, wi), step, -1) || origin_on(s, (x2, y2, cj.3, wj), step, 1) {
                                        hit = true;
                                        break 'pairs;
                                    }
                                }
                            }
                        }
                    }
                }
                if hit {
                    conflicts[i] |= 1 << j;
                    conflicts[j] |= 1 << i;
                }
            }
        }
        s.unmake(mark);
        let mut order: Vec<usize> = (0..cands.len()).collect();
        order.sort_by_key(|&j| std::cmp::Reverse(cands[j].1.len()));
        let mut chosen = 0u64;
        for j in order {
            if conflicts[j] & chosen == 0 {
                chosen |= 1 << j;
            }
        }
        if chosen == 0 {
            return None;
        }
        let mut region = Slice::new();
        for (n, &c) in pt.iter().enumerate() {
            region.fix_axis(n, IntegerSet::singleton(c));
        }
        for (j, c) in cands.into_iter().enumerate() {
            if chosen >> j & 1 != 0 {
                region.fix_axis(c.0, c.1);
            }
        }
        if REGION_VERIFY.load(Ordering::Relaxed) {
            Self::verify_region(s, info, &region, escape);
        }
        Some(region)
    }

    /// Diagnostics: the fact of `region` (see `no_mate_region`) tested on its legal actions.
    fn verify_region(s: &mut State, info: &HcInfo, region: &Slice, escape: Option<&MoveSeq>) {
        let hc = Hc::new(region.fixed.iter().map(|(_, c)| c.clone()).collect());
        let mut cursor = HcCursor::new(SearchSpace::from_vec(vec![hc]), HcOrdering::Natural);
        REGION_STATS[0].fetch_add(1, Ordering::Relaxed);
        for _ in 0..REGION_VERIFY_POINTS {
            let Some(a) = cursor.next(info, s) else { break };
            let mark = Self::make(s, &a);
            let holds = match escape {
                None => !s.has_phantom_check(),
                Some(d) => Self::is_legal(s, d),
            };
            s.unmake(mark);
            REGION_STATS[1].fetch_add(1, Ordering::Relaxed);
            if !holds {
                REGION_STATS[2].fetch_add(1, Ordering::Relaxed);
                eprintln!("region broken: {} ({})", Action::from_seq(&a, s), if escape.is_some() { "escape" } else { "no check" });
            }
        }
    }

    /// Re-searches the unresolved checks in `memo.pending`, doubling the budget each round until
    /// the deadline (or `budget.steps`). With none left unresolved, the space has no mate.
    fn resolve_pending(&mut self, s: &mut State, budget: &MateBudget, tried: usize, memo: &mut ScanMemo) -> ScanEnd {
        let mut steps = TRAVEL_MATE_STEPS.max(self.mate_recheck);
        let deadline = budget.deadline.filter(|_| tried >= budget.free);
        while !memo.pending.is_empty() {
            if steps >= budget.steps || interrupted() || deadline.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            steps = steps.saturating_mul(2).min(budget.steps);
            let mut i = 0;
            while i < memo.pending.len() {
                let act = memo.pending[i].clone();
                let mark = Self::make(s, &act);
                let status = self.mate_status(s, steps, deadline);
                s.unmake(mark);
                if interrupted() {
                    return ScanEnd::OutOfBudget { tried, unresolved: memo.pending.len() };
                }
                match status {
                    Evasion::No => return ScanEnd::Found(act),
                    Evasion::Yes => {
                        memo.pending.swap_remove(i);
                    }
                    Evasion::Unknown => i += 1,
                }
                if deadline.is_some_and(|d| Instant::now() >= d) {
                    break;
                }
            }
        }
        if memo.pending.is_empty() {
            ScanEnd::Exhausted
        } else {
            ScanEnd::OutOfBudget { tried, unresolved: memo.pending.len() }
        }
    }

    /// What `MateVerify` allows the search for a checkmate in one at the root, given the move's
    /// time plan (none: an analysis without a limit). Returns the scan's budget and the steps of
    /// the second look at an evasion search that ran out (`MATE_RECHECK_STEPS`).
    fn root_mate_budget(&self, plan: Option<&TimePlan>) -> (MateBudget, u32) {
        let clock = plan.is_some_and(|p| p.clock);
        let now = Instant::now();
        let mut b = MateBudget { free: ROOT_SCAN_ACTIONS, actions: ROOT_SCAN_MORE_ACTIONS, steps: ROOT_SCAN_MORE_STEPS, deadline: None };
        let mut recheck = MATE_RECHECK_STEPS;
        // A game never spends more than a quarter of the move on it, whatever is asked.
        let game_cap = plan.map(|p| Duration::from_millis(p.optimum / 4));
        let ms = |n: u64| Duration::from_millis(n);
        match self.mate_verify {
            MateVerify::Counted => b.actions = ROOT_SCAN_ACTIONS,
            MateVerify::Auto if clock => {
                let p = plan.expect("clock plan");
                b.deadline = Some(now + ms((p.optimum / ROOT_SCAN_MORE_DIV).min(ROOT_SCAN_MORE_CAP_MS)));
            }
            MateVerify::Auto => {
                b.actions = 1 << 22;
                b.steps = 1 << 24;
                recheck = 1 << 16;
                // A fixed movetime spends at most a quarter of it here, as a game does: with a
                // thousand root actions the whole second would leave no time for depth 1.
                b.deadline = Some(now + game_cap.map_or(ms(ROOT_SCAN_ANALYSIS_MS), |c| c.min(ms(ROOT_SCAN_ANALYSIS_MS))));
            }
            MateVerify::Millis(n) => {
                b.actions = 1 << 22;
                b.steps = 1 << 24;
                b.deadline = Some(now + game_cap.filter(|_| clock).map_or(ms(n), |c| ms(n).min(c)));
                if !clock {
                    recheck = 1 << 16;
                }
            }
            MateVerify::Exhaustive => {
                b.actions = usize::MAX;
                b.steps = u32::MAX;
                recheck = u32::MAX;
                b.deadline = game_cap.filter(|_| clock).map(|c| now + c);
            }
        }
        (b, recheck)
    }

    /// Root actions `roots` lacks: with a move on a board the side to move need not play (the
    /// ones `without_future` leaves out), then if `losing` any other, wasted moves included (see
    /// `wasted_problem`). At most `ROOT_WIDEN_CAP` of each, in the cursor's order (checks, then
    /// captures), travels first; and whether that is every legal action.
    fn root_widen(&self, root: &State, roots: &[(i32, MoveSeq)], losing: bool) -> (Vec<(i32, MoveSeq)>, bool) {
        let (mut hc, ss) = HcInfo::build_hc(root);
        let mut seen: std::collections::HashSet<MoveSeq> = roots.iter().map(|r| r.1.clone()).collect();
        let mut out: Vec<(i32, MoveSeq)> = Vec::new();
        let mut complete = false;
        for wasted in [false, true] {
            if if wasted { !losing } else { !Self::trims_future(root, &hc, &ss) } {
                continue;
            }
            hc.keep_wasted = wasted;
            let space = if wasted { SearchSpace::from_vec(ss.hcs.clone()) } else { Self::future_only(root, &hc, &ss) };
            let mut cursor = BestFirstCursor::default();
            self.start_actions(root, &hc, &mut cursor, &mut OrderScratch::default(), space, false);
            if wasted {
                cursor.set_budget(Some(ROOT_GEN_STEPS));
            }
            let first = out.len();
            while out.len() < first + ROOT_WIDEN_CAP {
                let Some(a) = cursor.next(&hc, root) else {
                    complete = wasted && !cursor.budget_spent() && !interrupted();
                    break;
                };
                if !self.root_excluded(&a) && seen.insert(a.clone()) {
                    out.push((self.action_score(root, &a, 0), a));
                }
            }
        }
        out.sort_by_key(|(_, a)| !a.iter().any(|m| m.from.tl() != m.to.tl()));
        (out, complete)
    }

    /// Order the node's coordinates into `cursor` and start it on `ss`.
    /// Order the node's coordinates into `cursor` and start it on `ss`; with `defer`, the
    /// branch axes are ordered once the cursor needs them (`next_with` and `branch_order`).
    fn start_actions(&self, s: &State, info: &HcInfo, cursor: &mut BestFirstCursor, scratch: &mut OrderScratch, ss: SearchSpace, defer: bool) {
        let (orders, scores) = cursor.ordering_mut();
        let branch = if defer { BranchOrder::Defer } else { BranchOrder::Now };
        // Interior nodes skip the axes no hypercuboid varies (see `OrderScratch::skipped`).
        let fba = info.first_branch_axis();
        scratch.skipped.clear();
        if defer {
            scratch.skipped.extend((0..fba).map(|n| ss.hcs.iter().all(|hc| hc[n].single().is_some() || hc[n].is_empty())));
        }
        scratch.skip = true;
        self.node_ordering(s, info, true, scratch, orders, scores, 0..usize::MAX, branch);
        scratch.skip = false;
        cursor.forget();
        cursor.set_branch_pending(defer && info.first_branch_axis() < info.dimension());
        cursor.restart(info, ss);
    }

    /// `start_actions` (not deferred) for `travel_mate`'s probe, whose spaces hold a single
    /// coordinate on every branch axis: the branch axis scores only its null coordinate and
    /// the `needed` ones.
    fn start_travel_probe(&self, s: &State, info: &HcInfo, cursor: &mut BestFirstCursor, scratch: &mut OrderScratch, ss: SearchSpace, needed: &[Index]) {
        let (orders, scores) = cursor.ordering_mut();
        let fba = info.first_branch_axis();
        scratch.skipped.clear();
        self.node_ordering(s, info, true, scratch, orders, scores, 0..fba, BranchOrder::Now);
        let u = info.get_universe();
        if fba < u.dimension() {
            let cont = scratch.cont;
            let threat = std::mem::take(&mut scratch.threat);
            let mut detector = Some(CheckDetector::new(info, s, scratch));
            let filler = Self::activated_lines(s).into_iter().filter_map(|l| info.line_to_axis(l)).any(|n| n == fba);
            let sc = &mut scores[fba];
            sc.clear();
            sc.resize(u[fba].max().map(|i| i as usize + 1).unwrap_or(0), 0);
            for i in std::iter::once(0).chain(needed.iter().copied()) {
                if u[fba].contains(i) {
                    let score = self.coord_score(s, info, fba, i, &mut detector, None, cont, &threat);
                    sc[i as usize] = if filler && i != 0 { (score / FILLER_DIV & !1) | (score & 1) } else { score };
                }
            }
            let o = &mut orders.lists[fba];
            o.clear();
            o.extend(u[fba].iter());
            info.split_order(fba, o, &mut orders.splits[fba]);
            if let Some(d) = detector {
                d.finish(scratch);
            }
            scratch.threat = threat;
        }
        cursor.forget();
        cursor.set_branch_pending(false);
        cursor.restart(info, ss);
    }

    /// Score the axes `start_actions` skipped, before the cursor is restarted on a space that
    /// may vary them.
    fn order_skipped(&self, s: &State, info: &HcInfo, scratch: &mut OrderScratch, cursor: &mut BestFirstCursor) {
        let skipped = std::mem::take(&mut scratch.skipped);
        let (orders, scores) = cursor.ordering_mut();
        for (n, _) in skipped.iter().enumerate().filter(|x| *x.1) {
            self.node_ordering(s, info, true, scratch, orders, scores, n..n + 1, BranchOrder::Now);
        }
    }

    /// The deferred branch-axis ordering of `start_actions`.
    fn branch_order(&self, s: &State, info: &HcInfo, scratch: &mut OrderScratch, orders: &mut AxisOrders, scores: &mut Vec<Vec<i32>>) {
        let fba = info.first_branch_axis();
        self.node_ordering(s, info, true, scratch, orders, scores, fba..fba + 1, BranchOrder::Recorded);
    }

    fn action_score(&self, s: &State, act: &MoveSeq, ply: usize) -> i32 {
        let mut sc = 0;
        let activated = Self::activated_lines(s);
        let cont = if ply <= MAX_PLY { self.cont_rows(s, ply) } else { NO_CONT };
        for m in act {
            let (mover, victim) = mover_victim(s, m);
            let mut v = 0;
            if victim != NO_PIECE {
                v += 10_000 + 10 * piece_value(victim) - piece_value(mover) / 10;
            } else {
                v += self.order_value(mover, m, s.get_present().1, cont) / 3 / 4;
            }
            if m.from.tl() != m.to.tl() && victim == NO_PIECE {
                v -= 300;
            }
            // (A move on a board activated by the action's new timeline: see `node_ordering`.)
            sc += if m.from.l() == m.to.l() && activated.contains(&m.from.l()) { v / FILLER_DIV } else { v };
        }
        if ply <= MAX_PLY {
            if self.killers[ply][0].as_ref() == Some(act) {
                sc += 8000;
            } else if self.killers[ply][1].as_ref() == Some(act) {
                sc += 7000;
            }
        }
        sc
    }

    /// The first `cap` actions of `s` in the order an interior node would try them (diagnostics).
    pub fn node_order(&self, s: &State, cap: usize) -> Vec<MoveSeq> {
        // ORDER_NO_FUTURE: without moves on optional boards, as interior nodes enumerate.
        self.node_order_with(s, cap, std::env::var_os("ORDER_NO_FUTURE").is_some())
    }

    /// `node_order`, without moves on optional boards when `no_future`.
    pub fn node_order_with(&self, s: &State, cap: usize, no_future: bool) -> Vec<MoveSeq> {
        let (info, ss) = HcInfo::build_hc(s);
        let ss = if no_future { Self::without_future(s, &info, &ss) } else { ss };
        let mut agen = BestFirstCursor::default();
        self.start_actions(s, &info, &mut agen, &mut OrderScratch::default(), ss, false);
        let mut out = Vec::new();
        let mut exhausted = false;
        while out.len() < cap && !exhausted {
            let mut batch: Vec<(i32, MoveSeq)> = Vec::new();
            while batch.len() < BATCH {
                match agen.next(&info, s) {
                    None => {
                        exhausted = true;
                        break;
                    }
                    Some(a) => batch.push((self.action_score(s, &a, 1), a)),
                }
            }
            batch.sort_by(|a, b| b.0.cmp(&a.0));
            out.extend(batch.into_iter().map(|x| x.1));
        }
        out.truncate(cap);
        out
    }

    /// The star of a node's space `hcs` (ordered by `orders`), searched before the rest: for
    /// each hypercuboid with two or more boards to choose on, its best point (every board on
    /// its first non-travel coordinate in the order), each single physical move away from it,
    /// and each travel between two of its boards, every other board on its best coordinate.
    /// Actions differ mostly in moves on boards that do not touch each other: at many-timeline
    /// nodes the best point and single alternatives gave nearly all cutoffs (rates 40-60% and
    /// 13-17%) while combinations, two thirds of the actions searched in best-first order,
    /// gave 2-4%. Travels creating a timeline stay with the rest (their ordering is deferred).
    fn star(info: &HcInfo, orders: &AxisOrders, hcs: &[Hc]) -> Vec<Hc> {
        let fba = info.first_branch_axis();
        let nonjump = |n: usize, i: Index| matches!(info.entry(n, i), Entry::Physical { .. } | Entry::Null);
        let mut out = Vec::new();
        for hc in hcs {
            let dim = hc.dimension();
            if (fba..dim).any(|n| !hc[n].contains(0)) || (0..fba).filter(|&n| hc[n].single().is_none()).count() < 2 {
                continue;
            }
            let best = |n: usize| match hc[n].single() {
                Some(i) => Some(i),
                None => orders.axis(n).iter().copied().find(|&i| hc[n].contains(i) && nonjump(n, i)),
            };
            let Some(pt): Option<Vec<Index>> = (0..fba).map(best).collect() else { continue };
            let mut base = hc.clone();
            for n in 0..dim {
                base[n].assign_singleton(if n < fba { pt[n] } else { 0 });
            }
            for n in 0..fba {
                if hc[n].single().is_some() {
                    continue;
                }
                let mut moves = IntegerSet::from_bits(&hc[n]);
                moves.erase_if(|i| i == pt[n] || !matches!(info.entry(n, i), Entry::Physical { .. }));
                if !moves.is_empty() {
                    let mut h = base.clone();
                    h[n].assign(&moves);
                    out.push(h);
                }
            }
            for a in 0..fba {
                let mut deps = IntegerSet::from_bits(&hc[a]);
                deps.erase_if(|i| !matches!(info.entry(a, i), Entry::Departing { .. }));
                if deps.is_empty() {
                    continue;
                }
                for b in (0..fba).filter(|&b| b != a) {
                    let mut arrs = IntegerSet::from_bits(&hc[b]);
                    arrs.erase_if(|i| !matches!(info.entry(b, i), Entry::Arriving { fa, .. } if *fa as usize == a));
                    if !arrs.is_empty() {
                        let mut h = base.clone();
                        h[a].assign(&deps);
                        h[b].assign(&arrs);
                        out.push(h);
                    }
                }
            }
            out.push(base);
        }
        out
    }

    /// The moves of the last action `cursor` found that are not first in their boards' orders:
    /// (axis, coordinate).
    fn off_best(cursor: &BestFirstCursor) -> Vec<(usize, Index)> {
        let scores = cursor.scores();
        cursor
            .last_point()
            .iter()
            .enumerate()
            .filter(|&(n, &c)| c != 0 && scores.get(n).and_then(|a| a.get(c as usize)).is_none_or(|&v| scores[n].iter().any(|&x| x > v)))
            .map(|(n, &c)| (n, c))
            .collect()
    }

    /// Whether the last action `cursor` found plays two or more boards and its moves' ranks in
    /// their boards' orders sum to `RANK_PER_BOARD` per board or more.
    /// The checking semimoves of the last action `cursor` found (marked by their ordering
    /// scores' lowest bit), when it also plays other boards; empty otherwise.
    /// The largest exchange loss (`exchange_loss` on its result board) of the last action's
    /// physical and arriving semimoves: what its most exposed moved piece stands to lose.
    fn see_loss(cursor: &BestFirstCursor, info: &HcInfo, player: bool) -> i32 {
        let mut worst = 0;
        for (n, &c) in cursor.last_point().iter().enumerate() {
            if c == 0 || n >= info.first_branch_axis() {
                continue;
            }
            if let Entry::Physical { m, b, mover, .. } | Entry::Arriving { m, b, mover, .. } = info.entry(n, c) {
                worst = worst.max(exchange_loss(b, m.to.xy(), player, piece_value(*mover)));
            }
        }
        worst
    }

    fn check_part(cursor: &BestFirstCursor) -> Vec<(usize, Index)> {
        let scores = cursor.scores();
        let (mut part, mut played) = (Vec::new(), 0);
        for (n, &c) in cursor.last_point().iter().enumerate() {
            if c == 0 {
                continue;
            }
            played += 1;
            if scores.get(n).and_then(|a| a.get(c as usize)).is_some_and(|&v| v & 1 == 1) {
                part.push((n, c));
            }
        }
        if part.len() == played {
            part.clear();
        }
        part
    }

    fn weak_on_boards(cursor: &BestFirstCursor, per_board: u32) -> bool {
        let scores = cursor.scores();
        let (mut ranks, mut boards) = (0u32, 0u32);
        for (n, &c) in cursor.last_point().iter().enumerate() {
            // Coordinate 0 is the null move (a board left unplayed).
            if c == 0 {
                continue;
            }
            let Some(&v) = scores.get(n).and_then(|a| a.get(c as usize)) else { return false };
            boards += 1;
            ranks += scores[n].iter().filter(|&&x| x > v).count() as u32;
        }
        boards >= 2 && ranks >= per_board * boards
    }

    fn is_tactical(s: &State, act: &MoveSeq) -> bool {
        let h = s.get_board_size().1;
        act.iter().any(|m| Self::tactical_move(s, m, h))
    }

    /// Whether the move `m` captures or promotes (`h`: the board height).
    fn tactical_move(s: &State, m: &FullMove, h: i32) -> bool {
        let (pc, victim) = mover_victim(s, m);
        victim != NO_PIECE || ((pc == PAWN_W || pc == BRAWN_W) && m.to.y() == promotion_rank(h, s.get_present().1) && m.from.tl() == m.to.tl())
    }

    /// Whether the tactical action `act` repeats captures and promotions already searched at
    /// this node (`seen`), only with other moves on its other boards; records them if not.
    fn repeats_tactics(s: &State, act: &MoveSeq, seen: &mut Vec<Vec<FullMove>>) -> bool {
        let h = s.get_board_size().1;
        let part: Vec<FullMove> = act.iter().filter(|m| Self::tactical_move(s, m, h)).copied().collect();
        if part.len() == act.len() {
            return false;
        }
        if seen.contains(&part) {
            return true;
        }
        seen.push(part);
        false
    }

    /// Whether a quiet physical move of `act` newly attacks the zone of an exposed enemy royal
    /// (its square and the squares next to it) on its board: one with at most one pawn of its
    /// own next to it, or a hole next to it.
    fn king_pressure(s: &State, act: &MoveSeq) -> Vec<FullMove> {
        let c = s.get_present().1;
        act.iter().copied().filter(|m| {
            if m.from.tl() != m.to.tl() {
                return false;
            }
            let b = s.board(m.from.l(), m.from.t(), c);
            let royals = b.royal() & b.hostile(c);
            if royals == 0 {
                return false;
            }
            use crate::core::bitboard::{bishop_attack, king_attack, knight_attack, queen_attack, rook_attack};
            let mut zone = 0;
            let shield = b.pawn() & b.hostile(c);
            // (Or one with a hole next to it: a square an enemy queen attacks that only the
            // royal defends, as g7 after the h6 bishop trade with the queen on h6.)
            let queens = b.queen() & b.hostile(!c);
            for r in marked_pos(royals) {
                let near = king_attack(r);
                let hole = queens != 0 && marked_pos(near & !b.friendly(!c)).any(|z| {
                    let att = b.attacks_to(z);
                    att & queens != 0 && att & b.hostile(c) & !b.royal() == 0
                });
                if hole || marked_pos(near & shield).count() <= 1 {
                    zone |= near;
                }
            }
            let (f, t) = (m.from.xy(), m.to.xy());
            let occ = b.occupied();
            let occ_after = (occ & !pmask(f)) | pmask(t);
            let att = |sq: i32, o| match b.kind(f) {
                QUEEN_W | PRINCESS_W => queen_attack(sq, o),
                BISHOP_W => bishop_attack(sq, o),
                ROOK_W => rook_attack(sq, o),
                KNIGHT_W => knight_attack(sq),
                _ => 0,
            };
            att(t, occ_after) & zone != 0 && att(f, occ) & zone == 0
        })
        .collect()
    }

    /// Play an action generated as legal for `s`; undo with `s.unmake(mark)`.
    fn make(s: &mut State, act: &MoveSeq) -> Mark {
        let _prof = crate::misc::prof::scope(7);
        let mark = s.mark();
        for (i, &m) in act.iter().enumerate() {
            s.apply_promo::<true>(m, act.promo(i));
        }
        s.submit::<true>();
        mark
    }

    /// Play a remembered action (TT/killer) only if it is legal in `s`.
    fn make_checked(s: &mut State, act: &MoveSeq) -> Option<Mark> {
        Self::make_legal(s, act, false)
    }

    /// `make_checked`; with `keep_wasted`, also an action with a wasted move (the best action
    /// of a node that had to search those, see `wasted_problem`).
    fn make_legal(s: &mut State, act: &MoveSeq, keep_wasted: bool) -> Option<Mark> {
        let _prof = crate::misc::prof::scope(11);
        let player = s.get_present().1;
        let mark = s.mark();
        let mut ok = true;
        // Bit i: move i created a timeline (moves past the 64th count as creating one).
        let mut branching = 0u64;
        for (i, &m) in act.iter().enumerate() {
            if s.get_board_ptr(m.from.l(), m.from.t(), player).is_none()
                || s.get_timeline_end(m.from.l()) != (m.from.t(), player)
                || s.get_board_ptr(m.to.l(), m.to.t(), player).is_none()
            {
                ok = false;
                break;
            }
            if i < 64 && s.get_timeline_end(m.to.l()) != (m.to.t(), player) {
                branching |= 1 << i;
            }
            if !s.apply_promo::<false>(m, act.promo(i)) {
                ok = false;
                break;
            }
        }
        // A remembered action that wastes a move here is not one the search would generate.
        let wasted = |s: &State| !keep_wasted && branching != 0 && plays_wasted_move(s, act, |i| i >= 64 || branching >> i & 1 != 0);
        if ok && !wasted(s) && s.submit::<false>() && !s.royal_capturable(s.get_present().1) {
            return Some(mark);
        }
        s.unmake(mark);
        None
    }

    /// Benchmark: the node work of `negamax` on `s` (ply 1): `travel_mate`'s result and checks,
    /// and the first `cap` actions of the move loop's cursor; with timings.
    pub fn bench_node(&mut self, s: &State, cap: usize) -> (String, f64, String, f64, usize) {
        let mut s = s.clone();
        s.enable_undo();
        let mut nb = self.bufs.pop().unwrap_or_default();
        nb.order.cont = NO_CONT;
        let ss = nb.info.rebuild(&s, true);
        let t = Instant::now();
        let mut tchecks: Vec<MoveSeq> = Vec::new();
        let mate = {
            let NodeBufs { info, order, .. } = &mut *nb;
            self.travel_mate(&mut s, info, &ss, order, Some(&mut tchecks), None, TRAVEL_MATE_COMPLETIONS, None)
        };
        let tm_ms = t.elapsed().as_secs_f64() * 1e3;
        let fmt = |a: &MoveSeq| a.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ");
        let tm = format!("mate {:?} checks [{}]", mate.as_ref().map(fmt), tchecks.iter().map(fmt).collect::<Vec<_>>().join(", "));
        let t = Instant::now();
        let mut first = Self::without_future(&s, &nb.info, &ss);
        let travels = self.optional_travels(&s, &nb.info, &ss, &mut first);
        let mut full = Some(ss);
        {
            let NodeBufs { info, cursor, order, .. } = &mut *nb;
            self.start_actions(&s, info, cursor, order, first, true);
            cursor.limit_classes(travels as i32, TRAVEL_CAPTURE_STEPS);
        }
        let mut acts: Vec<String> = Vec::new();
        let mut end = "exhausted";
        while acts.len() < cap {
            let next = {
                let NodeBufs { info, cursor, order, .. } = &mut *nb;
                cursor.next_with(info, &s, &mut |o, sc| self.branch_order(&s, info, order, o, sc))
            };
            match next {
                Err(NeedBranch) => nb.info.materialize_branch(&s),
                Ok(None) if interrupted() => { end = "interrupted"; break; }
                Ok(None) => {
                    if acts.is_empty() && let Some(f) = full.take() {
                        {
                            let NodeBufs { info, cursor, order, .. } = &mut *nb;
                            self.order_skipped(&s, info, order, cursor);
                        }
                        nb.cursor.restart(&nb.info, f);
                        continue;
                    }
                    break;
                }
                Ok(Some(a)) => {
                    if full.is_some() { Self::travel_class(&mut nb.cursor, travels); }
                    acts.push(fmt(&a));
                }
            }
        }
        let ml_ms = t.elapsed().as_secs_f64() * 1e3;
        self.bufs.push(nb);
        let n = acts.len();
        // The escape search of the side to move (as `is_mate` makes it), unbounded.
        let t = Instant::now();
        let (e, spent) = self.evasion(&s, 1 << 22, None);
        let tm = format!("{} | escape {:?} in {} steps {:.1}ms", tm, e, spent, t.elapsed().as_secs_f64() * 1e3);
        (tm, tm_ms, format!("{} {}: {}", end, n, acts.join(", ")), ml_ms, n)
    }

    /// Owned copy of the position after `act` (for PV reporting).
    fn child(s: &State, act: &MoveSeq) -> State {
        let mut c = s.clone();
        for (i, &m) in act.iter().enumerate() {
            c.apply_promo::<true>(m, act.promo(i));
        }
        c.submit::<true>();
        c
    }

    /// Null move is allowed only when some active board has two non-pawn, non-royal pieces of
    /// the side to move (counted per board); otherwise zugzwang is too common.
    fn has_null_material(s: &State) -> bool {
        let stm = s.get_present().1;
        let (amin, amax) = s.get_active_range();
        (amin..=amax).any(|l| {
            let (t, c) = s.get_timeline_end(l);
            let b = s.board(l, t, c);
            (b.hostile(!stm) & !b.lpawn() & !b.royal()).count_ones() >= 2
        })
    }

    /// Boards the side to move must play this action.
    fn mandatory_boards(s: &State) -> usize {
        let present = s.get_present();
        let (amin, amax) = s.get_active_range();
        (amin..=amax).filter(|&l| s.get_timeline_end(l) == present).count()
    }

    /// Whether `without_future` leaves out any point of `ss` (a move on an optional board).
    fn trims_future(s: &State, info: &HcInfo, ss: &SearchSpace) -> bool {
        let (optional, activated) = Self::optional_axes(s, info);
        let rest: Vec<usize> = optional.iter().copied().filter(|n| !activated.contains(n)).collect();
        !optional.is_empty()
            && ss.hcs.iter().any(|hc| {
                Self::future_parts(s, info, hc, &optional, &activated, &rest).iter().any(|(h, opt, keep)| !keep.is_empty() || opt.iter().any(|&n| h[n].has_other_than(0)))
            })
    }

    /// A draw's score in the search, as Stockfish's `value_draw`: -1 or +1 by the node count, so
    /// the search does not settle on the first drawing line it finds (a repetition) when another
    /// is as good.
    #[inline]
    fn value_draw(&self) -> i32 {
        -1 + (self.nodes & 2) as i32
    }

    fn terminal_score(&mut self, s: &State, ply: usize) -> i32 {
        self.proven = true;
        if self.in_check(s) {
            return -(MATE - ply as i32);
        }
        // Stalemate: a draw, unless the exiled-kings rule decides it.
        match s.exiled_kings_loser() {
            Some(loser) if loser == s.get_present().1 => -(MATE - ply as i32),
            Some(_) => MATE - ply as i32,
            None => 0,
        }
    }

    /// `known_check`: whether `s` is in check, when the caller already knows.
    /// Evasions that raise alpha inside the window extend the PV table (mates end in them);
    /// in a null window none can, so only PV windows pay for it.
    /// 1 << 18 where two or more boards must be played: the butterfly history's quarter for
    /// such nodes (a move's worth there depends on the other boards' moves).
    fn multi_board_bit(s: &State) -> usize {
        ((s.mandatory_lines().nth(1).is_some()) as usize) << 18
    }

    fn qsearch(&mut self, s: &mut State, ply: usize, alpha: i32, beta: i32, qd: i32, known_check: Option<bool>) -> i32 {
        let watch = !self.rep.is_empty();
        if watch && self.rep_enter(s, ply, known_check) {
            return self.value_draw();
        }
        let v = self.qsearch_here(s, ply, alpha, beta, qd, known_check);
        if watch {
            self.rep.pop();
        }
        v
    }

    /// `qsearch` of the node's own position (already counted for repetitions).
    fn qsearch_here(&mut self, s: &mut State, ply: usize, alpha: i32, beta: i32, qd: i32, known_check: Option<bool>) -> i32 {
        let saved = (self.hist_chk, self.low_ply);
        let v = self.qsearch_inner(s, ply, alpha, beta, qd, known_check);
        (self.hist_chk, self.low_ply) = saved;
        v
    }

    /// Puts the position on the repetition path (`rep`): true when it draws by repetition (then
    /// it is not left on the path). A royal in check may be mated, which decides the game
    /// first: such a position is searched as usual.
    #[cold]
    fn rep_enter(&mut self, s: &State, ply: usize, known_check: Option<bool>) -> bool {
        self.rep.push(s.repetition_key());
        if Self::loops(&self.rep) >= crate::web::tree::REPETITION_DRAW && !known_check.unwrap_or_else(|| self.in_check(s)) {
            self.rep.pop();
            self.pv_clear(ply);
            self.proven = false;
            return true;
        }
        false
    }

    /// `web::tree::loops_of` of positions given oldest first: the largest `n` such that, for
    /// some even loop length `p`, the last `p * (n - 1)` positions each equal the one `p` before.
    fn loops(keys: &[u64]) -> usize {
        let n = keys.len();
        let mut best = 1;
        let mut p = 2;
        while p < n {
            let run = (0..n - p).take_while(|&m| keys[n - 1 - m] == keys[n - 1 - m - p]).count();
            best = best.max(1 + (run + p - 1) / p);
            p += 2;
        }
        best
    }

    /// The game's positions up to the one searched next (`State::repetition_key` of each, oldest
    /// first, the current one last), for the draw by repetition.
    pub fn set_game_history(&mut self, keys: &[u64]) {
        self.rep.clear();
        if Self::loops(keys) >= REP_WATCH {
            self.rep.extend_from_slice(keys);
        }
    }

    fn qsearch_inner(&mut self, s: &mut State, ply: usize, mut alpha: i32, beta: i32, qd: i32, known_check: Option<bool>) -> i32 {
        self.nodes += 1;
        self.pv_clear(ply);
        // Only the in-check evasion search below can return a mate score.
        self.proven = false;
        if self.check_abort() {
            return 0;
        }
        let in_check = known_check.unwrap_or_else(|| self.in_check(s));
        self.hist_chk = (in_check as usize) << 17 | Self::multi_board_bit(s);
        self.low_ply = 0;
        let leaf = qd <= 0 || ply >= MAX_PLY;
        // Royal captures are threatened: standing pat is unsound, so search evasions (the
        // static evaluation only matters at the depth limit).
        if in_check && leaf {
            return self.static_eval(s);
        }
        if !in_check {
            let stand = self.static_eval(s);
            if stand >= beta {
                return stand;
            }
            alpha = alpha.max(stand);
            // Moves on different boards don't interact (barring jumps between boards), so
            // the pending captures resolve board by board and their gains add up.
            let present = s.get_present();
            let (amin, amax) = s.get_active_range();
            // A lone 8x8 timeline: the evaluation's material is the chess terms'.
            let lone = amin == amax && s.get_board_size() == (8, 8);
            let mut gain = 0;
            for l in amin..=amax {
                let (t, c) = s.get_timeline_end(l);
                if (t, c) == present {
                    gain += self.board_capture(s, l, lone).0;
                }
            }
            // (The gains of many boards are summed: kept within the evaluation range, never a
            // mate score.)
            // (Five quarters: the gains miss the follow-up captures the side to move gets.)
            // (Three halves with several timelines: their leaves' searches credit the gains more.)
            // By active timelines, as measured against searches from these leaves: two
            // timelines credit the gains most, five or more about as one.
            let scaled = match amax - amin + 1 {
                _ if lone => gain * 5 / 4,
                2 => gain * 2,
                3 | 4 => gain * 3 / 2,
                _ => gain * 5 / 4,
            };
            let resolved = (stand + scaled).clamp(-EVAL_MAX, EVAL_MAX);
            // At the first level, a checking sacrifice by time travel (an f7/f2 sac) is searched
            // with the evasions that answer it: such an attack at the horizon is invisible to
            // the static evaluation and the capture gains.
            if qd == QDEPTH && resolved < beta && ply + 2 < MAX_PLY && !super::sac::signature_travels(s).is_empty() {
                if let Some(v) = self.q_sac_travels(s, ply, alpha.max(resolved), beta, qd) {
                    return v;
                }
                self.proven = false;
            }
            return resolved;
        }
        // A position already proven mated (`mated_memo`).
        let mkey = s.hash() | 1;
        let mslot = (mkey >> (64 - MATED_MEMO_BITS)) as usize;
        if self.mated_memo[mslot] == mkey {
            self.proven = true;
            return -(MATE - ply as i32);
        }
        // In check: the evasion that failed high here last first, before building the rest.
        let mut best = -INF;
        let mut any = false;
        let mut tried = 0;
        // Mate proof: the best reply's, and every reply's with all evasions searched.
        let (mut best_proven, mut all_proven) = (false, true);
        // The evasion search ran out of steps (`Q_EVASION_STEPS`) before it ran out of evasions.
        let mut unknown = false;
        let mut qkiller = if ply <= MAX_PLY { self.qkillers[ply].clone() } else { None };
        if let Some(k) = qkiller.take()
            && let Some(mark) = Self::make_checked(s, &k) {
                let v = -self.qsearch(s, ply + 1, -beta, -alpha, qd - 1, None);
                s.unmake(mark);
                if self.aborted {
                    return 0;
                }
                // Searched: skipped when the evasions come round to it.
                qkiller = Some(k);
                any = true;
                tried = 1;
                best = v;
                best_proven = self.proven;
                all_proven &= self.proven;
                if v > alpha {
                    alpha = v;
                    if v >= beta {
                        return v;
                    }
                    if let Some(k) = &qkiller {
                        self.pv_update(ply, k);
                    }
                }
            }
        // Then the earlier quiescence killer.
        let mut qkiller2 = if ply <= MAX_PLY { self.qkillers2[ply].clone() } else { None };
        if let Some(r) = qkiller2.take()
            && !qkiller.as_ref().is_some_and(|k| same_moves(k, &r))
            && let Some(mark) = Self::make_checked(s, &r) {
                let v = -self.qsearch(s, ply + 1, -beta, -alpha, qd - 1, None);
                s.unmake(mark);
                if self.aborted {
                    return 0;
                }
                any = true;
                tried += 1;
                all_proven &= self.proven;
                if v > best {
                    best = v;
                    best_proven = self.proven;
                }
                if v > alpha {
                    alpha = v;
                    if v >= beta {
                        self.set_qkiller(ply, &r);
                        return v;
                    }
                    self.pv_update(ply, &r);
                }
                qkiller2 = Some(r);
            }
        // Then the board reply (`board_reply`): each evading board's last cutting move.
        let mut qreply = if ply <= MAX_PLY { self.board_reply(s, ply) } else { None };
        if let Some(r) = qreply.take()
            && !qkiller.as_ref().is_some_and(|k| same_moves(k, &r))
            && !qkiller2.as_ref().is_some_and(|k| same_moves(k, &r))
            && let Some(mark) = Self::make_checked(s, &r) {
                let v = -self.qsearch(s, ply + 1, -beta, -alpha, qd - 1, None);
                s.unmake(mark);
                if self.aborted {
                    return 0;
                }
                any = true;
                tried += 1;
                all_proven &= self.proven;
                if v > best {
                    best = v;
                    best_proven = self.proven;
                }
                if v > alpha {
                    alpha = v;
                    if v >= beta {
                        if ply <= MAX_PLY {
                            self.set_qkiller(ply, &r);
                        }
                        return v;
                    }
                    self.pv_update(ply, &r);
                }
                qreply = Some(r);
            }
        // Search the evasions.
        let mut nb = self.bufs.pop().unwrap_or_default();
        nb.order.cont = NO_CONT;
        {
            let NodeBufs { info, evasions, order, evasion_scores, .. } = &mut *nb;
            evasions.ss = info.rebuild(s, true);
            evasions.forget();
            evasions.steps_left = Q_EVASION_STEPS;
            // The branch axes are only ordered once some hypercuboid needs their order.
            let fba = info.first_branch_axis();
            self.node_ordering(s, info, false, order, evasions.order.axes_mut(), evasion_scores, 0..fba, BranchOrder::Now);
            evasions.branch_pending = fba < info.dimension();
        }
        // The axes of the check's boards (the checked royals' and the checkers' lines): a
        // searched evasion's coordinates on them are its defence. The evasions differing from it
        // only on other boards are left out, so the `QCAP` evasions are distinct defences.
        // (Built at the first exclusion: a mated node never needs them.)
        let mut defence_axes: Option<Vec<usize>> = None;
        let mut excluded_any = false;
        // At the last quiescence ply the evasions' children are leaves: fewer defences there.
        let cap = if qd <= 1 { QCAP_LAST } else { QCAP };
        let aborted = 'search: {
            while tried < cap {
                if self.check_abort() {
                    break 'search true;
                }
                let NodeBufs { info, evasions, order, evasion_scores, .. } = &mut *nb;
                let fba = info.first_branch_axis();
                // (Quiescence leaves the history alone, so ordering later gives the same order.)
                let next = evasions.next_with(info, s, &mut |o| self.node_ordering(s, info, false, order, o, evasion_scores, fba..fba + 1, BranchOrder::Now));
                let Some(act) = (match next {
                    Ok(a) => a,
                    Err(NeedBranch) => {
                        info.materialize_branch(s);
                        continue;
                    }
                }) else {
                    if interrupted() {
                        // Out of time, not out of evasions.
                        self.aborted = true;
                        break 'search true;
                    }
                    if evasions.steps_left == 0 {
                        // Out of steps (see `Q_EVASION_STEPS`), not out of evasions.
                        unknown = true;
                        break;
                    }
                    // Every evasion was searched (but the left-out variants).
                    if excluded_any || info.wasted_cut.get() {
                        all_proven = false;
                    }
                    break 'search false;
                };
                if qkiller.as_ref() == Some(&act) {
                    qkiller = None;
                    continue;
                }
                if qreply.as_ref().is_some_and(|r| same_moves(r, &act)) {
                    qreply = None;
                    continue;
                }
                if qkiller2.as_ref().is_some_and(|r| same_moves(r, &act)) {
                    qkiller2 = None;
                    continue;
                }
                if tried + 1 < cap {
                    let defence_axes = defence_axes.get_or_insert_with(|| check_lines(s).into_iter().filter_map(|l| info.line_to_axis(l)).collect());
                    let pt = evasions.last_point();
                    let mut region = Slice::with_capacity(defence_axes.len());
                    for &n in defence_axes.iter() {
                        region.fix_axis(n, IntegerSet::singleton(pt[n]));
                    }
                    evasions.exclude(region);
                    excluded_any = true;
                    // The next distinct defence is looked for within a few hypercuboids: with
                    // few boards there may be none, and proving it took the whole space.
                    evasions.steps_left = evasions.steps_left.min(DEFENCE_STEPS);
                }
                any = true;
                tried += 1;
                let mark = Self::make(s, &act);
                let v = -self.qsearch(s, ply + 1, -beta, -alpha, qd - 1, None);
                s.unmake(mark);
                if self.aborted {
                    break 'search true;
                }
                all_proven &= self.proven;
                if v > best {
                    best = v;
                    best_proven = self.proven;
                    if v > alpha {
                        alpha = v;
                        if v >= beta {
                            if ply <= MAX_PLY {
                                self.set_qkiller(ply, &act);
                            }
                            self.remember_boards(s, &act);
                            break;
                        }
                        self.pv_update(ply, &act);
                    }
                }
            }
            // The evasion cap or a cutoff left evasions unsearched.
            all_proven = false;
            false
        };
        self.bufs.push(nb);
        if aborted {
            return 0;
        }
        if !any && unknown {
            // No evasion found in the steps allowed: most likely mated, but not proven (with
            // many timelines the proof that nothing is legal can take millions of steps). Far
            // worse than any evaluation, never a mate score.
            self.proven = false;
            return -EVAL_MAX;
        }
        if !any {
            // Only reached in check: mated.
            self.mated_memo[mslot] = mkey;
            self.proven = true;
            return -(MATE - ply as i32);
        }
        self.proven = mate_proven(best, best_proven, all_proven);
        best
    }

    /// The depth a root action is searched to (both root paths, single-line and MultiPV, use it):
    /// the iteration's, less the skill level's travel reduction.
    fn root_child_depth(&mut self, child: &State, act: &MoveSeq, depth: i32) -> i32 {
        self.sac_exts[0] = 0;
        self.sing_exts[0] = 0;
        depth - super::skill::travel_reduction(self.skill_level, act) + self.sac_ext(child, act, 0)
    }

    /// One ply more for the child `child` reached by `act` from ply `ply` when `act` is a checking
    /// sacrifice by time travel (a travel onto a board up to turn `sac::SIG_TURN` that gives
    /// check), the first on its line: the attack after the recapture takes several quiet moves,
    /// past the horizon at the depths it is first searched to. Sets the child's count.
    fn sac_ext(&mut self, child: &State, act: &MoveSeq, ply: usize) -> i32 {
        let base = self.sac_exts[ply];
        let ext = (base == 0
            && act.iter().any(|m| m.from.tl() != m.to.tl() && m.to.t() <= super::sac::SIG_TURN)
            && self.in_check(child)) as u8;
        self.sac_exts[ply + 1] = base + ext;
        self.sing_exts[ply + 1] = self.sing_exts[ply];
        ext as i32
    }

    /// Search one remembered action (TT move or killer) with PVS; returns its score.
    #[allow(clippy::too_many_arguments)]
    fn search_child(&mut self, s: &mut State, mark: Mark, first: bool, depth: i32, ply: usize, alpha: i32, beta: i32, pv: bool) -> i32 {
        let v = if first {
            -self.negamax(s, depth - 1, ply + 1, -beta, -alpha, pv)
        } else {
            let mut v = -self.negamax(s, depth - 1, ply + 1, -alpha - 1, -alpha, false);
            if !self.aborted && v > alpha && v < beta && pv {
                v = -self.negamax(s, depth - 1, ply + 1, -beta, -alpha, true);
            }
            v
        };
        s.unmake(mark);
        v
    }

    fn negamax(&mut self, s: &mut State, depth: i32, ply: usize, alpha: i32, beta: i32, pv: bool) -> i32 {
        let watch = !self.rep.is_empty();
        if watch {
            let kc = self.known_check.take();
            if self.rep_enter(s, ply, kc) {
                return self.value_draw();
            }
            self.known_check = kc;
        }
        let v = self.negamax_here(s, depth, ply, alpha, beta, pv);
        if watch {
            self.rep.pop();
        }
        v
    }

    /// `negamax` of the node's own position (already counted for repetitions).
    fn negamax_here(&mut self, s: &mut State, depth: i32, ply: usize, alpha: i32, beta: i32, pv: bool) -> i32 {
        let saved = (self.hist_chk, self.low_ply);
        let v = self.negamax_inner(s, depth, ply, alpha, beta, pv);
        (self.hist_chk, self.low_ply) = saved;
        v
    }

    fn negamax_inner(&mut self, s: &mut State, depth: i32, ply: usize, mut alpha: i32, beta: i32, pv: bool) -> i32 {
        let known_check = self.known_check.take();
        self.pv_clear(ply);
        if depth <= 0 {
            return self.qsearch_here(s, ply, alpha, beta, QDEPTH, known_check);
        }
        self.nodes += 1;
        let (lmin, lmax) = s.get_lines_range();
        self.lines_at[ply.min(MAX_PLY)] = lmax - lmin;
        // Every return below that can be a mate score sets this.
        self.proven = false;
        if self.check_abort() {
            return 0;
        }
        if ply >= MAX_PLY {
            // In check the static evaluation means nothing: a draw score, as Stockfish.
            return if known_check.unwrap_or_else(|| self.in_check(s)) { self.value_draw() } else { self.static_eval(s) };
        }
        self.quiets[ply].0.clear();
        self.tacticals[ply].0.clear();
        // The action that led here answered a check (the parent's bit).
        let evaded = self.hist_chk >> 17 & 1 != 0;
        let known_check = Some(known_check.unwrap_or_else(|| self.in_check(s)));
        self.hist_chk = (known_check == Some(true)) as usize * (1 << 17) | Self::multi_board_bit(s);
        self.low_ply = if ply <= LOW_PLIES { ply } else { 0 };
        // Mate distance pruning: no line from here mates sooner than a mate already in hand,
        // nor is mated later than mated right now (Stockfish, Apeiron).
        let beta = beta.min(MATE - ply as i32 - 1);
        alpha = alpha.max(-(MATE - ply as i32));
        if alpha >= beta {
            return alpha;
        }
        let alpha0 = alpha;
        let key = s.hash();
        let mut tt_action: Option<MoveSeq> = None;
        // Ok((score, proven)): a cutoff; Err(action): the remembered action, if any. (Read
        // under the slot's lock, so the score, its proof and the action are one entry's.)
        let excl_node = self.excluded.is_some() && key == self.excl_key;
        let probe = self.tt.probe(key, |e| {
            let sc = mate_from_tt(e.score, ply);
            // A proven mate holds at any depth (see `AlphaBeta::proven`).
            let proven_mate = e.proven && sc.abs() >= MATE - 1000;
            if !pv && (e.depth as i32 >= depth || proven_mate) && !(excl_node) {
                let cut = match e.bound {
                    Bound::Exact => true,
                    Bound::Lower => sc >= beta,
                    Bound::Upper => sc <= alpha,
                    Bound::Empty => false,
                };
                if cut {
                    // A fail high's remembered action (rewarded below as a cutoff's would be).
                    let cutter = (sc >= beta && !e.action.is_empty()).then(|| e.action.clone());
                    return Ok((sc, e.proven, cutter));
                }
            }
            Err((if e.action.is_empty() { None } else { Some(e.action.clone()) }, e.was_pv))
        });
        let mut tt_was_pv = false;
        match probe {
            Some(Ok((sc, proven, cutter))) => {
                self.proven = proven;
                // Stockfish: a TT cutoff by a quiet action rewards it in the quiet histories,
                // as a searched cutoff would (no malus: nothing else was searched here).
                if let Some(a) = cutter
                    && ply <= MAX_PLY
                    && !Self::is_tactical(s, &a)
                {
                    self.tt_cut_reward(s, &a, depth, ply);
                }
                return sc;
            }
            Some(Err((a, wp))) => (tt_action, tt_was_pv) = (a, wp),
            None => {}
        }
        // The depth this node was asked for: the one another thread's visit is asked for too.
        let asked = depth;
        if self.smp && !pv && !excl_node && let Some(v) = self.tt.fail_low(key, asked, self.thread_id) && v <= alpha {
            self.proven = false;
            return v;
        }
        // On a PV now or once (Stockfish's ttPv): stored with the node's entry, and its late
        // actions are reduced a ply less (a former PV node is where the best line may return).
        let tt_pv = pv || tt_was_pv;
        if ply <= MAX_PLY + 2 {
            self.pv_flag[ply] = tt_pv;
        }
        // Internal iterative reduction: with no remembered action the node is searched a ply
        // shallower, which also leaves one for the next iteration to find.
        // Hindsight extension (Stockfish): the parent reduced this node by 3+ plies, yet the
        // reduced action did not worsen the side that played it (this side's static evaluation
        // is no better than it was at the parent): the reduction was likely wrong, a ply back.
        let depth = if ply > 0 && !pv && self.hind_r[ply] >= 3 && self.node_eval[ply - 1] != i32::MIN && !excl_node
            && !known_check.unwrap_or_else(|| self.in_check(s))
            && self.static_eval(s) <= -self.node_eval[ply - 1] {
            depth + 1
        } else {
            depth
        };
        let before_iir = depth;
        let depth = if tt_action.is_none() && depth >= IIR_DEPTH && !known_check.unwrap_or_else(|| self.in_check(s)) { depth - 1 } else { depth };

        // A mate threat: passing here gets mated (the null move's search found the mate), so
        // the static evaluation that let the null move be tried misses it. The node's actions
        // are then neither reduced nor skipped by board rank: the few that stop the mate may
        // rank anywhere. The node is also searched a ply deeper (at most `THREAT_EXT_MAX` times
        // along a line): the defence has to be found here, not an iteration later.
        let mut threat = false;
        let mut near = false;
        let mut null_threat: Vec<(i32, i32, i32)> = Vec::new();
        self.threat_ext[ply] = 0;
        self.cutoff_cnt[ply + 1] = 0;
        // The killers two plies down are this subtree's own from here (Stockfish): a cousin
        // subtree's are rarely legal or good in it.
        if let Some(k) = self.killers.get_mut(ply + 2) {
            *k = Default::default();
        }
        if !pv && !excl_node && beta.abs() < MATE - 1000 && (depth <= RFP_DEPTH || depth >= NMP_MIN_DEPTH) && !known_check.unwrap_or_else(|| self.in_check(s)) {
            // Right after a move that created a timeline: half the margin (no pruning there
            // lost -29.5; the new timeline's lines are mostly bad for the side that made it).
            let fresh = ply > 0 && ply <= MAX_PLY && self.lines_at[ply] > self.lines_at[ply - 1];
            if depth <= RFP_DEPTH {
                let e = self.static_eval(s);
                // The evaluation sums over boards: its error grows with the timelines in play.
                let (amin, amax) = s.get_active_range();
                let tl = (amax - amin + 1).max(3);
                // Improving (the evaluation above its value two plies up, same side to move):
                // the margin of one ply less (Stockfish).
                let improving = ply >= 2 && self.node_eval[ply - 2] != i32::MIN && e > self.node_eval[ply - 2];
                // The opponent's action that led here, by its history (Stockfish's
                // `(ss - 1)->statScore` in the margin): a quiet action that keeps cutting
                // elsewhere gets up to two plies more margin, a refuted one up to a ply less
                // (in fractions of a ply, by HIST_LMR_DIV as in late-move reductions).
                let ps = if ply > 0 { self.parent_stat[ply].clamp(-HIST_LMR_DIV, 2 * HIST_LMR_DIV) } else { 0 };
                let plies = ((depth - improving as i32) * HIST_LMR_DIV + ps).max(0);
                if e - RFP_MARGIN * plies / HIST_LMR_DIV * tl / 3 / (1 + fresh as i32) >= beta {
                    return e;
                }
            }
            // Razoring (Stockfish): an evaluation far below alpha is checked by quiescence alone;
            // its fail low stands (the margin grows with depth squared: it converges). The
            // October test used 500 at depth 1, about a twentieth of Stockfish's margin. Not right
            // after the opponent answered a check: the material a mating attack gave up is what
            // puts the evaluation that far below, and quiescence sees no mate in one.
            if !evaded {
                let e = self.static_eval(s);
                if e < beta - 1 - RAZOR_BASE - RAZOR_SQ * depth * depth {
                    let v = self.qsearch_here(s, ply, beta - 1, beta, QDEPTH, Some(false));
                    if self.aborted {
                        return 0;
                    }
                    if v < beta && v.abs() < MATE - 1000 {
                        self.proven = false;
                        return v;
                    }
                }
            }
            // Nor where the table already holds a score below beta from a search almost as deep
            // (ProbCut's test): the pass would cut on the static evaluation the search refuted.
            if depth >= NMP_MIN_DEPTH && self.null_child != ply && Self::has_null_material(s) && self.static_eval(s) >= beta
                && !self.tt.probe(key, |e| e.depth as i32 >= depth - 3 && matches!(e.bound, Bound::Upper | Bound::Exact) && mate_from_tt(e.score, ply) < beta).unwrap_or(false) {
                let r = NMP_R + depth / NMP_DIV;
                let mark = s.make_null();
                self.prev_keys[ply] = NO_KEY;
                self.prior_quiet[ply].clear();
                let null_child = std::mem::replace(&mut self.null_child, ply + 1);
                self.sing_exts[ply + 1] = self.sing_exts[ply];
                self.sac_exts[ply + 1] = self.sac_exts[ply];
                let v = -self.negamax(s, depth - 1 - r, ply + 1, -beta, -beta + 1, false);
                self.null_child = null_child;
                // The refutation's captures: the pieces the opponent threatens (ordering below).
                if v < beta && !self.aborted
                    && let Some(ta) = self.tt.probe(s.hash(), |e| e.action.clone())
                    && remembered_key(s, &ta) != NO_KEY {
                    null_threat.extend(ta.iter().filter(|m| mover_victim(s, m).1 != NO_PIECE && s.get_timeline_end(m.to.l()) == (m.to.t(), s.get_present().1)).map(|m| (m.to.l(), m.to.xy(), piece_value(mover_victim(s, m).1))));
                }
                s.unmake(mark);
                if self.aborted {
                    return 0;
                }
                // Near the root, a reduced null probe straight into quiescence
                // can hide a forcing reply. Let normal search verify the cutoff.
                let verify = beta < 0 && ply <= 3 && depth < before_iir && depth - 1 - r <= 0;
                if v >= beta && !verify {
                    // Never a mate score (beta is not one): nothing to prove.
                    self.proven = false;
                    return if v > MATE - 1000 { beta } else { v };
                }
                threat = v < -(MATE - 1000);
                near = v < beta && v > beta - NMP_NEAR;
            }
            // ProbCut (Stockfish): the TT's capture, searched four plies shallower, beating beta
            // by a wide margin cuts here (unless a TT entry almost as deep already says it
            // doesn't). The margin is Stockfish's in this evaluation's scale.
            if depth >= 4 && !threat
                && let Some(ta) = tt_action.clone() && Self::is_tactical(s, &ta) {
                let pb = beta + PROBCUT_MARGIN;
                let known_low = self.tt.probe(key, |e| e.depth as i32 >= depth - 3 && mate_from_tt(e.score, ply) < pb).unwrap_or(false);
                if !known_low && pb < MATE - 1000 {
                    self.prev_keys[ply] = remembered_key(s, &ta);
                    self.note_prior(s, &ta, ply, self.prev_keys[ply] != NO_KEY);
                    if let Some(mark) = Self::make_checked(s, &ta) {
                        let v = -self.negamax(s, depth - 4, ply + 1, -pb, -pb + 1, false);
                        s.unmake(mark);
                        if self.aborted {
                            return 0;
                        }
                        if v >= pb && v < MATE - 1000 {
                            self.proven = false;
                            return v - PROBCUT_MARGIN;
                        }
                    }
                }
            }
        }
        let depth = if threat && self.threat_ext[..ply].iter().sum::<u8>() < THREAT_EXT_MAX {
            self.threat_ext[ply] = 1;
            depth + 1
        } else {
            depth - near as i32
        };

        let mut best = -INF;
        let mut best_action = MoveSeq::new();
        let mut searched = 0usize;
        // Mate proof: the best reply's, and every searched reply's (see `proven`).
        let (mut best_proven, mut all_proven) = (false, true);
        self.node_eval[ply] = if depth >= LMR_MIN_DEPTH && !pv { self.static_eval(s) } else { i32::MIN };
        let mut cap = {
            let base = LMP.get(depth.max(0) as usize).copied().unwrap_or_else(|| LMP[LMP.len() - 1] << (depth as usize + 1 - LMP.len()).min(32));
            // In check near the leaves, fewer evasions (as quiescence's distinct defences).
            let base = if depth <= 2 && known_check == Some(true) { base / 2 } else { base };
            if pv { base * PV_CAP_MULT } else { base }
        };
        // When every action searched loses to a mate, the cap is raised once by its own size:
        // a mated score made of the actions the cap let in claims mates the side to move
        // escapes (see `mated_cap`).
        let mut cap_raised = false;

        // Remembered actions first, before paying for the action space: the TT action,
        // then the killers.
        let mut pre_tried = Tried::default();
        let mut tt_ext = 0;
        if depth >= SING_DEPTH && !excl_node && ply > 0 && self.sing_exts[ply] < SING_LINE_CAP
            && let Some(ta) = tt_action.clone() {
                let info = self.tt.probe(key, |e| (mate_from_tt(e.score, ply), e.depth as i32, e.bound));
                if let Some((sc, ed, bound)) = info
                    && ed >= depth - 3 && matches!(bound, Bound::Lower | Bound::Exact) && sc.abs() < MATE - 1000 {
                        let sb = sc - SING_MARGIN * depth;
                        // The exclusion holds at this node only (a verification search below
                        // may run its own and puts this one back after).
                        let outer = (self.excluded.replace(ta), std::mem::replace(&mut self.excl_key, key));
                        let v = self.negamax_here(s, (depth - 1) / 2, ply, sb - 1, sb, false);
                        (self.excluded, self.excl_key) = outer;
                        if self.aborted {
                            return 0;
                        }
                        if v < sb {
                            tt_ext = 1;
                        }
                    }
            }
        let mut remembered: Vec<MoveSeq> = tt_action.iter().filter(|a| !excl_node || self.excluded.as_ref() != Some(*a)).cloned().collect();
        if excl_node && let Some(x) = &self.excluded {
            pre_tried.push(x.clone());
        }
        // The mate killer (see `mate_killers`) after the TT action.
        if ply <= MAX_PLY && !excl_node
            && let Some(a) = self.mate_killers[ply].clone()
            && !remembered.iter().any(|r| same_moves(r, &a)) {
                remembered.push(a);
            }
        // The capture that wins most on the only board to play, before the killers: with one board
        // the refutation is mostly a capture, which the killers (moves of sibling nodes) rarely are.
        if ply <= MAX_PLY && !excl_node && known_check != Some(true)
            && let Some(a) = self.winning_capture(s)
            && !remembered.iter().any(|r| same_moves(r, &a)) {
                remembered.push(a);
            }
        // The board reply (see `board_reply`) after the TT action, before the killers.
        let mut board_reply: Option<MoveSeq> = None;
        if ply <= MAX_PLY && !excl_node
            && let Some(a) = self.board_reply(s, ply)
            && !remembered.iter().any(|r| same_moves(r, &a))
            && !self.killers[ply].iter().flatten().any(|k| same_moves(k, &a)) {
                remembered.push(a.clone());
                board_reply = Some(a);
            }
        if ply <= MAX_PLY {
            let killers: Vec<MoveSeq> = self.killers[ply].iter().flatten().filter(|k| tt_action.as_ref() != Some(*k) && !remembered.iter().any(|r| same_moves(r, k))).cloned().collect();
            remembered.extend(killers);
        }
        for (k, act) in remembered.into_iter().enumerate() {
            // Another thread is on it: left to its place among the generated actions.
            let bkey = if self.smp && searched > 0 && depth >= LMR_MIN_DEPTH { busy_key(key, &act, depth) } else { 0 };
            if bkey != 0 && self.tt.is_busy(bkey) {
                board_reply = board_reply.filter(|a| *a != act);
                continue;
            }
            self.prev_keys[ply] = remembered_key(s, &act);
            self.note_prior(s, &act, ply, self.prev_keys[ply] != NO_KEY);
            let Some(mark) = Self::make_legal(s, &act, tt_action.as_ref() == Some(&act)) else { continue };
            if bkey != 0 {
                self.tt.set_busy(bkey, true);
            }
            let child_depth = depth - super::skill::travel_reduction(self.skill_level, &act) + self.sac_ext(s, &act, ply);
            // The TT action keeps the node's PV status; killers after it are null-window.
            let v = if k == 0 && tt_action.is_some() && !(excl_node && self.excluded.as_ref() == tt_action.as_ref()) {
                self.sing_exts[ply + 1] += tt_ext as u8;
                let v = -self.negamax(s, child_depth - 1 + tt_ext, ply + 1, -beta, -alpha, pv);
                s.unmake(mark);
                v
            } else {
                self.search_child(s, mark, searched == 0, child_depth, ply, alpha, beta, pv)
            };
            if bkey != 0 {
                self.tt.set_busy(bkey, false);
            }
            if self.aborted {
                return 0;
            }
            searched += 1;
            all_proven &= self.proven;
            if v > best {
                best = v;
                best_proven = self.proven;
                best_action = act.clone();
                if v > alpha {
                    alpha = v;
                    if pv {
                        self.pv_update(ply, &act);
                    }
                }
            }
            if alpha >= beta {
                self.on_cutoff(s, &act, depth, ply);
                if best >= MATE - 1000 && ply <= MAX_PLY {
                    self.mate_killers[ply] = Some(act.clone());
                }
                let proven = mate_proven(best, best_proven, false);
                self.tt_store(key, depth, Bound::Lower, mate_to_tt(best, ply), proven, &best_action, tt_pv);
                self.proven = proven;
                return best;
            }
            pre_tried.push(act);
        }

        let mut nb = self.bufs.pop().unwrap_or_default();
        nb.order.cont = self.cont_rows(s, ply);
        if THREAT_AUDIT.load(Ordering::Relaxed) && ply > 0 && !excl_node {
            let mut st = Vec::new();
            static_threats(s, &mut st);
            let has = |v: &[(i32, i32, i32)], l: i32, xy: i32| v.iter().any(|&(a, b, _)| (a, b) == (l, xy));
            let add = |i: usize, n: u64| { THREAT_STATS[i].fetch_add(n, Ordering::Relaxed); };
            add(0, 1);
            add(1, !null_threat.is_empty() as u64);
            add(2, !st.is_empty() as u64);
            add(3, null_threat.len() as u64);
            add(4, null_threat.iter().filter(|&&(l, xy, _)| has(&st, l, xy)).count() as u64);
            add(5, (null_threat.is_empty() && !st.is_empty()) as u64);
            add(6, null_threat.iter().any(|&(_, _, v)| v >= 400) as u64);
            add(7, st.iter().any(|&(_, _, v)| v >= 400) as u64);
        }
        let null_esc = null_threat.clone();
        // A piece worth a minor or more is threatened: quiet actions that leave it are suspect.
        let big_threat = null_threat.iter().any(|&(_, _, v)| v >= 400);
        nb.order.threat = null_threat;
        let ss = nb.info.rebuild(s, true);
        // At ply 1, search travel_mate's checking travels right after the remembered actions;
        // otherwise they fall past the action cap and their mates go unseen.
        let mut tchecks: Vec<MoveSeq> = Vec::new();
        if ply <= TRAVEL_MATE_PLY {
            let memo_key = TravelMemo::key(s.hash(), ply == 1);
            let mate = if let Some((mate, checks)) = self.travel_memo.map.get(&memo_key) {
                tchecks.clone_from(checks);
                mate.clone()
            } else {
                let mate = {
                    let NodeBufs { info, order, .. } = &mut *nb;
                    self.travel_mate(s, info, &ss, order, if ply == 1 { Some(&mut tchecks) } else { None }, None, TRAVEL_MATE_COMPLETIONS, None)
                };
                if !interrupted() {
                    if self.travel_memo.map.len() >= TRAVEL_MEMO_CAP {
                        self.travel_memo.map.clear();
                    }
                    self.travel_memo.map.insert(memo_key, (mate.clone(), tchecks.clone()));
                }
                mate
            };
            if let Some(act) = mate {
                self.bufs.push(nb);
                let v = MATE - (ply as i32 + 1);
                self.pv_clear(ply + 1);
                if pv {
                    self.pv_update(ply, &act);
                }
                self.tt_store(key, depth, Bound::Exact, mate_to_tt(v, ply), true, &act, tt_pv);
                self.proven = true;
                return v;
            }
        }
        for act in tchecks {
            if pre_tried.contains(&act) {
                continue;
            }
            self.prev_keys[ply] = action_key(s, &act);
            self.note_prior(s, &act, ply, true);
            let mark = Self::make(s, &act);
            let child_depth = depth - super::skill::travel_reduction(self.skill_level, &act) + self.sac_ext(s, &act, ply);
            let v = self.search_child(s, mark, searched == 0, child_depth, ply, alpha, beta, pv);
            if self.aborted {
                self.bufs.push(nb);
                return 0;
            }
            searched += 1;
            all_proven &= self.proven;
            if v > best {
                best = v;
                best_proven = self.proven;
                best_action = act.clone();
                if v > alpha {
                    alpha = v;
                    if pv {
                        self.pv_update(ply, &act);
                    }
                }
            }
            if alpha >= beta {
                self.bufs.push(nb);
                self.on_cutoff(s, &act, depth, ply);
                if best >= MATE - 1000 && ply <= MAX_PLY {
                    self.mate_killers[ply] = Some(act.clone());
                }
                let proven = mate_proven(best, best_proven, false);
                self.tt_store(key, depth, Bound::Lower, mate_to_tt(best, ply), proven, &best_action, tt_pv);
                self.proven = proven;
                return best;
            }
            pre_tried.push(act);
        }
        let mut first = Self::without_future(s, &nb.info, &ss);
        let star_hcs = first.hcs.clone();
        // Capturing travels first: the first classes of the cursor (see `travel_class`).
        let travels = self.optional_travels(s, &nb.info, &ss, &mut first);
        let mut full = Some(ss);
        // The star (see `star`) right after them, unless in check (evasions are searched as
        // they come); its actions are searched only once (`pre_tried`).
        let mut star_class = -1i32;
        let node_check = known_check.unwrap_or_else(|| self.in_check(s));
        {
            let NodeBufs { info, cursor, order, .. } = &mut *nb;
            let again = (!node_check).then(|| SearchSpace::from_vec(first.hcs.clone()));
            self.start_actions(s, info, cursor, order, first, true);
            if let Some(again) = again {
                let star = Self::star(info, &*cursor.ordering_mut().0, &star_hcs);
                if !star.is_empty() {
                    cursor.restart_with(info, again, star, travels as i32);
                    star_class = travels as i32;
                }
            }
            cursor.limit_classes(travels as i32, TRAVEL_CAPTURE_STEPS);
        }
        // The star's single moves' scores (fail-soft, below alpha when they failed low).
        let mut singles: Vec<((usize, Index), i32)> = Vec::new();
        let mut generated = 0usize;
        // Actions pruned unsearched (futile, SEE, weak boards): they count toward the cap.
        let mut pruned = 0usize;
        let mut exhausted = false;
        // An action was left unsearched (the action cap, or a TT action that failed validation).
        let mut skipped = false;
        let mut batch_size = 1;
        // The captures and promotions searched so far (see `repeats_tactics`).
        let mut tactics_seen: Vec<Vec<FullMove>> = Vec::new();
        // Each mandatory board's remembered cutting move (`board_cuts`): an action playing it
        // there is ordered earlier within its batch, by BOARD_MOVE_BONUS per such board.
        let (board_moves, board_moves2) = self.board_moves(s);
        // The checking semimoves of the multi-board actions searched so far.
        let mut checks_seen: Vec<Vec<(usize, Index)>> = Vec::new();
        let mut pressure_seen: Vec<Vec<FullMove>> = Vec::new();
        // Futility of quiet actions (Stockfish): the node's static evaluation, out of check at
        // non-PV nodes, and the margin's timeline scale (as reverse futility's).
        let fut_eval = if !pv && !node_check && !excl_node { Some(self.static_eval(s)) } else { None };
        let fut_tl = {
            let (amin, amax) = s.get_active_range();
            (amax - amin + 1).max(3)
        };
        // The TT action captures or promotes: the quiet alternatives lack its tactics.
        let tt_cap = tt_action.as_ref().is_some_and(|a| Self::is_tactical(s, a));
        // The action cap stopped the loop with actions left (see the lone checks below).
        let mut capped = false;
        // Lone travels creating a timeline searched by the loop.
        let mut lone_seen: Vec<MoveSeq> = Vec::new();
        let outcome: Option<i32> = 'search: {
            // With several threads: actions another one is searching, put off to the end (with
            // the index each would have had, for its reduction).
            let mut put_off = Vec::new();
            while !exhausted || !put_off.is_empty() {
                let last = exhausted || (searched + pruned + put_off.len() >= cap && !Self::mated_cap(&mut cap, &mut cap_raised, best));
                if last && put_off.is_empty() {
                    capped = true;
                    break;
                }
                // (ordering score, action, weak on boards, from the star, moves off the best)
                let mut batch: Vec<(i32, MoveSeq, bool, bool, Vec<(usize, Index)>, Vec<(usize, Index)>, i32)> = Vec::with_capacity(BATCH);
                let size = if last { 0 } else { batch_size };
                if !last {
                    batch_size = (2 * batch_size).min(BATCH);
                }
                while batch.len() < size {
                    if self.check_abort() {
                        break 'search Some(0);
                    }
                    let next = {
                        let NodeBufs { info, cursor, order, .. } = &mut *nb;
                        cursor.next_with(info, s, &mut |o, sc| self.branch_order(s, info, order, o, sc))
                    };
                    match next {
                        Err(NeedBranch) => nb.info.materialize_branch(s),
                        // Out of time before the actions ran out: abort, never "no actions".
                        Ok(None) if interrupted() => {
                            self.aborted = true;
                            break 'search Some(0);
                        }
                        Ok(None) => {
                            // Every legal action may need a move on an optional board. (The
                            // ordering is unchanged: nothing was searched since it was made.)
                            if generated == 0
                                && let Some(f) = full.take() {
                                    {
                                        let NodeBufs { info, cursor, order, .. } = &mut *nb;
                                        self.order_skipped(s, info, order, cursor);
                                    }
                                    nb.cursor.restart(&nb.info, f);
                                    star_class = -1;
                                    continue;
                                }
                            exhausted = true;
                            break;
                        }
                        Ok(Some(act)) => {
                            generated += 1;
                            let travel = full.is_some() && Self::travel_class(&mut nb.cursor, travels);
                            // (The board reply's moves may come in another order.)
                            if pre_tried.contains(&act) || board_reply.as_ref().is_some_and(|a| same_moves(a, &act)) {
                                continue;
                            }
                            let in_star = star_class >= 0 && nb.cursor.last_class() == star_class;
                            if travel || in_star {
                                // (One creating a timeline comes again among those actions, a
                                // star action in the rest of the space.)
                                pre_tried.push(act.clone());
                            }
                            if tt_action.as_ref() == Some(&act) {
                                // Only reached when the TT action failed validation (searched
                                // ones are in `pre_tried`): it stays unsearched.
                                skipped = true;
                                continue;
                            }
                            // The rank that counts as weak grows with the depth left, so a deeper
                            // search reaches every action (no depth at which one is out of sight).
                            let weak = !pv && Self::weak_on_boards(&nb.cursor, RANK_PER_BOARD + depth.max(0) as u32);
                            let off = if star_class >= 0 { Self::off_best(&nb.cursor) } else { Vec::new() };
                            let cpart = Self::check_part(&nb.cursor);
                            let bm = act.iter().filter(|m| board_moves.contains(m)).count() as i32 * BOARD_MOVE_BONUS
                                + act.iter().filter(|m| board_moves2.contains(m)).count() as i32 * BOARD_MOVE_BONUS2;
                            let sloss = if pv { 0 } else { Self::see_loss(&nb.cursor, &nb.info, s.get_present().1) };
                            batch.push((self.action_score(s, &act, ply) + bm, act, weak, in_star, off, cpart, sloss));
                        }
                    }
                }
                batch.sort_by(|a, b| b.0.cmp(&a.0));
                let split = self.smp && depth >= LMR_MIN_DEPTH;
                let queue: Vec<_> = if last { std::mem::take(&mut put_off) } else { batch.into_iter().map(|b| (None, b)).collect() };
                for (index, item) in queue {
                    let bkey = if split && searched > 0 { busy_key(key, &item.1, depth) } else { 0 };
                    let index = index.unwrap_or(searched + put_off.len());
                    if bkey != 0 {
                        // Another thread refuted this node meanwhile.
                        if !pv && !excl_node && let Some(v) = self.tt.cutoff(key, depth, beta) {
                            self.proven = false;
                            break 'search Some(v);
                        }
                        // Another thread raised alpha here meanwhile.
                        if self.smp && pv && !excl_node
                            && let Some((v, a)) = self.tt.raised(key, depth, alpha) {
                            (best, best_proven, all_proven) = (v, false, false);
                            self.pv_clear(ply + 1);
                            self.pv_update(ply, &a);
                            best_action = a;
                            if v >= beta {
                                self.proven = false;
                                break 'search Some(v);
                            }
                            alpha = v;
                        }
                        if !last && self.tt.is_busy(bkey) {
                            put_off.push((Some(index), item));
                            continue;
                        }
                    }
                    let (sc, act, weak, in_star, off, cpart, sloss) = item;
                    if searched + pruned + if last { 0 } else { put_off.len() } >= cap && !Self::mated_cap(&mut cap, &mut cap_raised, best) {
                        skipped = true;
                        capped = true;
                        break;
                    }
                    if act.len() == 1 && act[0].from.tl() != act[0].to.tl() {
                        lone_seen.push(act.clone());
                    }
                    // Quiet: no move of the action captures or promotes (an ordering score summed
                    // over boards tells neither).
                    let _ = sc;
                    let quiet = !Self::is_tactical(s, &act);
                    // The same capture again with other moves on the other boards: its tactics
                    // were searched with the first; what is new is quiet, reduced and skipped
                    // as such (with two boards, every capture would else bring each move of the
                    // other board to full depth).
                    let reducible = quiet || Self::repeats_tactics(s, &act, &mut tactics_seen);
                    // The same check again with other moves on the other boards: reduced like a
                    // quiet move (the check itself was searched in full with the first).
                    let check_variant = !cpart.is_empty() && {
                        let seen = checks_seen.contains(&cpart);
                        if !seen {
                            checks_seen.push(cpart);
                        }
                        seen
                    };
                    // A quiet move that newly attacks an exposed enemy royal's zone is not reduced: attacks on
                    // an exposed king are won by such moves, found only deep (site losses op7pTy,
                    // qayxss: Qh3, Bb8).
                    let ppart = if quiet { Self::king_pressure(s, &act) } else { Vec::new() };
                    let pressure = !ppart.is_empty();
                    // The same pressing moves again with other moves on the other boards: reduced
                    // like a quiet move (the first was searched in full), still never skipped.
                    let pressure_variant = pressure && {
                        let seen = pressure_seen.contains(&ppart);
                        if !seen {
                            pressure_seen.push(ppart);
                        }
                        seen
                    };
                    // Another thread searched this action to this depth, and it failed low.
                    if bkey != 0 && let Some(v) = self.tt.fail_low(bkey, depth, self.thread_id) && v <= alpha {
                        if in_star {
                            singles.extend(off.iter().map(|&c| (c, v)));
                        }
                        searched += 1;
                        all_proven = false;
                        if v > best {
                            best = v;
                            best_proven = false;
                            best_action = act;
                        }
                        continue;
                    }
                    self.prev_keys[ply] = action_key(s, &act);
                    self.note_prior(s, &act, ply, true);
                    // Moves a piece the null move's refutation attacks (see NULL_THREAT_ESCAPE).
                    // The quiet action's history (butterfly and continuation, averaged over its
                    // semimoves): a reduction a ply smaller or larger per HIST_LMR_DIV (Stockfish's
                    // statScore).
                    let stat = if quiet && !act.is_empty() {
                        let black = s.get_present().1;
                        let cont = nb.order.cont;
                        act.iter().map(|m| self.quiet_value(mover_victim(s, m).0, m, black, cont)).sum::<i32>() / act.len() as i32
                    } else {
                        0
                    };
                    // A new capture set whose captures have mostly failed before (capture history
                    // well below zero): reduced a ply, as a refuted one (Stockfish reduces
                    // captures by their history).
                    // (The average capture history of its captures, None without any.)
                    let cap_stat = if quiet { None } else {
                        let caps: Vec<i32> = act.iter().filter(|m| mover_victim(s, m).1 != NO_PIECE).map(|m| self.cap_history[cap_index(s, m)]).collect();
                        (!caps.is_empty()).then(|| caps.iter().sum::<i32>() / caps.len() as i32)
                    };
                    let bad_capture = !reducible && !pv && cap_stat.is_some_and(|c| c < -CAP_LMR);
                    let escape = quiet && !null_esc.is_empty() && act.iter().any(|m| null_esc.iter().any(|&(l, xy, _)| (l, xy) == (m.from.l(), m.from.xy())));
                    let mark = Self::make(s, &act);
                    let mut r = 0;
                    let mut child_check = None;
                    // Checking actions are not reduced: mating lines run through them. Nor is any
                    // action at a mate threat (see `threat`).
                    // A new capture set is reduced one ply where earlier actions here keep being
                    // refuted (see `cutoff_cnt`): at 2+ boards these are the largest class of
                    // late actions searched at full depth.
                    let refuted = self.cutoff_cnt[ply + 1] > 2;
                    if !threat && depth >= LMR_MIN_DEPTH && index >= LMR_MIN_INDEX && (reducible || refuted || bad_capture) {
                        let ic = self.in_check(s);
                        child_check = Some(ic);
                        if !reducible {
                            if !ic && !pv {
                                // A bad capture set: the late-move formula, as a quiet action's.
                                r = if bad_capture { lmr(depth, index) - tt_pv as i32 } else { 1 }.clamp(0, (depth - 2).max(0));
                            }
                        } else if !ic || check_variant {
                            r = lmr(depth, index) - tt_pv as i32;
                            // A combination whose every move failed alone, clearly.
                            if !in_star && !pv && off.len() >= 2 && off.iter().all(|c| singles.iter().any(|(k, w)| k == c && *w < alpha - COMBO_MARGIN)) {
                                r += 1;
                            } else if !in_star && !pv && off.len() >= 2 && off.iter().any(|c| singles.iter().any(|(k, w)| k == c && *w <= -(MATE - 1000))) {
                                // A combination holding a move that was mated alone: one board
                                // losing to a mate loses the game (mates combine as a minimum).
                                r += 1;
                            }
                            // Earlier actions here were mostly refuted (their replies cut):
                            // a late one likely is too.
                            if self.cutoff_cnt[ply + 1] > 2 {
                                r += 1;
                            }
                            if pressure && !pressure_variant {
                                r = 0;
                            }
                            r -= (stat / HIST_LMR_DIV).clamp(-2, 2);
                            // A repeated capture set: by its capture history (as `stat` for quiets).
                            r -= (cap_stat.unwrap_or(0) / CAP_HIST_LMR_DIV).clamp(-2, 2);
                            // A quiet action where the TT action is tactical: a ply more (Stockfish).
                            r += (quiet && tt_cap) as i32;
                            // An escape from the null move's threat is reduced a ply less.
                            r -= escape as i32;
                            // A quiet action ignoring a big threat is reduced a ply more.
                            r += (quiet && big_threat && !escape) as i32;
                            // (To a quiescence search only where the formula alone reaches the
                            // whole depth, as at the root.)
                            let deep = lmr(depth, index) - 1 >= depth - 1;
                            r = r.clamp(0, if deep { depth - 1 } else { depth - 2 });
                        }
                    }
                    // (Nor is a move that newly attacks an exposed king skipped by board rank.)
                    if weak && !pressure && !threat && reducible && index >= BOARD_RANK_MIN_INDEX && !*child_check.get_or_insert_with(|| self.in_check(s)) {
                        s.unmake(mark);
                        pruned += 1;
                        skipped = true;
                        continue;
                    }
                    // SEE pruning (Stockfish): a quiet action hanging a moved piece by more than a
                    // margin growing with its reduced depth (squared), giving no check, is not
                    // searched; the margin grows with depth, so it converges.
                    if quiet && !pv && !pressure && !threat && !escape && searched >= 1 && best > -(MATE - 1000) && sloss > 0 && {
                        let lmr_d = (depth - 1 - lmr(depth, index) + (stat / HIST_LMR_DIV).clamp(-2, 2)).max(0);
                        sloss > (SEE_QUIET * lmr_d * lmr_d).max(SEE_QUIET_MIN)
                    } && !*child_check.get_or_insert_with(|| self.in_check(s)) {
                        s.unmake(mark);
                        pruned += 1;
                        skipped = true;
                        continue;
                    }
                    // Futile: a quiet action whose static evaluation plus a margin growing with its
                    // reduced depth cannot reach alpha (Stockfish's margins in this evaluation's
                    // units). The node's best is raised to the futility value, so a fail-low
                    // still bounds it.
                    if let Some(e) = fut_eval
                        && quiet && !pressure && !threat && !escape && searched >= 1 && best > -(MATE - 1000) {
                        let lmr_d = (depth - 1 - lmr(depth, index) + (stat / HIST_LMR_DIV).clamp(-2, 2)).max(0);
                        let fut = e + (FUT_BASE + FUT_PER_PLY * lmr_d) * fut_tl / 3;
                        if fut <= alpha && !*child_check.get_or_insert_with(|| self.in_check(s)) {
                            s.unmake(mark);
                            pruned += 1;
                            best = best.max(fut);
                            all_proven = false;
                            continue;
                        }
                    }
                    let mut v;
                    let child_depth = depth - super::skill::travel_reduction(self.skill_level, &act) + self.sac_ext(s, &act, ply);
                    self.known_check = child_check;
                    self.parent_stat[ply + 1] = stat;
                    if bkey != 0 {
                        self.tt.set_busy(bkey, true);
                    }
                    if searched == 0 {
                        v = -self.negamax(s, child_depth - 1, ply + 1, -beta, -alpha, pv);
                    } else {
                        self.hind_r[ply + 1] = r;
                        v = -self.negamax(s, child_depth - 1 - r, ply + 1, -alpha - 1, -alpha, false);
                        self.hind_r[ply + 1] = 0;
                        if !self.aborted && v > alpha && r > 0 {
                            self.known_check = child_check;
                            v = -self.negamax(s, child_depth - 1, ply + 1, -alpha - 1, -alpha, false);
                        }
                        if !self.aborted && v > alpha && v < beta && pv {
                            self.known_check = child_check;
                            v = -self.negamax(s, child_depth - 1, ply + 1, -beta, -alpha, true);
                        }
                    }
                    self.parent_stat[ply + 1] = 0;
                    if bkey != 0 {
                        self.tt.set_busy(bkey, false);
                        if !self.aborted && v <= alpha && v.abs() < MATE - 1000 {
                            self.tt.store_fail_low(bkey, depth, v, self.thread_id);
                        }
                    }
                    s.unmake(mark);
                    if self.aborted {
                        break 'search Some(0);
                    }
                    if in_star {
                        singles.extend(off.iter().map(|&c| (c, v)));
                    }
                    if quiet {
                        self.quiets[ply].push(&act);
                    } else {
                        let t = &mut self.tacticals[ply];
                        for m in act.iter().filter(|m| mover_victim(s, m).1 != NO_PIECE) {
                            t.push(cap_index(s, m));
                        }
                    }
                    searched += 1;
                    all_proven &= self.proven;
                    if v > best {
                        best = v;
                        best_proven = self.proven;
                        best_action = act.clone();
                        if v > alpha {
                            alpha = v;
                            if pv {
                                self.pv_update(ply, &act);
                                // For the threads searching this node too (`TtTable::raised`).
                                if self.smp && v < beta && v.abs() < MATE - 1000 && !excl_node {
                                    self.tt_store(key, depth, Bound::Lower, v, false, &act, tt_pv);
                                }
                            }
                        }
                    }
                    if alpha >= beta {
                        self.on_cutoff(s, &act, depth, ply);
                        if best >= MATE - 1000 && ply <= MAX_PLY {
                            self.mate_killers[ply] = Some(act.clone());
                        }
                        let proven = mate_proven(best, best_proven, false);
                        self.tt_store(key, depth, Bound::Lower, mate_to_tt(best, ply), proven, &best_action, tt_pv);
                        self.proven = proven;
                        break 'search Some(best);
                    }
                }
            }
            None
        };
        // Every action searched loses to a mate: the ones `without_future` left out (moves on
        // boards the side to move need not play, travels back from them among them) may
        // hold, so they are searched too, travels first, until one escapes the mate.
        let mut outcome = outcome;
        // The action cap left actions unsearched: the lone capturing travels that create a
        // timeline and give check are searched after all. Moving the present back, such a
        // travel frees every other board, so it comes after all their combinations, past the
        // cap until the depth left is large (a king hunt by travel sacrifices, site losses
        // DWsGVQ and YcZ734: (-1T13)Bg5>>x(-1T12)g6+ ranked 1495th).
        if outcome.is_none() && capped && !excl_node {
            let lone = self.lone_check_captures(s, &nb.info, &pre_tried, &lone_seen);
            for act in lone {
                self.prev_keys[ply] = action_key(s, &act);
                self.note_prior(s, &act, ply, true);
                let mark = Self::make(s, &act);
                let child_depth = depth - super::skill::travel_reduction(self.skill_level, &act) + self.sac_ext(s, &act, ply);
                let v = self.search_child(s, mark, false, child_depth, ply, alpha, beta, pv);
                if self.aborted {
                    outcome = Some(0);
                    break;
                }
                searched += 1;
                all_proven &= self.proven;
                if v > best {
                    best = v;
                    best_proven = self.proven;
                    best_action = act.clone();
                    if v > alpha {
                        alpha = v;
                        if pv {
                            self.pv_update(ply, &act);
                        }
                    }
                }
                if alpha >= beta {
                    self.on_cutoff(s, &act, depth, ply);
                    if best >= MATE - 1000 && ply <= MAX_PLY {
                        self.mate_killers[ply] = Some(act.clone());
                    }
                    let proven = mate_proven(best, best_proven, false);
                    self.tt_store(key, depth, Bound::Lower, mate_to_tt(best, ply), proven, &best_action, tt_pv);
                    self.proven = proven;
                    outcome = Some(best);
                    break;
                }
            }
        }
        // No cutoff: a travel left out by the cap or by `without_future` may mate at once.
        if outcome.is_none() && !excl_node && best < MATE - 1000 {
            let mate = self.lone_mate(s, &nb.info, &pre_tried);
            if interrupted() {
                self.aborted = true;
                outcome = Some(0);
            } else if let Some(act) = mate {
                self.bufs.push(nb);
                let v = MATE - (ply as i32 + 1);
                self.pv_clear(ply + 1);
                if pv {
                    self.pv_update(ply, &act);
                }
                self.tt_store(key, depth, Bound::Exact, mate_to_tt(v, ply), true, &act, tt_pv);
                if ply <= MAX_PLY {
                    self.mate_killers[ply] = Some(act);
                }
                self.proven = true;
                return v;
            }
        }
        // Every action searched loses to a mate: the ones with a move on a board the side to
        // move need not play (`without_future`) are searched too. If the mate would then be
        // proven, so are the ones with a wasted move (`wasted_problem`): what was never
        // searched proves nothing.
        let trimmed = outcome.is_none() && best < -MATE + 1000 && full.as_ref().is_some_and(|f| Self::trims_future(s, &nb.info, f));
        let mut wasted_cut = false;
        let mut complete = [false; 2];
        for pass in 0..2 {
            if pass == 1 {
                wasted_cut = nb.info.wasted_cut.get();
                if !(exhausted && !skipped && all_proven && (complete[0] || !trimmed)) {
                    continue;
                }
            }
            if outcome.is_some() || best >= -MATE + 1000 || !(if pass == 0 { trimmed } else { wasted_cut }) {
                continue;
            }
            if pass == 0 {
                let space = Self::future_only(s, &nb.info, full.as_ref().expect("checked"));
                {
                    let NodeBufs { info, cursor, order, .. } = &mut *nb;
                    self.order_skipped(s, info, order, cursor);
                }
                nb.cursor.restart(&nb.info, space);
            } else {
                let NodeBufs { info, cursor, order, .. } = &mut *nb;
                let space = info.rebuild(s, true);
                info.keep_wasted = true;
                self.start_actions(s, info, cursor, order, space, true);
            }
                let (mut widened, mut made) = (0usize, 0usize);
                outcome = 'widen: loop {
                    // A batch in the cursor's order (checks, then captures), travels first.
                    let mut batch: Vec<MoveSeq> = Vec::with_capacity(BATCH);
                    let mut done = false;
                    while batch.len() < BATCH {
                        if self.check_abort() {
                            break 'widen Some(0);
                        }
                        let next = {
                            let NodeBufs { info, cursor, order, .. } = &mut *nb;
                            cursor.next_with(info, s, &mut |o, sc| self.branch_order(s, info, order, o, sc))
                        };
                        match next {
                            Err(NeedBranch) => nb.info.materialize_branch(s),
                            Ok(None) if interrupted() => {
                                self.aborted = true;
                                break 'widen Some(0);
                            }
                            Ok(None) => {
                                done = true;
                                break;
                            }
                            Ok(Some(act)) => {
                                made += 1;
                                if !pre_tried.contains(&act) && (pass == 0 || crate::core::naive::wastes_moves(s, &act)) {
                                    batch.push(act);
                                } else if pass == 1 && made > WASTED_GEN * cap {
                                    break 'widen None;
                                }
                            }
                        }
                    }
                    batch.sort_by_key(|a| !a.iter().any(|m| m.from.tl() != m.to.tl()));
                    for act in batch {
                        if widened >= cap {
                            break 'widen None;
                        }
                        self.prev_keys[ply] = action_key(s, &act);
                        self.note_prior(s, &act, ply, true);
                        let mark = Self::make(s, &act);
                        let child_depth = depth - super::skill::travel_reduction(self.skill_level, &act) + self.sac_ext(s, &act, ply);
                        let v = self.search_child(s, mark, false, child_depth, ply, alpha, beta, pv);
                        if self.aborted {
                            break 'widen Some(0);
                        }
                        widened += 1;
                        searched += 1;
                        all_proven &= self.proven;
                        if v > best {
                            best = v;
                            best_proven = self.proven;
                            best_action = act.clone();
                            if v > alpha {
                                alpha = v;
                                if pv {
                                    self.pv_update(ply, &act);
                                }
                            }
                        }
                        if alpha >= beta {
                            self.on_cutoff(s, &act, depth, ply);
                            if best >= MATE - 1000 && ply <= MAX_PLY {
                                self.mate_killers[ply] = Some(act.clone());
                            }
                            let proven = mate_proven(best, best_proven, false);
                            self.tt_store(key, depth, Bound::Lower, mate_to_tt(best, ply), proven, &best_action, tt_pv);
                            self.proven = proven;
                            break 'widen Some(best);
                        }
                        if v > -MATE + 1000 {
                            break 'widen None;
                        }
                    }
                    if done {
                        complete[pass] = true;
                        break None;
                    }
                };
        }
        // A mated score needs every legal action searched: the cursor ran out, none was left
        // out, and every move on an optional board `without_future` dropped was searched
        // after all. (Only worked out when it matters: for a mated score.)
        let all_proven = all_proven
            && outcome.is_none()
            && best < -MATE + 1000
            && exhausted
            && !skipped
            && (complete[0] || !trimmed)
            && (complete[1] || !wasted_cut);
        self.bufs.push(nb);
        if let Some(v) = outcome {
            // (A cutoff has set `proven`; an abort returns 0.)
            return v;
        }
        // A singular test whose excluded action was the only one: nothing else holds (as in
        // Stockfish, the action is singular).
        if searched == 0 && excl_node {
            self.proven = false;
            return alpha;
        }
        // No legal action (a remembered one that failed validation was not one either).
        if searched == 0 && generated == 0 {
            return self.terminal_score(s, ply);
        }
        if searched == 0 {
            // Only the TT action existed but failed validation; fall back to static eval.
            self.proven = false;
            return self.static_eval(s);
        }
        // With actions left unsearched (the cap, pruning) a score that raised alpha is only a
        // lower bound: a skipped action may score higher, as for a fail-low (see below).
        let bound = if best <= alpha0 {
            Bound::Upper
        } else if skipped {
            Bound::Lower
        } else {
            Bound::Exact
        };
        // Stockfish: every reply failed low, so the quiet action that led here was good for
        // the side that played it: its moves get a cutoff's bonus in the butterfly history.
        if bound == Bound::Upper && ply > 0 && !excl_node {
            let bonus = (150 * depth - 90).clamp(0, 1600);
            let slots = std::mem::take(&mut self.prior_quiet[ply - 1]);
            for &i in &slots {
                let h = &mut self.history[i];
                *h += bonus - *h * bonus / HISTORY_MAX;
            }
            self.prior_quiet[ply - 1] = slots;
        }
        let proven = mate_proven(best, best_proven, all_proven);
        // A fail-low with actions the action cap left unsearched bounds nothing: one of those
        // might score higher (e.g. the only mating move), and a stored "at most" would poison
        // deeper searches of this node.
        if bound != Bound::Upper || (exhausted && !skipped) {
            // Stockfish: a fail-low node under a ttPv parent is remembered as one, so the next
            // iteration reduces it a ply less (the refuted parent's line may come through it).
            let inherit = bound == Bound::Upper && ply > 0 && self.pv_flag.get(ply - 1).copied().unwrap_or(false);
            self.tt_store(key, depth, bound, mate_to_tt(best, ply), proven, &best_action, tt_pv || inherit);
        } else if self.smp && !pv && !excl_node && best.abs() < MATE - 1000 {
            self.tt.store_fail_low(key, asked, best, self.thread_id);
        }
        self.proven = proven;
        best
    }

    /// Doubles the action cap once when the node's best score `best` is mated, returning whether
    /// it did, since the escape often lies past the cap.
    #[inline]
    fn mated_cap(cap: &mut usize, raised: &mut bool, best: i32) -> bool {
        if *raised || best >= -(MATE - 1000) {
            return false;
        }
        *raised = true;
        *cap *= 2;
        true
    }

    /// Each semimove of `act` as the reply on the board it leaves (`board_cuts`).
    fn remember_boards(&mut self, s: &State, act: &MoveSeq) {
        let player = s.get_present().1;
        for m in act {
            if s.get_board_ptr(m.from.l(), m.from.t(), player).is_some() {
                // The board's `board_key`, kept by the multiverse.
                let k = s.multiverse().key_of(m.from.l(), m.from.t(), player);
                let i = k as usize & (BOARD_CUTS - 1);
                let old = self.board_cuts[i];
                if old.0 == k && old.1 != *m {
                    self.board_cuts2[i] = old.1;
                } else if old.0 != k {
                    self.board_cuts2[i] = FullMove { from: crate::core::vec4::Vec4(0), to: crate::core::vec4::Vec4(0) };
                }
                self.board_cuts[i] = (k, *m);
            }
        }
    }

    /// What the side to move can win by captures on timeline `l`'s last board alone, and the
    /// capture that starts it (`local::best_capture`, memoised). `lone`: a lone 8x8 timeline.
    fn board_capture(&mut self, s: &State, l: i32, lone: bool) -> (i32, Option<(u8, u8)>) {
        let (t, c) = s.get_timeline_end(l);
        let height = s.get_board_size().1;
        // The board's `board_key`, kept by the multiverse, and the board height (promotions
        // depend on it).
        let k = (s.multiverse().key_of(l, t, c) ^ (lone as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (height as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93)) | 1;
        let i = (k >> (64 - GAIN_MEMO_BITS)) as usize;
        let (key, g, m) = self.gain_memo[i];
        if key == k {
            return (g, m);
        }
        let (g, m) = super::local::best_capture(s.board(l, t, c), c, height, if lone { &self.local_vals1 } else { &self.local_vals });
        self.gain_memo[i] = (k, g, m);
        (g, m)
    }

    /// The best capture on the only board the side to move has to play, if it wins material.
    fn winning_capture(&mut self, s: &State) -> Option<MoveSeq> {
        let mut lines = s.mandatory_lines();
        let l = lines.next()?;
        if lines.next().is_some() {
            return None;
        }
        let (amin, amax) = s.get_active_range();
        let (from, to) = self.board_capture(s, l, amin == amax && s.get_board_size() == (8, 8)).1?;
        let tl = crate::core::vec4::Vec4::new(0, 0, s.get_present().0, l);
        let mut act = MoveSeq::new();
        act.push(FullMove::new(crate::core::vec4::Vec4::from_xy(from as i32, tl), crate::core::vec4::Vec4::from_xy(to as i32, tl)));
        Some(act)
    }

    /// `act` cut at an in-check quiescence node at `ply`: the killer there, the old one second.
    fn set_qkiller(&mut self, ply: usize, act: &MoveSeq) {
        if ply > MAX_PLY || self.qkillers[ply].as_ref().is_some_and(|k| same_moves(k, act)) {
            return;
        }
        self.qkillers2[ply] = self.qkillers[ply].replace(act.clone());
    }

    fn on_cutoff(&mut self, s: &State, act: &MoveSeq, depth: i32, ply: usize) {
        self.cutoff_cnt[ply] += 1;
        self.remember_boards(s, act);
        if Self::is_tactical(s, act) {
            // Capture history (Stockfish, Apeiron, Peras): the cutting action's captures get a
            // bonus, the tactical actions searched before it here a larger malus, with gravity
            // (the quiet history's linear shape).
            let bonus = (150 * depth - 90).clamp(0, 1600);
            let malus = (bonus * 1168 / 795).min(2400);
            let gravity = |h: &mut i32, b: i32| *h += b - *h * b.abs() / HISTORY_MAX;
            let captures = |s: &State, a: &MoveSeq| a.iter().filter(|m| mover_victim(s, m).1 != NO_PIECE).map(|m| cap_index(s, m)).collect::<Vec<_>>();
            for i in captures(s, act) {
                gravity(&mut self.cap_history[i], bonus);
            }
            let mut tried = std::mem::take(&mut self.tacticals[ply.min(MAX_PLY)]);
            // Only what differs from the cutting action: a capture it shares did not fail.
            // (Each time it was tried: the same update repeated, in any order.)
            let cut_caps = captures(s, act);
            tried.compact();
            for &(i, n) in tried.0.iter().filter(|(i, _)| !cut_caps.contains(i)) {
                for _ in 0..n {
                    gravity(&mut self.cap_history[i], -malus);
                }
            }
            self.tacticals[ply.min(MAX_PLY)] = tried;
            // Its quiet semimoves (the other boards' moves of a mixed multi-board action) learn
            // in the quiet history as a quiet cutoff's would.
            let h = s.get_board_size().1;
            for m in act.iter().filter(|m| !Self::tactical_move(s, m, h)) {
                gravity(&mut self.history[history_index(s, m) | self.hist_chk], bonus);
            }
            return;
        }
        // Gravity updates (Stockfish, Apeiron, Peras): a bonus to the cutting action's moves and
        // the same malus to the quiet actions searched before it here; entries stay within
        // `HISTORY_MAX` and move less the closer they are to it.
        // Stockfish's shape: linear in depth, and the quiet actions that failed to cut lose more
        // than the cutting one gains (1168/795).
        let bonus = (150 * depth - 90).clamp(0, 1600);
        let malus = (bonus * 1168 / 795).min(2400);
        let gravity = |h: &mut i32, b: i32| *h += b - *h * b.abs() / HISTORY_MAX;
        let low = self.low_ply.checked_sub(1).map(|p| p << 17);
        for m in act {
            gravity(&mut self.history[history_index(s, m) | self.hist_chk], bonus);
            if let Some(low) = low {
                gravity(&mut self.low_history[low | history_index(s, m)], bonus);
            }
        }
        let mut tried = std::mem::take(&mut self.quiets[ply.min(MAX_PLY)]);
        // The malus goes only to the failed actions' semimoves the cutting action does not
        // share: a filler move on another board, common to both, did not fail. Each once: a
        // board's best move is in most failed combinations, and a malus per combination drove
        // it to the floor in one cutoff. (The updates are the same per slot, so their order
        // does not matter.)
        tried.compact();
        let failed: Vec<FullMove> = tried.0.iter().filter(|m| !act.contains(m)).copied().collect();
        for m in &failed {
            gravity(&mut self.history[history_index(s, m) | self.hist_chk], -malus);
            if let Some(low) = low {
                gravity(&mut self.low_history[low | history_index(s, m)], -malus);
            }
        }
        // Continuation history, the same way: the cutting action's semimoves up, those of the
        // quiet actions searched before it down, under the node's follow-up rows.
        let cont = if ply <= MAX_PLY { self.cont_rows(s, ply) } else { NO_CONT };
        if cont != NO_CONT {
            for m in act {
                self.cont_update(cont, follow_key(mover_victim(s, m).0, m), bonus);
            }
            for m in &failed {
                self.cont_update(cont, follow_key(mover_victim(s, m).0, m), -malus);
            }
        }
        self.quiets[ply.min(MAX_PLY)] = tried;
        if ply <= MAX_PLY && self.killers[ply][0].as_ref() != Some(act) {
            self.killers[ply][1] = self.killers[ply][0].take();
            self.killers[ply][0] = Some(act.clone());
        }
    }

    /// Notes the butterfly-history slots of `act`, searched from `ply`, if it is quiet (`valid`:
    /// its boards exist, false for a remembered action that failed that check).
    fn note_prior(&mut self, s: &State, act: &MoveSeq, ply: usize, valid: bool) {
        let mut slots = std::mem::take(&mut self.prior_quiet[ply]);
        slots.clear();
        if valid && !Self::is_tactical(s, act) {
            slots.extend(act.iter().map(|m| history_index(s, m) | self.hist_chk));
        }
        self.prior_quiet[ply] = slots;
    }

    /// A transposition-table cutoff by quiet action `act`: `on_cutoff`'s bonus to its semimoves
    /// in the butterfly and continuation histories.
    fn tt_cut_reward(&mut self, s: &State, act: &MoveSeq, depth: i32, ply: usize) {
        let bonus = (150 * depth - 90).clamp(0, 1600);
        for m in act {
            let h = &mut self.history[history_index(s, m) | self.hist_chk];
            *h += bonus - *h * bonus / HISTORY_MAX;
        }
        let cont = self.cont_rows(s, ply);
        if cont != NO_CONT {
            for m in act {
                self.cont_update(cont, follow_key(mover_victim(s, m).0, m), bonus);
            }
        }
    }

    /// Gravity update (as `on_cutoff`'s) of the continuation history of follow-up key `key`
    /// under rows `cont`, each row's share by its weight.
    fn cont_update(&mut self, cont: [u32; 2], key: u16, b: i32) {
        for (k, &row) in cont.iter().enumerate() {
            if row != NO_ROW {
                let b = b * CONT_WEIGHTS[k] / 1024;
                let e = &mut self.cont_history[row as usize | key as usize];
                let h = *e as i32;
                *e = (h + b - h * b.abs() / HISTORY_MAX) as i16;
            }
        }
    }

    /// A remembered action put together board by board: on each mandatory board the semimove
    /// of the last action that cut on that exact board (`board_cuts`), else the killers' move
    /// from it. With several boards a whole killer is rarely legal again (a filler move on one
    /// board changes it), while each board recurs all over the tree with the same refutation.
    /// The remembered cutting move (`board_cuts`) of each mandatory board that has one, and the
    /// board's cutting move before it (`board_cuts2`).
    fn board_moves(&self, s: &State) -> (Vec<FullMove>, Vec<FullMove>) {
        let player = s.get_present().1;
        let mut out = Vec::new();
        let mut second = Vec::new();
        for l in s.mandatory_lines() {
            let (t, _) = s.get_timeline_end(l);
            if s.get_board_ptr(l, t, player).is_none() {
                continue;
            }
            let k = s.multiverse().key_of(l, t, player);
            let i = k as usize & (BOARD_CUTS - 1);
            let e = self.board_cuts[i];
            if e.0 == k && e.1.from.l() == l && e.1.from.t() == t {
                out.push(e.1);
                let e2 = self.board_cuts2[i];
                if e2.from.l() == l && e2.from.t() == t && e2 != e.1 {
                    second.push(e2);
                }
            }
        }
        (out, second)
    }

    fn board_reply(&self, s: &State, ply: usize) -> Option<MoveSeq> {
        let player = s.get_present().1;
        let mut out = MoveSeq::new();
        let mut hit = false;
        for l in s.mandatory_lines() {
            let (t, _) = s.get_timeline_end(l);
            s.get_board_ptr(l, t, player)?;
            let k = s.multiverse().key_of(l, t, player);
            let e = self.board_cuts[k as usize & (BOARD_CUTS - 1)];
            if e.0 == k && e.1.from.l() == l && e.1.from.t() == t {
                out.push(e.1);
                hit = true;
            } else {
                out.push(*self.killers[ply].iter().flatten().flat_map(|k| k.iter()).find(|m| m.from.l() == l && m.from.t() == t)?);
            }
        }
        hit.then_some(out)
    }

    #[inline]
    fn pv_clear(&mut self, ply: usize) {
        if let Some(n) = self.pv_lens.get_mut(ply) {
            *n = 0;
        }
    }

    /// At a PV node at `ply` whose action `act` raised alpha: its line is `act` followed by
    /// the child's.
    fn pv_update(&mut self, ply: usize, act: &MoveSeq) {
        if ply + 1 >= self.pv_rows.len() {
            return;
        }
        let n = self.pv_lens[ply + 1];
        let (head, tail) = self.pv_rows.split_at_mut(ply + 1);
        let row = &mut head[ply];
        for (i, a) in std::iter::once(act).chain(&tail[0][..n]).enumerate() {
            match row.get_mut(i) {
                Some(r) => r.clone_from(a),
                None => row.push(a.clone()),
            }
        }
        self.pv_lens[ply] = n + 1;
    }

    /// The line the root's child left in the PV table, after the root action `act`.
    fn root_pv(&self, act: &MoveSeq) -> Vec<MoveSeq> {
        let mut pv = Vec::with_capacity(self.pv_lens[1] + 1);
        pv.push(act.clone());
        pv.extend_from_slice(&self.pv_rows[1][..self.pv_lens[1]]);
        pv
    }

    /// The line to report for `pv`, extended with legal TT actions up to the mate or `depth`
    /// when short, stopping at a repeated position.
    fn report_pv(&self, root: &State, pv: &[MoveSeq], score: i32, depth: i32) -> Vec<MoveSeq> {
        // (A score past MATE is no mate distance: a line of none is asked for, not one of
        // a wrapped-around length, which aborted the engine.)
        let len = if score.abs() > MATE - 1000 { (MATE - score.abs()).max(0) as usize } else { depth.max(0) as usize };
        let mut line: Vec<MoveSeq> = Vec::with_capacity(len.max(pv.len()));
        let mut s = root.clone();
        s.enable_undo();
        let mut seen = vec![s.hash()];
        for act in pv {
            if Self::make_legal(&mut s, act, true).is_none() {
                return line;
            }
            seen.push(s.hash());
            line.push(act.clone());
        }
        while line.len() < len {
            let Some(act) = self.tt.probe(s.hash(), |e| e.action.clone()) else { break };
            if act.is_empty() || Self::make_legal(&mut s, &act, true).is_none() {
                break;
            }
            if seen.contains(&s.hash()) {
                break;
            }
            seen.push(s.hash());
            line.push(act);
        }
        line
    }

    /// The `info` line of a finished depth; with `MultiPV` above 1, of its line `multipv`
    /// (1-based; 0 leaves the tag out, as a plain search does).
    #[allow(clippy::too_many_arguments)]
    fn info_text(&self, root: &State, depth: i32, multipv: usize, score: i32, pv: &[MoveSeq], nodes: u64, elapsed: f64, roots: usize) -> String {
        let pv = self.report_pv(root, pv, score, depth);
        let mut st = root.clone();
        let mut pv_txt = Vec::new();
        for a in &pv {
            pv_txt.push(format!("{} submit", action_text(&st, a)));
            st = Self::child(&st, a);
        }
        let tag = if multipv > 0 { format!(" multipv {}", multipv) } else { String::new() };
        format!(
            "depth {}{} score {} nodes {} nps {:.0} time {} roots {} pv {}",
            depth,
            tag,
            score_text(score, { let (a, b) = root.get_lines_range(); (b - a + 1).max(1) as usize }),
            nodes,
            nodes as f64 / elapsed.max(1e-6),
            (elapsed * 1000.0) as u64,
            roots,
            pv_txt.join(" ")
        )
    }
}

/// The reported score of an internal `score`: "mate N" when the line ends in mate (found with
/// pruning, so its length is the search's, not a proof), otherwise "cp X" on the reported
/// scale for `timelines` timelines (`super::display_cp`), followed by "wdl W D L" from its
/// logistic.
pub fn score_text(score: i32, timelines: usize) -> String {
    if score > MATE - 1000 {
        format!("mate {} wdl 1000 0 0", (MATE - score + 1) / 2)
    } else if score < -MATE + 1000 {
        format!("mate -{} wdl 0 0 1000", (MATE + score + 1) / 2)
    } else {
        let s = score.clamp(-(MATE - 1000), MATE - 1000);
        let (w, d, l) = super::wdl(s, timelines);
        format!("cp {} wdl {} {} {}", super::display_cp(s, timelines), w, d, l)
    }
}

/// `line` (an `info_text`) with `bound` after its score, as UCI places it ("score cp 35
/// lowerbound wdl ...").
fn with_bound(line: &str, bound: &str) -> String {
    match line.find(" wdl ") {
        Some(i) => format!("{} {}{}", &line[..i], bound, &line[i..]),
        None => line.to_string(),
    }
}

fn action_text(s: &State, act: &MoveSeq) -> String {
    let a = Action::from_seq(act, s);
    let mut os = s.clone();
    let mut parts = Vec::new();
    for em in a.moves() {
        parts.push(em.lan(&os));
        if let Some(n) = os.normalize_promotion(*em) {
            os.apply_ext::<true>(n);
        }
    }
    parts.join(" ")
}

/// Most search threads `Threads` accepts.
pub const MAX_THREADS: usize = 256;
/// Most lines `MultiPV` accepts.
pub const MAX_MULTIPV: usize = 256;
/// Stack of each helper search thread (the recursion runs deep in many-timeline positions).
const SEARCH_STACK: usize = 64 << 20;
/// How long the main thread waits for the helpers' results once it is done (ms). Helpers stop
/// within a node, but one the OS has not scheduled can take a time slice or more: it is left
/// to finish on its own (and sits out the vote) rather than holding up the action.
const HELPER_GRACE_MS: u64 = 3;

/// One search for a helper thread.
struct HelperJob {
    root: State,
    roots: Vec<(i32, MoveSeq)>,
    /// Every legal root action is in `roots` (for proving the root mated).
    roots_complete: bool,
    max_depth: i32,
    /// Depth already completed by the search this one resumes (0: none).
    resumed_depth: i32,
    /// The main thread's `MultiPV` (helpers search the same lines, as in Apeiron).
    multipv: usize,
    /// The main thread's evaluation network (`EvalFile`) and its share (`EvalBlend`).
    nnue: Option<Arc<super::nnue::Model>>,
    nnue_blend: i32,
    /// The main thread's repetition watch (`AlphaBeta::rep`).
    rep: Vec<u64>,
    start: Instant,
    tt: Arc<TtTable>,
    stop: Arc<AtomicBool>,
    /// Node counters of this search's helpers (this one's: `thread_id - 1`).
    counters: Arc<Vec<NodeCounter>>,
    done: std::sync::mpsc::Sender<ThreadResult>,
    root_checks: Arc<std::collections::HashMap<MoveSeq, Vec<FullMove>>>,
    root_exclude: Vec<FullMove>,
    root_require: Option<RootRequire>,
}

enum HelperMsg {
    Search(Box<HelperJob>),
    NewGame,
}

/// A Lazy SMP helper thread with its own persistent searcher, running the jobs it is sent in
/// order. It exits once its `Helper` is dropped and its current search is over.
struct Helper {
    tx: std::sync::mpsc::Sender<HelperMsg>,
}

/// Run the calling thread (the main search thread) above normal priority: on a busy machine
/// it then keeps the time instead of waiting for a core behind its own helpers. (Helpers stay
/// at normal priority: below it, any other busy process would starve them.)
fn raise_thread_priority() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThread() -> *mut std::ffi::c_void;
            fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
        }
        const THREAD_PRIORITY_ABOVE_NORMAL: i32 = 1;
        // SAFETY: plain Win32 calls on the current thread's pseudo-handle.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    }
}

impl Helper {
    fn spawn(thread_id: usize) -> Option<Helper> {
        let (tx, rx) = std::sync::mpsc::channel::<HelperMsg>();
        std::thread::Builder::new()
            .name(format!("search {}", thread_id))
            .stack_size(SEARCH_STACK)
            .spawn(move || {
                // Between searches the helper holds no table, so a replaced one is freed.
                let no_tt = Arc::new(TtTable::with_len(1));
                let mut e = AlphaBeta::with_tt(no_tt.clone());
                e.thread_id = thread_id;
                e.smp = true;
                while let Ok(msg) = rx.recv() {
                    // The job was built by the main thread, maybe in memory it just grew.
                    crate::misc::shared_memory::sync();
                    match msg {
                        HelperMsg::NewGame => {
                            e.history.iter_mut().for_each(|h| *h = 0);
                            e.cap_history.iter_mut().for_each(|h| *h = 0);
                            e.cont_history.iter_mut().for_each(|h| *h = 0);
                            e.board_cuts.iter_mut().for_each(|c| c.0 = 0);
                        }
                        HelperMsg::Search(job) => {
                            let HelperJob { root, roots, roots_complete, max_depth, resumed_depth, multipv, nnue, nnue_blend, rep, start, tt, stop, counters, done, root_checks, root_exclude, root_require } = *job;
                            if stop.load(Ordering::Relaxed) {
                                continue; // That search is over already.
                            }
                            e.tt = tt;
                            e.multipv = multipv;
                            e.rep = rep;
                            e.root_checks = root_checks;
                            e.root_exclude = root_exclude;
                            e.root_require = root_require;
                            if !match (&e.nnue, &nnue) {
                                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                                (None, None) => true,
                                _ => false,
                            } || e.nnue_blend != nnue_blend {
                                e.nnue = nnue;
                                e.nnue_blend = nnue_blend;
                                e.known.clear();
                                e.nnue_cache.clear();
                            }
                            e.begin_search(&stop, None, None);
                            e.nodes_out = &counters[thread_id - 1].0;
                            let interrupt = interrupt_on(&stop, None);
                            let mut r = e.iterate(&root, roots, roots_complete, max_depth, start, None, &mut |_| {}, &[], resumed_depth, None);
                            drop(interrupt);
                            r.nodes = e.nodes;
                            e.nodes_out = std::ptr::null();
                            e.stop_ptr = std::ptr::null();
                            e.tt = no_tt.clone();
                            // The main thread may have moved on without this result.
                            let _ = done.send(r);
                        }
                    }
                }
            })
            .ok()?;
        Some(Helper { tx })
    }
}

impl AlphaBeta {
    pub fn new_game(&mut self) {
        let n = self.tt.len();
        self.set_tt(|| TtTable::with_len(n));
        for h in self.history.iter_mut() {
            *h = 0;
        }
        self.cap_history.iter_mut().for_each(|h| *h = 0);
        self.cont_history.iter_mut().for_each(|h| *h = 0);
        self.board_cuts.iter_mut().for_each(|c| c.0 = 0);
        self.prev_move_score = None;
        self.prev_root_check = false;
        for helper in &self.helpers {
            let _ = helper.tx.send(HelperMsg::NewGame);
        }
    }

    /// Evaluate with `model` (None: the handcrafted evaluation): every remembered evaluation and
    /// search result came from the other one, so they go.
    fn set_nnue(&mut self, model: Option<Arc<super::nnue::Model>>) {
        self.nnue = model;
        self.known.clear();
        self.nnue_cache.clear();
        self.new_game();
        self.resume = None;
    }

    /// Replace the (shared) transposition table, freeing the old one first.
    fn set_tt(&mut self, make: impl FnOnce() -> TtTable) {
        self.tt = Arc::new(TtTable::with_len(1));
        self.tt = Arc::new(make());
    }

    /// Returns true when the option was recognized: `Hash` (MB), `Threads`, `MultiPV` or
    /// `OwnBook` (true/false, or a number: non-zero is on).
    pub fn set_option(&mut self, key: &str, value: &OptionValue) -> bool {
        if key == "SacBot" {
            self.sac_bot = match value {
                OptionValue::Bool(b) => *b,
                OptionValue::Str(s) => s.eq_ignore_ascii_case("true"),
                v => v.as_f64().is_some_and(|x| x != 0.0),
            };
            return true;
        }
        if key == "MateVerify" {
            return match MateVerify::from_option(value) {
                Some(m) => {
                    self.mate_verify = m;
                    true
                }
                None => false,
            };
        }
        if key == "EvalFile" {
            let path = match value {
                OptionValue::Str(p) => p.trim().to_string(),
                _ => String::new(),
            };
            let model = if path.is_empty() || path.eq_ignore_ascii_case("<empty>") || path.eq_ignore_ascii_case("none") {
                None
            } else {
                match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| super::nnue::Model::from_bytes(&b)) {
                    Ok(m) => Some(Arc::new(m)),
                    Err(e) => {
                        eprintln!("EvalFile {}: {}", path, e);
                        return false;
                    }
                }
            };
            self.set_nnue(model);
            return true;
        }
        if key == "EvalBlend" {
            let Some(p) = value.as_f64().filter(|p| (0.0..=100.0).contains(p)) else { return false };
            if p as i32 != self.nnue_blend {
                self.nnue_blend = p as i32;
                self.known.clear();
                self.new_game();
                self.resume = None;
            }
            return true;
        }
        if key == "OwnBook" {
            self.own_book = match value {
                OptionValue::Bool(b) => *b,
                OptionValue::Str(s) => s.eq_ignore_ascii_case("true"),
                v => v.as_f64().is_some_and(|x| x != 0.0),
            };
            return true;
        }
        match (key, value.as_f64()) {
            ("Skill Level", Some(n)) if n.is_finite() => {
                let level = n.clamp(1.0, 8.0) as u8;
                if level != self.skill_level {
                    self.new_game();
                    self.resume = None;
                }
                self.skill_level = level;
                true
            }
            ("Hash", Some(mb)) => {
                self.set_tt(|| TtTable::new((mb as usize).max(1)));
                true
            }
            ("Threads", Some(n)) => {
                self.threads = (n.max(1.0) as usize).min(MAX_THREADS);
                self.helpers.truncate(self.threads - 1);
                true
            }
            ("MultiPV", Some(n)) => {
                self.multipv = (n.max(1.0) as usize).min(MAX_MULTIPV);
                true
            }
            _ => false,
        }
    }

    /// The `multipv` tag of reported line `k` (1-based): none for a plain search.
    fn line_tag(&self, k: usize) -> usize {
        if self.multipv > 1 { k } else { 0 }
    }

    /// Search threads in use (`Threads`).
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Nodes the last search visited, over all its threads.
    /// Search only the root actions that play none of `moves` (puzzle analysis: how the
    /// position fares without a move); empty restores every action.
    pub fn set_root_exclude(&mut self, moves: &[FullMove]) {
        self.root_exclude = moves.to_vec();
    }

    /// Search only the root actions `req` allows (Hand and Brain: the rest of a turn whose
    /// first moves are played, with its next move from a square the brain named); `None`
    /// restores every action. A search with nothing allowed returns no action.
    pub fn set_root_require(&mut self, req: Option<RootRequire>) {
        self.root_require = req;
    }

    fn root_excluded(&self, act: &MoveSeq) -> bool {
        (!self.root_exclude.is_empty() && act.iter().any(|m| self.root_exclude.contains(m)))
            || self.root_require.as_ref().is_some_and(|r| !r.allows(act))
    }

    pub fn last_search_nodes(&self) -> u64 {
        self.nodes + self.helper_nodes
    }

    /// Threads whose results the last search collected (the main thread included).
    pub fn last_search_threads(&self) -> usize {
        1 + self.helper_results
    }

    /// Ready this searcher for a new search.
    fn begin_search(&mut self, stop: &AtomicBool, node_limit: Option<u64>, deadline: Option<Instant>) {
        self.stop_ptr = stop as *const AtomicBool;
        self.nodes = 0;
        self.helper_nodes = 0;
        self.helper_results = 0;
        self.known.clear();
        self.travel_memo.map.clear();
        self.aborted = false;
        self.node_limit = node_limit;
        self.deadline = deadline;
        for k in self.killers.iter_mut() {
            *k = [None, None];
        }
        self.mate_killers.iter_mut().for_each(|k| *k = None);
        self.qkillers.iter_mut().for_each(|k| *k = None);
        self.qkillers2.iter_mut().for_each(|k| *k = None);
        // History carries over between searches at half weight: the last move's statistics
        // still order this one, but this search's own cutoffs soon outweigh them.
        self.history.iter_mut().for_each(|h| *h /= 2);
        self.low_history.fill(0);
        self.cap_history.iter_mut().for_each(|h| *h /= 2);
        self.cont_history.iter_mut().for_each(|h| *h /= 2);
    }

    /// Search `root` and return the action to play. With `Threads` above 1 this is Lazy SMP:
    /// helpers share the TT, the main thread keeps time and stops them, and the action is
    /// chosen by vote of the threads that report back promptly.
    pub fn find_best_move(&mut self, root: &State, limits: &Limits, stop: &AtomicBool, info: &mut dyn FnMut(String)) -> Option<Action> {
        if self.skill_level == 8 {
            return self.find_best_move_full(root, limits, stop, info);
        }
        let cfg = super::skill::config(self.skill_level);
        let mut limited = limits.clone();
        limited.depth = Some(limited.depth.unwrap_or(cfg.depth).min(cfg.depth));
        limited.nodes = Some(limited.nodes.unwrap_or(cfg.nodes).min(cfg.nodes));
        limited.resume = false;
        let saved = (self.multipv, self.threads, self.own_book);
        // Spend the budget on understanding replies, rather than accurately scoring 32 moves.
        self.multipv = cfg.candidates;
        self.threads = 1;
        self.resume = None;
        let fallback = self.find_best_move_full(root, &limited, stop, info);
        let lines = self.resume.take().map(|r| r.lines).unwrap_or_default();
        (self.multipv, self.threads, self.own_book) = saved;
        let scores: Vec<i32> = lines.iter().map(|l| l.0).collect();
        let mut work = root.clone();
        work.enable_undo();
        let risks: Vec<i32> = lines.iter().map(|line| {
            let Some(action) = line.1.first() else { return i32::MAX; };
            let won = action.iter().map(|m| {
                let (mover, victim) = mover_victim(root, m);
                let promotion = crate::core::action::ExtMove::resolve(*m, root).promote_to;
                super::skill::material_value(victim) + if promotion != NO_PIECE {
                    super::skill::material_value(promotion) - super::skill::material_value(mover)
                } else { 0 }
            }).sum();
            let mark = Self::make(&mut work, action);
            let risk = super::skill::material_risk(&work, root.get_present().1, won);
            work.unmake(mark);
            risk
        }).collect();
        let choice = super::skill::pick(&scores, &risks, self.skill_level, super::book::random_seed());
        if let Some(k) = choice
            && let Some(action) = lines[k].1.first() {
                self.last_score = lines[k].0;
                self.last_proven = false;
                return Some(Action::from_seq(action, root));
            }
        fallback
    }

    fn find_best_move_full(&mut self, root: &State, limits: &Limits, stop: &AtomicBool, info: &mut dyn FnMut(String)) -> Option<Action> {
        self.tt.new_search();
        // A restricted root is not the position the book or the signature travels know.
        let restricted = self.root_require.is_some();
        if self.own_book && !restricted {
            let book = super::book::Book::theory();
            if let Some(m) = book.choose(root, super::book::random_seed()) {
                info(format!("string book {} ; {} (weight {} of {})", m.lan, m.pgn, m.weight, book.play_weight(root)));
                self.last_score = 0;
                self.last_proven = false;
                return Some(m.action.clone());
            }
        }
        if self.sac_bot && !restricted {
            let mut work = root.clone();
            work.enable_undo();
            for fm in super::sac::signature_travels(root) {
                let seq: MoveSeq = MoveSeq::from(&[fm][..]);
                if let Some(mark) = Self::make_checked(&mut work, &seq) {
                    work.unmake(mark);
                    info(format!("string sacbot {}", fm));
                    self.last_score = 0;
                    return Some(Action::from_seq(&seq, root));
                }
            }
        }
        let start = Instant::now();
        let plan = TimePlan::new(limits, Self::mandatory_boards(root), root.active_timelines());
        let deadline = plan.as_ref().map(|p| start + Duration::from_millis(p.maximum.saturating_sub(5).max(1)));
        self.begin_search(stop, limits.nodes, deadline);
        // Enumerating actions stops at the deadline or when told to stop (see `interrupted`).
        let _interrupt = interrupt_on(stop, deadline);
        let max_depth = limits.depth.unwrap_or(64) as i32;

        // Resuming the last search of this position: its root actions, order and depth.
        let resume = if limits.resume {
            self.resume.clone().filter(|r| r.hash == root.hash() && r.completed_depth > 0 && r.multipv == self.multipv)
        } else {
            None
        };
        if let Some(r) = &resume {
            if r.completed_depth >= max_depth {
                self.last_score = r.score;
                self.last_proven = r.proven;
                return Some(Action::from_seq(&r.best, root));
            }
            return self.search_roots(root, r.roots.clone(), r.roots_complete, max_depth, start, plan.as_ref(), info, Some(r));
        }

        // Root actions (all of them, up to the root cap), ordered heuristically.
        let (mut hc, ss) = HcInfo::build_hc(root);
        // Mate-in-one probes before the search, in order: lone travels, travels from optional
        // boards, late-ordered checking travels (`travel_mate`, which also become root actions),
        // then a scan of every legal action, checks first.
        let mut travel_checks: Vec<MoveSeq> = Vec::new();
        let mut travel_captures: Vec<MoveSeq> = Vec::new();
        let scan_start = Instant::now();
        let (budget, recheck) = self.root_mate_budget(plan.as_ref());
        self.mate_recheck = recheck;
        let (future_mate, scan_end) = {
            let mut s = root.clone();
            s.enable_undo();
            let mut scratch = OrderScratch::default();
            hc.materialize_branch(&s);
            let probed = self
                .lone_travel_mate(&mut s, &hc)
                .or_else(|| self.future_mate_in_one(&mut s, &hc, &ss, &mut scratch))
                .or_else(|| self.travel_mate(&mut s, &mut hc, &ss, &mut scratch, Some(&mut travel_checks), Some(&mut travel_captures), ROOT_TRAVEL_MATE_COMPLETIONS, Some(ROOT_PROBE_STEPS)));
            match probed {
                Some(m) => (Some(m), None),
                None => match self.root_mate_scan(&mut s, &mut hc, &ss, &mut scratch, &budget) {
                    ScanEnd::Found(m) => (Some(m), None),
                    end => (None, Some(end)),
                },
            }
        };
        self.mate_recheck = 0;
        let future_mate = future_mate.filter(|m| !self.root_excluded(m));
        // An analysis (no clock) is told how far the search for a mate in one went.
        if !plan.as_ref().is_some_and(|p| p.clock) && future_mate.is_none() && !interrupted() {
            match scan_end {
                Some(ScanEnd::Exhausted) => info("string mate1 none (every action tried)".to_string()),
                Some(ScanEnd::OutOfBudget { tried, unresolved }) => {
                    info(format!("string mate1 partial ({} actions, {} unresolved, {} ms)", tried, unresolved, scan_start.elapsed().as_millis()))
                }
                _ => {}
            }
        }
        // A checkmate in one the probes found is proven (each confirms the mate exactly): it is
        // played at once, with no root actions generated and no search (MultiPV wants the
        // other lines too).
        if let (Some(m), true) = (&future_mate, self.multipv <= 1) {
            info(self.info_text(root, 1, self.line_tag(1), MATE - 1, std::slice::from_ref(m), self.nodes, start.elapsed().as_secs_f64(), 1));
            self.last_score = MATE - 1;
            self.last_proven = true;
            self.resume = None;
            return Some(Action::from_seq(m, root));
        }
        let mut agen = BestFirstCursor::default();
        let mut first = Self::without_future(root, &hc, &ss);
        let star_hcs = first.hcs.clone();
        let travels = self.optional_travels(root, &hc, &ss, &mut first);
        let mut travel_acts: Vec<MoveSeq> = Vec::new();
        // The star (see `star`) right after the capturing travels: every board's moves are
        // root actions however many combinations the cap leaves out.
        let again = (!self.in_check(root)).then(|| SearchSpace::from_vec(first.hcs.clone()));
        self.start_actions(root, &hc, &mut agen, &mut OrderScratch::default(), first, false);
        let mut star_class = -1i32;
        if let Some(again) = again {
            let star = Self::star(&hc, &*agen.ordering_mut().0, &star_hcs);
            if !star.is_empty() {
                agen.restart_with(&hc, again, star, travels as i32);
                star_class = travels as i32;
            }
        }
        let mut star_acts: std::collections::HashSet<MoveSeq> = std::collections::HashSet::new();
        agen.limit_classes(travels as i32, TRAVEL_CAPTURE_STEPS);
        let mut full = Some(ss);
        let mut roots: Vec<(i32, MoveSeq)> = Vec::new();
        let mut root_checks = std::collections::HashMap::new();
        // Enumerating every root action can take seconds with many timelines: spend at most
        // a quarter of the budget on it (always keeping at least one action), and stop at once
        // when told to.
        let mut gen_bounded = false;
        let mut complete = false;
        // Out of time before any action: the enumeration goes on without the clock until it has
        // one (a legal action is always played; many timelines can spend the time on the probes).
        let mut unclocked = None;
        while roots.len() < ROOT_CAP {
            if !roots.is_empty() && stop.load(Ordering::Relaxed) {
                break;
            }
            // The space without optional boards gets ROOT_FIRST_STEPS to yield a first action,
            // falling back to the whole space; the remaining actions get ROOT_GEN_STEPS.
            if roots.is_empty() {
                agen.set_budget(if full.is_some() { Some(ROOT_FIRST_STEPS) } else { None });
            } else if !gen_bounded {
                agen.set_budget(Some(ROOT_GEN_STEPS));
                gen_bounded = true;
            }
            let next = agen.next(&hc, root);
            match next {
                Some(a) => {
                    unclocked = None;
                    // Restricted: the cap counts only the actions that may be searched.
                    if restricted && self.root_excluded(&a) {
                        continue;
                    }
                    let part: Vec<FullMove> = Self::check_part(&agen)
                        .into_iter()
                        .filter_map(|(n, c)| match hc.entry(n, c) {
                            Entry::Physical { m, .. } | Entry::Arriving { m, .. } => Some(*m),
                            _ => None,
                        })
                        .collect();
                    if !part.is_empty() {
                        root_checks.insert(a.clone(), part);
                    }
                    if full.is_some() && Self::travel_class(&mut agen, travels) {
                        travel_acts.push(a.clone());
                        roots.push((self.action_score(root, &a, 0), a));
                    } else if star_class >= 0 && agen.last_class() == star_class {
                        if !travel_acts.contains(&a) && star_acts.insert(a.clone()) {
                            roots.push((self.action_score(root, &a, 0), a));
                        }
                    } else if !travel_acts.contains(&a) && !star_acts.contains(&a) {
                        roots.push((self.action_score(root, &a, 0), a));
                    }
                }
                None if interrupted() && roots.is_empty() && unclocked.is_none() => unclocked = Some(interrupt_off()),
                None if interrupted() => break,
                None if roots.is_empty() && full.is_some() => {
                    star_class = -1;
                    agen.restart(&hc, full.take().unwrap())
                }
                // Out of steps with actions found: the root searches those.
                None if agen.budget_spent() => break,
                None => {
                    complete = true;
                    break;
                }
            }
        }
        roots.retain(|r| !self.root_excluded(&r.1));
        if roots.is_empty() {
            return None;
        }
        // Every legal root action is searched (for proving that the root is mated).
        let roots_complete = complete && !hc.wasted_cut.get() && !full.as_ref().is_some_and(|f| Self::trims_future(root, &hc, f));
        // A forced action on the clock is played at once.
        if complete && !hc.wasted_cut.get() && roots.len() == 1 && plan.as_ref().is_some_and(|p| p.clock) && future_mate.is_none() {
            return Some(Action::from_seq(&roots[0].1, root));
        }
        // A checking travel the root's actions come to late or never (one creating a timeline
        // that moves the present back, so that it is an action alone, comes after every action
        // creating none) is searched as a root action: it can start a mate in more than one.
        for a in travel_checks {
            if !roots.iter().any(|r| r.1 == a) && !self.root_excluded(&a) {
                roots.push((self.action_score(root, &a, 0), a));
            }
        }
        roots.sort_by(|a, b| b.0.cmp(&a.0));
        // Capturing travels of that kind too, after every other action: never left out, but
        // searched last (reduced like other late actions), as most of them only lose material.
        for a in travel_captures {
            if !roots.iter().any(|r| r.1 == a) && !self.root_excluded(&a) {
                roots.push((i32::MIN / 2, a));
            }
        }
        // The probe's mate is a root action, searched first: every depth's line (and a
        // resumed search) has it.
        if let Some(m) = &future_mate {
            roots.retain(|r| r.1 != *m);
            roots.insert(0, (i32::MAX, m.clone()));
        }
        self.root_checks = Arc::new(root_checks);
        let best = self.search_roots(root, roots, roots_complete, max_depth, start, plan.as_ref(), info, None);
        match future_mate {
            Some(m) if self.last_score < MATE - 1 => {
                info(self.info_text(root, 1, self.line_tag(1), MATE - 1, std::slice::from_ref(&m), self.nodes, start.elapsed().as_secs_f64(), 1));
                self.last_score = MATE - 1;
                self.last_proven = true;
                self.resume = None;
                Some(Action::from_seq(&m, root))
            }
            _ => best,
        }
    }

    /// Search the ordered root actions `roots` (Lazy SMP with helpers when `Threads` > 1),
    /// from scratch or continuing `resume`.
    #[allow(clippy::too_many_arguments)]
    fn search_roots(
        &mut self,
        root: &State,
        roots: Vec<(i32, MoveSeq)>,
        roots_complete: bool,
        max_depth: i32,
        start: Instant,
        plan: Option<&TimePlan>,
        info: &mut dyn FnMut(String),
        resume: Option<&SearchResume>,
    ) -> Option<Action> {
        let resumed_depth = resume.map_or(0, |r| r.completed_depth);
        // With a node limit and no clock, nothing else ends a node that enumerates for minutes
        // (many timelines: the next legal action, mate probes); `check_abort` then sees it.
        // SAFETY: the stop flag outlives the search (see `begin_search`).
        let _bounded = self.node_limit.map(|_| interrupt_bounded(unsafe { &*self.stop_ptr }, self.deadline, NODE_GAP_STEPS));
        self.smp = self.threads > 1;
        if !self.smp {
            let r = self.iterate(root, roots, roots_complete, max_depth, start, plan, info, &[], resumed_depth, resume);
            self.last_score = r.score;
            self.last_proven = r.proven;
            return Some(Action::from_seq(&r.best, root));
        }

        raise_thread_priority();
        // A helper that cannot start is done without (the search stays correct).
        while self.helpers.len() < self.threads - 1 {
            match Helper::spawn(self.helpers.len() + 1) {
                Some(h) => self.helpers.push(h),
                None => break,
            }
        }
        self.tt.start_sharing();
        let counters: Arc<Vec<NodeCounter>> = Arc::new((0..self.helpers.len()).map(|_| NodeCounter::default()).collect());
        let helper_stop = Arc::new(AtomicBool::new(false));
        let (done, results_rx) = std::sync::mpsc::channel();
        let mut launched = 0;
        for h in &self.helpers {
            let job = HelperJob {
                root: root.clone(),
                roots: roots.clone(),
                roots_complete,
                max_depth,
                resumed_depth,
                multipv: self.multipv,
                nnue: self.nnue.clone(),
                nnue_blend: self.nnue_blend,
                rep: self.rep.clone(),
                start,
                tt: self.tt.clone(),
                stop: helper_stop.clone(),
                counters: counters.clone(),
                done: done.clone(),
                root_checks: self.root_checks.clone(),
                root_exclude: self.root_exclude.clone(),
                root_require: self.root_require.clone(),
            };
            if h.tx.send(HelperMsg::Search(Box::new(job))).is_ok() {
                launched += 1;
            }
        }
        drop(done);
        let root_count = roots.len();
        let main = self.iterate(root, roots, roots_complete, max_depth, start, plan, info, &counters, resumed_depth, resume);
        helper_stop.store(true, Ordering::Relaxed);
        let mut results = vec![main];
        let grace = Instant::now() + Duration::from_millis(HELPER_GRACE_MS);
        while results.len() <= launched {
            match results_rx.recv_timeout(grace.saturating_duration_since(Instant::now())) {
                Ok(r) => results.push(r),
                Err(_) => break,
            }
        }
        // The helpers' lines were built in memory they may just have grown.
        crate::misc::shared_memory::sync();
        // Counted as published, including helpers whose results came too late.
        self.helper_nodes = counters.iter().map(|c| c.0.load(Ordering::Relaxed)).sum();
        self.helper_results = results.len() - 1;
        let chosen = &results[select_best_thread(&results)];
        if chosen.thread_id != 0 && chosen.completed_depth > 0 {
            // The vote went to a helper: its depth and line (lines) are the ones reported last.
            let nodes = self.nodes + self.helper_nodes;
            let elapsed = start.elapsed().as_secs_f64();
            if self.multipv > 1 {
                // Its best line first, then its other lines of the last depth it completed.
                let rest = chosen.lines.iter().filter(|l| l.1.first() != Some(&chosen.best));
                let lines = std::iter::once((chosen.score, chosen.pv.clone())).chain(rest.cloned()).take(self.multipv);
                for (k, (score, pv)) in lines.enumerate() {
                    info(self.info_text(root, chosen.completed_depth, k + 1, score, &pv, nodes, elapsed, root_count));
                }
            } else {
                let line = self.info_text(root, chosen.completed_depth, 0, chosen.score, &chosen.pv, nodes, elapsed, root_count);
                info(line);
            }
        }
        self.last_score = chosen.score;
        self.last_proven = chosen.proven;
        Some(Action::from_seq(&chosen.best, root))
    }

    /// Iterative deepening over `roots` (best first). The main thread (`thread_id` 0) keeps
    /// time and reports each depth through `info`; helpers search until stopped.
    #[allow(clippy::too_many_arguments)]
    fn iterate(
        &mut self,
        root: &State,
        mut roots: Vec<(i32, MoveSeq)>,
        mut roots_complete: bool,
        max_depth: i32,
        start: Instant,
        plan: Option<&TimePlan>,
        info: &mut dyn FnMut(String),
        helper_nodes: &[NodeCounter],
        resumed_depth: i32,
        resume: Option<&SearchResume>,
    ) -> ThreadResult {
        let main = self.thread_id == 0;
        let (lmin, lmax) = root.get_lines_range();
        self.lines_at[0] = lmax - lmin;
        let mut work = root.clone();
        work.enable_undo();
        let mut best: MoveSeq = resume.map_or_else(|| roots[0].1.clone(), |r| r.best.clone());
        let mut best_score: i32 = resume.map_or(0, |r| r.score);
        // `best_score` is a proven mate (see `proven`): only then is it reported as a mate.
        let mut best_proven = resume.is_some_and(|r| r.proven);
        // The line of `best`, from the PV table of the depth that chose it.
        let mut best_pv: Vec<MoveSeq> = resume.map_or_else(|| vec![best.clone()], |r| r.pv.clone());
        // Only the main thread carries the resumed search's result; a helper of a resumed
        // search starts past the resumed depth too, but has finished (and votes with) only
        // the depths it searches itself.
        let mut completed_depth = if resume.is_some() { resumed_depth } else { 0 };
        // MultiPV (`multipv_pass`): the lines of the last completed depth, best first. A plain
        // search (`MultiPV` 1) never touches them.
        let multi = self.multipv > 1;
        let mut lines: Vec<PvLine> = resume.map_or_else(Vec::new, |r| r.lines.clone());
        // Clock stability: decaying count of best-action changes and running average score.
        let mut changes = 0.0f64;
        let mut avg_score: Option<i32> = self.prev_move_score.filter(|v| v.abs() < MATE - 1000);
        // In check now and at the previous move: a check sequence is under way (most losses end
        // in one), worth more time.
        let root_check = main && self.in_check(root);
        let check_streak = root_check && self.prev_root_check;
        if main {
            self.prev_root_check = root_check;
        }
        // The optional-board root actions and the ones with wasted moves were added: the root was losing to a mate.
        let mut lost_widened = false;
        let first = (resumed_depth + 1).min(max_depth).max(1);
        // The optional-board root actions were added (see below).
        let mut root_widened = false;
        let mut base_depth = first;
        while base_depth <= max_depth {
            let mut depth = base_depth;
            self.shared_depth = if self.smp && !multi { depth } else { i32::MAX };
            let prev_best = best.clone();
            // Aspiration window around the last completed depth's score (see ASP_WINDOW).
            let prev_score = best_score;
            let aspire = depth >= ASP_MIN_DEPTH && completed_depth > 0 && prev_score.abs() < MATE - 1000;
            let mut window = ASP_WINDOW;
            let (mut lo, mut hi) = if aspire { (prev_score - window, prev_score + window) } else { (-INF, INF) };
            let mut tries = 0;
            // The action and line of the last fail high: kept if the re-search is interrupted
            // before it has a best of its own.
            let mut fail_high: Option<(MoveSeq, Vec<MoveSeq>)> = None;
            let mut iter_best: Option<(i32, MoveSeq, bool)>;
            let mut iter_pv: Vec<MoveSeq>;
            let mut all_proven;
            let mut scores: Vec<i32>;
            let mut depth_lines: Vec<PvLine> = Vec::new();
            // Share of the iteration's nodes the chosen action took (see the clock below).
            let mut effort = 0.0f64;
            if multi {
                let pass = self.multipv_pass(&mut work, &roots, depth, lo, hi, roots_complete, &lines);
                // Its scores are exact: no fail high is a bound to keep.
                hi = INF;
                iter_best = pass.best;
                iter_pv = pass.best_pv;
                all_proven = pass.all_proven;
                scores = pass.scores;
                depth_lines = pass.lines;
            } else {
                loop {
                    let mut alpha = lo;
                    let beta = hi;
                    iter_best = None;
                    iter_pv = Vec::new();
                    all_proven = roots_complete;
                    scores = Vec::with_capacity(roots.len());
                    let mut top = -INF;
                    // The checks searched so far (see `check_part`): the same check again with
                    // other moves on the other boards is reduced as a quiet action is, as at
                    // interior nodes (at many timelines most late root actions are such variants).
                    let mut checks_seen: Vec<&[FullMove]> = Vec::new();
                    let root_checks = self.root_checks.clone();
                    let (iter_nodes0, mut best_nodes) = (self.nodes, 0u64);
                    let root_key = work.hash();
                    let mut fresh = roots.len();
                    let mut queue: std::collections::VecDeque<usize> = (0..roots.len()).collect();
                    while let Some(k) = queue.pop_front() {
                        let act = &roots[k].1;
                        let bkey = if k > 0 && self.smp { busy_key(root_key, act, depth) } else { 0 };
                        if fresh > 0 {
                            fresh -= 1;
                            if bkey != 0 && !queue.is_empty() && self.tt.is_busy(bkey) {
                                queue.push_back(k);
                                continue;
                            }
                        }
                        if bkey != 0 && let Some(v) = self.tt.fail_low(bkey, depth, self.thread_id) && v <= alpha {
                            if scores.len() <= k {
                                scores.resize(k + 1, -INF);
                            }
                            scores[k] = v;
                            all_proven = false;
                            top = top.max(v);
                            continue;
                        }
                        let act_nodes0 = self.nodes;
                        self.prev_keys[0] = action_key(&work, act);
                        self.prior_quiet[0].clear();
                        let mark = Self::make(&mut work, act);
                        let child_depth = self.root_child_depth(&work, act, depth);
                        // A late action that beat the best at full depth with a null window.
                        let mut nw_high = false;
                        if bkey != 0 {
                            self.tt.set_busy(bkey, true);
                        }
                        let v = if k == 0 {
                            -self.negamax(&mut work, child_depth - 1, 1, -beta, -alpha, true)
                        } else {
                            // Late root actions are reduced, never pruned.
                            let child_check = if depth >= 2 && k >= ROOT_LMR_MIN_INDEX { Some(self.in_check(&work)) } else { None };
                            // Where the formula alone reaches the whole depth (very late actions
                            // at many-board roots: index 76+ at depth 2, 235+ at depth 3), the
                            // child is a quiescence search (re-searched at full depth if it
                            // beats alpha).
                            let base = lmr(depth, k) - 1;
                            let variant = child_check == Some(true) && root_checks.get(act).is_some_and(|p| {
                                let seen = checks_seen.contains(&p.as_slice());
                                if !seen {
                                    checks_seen.push(p);
                                }
                                seen
                            });
                            let r = if child_check == Some(false) { base.clamp(0, if base >= depth - 1 { depth - 1 } else { depth - 2 }) } else if variant { base.clamp(0, (depth - 2).max(0)) } else { 0 };
                            self.known_check = child_check;
                            let mut v = -self.negamax(&mut work, child_depth - 1 - r, 1, -alpha - 1, -alpha, false);
                            if !self.aborted && v > alpha && r > 0 {
                                self.known_check = child_check;
                                v = -self.negamax(&mut work, child_depth - 1, 1, -alpha - 1, -alpha, false);
                            }
                            if !self.aborted && v > alpha {
                                nw_high = true;
                                self.known_check = child_check;
                                v = -self.negamax(&mut work, child_depth - 1, 1, -beta, -alpha, true);
                            }
                            v
                        };
                        if bkey != 0 {
                            self.tt.set_busy(bkey, false);
                            if !self.aborted && v <= alpha && v.abs() < MATE - 1000 {
                                self.tt.store_fail_low(bkey, depth, v, self.thread_id);
                            }
                        }
                        work.unmake(mark);
                        if self.aborted {
                            // Its full-window search ran out of time: it still beat the best at
                            // this depth, with the best's score as its bound.
                            if nw_high {
                                iter_best = Some((alpha, act.clone(), false));
                                iter_pv = vec![act.clone()];
                            }
                            break;
                        }
                        if scores.len() <= k {
                            scores.resize(k + 1, -INF);
                        }
                        scores[k] = v;
                        all_proven &= self.proven;
                        top = top.max(v);
                        if v > alpha {
                            alpha = v;
                            best_nodes = self.nodes - act_nodes0;
                            iter_best = Some((v, act.clone(), self.proven));
                            iter_pv = self.root_pv(act);
                            if main && k > 0 && start.elapsed().as_millis() >= BOUND_INFO_MS {
                                let nodes = self.nodes + helper_nodes.iter().map(|c| c.0.load(Ordering::Relaxed)).sum::<u64>();
                                let line = self.info_text(root, depth, 0, v, &iter_pv, nodes, start.elapsed().as_secs_f64(), roots.len());
                                info(with_bound(&line, "lowerbound"));
                            }
                            if v >= beta {
                                break; // Fail high.
                            }
                        }
                    }
                    effort = best_nodes as f64 / (self.nodes - iter_nodes0).max(1) as f64;
                    tries += 1;
                    if self.aborted || (lo == -INF && hi == INF) {
                        break;
                    }
                    if top <= lo {
                        window *= ASP_FAIL_MULT;
                        lo = (prev_score - window).max(-INF);
                        // Nothing reached the last depth's score: an earlier fail high is stale.
                        fail_high = None;
                    } else if top >= hi {
                        window *= ASP_FAIL_MULT;
                        hi = (prev_score + window).min(INF);
                        // The action that failed high is searched first again.
                        let (_, act, _) = iter_best.take().expect("a fail high has a best action");
                        if let Some(i) = roots.iter().position(|r| r.1 == act) {
                            roots[..=i].rotate_right(1);
                        }
                        fail_high = Some((act, std::mem::take(&mut iter_pv)));
                    } else {
                        break;
                    }
                    if window > ASP_MAX_WINDOW || tries >= ASP_MAX_TRIES {
                        (lo, hi) = (-INF, INF);
                    }
                }
            }
            self.shared_depth = i32::MAX;
            if std::mem::take(&mut self.overtaken) {
                // Another thread finished this depth (or a later one): on from its result.
                self.aborted = false;
                let done = self.tt.done.lock().expect("no thread panics holding it");
                let d = done.clone().expect("`done_depth` was set");
                depth = self.tt.done_depth.load(Ordering::Relaxed);
                drop(done);
                base_depth = depth;
                (roots, scores, roots_complete, root_widened, lost_widened) = (d.roots, d.scores, d.roots_complete, d.root_widened, d.lost_widened);
                all_proven = d.best.2;
                effort = d.effort;
                (iter_best, iter_pv, fail_high) = (Some(d.best), d.pv, None);
            }
            // Every root action searched loses to a mate, or the best wins only by a mate in 3
            // or more: the actions on boards the side to move need not play are added (once,
            // searched early) and the depth is searched again (they may mate sooner or save).
            let losing = iter_best.as_ref().is_some_and(|b| b.0 < -MATE + 1000);
            if !self.aborted && (!root_widened || (losing && !lost_widened)) && iter_best.as_ref().is_some_and(|b| b.0 < -MATE + 1000 || (b.0 > MATE - 1000 && b.0 <= MATE - 5)) {
                root_widened = true;
                lost_widened |= losing;
                let (extra, complete) = self.root_widen(root, &roots, losing);
                roots_complete |= complete;
                if !extra.is_empty() {
                    // Preserve the winning candidate ahead of the optional actions.
                    // On a losing mate, keep searching the new defenses first.
                    let mut at = 0;
                    if let Some((score, act, _)) = iter_best.as_ref()
                        && *score > MATE - 1000
                        && let Some(i) = roots.iter().position(|r| &r.1 == act)
                    {
                        roots[..=i].rotate_right(1);
                        at = 1;
                    }
                    roots.splice(at..at, extra);
                    continue;
                }
            }
            base_depth += 1;
            if self.aborted {
                // An interrupted try's fail high is only a bound.
                if iter_best.as_ref().is_some_and(|b| b.0 >= hi) {
                    let (_, act, _) = iter_best.take().expect("checked");
                    fail_high = Some((act, std::mem::take(&mut iter_pv)));
                }
                // With no best of its own, the interrupted re-search keeps the action that failed
                // high; its score (a bound) is not taken: the last completed depth's stands.
                if let Some((act, pv)) = fail_high.take().filter(|_| iter_best.is_none()) {
                    if best_pv.first() != Some(&act) {
                        best_pv = pv;
                    }
                    best = act;
                }
            }
            // A partial iteration replaces the best, except: an earlier mate survives a worse or
            // interrupted depth (unless unproven and refuted here), an interrupted loss is not
            // trusted, and a proven loss is final.
            let refuted = !best_proven && roots.first().is_some_and(|r| r.1 == best) && scores.first().is_some_and(|&v| v <= MATE - 1000);
            let mut kept = false;
            if let Some((v, act, proven)) = iter_best {
                let mate_kept = best_score > MATE - 1000 && v < best_score && !refuted;
                let loss_kept = best_score < -(MATE - 1000) && v >= -(MATE - 1000) && best_proven;
                kept = depth > 1 && (mate_kept || loss_kept || (self.aborted && v < -(MATE - 1000)));
                if !kept {
                    // An interrupted depth's line for the same action stops where the search
                    // did: the last depth's longer one stands.
                    if !(self.aborted && iter_pv.len() < best_pv.len() && best_pv.first() == Some(&act)) {
                        best_pv = std::mem::take(&mut iter_pv);
                    }
                    best = act;
                    best_score = v;
                    best_proven = mate_proven(v, proven, all_proven && !self.aborted);
                }
            }
            let elapsed = start.elapsed().as_secs_f64();
            if !self.aborted {
                completed_depth = depth;
                // Reorder roots: best first, rest by this iteration's scores.
                let mut idx: Vec<usize> = (0..roots.len()).collect();
                idx.sort_by(|&a, &b| scores.get(b).copied().unwrap_or(-INF).cmp(&scores.get(a).copied().unwrap_or(-INF)));
                roots = idx.into_iter().map(|i| roots[i].clone()).collect();
                if kept {
                    // The kept mate is searched first at the next depth.
                    if let Some(i) = roots.iter().position(|r| r.1 == best) {
                        roots[..=i].rotate_right(1);
                    }
                }
                // A kept mate keeps the lines it was found with (as in Apeiron).
                if multi && !kept {
                    lines = depth_lines;
                }
                if self.smp && !multi {
                    let mut done = self.tt.done.lock().expect("no thread panics holding it");
                    if self.tt.done_depth.load(Ordering::Relaxed) < depth {
                        scores.resize(roots.len(), -INF);
                        scores.sort_unstable_by(|a, b| b.cmp(a));
                        *done = Some(FinishedDepth {
                            roots: roots.clone(),
                            scores: scores.clone(),
                            roots_complete,
                            root_widened,
                            lost_widened,
                            best: (best_score, best.clone(), best_proven),
                            pv: best_pv.clone(),
                            effort,
                        });
                        self.tt.done_depth.store(depth, Ordering::Relaxed);
                    }
                }
            }
            if !self.aborted && main {
                let nodes = self.nodes + helper_nodes.iter().map(|c| c.0.load(Ordering::Relaxed)).sum::<u64>();
                if multi {
                    for (k, (score, pv)) in lines.iter().enumerate() {
                        info(self.info_text(root, depth, k + 1, *score, pv, nodes, elapsed, roots.len()));
                    }
                } else {
                    info(self.info_text(root, depth, 0, best_score, &best_pv, nodes, elapsed, roots.len()));
                }
            }
            if self.aborted {
                break;
            }
            // Delay clocks: a depth is started on the free time alone (see `TimePlan::free`).
            let free = plan.map_or(0, |p| p.free);
            let mut on_free = false;
            if let Some(p) = plan.filter(|p| p.clock) {
                changes = changes / 2.0 + if depth > 1 && best != prev_best { 1.0 } else { 0.0 };
                let falling = avg_score.map_or(1.0, |a| (1.0 + (a - best_score) as f64 / (150.0 * 48.0)).clamp(0.75, 1.6));
                avg_score = Some(avg_score.map_or(best_score, |a| (a + best_score) / 2));
                if main {
                    self.prev_move_score = Some(best_score);
                }
                let instability = (0.8 + 0.9 * changes).min(2.0);
                // Most root actions lose to a mate while the best still holds: a narrow escape
                // (sudden mates come from such positions), worth more time.
                let mated = scores.iter().filter(|&&v| v < -(MATE - 1000)).count();
                let narrow = scores.len() >= 4 && best_score > -(MATE - 1000) && 2 * mated >= scores.len();
                let instability = if narrow { instability * NARROW_TIME } else { instability };
                let instability = if check_streak { instability * CHECK_STREAK_TIME } else { instability };
                // The best action branches (travels to a board that is not its timeline's
                // playable end, or to one an earlier move of the action left): a new timeline
                // changes the present and every board's threats, a volatile choice that is hard
                // to take back, worth more time while it stays best.
                let player = root.get_present().1;
                let branches = best.iter().enumerate().any(|(i, m)| {
                    root.get_timeline_end(m.to.l()) != (m.to.t(), player) || best[..i].iter().any(|p| p.from.l() == m.to.l())
                });
                let instability = if branches { instability * BRANCH_TIME } else { instability };
                // The next depth costs about as much as all before it together: none is
                // started past 0.65 of the target.
                // One action taking nearly all the nodes of a stable search is settled.
                let settled = if effort > ROOT_EFFORT_HIGH && changes < 0.5 { ROOT_EFFORT_SCALE } else { 1.0 };
                if elapsed * 1000.0 > p.target(falling, instability) * 0.65 * settled {
                    if elapsed * 1000.0 >= p.free as f64 {
                        break;
                    }
                    on_free = true;
                }
            }
            // Keep searching after a mate (pruning can report false or long mates) until the
            // mate is well inside the searched depth (with MultiPV: every line's). (Helpers
            // search on until stopped.)
            let mate_done = if multi {
                !lines.is_empty() && lines.iter().all(|l| l.0.abs() > MATE - 1000 && depth >= 2 * (MATE - l.0.abs()) + 2)
            } else {
                // A mate against us that the search has not proven may be one pruning made: on
                // the clock, the move keeps its time (an escape may turn up deeper).
                let clock = plan.is_some_and(|p| p.clock);
                best_score.abs() > MATE - 1000 && depth >= 2 * (MATE - best_score.abs()) + 2 && (best_score > 0 || best_proven || !clock)
            };
            if main && mate_done {
                break;
            }
            if let Some(d) = self.deadline {
                // Do not start an iteration that cannot finish.
                let spent = start.elapsed();
                let left = d.saturating_duration_since(Instant::now());
                if left < spent {
                    if spent.as_millis() as u64 >= free {
                        break;
                    }
                    on_free = true;
                }
            }
            if on_free {
                // A delay clock's free time is left: search on, but only until it runs out.
                let soft = start + Duration::from_millis(free);
                self.deadline = Some(self.deadline.map_or(soft, |d| d.min(soft)));
            }
        }
        if main && completed_depth > 0 {
            self.resume = Some(SearchResume {
                hash: root.hash(),
                roots,
                roots_complete,
                completed_depth,
                best: best.clone(),
                score: best_score,
                proven: best_proven,
                pv: best_pv.clone(),
                multipv: self.multipv,
                lines: lines.clone(),
            });
        }
        let pv_len = best_pv.len();
        ThreadResult { best, score: best_score, proven: best_proven, completed_depth, pv: best_pv, pv_len, nodes: self.nodes, thread_id: self.thread_id, lines }
    }

    /// One depth of MultiPV root search: the first action uses the window `lo..hi`, the next
    /// get an aspiration window around their score in the last depth's lines `prev` (a full one
    /// without) until `MultiPV` are exact, then each is scouted at the `MultiPV`-th best score
    /// and, if it beats it, searched exactly with a window above that score around the scout's.
    #[allow(clippy::too_many_arguments)]
    fn multipv_pass(&mut self, work: &mut State, roots: &[(i32, MoveSeq)], depth: i32, lo: i32, hi: i32, roots_complete: bool, prev: &[PvLine]) -> MultiPass {
        let want = self.multipv;
        let mut pass = MultiPass { best: None, best_pv: Vec::new(), all_proven: roots_complete, scores: Vec::with_capacity(roots.len()), lines: Vec::new() };
        // The best exact scores so far, best first, at most `want` of them.
        let mut top: Vec<i32> = Vec::with_capacity(want + 1);
        for (k, (_, act)) in roots.iter().enumerate() {
            let bar = if top.len() >= want { top[want - 1] } else { -INF };
            self.prev_keys[0] = action_key(work, act);
            self.prior_quiet[0].clear();
            let mark = Self::make(work, act);
            let child_depth = self.root_child_depth(&work, act, depth);
            let mut exact = true;
            let v = if k == 0 {
                let mut v = -self.negamax(work, child_depth - 1, 1, -hi, -lo, true);
                if !self.aborted && (v <= lo || v >= hi) && (lo > -INF || hi < INF) {
                    v = -self.negamax(work, child_depth - 1, 1, -INF, INF, true);
                }
                v
            } else if bar == -INF {
                let last = prev.iter().find(|l| l.1.first() == Some(act)).map(|l| l.0);
                match last {
                    Some(c) if depth >= ASP_MIN_DEPTH => self.root_aspirated(work, child_depth, c, -INF, None),
                    _ => -self.negamax(work, child_depth - 1, 1, -INF, INF, true),
                }
            } else {
                let child_check = if depth >= 3 && k >= ROOT_LMR_MIN_INDEX { Some(self.in_check(work)) } else { None };
                let r = if child_check == Some(false) { (lmr(depth, k) - 1).clamp(0, depth - 2) } else { 0 };
                self.known_check = child_check;
                let mut v = -self.negamax(work, child_depth - 1 - r, 1, -bar - 1, -bar, false);
                if !self.aborted && v > bar && r > 0 {
                    self.known_check = child_check;
                    v = -self.negamax(work, child_depth - 1, 1, -bar - 1, -bar, false);
                }
                if !self.aborted && v > bar {
                    v = self.root_aspirated(work, child_depth, v, bar, child_check);
                }
                exact = v > bar;
                if exact { v } else { v.min(bar - 1) }
            };
            work.unmake(mark);
            if self.aborted {
                break;
            }
            pass.scores.push(v);
            pass.all_proven &= self.proven;
            if exact {
                let pv = self.root_pv(act);
                if pass.best.as_ref().is_none_or(|b| v > b.0) {
                    pass.best = Some((v, act.clone(), self.proven));
                    pass.best_pv.clone_from(&pv);
                }
                let i = top.partition_point(|&t| t >= v);
                top.insert(i, v);
                top.truncate(want);
                pass.lines.push((v, pv));
            }
        }
        // Best first (a stable sort: on equal scores, the earlier action, as `best`).
        pass.lines.sort_by(|a, b| b.0.cmp(&a.0));
        pass.lines.truncate(want);
        pass
    }

    /// The exact score of the root child `work` (searched to `child_depth`), above `floor`: an
    /// aspiration window around `center` (never below `floor`), widened on each failure as
    /// the root's own. A score at or below `floor` is only a bound.
    fn root_aspirated(&mut self, work: &mut State, child_depth: i32, center: i32, floor: i32, child_check: Option<bool>) -> i32 {
        let mut w = ASP_WINDOW;
        let open = center.abs() >= MATE - 1000;
        let (mut a, mut b) = if open { (floor, INF) } else { ((center - w).max(floor), (center + w).min(INF)) };
        loop {
            self.known_check = child_check;
            let v = -self.negamax(work, child_depth - 1, 1, -b, -a, true);
            if self.aborted {
                return v;
            }
            if v <= a && a > floor {
                w *= ASP_FAIL_MULT;
                a = if w >= MATE { floor } else { (center - w).max(floor) };
            } else if v >= b && b < INF {
                w *= ASP_FAIL_MULT;
                b = if w >= MATE { INF } else { (center + w).min(INF) };
            } else {
                return v;
            }
        }
    }

    /// The score of the action the last `find_best_move` returned (internal units, from the
    /// side to move's view; mates as `MATE - plies`, proven or not).
    pub fn last_score(&self) -> i32 {
        self.last_score
    }

    /// Whether `last_score`, a mate score, is a proven mate (a forced mate within its distance
    /// for a mating score, every legal action searched for a mated one).
    pub fn last_proven(&self) -> bool {
        self.last_proven
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::state::MateType;

    /// A thread's result; mate scores proven.
    fn result(from: u32, score: i32, depth: i32, thread_id: usize) -> ThreadResult {
        let m = FullMove { from: crate::core::vec4::Vec4(from), to: crate::core::vec4::Vec4(from + 1) };
        ThreadResult { best: MoveSeq::from(&[m][..]), score, proven: true, completed_depth: depth, pv: Vec::new(), pv_len: 5, nodes: 0, thread_id, lines: Vec::new() }
    }

    fn unproven(mut r: ThreadResult) -> ThreadResult {
        r.proven = false;
        r
    }

    #[test]
    fn thread_vote_prefers_proven_mates() {
        let win = MATE - 20;
        // A proven mate is not given up for a faster mate that is not proven ...
        assert_eq!(select_best_thread(&[result(1, win, 10, 0), unproven(result(2, win + 6, 10, 1))]), 0);
        // ... and wins outright over one, even outvoted.
        let r = [unproven(result(1, win + 6, 10, 0)), unproven(result(1, win + 6, 10, 1)), result(2, win, 10, 2)];
        assert_eq!(select_best_thread(&r), 2);
    }

    #[test]
    fn thread_vote_matches_stockfish() {
        let (win, loss, long_loss) = (MATE - 20, -MATE + 20, -MATE + 60);
        // A losing best yields to a normal thread; a normal best never to a proven loss.
        assert_eq!(select_best_thread(&[result(1, loss, 10, 0), result(2, 50, 10, 1)]), 1);
        assert_eq!(select_best_thread(&[result(1, 50, 10, 0), result(2, loss, 10, 1)]), 0);
        // Between losses the longest resistance, between wins the fastest mate.
        assert_eq!(select_best_thread(&[result(1, loss, 10, 0), result(2, long_loss, 10, 1)]), 1);
        assert_eq!(select_best_thread(&[result(1, win, 10, 0), result(2, win + 5, 10, 1)]), 1);
        // Votes pool by action: two threads agreeing outvote a slightly better lone one.
        assert_eq!(select_best_thread(&[result(1, 60, 10, 0), result(2, 50, 10, 1), result(2, 50, 10, 2)]), 1);
        // Three threads that agree against a more hopeful one.
        assert_eq!(select_best_thread(&[result(1, 500, 10, 0), result(2, 0, 10, 1), result(2, 10, 10, 2), result(2, 20, 10, 3)]), 3);
        // A deeper thread outvotes a shallower one at equal score.
        assert_eq!(select_best_thread(&[result(1, 50, 8, 0), result(2, 50, 10, 1)]), 1);
        // A thread that finished no iteration has no vote.
        assert_eq!(select_best_thread(&[result(1, 0, 3, 0), result(2, 900, 0, 1)]), 0);
        assert_eq!(select_best_thread(&[result(1, 0, 0, 0), result(2, 10, 2, 1)]), 1);
    }

    fn start_with_moves(moves: &str) -> State {
        let mut s = crate::core::variants::startpos();
        crate::core::variants::apply_uci_moves(&mut s, moves).unwrap();
        s
    }

    #[test]
    fn smp_search_returns_legal_actions_and_stops() {
        let mut e = AlphaBeta::new();
        assert!(e.set_option("Threads", &OptionValue::Int(4)));
        e.set_option("Hash", &OptionValue::Int(16));
        let stop = AtomicBool::new(false);
        for (moves, ms) in [("", 150), ("(0T1)e2e4 submit", 150), ("(0T1)e2e4 submit (0T1)e7e5 submit (0T2)g1f3 submit", 300)] {
            let s = start_with_moves(moves);
            let t = Instant::now();
            let mut last = String::new();
            let a = e.find_best_move(&s, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| last = m).expect("an action");
            assert!(t.elapsed() < Duration::from_millis(ms + 1000), "search overran its time");
            let mut c = s.clone();
            c.enable_undo();
            let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
            assert!(AlphaBeta::make_checked(&mut c, &seq).is_some(), "illegal action {:?}", seq);
            assert!(last.starts_with("depth"), "no report: {}", last);
        }
        // Stopped from outside, a search without limits returns promptly.
        let s = start_with_moves("(0T1)e2e4 submit (0T1)e7e5 submit");
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            st.store(true, Ordering::SeqCst);
        });
        let t = Instant::now();
        assert!(e.find_best_move(&s, &Limits::default(), &stop, &mut |_| {}).is_some());
        assert!(t.elapsed() < Duration::from_millis(200 + 300), "stop took {:?}", t.elapsed());
        stopper.join().unwrap();
        // The search right after (a reply after pondering) has every helper again.
        let free = AtomicBool::new(false);
        e.find_best_move(&s, &Limits { movetime: Some(100), ..Default::default() }, &free, &mut |_| {});
        assert!(e.helper_nodes > 0, "the helpers sat the search out: {} {} {}", e.nodes, e.helper_nodes, e.helper_results);
        // Back to one thread: the helpers are dropped.
        e.set_option("Threads", &OptionValue::Int(1));
        assert!(e.helpers.is_empty());
    }

    /// The field after `key` in an info line, and the first action of its line.
    fn info_field<'a>(line: &'a str, key: &str) -> &'a str {
        let at = line.find(&format!(" {} ", key)).map(|i| i + key.len() + 2).unwrap_or_else(|| panic!("no {} in {}", key, line));
        let rest = &line[at..];
        let end = match key {
            "score" => rest.find(" nodes").unwrap(),
            "pv" => rest.find(" submit").unwrap(),
            _ => rest.find(' ').unwrap_or(rest.len()),
        };
        &rest[..end]
    }

    /// Knight shuffle Nc3 Nc6 Nb1 Nb8 from the start: the keys of the positions after each of
    /// `actions` actions (the start included), and the state after the last.
    fn knight_shuffle(actions: usize) -> (State, Vec<u64>) {
        let mut s = crate::core::variants::startpos();
        let mut keys = vec![s.repetition_key()];
        for a in 0..actions {
            let t = a / 2 + 1;
            let mv = ["b1c3", "b8c6", "c3b1", "c6b8"][a % 4];
            crate::core::variants::apply_uci_moves(&mut s, &format!("(0T{t}){mv} submit")).expect("shuffle");
            keys.push(s.repetition_key());
        }
        (s, keys)
    }

    /// The search draws the seventh round of a loop (`docs/repetition_rule.md`), counting the
    /// game's history, and with no loop in the history it searches exactly as without one.
    #[test]
    fn seventh_round_of_a_loop_is_a_draw() {
        // Six rounds less one action: the start position has come round six times.
        let (s, keys) = knight_shuffle(23);
        let newest_first: Vec<u64> = keys.iter().rev().copied().collect();
        assert_eq!(AlphaBeta::loops(&keys), crate::web::tree::loops_of(&newest_first));
        let (mut seventh, all) = knight_shuffle(24);
        assert_eq!(AlphaBeta::loops(&all), crate::web::tree::REPETITION_DRAW);
        let mut e = AlphaBeta::new();
        e.set_option("Hash", &OptionValue::Int(1));
        e.set_game_history(&keys);
        assert!(!e.rep.is_empty(), "a game six rounds into a loop is watched");
        // Black's Nb8 makes the seventh: a draw, whatever the evaluation says.
        assert!(e.negamax(&mut seventh, 3, 1, -INF, INF, true).abs() <= 1, "a draw (value_draw)");
        assert_eq!(e.rep, keys, "the search path is left as it was");
        // A history with no loop is not watched, and the search is unchanged.
        let (s2, keys2) = knight_shuffle(2);
        e.set_game_history(&keys2);
        assert!(e.rep.is_empty());
        let stop = AtomicBool::new(false);
        let limits = Limits { depth: Some(4), ..Default::default() };
        let (mut a, mut b) = (AlphaBeta::new(), AlphaBeta::new());
        a.set_option("Hash", &OptionValue::Int(1));
        b.set_option("Hash", &OptionValue::Int(1));
        b.set_game_history(&keys2);
        let ra = a.find_best_move(&s2, &limits, &stop, &mut |_| {}).map(|x| crate::web::tree::action_lan(&s2, &x));
        let rb = b.find_best_move(&s2, &limits, &stop, &mut |_| {}).map(|x| crate::web::tree::action_lan(&s2, &x));
        assert_eq!((ra, a.nodes, a.last_score), (rb, b.nodes, b.last_score));
        let _ = s;
    }

    #[test]
    fn skill_levels_return_legal_actions_and_restore_options() {
        let s = crate::core::variants::startpos();
        let stop = AtomicBool::new(false);
        let mut e = AlphaBeta::new();
        e.set_option("Hash", &OptionValue::Int(1));
        for level in 1..=8 {
            assert!(e.set_option("Skill Level", &OptionValue::Int(level)));
            let a = e.find_best_move(&s, &Limits { depth: Some(1), movetime: Some(100), ..Default::default() }, &stop, &mut |_| {}).unwrap();
            let mut state = s.clone();
            let lan = crate::web::tree::action_lan(&s, &a);
            assert!(crate::core::variants::apply_uci_moves(&mut state, &lan).is_ok(), "level {level}");
            assert_eq!((e.multipv, e.threads, e.own_book), (1, 1, false));
        }
    }

    /// MultiPV 3 reports three distinct lines per depth, best first, matching the plain search's
    /// score for its action; a plain search tags no line.
    #[test]
    fn multipv_reports_distinct_sorted_lines() {
        let s = start_with_moves("(0T1)e2e4 submit (0T1)e7e5 submit");
        let stop = AtomicBool::new(false);
        let depth = 4;
        let limits = Limits { depth: Some(depth), ..Default::default() };
        let mut plain = Vec::new();
        let mut e = AlphaBeta::new();
        e.set_option("Hash", &OptionValue::Int(16));
        e.find_best_move(&s, &limits, &stop, &mut |m| plain.push(m)).expect("an action");
        assert!(plain.iter().all(|l| !l.contains("multipv")));
        let plain_last = plain.last().unwrap().clone();

        let mut out = Vec::new();
        let mut e = AlphaBeta::new();
        e.set_option("Hash", &OptionValue::Int(16));
        assert!(e.set_option("MultiPV", &OptionValue::Int(3)));
        e.find_best_move(&s, &limits, &stop, &mut |m| out.push(m)).expect("an action");
        for d in 1..=depth {
            let lines: Vec<&String> = out.iter().filter(|l| l.starts_with(&format!("depth {} ", d))).collect();
            assert_eq!(lines.len(), 3, "depth {}: {:?}", d, lines);
            let tags: Vec<&str> = lines.iter().map(|l| info_field(l, "multipv")).collect();
            assert_eq!(tags, ["1", "2", "3"]);
            let acts: Vec<&str> = lines.iter().map(|l| info_field(l, "pv")).collect();
            assert!(acts[0] != acts[1] && acts[1] != acts[2] && acts[0] != acts[2], "{:?}", acts);
            let cps: Vec<i64> = lines.iter().map(|l| info_field(l, "cp").parse().unwrap()).collect();
            assert!(cps[0] >= cps[1] && cps[1] >= cps[2], "{:?}", cps);
        }
        let last: Vec<&String> = out.iter().filter(|l| l.starts_with(&format!("depth {} ", depth))).collect();
        let same = last.iter().find(|l| info_field(l, "pv") == info_field(&plain_last, "pv")).expect("the plain search's action is a line");
        // (Pruning makes a score depend a little on the window it was searched in, so the two
        // modes agree only to within a few centipawns.)
        let cp = |l: &str| info_field(l, "cp").parse::<i64>().unwrap();
        assert!((cp(same) - cp(&plain_last)).abs() <= 40, "{}\n{}", same, plain_last);
    }

    /// Mate in one by (0T10)Bf1>>(0T4)f7: the bishop travels back from a board ahead of the
    /// present, which the root's actions leave out (tactics suite, T0 1.e3 Ng4 line).
    #[test]
    fn mate_in_one_by_travel_from_a_future_board() {
        let s = crate::core::perft::parse_g_line(
            "G 1 size 8x8 odd fen [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:0:b] \
             [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:1:w] moves (0T1)e2e3 submit \
             (0T1)g8f6 submit (0T2)g1f3 submit (0T2)f6g4 submit (0T3)f3g5 submit (0T3)f7f5 submit (0T4)d1g4 submit \
             (0T4)f5g4 submit (0T5)g5f7 submit (0T5)e7e6 submit (0T6)f7d8 submit (0T6)e8d8 submit (0T7)a2a3 submit \
             (0T7)b8a6 submit (0T8)f2f4 submit (0T8)a6c5 submit (0T9)g2g3 submit (0T9)f8(0T3)f2 submit \
             (-1T4)e1(0T5)d1 submit (-1T4)e7e6 submit",
        )
        .unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let a = e.find_best_move(&s, &Limits { depth: Some(3), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert_eq!(e.last_score(), MATE - 1);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    /// Mate in one by a travel from a board ahead of the present onto a board at the present
    /// ((0T6)Qb2>>(0T3)e5, Knights vs. Bishops): it branches a timeline and activates another
    /// line, whose board must be played with it (reported by a user).
    #[test]
    fn mate_in_one_by_travel_onto_the_present() {
        let s = crate::core::perft::parse_g_line("G 1 size 6x6 odd fen [r*bqk*br*/p*p*p*p*p*p*/6/6/P*P*P*P*P*P*/R*NQK*NR*:0:1:w] moves (0T1)f2f4 submit (0T1)e5e4 submit (0T2)b2b3 submit (0T2)d5d3 submit (0T3)c1b2 submit (0T3)c5c3 submit (0T4)b3c4 submit (0T4)d3e2 submit (0T5)d1c1 submit (0T5)c6(0T1)c2 submit (-1T2)e1c2 submit (-1T2)e5(0T2)e5 submit").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let a = e.find_best_move(&s, &Limits { depth: Some(2), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    /// Mate in one with three boards to play, the third a travel from a board ahead of the
    /// present ((0T8)Ne1>>x(0T7)e3, Knights vs. Bishops): the mating action lies past the root
    /// scan's first `ROOT_SCAN_ACTIONS` actions.
    #[test]
    fn mate_in_one_deep_in_the_action_space() {
        let s = crate::core::perft::parse_g_line("G 1 size 6x6 odd fen [r*bqk*br*/p*p*p*p*p*p*/6/6/P*P*P*P*P*P*/R*NQK*NR*:0:1:w] moves (0T1)f2f4 submit (0T1)e5e4 submit (0T2)b2b3 submit (0T2)a5a3 submit (0T3)b1a3 submit (0T3)b6a5 submit (0T4)c1b2 submit (0T4)a5d2 submit (0T5)d1d2 submit (0T5)c5c3 submit (0T6)b3c4 submit (0T6)e4e3 submit (0T7)d2c1 submit (0T7)c6(0T3)c2 submit (-1T4)a3c2 submit (-1T4)b6(0T5)b6 submit (-1T5)c2d4 submit (-1T5)c5d4 submit").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let a = e.find_best_move(&s, &Limits { depth: Some(2), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    #[test]
    fn mate_verify_option_values() {
        use crate::engine::OptionValue as V;
        assert_eq!(MateVerify::from_option(&V::Str("auto".into())), Some(MateVerify::Auto));
        assert_eq!(MateVerify::from_option(&V::Str("Counted".into())), Some(MateVerify::Counted));
        assert_eq!(MateVerify::from_option(&V::Str("Exhaustive".into())), Some(MateVerify::Exhaustive));
        assert_eq!(MateVerify::from_option(&V::Str("2500".into())), Some(MateVerify::Millis(2500)));
        assert_eq!(MateVerify::from_option(&V::Int(0)), Some(MateVerify::Auto));
        assert_eq!(MateVerify::from_option(&V::Int(-1)), Some(MateVerify::Exhaustive));
        assert_eq!(MateVerify::from_option(&V::Int(40)), Some(MateVerify::Millis(40)));
        assert_eq!(MateVerify::from_option(&V::Str("soon".into())), None);
        let mut e = AlphaBeta::new();
        assert!(e.set_option("MateVerify", &V::Str("exhaustive".into())));
        assert!(!e.set_option("MateVerify", &V::Str("soon".into())));
    }

    #[test]
    fn counted_mate_budget_has_no_local_deadline() {
        let mut e = AlphaBeta::new();
        // The production default still has the analysis deadline.
        assert_eq!(e.mate_verify, MateVerify::Auto);
        assert!(e.root_mate_budget(None).0.deadline.is_some());
        assert!(e.set_option("MateVerify", &OptionValue::Str("counted".into())));
        let (budget, recheck) = e.root_mate_budget(None);
        assert_eq!(budget.actions, ROOT_SCAN_ACTIONS);
        assert_eq!(budget.steps, ROOT_SCAN_MORE_STEPS);
        assert_eq!(recheck, MATE_RECHECK_STEPS);
        assert!(budget.deadline.is_none());
    }

    /// An analysis is told when the scan of every action found no mate in one (the start
    /// position has about twenty actions), and an exhaustive one finds the deep mate too.
    #[test]
    fn mate_in_one_scan_reports_and_exhausts() {
        let stop = AtomicBool::new(false);
        let mut e = AlphaBeta::new();
        let mut lines = Vec::new();
        e.find_best_move(&crate::core::variants::startpos(), &Limits { depth: Some(1), ..Default::default() }, &stop, &mut |m| lines.push(m));
        assert!(lines.iter().any(|l| l.starts_with("string mate1 none")), "{:?}", lines);
        let s = crate::core::perft::parse_g_line(include_str!("../../tests/data/mate1_deep.g").lines().next().unwrap()).unwrap();
        let mut e = AlphaBeta::new();
        e.set_option("MateVerify", &crate::engine::OptionValue::Str("exhaustive".into()));
        let mut last = String::new();
        e.find_best_move(&s, &Limits { depth: Some(1), ..Default::default() }, &stop, &mut |m| last = m);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    /// A position with a legal escape is no checkmate under a stop guard either (an interrupted
    /// enumeration finds no action, which read as checkmate).
    #[test]
    fn mate_type_ignores_a_stop() {
        use crate::core::state::MateType;
        let s = crate::core::perft::parse_g_line(include_str!("../../tests/data/mate_interrupt.g").trim()).unwrap();
        let (h, ss) = HcInfo::build_hc(&s);
        let a = h.search(&s, ss).next().unwrap();
        let child = AlphaBeta::child(&s, &a);
        assert_eq!(child.get_mate_type(), MateType::Softmate);
        let stop = AtomicBool::new(true);
        let _guard = interrupt_on(&stop, None);
        assert_eq!(child.get_mate_type(), MateType::Softmate);
    }

    /// A mate in one by a lone travel moving the present back, (-2T18)c5(2T14)c5, with every
    /// other board passing, missed in a game: its check comes from another timeline (the
    /// detector does not flag it) and it creates a timeline (last in the scan's order).
    #[test]
    fn mate_in_one_by_a_lone_travel_on_the_clock() {
        let mut lines = include_str!("../../tests/data/lone_travel_mate.txt").lines();
        let mut s = crate::core::variants::position_from_uci(lines.next().unwrap()).unwrap();
        crate::core::variants::apply_uci_moves(&mut s, lines.next().unwrap()).unwrap();
        let stop = AtomicBool::new(false);
        let mut e = AlphaBeta::new();
        let limits = Limits { depth: Some(1), time_left: Some(10_000), increment: Some(100), ..Default::default() };
        let a = e.find_best_move(&s, &limits, &stop, &mut |_| {}).unwrap();
        let child = s.can_apply_action(&a).unwrap();
        assert_eq!(child.get_mate_type(), crate::core::state::MateType::Checkmate, "played {}", a);
    }

    /// Mate in one by (-1T3)Uc2>>c3 from a board ahead of the present (Timeline Strategos).
    #[test]
    fn mate_in_one_by_travel_from_the_future_with_other_boards() {
        let s = crate::core::perft::parse_g_line("G 1 size 5x5 even fen [nbk*ur*/p*p*p*p*p*/5/5/5:-0:1:w] [5/5/5/P*P*P*P*P*/R*UK*BN:+0:1:w] moves (0T1)b1(-1T1)c2 submit (-1T1)a5(0T1)a3 submit (0T2)e1(-1T2)e3 submit (-1T2)d5(0T1)e5 (0T2)a3(0T1)a5 submit").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let a = e.find_best_move(&s, &Limits { depth: Some(2), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    /// Mate in one by (0T8)Qb2>>x(0T5)b5 with two helper knight moves on the other boards, one
    /// of them a capture (Knights vs. Bishops, reported by a user): the root scans every legal
    /// action for a checkmate.
    #[test]
    fn mate_in_one_needing_helper_captures() {
        let s = crate::core::perft::parse_g_line("G 1 size 6x6 odd fen [r*bqk*br*/p*p*p*p*p*p*/6/6/P*P*P*P*P*P*/R*NQK*NR*:0:1:w] moves (0T1)f2f4 submit (0T1)e5e4 submit (0T2)b2b3 submit (0T2)a5a3 submit (0T3)b1a3 submit (0T3)c5c3 submit (0T4)b3c4 submit (0T4)b6d4 submit (0T5)a3b5 submit (0T5)c6b5 submit (0T6)c4b5 submit (0T6)a6a5 submit (0T7)c1b2 submit (0T7)a5(0T3)a5 submit (-1T4)a3c4 submit (-1T4)d6(0T4)c5 submit").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let a = e.find_best_move(&s, &Limits { depth: Some(2), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert!(last.contains("score mate 1 "), "{}", last);
    }

    /// Mate in one with 18 million legal actions in the position (the root is in check): the
    /// root's scan of every action finds it at once (Standard Turn Zero game, reported by a
    /// user as taking seconds).
    #[test]
    fn mate_in_one_among_millions_of_actions_is_instant() {
        let s = crate::core::perft::parse_g_line("G 1 size 8x8 odd fen [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:0:b] [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:1:w] moves (0T1)g1f3 submit (0T1)g8f6 submit (0T2)g2g3 submit (0T2)b8c6 submit (0T3)f1g2 submit (0T3)e7e6 submit (0T4)e1g1 submit (0T4)f8b4 submit (0T5)a2a3 submit (0T5)b4(0T4)b5 submit (-1T5)b1c3 (0T6)b1c3 submit (-1T5)b5a6 submit (-1T6)d2d4 submit (-1T6)a6(0T6)b6 submit (-1T7)d4d5 (0T7)d2d4 submit (-1T7)f6d5 (0T7)e8(-1T7)e7 submit (-1T8)c3d5 (0T8)d4d5 submit (0T8)f6d5 (-1T8)f8d6 submit (-1T9)d5e3 (0T9)c3d5 submit (0T9)e6d5 (-1T9)d8f6 submit (-2T8)d5c6 (-1T10)c2c3 (0T10)c1f4 submit (0T10)d8f6 (-1T10)h7h5 submit (-1T11)f3d4 (0T11)f1e1 submit (0T11)c8(-1T11)b8 submit (-1T12)d4c6 (0T12)c2c3 submit (0T12)b6(-1T12)c6 submit (-1T13)d1d4 (0T13)e2e4 submit (0T13)d7d6 (-1T13)b7b6 submit (-1T14)d4f6 (0T14)e4d5 submit (0T14)a7a6 (-1T14)g7f6 submit (-1T15)e3c4 (0T15)d5c6 submit (0T15)b7c6 (-1T15)c8a6 submit (-1T16)c4d6 (0T16)f4g5 submit (0T16)f6f5 (-1T16)e8(-1T15)e7 submit (-3T16)c4d6 (-1T17)d6f7 (0T17)d1b1 submit (0T17)g7g6 (-1T17)h8g8 submit (-1T18)g2c6 (0T18)b1f5 submit (0T18)g6f5 (-1T18)d7c6 submit (-1T19)f7(0T19)f5 submit (0T19)a8b8 (-1T19)a6e2 submit (-1T20)f1e1 (0T20)e1e7 submit (0T20)b8b5 (-1T20)e2f3 submit (0T21)f5(-1T21)f3 submit (0T21)h8d8 (-1T21)e6e5 submit (0T22)g5(-1T22)h5 submit (0T22)b5b2 (-1T22)g8h8 submit (-1T23)h5(0T23)g5 submit (0T23)b2b5 (-1T23)h8h3 submit (0T24)g5(-1T24)g4 submit (0T24)d8c8 (-1T24)h3h2 submit (-1T25)f3h2 (0T25)e7f7 submit (-1T25)b8(0T25)b7 submit (-1T26)c1h6 (0T26)f7h7 submit (0T26)c8e8 (-1T26)a8h8 submit (-1T27)h6g7 (0T27)h7c7 submit (0T27)e8e2 (-1T27)h8h2 submit (-1T28)g1h2 (0T28)f3d4 submit (0T28)e2f2 (-1T28)c7(0T27)c7 submit (-1T29)g7f6 (0T29)g1f2 submit (0T29)b5b2 (-1T29)e5(0T29)e5 submit (-1T30)g4f3 (0T30)f2g1 submit (0T30)b2g2 (-1T30)b6(0T30)b6 submit (-1T31)f3c6 (0T31)g1g2 submit (0T31)b7(-1T31)c7 submit (-1T32)e1e7 (0T32)c7c6 submit (-1T32)c7(0T32)c6 submit").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut last = String::new();
        let t = Instant::now();
        let a = e.find_best_move(&s, &Limits { depth: Some(3), ..Default::default() }, &stop, &mut |m| last = m).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert!(last.contains("score mate 1 "), "{}", last);
        assert!(t.elapsed() < Duration::from_millis(2000), "took {:?}", t.elapsed());
    }

    /// Turn Zero, Black's move 30: (-2T16)Na5xb3 loses to the branching knight travel
    /// (-2T17)Ng5>>x(-2T16)g7#, which must be found at interior nodes.
    #[test]
    fn checking_travel_reply_is_searched() {
        let s = start_with_moves(
            "(0T1)e2e3 submit (0T1)g8f6 submit (0T2)b2b4 submit (0T2)d7d5 submit (0T3)c1b2 submit (0T3)c8g4 submit \
             (0T4)g1f3 submit (0T4)b8c6 submit (0T5)b4b5 submit (0T5)c6a5 submit (0T6)h2h3 submit (0T6)g4h5 submit \
             (0T7)g2g4 submit (0T7)h5g6 submit (0T8)d2d3 submit (0T8)e7e6 submit (0T9)b1d2 submit (0T9)f8d6 submit \
             (0T10)d1e2 submit (0T10)d8d7 submit (0T11)a2a4 submit (0T11)e8g8 submit (0T12)h3h4 submit (0T12)a5c4 submit \
             (0T13)d3c4 submit (0T13)d5d4 submit (0T14)b2d4 submit (0T14)e6e5 submit (0T15)d4c3 submit (0T15)g6c2 submit \
             (0T16)f1h3 submit (0T16)e5e4 submit (0T17)c3f6 submit (0T17)g7f6 submit (0T18)f3d4 submit (0T18)d6e5 submit \
             (0T19)d4c2 submit (0T19)e5a1 submit (0T20)c2a1 submit (0T20)d7d6 submit (0T21)g4g5 submit (0T21)d6e5 submit \
             (0T22)e2d1 submit (0T22)e5(0T18)a1 submit (-1T19)d2b1 submit (-1T19)a1b1 submit (0T23)d1(0T11)d1 submit \
             (1T11)d7b5 submit (1T12)f3g5 submit (1T12)b5b2 submit (1T13)a1b1 submit (1T13)b2c3 submit (1T14)h3h4 submit \
             (1T14)e8f8 submit (1T15)h4h5 submit (1T15)g6h5 submit (1T16)g4h5 submit (1T16)a5(1T15)a3 submit \
             (-2T16)b1b3 submit",
        );
        let losing = FullMove::parse("(-2T16)a5b3").unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let a = e.find_best_move(&s, &Limits { depth: Some(3), ..Default::default() }, &stop, &mut |_| {}).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert!(seq.as_slice() != [losing], "played {:?}", seq);
    }

    /// "Focused - Just Unicorns" after 1.Ka1b2 Ke5d4 2.Kb2a1 Kd4c5.
    const UNICORNS_A: &str = "G 1 size 5x5 odd fen [1u1uk*/5/5/5/K*U1U1:0:1:w] moves (0T1)a1b2 submit (0T1)e5d4 submit \
         (0T2)b2a1 submit (0T2)d4c5 submit";

    /// `UNICORNS_A` then 3.(0T3)Ub1>>(0T1)d3 (1T1)Ke5d4 4.(1T2)Ud1>>(0T1)d2+: the unicorn on
    /// inactive L2 mates with (2T1)Ud5>>(0T1)b3#; a mated node at ply 3 must search optional
    /// boards.
    #[test]
    fn mated_node_searches_optional_boards() {
        let mut s = crate::core::perft::parse_g_line(&format!("{} (0T3)b1(0T1)d3 submit (1T1)e5d4 submit (1T2)d1(0T1)d2 submit", UNICORNS_A)).unwrap();
        s.enable_undo();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        e.begin_search(&stop, None, None);
        let v = e.negamax(&mut s, 4, 3, -INF, INF, true);
        assert_eq!(v, MATE - 4, "the mate in one from the inactive timeline");
        assert_eq!(e.pv_rows[3][0], MoveSeq::from(&[FullMove::parse("(2T1)d5(0T1)b3").unwrap()][..]));
    }

    /// The only escape from a mate in three takes a bishop on an inactive board ((2T2)Bb1x(3T2)a1:
    /// White is stalemated later), a wasted move the generator leaves out: no mate is claimed
    /// before those are searched.
    #[test]
    fn no_mate_claim_refuted_by_a_wasted_move() {
        let s = crate::core::perft::parse_g_line("G 15 size 2x2 odd fen [bn/NB:0:1:w] [B1/1K*:-1:1:w] [k*1/1b:1:1:w] moves (0T1)b1(1T1)a1 (-1T1)a2(0T1)b2 submit (2T1)a2b1 (1T1)a2a1 (0T1)a2(-1T1)a1 submit (-1T2)b1a1 (2T2)b2(1T2)b1 (0T2)a1(2T2)b1 submit").unwrap();
        for multipv in [1, 4] {
            let mut e = AlphaBeta::new();
            e.multipv = multipv;
            let stop = std::sync::atomic::AtomicBool::new(false);
            let best = e.find_best_move(&s, &Limits { depth: Some(12), ..Default::default() }, &stop, &mut |_| {}).unwrap();
            assert!(e.last_score.abs() < 1000, "score {}", e.last_score);
            assert!(best.moves().iter().any(|m| m.fm.to_string() == "(2T2)b1(3T2)a1"), "{:?}", best);
        }
    }

    /// The same game two moves earlier: 3.(0T3)Ub1>>(0T1)d3 was reported as a mate in 4
    /// through 4.(1T2)Ud1>>(0T1)d2+, refuted by that unicorn.
    #[test]
    fn no_mate_claim_refuted_on_an_optional_board() {
        let s = crate::core::perft::parse_g_line(UNICORNS_A).unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let mut lines = Vec::new();
        e.find_best_move(&s, &Limits { depth: Some(10), ..Default::default() }, &stop, &mut |m| lines.push(m));
        assert!(!lines.iter().any(|l| l.contains("score mate ") && info_field(l, "pv") == "(0T3)b1(0T1)d3"), "{:#?}", lines);
    }

    /// "Focused - Just Unicorns", 1.Ka1b2 Ke5d4 2.Kb2c1 Kd4c5 3.Kc1b2 Kc5d4 4.Kb2c1
    /// (0T4)Ud5>>(0T1)a2+ 5.(-1T2)Kb2xa2 Ke5d4 6.Ka2b3 Kd4d3 7.(0T5)Ub1>>(-1T4)b2#: the root
    /// probe's mate is reported at every depth and by a resumed search.
    #[test]
    fn future_board_mate_is_reported_at_every_depth() {
        let s = crate::core::perft::parse_g_line(
            "G 1 size 5x5 odd fen [1u1uk*/5/5/5/K*U1U1:0:1:w] moves (0T1)a1b2 submit (0T1)e5d4 submit (0T2)b2c1 submit \
             (0T2)d4c5 submit (0T3)c1b2 submit (0T3)c5d4 submit (0T4)b2c1 submit (0T4)d5(0T1)a2 submit (-1T2)b2a2 submit \
             (-1T2)e5d4 submit (-1T3)a2b3 submit (-1T3)d4d3 submit",
        )
        .unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        for (depth, resume) in [(4, false), (6, true)] {
            let mut lines = Vec::new();
            let a = e.find_best_move(&s, &Limits { depth: Some(depth), resume, ..Default::default() }, &stop, &mut |m| lines.push(m)).unwrap();
            assert_eq!(a.moves().iter().map(|m| m.fm).collect::<MoveSeq>().as_slice(), [FullMove::parse("(0T5)b1(-1T4)b2").unwrap()]);
            assert!(!lines.is_empty() && lines.iter().all(|l| info_field(l, "score") == "mate 1 wdl 1000 0 0"), "{:#?}", lines);
        }
    }

    /// An even 8x8 game: Black mates in one only by (-1T15)Ne4>>(-1T13)e3, a travel creating a
    /// timeline, which comes after the 178 thousand actions creating none (the root takes
    /// 1000). The root probes such travels as interior nodes do (`travel_mate`).
    #[test]
    fn root_finds_a_timeline_creating_mate_in_one() {
        let s = crate::core::perft::parse_g_line(
            "G 1 size 8x8 even fen [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:-0:1:w]\
             [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:+0:1:w] moves (-1T1)g1f3 (0T1)e2e4 submit \
             (0T1)g8f6 (-1T1)e7e6 submit (-1T2)g2g3 (0T2)b1c3 submit (0T2)b8c6 (-1T2)b8c6 submit (-1T3)d2d4 (0T3)g1f3 submit \
             (0T3)d7d6 (-1T3)f8b4 submit (-1T4)c2c3 (0T4)d1e2 submit (0T4)c8g4 (-1T4)b4f8 submit (-1T5)b1d2 (0T5)h2h3 submit \
             (0T5)g4h5 (-1T5)g8f6 submit (-1T6)d1c2 (0T6)a2a3 submit (0T6)d8c8 (-1T6)f6g4 submit (-1T7)d2e4 (0T7)e2e3 submit \
             (0T7)c8d7 (-1T7)d7d5 submit (-1T8)c1g5 (0T8)g2g4 submit (0T8)h5(-1T8)g5 submit (-1T9)e4g5 (0T9)e3g5 submit \
             (0T9)c6e5 (-1T9)d8f6 submit (-1T10)f1h3 (0T10)f3e5 submit (0T10)d6e5 (-1T10)g4f2 submit (-1T11)g5e6 (0T11)f1c4 \
             submit (0T11)e7e6 (-1T11)c8e6 submit (-1T12)h3e6 (0T12)g5e5 submit (0T12)f8d6 (-1T12)f7e6 submit (-1T13)h1f1 \
             (0T13)e5b5 submit (0T13)e8g8 (-1T13)f2e4 submit (-1T14)f3d2 (0T14)b5d7 submit (0T14)f6d7 (-1T14)f6f1 submit \
             (0T15)e1(0T14)f1 submit (1T14)d7b5 submit (-1T15)d2f1 (1T15)c4b5 submit",
        )
        .unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let a = e.find_best_move(&s, &Limits { depth: Some(2), ..Default::default() }, &stop, &mut |_| {}).unwrap();
        let seq: MoveSeq = a.moves().iter().map(|m| m.fm).collect();
        assert_eq!(AlphaBeta::child(&s, &seq).get_mate_type(), MateType::Checkmate, "played {:?}", seq);
        assert_eq!(e.last_score(), MATE - 1);
    }

    /// Turn Zero game, after 15...Qf6>x(1T10)f3: 16. (1T11)Bg5>>x(1T9)e5* creates a timeline and
    /// moves the present back (an action alone, after every action creating none) and mates in 2
    /// with 17. (-3T9)Qg4d7#. The root searches such checking travels.
    #[test]
    fn checking_travel_starts_a_mate_in_two() {
        let s = crate::core::perft::parse_g_line(
            "G 1 size 8x8 odd fen [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:0:b] [r*nbqk*bnr*/p*p*p*p*p*p*p*p*/8/8/8/8/P*P*P*P*P*P*P*P*/R*NBQK*BNR*:0:1:w] moves \
             (0T1)g1f3 submit (0T1)g8f6 submit (0T2)d2d4 submit (0T2)d7d5 submit (0T3)c2c3 submit \
             (0T3)c7c6 submit (0T4)c1g5 submit (0T4)c8g4 submit (0T5)e2e3 submit (0T5)f6e4 submit \
             (0T6)h2h3 submit (0T6)g4f3 submit (0T7)d1f3 submit (0T7)e4g5 submit (0T8)f3f4 submit \
             (0T8)e7e5 submit (0T9)f4(0T6)f7 submit (1T6)e8f7 submit (1T7)f3e5 submit (1T7)f7e8 submit \
             (1T8)d1g4 submit (0T9)e5(1T8)e5 submit (1T9)g4h5 submit (1T9)g7g6 submit \
             (0T10)a2a4 (1T10)h5f3 submit (0T10)d8(0T9)e7 submit (-1T10)h3h4 submit (-1T10)e7(0T9)f6 submit \
             (-2T10)d4e5 submit (-2T10)f6(1T10)f3 submit",
        )
        .unwrap();
        let mut e = AlphaBeta::new();
        let stop = AtomicBool::new(false);
        let a = e.find_best_move(&s, &Limits { depth: Some(3), ..Default::default() }, &stop, &mut |_| {}).unwrap();
        let travel = FullMove::parse("(1T11)g5(1T9)e5").unwrap();
        assert!(a.moves().iter().any(|m| m.fm == travel), "played {}", a);
        assert_eq!(e.last_score(), MATE - 3);
    }
}

/// Ordering bonus per board on which an action plays that board's remembered cutting move.
const BOARD_MOVE_BONUS: i32 = 3000;
/// The same for the board's cutting move before that (a second killer per board).
const BOARD_MOVE_BONUS2: i32 = 2000;
/// Entries of `AlphaBeta::board_cuts` (a power of two).
const BOARD_CUTS: usize = 1 << 16;

/// Whether two actions play the same moves, in any order.
fn same_moves(a: &MoveSeq, b: &MoveSeq) -> bool {
    a.len() == b.len() && a.iter().all(|m| b.iter().any(|o| o == m))
}

/// Generator steps (hypercuboids taken) a quiescence node in check may spend on its evasions:
/// past them, with none found, it scores as lost without a mate proof. Proving that nothing is
/// legal takes millions of steps (tens of seconds) in some positions with many timelines.
const Q_EVASION_STEPS: u32 = 1 << 16;
