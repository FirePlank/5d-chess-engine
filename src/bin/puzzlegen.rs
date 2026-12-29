//! Puzzle generator: mines the SPRT game records (`games/sprt/games_*.jsonl`) for 5D puzzles.
//!
//! Stages, cheapest first:
//!   0 scan   - each game's recorded evaluations -> candidate positions (no engine)
//!   1 replay - the positions themselves: filters, dedup by position hash
//!   2 verify - one winning idea: the key moves the win depends on (root exclusion)
//!   3 cook   - the forced line, the same rule at every solver turn
//!   4 rate   - 5D difficulty features -> rating and themes
//!
//! In 5D an action plays a move on every board of the present, so two actions that share the
//! decisive move and differ only on another board are the same idea. A move of the best action
//! is a *key move* when every action without it fails (searched with the root actions playing
//! it excluded); a puzzle needs at least one, and a solver's action is right when it plays all
//! the key moves. Positions never repeat (time moves on), so there is no draw-by-repetition
//! puzzle; draws are a fraction of a percent of the games anyway.
//!
//! Scores are the engine's reported centipawns (`engine::report_cp`): +100 is about a 75%
//! expected score in these games (scripts/eval_calibration.py), +250 about 95%.
//!
//!   (PUZZLEGEN_TRACE=1 prints the engine's info lines; PUZZLEGEN_SEARCH_SECS sets the stuck-search limit.)
//!   puzzlegen [--games FILE...] [--out games/puzzles/puzzles.jsonl] [--threads N]
//!             [--max-files N] [--max-games N] [--per-game N] [--dry-run] [--rate-only]
//!             [--human games.tsv out.jsonl] [--enrich out.jsonl]
//!             [--export site.jsonl [--shard I/N] [--deep-nodes N]]
//!             [--screen-nodes N] [--verify-nodes N] [--key-nodes N] [--cook-nodes N]
//!             [--defend-nodes N] [--rate-nodes N] [--budget-secs N]
//!
//! Output: one JSON object per line. A run resumes past the candidates in `<out>.progress`.

use kairos::core::action::FullMove;
use kairos::core::bitboard::{marked_pos, pmask};
use kairos::core::board::Board;
use kairos::core::check_position::CheckPosition;
use kairos::core::hypercuboid::{has_physical_check, Entry, HcInfo};
use kairos::core::piece::*;
use kairos::core::promotion::{promotion_letters, PromotionOptions};
use kairos::core::state::State;
use kairos::core::variants::{apply_uci_moves, position_from_uci};
use kairos::engine::ab::AlphaBeta;
use kairos::engine::{Limits, OptionValue};
use kairos::obj;
use kairos::web::json::Json;
use std::collections::{BTreeSet, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// scales and thresholds (reported centipawns)
// ---------------------------------------------------------------------------

/// A mate in n moves is `MATE_CP - n` (negative for being mated).
const MATE_CP: i32 = 100_000;
/// The game records flatten mates to this, with no distance.
const GAME_MATE: i32 = 20_000;
/// Logistic slope of the reported scale: a 75% expected score at +105 (fitted on 74k games).
const WC_K: f64 = 0.010_46;

/// A turning point: this many earlier actions all below `TURN_QUIET_CEIL`, then a mover's
/// score of `TURN_WIN_FLOOR` or more. The recorded searches are shallow (depth 3-6) and swing,
/// so the window is several actions rather than one.
const QUIET_WINDOW: usize = 6;
const TURN_QUIET_CEIL: i32 = 120;
const TURN_WIN_FLOOR: i32 = 250;
/// A move wins past `WON_CP` (about 96%); at or under `HELD_CP` (about 78%) the win is gone. A
/// puzzle's answer must cross that boundary, every other idea stay below it.
const WON_CP: i32 = 300;
const HELD_CP: i32 = 120;
/// The same crossing for a defence: the answer keeps the game playable, the rest lose.
const HOLD_FLOOR: i32 = -120;
const LOST_CEIL: i32 = -300;
/// Missed save: the mover held at least this, and the next score shows them lost by this.
const DEF_HOLD_CP: i32 = 120;
const DEF_LOST_CP: i32 = 300;
/// Below this the position is a mop-up (pieces on the latest boards of the active timelines).
const MIN_PIECES: u32 = 6;
/// The win already in hand (material on the latest boards, solver's view).
const MAX_LEAD: i32 = 2400;
/// Candidates from one game at least this many actions apart.
const MIN_GAP: usize = 4;
/// How many of the solver's turns the start may be moved back to where the forced line begins.
const MAX_REWIND: usize = 4;
/// A final mate is kept with at most this many timelines.
const FINAL_MATE_TIMELINES: i32 = 3;
/// A move wins material when the solver's lead grows by this much (their turn again).
const PAYOFF_GAIN: i32 = 250;
/// Most actions of the engine's line searched past the puzzle for its payoff.
const CONT_MAX: usize = 8;
/// Node budgets a fresh search is given, in turn, until it plays a step's key moves.
const FIND_LADDER: [u64; 6] = [250, 1_000, 4_000, 16_000, 64_000, 256_000];
/// A step none of them finds.
const FIND_MISS: u64 = 1_024_000;
/// A mate shot's game ends in the mover's checkmate within this many of their turns.
const MATE_SHOT_WITHIN: usize = 12;
/// Screen: a second idea (sharing no move with the first) this good wins as well, whatever a
/// deeper search finds (well above `HELD_CP`, so shallow noise cannot discard a puzzle).
const SCREEN_SECOND: i32 = 450;
/// Defender replies within this win-chance distance of the best are equally good to show.
const DEFENCE_WINDOW: f64 = 0.10;
/// Caps on counting legal actions (5D positions have thousands).
const ROOT_COUNT_CAP: usize = 4096;
const REPLY_COUNT_CAP: usize = 1024;
/// Caps on the static root order searched for the key action (`shallow_rank`).
const ORDER_CAP: usize = 2048;

fn is_mate_win(s: i32) -> bool {
    s > MATE_CP - 1000
}

fn is_mate_loss(s: i32) -> bool {
    s < -(MATE_CP - 1000)
}

fn wins(s: i32) -> bool {
    s >= WON_CP
}

fn win_chances(s: i32) -> f64 {
    if is_mate_win(s) {
        return 1.0;
    }
    if is_mate_loss(s) {
        return -1.0;
    }
    2.0 / (1.0 + (-WC_K * s as f64).exp()) - 1.0
}

/// The one rule, at every solver turn: the answer lands on the good side of an outcome
/// boundary (win vs not, or playable vs lost) and the best other idea on the bad side.
fn valid(best: i32, runner: Option<i32>) -> bool {
    let w = wins(best);
    let holds = best >= HOLD_FLOOR;
    if !w && !holds {
        return false;
    }
    let Some(r) = runner else { return true };
    (w && !is_mate_win(r) && r <= HELD_CP) || (holds && (is_mate_loss(r) || r <= LOST_CEIL))
}

// ---------------------------------------------------------------------------
// config
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Cfg {
    games: Vec<PathBuf>,
    out: PathBuf,
    threads: usize,
    max_files: usize,
    max_games: usize,
    per_game: usize,
    dry_run: bool,
    rate_only: bool,
    /// Write the site's puzzle file (see `export_site`) from `out` instead of mining.
    export: Option<PathBuf>,
    /// With `export`: only puzzle `i` of every `n` (shard `i` of `n`, counting from 1).
    shard: Option<(usize, usize)>,
    /// With `export`: nodes of the deep check that every solver step still has one idea (0: off).
    deep_nodes: u64,
    screen_nodes: u64,
    verify_nodes: u64,
    key_nodes: u64,
    cook_nodes: u64,
    defend_nodes: u64,
    rate_nodes: u64,
    budget: Duration,
    /// Final checkmates of the games as mate-in-one candidates (the beginners' puzzles).
    final_mates: bool,
    /// Which checkmates people find: games file, output (`human_mates`).
    human: Option<(PathBuf, PathBuf)>,
    /// Most candidates replayed and searched (taken evenly over the files), 0: all.
    max_cands: usize,
    /// Rewrite `out` with the idea features (`enrich`) and the new ratings into this file.
    enrich: Option<PathBuf>,
    /// Check the site's puzzles (one per line, the site's format) with the current engine.
    audit: Option<(PathBuf, PathBuf)>,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg {
            games: Vec::new(),
            out: PathBuf::from("games/puzzles/puzzles.jsonl"),
            threads: std::thread::available_parallelism().map(|n| n.get().saturating_sub(2).max(1)).unwrap_or(4),
            max_files: usize::MAX,
            max_games: usize::MAX,
            per_game: 6,
            dry_run: false,
            rate_only: false,
            export: None,
            shard: None,
            deep_nodes: 3_000_000,
            screen_nodes: 60_000,
            verify_nodes: 400_000,
            key_nodes: 250_000,
            cook_nodes: 300_000,
            defend_nodes: 150_000,
            rate_nodes: 400_000,
            budget: Duration::from_secs(150),
            final_mates: false,
            human: None,
            max_cands: 0,
            enrich: None,
            audit: None,
        }
    }
}

fn parse_args() -> Cfg {
    let mut cfg = Cfg::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_default();
        match a.as_str() {
            "--games" => cfg.games.push(PathBuf::from(val())),
            "--games-list" => cfg.games.extend(std::fs::read_to_string(val()).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from)),
            "--out" => cfg.out = PathBuf::from(val()),
            "--threads" => cfg.threads = val().parse().unwrap_or(cfg.threads),
            "--max-files" => cfg.max_files = val().parse().unwrap_or(usize::MAX),
            "--max-games" => cfg.max_games = val().parse().unwrap_or(usize::MAX),
            "--per-game" => cfg.per_game = val().parse().unwrap_or(cfg.per_game),
            "--dry-run" => cfg.dry_run = true,
            "--rate-only" => cfg.rate_only = true,
            "--export" => cfg.export = Some(PathBuf::from(val())),
            "--deep-nodes" => cfg.deep_nodes = val().parse().unwrap_or(cfg.deep_nodes),
            "--shard" => {
                let v = val();
                cfg.shard = v.split_once('/').and_then(|(i, n)| Some((i.parse().ok()?, n.parse().ok()?))).filter(|&(i, n)| i >= 1 && i <= n);
                if cfg.shard.is_none() {
                    eprintln!("--shard wants I/N with 1 <= I <= N");
                    std::process::exit(2);
                }
            }
            "--screen-nodes" => cfg.screen_nodes = val().parse().unwrap_or(cfg.screen_nodes),
            "--verify-nodes" => cfg.verify_nodes = val().parse().unwrap_or(cfg.verify_nodes),
            "--key-nodes" => cfg.key_nodes = val().parse().unwrap_or(cfg.key_nodes),
            "--cook-nodes" => cfg.cook_nodes = val().parse().unwrap_or(cfg.cook_nodes),
            "--defend-nodes" => cfg.defend_nodes = val().parse().unwrap_or(cfg.defend_nodes),
            "--rate-nodes" => cfg.rate_nodes = val().parse().unwrap_or(cfg.rate_nodes),
            "--budget-secs" => cfg.budget = Duration::from_secs(val().parse().unwrap_or(150)),
            "--human" => {
                let a = PathBuf::from(val());
                cfg.human = Some((a, PathBuf::from(args.next().unwrap_or_default())));
            }
            "--final-mates" => cfg.final_mates = true,
            "--max-cands" => cfg.max_cands = val().parse().unwrap_or(0),
            "--enrich" => cfg.enrich = Some(PathBuf::from(val())),
            "--audit" => {
                let a = PathBuf::from(val());
                let b = PathBuf::from(args.next().unwrap_or_default());
                cfg.audit = Some((a, b));
            }
            "--help" | "-h" => {
                println!("{}", include_str!("puzzlegen.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim_start_matches(' ')).collect::<Vec<_>>().join("\n"));
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument {other} (--help)");
                std::process::exit(2);
            }
        }
    }
    if cfg.games.is_empty() {
        // Every SPRT game record, newest first.
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir("games/sprt")
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("games_") && n.ends_with(".jsonl")))
                    .map(|p| (p.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
                    .collect()
            })
            .unwrap_or_default();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        cfg.games = files.into_iter().map(|f| f.1).collect();
    }
    cfg.games.truncate(cfg.max_files);
    cfg
}

// ---------------------------------------------------------------------------
// stage 0: scan the recorded evaluations
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    /// The game turned here: quiet for `QUIET_WINDOW` actions, then decisive.
    TurningPoint,
    /// A mate the mover saw that their previous search had not.
    MateShot,
    /// The mover was holding, then the next score showed them lost: the position before
    /// their action asks for the only defence.
    MissedSave,
    /// The game's last action, a checkmate: a mate in one (any mating action is right), kept
    /// only on a few timelines, for beginners.
    FinalMate,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::TurningPoint => "turning_point",
            Source::MateShot => "mate_shot",
            Source::MissedSave => "missed_save",
            Source::FinalMate => "final_mate",
        }
    }
}

struct Game {
    file: String,
    start: String,
    /// One entry per action: its moves, space-separated, without "submit".
    actions: Vec<String>,
}

struct Cand {
    game: Arc<Game>,
    /// The puzzle position is the one before this action.
    ply: usize,
    source: Source,
    scan_eval: i32,
}

/// Candidate plies of one game record (a line of a `games_*.jsonl`).
/// A game and its candidates: (ply, source, the recorded score there).
type Scanned = (Game, Vec<(usize, Source, i32)>);

fn scan_game(line: &str, file: &str, per_game: usize, final_mates: bool) -> Option<Scanned> {
    let j = Json::parse(line).ok()?;
    // Scores in reported centipawns only (records before `eval_scale` used internal units).
    if j.get("eval_scale").int() != Some(4800) {
        return None;
    }
    let start = j.get("position").str()?.to_string();
    let actions: Vec<String> = j
        .get("moves")
        .str()?
        .split("submit")
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    let evals: Vec<Option<i32>> = j.get("evals").arr().iter().map(|e| e.int().map(|v| v as i32)).collect();
    // The opening book's actions come first and carry no score: score i is action off + i's.
    let off = actions.len().checked_sub(evals.len())?;
    // How the game ended for action i's mover (1 won, 0 lost): the recorded scores come from
    // shallow searches and swing, so a candidate must agree with the result.
    let new_score = j.get("score").num()?;
    let new_first = j.get("new_first").bool()?;
    let result = |i: usize| if (off + i).is_multiple_of(2) == new_first { new_score } else { 1.0 - new_score };
    let mated_at_end = j.get("reason").str() == Some("checkmate");
    let n = evals.len();
    if n < QUIET_WINDOW + 4 {
        return None;
    }
    // evals[i]: the score of action i's mover, from their side, in the position before it.
    // Seen from action i's mover, action j's score is the same or negated.
    let view = |i: usize, j: usize| evals[j].map(|e| if (i - j).is_multiple_of(2) { e } else { -e });
    let last = n - 1; // the final action ends the game: no puzzle there
    let mut scored: Vec<(i32, usize, Source, i32)> = Vec::new();

    for i in QUIET_WINDOW..last {
        let Some(s) = evals[i] else { continue };
        // Turning point: the earliest decisive score after a quiet stretch.
        // The mover's next search must agree (shallow scores swing).
        let next_own = if i + 2 < n { evals[i + 2] } else { Some(s) };
        if s >= TURN_WIN_FLOOR && result(i) == 1.0 && next_own.is_some_and(|v| v >= TURN_WIN_FLOOR) && (i - QUIET_WINDOW..i).all(|j| view(i, j).is_some_and(|v| v < TURN_QUIET_CEIL && v.abs() < GAME_MATE)) {
            scored.push((10_000 - i as i32, i, Source::TurningPoint, s));
        }
        // Mate shot: a mate that is not the mover's previous mate counted down.
        // A mate the mover's next search still sees, and the game ends in their mate soon after.
        if s >= GAME_MATE
            && result(i) == 1.0
            && mated_at_end
            && n - i <= 2 * MATE_SHOT_WITHIN
            && (i + 2 >= n || evals[i + 2] == Some(GAME_MATE))
            && evals[i - 2] != Some(GAME_MATE)
        {
            let surprise = if evals[i - 2].is_some_and(|p| p < TURN_WIN_FLOOR) { 100 } else { 50 };
            scored.push((surprise * 10 + 9_000 - i as i32, i, Source::MateShot, s));
        }
        // Missed save: holding (also on the mover's two previous searches), then lost.
        if (-DEF_HOLD_CP..TURN_WIN_FLOOR).contains(&s)
            && result(i) == 0.0
            && view(i, i + 1).is_some_and(|a| a <= -DEF_LOST_CP)
            && (1..=2).all(|k| view(i, i - 2 * k).is_some_and(|v| v >= -DEF_HOLD_CP))
        {
            scored.push((5_000 - i as i32, i, Source::MissedSave, s));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<(usize, Source, i32)> = Vec::new();
    for (_, i, src, s) in scored {
        if out.len() >= per_game {
            break;
        }
        if out.iter().all(|c| c.0.abs_diff(off + i) >= MIN_GAP) {
            out.push((off + i, src, s));
        }
    }
    // The final mate, apart from the cap: the winner's last action checkmated.
    if final_mates && mated_at_end && result(last) == 1.0 {
        out.push((off + last, Source::FinalMate, GAME_MATE));
    }
    if out.is_empty() {
        return None;
    }
    let keep = out.iter().map(|c| c.0).max().unwrap_or(0) + 1;
    let mut actions = actions;
    actions.truncate(keep);
    Some((Game { file: file.to_string(), start, actions }, out))
}

fn scan(cfg: &Cfg) -> Vec<Cand> {
    let files: Vec<PathBuf> = cfg.games.clone();
    let next = AtomicUsize::new(0);
    let games_seen = AtomicUsize::new(0);
    let out: Mutex<Vec<Cand>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = files.get(k) else { break };
                let Ok(f) = std::fs::File::open(path) else { continue };
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let mut local = Vec::new();
                for line in BufReader::new(f).lines().map_while(Result::ok) {
                    if games_seen.fetch_add(1, Ordering::Relaxed) >= cfg.max_games {
                        break;
                    }
                    if let Some((g, cands)) = scan_game(&line, &name, cfg.per_game, cfg.final_mates) {
                        let g = Arc::new(g);
                        for (ply, source, scan_eval) in cands {
                            local.push(Cand { game: Arc::clone(&g), ply, source, scan_eval });
                        }
                    }
                }
                out.lock().unwrap().extend(local);
            });
        }
    });
    let n = games_seen.load(Ordering::Relaxed).min(cfg.max_games);
    let cands = out.into_inner().unwrap();
    println!("stage 0: {} games in {} files -> {} candidate positions", n, files.len(), cands.len());
    cands
}

// ---------------------------------------------------------------------------
// stage 1: positions
// ---------------------------------------------------------------------------

/// The position before action `ply` of `g`.
fn state_at(g: &Game, ply: usize) -> Option<State> {
    let mut s = position_from_uci(&g.start).ok()?;
    let moves: String = g.actions[..ply].iter().map(|a| format!("{a} submit ")).collect();
    apply_uci_moves(&mut s, &moves).ok()?;
    Some(s)
}

/// Rough material value (royals 0).
fn value(p: Piece) -> i32 {
    match p {
        PAWN_W | BRAWN_W => 100,
        KNIGHT_W | COMMON_KING_W => 300,
        BISHOP_W => 320,
        UNICORN_W | DRAGON_W => 350,
        ROOK_W => 500,
        PRINCESS_W => 750,
        QUEEN_W => 900,
        _ => 0,
    }
}

/// The latest board of every timeline.
fn latest_boards(s: &State) -> Vec<(i32, Board)> {
    let (lo, hi) = s.get_lines_range();
    (lo..=hi)
        .filter_map(|l| {
            let (t, c) = s.get_timeline_end(l);
            s.get_board_ptr(l, t, c).map(|b| (l, *b))
        })
        .collect()
}

fn pieces_of(b: &Board, side: bool) -> impl Iterator<Item = i32> + '_ {
    marked_pos(b.hostile(!side))
}

/// Material of `side` minus the other's, on the latest boards of every timeline.
fn material_lead(s: &State, side: bool) -> i32 {
    latest_boards(s)
        .iter()
        .map(|(_, b)| pieces_of(b, side).map(|sq| value(b.kind(sq))).sum::<i32>() - pieces_of(b, !side).map(|sq| value(b.kind(sq))).sum::<i32>())
        .sum()
}

/// Pieces on the latest boards of the active timelines.
fn active_pieces(s: &State) -> u32 {
    let (amin, amax) = s.get_active_range();
    latest_boards(s).iter().filter(|(l, _)| *l >= amin && *l <= amax).map(|(_, b)| (b.occupied() & !b.wall()).count_ones()).sum()
}

/// Legal actions of `s`, at most `cap`.
fn count_actions(s: &State, cap: usize) -> usize {
    let (info, ss) = HcInfo::build_hc(s);
    info.search(s, ss).take(cap).count()
}

/// Whether the side to move is checkmated (no legal action, in check).
fn mated(s: &State) -> Option<bool> {
    if count_actions(s, 1) > 0 {
        return None;
    }
    Some(s.has_phantom_check())
}

// ---------------------------------------------------------------------------
// the engine
// ---------------------------------------------------------------------------

/// One root line: its score (reported cp; mates `MATE_CP - n`), and the root action's moves.
#[derive(Clone, Debug)]
struct Line {
    score: i32,
    action: String,
    /// The principal variation, one action per entry (the first is `action`).
    pv: Vec<String>,
}

struct Searched {
    lines: Vec<Line>,
    /// The best action at each completed depth.
    by_depth: Vec<(i32, String)>,
}

struct Engine {
    ab: AlphaBeta,
    /// Searches the watchdog stopped (see `search_limit`): their scores are not trusted.
    timeouts: usize,
}

impl Engine {
    fn new() -> Self {
        let mut ab = AlphaBeta::new();
        ab.set_option("Hash", &OptionValue::Int(16));
        ab.set_option("Threads", &OptionValue::Int(1));
        Engine { ab, timeouts: 0 }
    }

    /// Search `s` to `nodes` with `multipv` lines, the root actions playing any of `exclude` left
    /// out. No lines: no action to play (all excluded, or none legal).
    fn search(&mut self, s: &State, nodes: u64, multipv: usize, exclude: &[FullMove]) -> Searched {
        self.ab.set_option("MultiPV", &OptionValue::Int(multipv as i64));
        self.ab.set_root_exclude(exclude);
        self.ab.new_game();
        let stop = AtomicBool::new(false);
        let finished = AtomicBool::new(false);
        let timed_out = AtomicBool::new(false);
        let mut infos: Vec<String> = Vec::new();
        let limits = Limits { nodes: Some(nodes), ..Default::default() };
        let trace = std::env::var_os("PUZZLEGEN_TRACE").is_some();
        let limit = search_limit(nodes);
        // A node limit is only checked between nodes: some node of a position with many
        // timelines can take minutes to enumerate. The watchdog stops such a search.
        let best = std::thread::scope(|sc| {
            sc.spawn(|| {
                let t0 = Instant::now();
                while !finished.load(Ordering::Relaxed) {
                    if t0.elapsed() >= limit {
                        timed_out.store(true, Ordering::Relaxed);
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let b = self.ab.find_best_move(s, &limits, &stop, &mut |l| {
                if trace {
                    eprintln!("    info {}", l.chars().take(160).collect::<String>());
                }
                infos.push(l)
            });
            finished.store(true, Ordering::Relaxed);
            b
        });
        if timed_out.load(Ordering::Relaxed) {
            self.timeouts += 1;
            eprintln!("search stopped after {:.0}s ({} nodes asked)", limit.as_secs_f64(), nodes);
        }
        self.ab.set_root_exclude(&[]);
        let mut lines: Vec<(i32, usize, Line)> = Vec::new();
        let mut by_depth: Vec<(i32, String)> = Vec::new();
        for info in &infos {
            if let Some((depth, k, line)) = parse_info(info) {
                if k <= 1 {
                    by_depth.push((depth, line.action.clone()));
                }
                lines.push((depth, k.max(1), line));
            }
        }
        // The deepest depth's lines, by MultiPV index.
        let top = lines.iter().map(|l| l.0).max().unwrap_or(0);
        let mut last: Vec<(usize, Line)> = lines.into_iter().filter(|l| l.0 == top).map(|l| (l.1, l.2)).collect();
        last.sort_by_key(|l| l.0);
        last.dedup_by_key(|l| l.0);
        let mut out: Vec<Line> = last.into_iter().map(|l| l.1).collect();
        // A forced or book action reports no line: the engine's answer is the line.
        if out.is_empty()
            && let Some(a) = best
        {
            let action = a.moves().iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ");
            out.push(Line { score: score_of(self.ab.last_score(), self.ab.last_proven()), pv: vec![action.clone()], action });
        }
        Searched { lines: out, by_depth }
    }
}

/// The longest a search of `nodes` may take: far above its usual time (an ordinary position
/// searches 20k+ nodes a second), so only a stuck node trips it.
fn search_limit(nodes: u64) -> Duration {
    let base: u64 = std::env::var("PUZZLEGEN_SEARCH_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(30);
    Duration::from_secs(base + nodes / 20_000)
}

fn score_of(internal: i32, proven: bool) -> i32 {
    let mate = kairos::engine::ab::MATE;
    if proven && internal.abs() > mate - 1000 {
        let n = (mate - internal.abs() + 1) / 2;
        return if internal > 0 { MATE_CP - n } else { -(MATE_CP - n) };
    }
    kairos::engine::report_cp(internal)
}

/// (depth, MultiPV index (0: none), line) of an `info` line with a score and a pv.
fn parse_info(info: &str) -> Option<(i32, usize, Line)> {
    let t: Vec<&str> = info.split_whitespace().collect();
    let at = |k: &str| t.iter().position(|w| *w == k);
    let depth: i32 = t.get(at("depth")? + 1)?.parse().ok()?;
    let k: usize = at("multipv").and_then(|i| t.get(i + 1)?.parse().ok()).unwrap_or(0);
    let si = at("score")?;
    let score = match (*t.get(si + 1)?, t.get(si + 2)?) {
        ("cp", v) => v.parse().ok()?,
        ("mate", v) => {
            let n: i32 = v.parse().ok()?;
            if n > 0 || *v == "+0" { MATE_CP - n } else { -(MATE_CP + n) }
        }
        _ => return None,
    };
    let pi = at("pv")?;
    let action: Vec<&str> = t[pi + 1..].iter().take_while(|w| **w != "submit").copied().collect();
    if action.is_empty() {
        return None;
    }
    let pv: Vec<String> = t[pi + 1..].split(|w| *w == "submit").map(|a| a.join(" ")).filter(|a| !a.is_empty()).collect();
    Some((depth, k, Line { score, action: action.join(" "), pv }))
}

/// A move of an action's text ("(0T5)b3(0T1)f7", "(0T2)h7h8N").
fn parse_move(tok: &str) -> Option<FullMove> {
    let core = tok.trim_end_matches(|c: char| c.is_ascii_alphabetic() && c.is_ascii_uppercase());
    FullMove::parse(core).ok()
}

fn action_moves(action: &str) -> Vec<(String, FullMove)> {
    action.split_whitespace().filter_map(|t| parse_move(t).map(|m| (t.to_string(), m))).collect()
}

/// `s` after `action` (and its submit), if legal. A move from or onto a board that does not
/// exist is no action (the rules would panic on it): a trimmed action can lose the move that
/// made a timeline another of its moves plays on.
fn play(s: &State, action: &str) -> Option<State> {
    let mut t = s.clone();
    let player = t.get_present().1;
    for tok in action.split_whitespace() {
        let m = parse_move(tok)?;
        if t.get_board_ptr(m.from.l(), m.from.t(), player).is_none() || t.get_board_ptr(m.to.l(), m.to.t(), player).is_none() {
            return None;
        }
        apply_uci_moves(&mut t, tok).ok()?;
    }
    apply_uci_moves(&mut t, "submit").ok()?;
    // The mover may not leave a royal capturable.
    if t.royal_capturable(t.get_present().1) {
        return None;
    }
    Some(t)
}

/// The key moves of `best` (the moves every other idea lacks) and the best score without one,
/// or None when some other idea wins as well.
fn key_moves(e: &mut Engine, s: &State, best: &Line, nodes: u64) -> Option<(Vec<String>, Option<i32>)> {
    let moves = action_moves(&best.action);
    if moves.is_empty() {
        return None;
    }
    let mut keys = Vec::new();
    let mut runner: Option<i32> = None;
    for (tok, fm) in &moves {
        let r = e.search(s, nodes, 1, &[*fm]);
        let without = r.lines.first().map(|l| l.score);
        if std::env::var_os("PUZZLEGEN_DEBUG").is_some() {
            eprintln!("  key? {} best {} | without it {:?}: {:?}", tok, best.score, without, r.lines.first().map(|l| &l.action));
        }
        // Without this move the side to move has no action at all, or one that fails.
        let fails = match without {
            None => true,
            Some(w) => !valid_pair(best.score, w),
        };
        if fails {
            keys.push(tok.clone());
            runner = Some(runner.map_or(without.unwrap_or(-MATE_CP), |r: i32| r.max(without.unwrap_or(-MATE_CP))));
        }
    }
    if keys.is_empty() {
        return None;
    }
    Some((keys, runner))
}

/// Whether `other` keeps what `best` achieves (a second idea): both win, or both hold.
fn valid_pair(best: i32, other: i32) -> bool {
    !valid(best, Some(other))
}

/// Whether `action` plays every one of `keys`.
fn plays_keys(action: &str, keys: &[String]) -> bool {
    let a: Vec<FullMove> = action_moves(action).into_iter().map(|m| m.1).collect();
    keys.iter().all(|k| parse_move(k).is_some_and(|m| a.contains(&m)))
}

// ---------------------------------------------------------------------------
// stages 2-3: verify and cook
// ---------------------------------------------------------------------------

mod rej {
    use std::sync::atomic::{AtomicUsize, Ordering};
    pub const BAD_POSITION: usize = 0;
    pub const SCREENED: usize = 1;
    pub const WEAK: usize = 2;
    pub const NOT_ONLY: usize = 3;
    pub const COOK_FAILED: usize = 4;
    pub const TRIVIAL: usize = 5;
    pub const UNSOUND: usize = 6;
    pub const TIMEOUT: usize = 7;
    pub const OK: usize = 8;
    pub const N: usize = 9;
    pub static COUNTS: [AtomicUsize; N] = [const { AtomicUsize::new(0) }; N];
    pub static SRC_SEEN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    pub static SRC_OK: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    pub fn hit(k: usize) {
        COUNTS[k].fetch_add(1, Ordering::Relaxed);
    }
    pub fn report() {
        const NAMES: [&str; N] = [
            "position filtered",
            "screened out (shallow)",
            "best move neither wins nor holds",
            "another idea also works",
            "cook produced nothing",
            "trivial recapture",
            "failed soundness check",
            "a search was stopped (stuck)",
            "accepted",
        ];
        println!("\ncandidate outcomes:");
        for (i, n) in NAMES.iter().enumerate() {
            println!("  {:<34}{:>8}", n, COUNTS[i].load(Ordering::Relaxed));
        }
        println!("  by source (seen / kept):");
        for (i, n) in ["turning_point", "mate_shot", "missed_save", "final_mate"].iter().enumerate() {
            let ok = SRC_OK[i].load(Ordering::Relaxed);
            let seen = SRC_SEEN[i].load(Ordering::Relaxed);
            println!("    {n:<16}{seen:>8}{ok:>8}  {:>5.1}%", if seen > 0 { 100.0 * ok as f64 / seen as f64 } else { 0.0 });
        }
    }
}

/// A solver turn of the forced line: the action shown and its key moves.
struct Turn {
    action: String,
    keys: Vec<String>,
}

struct Cooked {
    /// Solver and defender actions alternately, the solver's first.
    line: Vec<String>,
    keys: Vec<Vec<String>>,
    final_score: i32,
    ends_in_mate: bool,
    /// Win-chance gap between the answer and the best other idea at the start.
    root_margin: f64,
    /// Legal defender actions at each defender turn (capped).
    defender_replies: Vec<usize>,
}

/// The solver's verified turn in `s`, or None where the line stops being forced. `win`: the
/// puzzle is a win, so every turn must keep winning (else every turn must hold). A mate in one
/// with several mating actions ends the line with no key moves: any mate is the answer.
fn solver_turn(e: &mut Engine, s: &State, win: bool, nodes: u64, key_nodes: u64) -> Option<(Turn, i32, Option<i32>)> {
    let r = e.search(s, nodes, 1, &[]);
    let best = r.lines.first()?.clone();
    if !valid(best.score, None) || win != wins(best.score) {
        return None;
    }
    match key_moves(e, s, &best, key_nodes) {
        Some((keys, runner)) if valid(best.score, runner) => Some((Turn { action: best.action, keys }, best.score, runner)),
        _ if best.score == MATE_CP - 1 => Some((Turn { action: best.action, keys: Vec::new() }, best.score, None)),
        _ => None,
    }
}

fn cook(e: &mut Engine, start: &State, solver: bool, win: bool, any_mate: bool, cfg: &Cfg, deadline: Instant) -> Option<Cooked> {
    let mut s = start.clone();
    let mut line: Vec<String> = Vec::new();
    let mut keys: Vec<Vec<String>> = Vec::new();
    let mut had_choice: Vec<bool> = Vec::new();
    let mut defender_replies = Vec::new();
    let mut root_margin = 1.0f64;
    let mut final_score = 0;
    let mut ends_in_mate = false;
    let mut seen: HashSet<u64> = HashSet::new();
    seen.insert(s.hash());
    while Instant::now() < deadline {
        if let Some(in_check) = mated(&s) {
            ends_in_mate = in_check && s.get_present().1 != solver;
            break;
        }
        if s.get_present().1 == solver {
            let Some((turn, score, runner)) = solver_turn(e, &s, win, cfg.cook_nodes, cfg.key_nodes) else { break };
            // The first turn is the puzzle itself: several mates in one is no puzzle.
            if line.is_empty() && turn.keys.is_empty() && !any_mate {
                return None;
            }
            if line.is_empty() {
                root_margin = runner.map_or(2.0, |r| (win_chances(score) - win_chances(r)).clamp(0.0, 2.0));
            }
            final_score = score;
            had_choice.push(count_actions(&s, 2) > 1);
            let Some(next) = play(&s, &turn.action) else { break };
            line.push(turn.action);
            keys.push(turn.keys);
            s = next;
        } else {
            defender_replies.push(count_actions(&s, REPLY_COUNT_CAP));
            let r = e.search(&s, cfg.defend_nodes, 3, &[]);
            let Some(top) = r.lines.first().cloned() else { break };
            // Among replies as good as the best, show one that leaves the solver a single idea.
            let mut choice = top.action.clone();
            for l in &r.lines {
                if win_chances(top.score) - win_chances(l.score) > DEFENCE_WINDOW {
                    break;
                }
                let Some(after) = play(&s, &l.action) else { continue };
                if mated(&after).is_some() || solver_turn(e, &after, win, cfg.cook_nodes / 2, cfg.key_nodes / 2).is_some() {
                    choice = l.action.clone();
                    break;
                }
            }
            let Some(next) = play(&s, &choice) else { break };
            line.push(choice);
            s = next;
        }
        if !seen.insert(s.hash()) {
            return None;
        }
    }
    if !ends_in_mate && let Some(true) = mated(&s) {
        ends_in_mate = s.get_present().1 != solver;
    }
    // An odd length (the solver plays last), without a trailing solver action that had no
    // alternative; a mating action is never filler.
    loop {
        if !line.is_empty() && line.len().is_multiple_of(2) {
            line.pop();
            ends_in_mate = false;
            continue;
        }
        if !ends_in_mate && line.len() > 1 && !had_choice.get((line.len() - 1) / 2).copied().unwrap_or(true) {
            line.pop();
            keys.pop();
            line.pop();
            continue;
        }
        break;
    }
    keys.truncate(line.len().div_ceil(2));
    if line.is_empty() {
        return None;
    }
    let line = trim_line(e, start, &line, &keys, win, cfg);
    Some(Cooked { line, keys, final_score, ends_in_mate, root_margin, defender_replies })
}

/// `start` after every action of `line`, if all are legal.
fn replay(start: &State, line: &[String]) -> Option<State> {
    let mut s = start.clone();
    for a in line {
        s = play(&s, a)?;
    }
    Some(s)
}

/// The line without the moves it does not need. In 5D an action may also move on boards that
/// need no move (an inactive timeline, one ahead of the present); the engine's line often does,
/// for nothing. Each such move (never a key move) is dropped when the line still plays out the
/// same without it (`line_holds`): a move that, say, keeps the present back or blocks a check
/// stays. The defender's actions are trimmed the same way.
fn trim_line(e: &mut Engine, start: &State, line: &[String], keys: &[Vec<String>], win: bool, cfg: &Cfg) -> Vec<String> {
    let mut out = line.to_vec();
    let Some(end) = replay(start, &out) else { return out };
    let mate_end = mated(&end) == Some(true);
    for k in 0..out.len() {
        let ks: &[String] = if k % 2 == 0 { keys.get(k / 2).map_or(&[], |v| v.as_slice()) } else { &[] };
        let toks: Vec<String> = out[k].split_whitespace().map(String::from).collect();
        for t in toks.iter().filter(|t| !ks.contains(t)) {
            let rest: Vec<&str> = out[k].split_whitespace().filter(|x| x != t).collect();
            if rest.is_empty() {
                continue;
            }
            let mut trial = out.clone();
            trial[k] = rest.join(" ");
            if line_holds(e, start, &trial, keys, win, mate_end, k, cfg) {
                out = trial;
            }
        }
    }
    out
}

/// Whether `line` (changed at action `from`) still is the puzzle: every action legal, the same
/// end (the mate, or still winning or holding), and every later solver turn the same idea (the
/// engine's answer there has the stored key moves, as `same_next`).
#[allow(clippy::too_many_arguments)]
fn line_holds(e: &mut Engine, start: &State, line: &[String], keys: &[Vec<String>], win: bool, mate_end: bool, from: usize, cfg: &Cfg) -> bool {
    let mut states = Vec::with_capacity(line.len());
    let mut s = start.clone();
    for a in line {
        states.push(s.clone());
        let Some(n) = play(&s, a) else { return false };
        s = n;
    }
    if mate_end {
        if mated(&s) != Some(true) {
            return false;
        }
    } else {
        // The solver played last: the defender is to move.
        let Some(sc) = after_score(e, &s, cfg.key_nodes) else { return false };
        if if win { !wins(sc) } else { sc < HOLD_FLOOR } {
            return false;
        }
    }
    for j in (from + 1..line.len()).filter(|j| j % 2 == 0) {
        let Some(ks) = keys.get(j / 2).filter(|ks| !ks.is_empty()) else { continue };
        let same = solver_turn(e, &states[j], win, cfg.cook_nodes / 2, cfg.key_nodes / 2)
            .is_some_and(|t| t.0.keys.len() == ks.len() && ks.iter().all(|k| t.0.keys.contains(k)));
        if !same {
            return false;
        }
    }
    true
}

/// Walk the start back while the solver's earlier turn is already the only winning idea.
fn rewind(e: &mut Engine, c: &Cand, win: bool, cfg: &Cfg, deadline: Instant) -> usize {
    let mut ply = c.ply;
    for _ in 0..MAX_REWIND {
        if ply < 2 || Instant::now() >= deadline {
            break;
        }
        let Some(s) = state_at(&c.game, ply - 2) else { break };
        if solver_turn(e, &s, win, cfg.verify_nodes, cfg.key_nodes).is_none_or(|t| t.0.keys.is_empty()) {
            break;
        }
        ply -= 2;
    }
    ply
}

/// Moves of `action` that capture, with the square (line, xy) they land on.
fn captures(s: &State, action: &str) -> Vec<(i32, i32)> {
    let player = s.get_present().1;
    action_moves(action)
        .into_iter()
        .filter(|(_, m)| s.get_board_ptr(m.to.l(), m.to.t(), player).is_some_and(|b| b.hostile(player) & pmask(m.to.xy()) != 0))
        .map(|(_, m)| (m.to.l(), m.to.xy()))
        .collect()
}

/// The answer is only "take it back": the opponent's last action captured on a square, the key
/// move recaptures there, and it is the whole puzzle or the only piece that can.
fn trivial_recapture(g: &Game, ply: usize, start: &State, key: &[String], plies: usize) -> bool {
    if ply == 0 || key.len() != 1 {
        return false;
    }
    let Some(prev) = state_at(g, ply - 1) else { return false };
    let taken = captures(&prev, &g.actions[ply - 1]);
    let Some(m) = parse_move(&key[0]) else { return false };
    if !taken.contains(&(m.to.l(), m.to.xy())) || m.from.tl() != m.to.tl() {
        return false;
    }
    let player = start.get_present().1;
    let Some(b) = start.get_board_ptr(m.to.l(), m.to.t(), player) else { return false };
    let takers = (b.attacks_to(m.to.xy()) & b.hostile(!player)).count_ones();
    takers < 2 || plies == 1
}

/// Every action of the line is legal where it is played, and a claimed mate is one.
fn line_is_sound(start: &State, line: &[String], ends_in_mate: bool) -> bool {
    let mut s = start.clone();
    for a in line {
        match play(&s, a) {
            Some(n) => s = n,
            None => return false,
        }
    }
    !ends_in_mate || mated(&s) == Some(true)
}

// ---------------------------------------------------------------------------
// stage 4: 5D features, rating, themes
// ---------------------------------------------------------------------------

/// How a move moves through the multiverse.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    /// On its own board.
    Physical,
    /// To another timeline's latest board (no new timeline).
    Jump,
    /// To a past board: a new timeline branches off.
    Branch,
}

fn kind_of(s: &State, m: &FullMove) -> Kind {
    if m.from.tl() == m.to.tl() {
        Kind::Physical
    } else if s.get_timeline_end(m.to.l()) == (m.to.t(), s.get_present().1) {
        Kind::Jump
    } else {
        Kind::Branch
    }
}

/// How hard one key move is to FIND (0 writes itself, ~1.2 has to be seen); the 5D reading
/// cost is `visibility`'s.
fn find_difficulty(s: &State, m: &FullMove, gives_check: bool, prev_capture: Option<(i32, i32)>, choices: usize) -> f64 {
    if choices <= 1 {
        return 0.0;
    }
    let player = s.get_present().1;
    let Some(src) = s.get_board_ptr(m.from.l(), m.from.t(), player) else { return 1.0 };
    let Some(dst) = s.get_board_ptr(m.to.l(), m.to.t(), player) else { return 1.0 };
    let mover = src.kind(m.from.xy());
    let victim = if dst.hostile(player) & pmask(m.to.xy()) != 0 { dst.kind(m.to.xy()) } else { NO_PIECE };
    if victim != NO_PIECE && prev_capture == Some((m.to.l(), m.to.xy())) && m.from.tl() == m.to.tl() {
        return 0.15;
    }
    if victim != NO_PIECE {
        let (vv, av) = (value(victim), value(mover).max(100));
        let defended = dst.attacks_to(m.to.xy()) & dst.hostile(player) != 0;
        if !defended {
            return if vv >= 300 { 0.20 } else { 0.40 };
        }
        if vv > av + 100 {
            return 0.55;
        }
        if vv + 100 < av {
            return if gives_check { 0.65 } else { 1.20 };
        }
        return 0.85;
    }
    if gives_check { 0.60 } else { 1.0 }
}

/// The 5D reading cost of a move: a travel is the move a player does not look for, more so
/// the further back in time or across timelines it reaches, and most when it branches.
fn visibility(m: &FullMove, kind: Kind) -> f64 {
    let (dx, dy) = ((m.to.x() - m.from.x()).abs(), (m.to.y() - m.from.y()).abs());
    let (dt, dl) = ((m.to.t() - m.from.t()).abs(), (m.to.l() - m.from.l()).abs());
    let board_reach = ((dx.max(dy).max(1) as f64).log2() / 3.0).clamp(0.0, 1.0);
    let multiverse_reach = (((dt + dl).max(1) as f64).log2() / 3.0).clamp(0.0, 1.0);
    match kind {
        Kind::Physical => 1.0 + 0.30 * board_reach,
        Kind::Jump => 1.30 + 0.20 * multiverse_reach,
        Kind::Branch => 1.55 + 0.30 * multiverse_reach,
    }
}

/// The board a move's piece stands on after the action (the latest board of its line, or of
/// the timeline it created).
fn landing_board(before: &State, after: &State, m: &FullMove) -> Option<Board> {
    let mover = before.get_present().1;
    let (lo0, hi0) = before.get_lines_range();
    let (lo1, hi1) = after.get_lines_range();
    let mut lines: Vec<i32> = vec![m.to.l()];
    lines.extend((lo1..lo0).chain(hi0 + 1..=hi1));
    for l in lines {
        let (t, c) = after.get_timeline_end(l);
        if let Some(b) = after.get_board_ptr(l, t, c)
            && b.hostile(!mover) & pmask(m.to.xy()) != 0
            && (l == m.to.l() || l < lo0 || l > hi0)
        {
            return Some(*b);
        }
    }
    None
}

/// A double attack by the piece on `at` of `b` (it belongs to `side`): two or more targets
/// worth taking (royal, more valuable, or undefended), weighted by worth and how far apart.
fn fork_strength(b: &Board, at: i32, side: bool, move_reach: f64) -> f64 {
    let mine = value(b.kind(at)).max(100);
    let mut targets: Vec<(i32, i32)> = Vec::new();
    for sq in marked_pos(b.hostile(side)) {
        if b.attacks_to(sq) & pmask(at) == 0 {
            continue;
        }
        let v = if b.royal() & pmask(sq) != 0 { 1000 } else { value(b.kind(sq)) };
        let defended = b.attacks_to(sq) & b.hostile(!side) != 0;
        if b.royal() & pmask(sq) != 0 || !defended || v > mine {
            targets.push((sq, v));
        }
    }
    if targets.len() < 2 {
        return 0.0;
    }
    targets.sort_by_key(|t| std::cmp::Reverse(t.1));
    let worth = ((targets[0].1 + targets[1].1) as f64 / 1800.0).clamp(0.0, 1.0);
    let apart = targets.iter().flat_map(|a| targets.iter().map(move |c| ((a.0 & 7) - (c.0 & 7)).abs().max((a.0 >> 3) - (c.0 >> 3)).abs())).max().unwrap_or(0);
    worth * (0.45 + 0.25 * move_reach + 0.30 * (apart as f64 / 7.0).clamp(0.0, 1.0))
}

/// Checks the side to move faces in `s`, by plane: (on the board, through time or timelines).
fn check_planes(s: &State) -> (bool, bool) {
    let stm = s.get_present().1;
    let checks = CheckPosition::for_phantom(s).checks(!stm, true);
    let physical = checks.iter().any(|m| m.from.tl() == m.to.tl());
    let superphysical = checks.iter().any(|m| m.from.tl() != m.to.tl());
    (physical, superphysical)
}

/// Candidate moves (one board's move, physical or a travel) the side to move has in `s`, and
/// how many of them capture or give check on their own board.
fn semimoves(s: &State) -> (usize, usize) {
    let (info, _) = HcInfo::build_hc(s);
    let defender = !s.get_present().1;
    let fba = info.first_branch_axis();
    let (mut all, mut forcing) = (0usize, 0usize);
    for n in 0..info.dimension().min(fba + 1) {
        for i in 1..info.axis_len(n) {
            match info.entry(n, i as u32) {
                Entry::Physical { b, victim, .. } => {
                    all += 1;
                    if *victim != NO_PIECE || has_physical_check(b, defender) {
                        forcing += 1;
                    }
                }
                Entry::Arriving { victim, .. } => {
                    all += 1;
                    if *victim != NO_PIECE {
                        forcing += 1;
                    }
                }
                _ => {}
            }
        }
    }
    (all, forcing)
}

// ---------------------------------------------------------------------------
// stage 4b: what a person has to see (sight)
// ---------------------------------------------------------------------------

/// Longest enumeration of a position's actions for its mates.
const SIGHT_SECS: f64 = 1.5;
/// Most mates of a position compared for the simplest.
const SIGHT_MATES: usize = 400;
/// Nodes to find the mate that the key moves of a mating action force next turn.
const KEYS_MATE_NODES: u64 = 60_000;

/// What finding one action takes from a person: which of its moves matter, where its check comes
/// from, and what looks right but is not. Taken from the answer itself, never from the engine's
/// effort: a search tries every travel and check as a matter of course, people do not.
#[derive(Clone, Default, Debug, PartialEq)]
struct Sight {
    /// The moves that matter and the most demanding kind among them (0 board, 1 jump, 2 branch).
    keys: usize,
    travel: usize,
    /// A check on the king's own board, and whether that board alone looks like checkmate.
    own_check: bool,
    looks_mate: bool,
    /// Checks from another board: how near the nearest is (turns plus timelines), whether one
    /// comes from a piece that did not move, and whether one hits a king in the past.
    cross_reach: i32,
    unmoved: bool,
    past_king: bool,
    /// Ends the game; then the defender's travels that had to be ruled out.
    mate: bool,
    escapes: usize,
    /// Checks that look like checkmate on their board and are not; all the checks that fail.
    fake_mates: usize,
    failing_checks: usize,
    /// Boards to play, timelines in play, moves to choose from and the travels among them.
    boards: usize,
    lines: usize,
    choices: usize,
    travel_choices: usize,
    /// All actions tried and how many of them mate (0: not counted).
    actions: usize,
    mates: usize,
}

/// Moves of the side to move, one board's each: (all, travels).
fn semimove_kinds(s: &State) -> (usize, usize) {
    let (info, _) = HcInfo::build_hc(s);
    let (mut all, mut travels) = (0, 0);
    for n in 0..info.dimension().min(info.first_branch_axis() + 1) {
        for i in 1..info.axis_len(n) {
            match info.entry(n, i as u32) {
                Entry::Physical { .. } => all += 1,
                Entry::Arriving { .. } => {
                    all += 1;
                    travels += 1;
                }
                _ => {}
            }
        }
    }
    (all, travels)
}

/// Whether a board on which the side to move is in check leaves it no move there: checkmate, to
/// someone looking at that board alone.
fn board_looks_mated(s: &State, l: i32) -> bool {
    let (info, _) = HcInfo::build_hc(s);
    let Some(n) = info.line_to_axis(l) else { return false };
    !(1..info.axis_len(n)).any(|i| matches!(info.entry(n, i as u32), Entry::Physical { .. }))
}

/// The checks of `after` and where they come from, for the action `moves` of `before`.
fn sight_of(before: &State, moves: &[FullMove], keys: &[FullMove], after: &State) -> Sight {
    let mut f = Sight { keys: keys.len().max(1), ..Default::default() };
    f.travel = keys.iter().map(|m| kind_of(before, m) as usize).max().unwrap_or(0);
    let ph = after.phantom();
    let attacker = !after.get_present().1;
    let mut reach = i32::MAX;
    for m in CheckPosition::for_phantom(after).checks(attacker, true) {
        if m.from.tl() == m.to.tl() {
            f.own_check = true;
            f.looks_mate |= board_looks_mated(after, m.to.l());
        } else {
            reach = reach.min((m.from.t() - m.to.t()).abs() + (m.from.l() - m.to.l()).abs());
            f.unmoved |= !moves.iter().any(|a| a.to.xy() == m.from.xy());
        }
        f.past_king |= m.to.t() < ph.get_timeline_end(m.to.l()).0;
    }
    f.cross_reach = if reach == i32::MAX { 0 } else { reach };
    f
}

/// The position's part of `Sight`.
fn sight_board(s: &State, f: &mut Sight) {
    let present = s.get_present();
    let (amin, amax) = s.get_active_range();
    f.boards = (amin..=amax).filter(|&l| s.get_timeline_end(l) == present).count();
    f.lines = (amax - amin + 1) as usize;
    (f.choices, f.travel_choices) = semimove_kinds(s);
}

/// The easiest checkmate of `s` to see, with the mates and the checks that fail counted; None
/// when no action tried in time mates. `known` is tried first.
fn sight_mate(s: &State, known: &[FullMove]) -> Option<(Vec<FullMove>, Sight)> {
    use kairos::core::action::Action;
    use std::collections::HashMap;
    let t0 = Instant::now();
    let mut mates: Vec<(Vec<FullMove>, State)> = Vec::new();
    // How often the rest of an action mates without one of its moves: (tried, mates).
    let mut rest: HashMap<Vec<String>, (u32, u32)> = HashMap::new();
    let without = |v: &[FullMove], k: usize| -> Vec<String> {
        let mut r: Vec<String> = v.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, m)| m.to_string()).collect();
        r.sort();
        r
    };
    let (mut actions, mut checks, mut all_mates, mut fakes) = (0usize, 0usize, 0usize, HashSet::new());
    let mut seen_known = known.is_empty();
    let (info, ss) = HcInfo::build_hc(s);
    for a in info.search(s, ss) {
        if t0.elapsed().as_secs_f64() > SIGHT_SECS {
            break;
        }
        let v = a.as_slice().to_vec();
        let Some(c) = s.can_apply_action(&Action::from_seq(&a, s)) else { continue };
        actions += 1;
        let check = c.has_phantom_check();
        let mate = check && count_actions(&c, 1) == 0;
        for k in 0..v.len() {
            let e = rest.entry(without(&v, k)).or_default();
            e.0 += 1;
            e.1 += mate as u32;
        }
        checks += check as usize;
        if mate {
            all_mates += 1;
            seen_known |= v.len() == known.len() && known.iter().all(|m| v.contains(m));
            if mates.len() < SIGHT_MATES {
                mates.push((v, c));
            }
        } else if check && fakes.len() < 50 {
            let looks = CheckPosition::for_phantom(&c).checks(!c.get_present().1, true).into_iter().find(|m| m.from.tl() == m.to.tl() && board_looks_mated(&c, m.to.l()));
            if let Some(m) = looks {
                fakes.insert((m.from.l(), m.from.xy(), m.to.xy()));
            }
        }
    }
    if !seen_known && let Some(c) = play(s, &known.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")) && mated(&c) == Some(true) {
        mates.push((known.to_vec(), c));
        all_mates += 1;
        actions += 1;
    }
    let mut board = Sight::default();
    sight_board(s, &mut board);
    let mut best: Option<(f64, Vec<FullMove>, Sight, State)> = None;
    for (v, c) in mates {
        // A move is only filler when many others in its place mate too, and so does the action
        // without it, where that is legal: a jump that makes a spare timeline is needed even when
        // several such jumps would do.
        let filler = |k: usize| {
            let r = without(&v, k);
            let alone: Vec<String> = v.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, m)| m.to_string()).collect();
            rest.get(&r).is_some_and(|r| r.1 * 3 >= r.0.max(1)) && (alone.is_empty() || play(s, &alone.join(" ")).is_none_or(|c| mated(&c) == Some(true)))
        };
        let mut keys: Vec<FullMove> = v.iter().enumerate().filter(|(k, _)| !filler(*k)).map(|(_, m)| *m).collect();
        if keys.is_empty() {
            keys.push(v[0]);
        }
        let mut f = sight_of(s, &v, &keys, &c);
        (f.mate, f.boards, f.lines, f.choices, f.travel_choices) = (true, board.boards, board.lines, board.choices, board.travel_choices);
        (f.fake_mates, f.failing_checks, f.actions, f.mates) = (fakes.len(), checks - all_mates.min(checks), actions, all_mates);
        let cost = sight_cost(&f);
        if std::env::var_os("PUZZLEGEN_DEBUG").is_some() {
            eprintln!("  mate {cost:.0} keys {:?} of {:?}", keys.iter().map(|m| m.to_string()).collect::<Vec<_>>(), v.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        }
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, v, f, c));
        }
    }
    let (_, v, mut f, c) = best?;
    f.escapes = semimove_kinds(&c).1;
    Some((v, f))
}

/// The smallest legal part of the mating action `moves` that keeps `keys` and does not mate, and the
/// mate it forces next turn: what each of the two takes to see. None when it forces none so soon.
fn keys_then_mate(e: &mut Engine, s: &State, moves: &[FullMove], keys: &[FullMove]) -> Option<Vec<Sight>> {
    let rest: Vec<usize> = (0..moves.len()).filter(|&i| !keys.contains(&moves[i])).collect();
    let mut parts: Vec<u32> = (0..1u32 << rest.len().min(8)).collect();
    parts.sort_by_key(|b| b.count_ones());
    for b in parts {
        let part: Vec<FullMove> =
            moves.iter().enumerate().filter(|(i, _)| rest.iter().position(|r| r == i).is_none_or(|k| b >> k & 1 == 1)).map(|(_, m)| *m).collect();
        let Some(c) = play(s, &part.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")) else { continue };
        if mated(&c).is_some() {
            continue;
        }
        let r = e.search(&c, KEYS_MATE_NODES, 1, &[]).lines.first().cloned()?;
        if r.score != -(MATE_CP - 1) {
            continue;
        }
        let next = play(&c, &r.action)?;
        let mut f = sight_of(s, &part, keys, &c);
        sight_board(s, &mut f);
        return Some(vec![f, sight_mate(&next, &[])?.1]);
    }
    None
}

/// The sight of every solver step of a line.
fn sight_line(e: &mut Engine, start: &State, line: &[String], keys: &[Vec<String>]) -> Option<Vec<Sight>> {
    let mut s = start.clone();
    let mut out = Vec::new();
    for (k, action) in line.iter().enumerate() {
        let after = play(&s, action)?;
        if k % 2 == 0 {
            let moves: Vec<FullMove> = action_moves(action).into_iter().map(|m| m.1).collect();
            let ks: Vec<FullMove> = keys.get(k / 2).map(|v| v.iter().filter_map(|t| parse_move(t)).collect()).unwrap_or_default();
            if !ks.is_empty() && k + 1 == line.len() && mated(&after) == Some(true) {
                // The key moves decide the game, the rest of the action may only make it mate
                // sooner: a person can do either, so the easier of the two counts.
                let mut now = out.clone();
                now.push(sight_mate(&s, &moves)?.1);
                let later = keys_then_mate(e, &s, &moves, &ks).map(|v| out.iter().cloned().chain(v).collect::<Vec<_>>());
                return Some(match later {
                    Some(l) if steps_cost(&l) < steps_cost(&now) => l,
                    _ => now,
                });
            }
            out.push(if ks.is_empty() {
                sight_mate(&s, &moves)?.1
            } else {
                let mut f = sight_of(&s, &moves, &ks, &after);
                sight_board(&s, &mut f);
                f.mate = mated(&after) == Some(true);
                f
            });
        }
        s = after;
    }
    Some(out)
}

fn sight_json(f: &Sight) -> Json {
    obj![
        ("keys", f.keys),
        ("travel", f.travel),
        ("own_check", f.own_check),
        ("looks_mate", f.looks_mate),
        ("cross_reach", f.cross_reach),
        ("unmoved", f.unmoved),
        ("past_king", f.past_king),
        ("mate", f.mate),
        ("escapes", f.escapes),
        ("fake_mates", f.fake_mates),
        ("failing_checks", f.failing_checks),
        ("boards", f.boards),
        ("lines", f.lines),
        ("choices", f.choices),
        ("travel_choices", f.travel_choices),
        ("actions", f.actions),
        ("mates", f.mates),
    ]
}

fn sight_from_json(j: &Json) -> Sight {
    let u = |k: &str| j.get(k).int().unwrap_or(0) as usize;
    let b = |k: &str| j.get(k).bool().unwrap_or(false);
    Sight {
        keys: u("keys"),
        travel: u("travel"),
        own_check: b("own_check"),
        looks_mate: b("looks_mate"),
        cross_reach: u("cross_reach") as i32,
        unmoved: b("unmoved"),
        past_king: b("past_king"),
        mate: b("mate"),
        escapes: u("escapes"),
        fake_mates: u("fake_mates"),
        failing_checks: u("failing_checks"),
        boards: u("boards"),
        lines: u("lines"),
        choices: u("choices"),
        travel_choices: u("travel_choices"),
        actions: u("actions"),
        mates: u("mates"),
    }
}

/// Which checkmates people find: for every action a person played in `src` (id, player, human
/// colour, level, position, actions joined by " submit "), whether the position had a checkmate in one, how
/// hard it is to see and whether they played one. One JSON line each into `dst`.
fn human_mates(cfg: &Cfg, src: &Path, dst: &Path) {
    let text = std::fs::read_to_string(src).unwrap_or_default();
    let games: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
    let next = AtomicUsize::new(0);
    let out: Mutex<String> = Mutex::new(String::new());
    let turns = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            sc.spawn(|| {
                let mut e = Engine::new();
                loop {
                    let Some(g) = games.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    let Ok(mut s) = position_from_uci(g[4]) else { continue };
                    for (ply, action) in g[5].split(" submit ").enumerate() {
                        let Some(after) = play(&s, action) else { break };
                        let colour = if s.get_present().1 { "2" } else { "1" };
                        if g[2].contains(colour) {
                            turns.fetch_add(1, Ordering::Relaxed);
                            let found = mated(&after) == Some(true);
                            let known: Vec<FullMove> = if found { action_moves(action).into_iter().map(|m| m.1).collect() } else { Vec::new() };
                            let there = found || e.search(&s, 3000, 1, &[]).lines.first().is_some_and(|l| l.score == MATE_CP - 1);
                            if there && let Some((v, f)) = sight_mate(&s, &known) {
                                let j = obj![
                                    ("game", g[0].to_string()),
                                    ("who", g[1].to_string()),
                                    ("colour", colour.to_string()),
                                    ("level", g[3].to_string()),
                                    ("ply", ply),
                                    ("found", found),
                                    ("best", v.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")),
                                    ("played", action.to_string()),
                                    ("sight", sight_json(&f)),
                                ];
                                let mut o = out.lock().unwrap();
                                j.write(&mut o);
                                o.push('\n');
                            }
                        }
                        s = after;
                    }
                }
            });
        }
    });
    let o = out.into_inner().unwrap();
    println!("{} human turns, {} with a checkmate in one", turns.into_inner(), o.lines().count());
    let _ = std::fs::write(dst, o);
}

/// Rating points a step takes to see. The weights are fitted (scripts/puzzles/fit_rating.py) on
/// what people solved: the site's rated rounds and the checkmates in one people had in real games.
fn sight_cost(f: &Sight) -> f64 {
    let on = |x: bool, w: f64| if x { w } else { 0.0 };
    let log = |n: usize| (n.max(1) as f64).log2();
    // Checkmate that shows on the king's own board: what every chess player knows.
    let plain = f.mate && f.own_check && f.looks_mate;
    [0.0, 116.0, 212.0][f.travel.min(2)]
        + 151.0 * f.keys.saturating_sub(1).min(3) as f64
        + on(!f.own_check && (f.mate || f.cross_reach > 0), 148.0)
        + on(f.mate && f.own_check && !f.looks_mate, 57.0)
        + on(!plain, 37.0 * (f.cross_reach - 1).clamp(0, 6) as f64)
        + 92.0 * log(f.boards)
        + 49.0 * log(f.lines)
        + 26.0 * (log(f.choices) - 5.0).max(0.0)
        + on(f.mate, 9.0 * (log(f.escapes) - 2.0).max(0.0))
        + 38.0 * f.fake_mates.min(2) as f64
        + on(f.mate && f.mates > 0, 20.0 * (8.0 - log(f.mates)).max(0.0))
}

/// Everything about a puzzle's difficulty, stored with it so `--rate-only` re-rates exactly.
#[derive(Clone, Default, Debug)]
struct Features {
    plies: usize,
    ends_in_mate: bool,
    mate_in: i32,
    /// Summed per-key-move find difficulty, weighted by 5D visibility and choice.
    calc_load: f64,
    /// Share of solver actions that check or capture.
    forcing: f64,
    shallow_rank: usize,
    depth_to_find: usize,
    margin: f64,
    mean_replies: f64,
    quiet_key: bool,
    sacrifice: i32,
    /// Active timelines and all timelines at the start; boards the solver must play.
    active_timelines: usize,
    timelines: usize,
    present_boards: usize,
    /// The key action's moves: how many are key, and the most demanding kind among them.
    key_count: usize,
    key_kind: usize,
    /// Solver turns whose key moves include a travel, and timelines the line creates.
    travel_turns: usize,
    branches_created: usize,
    /// Share of solver checks that come only from another board (through time or timelines).
    superphysical_checks: f64,
    /// The mate is delivered across boards.
    superphysical_mate: bool,
    /// Pieces on the boards the key moves start from or land on.
    relevant: usize,
    pieces: u32,
    /// Legal actions and candidate moves at the start (capped), and forcing candidates.
    root_actions: usize,
    candidates: usize,
    forcing_candidates: usize,
    /// Boards the solution's key moves touch, and their widest separation in (time, timeline).
    boards_touched: usize,
    span: i32,
    fork_peak: f64,
    mean_choice: f64,
    /// The idea (`enrich`): the hardest step's find budget, the steps' log2(budget / 250) summed,
    /// what the idea wins (0 nothing within reach, 1 material, 2 mate, 3 a save) and after how
    /// many plies from the start.
    find_nodes: u64,
    find_sum: f64,
    payoff: usize,
    idea_plies: usize,
    enriched: bool,
    /// What a person has to see at each solver step (`sight_line`).
    sight: Vec<Sight>,
}

/// The search-free features of `line` (with its key moves) from `start`.
fn board_features(start: &State, line: &[String], keys: &[Vec<String>]) -> Option<Features> {
    let solver = start.get_present().1;
    let mut f = Features {
        plies: line.len(),
        active_timelines: start.active_timelines(),
        timelines: {
            let (lo, hi) = start.get_lines_range();
            (hi - lo + 1) as usize
        },
        present_boards: {
            let present = start.get_present();
            let (amin, amax) = start.get_active_range();
            (amin..=amax).filter(|&l| start.get_timeline_end(l) == present).count()
        },
        pieces: active_pieces(start),
        ..Default::default()
    };
    let (cands, forcing_cands) = semimoves(start);
    f.candidates = cands;
    f.forcing_candidates = forcing_cands;
    f.root_actions = count_actions(start, ROOT_COUNT_CAP);
    let base_lead = material_lead(start, solver);
    let mut low_lead = base_lead;
    let mut s = start.clone();
    let mut prev_capture: Option<(i32, i32)> = None;
    let mut touched: BTreeSet<(i32, i32)> = BTreeSet::new();
    let mut relevant_lines: BTreeSet<i32> = BTreeSet::new();
    let (mut solver_turns, mut forcing_turns, mut check_turns, mut sp_check_turns) = (0usize, 0usize, 0usize, 0usize);
    let mut fork_by_turn: Vec<f64> = Vec::new();
    let mut choice_sum = 0.0;
    for (k, action) in line.iter().enumerate() {
        let after = play(&s, action)?;
        if k % 2 == 0 {
            let turn_keys = keys.get(k / 2)?;
            let moves: Vec<FullMove> = turn_keys.iter().filter_map(|t| parse_move(t)).collect();
            let (choices, _) = semimoves(&s);
            let choice = ((choices.max(1) as f64).log2() / 7.0).clamp(0.0, 1.0);
            choice_sum += choice;
            // A check only from another board (through time or across timelines): the one a
            // player does not see coming. Checks onto past boards are everywhere in 5D, so one
            // next to an ordinary check on the board does not count.
            let (phys_check, sp_any) = check_planes(&after);
            let sp_check = sp_any && !phys_check;
            let gives_check = after.has_phantom_check();
            let caps = captures(&s, action);
            if gives_check || !caps.is_empty() {
                forcing_turns += 1;
            }
            if gives_check {
                check_turns += 1;
                if sp_check {
                    sp_check_turns += 1;
                }
            }
            let mut turn_load = 0.0;
            let mut traveled = false;
            for m in &moves {
                let kind = kind_of(&s, m);
                f.key_kind = f.key_kind.max(kind as usize);
                traveled |= kind != Kind::Physical;
                turn_load += find_difficulty(&s, m, gives_check, prev_capture, choices) * visibility(m, kind);
                touched.insert((m.from.l(), m.from.t()));
                touched.insert((m.to.l(), m.to.t()));
                relevant_lines.insert(m.from.l());
                relevant_lines.insert(m.to.l());
                if k == 0 {
                    let cap = s.get_board_ptr(m.to.l(), m.to.t(), solver).is_some_and(|b| b.hostile(solver) & pmask(m.to.xy()) != 0);
                    f.quiet_key |= !cap && !gives_check;
                }
                if let Some(b) = landing_board(&s, &after, m) {
                    let reach = ((((m.to.x() - m.from.x()).abs().max((m.to.y() - m.from.y()).abs()) + (m.to.t() - m.from.t()).abs() + (m.to.l() - m.from.l()).abs()).max(1) as f64).log2() / 3.0).clamp(0.0, 1.0);
                    fork_by_turn.push(fork_strength(&b, m.to.xy(), solver, reach));
                }
            }
            // A combination over several boards: each extra key move is another idea to see,
            // and seeing that they work together.
            turn_load += 0.45 * moves.len().saturating_sub(1) as f64;
            f.calc_load += turn_load * (0.25 + 0.75 * choice);
            if traveled {
                f.travel_turns += 1;
            }
            f.key_count = f.key_count.max(moves.len());
            solver_turns += 1;
        }
        let (lo0, hi0) = s.get_lines_range();
        let (lo1, hi1) = after.get_lines_range();
        if k % 2 == 0 {
            f.branches_created += ((hi1 - lo1) - (hi0 - lo0)).max(0) as usize;
        }
        prev_capture = captures(&s, action).first().copied();
        s = after;
        if k % 2 == 0 {
            low_lead = low_lead.min(material_lead(&s, solver));
        }
    }
    if solver_turns == 0 {
        return None;
    }
    f.ends_in_mate = mated(&s) == Some(true) && s.get_present().1 != solver;
    if f.ends_in_mate {
        let (_, sp) = check_planes(&s);
        let (phys, _) = check_planes(&s);
        f.superphysical_mate = sp && !phys;
    }
    f.forcing = forcing_turns as f64 / solver_turns as f64;
    f.superphysical_checks = if check_turns > 0 { sp_check_turns as f64 / check_turns as f64 } else { 0.0 };
    f.sacrifice = (base_lead - low_lead).max(0);
    f.mean_choice = choice_sum / solver_turns as f64;
    f.boards_touched = touched.len();
    let tv: Vec<(i32, i32)> = touched.iter().copied().collect();
    f.span = tv.iter().flat_map(|a| tv.iter().map(move |b| (a.0 - b.0).abs().max((a.1 - b.1).abs()))).max().unwrap_or(0);
    f.relevant = latest_boards(start)
        .iter()
        .filter(|(l, _)| relevant_lines.contains(l))
        .map(|(_, b)| (b.occupied() & !b.wall()).count_ones() as usize)
        .sum();
    // A fork foreseen from the first move is harder than one met on arrival.
    let nf = fork_by_turn.len();
    f.fork_peak = fork_by_turn
        .iter()
        .enumerate()
        .map(|(i, v)| v * (0.55 + 0.45 * if nf < 2 { 1.0 } else { i as f64 / (nf - 1) as f64 }))
        .fold(0.0, f64::max);
    f.mate_in = if f.ends_in_mate { line.len().div_ceil(2) as i32 } else { 0 };
    Some(f)
}

fn n(v: f64, hi: f64) -> f64 {
    (v / hi).clamp(0.0, 1.0)
}

/// The steps of a line together: the hardest in full, a share of the others.
fn steps_cost(steps: &[Sight]) -> f64 {
    let cost: Vec<f64> = steps.iter().map(sight_cost).collect();
    let hardest = cost.iter().copied().fold(0.0, f64::max);
    hardest + 0.30 * (cost.iter().sum::<f64>() - hardest) + 52.0 * steps.len().saturating_sub(1) as f64
}

/// Rating in Elo-like points, from what a person meets solving it: seeing the hardest step
/// (`sight_cost`: travel, moves that must work together, checks from other boards, the boards and
/// timelines to read, answers that look right and fail), a share of the other steps, how much
/// search the moves take, and how far the idea's payoff is. A checkmate that shows on one board
/// is about 530.
fn rating(f: &Features) -> i32 {
    let idea = match f.payoff {
        1 | 2 => 26.0 * f.idea_plies.saturating_sub(1).min(10) as f64,
        3 => 168.0,
        _ => 250.0,
    };
    let r = 400.0
        + steps_cost(&f.sight)
        + if f.quiet_key { 62.0 } else { 0.0 }
        + 50.0 * n(f.sacrifice as f64, 900.0)
        + 30.0 * f.fork_peak
        + 49.0 * (f.find_nodes.max(FIND_LADDER[0]) as f64 / FIND_LADDER[0] as f64).log2()
        + idea;
    ((r / 10.0).round() as i32 * 10).clamp(400, 3200)
}

/// The idea features of a puzzle (`find_nodes`, `find_sum`, `payoff`, `idea_plies`) and the
/// engine's line past it up to the payoff (shown after a solve: how the idea goes on), or None
/// when the line does not replay.
fn enrich(e: &mut Engine, start: &State, line: &[String], keys: &[Vec<String>], win: bool, cfg: &Cfg, f: &mut Features) -> Option<Json> {
    let solver = start.get_present().1;
    // Finding each step.
    let mut s = start.clone();
    let mut found: Vec<u64> = Vec::new();
    for (k, action) in line.iter().enumerate() {
        if k % 2 == 0 {
            let ks = keys.get(k / 2).cloned().unwrap_or_default();
            let n = FIND_LADDER
                .iter()
                .copied()
                .find(|&n| {
                    let r = e.search(&s, n, 1, &[]);
                    r.lines.first().is_some_and(|l| {
                        if ks.is_empty() {
                            play(&s, &l.action).is_some_and(|c| mated(&c) == Some(true))
                        } else {
                            plays_keys(&l.action, &ks)
                        }
                    })
                })
                .unwrap_or(FIND_MISS);
            found.push(n);
        }
        s = play(&s, action)?;
    }
    f.find_nodes = found.iter().copied().max().unwrap_or(FIND_LADDER[0]);
    f.find_sum = found.iter().map(|&n| (n as f64 / FIND_LADDER[0] as f64).log2()).sum();
    // The payoff: a mate, or material won with the solver to move again.
    let lead0 = material_lead(start, solver);
    let reached = |t: &State| -> Option<usize> {
        if mated(t) == Some(true) && t.get_present().1 != solver {
            return Some(2);
        }
        (t.get_present().1 == solver && material_lead(t, solver) - lead0 >= PAYOFF_GAIN).then_some(1)
    };
    let mut payoff: Option<(usize, usize)> = None;
    let mut t = start.clone();
    for (k, a) in line.iter().enumerate() {
        t = play(&t, a)?;
        if let Some(kind) = reached(&t) {
            payoff = Some((kind, k + 1));
            break;
        }
    }
    let mut cont: Vec<String> = Vec::new();
    if payoff.is_none() && mated(&t).is_none() {
        let pv = e.search(&t, cfg.rate_nodes, 1, &[]).lines.first().map(|l| l.pv.clone()).unwrap_or_default();
        let mut u = t.clone();
        for a in pv.iter().take(CONT_MAX) {
            let Some(n) = play(&u, a) else { break };
            cont.push(a.clone());
            u = n;
            if let Some(kind) = reached(&u) {
                payoff = Some((kind, line.len() + cont.len()));
                break;
            }
            if mated(&u).is_some() {
                break;
            }
        }
    }
    match payoff {
        _ if !win => {
            f.payoff = 3;
            f.idea_plies = line.len();
            cont.truncate(4);
        }
        Some((kind, plies)) => {
            f.payoff = kind;
            f.idea_plies = plies;
        }
        None => {
            f.payoff = 0;
            f.idea_plies = line.len() + CONT_MAX;
            cont.truncate(6);
        }
    }
    f.enriched = true;
    f.sight = sight_line(e, start, line, keys)?;
    Some(Json::Arr(cont.into_iter().map(Json::from).collect()))
}

fn themes(start: &State, line: &[String], keys: &[Vec<String>], f: &Features, win: bool, final_score: i32) -> BTreeSet<String> {
    let mut t: BTreeSet<String> = BTreeSet::new();
    let solver = start.get_present().1;
    if f.ends_in_mate {
        t.insert("mate".into());
        t.insert(match f.mate_in {
            1 => "mateIn1".into(),
            2 => "mateIn2".into(),
            3 => "mateIn3".into(),
            4 => "mateIn4".into(),
            _ => "mateIn5plus".into(),
        });
        t.insert(if f.superphysical_mate { "crossBoardMate" } else { "boardMate" }.into());
    } else if !win {
        t.insert("defensiveMove".into());
        t.insert("onlyMove".into());
    } else if f.mate_in > 0 {
        t.insert("matingAttack".into());
    } else if final_score > 600 {
        t.insert("crushing".into());
    } else {
        t.insert("advantage".into());
    }
    t.insert(
        match line.len() {
            1 => "oneMove",
            3 => "short",
            5 | 7 => "long",
            _ => "veryLong",
        }
        .into(),
    );
    t.insert(
        match f.active_timelines {
            0 | 1 => "oneTimeline",
            2 => "twoTimelines",
            _ => "manyTimelines",
        }
        .into(),
    );
    if f.quiet_key {
        t.insert("quietMove".into());
    }
    if f.sacrifice >= 200 {
        t.insert("sacrifice".into());
        if f.sacrifice >= 800 {
            t.insert("bigSacrifice".into());
        }
    }
    if f.fork_peak > 0.0 {
        t.insert("fork".into());
    }
    if f.key_count >= 2 {
        t.insert("multiBoard".into());
    }
    if f.branches_created > 0 {
        t.insert("newTimeline".into());
    }
    if f.superphysical_checks > 0.0 {
        t.insert("crossBoardCheck".into());
    }
    // A step any checkmate solves has no key moves: its easiest checkmate says what it takes.
    for (x, _) in f.sight.iter().zip(keys.iter().chain(std::iter::repeat(&Vec::new()))).filter(|(_, k)| k.is_empty()) {
        if x.keys >= 2 {
            t.insert("multiBoard".into());
        }
        if x.cross_reach > 0 && !x.own_check {
            t.insert("crossBoardCheck".into());
        }
        match x.travel {
            2 => t.extend(["timeTravel".to_string(), "branchingTravel".to_string()]),
            1 => t.extend(["timelineJump".to_string()]),
            _ => {}
        }
    }
    let mut s = start.clone();
    for (k, action) in line.iter().enumerate() {
        if k % 2 == 0 {
            for tok in keys.get(k / 2).into_iter().flatten() {
                let Some(m) = parse_move(tok) else { continue };
                match kind_of(&s, &m) {
                    Kind::Branch => {
                        t.insert("timeTravel".into());
                        t.insert("branchingTravel".into());
                    }
                    Kind::Jump => {
                        t.insert(if m.from.t() == m.to.t() { "timelineJump" } else { "timeTravel" }.into());
                    }
                    Kind::Physical => {}
                }
                if let Some(b) = s.get_board_ptr(m.to.l(), m.to.t(), solver)
                    && b.hostile(solver) & pmask(m.to.xy()) != 0
                {
                    t.insert("capture".into());
                    if b.attacks_to(m.to.xy()) & b.hostile(solver) == 0 {
                        t.insert("hangingPiece".into());
                    }
                }
                if tok.ends_with(|c: char| c.is_ascii_uppercase()) {
                    t.insert("promotion".into());
                    if !tok.ends_with('Q') {
                        t.insert("underPromotion".into());
                    }
                }
            }
        }
        let Some(next) = play(&s, action) else { break };
        if k % 2 == 0 && next.has_phantom_check() {
            t.insert("check".into());
        }
        s = next;
    }
    t
}

// ---------------------------------------------------------------------------
// the pipeline
// ---------------------------------------------------------------------------

/// The 5DUCI position of `s` on its own (every board), when it reads back to the same position.
fn standalone(s: &State) -> Option<String> {
    let (w, h) = s.get_board_size();
    let layout = if s.multiverse().layout().is_even() { "even" } else { "odd" };
    let promo = s.get_promotion_options();
    let promotions = if promo == PromotionOptions::QUEEN { String::new() } else { format!("promotions {} ", promotion_letters(promo)) };
    let boards: String = s.show_fen().lines().collect();
    let text = format!("size {w}x{h} {layout} {promotions}fen {boards}");
    let back = position_from_uci(&text).ok()?;
    (back.hash() == s.hash() && back.get_present() == s.get_present()).then_some(text)
}

fn solve(e: &mut Engine, c: &Cand, cfg: &Cfg) -> Option<Json> {
    let deadline = Instant::now() + cfg.budget;
    let timeouts = e.timeouts;
    let s = state_at(&c.game, c.ply)?;
    let solver = s.get_present().1;
    let final_mate = c.source == Source::FinalMate;
    if active_pieces(&s) < MIN_PIECES || count_actions(&s, 2) < 2 || (!final_mate && material_lead(&s, solver) > MAX_LEAD) {
        rej::hit(rej::BAD_POSITION);
        return None;
    }
    // A beginner's mate in one: few timelines to read.
    if final_mate && {
        let (lo, hi) = s.get_lines_range();
        hi - lo + 1 > FINAL_MATE_TIMELINES
    } {
        rej::hit(rej::BAD_POSITION);
        return None;
    }
    // Screen: a cheap search that only rejects on what deeper ones cannot overturn: a clearly
    // lost position, or a second line sharing no move with the first that wins big as well.
    let sc = e.search(&s, cfg.screen_nodes, 3, &[]);
    let Some(top) = sc.lines.first() else {
        rej::hit(rej::SCREENED);
        return None;
    };
    let top_moves: Vec<FullMove> = action_moves(&top.action).into_iter().map(|m| m.1).collect();
    let other_wins = sc.lines[1..].iter().any(|l| {
        let disjoint = action_moves(&l.action).iter().all(|m| !top_moves.contains(&m.1));
        disjoint && ((is_mate_win(top.score) && is_mate_win(l.score)) || l.score >= SCREEN_SECOND)
    });
    if top.score < LOST_CEIL - 200 || (other_wins && !final_mate) {
        rej::hit(rej::SCREENED);
        return None;
    }
    // Verify: one winning (or saving) idea.
    let v = e.search(&s, cfg.verify_nodes, 1, &[]);
    let Some(best) = v.lines.first().cloned() else {
        rej::hit(rej::SCREENED);
        return None;
    };
    if !valid(best.score, None) {
        rej::hit(rej::WEAK);
        return None;
    }
    if std::env::var_os("PUZZLEGEN_DEBUG").is_some() {
        eprintln!("candidate {} {} best {} {}", c.game.file, c.ply, best.score, best.action);
    }
    if final_mate && best.score != MATE_CP - 1 {
        rej::hit(rej::WEAK);
        return None;
    }
    if !final_mate {
        let Some((_, runner)) = key_moves(e, &s, &best, cfg.key_nodes) else {
            rej::hit(rej::NOT_ONLY);
            return None;
        };
        if !valid(best.score, runner) {
            rej::hit(rej::NOT_ONLY);
            return None;
        }
    }
    let win = wins(best.score);
    let ply = if final_mate { c.ply } else { rewind(e, c, win, cfg, deadline) };
    let start = state_at(&c.game, ply)?;
    let Some(cooked) = cook(e, &start, solver, win, final_mate, cfg, deadline) else {
        rej::hit(rej::COOK_FAILED);
        return None;
    };
    if trivial_recapture(&c.game, ply, &start, &cooked.keys[0], cooked.line.len()) {
        rej::hit(rej::TRIVIAL);
        return None;
    }
    if !line_is_sound(&start, &cooked.line, cooked.ends_in_mate) {
        rej::hit(rej::UNSOUND);
        return None;
    }
    let mut f = board_features(&start, &cooked.line, &cooked.keys)?;
    // How hidden the answer is: its place in the engine's static order of the start's actions,
    // and the depth from which the search keeps choosing it.
    let key0 = &cooked.keys[0];
    let key_moves0: Vec<FullMove> = key0.iter().filter_map(|k| parse_move(k)).collect();
    let order = e.ab.node_order(&start, ORDER_CAP);
    f.shallow_rank = order.iter().position(|a| key_moves0.iter().all(|m| a.contains(m))).unwrap_or(ORDER_CAP);
    let r = e.search(&start, cfg.rate_nodes, 1, &[]);
    let last_wrong = r.by_depth.iter().filter(|(_, a)| !plays_keys(a, key0)).map(|(d, _)| *d).max().unwrap_or(0);
    f.depth_to_find = last_wrong.max(0) as usize + 1;
    f.margin = cooked.root_margin;
    f.mean_replies = if cooked.defender_replies.is_empty() { 0.0 } else { cooked.defender_replies.iter().sum::<usize>() as f64 / cooked.defender_replies.len() as f64 };
    // A forced mate the line stops short of (two ways to go on): its length still counts.
    if !f.ends_in_mate && is_mate_win(cooked.final_score) {
        f.mate_in = (cooked.keys.len() as i32 - 1) + (MATE_CP - cooked.final_score);
    }
    let continuation = enrich(e, &start, &cooked.line, &cooked.keys, win, cfg, &mut f)?;
    let th = themes(&start, &cooked.line, &cooked.keys, &f, win, cooked.final_score);
    if e.timeouts != timeouts {
        rej::hit(rej::TIMEOUT);
        return None;
    }
    rej::hit(rej::OK);
    let id = format!("{:016x}", start.hash());
    let game_moves: String = c.game.actions[..ply].iter().map(|a| format!("{a} submit")).collect::<Vec<_>>().join(" ");
    Some(obj![
        ("id", id),
        ("rating", rating(&f)),
        ("rating_deviation", 500),
        ("side", if solver { "black" } else { "white" }),
        ("position", standalone(&start).unwrap_or_default()),
        ("game_start", c.game.start.clone()),
        ("game_moves", game_moves),
        ("solution", cooked.line.clone()),
        ("key_moves", Json::Arr(cooked.keys.iter().map(|k| Json::from(k.clone())).collect())),
        ("themes", th.into_iter().collect::<Vec<_>>()),
        ("source", c.source.name()),
        ("outcome", if win { "win" } else { "hold" }),
        ("final_eval", cooked.final_score),
        ("scan_eval", c.scan_eval),
        ("corpus", c.game.file.clone()),
        ("continuation", continuation),
        ("features", features_json(&f)),
    ])
}

fn features_json(f: &Features) -> Json {
    obj![
        ("plies", f.plies),
        ("ends_in_mate", f.ends_in_mate),
        ("mate_in", f.mate_in),
        ("calc_load", (f.calc_load * 100.0).round() / 100.0),
        ("forcing", (f.forcing * 100.0).round() / 100.0),
        ("shallow_rank", f.shallow_rank),
        ("depth_to_find", f.depth_to_find),
        ("margin", (f.margin * 1000.0).round() / 1000.0),
        ("mean_replies", (f.mean_replies * 10.0).round() / 10.0),
        ("quiet_key", f.quiet_key),
        ("sacrifice", f.sacrifice),
        ("active_timelines", f.active_timelines),
        ("timelines", f.timelines),
        ("present_boards", f.present_boards),
        ("key_count", f.key_count),
        ("key_kind", ["physical", "jump", "branch"][f.key_kind.min(2)]),
        ("travel_turns", f.travel_turns),
        ("branches_created", f.branches_created),
        ("superphysical_checks", (f.superphysical_checks * 100.0).round() / 100.0),
        ("superphysical_mate", f.superphysical_mate),
        ("relevant", f.relevant),
        ("pieces", f.pieces as usize),
        ("root_actions", f.root_actions),
        ("candidates", f.candidates),
        ("forcing_candidates", f.forcing_candidates),
        ("boards_touched", f.boards_touched),
        ("span", f.span),
        ("fork_peak", (f.fork_peak * 1000.0).round() / 1000.0),
        ("mean_choice", (f.mean_choice * 1000.0).round() / 1000.0),
        ("find_nodes", f.find_nodes as usize),
        ("find_sum", (f.find_sum * 100.0).round() / 100.0),
        ("payoff", ["none", "material", "mate", "save"][f.payoff.min(3)]),
        ("idea_plies", f.idea_plies),
        ("enriched", f.enriched),
        ("sight", Json::Arr(f.sight.iter().map(sight_json).collect())),
    ]
}

fn features_from_json(j: &Json) -> Features {
    let i = |k: &str| j.get(k).int().unwrap_or(0);
    let fl = |k: &str| j.get(k).num().unwrap_or(0.0);
    let b = |k: &str| j.get(k).bool().unwrap_or(false);
    Features {
        plies: i("plies") as usize,
        ends_in_mate: b("ends_in_mate"),
        mate_in: i("mate_in") as i32,
        calc_load: fl("calc_load"),
        forcing: fl("forcing"),
        shallow_rank: i("shallow_rank") as usize,
        depth_to_find: i("depth_to_find") as usize,
        margin: fl("margin"),
        mean_replies: fl("mean_replies"),
        quiet_key: b("quiet_key"),
        sacrifice: i("sacrifice") as i32,
        active_timelines: i("active_timelines") as usize,
        timelines: i("timelines") as usize,
        present_boards: i("present_boards") as usize,
        key_count: i("key_count") as usize,
        key_kind: match j.get("key_kind").str() {
            Some("branch") => 2,
            Some("jump") => 1,
            _ => 0,
        },
        travel_turns: i("travel_turns") as usize,
        branches_created: i("branches_created") as usize,
        superphysical_checks: fl("superphysical_checks"),
        superphysical_mate: b("superphysical_mate"),
        relevant: i("relevant") as usize,
        pieces: i("pieces") as u32,
        root_actions: i("root_actions") as usize,
        candidates: i("candidates") as usize,
        forcing_candidates: i("forcing_candidates") as usize,
        boards_touched: i("boards_touched") as usize,
        span: i("span") as i32,
        fork_peak: fl("fork_peak"),
        mean_choice: fl("mean_choice"),
        find_nodes: i("find_nodes") as u64,
        find_sum: fl("find_sum"),
        payoff: match j.get("payoff").str() {
            Some("material") => 1,
            Some("mate") => 2,
            Some("save") => 3,
            _ => 0,
        },
        idea_plies: i("idea_plies") as usize,
        enriched: b("enriched"),
        sight: j.get("sight").arr().iter().map(sight_from_json).collect(),
    }
}

fn progress_path(out: &Path) -> PathBuf {
    let mut p = out.as_os_str().to_owned();
    p.push(".progress");
    PathBuf::from(p)
}

/// Re-rate every stored puzzle from its features, drop duplicate positions (keeping the
/// longest line), and rewrite the file easiest first.
fn finalize(out: &Path) -> Vec<Json> {
    let Ok(text) = std::fs::read_to_string(out) else { return Vec::new() };
    let mut puzzles: Vec<Json> = text.lines().filter_map(|l| Json::parse(l).ok()).collect();
    for p in puzzles.iter_mut() {
        let r = rating(&features_from_json(p.get("features")));
        if let Json::Obj(kv) = p
            && let Some(e) = kv.iter_mut().find(|e| e.0 == "rating")
        {
            e.1 = Json::from(r);
        }
    }
    puzzles.sort_by(|a, b| {
        a.get("id").str().cmp(&b.get("id").str()).then(b.get("solution").arr().len().cmp(&a.get("solution").arr().len()))
    });
    puzzles.dedup_by(|a, b| a.get("id").str() == b.get("id").str());
    puzzles.sort_by_key(|p| p.get("rating").int().unwrap_or(0));
    let mut body = String::new();
    for p in &puzzles {
        p.write(&mut body);
        body.push('\n');
    }
    let tmp = out.with_extension("jsonl.tmp");
    if std::fs::write(&tmp, &body).is_ok() && std::fs::rename(&tmp, out).is_err() {
        let _ = std::fs::write(out, &body);
        let _ = std::fs::remove_file(&tmp);
    }
    puzzles
}

fn report(puzzles: &[Json], out: &Path) {
    let mut bands = [0usize; 6];
    let mut themes: std::collections::BTreeMap<String, usize> = Default::default();
    let mut mates = 0;
    for p in puzzles {
        let r = p.get("rating").int().unwrap_or(0);
        bands[match r {
            r if r < 1000 => 0,
            r if r < 1400 => 1,
            r if r < 1800 => 2,
            r if r < 2200 => 3,
            r if r < 2600 => 4,
            _ => 5,
        }] += 1;
        for t in p.get("themes").arr() {
            if let Some(t) = t.str() {
                *themes.entry(t.to_string()).or_default() += 1;
            }
        }
        if p.get("features").get("ends_in_mate").bool() == Some(true) {
            mates += 1;
        }
    }
    println!("\n{} puzzles in {} ({} mates)", puzzles.len(), out.display(), mates);
    println!(
        "  rating bands: <1000 {} | 1000-1399 {} | 1400-1799 {} | 1800-2199 {} | 2200-2599 {} | 2600+ {}",
        bands[0], bands[1], bands[2], bands[3], bands[4], bands[5]
    );
    let mut ts: Vec<_> = themes.into_iter().collect();
    ts.sort_by_key(|t| std::cmp::Reverse(t.1));
    println!("  themes:");
    for (t, n) in ts.iter().take(30) {
        println!("    {t:<22}{n:>6}");
    }
}

// ---------------------------------------------------------------------------
// site export: equivalent answers and the replies to them
// ---------------------------------------------------------------------------

/// Most other actions playing a step's key moves that are tried as equivalent answers.
const VARIANT_CAP: usize = 24;

/// The solver's score after playing into `child` (the defender to move): `MATE_CP` when the
/// defender is mated, `None` when stalemated.
fn after_score(e: &mut Engine, child: &State, nodes: u64) -> Option<i32> {
    match mated(child) {
        Some(true) => return Some(MATE_CP),
        Some(false) => return None,
        None => {}
    }
    e.search(child, nodes, 1, &[]).lines.first().map(|l| -l.score)
}

/// Puzzles dropped by the deep check.
static DEEP_FAILED: AtomicUsize = AtomicUsize::new(0);

/// The deep check of a solver step, `nodes` a search: the position still wins (or holds) as
/// before, and the step's key moves again - each move of the answer `canon` without which no
/// other idea works, the claim the mining made with much smaller searches. The keys found (the
/// mining's ones or fewer: a move another action can do without, e.g. one beside a timeline-
/// creating jump that wins with almost any move on the board it activates), or None when none
/// is left (another idea works too).
fn deep_keys(e: &mut Engine, s: &State, win: bool, canon: &str, nodes: u64) -> Option<Vec<String>> {
    let best = e.search(s, nodes, 1, &[]).lines.first().cloned()?;
    if !valid(best.score, None) || win != wins(best.score) {
        return None;
    }
    let keys: Vec<String> = action_moves(canon)
        .into_iter()
        .filter(|(t, m)| {
            let r = e.search(s, nodes, 1, &[*m]);
            let w = r.lines.first().map(|l| l.score);
            if std::env::var_os("PUZZLEGEN_DEBUG").is_some() {
                eprintln!("  deep key? {} best {} {} | without it {:?} {:?}", t, best.score, best.action, w, r.lines.first().map(|l| &l.action));
            }
            valid(best.score, w)
        })
        .map(|(t, _)| t)
        .collect();
    (!keys.is_empty()).then_some(keys)
}

/// Whether an answer scoring `mine` keeps what the puzzle's own answer (`reference`) does.
fn keeps_outcome(mine: i32, reference: i32, win: bool) -> bool {
    if win {
        mine >= reference || (!is_mate_win(reference) && wins(mine))
    } else {
        mine >= HOLD_FLOOR
    }
}

fn texts(a: &kairos::core::action::MoveSeq) -> String {
    a.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")
}

/// A stored puzzle as the site plays it. Besides the line, every solver step says how its
/// answers are judged and what the defender plays back:
///   - `accept`: "keys" when every action that plays all the key moves was tried and keeps the
///     outcome (any such action is right), "list" when some did not or were not tried (only `canonical` and the
///     listed `variants` are right when `complete`, else the site's engine must judge), and
///     "mates" for a mate in one with several mating actions (any mating action).
///   - `variants`: other right actions found, each with the defender's best reply to it, and
///     whether the next step's key moves still apply after that reply (`same_next`; if not,
///     the site judges the following step with the engine).
///
/// The line is exported trimmed (`trim_line`: no move it does not need), or as stored when the
/// trimmed line fails the checks below.
fn site_puzzle(e: &mut Engine, p: &Json, cfg: &Cfg) -> Option<Json> {
    let start = position_from_uci(p.get("position").str()?).ok()?;
    let win = p.get("outcome").str()? == "win";
    let line: Vec<String> = p.get("solution").arr().iter().filter_map(|x| x.str().map(String::from)).collect();
    let keys: Vec<Vec<String>> = p
        .get("key_moves")
        .arr()
        .iter()
        .map(|k| k.arr().iter().filter_map(|x| x.str().map(String::from)).collect())
        .collect();
    let trimmed = trim_line(e, &start, &line, &keys, win, cfg);
    if trimmed != line {
        if let Some(j) = site_line(e, p, cfg, &start, &trimmed, &keys, false) {
            TRIMMED.fetch_add(1, Ordering::Relaxed);
            return Some(j);
        }
    }
    site_line(e, p, cfg, &start, &line, &keys, true)
}

/// Puzzles exported with a trimmed line.
static TRIMMED: AtomicUsize = AtomicUsize::new(0);
/// Steps whose deep check found fewer key moves than the mining.
static REKEYED: AtomicUsize = AtomicUsize::new(0);

/// `site_puzzle` for one line; `count`: a failed deep check counts in `DEEP_FAILED`.
#[allow(clippy::too_many_arguments)]
fn site_line(e: &mut Engine, p: &Json, cfg: &Cfg, start: &State, line: &[String], keys: &[Vec<String>], count: bool) -> Option<Json> {
    let timeouts = e.timeouts;
    let mut cur = start.clone();
    let win = p.get("outcome").str()? == "win";
    let nodes = cfg.key_nodes * 2;
    let mut steps: Vec<Json> = Vec::new();
    for (i, ks) in keys.iter().enumerate() {
        let canon = line.get(2 * i)?.clone();
        let reply = line.get(2 * i + 1).cloned();
        let child = play(&cur, &canon)?;
        let mut step = vec![("canonical", Json::from(canon.clone()))];
        if let Some(r) = &reply {
            step.push(("reply", Json::from(r.clone())));
        }
        if ks.is_empty() {
            step.push(("keys", Json::Arr(Vec::new())));
            step.push(("accept", Json::from("mates")));
            steps.push(Json::Obj(step.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
            break;
        }
        let mut ks = ks.clone();
        if cfg.deep_nodes > 0 {
            match deep_keys(e, &cur, win, &canon, cfg.deep_nodes) {
                Some(dk) if ks.iter().all(|k| dk.contains(k)) => {}
                // Fewer keys than mined: any action playing these is right.
                Some(dk) if dk.iter().all(|k| ks.contains(k)) => {
                    if count {
                        REKEYED.fetch_add(1, Ordering::Relaxed);
                    }
                    ks = dk;
                }
                _ => {
                    if count {
                        DEEP_FAILED.fetch_add(1, Ordering::Relaxed);
                    }
                    return None;
                }
            }
        }
        step.push(("keys", Json::Arr(ks.iter().map(|k| Json::from(k.clone())).collect())));
        let kmoves: Vec<FullMove> = ks.iter().filter_map(|k| parse_move(k)).collect();
        let reference = after_score(e, &child, nodes)?;
        // The opponent's own search after the answer, a root search (which looks for a mate in
        // one exhaustively) where the mining saw the answer one ply down: it must agree that the
        // answer wins, or holds.
        if if win { !wins(reference) } else { reference < HOLD_FLOOR } {
            if count {
                DEEP_FAILED.fetch_add(1, Ordering::Relaxed);
            }
            return None;
        }
        let order = e.ab.node_order(&cur, ROOT_COUNT_CAP);
        // A cut-off list proves nothing about the actions it lacks.
        let whole = order.len() < ROOT_COUNT_CAP;
        let all: Vec<_> = order.into_iter().filter(|a| kmoves.iter().all(|m| a.contains(m))).collect();
        let mut variants: Vec<Json> = Vec::new();
        let (mut tried, mut bad) = (0usize, 0usize);
        for a in all.iter().map(texts).filter(|t| *t != canon) {
            if tried == VARIANT_CAP {
                break;
            }
            tried += 1;
            let Some(vc) = play(&cur, &a) else {
                bad += 1;
                continue;
            };
            if !after_score(e, &vc, nodes).is_some_and(|m| keeps_outcome(m, reference, win)) {
                bad += 1;
                continue;
            }
            let mut v = vec![("action", Json::from(a.clone()))];
            if mated(&vc).is_none() {
                let top = e.search(&vc, cfg.defend_nodes, 1, &[]).lines.first().map(|l| l.action.clone());
                if let Some(r) = top {
                    if let (Some(next), Some(nk)) = (play(&vc, &r), keys.get(i + 1)) {
                        let same = solver_turn(e, &next, win, cfg.cook_nodes / 2, cfg.key_nodes / 2)
                            .is_some_and(|t| t.0.keys.len() == nk.len() && nk.iter().all(|k| t.0.keys.contains(k)));
                        v.push(("same_next", Json::from(same)));
                    }
                    v.push(("reply", Json::from(r)));
                }
            }
            variants.push(Json::Obj(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
        }
        let complete = whole && tried == all.iter().map(texts).filter(|t| *t != canon).count();
        step.push(("accept", Json::from(if bad == 0 && complete { "keys" } else { "list" })));
        step.push(("complete", Json::from(complete)));
        step.push(("examined", Json::from(tried)));
        step.push(("rejected", Json::from(bad)));
        step.push(("variants", Json::Arr(variants)));
        steps.push(Json::Obj(step.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
        let Some(r) = reply else { break };
        cur = play(&child, &r)?;
    }
    if e.timeouts != timeouts {
        if count {
            DEEP_FAILED.fetch_add(1, Ordering::Relaxed);
        }
        return None;
    }
    // "newTimeline" was tagged from the stored line: a trimmed one may create none.
    let mut themes: Vec<Json> = p.get("themes").arr().to_vec();
    let mut s = start.clone();
    let mut branches = false;
    for (k, a) in line.iter().enumerate() {
        let n = play(&s, a)?;
        let ((lo0, hi0), (lo1, hi1)) = (s.get_lines_range(), n.get_lines_range());
        branches |= k % 2 == 0 && hi1 - lo1 > hi0 - lo0;
        s = n;
    }
    if !branches {
        themes.retain(|t| t.str() != Some("newTimeline"));
    }
    Some(obj![
        ("id", p.get("id").clone()),
        ("rating", p.get("rating").clone()),
        ("rating_deviation", p.get("rating_deviation").clone()),
        ("side", p.get("side").clone()),
        ("outcome", p.get("outcome").clone()),
        ("themes", Json::Arr(themes)),
        ("position", p.get("position").clone()),
        ("mate_in", p.get("features").get("mate_in").clone()),
        ("ends_in_mate", p.get("features").get("ends_in_mate").clone()),
        ("solution", Json::Arr(line.iter().map(|a| Json::from(a.clone())).collect())),
        ("verified_nodes", cfg.deep_nodes as usize),
        ("steps", Json::Arr(steps)),
        ("continuation", p.get("continuation").clone()),
        ("payoff", p.get("features").get("payoff").clone()),
    ])
}

/// Write `site` (one puzzle per line) from the stored puzzles.
fn export_site(cfg: &Cfg, site: &Path) {
    let text = std::fs::read_to_string(&cfg.out).unwrap_or_default();
    let mut puzzles: Vec<Json> = text.lines().filter_map(|l| Json::parse(l).ok()).collect();
    if let Some((i, n)) = cfg.shard {
        let mut k = 0;
        puzzles.retain(|_| {
            k += 1;
            (k - 1) % n == i - 1
        });
    }
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Json)>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            sc.spawn(|| {
                let mut e = Engine::new();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = puzzles.get(k) else { break };
                    if let Some(j) = site_puzzle(&mut e, p, cfg) {
                        done.lock().unwrap().push((k, j));
                    }
                    if (k + 1).is_multiple_of(25) {
                        println!("  {} of {} exported", k + 1, puzzles.len());
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    let mut body = String::new();
    let (mut keys_ok, mut partial) = (0usize, 0usize);
    for (_, j) in &done {
        let all_keys = j.get("steps").arr().iter().all(|s| s.get("accept").str() != Some("list"));
        if all_keys {
            keys_ok += 1;
        } else {
            partial += 1;
        }
        j.write(&mut body);
        body.push('\n');
    }
    let _ = std::fs::write(site, body);
    println!(
        "{} of {} puzzles exported to {} ({} judged by key moves alone, {} with a list of answers; {} with a trimmed line; {} steps with fewer key moves; {} failed the deep check)",
        done.len(),
        puzzles.len(),
        site.display(),
        keys_ok,
        partial,
        TRIMMED.load(Ordering::Relaxed),
        REKEYED.load(Ordering::Relaxed),
        DEEP_FAILED.load(Ordering::Relaxed)
    );
}

/// The stored puzzles of `cfg.out` with their idea features and continuation (`enrich`) and
/// the rating from them, into `dst`, easiest first. Puzzles enriched before are kept as they are.
fn enrich_all(cfg: &Cfg, dst: &Path) {
    let text = std::fs::read_to_string(&cfg.out).unwrap_or_default();
    let puzzles: Vec<Json> = text.lines().filter_map(|l| Json::parse(l).ok()).collect();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Json>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            sc.spawn(|| {
                let mut e = Engine::new();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = puzzles.get(k) else { break };
                    let mut f = features_from_json(p.get("features"));
                    let mut cont = p.get("continuation").clone();
                    let mut extra: Vec<String> = Vec::new();
                    if !f.enriched || f.sight.is_empty() {
                        let Some(start) = p.get("position").str().and_then(|t| position_from_uci(t).ok()) else { continue };
                        let line: Vec<String> = p.get("solution").arr().iter().filter_map(|x| x.str().map(String::from)).collect();
                        // Any mating action is right at a step without keys (the site's puzzles keep
                        // them by step, the generator's in `key_moves`).
                        let list = |j: &Json| -> Vec<String> { j.arr().iter().filter_map(|x| x.str().map(String::from)).collect() };
                        let keys: Vec<Vec<String>> = match p.get("steps").arr() {
                            [] => p.get("key_moves").arr().iter().map(list).collect(),
                            st => st.iter().map(|x| list(x.get("keys"))).collect(),
                        };
                        let win = p.get("outcome").str() == Some("win");
                        if f.enriched {
                            match sight_line(&mut e, &start, &line, &keys) {
                                Some(v) => {
                                    f.sight = v;
                                    let score = if f.ends_in_mate { MATE_CP - f.mate_in } else { 0 };
                                    let now = themes(&start, &line, &keys, &f, win, score);
                                    for t in ["multiBoard", "crossBoardCheck", "timeTravel", "branchingTravel", "timelineJump"] {
                                        if now.contains(t) {
                                            extra.push(t.to_string());
                                        }
                                    }
                                }
                                None => eprintln!("no sight: {}", p.get("id").str().unwrap_or("")),
                            }
                        } else {
                            match enrich(&mut e, &start, &line, &keys, win, cfg, &mut f) {
                                Some(c) => cont = c,
                                None => continue,
                            }
                        }
                    }
                    let mut q = p.clone();
                    if let Json::Obj(kv) = &mut q {
                        kv.retain(|e| e.0 != "features" && e.0 != "continuation");
                        for e in kv.iter_mut() {
                            if e.0 == "rating" {
                                e.1 = Json::from(rating(&f));
                            }
                            if e.0 == "themes" && !extra.is_empty() {
                                let mut t: BTreeSet<String> = e.1.arr().iter().filter_map(|x| x.str().map(String::from)).collect();
                                t.extend(extra.iter().cloned());
                                e.1 = Json::from(t.into_iter().collect::<Vec<_>>());
                            }
                        }
                        kv.push(("continuation".to_string(), cont));
                        kv.push(("features".to_string(), features_json(&f)));
                    }
                    done.lock().unwrap().push(q);
                    if (k + 1).is_multiple_of(50) {
                        println!("  {} of {} enriched", k + 1, puzzles.len());
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|p| p.get("rating").int().unwrap_or(0));
    let mut body = String::new();
    for p in &done {
        p.write(&mut body);
        body.push('\n');
    }
    let _ = std::fs::write(dst, body);
    report(&done, dst);
}

/// Actions tried, and nodes a search, for a win other than checkmate (`other_win`).
const OTHER_TRIED: usize = 10;
const OTHER_NODES: u64 = 4_000;

/// An action of `s` that does not mate at once and wins all the same, if one of the first in the
/// search's order does (a lower bound: more may). lichess drops such a mate in one: the checkmate
/// is not needed to win.
fn other_win(e: &mut Engine, s: &State) -> Option<(String, i32)> {
    let mut tried = 0;
    for a in e.ab.node_order(s, 256).iter().map(texts) {
        let Some(c) = play(s, &a) else { continue };
        if mated(&c).is_some() {
            continue;
        }
        let score = after_score(e, &c, OTHER_NODES)?;
        if wins(score) {
            return Some((a, score));
        }
        tried += 1;
        if tried == OTHER_TRIED {
            break;
        }
    }
    None
}

/// One site puzzle checked with the current engine at `nodes` a search: every step's position
/// still wins (or holds), its key moves are still the only idea, and the answer still keeps it.
/// "ok", or why not.
fn audit_one(e: &mut Engine, p: &Json, nodes: u64) -> String {
    let Some(mut cur) = p.get("position").str().and_then(|t| position_from_uci(t).ok()) else { return "position".into() };
    let win = p.get("outcome").str() == Some("win");
    let timeouts = e.timeouts;
    let mut verdict = String::from("ok");
    for (i, st) in p.get("steps").arr().iter().enumerate() {
        let Some(canon) = st.get("canonical").str() else { return "step".into() };
        let keys: Vec<String> = st.get("keys").arr().iter().filter_map(|x| x.str().map(String::from)).collect();
        let Some(child) = play(&cur, canon) else { return format!("illegal step {i}") };
        if keys.is_empty() {
            if mated(&child) != Some(true) {
                return format!("no mate at step {i}");
            }
            if let Some((a, score)) = other_win(e, &cur) {
                verdict = format!("another action wins too at step {i}: {score} {a}");
            }
            break;
        }
        match deep_keys(e, &cur, win, canon, nodes) {
            Some(dk) if keys.iter().all(|k| dk.contains(k)) => {}
            Some(_) => verdict = format!("fewer keys at step {i}"),
            None => return format!("not the only idea at step {i}"),
        }
        match after_score(e, &child, nodes) {
            Some(r) if if win { wins(r) } else { r >= HOLD_FLOOR } => {}
            _ => return format!("answer fails at step {i}"),
        }
        let Some(reply) = st.get("reply").str() else { break };
        let Some(n) = play(&child, reply) else { return format!("illegal reply {i}") };
        cur = n;
    }
    if e.timeouts != timeouts {
        return "timeout".into();
    }
    verdict
}

/// `audit_one` for every puzzle of `src` (the site's format), into `dst` (id and verdict a line).
fn audit_site(cfg: &Cfg, src: &Path, dst: &Path) {
    let text = std::fs::read_to_string(src).unwrap_or_default();
    let puzzles: Vec<Json> = text.lines().filter_map(|l| Json::parse(l).ok()).collect();
    let next = AtomicUsize::new(0);
    let out = Mutex::new(std::fs::File::create(dst).expect("audit output"));
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            sc.spawn(|| {
                let mut e = Engine::new();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(p) = puzzles.get(k) else { break };
                    let v = audit_one(&mut e, p, cfg.deep_nodes);
                    let mut line = String::new();
                    obj![("id", p.get("id").clone()), ("verdict", v)].write(&mut line);
                    let mut f = out.lock().unwrap();
                    let _ = writeln!(f, "{line}");
                    let _ = f.flush();
                    if (k + 1).is_multiple_of(50) {
                        println!("  {} of {} audited", k + 1, puzzles.len());
                    }
                }
            });
        }
    });
}

fn main() {
    let cfg = parse_args();
    if let Some(dir) = cfg.out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if cfg.rate_only {
        let p = finalize(&cfg.out);
        report(&p, &cfg.out);
        return;
    }
    if let Some(site) = &cfg.export {
        export_site(&cfg, site);
        return;
    }
    if let Some((src, dst)) = &cfg.human {
        human_mates(&cfg, src, dst);
        return;
    }
    if let Some(dst) = &cfg.enrich {
        enrich_all(&cfg, dst);
        return;
    }
    if let Some((src, dst)) = &cfg.audit {
        audit_site(&cfg, src, dst);
        return;
    }
    let mut cands = scan(&cfg);
    // At most `max_cands` of each source, taken evenly over the files.
    if cfg.max_cands > 0 {
        let mut by: Vec<Vec<Cand>> = (0..4).map(|_| Vec::new()).collect();
        for c in cands.drain(..) {
            by[c.source as usize].push(c);
        }
        for v in by.iter_mut() {
            if v.len() > cfg.max_cands {
                let step = v.len() as f64 / cfg.max_cands as f64;
                let picked: Vec<usize> = (0..cfg.max_cands).map(|i| (i as f64 * step) as usize).collect();
                let mut k = 0;
                let mut i = 0;
                v.retain(|_| {
                    let keep = picked.get(k) == Some(&i);
                    if keep {
                        k += 1;
                    }
                    i += 1;
                    keep
                });
            }
            cands.append(v);
        }
        println!("  sampled to {} candidates", cands.len());
    }
    // One candidate per position.
    let mut seen: HashSet<u64> = HashSet::new();
    let done: HashSet<u64> = std::fs::read_to_string(progress_path(&cfg.out))
        .map(|t| t.lines().filter_map(|l| u64::from_str_radix(l.trim(), 16).ok()).collect())
        .unwrap_or_default();
    let mut keyed: Vec<(u64, Cand)> = Vec::new();
    for c in cands.drain(..) {
        let Some(s) = state_at(&c.game, c.ply) else { continue };
        let h = s.hash();
        if seen.insert(h) && !done.contains(&h) {
            keyed.push((h, c));
        }
    }
    // The sources in turn (so a run stopped early has some of each): mate shots first (they
    // survive most often), then turning points, missed saves and final mates.
    let rank = |s: Source| match s {
        Source::MateShot => 0,
        Source::TurningPoint => 1,
        Source::MissedSave => 2,
        Source::FinalMate => 3,
    };
    let mut seen_by = [0usize; 4];
    let mut order: Vec<(usize, usize)> = keyed
        .iter()
        .map(|(_, c)| {
            let r = rank(c.source);
            seen_by[r] += 1;
            (seen_by[r], r)
        })
        .collect();
    let mut both: Vec<((usize, usize), (u64, Cand))> = order.drain(..).zip(keyed.drain(..)).collect();
    both.sort_by_key(|b| b.0);
    keyed = both.into_iter().map(|b| b.1).collect();
    println!("stage 1: {} unique positions to search ({} already done)", keyed.len(), done.len());
    if cfg.dry_run {
        let mut by: std::collections::BTreeMap<&str, usize> = Default::default();
        for (_, c) in &keyed {
            *by.entry(c.source.name()).or_default() += 1;
        }
        println!("  {by:?}");
        return;
    }
    let (tx, rx) = mpsc::channel::<(u64, Option<Json>)>();
    let out_path = cfg.out.clone();
    let writer = std::thread::spawn(move || {
        let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("output file");
        let mut prog = std::fs::OpenOptions::new().create(true).append(true).open(progress_path(&out_path)).expect("progress file");
        let (mut seen, mut found) = (0usize, 0usize);
        let t0 = Instant::now();
        for (h, p) in rx {
            seen += 1;
            if let Some(p) = p {
                let mut line = String::new();
                p.write(&mut line);
                let _ = writeln!(out, "{line}");
                let _ = out.flush();
                found += 1;
            }
            let _ = writeln!(prog, "{h:016x}");
            let _ = prog.flush();
            if seen % 50 == 0 {
                println!("  {seen} searched, {found} puzzles ({:.0}s)", t0.elapsed().as_secs_f64());
            }
        }
    });
    let next = AtomicUsize::new(0);
    let keyed = &keyed;
    std::thread::scope(|sc| {
        for _ in 0..cfg.threads {
            let tx = tx.clone();
            let cfg = &cfg;
            let next = &next;
            sc.spawn(move || {
                let mut e = Engine::new();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some((h, c)) = keyed.get(k) else { break };
                    let p = solve(&mut e, c, cfg);
                    let i = c.source as usize;
                    rej::SRC_SEEN[i].fetch_add(1, Ordering::Relaxed);
                    if p.is_some() {
                        rej::SRC_OK[i].fetch_add(1, Ordering::Relaxed);
                    }
                    let _ = tx.send((*h, p));
                }
            });
        }
    });
    drop(tx);
    let _ = writer.join();
    rej::report();
    let p = finalize(&cfg.out);
    report(&p, &cfg.out);
}
