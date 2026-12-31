//! Command-line utilities: perft, legal-action dumps and node-count benchmarks.
//! Positions are read as "G <promotions> <5duci position> moves <lan|submit>*" lines.
#[cfg(feature = "prof")]
struct CountAlloc;
#[cfg(feature = "prof")]
unsafe impl std::alloc::GlobalAlloc for CountAlloc {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 { kairos::misc::prof::note_alloc(); unsafe { std::alloc::System.alloc(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) { unsafe { std::alloc::System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, n: usize) -> *mut u8 { kairos::misc::prof::note_alloc(); unsafe { std::alloc::System.realloc(p, l, n) } }
}
#[cfg(all(feature = "prof", not(target_arch = "wasm32")))]
#[global_allocator]
static GA: CountAlloc = CountAlloc;
#[cfg(not(any(feature = "prof", target_arch = "wasm32")))]
#[global_allocator]
static GA: kairos::misc::small_alloc::SmallAlloc = kairos::misc::small_alloc::SmallAlloc;

use kairos::core::action::MoveSeq;
use kairos::core::hypercuboid::HcInfo;
use kairos::core::perft::{parse_g_line, perft};
use kairos::core::state::{MateType, State};
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

fn seq_string(mv: &MoveSeq) -> String {
    mv.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")
}

fn mate_name(m: MateType) -> &'static str {
    match m {
        MateType::None => "none",
        MateType::Checkmate => "checkmate",
        MateType::Softmate => "softmate",
        MateType::Stalemate => "stalemate",
    }
}

fn coord(v: kairos::core::vec4::Vec4) -> String {
    format!("{},{},{},{}", v.l(), v.t(), v.x(), v.y())
}

fn move_string(m: &kairos::core::action::FullMove) -> String {
    format!("{}>{}", coord(m.from), coord(m.to))
}

/// The `rules` mode record of one position (see `ktools rules`).
fn rules_dump(s: &State, cap: usize, mate: bool, out: &mut impl Write) {
    let m = s.multiverse();
    let (present, player) = s.get_present();
    let (lmin, lmax) = s.get_lines_range();
    let (amin, amax) = s.get_active_range();
    let (sx, sy) = s.get_board_size();
    writeln!(
        out,
        "I player {} present {} lines {} {} active {} {} even {} size {} {} promo {}",
        player as u8, present, lmin, lmax, amin, amax, m.layout().is_even() as u8, sx, sy, s.get_promotion_options().0
    )
    .unwrap();
    for (l, t, c, fen) in m.get_boards(true) {
        writeln!(out, "B {} {} {} {}", l, t, c as u8, fen).unwrap();
    }
    let st = s.get_timeline_status();
    let join = |v: &[i32]| v.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(",");
    writeln!(out, "T mandatory {} optional {}", join(&st.mandatory), join(&st.optional)).unwrap();
    let mut moves = Vec::new();
    for l in st.playable() {
        for p in s.get_all_pieces(&[l]) {
            let mut to = Vec::new();
            s.gen_piece_move(p, &mut to);
            for q in to {
                moves.push(format!("{}>{}", coord(p), coord(q)));
            }
        }
    }
    moves.sort();
    writeln!(out, "N {}", moves.len()).unwrap();
    for mv in &moves {
        writeln!(out, "m {}", mv).unwrap();
    }
    let mut checks: Vec<String> = s.phantom().find_checks(!player).iter().map(move_string).collect();
    checks.sort();
    for c in &checks {
        writeln!(out, "k {}", c).unwrap();
    }
    writeln!(out, "C {}", s.has_phantom_check() as u8).unwrap();
    if !mate {
        return;
    }
    let mate = s.get_mate_type();
    let (w, ss) = HcInfo::build_hc(s);
    let acts: Vec<String> =
        w.search(s, ss).take(cap).map(|a| a.iter().map(move_string).collect::<Vec<_>>().join(" ")).collect();
    writeln!(out, "M {} {}", mate_name(mate), acts.len()).unwrap();
    for a in &acts {
        writeln!(out, "a {}", a).unwrap();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("help");
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    match mode {
        // The site's rule variants: engine matches (`vmatch <variant> <games> <A> <B> [threads]`).
        #[cfg(feature = "variants")]
        "vmatch" => kairos::variant::play::vmatch_cli(&args[2..]),
        // Old against new over engine processes (the variant SPRT's shards: scripts/vsprt_run.sh).
        #[cfg(feature = "variants")]
        "vsprt" => kairos::variant::play::vsprt_cli(&args[2..]),
        // 4-player 5D: a search or a self-play game (`v4 think|play ffa|teams [ms] [turns]`).
        #[cfg(feature = "variants")]
        "v4" => kairos::variant::four_search::cli(&args[2..]),
        #[cfg(feature = "variants")]
        "v4json" => kairos::variant::four_search::json_cli(&args[2..]),
        #[cfg(feature = "variants")]
        "v4match" => kairos::variant::four_search::match_cli(&args[2..]),
        // Self-play records for the 4-player eval fit (`v4data <ffa|teams> <games> <nodes> <seed> <out.bin> [threads]`).
        #[cfg(feature = "variants")]
        "v4data" => kairos::variant::four_search::data_cli(&args[2..]),
        // Self-play records for the variants' residual nets.
        #[cfg(feature = "variants")]
        "vdata" => kairos::variant::play::vdata_cli(&args[2..]),
        #[cfg(feature = "variants")]
        "vthink" => kairos::variant::play::vthink_cli(&args[2..]),
        "dump" => {
            let cap: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2000);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = match parse_g_line(&line) {
                    Ok(s) => s,
                    Err(e) => {
                        writeln!(out, "{}\nE {}", line, e).unwrap();
                        continue;
                    }
                };
                let (w, ss) = HcInfo::build_hc(&s);
                let acts: Vec<String> = w.search(&s, ss).take(cap).map(|m| seq_string(&m)).collect();
                writeln!(out, "{}", line).unwrap();
                writeln!(out, "M {} {}", mate_name(s.get_mate_type()), acts.len()).unwrap();
                for a in &acts {
                    writeln!(out, "a {}", a).unwrap();
                }
            }
        }
        "perft" => {
            let depth: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let cap: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).expect("bad position");
                let t0 = Instant::now();
                let n = perft(&s, depth, cap);
                writeln!(out, "{} {}", n, t0.elapsed().as_secs_f64()).unwrap();
                out.flush().unwrap();
            }
        }
        "weak" => weak(&args[2..]),
        "blunders" => blunders(
            args.get(2).map(|s| s.as_str()).unwrap_or("games/sprt/games_hce_v8.jsonl"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(100),
            &mut out,
        ),
        "materank" => materank(
            args.get(2).map(|s| s.as_str()).unwrap_or("games/sprt/games_hce_v8.jsonl"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(300),
            &mut out,
        ),
        "rootgen" => {
            use kairos::engine::ab::AlphaBeta;
            let path = args.get(2).map(|s| s.as_str()).unwrap_or("games/bench_ab.g");
            let text = std::fs::read_to_string(path).expect("positions");
            for (k, line) in text.lines().filter(|l| l.starts_with("G ")).enumerate() {
                let s = parse_g_line(line).unwrap();
                let e = AlphaBeta::new();
                let t = Instant::now();
                let n = e.node_order(&s, 4000).len();
                let (w, _) = HcInfo::build_hc(&s);
                writeln!(out, "pos {} dim {} actions {} in {:.1}ms", k, w.dimension(), n, t.elapsed().as_secs_f64() * 1e3).unwrap();
            }
        }
        "gameprobe" => {
            // gameprobe <file.g> [ms] : per position, the timelines (all / active), the search's
            // last report (depth, score, nodes, nps, roots) and the action, with `ms` per move.
            use kairos::engine::ab::AlphaBeta;
            use kairos::engine::Limits;
            let path = args.get(2).expect("gameprobe <file.g> [ms]");
            let ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1000);
            let text = std::fs::read_to_string(path).expect("positions");
            let stop = std::sync::atomic::AtomicBool::new(false);
            for (k, line) in text.lines().filter(|l| l.starts_with("G ")).enumerate() {
                let s = parse_g_line(line).unwrap();
                let (l0, l1) = s.get_lines_range();
                let mut e = AlphaBeta::new();
                // GAMEPROBE_THREADS: search threads (Lazy SMP).
                if let Some(t) = std::env::var("GAMEPROBE_THREADS").ok().and_then(|v| v.parse::<i64>().ok()) {
                    e.set_option("Threads", &kairos::engine::OptionValue::Int(t));
                }
                let mut last = String::new();
                let t = Instant::now();
                // GAMEPROBE_NODES: a node limit instead of `ms` (deterministic with one thread).
                let lim = match std::env::var("GAMEPROBE_NODES").ok().and_then(|v| v.parse().ok()) {
                    Some(n) => Limits { nodes: Some(n), ..Default::default() },
                    None => Limits { movetime: Some(ms), ..Default::default() },
                };
                let best = e.find_best_move(&s, &lim, &stop, &mut |m| last = m);
                let (w, _) = HcInfo::build_hc(&s);
                let (mut phys, mut arr, mut dep) = (0, 0, 0);
                let u = w.get_universe();
                for n in 0..w.first_branch_axis() {
                    for i in u[n].iter() {
                        match w.entry(n, i) {
                            kairos::core::hypercuboid::Entry::Physical { .. } => phys += 1,
                            kairos::core::hypercuboid::Entry::Arriving { .. } => arr += 1,
                            kairos::core::hypercuboid::Entry::Departing { .. } => dep += 1,
                            _ => {}
                        }
                    }
                }
                let br = if w.first_branch_axis() < w.dimension() { u[w.first_branch_axis()].iter().count() } else { 0 };
                let secs = t.elapsed().as_secs_f64();
                writeln!(out, "pos {} {} lines {} active {} dim {} phys {} arr {} dep {} branch {} | {:.2}s total {} tnps {:.0} | {} | {}", k, if s.player() { "b" } else { "w" },
                    l1 - l0 + 1, s.active_timelines(), w.dimension(), phys, arr, dep, br, secs, e.last_search_nodes(), e.last_search_nodes() as f64 / secs,
                    last.split(" pv ").next().unwrap_or(""), best.map(|a| a.to_string()).unwrap_or_default()).unwrap();
                out.flush().unwrap();
            }
            write!(out, "{}", kairos::misc::prof::report()).unwrap();
        }
        "nodeorder" => {
            // nodeorder <file.g> <k> [n] : the first n actions an interior node of the k-th
            // position would search (ORDER_NO_FUTURE=1: without optional boards, as interior nodes).
            use kairos::engine::ab::AlphaBeta;
            let text = std::fs::read_to_string(args.get(2).expect("nodeorder <file.g> <k> [n]")).expect("positions");
            let k: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            let n: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(30);
            let line = text.lines().filter(|l| l.starts_with("G ")).nth(k).expect("position");
            let s = parse_g_line(line).unwrap();
            for (i, a) in AlphaBeta::new().node_order(&s, n).iter().enumerate() {
                writeln!(out, "{:>3} {}", i, a.iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ")).unwrap();
            }
        }
        "tlcorpus" => {
            // tlcorpus <per_bucket> <games.jsonl>... : G lines of positions from the games, up to
            // per_bucket for each count of active timelines (1, 2, 3, 4-5, 6-7, 8-10, 11+), taking
            // every 7th position of each game. Prints "G ..." with the bucket as a comment before.
            use kairos::core::variants::{apply_uci_moves, position_from_uci};
            let per: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);
            let bucket = |n: usize| match n { 0 | 1 => 0, 2 => 1, 3 => 2, 4 | 5 => 3, 6 | 7 => 4, 8..=10 => 5, _ => 6 };
            let mut counts = [0usize; 7];
            'files: for path in &args[3..] {
                let text = std::fs::read_to_string(path).expect("games");
                for line in text.lines() {
                    if counts.iter().all(|&c| c >= per) {
                        break 'files;
                    }
                    let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    // TLC_MAX_EVAL: only positions the next mover scored within this (reported
                    // scale, from the game's "evals"; mates and unknown scores are left out).
                    let max_eval: Option<i64> = std::env::var("TLC_MAX_EVAL").ok().and_then(|v| v.parse().ok());
                    let book_len: usize = json_field(line, "book").and_then(|b| b.parse().ok()).unwrap_or(0);
                    let evals: Vec<Option<i64>> = line
                        .find("\"evals\":")
                        .and_then(|i| line[i..].find('[').map(|j| i + j + 1))
                        .map(|i| {
                            let rest = &line[i..];
                            rest[..rest.find(']').unwrap_or(0)].split(',').map(|x| x.trim().parse().ok()).collect()
                        })
                        .unwrap_or_default();
                    for (i, a) in acts.iter().enumerate() {
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                        if let Some(m) = max_eval {
                            let e = (i + 1).checked_sub(book_len).and_then(|k| evals.get(k).copied().flatten());
                            if e.is_none_or(|e| e.abs() > m) {
                                continue;
                            }
                        }
                        let b = bucket(s.active_timelines());
                        // TLC_MIN_LEFT: only positions with at least this many actions still to come.
                        let left: usize = std::env::var("TLC_MIN_LEFT").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
                        if (i + 1) % 7 == 0 && counts[b] < per && i + left < acts.len() {
                            counts[b] += 1;
                            writeln!(out, "# tl {}", s.active_timelines()).unwrap();
                            writeln!(out, "G 1 {} moves {} submit", pos, acts[..=i].join(" submit ")).unwrap();
                        }
                    }
                }
            }
            eprintln!("buckets {:?}", counts);
        }
        "inactivebook" => {
            // inactivebook <max> <games.jsonl>... : G lines of game positions with a timeline
            // outside the active range, at most one per game.
            use kairos::core::variants::{apply_uci_moves, position_from_uci};
            let max: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(500);
            let mut n = 0usize;
            let mut games = 0usize;
            'files: for path in &args[3..] {
                let text = std::fs::read_to_string(path).expect("games");
                for line in text.lines() {
                    if n >= max {
                        break 'files;
                    }
                    let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
                    games += 1;
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    for (i, a) in acts.iter().enumerate() {
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                        let (lo, hi) = s.get_lines_range();
                        let (amin, amax) = s.get_active_range();
                        if (lo < amin || hi > amax) && (i + 1) % 5 == 0 && i + 6 < acts.len() {
                            n += 1;
                            writeln!(out, "G 1 {} moves {} submit", pos, acts[..=i].join(" submit ")).unwrap();
                            break;
                        }
                    }
                }
            }
            eprintln!("{} positions with an inactive timeline in {} games", n, games);
        }
        "chesspos" => {
            // chesspos <max> <games.jsonl>... : the single-timeline positions of the games and the
            // move played there, as "<board fen>|<side>|<move>|<file>:<game>:<action>" (the board
            // is the present one; actions with a travel or another board are left out).
            use kairos::core::variants::{apply_uci_moves, position_from_uci};
            let max: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10000);
            let mut n = 0;
            'files: for path in &args[3..] {
                let text = std::fs::read_to_string(path).expect("games");
                for (g, line) in text.lines().enumerate() {
                    let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
                    let book: usize = json_field(line, "book").and_then(|b| b.parse().ok()).unwrap_or(0);
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    for (i, a) in acts.iter().enumerate() {
                        let (lo, hi) = s.get_lines_range();
                        if lo == hi && i >= book && !a.contains(' ') && a.matches('(').count() == 1 {
                            let (t, c) = s.get_timeline_end(lo);
                            if let Some((_, _, _, fen)) = s.multiverse().get_boards(true).into_iter().find(|b| b.0 == lo && b.1 == t && b.2 == c) {
                                let mv = &a[a.find(')').unwrap() + 1..];
                                writeln!(out, "{}|{}|{}|{}:{}:{}", fen, if c { "b" } else { "w" }, mv, path, g, i).unwrap();
                                n += 1;
                                if n >= max {
                                    break 'files;
                                }
                            }
                        }
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                    }
                }
            }
        }
        "chessfeat" => {
            // chessfeat <labels.tsv> <out.bin> [every=1] [max=1000000]: standard-chess term counts
            // (white minus black) of labelled positions, for scripts/chess/fit_chess.py.
            // Record: i16 phase, i16 side (1 black), i32 cp, then `chess::t::COUNT` i16.
            use kairos::core::board::Board;
            use kairos::engine::chess::{analyze, terms, threats, t, CountSink};
            let every: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1);
            let max: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
            let text = std::fs::read_to_string(&args[2]).expect("labels");
            let mut w = std::io::BufWriter::new(std::fs::File::create(&args[3]).expect("out"));
            let mut n = 0usize;
            for (li, line) in text.lines().enumerate() {
                if li % every != 0 {
                    continue;
                }
                let mut it = line.split('\t');
                let (Some(fen), _, Some(cp)) = (it.next(), it.next(), it.next()) else { continue };
                let Ok(cp) = cp.parse::<i32>() else { continue };
                let mut ff = fen.split(' ');
                let (Some(place), Some(side)) = (ff.next(), ff.next()) else { continue };
                let Ok(b) = Board::from_fen(place, 8, 8) else { continue };
                let Some(info) = analyze(&b, 8, 8, true) else { continue };
                let black = side == "b";
                if info.in_check(black as usize) {
                    continue;
                }
                let mut v = [0i32; t::COUNT];
                for c in 0..2 {
                    let mut sink = CountSink([0; t::COUNT]);
                    terms(&info, c, &mut sink);
                    threats(&info, c, if (c == 1) == black { t::THREAT_M } else { t::THREAT_W }, &mut sink);
                    for (vi, &x) in v.iter_mut().zip(sink.0.iter()).take(t::COUNT) {
                        *vi += if c == 0 { x } else { -x };
                    }
                }
                w.write_all(&(info.phase as i16).to_le_bytes()).unwrap();
                w.write_all(&(black as i16).to_le_bytes()).unwrap();
                w.write_all(&cp.to_le_bytes()).unwrap();
                for x in v {
                    w.write_all(&(x.clamp(-32000, 32000) as i16).to_le_bytes()).unwrap();
                }
                n += 1;
                if n >= max {
                    break;
                }
            }
            writeln!(out, "{} records of {} terms", n, t::COUNT).unwrap();
        }
        "chessbench" => {
            // chessbench <labels.tsv> [n=20000] [reps=20]: ns per board of the standard-chess terms
            // next to the rest of `hce::board_terms`.
            use kairos::core::board::Board;
            let n: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20000);
            let reps: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(20);
            let text = std::fs::read_to_string(&args[2]).expect("labels");
            let boards: Vec<Board> =
                text.lines().step_by(97).filter_map(|l| Board::from_fen(l.split(' ').next()?, 8, 8).ok()).take(n).collect();
            let mut acc = 0i64;
            let t0 = Instant::now();
            for _ in 0..reps {
                for b in &boards {
                    let c = kairos::engine::chess::board_chess(std::hint::black_box(b), 8, 8);
                    acc += c.v[0][1] as i64 + c.thr[1][0] as i64;
                }
            }
            let ns = t0.elapsed().as_nanos() as f64 / (reps * boards.len()) as f64;
            let t1 = Instant::now();
            for _ in 0..reps {
                for b in &boards {
                    acc += std::mem::size_of_val(&kairos::engine::hce::board_terms(std::hint::black_box(b), 8, 8)) as i64;
                }
            }
            let ns2 = t1.elapsed().as_nanos() as f64 / (reps * boards.len()) as f64;
            writeln!(out, "{} boards: chess {:.0} ns/board, rest of board_terms {:.0} ns/board (checksum {})", boards.len(), ns, ns2, acc).unwrap();
        }
        "legalcheck" => {
            // legalcheck <file.g>... : every legal action of each position, enumerated with and
            // without the problem memos (best-first in the engine's order, and depth-first in
            // natural order); prints positions where the sets differ.
            use kairos::core::hypercuboid::NO_PROBLEM_MEMO;
            use kairos::engine::ab::AlphaBeta;
            use std::sync::atomic::Ordering;
            let (mut n, mut checked, mut bad) = (0, 0, 0);
            for path in &args[2..] {
                let text = std::fs::read_to_string(path).expect("positions");
                for line in text.lines().filter(|l| l.starts_with("G ")) {
                    let Ok(s) = parse_g_line(line) else { continue };
                    n += 1;
                    let in_check = s.has_phantom_check();
                    checked += in_check as usize;
                    let all = |memo: bool| -> (Vec<String>, Vec<String>) {
                        NO_PROBLEM_MEMO.store(!memo, Ordering::Relaxed);
                        let mut a: Vec<String> = AlphaBeta::new().node_order(&s, 200_000).iter().map(|x| format!("{:?}", x)).collect();
                        let (w, ss) = HcInfo::build_hc(&s);
                        let mut b: Vec<String> = w.search(&s, ss).take(200_000).map(|x| format!("{:?}", x)).collect();
                        a.sort();
                        b.sort();
                        (a, b)
                    };
                    let (a0, b0) = all(false);
                    let (a1, b1) = all(true);
                    if a0 != a1 || b0 != b1 || a0 != b0 {
                        bad += 1;
                        writeln!(out, "DIFF check {} | bf {} vs {} | dfs {} vs {} | {}", in_check, a0.len(), a1.len(), b0.len(), b1.len(), &line[..line.len().min(120)]).unwrap();
                    }
                }
            }
            NO_PROBLEM_MEMO.store(false, Ordering::Relaxed);
            writeln!(out, "positions {} in check {} differing {}", n, checked, bad).unwrap();
        }
        "depthstat" => {
            use kairos::engine::ab::AlphaBeta;
            use kairos::engine::Limits;
            let path = args.get(2).map(|s| s.as_str()).unwrap_or("games/sprt/games_timeline_scaled_300.jsonl");
            let ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(100);
            let positions = mate_positions(path, 60);
            let stop = std::sync::atomic::AtomicBool::new(false);
            let mut hist = std::collections::BTreeMap::new();
            for p in &positions {
                let mut e = AlphaBeta::new();
                let mut last = String::new();
                e.find_best_move(p, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| last = m);
                let d: u32 = last.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
                let roots: u32 = last.split_whitespace().skip_while(|w| *w != "roots").nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
                *hist.entry(d).or_insert(0) += 1;
                writeln!(out, "depth {} roots {} nodes {}", d, roots, last.split_whitespace().skip_while(|w| *w != "nodes").nth(1).unwrap_or("?")).unwrap();
            }
            writeln!(out, "{:?}", hist).unwrap();
        }
        "puzzles" => puzzles(
            args.get(2).map(|s| s.as_str()).unwrap_or("data/puzzles.g"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(15000),
            &mut out,
        ),
        "matex" => {
            // matex <n> : exact (no pruning) mate in n for the side to move, per G line on stdin.
            let n: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let t0 = Instant::now();
                let r = exact_mate(&s, n);
                let txt = r.as_ref().map(|a| {
                    let act = kairos::core::action::Action::from_moveseq(a, &s);
                    let mut os = s.clone();
                    act.moves().iter().map(|em| { let t = em.lan(&os); if let Some(m) = os.normalize_promotion(*em) { os.apply_ext::<true>(m); } t }).collect::<Vec<_>>().join(" ")
                });
                writeln!(out, "mate in {}: {:?} ({:.1}s)", n, txt, t0.elapsed().as_secs_f64()).unwrap();
                out.flush().unwrap();
            }
        }
        "mate2" => {
            // Exact (full-width) mate-in-1/2 check: every white first action that forces mate
            // next turn, with each black reply and the white action that mates it.
            // `mate2 1` checks mate in 1 only.
            let only1 = args.get(2).map(|s| s.as_str()) == Some("1");
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let txt = |st: &State, a: &MoveSeq| {
                    let act = kairos::core::action::Action::from_moveseq(a, st);
                    let mut os = st.clone();
                    act.moves().iter().map(|em| { let t = em.lan(&os); if let Some(n) = os.normalize_promotion(*em) { os.apply_ext::<true>(n); } t }).collect::<Vec<_>>().join(" ")
                };
                let (w, ss) = HcInfo::build_hc(&s);
                let firsts: Vec<MoveSeq> = w.search(&s, ss).collect();
                writeln!(out, "{} white actions", firsts.len()).unwrap();
                for a in &firsts {
                    let Some(q) = apply_seq(&s, a) else { continue };
                    if is_mated(&q) {
                        writeln!(out, "MATE IN 1: {}", txt(&s, a)).unwrap();
                        continue;
                    }
                    if only1 {
                        continue;
                    }
                    let (wq, ssq) = HcInfo::build_hc(&q);
                    let replies: Vec<MoveSeq> = wq.search(&q, ssq).collect();
                    if replies.is_empty() {
                        continue; // stalemate
                    }
                    let mut mates = Vec::new();
                    let mut ok = true;
                    for r in &replies {
                        let Some(q2) = apply_seq(&q, r) else { ok = false; break };
                        let (w2, ss2) = HcInfo::build_hc(&q2);
                        match w2.search(&q2, ss2).find(|c| apply_seq(&q2, c).map(|q3| is_mated(&q3)).unwrap_or(false)) {
                            Some(c) => mates.push((txt(&q, r), txt(&q2, &c))),
                            None => { ok = false; break; }
                        }
                    }
                    if ok {
                        writeln!(out, "MATE IN 2: {}  ({} black replies)", txt(&s, a), replies.len()).unwrap();
                        for (r, c) in mates {
                            writeln!(out, "    {:<28} -> {}", r, c).unwrap();
                        }
                    }
                }
            }
        }
        "evalpos" => {
            // evalpos <file.g> [ms] : static evaluation breakdown (white's view) and a short
            // search of each G line.
            use kairos::engine::hce;
            let ms: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1000);
            let text = std::fs::read_to_string(&args[2]).expect("positions");
            for line in text.lines().filter(|l| l.starts_with("G ")) {
                let s = parse_g_line(line).unwrap();
                let w = hce::tuned_weights();
                let sd = hce::sides(&s);
                let f = hce::features_from(&sd, &s, false);
                let black = s.get_present().1;
                let base = hce::score(&f, &w, black);
                let res = kairos::engine::evalnet::embedded()
                    .map(|n| n.residual(&kairos::engine::evalnet::inputs_from(&sd, &s, hce::score(&f, &w, black))))
                    .unwrap_or(0);
                let sg = if black { -1 } else { 1 };
                writeln!(out, "present {:?}: hce {} net residual {} total {} (white's view)", s.get_present(), sg * base, sg * res, sg * (base + res)).unwrap();
                let mut terms: Vec<(f32, usize)> =
                    (0..hce::NF).filter(|&i| f[i] != 0).map(|i| (w[i] * f[i] as f32, i)).collect();
                terms.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
                for (v, i) in terms.iter().take(14) {
                    write!(out, " {}={}({:+.0})", hce::FEATURE_NAMES[*i], f[*i], v).unwrap();
                }
                writeln!(out).unwrap();
                write!(out, " 5D (white, black):").unwrap();
                for i in hce::si::TRAVEL_PAST..hce::si::COUNT {
                    let (a, b) = (sd.side[0][i], sd.side[1][i]);
                    if a != 0 || b != 0 {
                        write!(out, " {}=({},{})", hce::FEATURE_NAMES[hce::fi::DANGER_5D + i - hce::si::TRAVEL_PAST], a, b).unwrap();
                    }
                }
                writeln!(out).unwrap();
                if ms > 0 {
                    let mut e = kairos::engine::ab::AlphaBeta::new();
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    let depth = std::env::var("EVALPOS_DEPTH").ok().and_then(|d| d.parse().ok());
                    let limits = kairos::engine::Limits { movetime: Some(ms), depth, ..Default::default() };
                    let mut last = String::new();
                    let verbose = std::env::var_os("EVALPOS_INFO").is_some();
                    let best = e.find_best_move(&s, &limits, &stop, &mut |m| {
                        if verbose {
                            eprintln!("    {}", m);
                        }
                        last = m
                    });
                    writeln!(out, "  search {}ms: {} | {}", ms, best.map(|a| a.to_string()).unwrap_or_default(), last).unwrap();
                }
            }
        }
        "netdata" => netdata(&args[2..], &mut out),
        "nnuedata" => nnuedata(&args[2..], &mut out),
        "xthreat" => xthreat(&args[2..], &mut out),
        "blendfit" => blendfit(&args[2..], &mut out),
        "corrbias" => corrbias(&args[2..], &mut out),
        "reachaudit" => reachaudit(&args[2..], &mut out),
        "corrsim" => corrsim(&args[2..], &mut out),
        "nnueeval" => nnueeval(&args[2..], &mut out),
        "nnuerandom" => nnuerandom(&args[2..], &mut out),
        "nnuerecs" => nnuerecs(&args[2..], &mut out),
        "nnuerel" => nnuerel(&args[2..], &mut out),
        "labelpick" => labelpick(&args[2..], &mut out),
        "missprobe" => missprobe(&args[2..], &mut out),
        "swings" => swings(&args[2..], &mut out),
        "hardgen" => hardgen(&args[2..], &mut out),
        "leafgen" => leafgen(&args[2..], &mut out),
        "labelrun" => labelrun(&args[2..], &mut out),
        "netcheck" => {
            // Residuals of the first records of a netdata file under a net blob.
            use kairos::engine::evalnet::{Net, NI};
            let net = Net::from_bytes(&std::fs::read(&args[2]).unwrap()).expect("net");
            let raw = std::fs::read(&args[3]).unwrap();
            let f: Vec<f32> = raw.chunks_exact(4).take(4 * (NI + 4)).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            for r in f.chunks_exact(NI + 4) {
                let x: [f32; NI] = r[..NI].try_into().unwrap();
                write!(out, "{} ", net.residual(&x)).unwrap();
            }
            writeln!(out).unwrap();
        }
        "futurestats" => {
            // How often engine actions move on boards other than the mandatory ones (boards
            // ahead of the present or on inactive timelines), by kind of move.
            use kairos::core::variants::{apply_uci_moves, position_from_uci};
            let (mut actions, mut with_future) = (0usize, 0usize);
            let (mut phys, mut dep, mut arr) = (0usize, 0usize, 0usize);
            let mut optional_boards = 0usize;
            for f in &args[2..] {
                for line in std::fs::read_to_string(f).expect("games").lines() {
                    let (Some(pos), Some(moves), Some(n)) = (json_field(line, "position"), json_field(line, "moves"), json_field(line, "actions")) else { continue };
                    let n: usize = n.parse().unwrap_or(0);
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    for (i, a) in acts.iter().enumerate() {
                        if i + n >= acts.len() {
                            let present = s.get_present();
                            let (amin, amax) = s.get_active_range();
                            let mandatory = |l: i32| l >= amin && l <= amax && s.get_timeline_end(l) == present;
                            let ts = s.get_timeline_status();
                            optional_boards += ts.optional.len();
                            actions += 1;
                            let mut fut = false;
                            for tok in a.split_whitespace() {
                                let Ok(em) = kairos::core::action::ExtMove::parse(tok) else { continue };
                                let (fl, tl) = (em.fm.from.l(), em.fm.to.l());
                                let from_future = !mandatory(fl);
                                let same_board = em.fm.from.tl() == em.fm.to.tl();
                                let onto_future = !same_board && s.get_timeline_end(tl) == (em.fm.to.t(), present.1) && !mandatory(tl);
                                if from_future && same_board { phys += 1; fut = true; }
                                if from_future && !same_board { dep += 1; fut = true; }
                                if onto_future { arr += 1; fut = true; }
                            }
                            with_future += fut as usize;
                        }
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                    }
                }
            }
            writeln!(out, "engine actions {} | with a move on a non-mandatory board {} ({:.2}%) | physical {} departures {} arrivals {} | optional boards per action {:.2}",
                actions, with_future, 100.0 * with_future as f64 / actions.max(1) as f64, phys, dep, arr, optional_boards as f64 / actions.max(1) as f64).unwrap();
        }
        "bookeval" => bookeval(&args[2..], &mut out),
        "bookexact" => bookexact(&args[2..], &mut out),
        "mate1recall" => mate1recall(&args[2..], &mut out),
        "matescan" => matescan(&args[2..], &mut out),
        "matekinds" => matekinds(&args[2..], &mut out),
        "depthtl" => depthtl(&args[2..], &mut out),
        "nodebench" => {
            // nodebench file.g [cap] [ms]: travel_mate and move-loop enumeration per node.
            let path = args.get(2).expect("file");
            let cap: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(200);
            let ms: u64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(10000);
            let verbose = std::env::var_os("NB_VERBOSE").is_some();
            let text = std::fs::read_to_string(path).unwrap();
            let stop = std::sync::atomic::AtomicBool::new(false);
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let (mut ttm, mut tml) = (0.0, 0.0);
            for (k, line) in text.lines().filter(|l| l.starts_with("G ")).enumerate() {
                let s = parse_g_line(line).unwrap();
                let mut e = kairos::engine::ab::AlphaBeta::new();
                let _g = kairos::core::hypercuboid::interrupt_on(&stop, Some(Instant::now() + std::time::Duration::from_millis(ms)));
                let (tm, tm_ms, ml, ml_ms, n) = e.bench_node(&s, cap);
                (tm.as_str(), ml.as_str()).hash(&mut h);
                ttm += tm_ms;
                tml += ml_ms;
                writeln!(out, "node {} tl {} travel_mate {:.1}ms move_loop {:.1}ms ({} actions, {})", k, s.active_timelines(), tm_ms, ml_ms, n, ml.split(':').next().unwrap()).unwrap();
                if verbose {
                    writeln!(out, "  {}
  {}", tm, ml).unwrap();
                }
                out.flush().unwrap();
            }
            writeln!(out, "nodeoracle {:016x} travel_mate {:.1}ms move_loop {:.1}ms", h.finish(), ttm, tml).unwrap();
            write!(out, "{}", kairos::misc::prof::report()).unwrap();
        }
        "abbench" => {
            // SAMPLE_PROF=1: sample the search thread's instruction pointer (`sampler`) and print
            // the hottest functions after the bench (build with `--profile profiling` for names).
            let sampler = std::env::var_os("SAMPLE_PROF").map(|_| sampler::Sampler::start());
            abbench(
                args.get(2).map(|s| s.as_str()).unwrap_or("data/bench_ab.g"),
                args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20),
                &mut out,
            );
            if let Some(sp) = sampler {
                write!(out, "{}", sp.finish(40)).unwrap();
            }
        }
        "overrunpos" => overrunpos(&args[2..], &mut out),
        "firstact" => firstact(args.get(2).map(|s| s.as_str()).unwrap_or("games/ov_hard.g"), args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20000), &mut out),
        "overrun" => overrun(
            args.get(2).map(|s| s.as_str()).expect("overrun <games.jsonl> [threads] [ms] [games] [step]"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(8),
            args.get(4).and_then(|s| s.parse().ok()).unwrap_or(100),
            args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1000),
            args.get(6).and_then(|s| s.parse().ok()).unwrap_or(1),
            &mut out,
        ),
        "smpbench" => smpbench(
            args.get(2).map(|s| s.as_str()).unwrap_or("data/bench_ab.g"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1000),
            args.get(4).map(|s| s.split(',').filter_map(|t| t.parse().ok()).collect()).unwrap_or_else(|| vec![1, 2, 4, 8]),
            &mut out,
        ),
        "naive" => {
            use kairos::core::naive::{is_legal_action, naive_actions};
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let naive: std::collections::BTreeSet<String> = naive_actions(&s, 1_000_000).iter().map(seq_string).collect();
                let legal_naive = naive_actions(&s, 1_000_000).iter().filter(|a| is_legal_action(&s, a)).count();
                let (w, ss) = HcInfo::build_hc(&s);
                let hc: Vec<MoveSeq> = w.search(&s, ss).collect();
                let hc_legal = hc.iter().filter(|a| is_legal_action(&s, a)).count();
                let hcs: std::collections::BTreeSet<String> = hc.iter().map(seq_string).collect();
                writeln!(out, "naive {} (validated legal {}) | hc {} (legal {}) | hc-only {} naive-only {}",
                    naive.len(), legal_naive, hcs.len(), hc_legal, hcs.difference(&naive).count(), naive.difference(&hcs).count()).unwrap();
                if std::env::var("SHOW").is_ok() {
                    for a in naive.difference(&hcs).take(10) {
                        writeln!(out, "  naive-only {}", a).unwrap();
                    }
                }
            }
        }
        "slicecheck" => {
            use kairos::core::hypercuboid::Entry;
            use kairos::core::naive::naive_actions;
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let (w, mut ss) = HcInfo::build_hc(&s);
                let dim = w.dimension();
                let nb = w.first_branch_axis();
                // Map every legal action to its point.
                let mut targets: Vec<(String, Vec<u32>)> = Vec::new();
                for act in naive_actions(&s, 100000) {
                    let mut pt = vec![0u32; dim];
                    let mut ok = true;
                    let mut branch_k = 0;
                    for m in &act {
                        let phys = m.from.tl() == m.to.tl();
                        let nonbranch = !phys && s.get_timeline_end(m.to.l()) == (m.to.t(), s.get_present().1)
                            && !act.iter().any(|o| o.from.l() == m.to.l() && o != m);
                        let find = |n: usize, f: &dyn Fn(&Entry) -> bool| (0..w.axis_len(n) as u32).find(|&i| f(w.entry(n, i)));
                        if phys {
                            let n = w.line_to_axis(m.from.l()).unwrap();
                            match find(n, &|e| matches!(e, Entry::Physical { m: x, .. } if x == m)) { Some(i) => pt[n] = i, None => ok = false }
                        } else {
                            let nf = w.line_to_axis(m.from.l()).unwrap();
                            match find(nf, &|e| matches!(e, Entry::Departing { from, .. } if *from == m.from)) { Some(i) => pt[nf] = i, None => ok = false }
                            let na = if nonbranch { w.line_to_axis(m.to.l()).unwrap() } else { branch_k += 1; nb + branch_k - 1 };
                            match find(na, &|e| matches!(e, Entry::Arriving { m: x, .. } if x == m)) { Some(i) => pt[na] = i, None => ok = false }
                        }
                    }
                    if ok { targets.push((seq_string(&act), pt)); } else { writeln!(out, "unmapped {}", seq_string(&act)).unwrap(); }
                }
                writeln!(out, "{} targets mapped, dim {} new_axis {}", targets.len(), dim, nb).unwrap();
                let order = kairos::misc::ordering::HcOrdering::Natural;
                let mut yielded = std::collections::HashSet::new();
                let mut alive: Vec<bool> = targets.iter().map(|t| ss.contains(&t.1)).collect();
                writeln!(out, "initially contained: {}", alive.iter().filter(|&&a| a).count()).unwrap();
                let mut step = 0;
                while !ss.is_empty() && step < 100000 {
                    step += 1;
                    let mut hc = ss.pop_back().unwrap();
                    let before = ss.clone();
                    let hc0 = hc.clone();
                    let mut psc = kairos::core::hypercuboid::PointScratch::default();
                    let pt = if w.take_point(&mut hc, &order, &mut psc) { Some(psc.point) } else { None };
                    let Some(pt) = pt else {
                        for (k, t) in targets.iter().enumerate() {
                            if alive[k] && hc0.contains(&t.1) && !before.contains(&t.1) { writeln!(out, "step {} take_point dropped {}", step, t.0).unwrap(); alive[k] = false; }
                        }
                        continue;
                    };
                    for (k, t) in targets.iter().enumerate() {
                        if alive[k] && hc0.contains(&t.1) && !hc.contains(&t.1) && !before.contains(&t.1) { writeln!(out, "step {} take_point pruning dropped {}", step, t.0).unwrap(); alive[k] = false; }
                    }
                    let (kind, prob) = if let Some(p) = w.jump_order_consistent(&s, &pt, &hc) { ("jump_order", Some(p)) }
                        else if let Some(p) = w.test_present(&s, &pt, &hc) { ("test_present", Some(p)) }
                        else if let Some(p) = w.test_wasted(&s, &pt, &hc) { ("test_wasted", Some(p)) }
                        else if let Some(p) = w.find_checks(&s, &pt, &hc, &mut Default::default()) { ("find_checks", Some(p)) } else { ("ok", None) };
                    match prob {
                        None => { yielded.insert(pt.clone()); ss.concat(hc.remove_point(&pt)); }
                        Some(problem) => {
                            ss.push_back(hc.clone());
                            ss.remove_slice_backwards(&problem, true, 10, 1);
                            for (k, t) in targets.iter().enumerate() {
                                if alive[k] && !ss.contains(&t.1) && !yielded.contains(&t.1) && problem.contains(&t.1) {
                                    writeln!(out, "step {} {} slice dropped {} (point {:?}; slice {:?})", step, kind, t.0, pt, problem.fixed).unwrap();
                                    alive[k] = false;
                                }
                            }
                        }
                    }
                    for (k, t) in targets.iter().enumerate() {
                        if alive[k] && !ss.contains(&t.1) && !yielded.contains(&t.1) { writeln!(out, "step {} lost (other) {}", step, t.0).unwrap(); alive[k] = false; }
                    }
                }
                writeln!(out, "yielded {} points in {} steps", yielded.len(), step).unwrap();
            }
        }
        "explain" => {
            // explain <action moves...> : timeline geometry before/after an action
            let act: Vec<kairos::core::action::FullMove> =
                args[2..].iter().map(|t| kairos::core::action::FullMove::parse(t).unwrap()).collect();
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let show = |s: &kairos::core::state::State, out: &mut dyn Write| {
                    let (a, b) = s.get_lines_range();
                    writeln!(out, "  present {:?} apparent {:?} lines {}..{} active {:?}", s.get_present(), s.apparent_present(), a, b, s.get_active_range()).unwrap();
                    for l in a..=b {
                        writeln!(out, "    L{} start {:?} end {:?}", l, s.get_timeline_start(l), s.get_timeline_end(l)).unwrap();
                    }
                };
                show(&s, &mut out);
                let ts = s.get_timeline_status();
                writeln!(out, "  mandatory {:?} optional {:?} unplayable {:?}", ts.mandatory, ts.optional, ts.unplayable).unwrap();
                let mut c = s.clone();
                for &m in &act {
                    let ok = c.apply_move::<false>(m);
                    writeln!(out, "  apply {} -> {} ; present {:?} apparent {:?} active {:?}", m, ok, c.get_present(), c.apparent_present(), c.get_active_range()).unwrap();
                }
                let sub = c.submit::<false>();
                writeln!(out, "  submit {} ; check {:?}", sub, c.first_check(c.get_present().1)).unwrap();
                show(&c, &mut out);
            }
        }
        "validate" => {
            // HC search (several orderings/modes) vs exhaustive naive search (its actions
            // without wasted moves).
            use kairos::core::hypercuboid::HcCursor;
            use kairos::core::naive::{naive_actions_budget, wastes_moves};
            let limit: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(20000);
            let (mut checked, mut skipped, mut bad) = (0, 0, 0);
            for (idx, line) in stdin.lock().lines().enumerate() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let Some(naive) = naive_actions_budget(&s, limit + 1, 200_000) else {
                    skipped += 1;
                    continue;
                };
                if naive.len() > limit {
                    skipped += 1;
                    continue;
                }
                let want: std::collections::BTreeSet<String> = naive.iter().filter(|a| !wastes_moves(&s, a)).map(seq_string).collect();
                checked += 1;
                let mut results = Vec::new();
                for variant in 0..5u64 {
                    let (w, ss) = HcInfo::build_hc(&s);
                    if variant == 2 {
                        // The engine's best-first enumeration.
                        let acts = kairos::engine::ab::AlphaBeta::new().node_order(&s, limit * 2 + 1);
                        results.push(acts.iter().map(seq_string).collect());
                        continue;
                    }
                    let order = match variant {
                        0 => kairos::misc::ordering::HcOrdering::Natural,
                        1 => kairos::engine::ab::AlphaBeta::new().ordering(&s, &w),
                        v => shuffled_order(&w, v),
                    };
                    let mut cur = HcCursor::new(ss, order);
                    let mut got = std::collections::BTreeSet::new();
                    while let Some(a) = cur.next(&w, &s) {
                        got.insert(seq_string(&a));
                        if got.len() > limit * 2 { break; }
                    }
                    results.push(got);
                }
                if results.iter().any(|g| *g != want) {
                    bad += 1;
                    let counts: Vec<usize> = results.iter().map(|g| g.len()).collect();
                    let extra: Vec<usize> = results.iter().map(|g| g.difference(&want).count()).collect();
                    writeln!(out, "MISMATCH pos {} naive {} hc {:?} extra {:?}
{}", idx, want.len(), counts, extra, line).unwrap();
                    out.flush().unwrap();
                }
            }
            writeln!(out, "checked {} skipped {} mismatched {}", checked, skipped, bad).unwrap();
        }
        "ordercheck" => {
            // Legal-action counts under the natural, engine and shuffled orders must agree.
            use kairos::core::hypercuboid::HcCursor;
            let cap: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(20000);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                let (w, ss) = HcInfo::build_hc(&s);
                let natural = w.search(&s, ss).take(cap).count();
                let best_first = kairos::engine::ab::AlphaBeta::new().node_order(&s, cap).len();
                let mut shuffled = Vec::new();
                for seed in 1..=6u64 {
                    let (w2, ss2) = HcInfo::build_hc(&s);
                    let mut cur = HcCursor::new(ss2, shuffled_order(&w2, seed));
                    let mut k = 0;
                    while k < cap && cur.next(&w2, &s).is_some() {
                        k += 1;
                    }
                    shuffled.push(k);
                }
                writeln!(out, "natural {} best-first {} shuffled {:?} dim {} new_axis {}", natural, best_first, shuffled, w.dimension(), w.first_branch_axis()).unwrap();
            }
        }
        "rules" => {
            // rules [cap] [nomate] : per-position rules dump (boards, moves, checks, mate type,
            // up to `cap` actions) for cross-checking other implementations.
            // Coordinates are "l,t,x,y" in internal timeline numbering (y = 0 is rank 1).
            let cap: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
            let mate = args.get(3).map(|s| s.as_str()) != Some("nomate");
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                writeln!(out, "{}", line).unwrap();
                match parse_g_line(&line) {
                    Ok(s) => rules_dump(&s, cap, mate, &mut out),
                    Err(e) => writeln!(out, "E {}", e).unwrap(),
                }
                out.flush().unwrap();
            }
        }
        "randplay" => {
            // randplay <plies> <games> <seed> [branchy] : random legal games from each start
            // position, printing a "G" line for every position reached ("branchy" prefers, out
            // of a few random actions, one that time travels the most).
            use kairos::core::action::ExtMove;
            use kairos::core::hypercuboid::HcCursor;
            let plies: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
            let games: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1);
            let mut rng_state: u64 = args.get(4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1).wrapping_mul(0x9E3779B97F4A7C15) | 1;
            let mut next_u32 = move || {
                rng_state ^= rng_state << 13;
                rng_state ^= rng_state >> 7;
                rng_state ^= rng_state << 17;
                (rng_state >> 32) as u32
            };
            let branchy = args.get(5).map(|s| s.as_str()) == Some("branchy");
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                for _ in 0..games {
                    let mut s = parse_g_line(&line).unwrap();
                    let mut hist = if line.contains(" moves") { line.clone() } else { format!("{} moves", line) };
                    for _ in 0..plies {
                        writeln!(out, "{}", hist).unwrap();
                        let (w, ss) = HcInfo::build_hc(&s);
                        let order = shuffled_order(&w, next_u32() as u64);
                        let mut cur = HcCursor::new(ss, order);
                        let a = if branchy {
                            // Up to 200 legal actions; pick at random among those that time travel.
                            let mut acts = Vec::new();
                            while acts.len() < 200 {
                                match cur.next(&w, &s) {
                                    Some(a) => acts.push(a),
                                    None => break,
                                }
                            }
                            let jumping: Vec<usize> =
                                (0..acts.len()).filter(|&i| acts[i].iter().any(|m| m.from.tl() != m.to.tl())).collect();
                            if acts.is_empty() {
                                break;
                            }
                            let i = if jumping.is_empty() {
                                next_u32() as usize % acts.len()
                            } else {
                                jumping[next_u32() as usize % jumping.len()]
                            };
                            acts.swap_remove(i)
                        } else {
                            match cur.next(&w, &s) {
                                Some(a) => a,
                                None => break,
                            }
                        };
                        for &m in &a {
                            let em = ExtMove::resolve(m, &s);
                            hist += &format!(" {}", em);
                            assert!(s.apply_ext::<false>(em));
                        }
                        hist += " submit";
                        assert!(s.submit::<false>());
                    }
                }
                out.flush().unwrap();
            }
        }
        "replay" => {
            // replay : parse each "G" line (applying its moves) and print the ones that fail.
            let (mut ok, mut bad) = (0, 0);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                match parse_g_line(&line) {
                    Ok(_) => ok += 1,
                    Err(e) => {
                        bad += 1;
                        writeln!(out, "E {}
{}", e, line).unwrap();
                    }
                }
            }
            writeln!(out, "replayed {} failed {}", ok, bad).unwrap();
        }
        "playcheck" => {
            // playcheck : for each "G" game line, replay its moves and check at every submit that the
            // action just played is legal and that the position before it was not reported as mate.
            use kairos::core::action::{ExtMove, FullMove};
            use kairos::core::naive::is_legal_action;
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let (head, moves) = match line.find(" moves") {
                    Some(i) => (&line[..i], &line[i + 6..]),
                    None => (&line[..], ""),
                };
                let mut s = match parse_g_line(head) {
                    Ok(s) => s,
                    Err(e) => {
                        writeln!(out, "E {}", e).unwrap();
                        continue;
                    }
                };
                let (mut ply, mut problems) = (0, Vec::new());
                let mut act: Vec<FullMove> = Vec::new();
                let mut before = s.clone();
                for tok in moves.split_whitespace() {
                    if tok == "submit" {
                        let mate = before.get_mate_type();
                        if mate != MateType::None {
                            problems.push(format!("ply {} mate {} before a played action", ply, mate_name(mate)));
                        }
                        if !is_legal_action(&before, &act) {
                            problems.push(format!("ply {} action not legal: {}", ply, seq_string(&MoveSeq::from(&act[..]))));
                        }
                        if !s.submit::<false>() {
                            problems.push(format!("ply {} cannot submit", ply));
                            break;
                        }
                        ply += 1;
                        act.clear();
                        before = s.clone();
                    } else {
                        let mv = match ExtMove::parse(tok) {
                            Ok(m) => m,
                            Err(e) => {
                                problems.push(format!("ply {} {}", ply, e));
                                break;
                            }
                        };
                        match s.normalize_promotion(mv) {
                            Some(n) if s.apply_ext::<false>(n) => act.push(mv.fm),
                            _ => {
                                problems.push(format!("ply {} cannot apply {}", ply, tok));
                                break;
                            }
                        }
                    }
                }
                let end = if act.is_empty() { mate_name(s.get_mate_type()) } else { "partial" };
                writeln!(out, "R plies {} end {} problems {}", ply, end, problems.len()).unwrap();
                for p in &problems {
                    writeln!(out, "  {}", p).unwrap();
                }
                out.flush().unwrap();
            }
        }
        "hcverify" => {
            // hcverify [cap] [seeds] : checks that every action generator the engine uses yields
            // exactly the hypercuboid search's legal actions. Above `cap` actions, only the first
            // `cap` of each generator are checked for legality.
            let cap: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(5000);
            let seeds: u64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(2);
            let (mut positions, mut complete, mut actions, mut bad, mut repeating) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                positions += 1;
                match hcverify(&s, cap, seeds) {
                    Ok((n, full, repeats)) => {
                        actions += n as u64;
                        complete += full as u64;
                        if let Some(r) = repeats {
                            repeating += 1;
                            writeln!(out, "REPEATS {}\n  {}", r, line).unwrap();
                        }
                    }
                    Err(e) => {
                        bad += 1;
                        writeln!(out, "MISMATCH {}\n  {}", e, line).unwrap();
                        out.flush().unwrap();
                    }
                }
            }
            writeln!(out, "hcverify positions {} (complete sets {}) actions {} mismatches {} with repeated actions {}", positions, complete, actions, bad, repeating)
                .unwrap();
        }
        "bookgen" => {
            // bookgen [source] : the opening book file (data/book_theory.txt) from its annotated
            // 5dpgn source.
            let path = args.get(2).map(|s| s.as_str()).unwrap_or("data/book_theory_src.txt");
            let src = std::fs::read_to_string(path).expect("book source");
            // The tuning layer (data/book_tuning.txt) when it exists, or the file named by the third argument.
            let tuning = std::fs::read_to_string(args.get(3).map(|s| s.as_str()).unwrap_or("data/book_tuning.txt")).unwrap_or_default();
            match kairos::engine::book::generate_tuned(&src, &tuning) {
                Ok(text) => {
                    write!(out, "{}", text).unwrap();
                    let b = kairos::engine::book::Book::parse(&text).expect("generated book parses");
                    let (p, m) = b.size();
                    eprintln!("book: {} positions, {} actions", p, m);
                }
                Err(e) => {
                    eprintln!("{}", e);
                    std::process::exit(1);
                }
            }
        }
        "tacticsgen" => {
            // tacticsgen [source] : the tactics suite (data/tactics.g) from its 5dpgn source.
            let path = args.get(2).map(|s| s.as_str()).unwrap_or("data/tactics_src.txt");
            let src = std::fs::read_to_string(path).expect("tactics source");
            let mut notes = Vec::new();
            match kairos::misc::tactics::generate_with_notes(&src, &mut notes) {
                Ok(text) => {
                    write!(out, "{}", text).unwrap();
                    let n = kairos::misc::tactics::parse(&text).expect("generated suite parses").len();
                    for note in &notes {
                        eprintln!("note: {}", note);
                    }
                    eprintln!("tactics: {} positions", n);
                }
                Err(e) => {
                    eprintln!("{}", e);
                    std::process::exit(1);
                }
            }
        }
        "sacmine" => sacmine(&args[2..], &mut out),
        "exposedmine" => exposedmine(&args[2..], &mut out),
        "biasmine" => biasmine(&args[2..], &mut out),
        "biasprobe" => biasprobe(&args[2..], &mut out),
        "branchgen" => branchgen(&args[2..], &mut out),
        "sacgen" => sacgen(&args[2..], &mut out),
        "tactics" => tactics(
            args.get(2).map(|s| s.as_str()).unwrap_or("data/tactics.g"),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2000),
            args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1),
            &mut out,
        ),
        "bookcover" => {
            // bookcover <file>: for each 5dpgn line (one game per line) how far the opening book
            // knows it: the actions that are book moves ("play" or "know") and the first one
            // that is not (its position, if known, still lists the book's other actions).
            use kairos::core::variants::state_from_setup;
            use kairos::engine::book::Book;
            use kairos::web::pgn::{action_to_pgn_short, parse_5dpgn};
            let book = Book::theory();
            let text = std::fs::read_to_string(args.get(2).expect("file")).expect("read");
            for (n, line) in text.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let g = match parse_5dpgn(line, None) {
                    Ok(g) => g,
                    Err(e) => {
                        writeln!(out, "L{} PARSE ERROR: {}", n + 1, e).unwrap();
                        continue;
                    }
                };
                let Ok(mut s) = state_from_setup(&g.setup) else { continue };
                let (mut plies, mut known, mut first_miss) = (0, 0, None);
                for a in g.root.mainline() {
                    plies += 1;
                    let txt = action_to_pgn_short(&s, a);
                    let lan = kairos::web::tree::action_lan(&s, a);
                    let in_book = book.probe(&s).is_some_and(|ms| ms.iter().any(|m| m.lan == lan));
                    if in_book && first_miss.is_none() {
                        known += 1;
                    } else if first_miss.is_none() {
                        let pos_known = book.probe(&s).is_some();
                        first_miss = Some(format!("ply {} {} ({})", plies, txt, if pos_known { "position in book, move new" } else { "position not in book" }));
                    }
                    match s.can_apply_action(a) {
                        Some(next) => s = next,
                        None => break,
                    }
                }
                match first_miss {
                    None => writeln!(out, "L{} COVERED {}/{} ", n + 1, known, plies).unwrap(),
                    Some(m) => writeln!(out, "L{} {}/{} first new: {}", n + 1, known, plies, m).unwrap(),
                }
            }
        }
        "uci2pgn" => {
            // uci2pgn <position> <moves> [<more moves>]: the 5dpgn of a 5DUCI position and the
            // actions ("... submit" each; the last list may leave its final action unsubmitted)
            // played from it.
            use kairos::core::action::{Action, ExtMove};
            use kairos::core::variants::{apply_uci_moves, position_from_uci};
            use kairos::web::pgn::{write_5dpgn_opts, PgnOptions};
            use kairos::web::record::setup_of_state;
            let mut s = position_from_uci(args.get(2).expect("position")).expect("position");
            let setup = setup_of_state(&s);
            let text = args[3..].join(" submit ");
            let mut actions = Vec::new();
            for chunk in text.split("submit").map(str::trim).filter(|c| !c.is_empty()) {
                let ext: Vec<ExtMove> = chunk
                    .split_whitespace()
                    .map(|t| s.normalize_promotion(ExtMove::parse(t).expect("move")).expect("promotion"))
                    .collect();
                actions.push(Action::from_vector(&ext, &s));
                apply_uci_moves(&mut s, &format!("{chunk} submit")).expect("play");
            }
            let opts = PgnOptions { short: false, mate: false };
            writeln!(out, "{}", write_5dpgn_opts(&[], &setup, &actions, opts)).unwrap();
        }
        "g2pgn" => {
            // g2pgn <games.jsonl> [reason]: 5D PGN of the sprt referee's games (those that ended
            // for `reason`, e.g. repetition), one per game, headed by its number and result.
            use kairos::web::json::Json;
            use kairos::web::tree::{parse_lan_moves, Game};
            let want = args.get(3).cloned();
            let text = std::fs::read_to_string(&args[2]).expect("games file");
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let j = Json::parse(line).expect("game json");
                let reason = j.get("reason").str().unwrap_or("").to_string();
                if want.as_deref().is_some_and(|w| w != reason) {
                    continue;
                }
                let pos = j.get("position").str().expect("position");
                let mut g = Game::new(pos).expect("start position");
                let mut node = 0;
                for act in j.get("moves").str().unwrap_or("").split("submit").map(str::trim).filter(|a| !a.is_empty()) {
                    node = g.add_child(node, &parse_lan_moves(act).expect("action")).expect("legal action");
                }
                let mut path = vec![node];
                while let Some(p) = g.nodes[*path.last().unwrap()].parent {
                    path.push(p);
                }
                path.reverse();
                let actions: Vec<_> = path.windows(2).map(|w| kairos::core::action::Action::from_vector(&g.nodes[w[1]].moves, &g.nodes[w[0]].state)).collect();
                let setup = kairos::web::record::setup_of_state(&g.nodes[0].state);
                let score = j.get("score").num().unwrap_or(0.0);
                let new_white = j.get("new_first").bool().unwrap_or(true);
                let white = if new_white { "new" } else { "base" };
                let black = if new_white { "base" } else { "new" };
                let headers = vec![
                    ("Game".to_string(), format!("{}", j.get("game").num().unwrap_or(0.0))),
                    ("White".to_string(), white.to_string()),
                    ("Black".to_string(), black.to_string()),
                    ("Termination".to_string(), reason.clone()),
                    ("NewScore".to_string(), format!("{score}")),
                ];
                let opts = kairos::web::pgn::PgnOptions { short: false, mate: false };
                writeln!(out, "{}\n", kairos::web::pgn::write_5dpgn_opts(&headers, &setup, &actions, opts)).ok();
            }
        }
        "pgn2g" => {
            // pgn2g [all] <file.5dpgn>... : the "G" line of each game's main-line end ("all":
            // of every position along the main line).
            use kairos::core::variants::state_from_setup;
            use kairos::web::pgn::parse_5dpgn;
            use kairos::web::record::setup_to_uci;
            let all = args.get(2).map(|s| s.as_str()) == Some("all");
            for f in &args[2 + all as usize..] {
                let text = std::fs::read(f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                let g = match parse_5dpgn(&text, None) {
                    Ok(g) => g,
                    Err(e) => {
                        eprintln!("{}: {}", f, e);
                        continue;
                    }
                };
                let Ok(mut s) = state_from_setup(&g.setup) else { continue };
                let mut line = format!("G {} {} moves", g.setup.promotions.0, setup_to_uci(&g.setup));
                for a in g.root.mainline() {
                    if all {
                        writeln!(out, "{}", line).unwrap();
                    }
                    for m in a.moves() {
                        line += &format!(" {}", m);
                    }
                    line += " submit";
                    s = s.can_apply_action(a).expect("main-line action applies");
                }
                writeln!(out, "{}", line).unwrap();
            }
        }
        "subdump" => {
            // subdump <spaces> <seed> [volume] : dumps the actions found in `spaces` random
            // sub-universes of positions too big to enumerate, so two builds compare part by part.
            // Output: "S <k>" then "a <wastes 0|1> <action>|<action without wasted moves>" lines.
            use kairos::core::hypercuboid::{Entry, HcCursor};
            use kairos::core::naive::wastes_moves;
            use kairos::misc::geometry::{Hc, SearchSpace};
            use kairos::misc::integer_set::IntegerSet;
            let spaces: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(4);
            let seed: u64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(1);
            let volume: usize = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(20000);
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if !line.starts_with("G ") {
                    continue;
                }
                let s = parse_g_line(&line).unwrap();
                writeln!(out, "{}", line).unwrap();
                let (w, _) = HcInfo::build_hc(&s);
                let u = w.get_universe();
                let (dim, na) = (w.dimension(), w.first_branch_axis());
                let mut st = (s.hash() ^ seed.wrapping_mul(0xD6E8FEB86659FD93)) | 1;
                let mut rnd = move |n: u64| {
                    st ^= st << 13;
                    st ^= st >> 7;
                    st ^= st << 17;
                    st % n.max(1)
                };
                for k in 0..spaces {
                    // Random non-null coordinates per axis (the first branch axis always gets
                    // one), axes in random order while the volume allows.
                    let mut sets: Vec<IntegerSet> = (0..dim).map(|_| IntegerSet::singleton(0)).collect();
                    let mut axes: Vec<usize> = (0..dim).collect();
                    for i in (1..axes.len()).rev() {
                        axes.swap(i, rnd(i as u64 + 1) as usize);
                    }
                    let mut vol = 1usize;
                    for &n in &axes {
                        let cands: Vec<u32> = u[n].iter().filter(|&i| i != 0).collect();
                        let want = if n == na { 1 + rnd(3) } else if n > na { rnd(3) } else { rnd(5) } as usize;
                        let mut c = want.min(cands.len());
                        while c > 0 && vol * (c + 1) > volume {
                            c -= 1;
                        }
                        for _ in 0..c {
                            sets[n].insert(cands[rnd(cands.len() as u64) as usize]);
                        }
                        vol *= sets[n].len();
                    }
                    // The departure of every arrival kept.
                    for n in 0..dim {
                        let deps: Vec<(usize, u32)> = sets[n]
                            .iter()
                            .filter_map(|i| match w.entry(n, i) {
                                Entry::Arriving { idx, fa, .. } => Some((*fa as usize, *idx)),
                                _ => None,
                            })
                            .collect();
                        for (fa, idx) in deps {
                            sets[fa].insert(idx);
                        }
                    }
                    // The branch axes in use form a prefix: one hypercuboid per count.
                    let mut hcs = Vec::new();
                    for j in 0..=dim - na {
                        let mut axes = sets.clone();
                        for (b, set) in axes[na..].iter_mut().enumerate() {
                            if b < j {
                                set.erase(0);
                            } else {
                                *set = IntegerSet::singleton(0);
                            }
                        }
                        if axes.iter().all(|a| !a.is_empty()) {
                            hcs.push(Hc::new(axes));
                        }
                    }
                    writeln!(out, "S {}", k).unwrap();
                    let mut cur = HcCursor::new(SearchSpace::from_vec(hcs), shuffled_order(&w, seed + k as u64));
                    while let Some(a) = cur.next(&w, &s) {
                        let wasted = wastes_moves(&s, &a);
                        let reduced: Vec<String> = without_wasted(&s, &a).iter().map(|m| m.to_string()).collect();
                        writeln!(out, "a {} {}|{}", wasted as u8, seq_string(&a), reduced.join(" ")).unwrap();
                    }
                }
                out.flush().unwrap();
            }
        }
        "wastecheck" => {
            // wastecheck [cap] : checks the hypercuboid search against a `ktools dump` that still
            // includes wasted-move actions: same actions once those are dropped, same mate type.
            // Truncated dumps are checked one way; positions with `cap`+ actions are skipped.
            use kairos::core::action::FullMove;
            use kairos::core::naive::{is_legal_action, wastes_moves};
            use std::collections::BTreeSet;
            let cap: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(200_000);
            let (mut positions, mut cut, mut skipped, mut old_n, mut wasted_n, mut new_n, mut bad) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
            let parse_seq = |a: &str| -> Vec<FullMove> { a.split_whitespace().map(|t| FullMove::parse(t).unwrap()).collect() };
            let mut check = |g: &str, mate: &str, dumped: &[String], out: &mut dyn Write| {
                let s = parse_g_line(g).unwrap();
                positions += 1;
                let (w, ss) = HcInfo::build_hc(&s);
                let mut got: BTreeSet<String> = BTreeSet::new();
                let mut fail: Vec<String> = Vec::new();
                for a in w.search(&s, ss) {
                    if got.len() >= cap {
                        skipped += 1;
                        return;
                    }
                    let txt = seq_string(&a);
                    if !got.insert(txt.clone()) {
                        fail.push(format!("repeated {}", txt));
                    }
                }
                let full = dumped.len() < cap;
                cut += !full as u64;
                let mut want: BTreeSet<String> = BTreeSet::new();
                for d in dumped {
                    let mvs = parse_seq(d);
                    old_n += 1;
                    if !wastes_moves(&s, &mvs) {
                        want.insert(d.clone());
                        continue;
                    }
                    wasted_n += 1;
                    let keep: Vec<String> = without_wasted(&s, &mvs).iter().map(|m| m.to_string()).collect();
                    let reduced = keep.join(" ");
                    if !got.contains(&reduced) {
                        fail.push(format!("{} without its wasted moves ({}) not yielded", d, reduced));
                    }
                }
                for a in want.difference(&got).take(3) {
                    fail.push(format!("missing {}", a));
                }
                if full {
                    for a in got.difference(&want).take(3) {
                        fail.push(format!("extra {}", a));
                    }
                } else if let Some(a) = got.iter().find(|a| {
                    let mvs = parse_seq(a);
                    !is_legal_action(&s, &mvs) || wastes_moves(&s, &mvs)
                }) {
                    fail.push(format!("yielded {} is illegal or wastes a move", a));
                }
                new_n += got.len() as u64;
                let m = mate_name(s.get_mate_type());
                if m != mate {
                    fail.push(format!("mate type {} was {}", m, mate));
                }
                if got.is_empty() != dumped.is_empty() {
                    fail.push(format!("{} actions, {} dumped", got.len(), dumped.len()));
                }
                if !fail.is_empty() {
                    bad += 1;
                    writeln!(out, "MISMATCH {}\n  {}", fail.iter().take(4).cloned().collect::<Vec<_>>().join("\n  "), g).unwrap();
                    out.flush().unwrap();
                }
            };
            // (G line, mate type, dumped actions) of the position being read.
            let mut cur: Option<(String, String, Vec<String>)> = None;
            for line in stdin.lock().lines() {
                let line = line.unwrap();
                if line.starts_with("G ") {
                    if let Some((g, m, d)) = cur.take() {
                        check(&g, &m, &d, &mut out);
                    }
                    cur = Some((line, String::new(), Vec::new()));
                } else if let Some((_, m, d)) = cur.as_mut() {
                    if let Some(r) = line.strip_prefix("M ") {
                        *m = r.split(' ').next().unwrap_or("").to_string();
                    } else if let Some(a) = line.strip_prefix("a ") {
                        d.push(a.to_string());
                    }
                }
            }
            if let Some((g, m, d)) = cur.take() {
                check(&g, &m, &d, &mut out);
            }
            writeln!(
                out,
                "wastecheck positions {} (dumps cut short {}, skipped {}) dumped actions {} with wasted moves {} yielded {} mismatches {}",
                positions, cut, skipped, old_n, wasted_n, new_n, bad
            )
            .unwrap();
        }
        "bench" => bench(args.get(2).map(|s| s.as_str()).unwrap_or("data/bench.g"), &mut out),
        "matecheck" => matecheck(&args[2..], &mut out),
        "mrank" => {
            // mrank <file.g> [cap] : ranks of the mating actions (first ten) among the first
            // `cap` actions of each G line in the order an interior node tries them.
            let text = std::fs::read_to_string(&args[2]).expect("positions");
            let cap: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20000);
            let e = kairos::engine::ab::AlphaBeta::new();
            for line in text.lines().filter(|l| l.starts_with("G ")) {
                let s = parse_g_line(line).unwrap();
                let order = e.node_order(&s, cap);
                let ranks: Vec<usize> = order.iter().enumerate().filter(|(_, a)| apply_seq(&s, a).is_some_and(|c| is_mated(&c))).map(|(i, _)| i).collect();
                writeln!(out, "actions {} | mating ranks {:?}", order.len(), &ranks[..ranks.len().min(10)]).unwrap();
                if let Ok(v) = std::env::var("MRANK_V") {
                    // The first `v` actions (and the first mating one): checking or not.
                    let n: usize = v.parse().unwrap_or(10);
                    let checks = order.iter().filter(|a| apply_seq(&s, a).is_some_and(|c| c.has_phantom_check())).count();
                    writeln!(out, "  checking actions among them: {}", checks).unwrap();
                    for (i, a) in order.iter().enumerate().filter(|(i, _)| *i < n || ranks.first() == Some(i)) {
                        let c = apply_seq(&s, a).is_some_and(|c| c.has_phantom_check());
                        writeln!(out, "  {:>5} {} {}", i, if c { "+" } else { " " }, seq_string(a)).unwrap();
                    }
                }
            }
        }
        _ => {
            eprintln!(
                "usage: ktools <mode> ...\n  \
                 perft <depth> [cap] | dump [cap] | naive | validate [limit] | ordercheck [cap] | slicecheck | explain <moves>\n  \
                 \x20 (positions as G lines on stdin)\n  \
                 bench [file]            perft oracle\n  \
                 abbench [file] [depth]  deterministic search oracle (AB_NODES caps nodes per position)\n  \
                 puzzles [file] [ms]     time to find each mate in data/puzzles.g
                   matecheck <cases> [nodes] [max] [threads] [records_out]   mate consistency along played lines
                   mrank <file.g> [cap]   ranks of the mating actions in the interior node order
                   tactics [file] [ms] [threads]   solved/unsolved and time to solve per position of data/tactics.g
                   bookgen [src] | tacticsgen [src]   build data/book_theory.txt / data/tactics.g from their sources
                   blunders <games.jsonl> [n] | materank <games.jsonl> [n] | depthstat <games.jsonl> [ms] | rootgen [file]
                   overrunpos <file.g>... [threads=1,4] [ms=100,1000] [clock=2000+100,30000+300]   worst time overrun
                   firstact [file.g] [cap ms]   time to the first legal action by enumeration strategy"
            );
        }
    }
}

/// Move generation oracle + speed benchmark: capped perft over the bench positions. The
/// checksum must not change for pure speed optimizations.
fn bench(path: &str, out: &mut impl Write) {
    use std::hash::{Hash, Hasher};
    let text = std::fs::read_to_string(path).expect("bench positions");
    let positions: Vec<State> = text.lines().filter(|l| l.starts_with("G ")).map(|l| parse_g_line(l).unwrap()).collect();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let t0 = Instant::now();
    let mut leaves = 0u64;
    for s in &positions {
        let n = perft(s, 2, 50);
        n.hash(&mut h);
        leaves += n;
    }
    let secs = t0.elapsed().as_secs_f64();
    writeln!(out, "oracle {:016x} | perft leaves {} in {:.3}s ({:.0}/s)", h.finish(), leaves, secs, leaves as f64 / secs).unwrap();
    write!(out, "{}", kairos::misc::prof::report()).unwrap();
}

/// A search report with only clock-derived fields removed. Keep PV tokens verbatim.
fn bench_report(line: &str) -> String {
    if line.starts_with("depth ") {
        let mut words = line.split_whitespace();
        let mut kept = Vec::new();
        while let Some(word) = words.next() {
            match word {
                "time" | "nps" => { words.next(); }
                "pv" => {
                    kept.push(word);
                    kept.extend(words);
                    break;
                }
                _ => kept.push(word),
            }
        }
        return kept.join(" ");
    }
    if line.starts_with("string mate1 partial (")
        && let Some((status, elapsed)) = line.rsplit_once(", ")
        && elapsed.strip_suffix(" ms)").is_some_and(|n| n.parse::<u128>().is_ok())
    {
        return format!("{})", status);
    }
    line.to_string()
}

/// Every search result field relevant to the benchmark's equivalence signature.
#[derive(Hash)]
struct BenchResult {
    reports: Vec<String>,
    best: Option<String>,
    nodes: u64,
    score: i32,
    proven: bool,
}

impl BenchResult {
    fn oracle(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }

    fn completed_depth(&self) -> u32 {
        self.reports.iter().rev().find_map(|r| r.strip_prefix("depth ")?.split_whitespace().next()?.parse().ok()).unwrap_or(0)
    }
}

/// Alpha-beta oracle: one thread, counted root mate scan, no wall-clock limit. V2 hashes
/// actual nodes, final score/proof/action, and reports including every completed-depth PV.
/// NPS includes root preparation inside find_best_move, but excludes engine setup.
fn abbench(path: &str, depth: u32, out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    use std::hash::{Hash, Hasher};
    let node_cap = std::env::var("AB_NODES").ok().map(|v| v.parse::<u64>().expect("AB_NODES must be an unsigned integer"));
    let nnue_file = std::env::var("NNUE_FILE").ok();
    let nnue_blend = std::env::var("NNUE_BLEND").ok().map(|v| v.parse::<i64>().expect("NNUE_BLEND must be an integer from 0 to 100"));
    let verbose = std::env::var_os("BENCH_VERBOSE").is_some();
    let text = std::fs::read_to_string(path).expect("bench positions");
    let positions: Vec<State> = text.lines().filter(|l| l.starts_with("G ")).map(|l| parse_g_line(l).unwrap()).collect();
    assert!(!positions.is_empty(), "benchmark file has no G positions");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // A new signature version: the old checksum used stale completed-depth node totals.
    (2u32, depth, node_cap, positions.len()).hash(&mut h);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let t0 = Instant::now();
    let mut total_nodes = 0u64;
    let mut search_time = Duration::ZERO;
    for (k, s) in positions.iter().enumerate() {
        let mut e = AlphaBeta::new();
        assert!(e.set_option("MateVerify", &OptionValue::Str("counted".into())));
        // NNUE_FILE: search with that network's evaluation (`EvalFile`).
        if let Some(f) = &nnue_file {
            assert!(e.set_option("EvalFile", &OptionValue::Str(f.clone())), "NNUE_FILE");
        }
        // NNUE_BLEND: the network's share in percent (`EvalBlend`).
        if let Some(b) = nnue_blend {
            assert!(e.set_option("EvalBlend", &OptionValue::Int(b)), "NNUE_BLEND must be from 0 to 100");
        }
        let limits = Limits { depth: Some(depth), nodes: node_cap, ..Default::default() };
        let mut reports = Vec::new();
        let t = Instant::now();
        let best = e.find_best_move(s, &limits, &stop, &mut |m| reports.push(bench_report(&m)));
        let elapsed = t.elapsed();
        search_time += elapsed;
        let result = BenchResult { reports, best: best.map(|a| a.to_string()), nodes: e.last_search_nodes(), score: e.last_score(), proven: e.last_proven() };
        result.hash(&mut h);
        total_nodes += result.nodes;
        if verbose {
            for report in &result.reports {
                eprintln!("pos {} {}", k, report);
            }
            eprintln!("pos {} oracle {:016x} depth {} nodes {} score {} proven {} time {:.6}s best {}",
                k, result.oracle(), result.completed_depth(), result.nodes, result.score, result.proven, elapsed.as_secs_f64(), result.best.as_deref().unwrap_or("none"));
        }
    }
    let wall = t0.elapsed().as_secs_f64();
    let secs = search_time.as_secs_f64();
    writeln!(out, "aboracle {:016x} | v2 depth {} | nodes {} in {:.6}s ({:.0} nps) | wall {:.6}s | mate counted | node-cap {}",
        h.finish(), depth, total_nodes, secs, total_nodes as f64 / secs.max(f64::MIN_POSITIVE), wall,
        node_cap.map_or_else(|| "none".into(), |n| n.to_string())).unwrap();
    write!(out, "{}", kairos::misc::prof::report()).unwrap();
}

#[cfg(test)]
mod bench_tests {
    use super::{bench_report, BenchResult};

    #[test]
    fn signature_ignores_elapsed_fields_but_keeps_search_fields() {
        let a = "depth 3 score cp 17 wdl 501 0 499 nodes 120 nps 60000 time 2 roots 20 pv (0T1)e2e4 submit";
        let b = a.replace("nps 60000 time 2", "nps 12000 time 10");
        assert_eq!(bench_report(a), bench_report(&b));
        for (before, after) in [("cp 17", "cp 18"), ("nodes 120", "nodes 121"), ("e2e4", "d2d4")] {
            assert_ne!(bench_report(a), bench_report(&a.replace(before, after)));
        }
        assert_eq!(bench_report("string mate1 partial (1024 actions, 3 unresolved, 81 ms)"),
            "string mate1 partial (1024 actions, 3 unresolved)");
        assert_ne!(bench_report("string mate1 partial (1024 actions, 3 unresolved, 81 ms)"),
            bench_report("string mate1 partial (1024 actions, 4 unresolved, 82 ms)"));
    }

    #[test]
    fn signature_covers_partial_iteration_and_final_result() {
        let result = || BenchResult { reports: vec!["depth 1 score cp 0 nodes 20 pv (0T1)e2e4".into()],
            best: Some("(0T1)e2e4".into()), nodes: 25, score: 7, proven: false };
        let original = result().oracle();
        let mut r = result();
        r.nodes += 1;
        assert_ne!(original, r.oracle());
        r = result();
        r.score += 1;
        assert_ne!(original, r.oracle());
        r = result();
        r.proven = true;
        assert_ne!(original, r.oracle());
        r = result();
        r.best = None;
        assert_ne!(original, r.oracle());
        r = result();
        r.reports[0].push_str(" submit");
        assert_ne!(original, r.oracle());
    }
}

/// Lazy SMP scaling: per thread count, total nodes/s and mean depth reached in `ms` per
/// position, then the time to reach (with depth as the limit) the depth one thread reaches.
fn smpbench(path: &str, ms: u64, threads: Vec<usize>, out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let text = std::fs::read_to_string(path).expect("bench positions");
    let positions: Vec<State> = text.lines().filter(|l| l.starts_with("G ")).map(|l| parse_g_line(l).unwrap()).collect();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let field = |line: &str, key: &str| -> u64 { line.split_whitespace().skip_while(|w| *w != key).nth(1).and_then(|x| x.parse().ok()).unwrap_or(0) };
    let hash: i64 = std::env::var("SMP_HASH").ok().and_then(|v| v.parse().ok()).unwrap_or(256);
    let engine = |t: usize| {
        let mut e = AlphaBeta::new();
        e.set_option("Hash", &OptionValue::Int(hash));
        e.set_option("Threads", &OptionValue::Int(t as i64));
        e
    };
    // Depth one thread reaches per position: the time-to-depth target.
    let mut target: Vec<u32> = Vec::new();
    let mut base_ttd = 0.0;
    for &t in &threads {
        let (mut nodes, mut depth_sum, mut secs) = (0u64, 0u64, 0.0);
        let mut reached = Vec::new();
        for s in &positions {
            let mut e = engine(t);
            let mut last = String::new();
            let t0 = Instant::now();
            e.find_best_move(s, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| last = m);
            secs += t0.elapsed().as_secs_f64();
            nodes += e.last_search_nodes();
            depth_sum += field(&last, "depth");
            reached.push(field(&last, "depth") as u32);
        }
        if target.is_empty() {
            target = reached;
        }
        let mut ttd = 0.0;
        for (s, &d) in positions.iter().zip(&target) {
            let mut e = engine(t);
            let t0 = Instant::now();
            e.find_best_move(s, &Limits { depth: Some(d.max(1)), ..Default::default() }, &stop, &mut |_| {});
            ttd += t0.elapsed().as_secs_f64();
        }
        if base_ttd == 0.0 {
            base_ttd = ttd;
        }
        writeln!(
            out,
            "threads {:>2} | {:>9.0} nps | mean depth {:.2} | time to depth {:.2}s (x{:.2})",
            t,
            nodes as f64 / secs,
            depth_sum as f64 / positions.len() as f64,
            ttd,
            base_ttd / ttd
        )
        .unwrap();
        out.flush().unwrap();
    }
}

/// Time overruns: searches every `step`-th position of the games in `path` for `ms` with
/// `threads` threads (one engine throughout, as in a match) and reports the searches that
/// returned late.
fn overrun(path: &str, threads: usize, ms: u64, max_games: usize, step: usize, out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let text = std::fs::read_to_string(path).expect("games");
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut e = AlphaBeta::new();
    e.set_option("Threads", &OptionValue::Int(threads as i64));
    let (mut searches, mut worst, mut late) = (0usize, 0.0f64, 0usize);
    for (g, line) in text.lines().take(max_games).enumerate() {
        let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
        let Ok(mut s) = position_from_uci(pos) else { continue };
        let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
        for (k, a) in acts.iter().enumerate() {
            if k % step == 0 {
                let t = Instant::now();
                let mut last = String::new();
                e.find_best_move(&s, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| last = m);
                let over = t.elapsed().as_secs_f64() * 1e3 - ms as f64;
                searches += 1;
                worst = worst.max(over);
                if over > 30.0 {
                    late += 1;
                    let (lo, hi) = s.get_lines_range();
                    writeln!(out, "game {} action {}: {:.0} ms late, {} timelines | {}", g, k, over, hi - lo + 1, last.chars().take(90).collect::<String>()).unwrap();
                }
            }
            if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                break;
            }
        }
    }
    writeln!(out, "{} searches, {} late by over 30 ms, worst {:.0} ms", searches, late, worst).unwrap();
}

fn json_field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{}\":", key);
    let i = line.find(&pat)? + pat.len();
    let rest = line[i..].trim_start();
    if let Some(r) = rest.strip_prefix('"') {
        Some(&r[..r.find('"')?])
    } else {
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

fn apply_seq(s: &State, a: &[kairos::core::action::FullMove]) -> Option<State> {
    let mut c = s.clone();
    for fm in a {
        if !c.apply_move::<false>(*fm) {
            return None;
        }
    }
    if c.submit::<false>() { Some(c) } else { None }
}

fn is_mated(s: &State) -> bool {
    let (w, ss) = HcInfo::build_hc(s);
    w.search(s, ss).next().is_none() && s.has_phantom_check()
}

/// Exact (full-width, no pruning) test whether the side to move forces checkmate within `n` of
/// its own actions; returns the first mating action found.
fn exact_mate(s: &State, n: u32) -> Option<MoveSeq> {
    let (w, ss) = HcInfo::build_hc(s);
    for a in w.search(s, ss) {
        let Some(q) = apply_seq(s, &a) else { continue };
        if is_mated(&q) {
            return Some(a);
        }
        if n <= 1 {
            continue;
        }
        let (wq, ssq) = HcInfo::build_hc(&q);
        let mut any = false;
        let mut all = true;
        for r in wq.search(&q, ssq) {
            any = true;
            let Some(q2) = apply_seq(&q, &r) else { all = false; break };
            if exact_mate(&q2, n - 1).is_none() {
                all = false;
                break;
            }
        }
        if any && all {
            return Some(a);
        }
    }
    None
}

/// Does the side to move have a mating action among its first `cap` actions?
fn has_mate_in_1(s: &State, cap: usize) -> bool {
    let (w, ss) = HcInfo::build_hc(s);
    w.search(s, ss).take(cap).any(|a| apply_seq(s, &a).map(|c| is_mated(&c)).unwrap_or(false))
}

/// For checkmate games: replays to the loser's last decision and asks whether alpha-beta with
/// various node budgets still plays into a mate in one.
fn blunders(path: &str, max_games: usize, out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::Limits;
    let no_safety = std::env::var("NO_SAFETY").is_ok();
    let text = std::fs::read_to_string(path).expect("games");
    let mut positions: Vec<State> = Vec::new();
    for line in text.lines() {
        if positions.len() >= max_games {
            break;
        }
        if json_field(line, "reason") != Some("checkmate") {
            continue;
        }
        let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
        let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
        if acts.len() < 4 {
            continue;
        }
        let Ok(mut s) = position_from_uci(pos) else { continue };
        let mut ok = true;
        for a in &acts[..acts.len() - 2] {
            if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                ok = false;
                break;
            }
        }
        if ok {
            positions.push(s);
        }
    }
    let budgets: Vec<u64> = std::env::var("BUDGETS").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![5_000, 50_000, 500_000]);
    let budgets = &budgets;
    let results: Vec<Vec<Option<bool>>> = std::thread::scope(|sc| {
        let hs: Vec<_> = positions
            .chunks(positions.len().div_ceil(14).max(1))
            .map(|chunk| {
                sc.spawn(move || {
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    chunk
                        .iter()
                        .map(|p| {
                            budgets
                                .iter()
                                .map(|&n| {
                                    let mut e = AlphaBeta::new();
                                    let limits = Limits { depth: Some(60), nodes: Some(n), ..Default::default() };
                                    let a = e.find_best_move(p, &limits, &stop, &mut |_| {})?;
                                    let q = p.can_apply_action(&a)?;
                                    Some(has_mate_in_1(&q, 3000))
                                })
                                .chain(std::iter::once({
                                    // Is any action safe from mate in one? (first 300 actions)
                                    if no_safety {
                                        Some(true)
                                    } else {
                                        let (w, ss) = HcInfo::build_hc(p);
                                        let safe = w.search(p, ss).take(300).any(|a| {
                                            apply_seq(p, &a).map(|q| !has_mate_in_1(&q, 3000)).unwrap_or(false)
                                        });
                                        Some(safe)
                                    }
                                }))
                                .collect()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let lost = results.iter().filter(|v| v[budgets.len()] == Some(false)).count();
    writeln!(out, "positions with no mate-in-1-safe action (first 300): {}/{}", lost, results.len()).unwrap();
    for (k, &n) in budgets.iter().enumerate() {
        let avoidable = results.iter().filter(|v| v[k] == Some(true) && v[budgets.len()] == Some(true)).count();
        writeln!(out, "nodes {:7}: avoidable mate-in-1 blunders {}", n, avoidable).unwrap();
        let r: Vec<Option<bool>> = results.iter().map(|v| v[k]).collect();
        let blund = r.iter().filter(|x| **x == Some(true)).count();
        let none = r.iter().filter(|x| x.is_none()).count();
        writeln!(out, "nodes {:7}: still mated-in-1 {}/{} (no action {})", n, blund, r.len(), none).unwrap();
    }
}

/// Positions just before a game-ending mate (winner to move), from harness JSONL.
fn mate_positions(path: &str, max_games: usize) -> Vec<State> {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    let text = std::fs::read_to_string(path).expect("games");
    let mut positions = Vec::new();
    for line in text.lines() {
        if positions.len() >= max_games {
            break;
        }
        if json_field(line, "reason") != Some("checkmate") {
            continue;
        }
        let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
        let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
        let Ok(mut s) = position_from_uci(pos) else { continue };
        if acts[..acts.len() - 1].iter().all(|a| apply_uci_moves(&mut s, &format!("{} submit", a)).is_ok()) {
            positions.push(s);
        }
    }
    positions
}

/// Rank of the first mating action in the alpha-beta node ordering, for positions where the
/// side to move mated in the game. `opts` are `key=value` engine options.
fn materank(path: &str, max_games: usize, out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;

    let positions = mate_positions(path, max_games);
    let ranks: Vec<Option<usize>> = std::thread::scope(|sc| {
        let hs: Vec<_> = positions
            .chunks(positions.len().div_ceil(14).max(1))
            .map(|chunk| {
                sc.spawn(move || {
                    let e = AlphaBeta::new();
                    chunk
                        .iter()
                        .map(|p| e.node_order(p, 2000).iter().position(|a| apply_seq(p, a).map(|c| is_mated(&c)).unwrap_or(false)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let n = ranks.len();
    let within = |k: usize| ranks.iter().filter(|r| r.map(|x| x < k).unwrap_or(false)).count();
    writeln!(
        out,
        "positions {} | first mate within 1: {} 4: {} 16: {} 48: {} 200: {} 2000: {} | not found {}",
        n,
        within(1),
        within(4),
        within(16),
        within(48),
        within(200),
        within(2000),
        ranks.iter().filter(|r| r.is_none()).count()
    )
    .unwrap();
}


/// A random per-axis order (for checking that the action set does not depend on order).
/// The moves of the action `mvs` (playable in `s`) that are not wasted (see
/// `hypercuboid::wasted_moves`), in order.
fn without_wasted(s: &State, mvs: &[kairos::core::action::FullMove]) -> Vec<kairos::core::action::FullMove> {
    let player = s.get_present().1;
    let mut c = s.clone();
    let mut branching = Vec::new();
    for &m in mvs {
        branching.push(c.get_timeline_end(m.to.l()) != (m.to.t(), player));
        c.apply_move::<true>(m);
    }
    let wasted = kairos::core::hypercuboid::wasted_moves(&c, mvs, |i| branching[i]);
    mvs.iter().enumerate().filter(|(i, _)| !wasted.contains(i)).map(|(_, m)| *m).collect()
}

fn shuffled_order(w: &HcInfo, seed: u64) -> kairos::misc::ordering::HcOrdering {
    let mut st = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let u = w.get_universe();
    let orders = (0..u.dimension())
        .map(|n| {
            let mut v: Vec<u32> = u[n].iter().collect();
            for i in (1..v.len()).rev() {
                st ^= st << 13;
                st ^= st >> 7;
                st ^= st << 17;
                v.swap(i, (st % (i as u64 + 1)) as usize);
            }
            v
        })
        .collect();
    kairos::misc::ordering::HcOrdering::Precomputed(kairos::misc::ordering::AxisOrders::new(orders))
}

/// Mate puzzles: "# mate <n> <name>" comment lines, each followed by a G line. Reports the
/// time and depth at which the search first reports the mate, within `ms` per puzzle.
fn puzzles(path: &str, ms: u64, out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::Limits;
    let text = std::fs::read_to_string(path).expect("puzzles");
    let mut label = String::new();
    let mut solved = 0;
    let mut total = 0;
    for line in text.lines() {
        if let Some(l) = line.strip_prefix("# mate ") {
            label = l.to_string();
            continue;
        }
        if !line.starts_with("G ") {
            continue;
        }
        total += 1;
        let want: u32 = label.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let s = parse_g_line(line).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut e = AlphaBeta::new();
        let t0 = Instant::now();
        let mut found: Option<(f64, String)> = None;
        let mut last = String::new();
        e.find_best_move(&s, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| {
            if found.is_none() && m.contains("score mate ") && !m.contains("score mate -") {
                found = Some((t0.elapsed().as_secs_f64(), m.clone()));
            }
            last = m;
        });
        let depth = |m: &str| m.split_whitespace().nth(1).unwrap_or("?").to_string();
        match found {
            Some((t, m)) => {
                solved += 1;
                let n = m.split_whitespace().skip_while(|w| *w != "mate").nth(1).unwrap_or("?");
                writeln!(out, "mate {:<3} {:<45} found mate {} at depth {} in {:.2}s", want, label, n, depth(&m), t).unwrap();
            }
            None => writeln!(out, "mate {:<3} {:<45} not found in {:.1}s (reached depth {})", want, label, ms as f64 / 1000.0, depth(&last)).unwrap(),
        }
        out.flush().unwrap();
    }
    writeln!(out, "solved {}/{}", solved, total).unwrap();
}

/// `sacmine <out.g> <max> <games.jsonl>...`: f-sac positions of engine games for a tactics suite.
/// Every position up to present turn SAC_TURN (default 10) where the side to move has an f-sac
/// signature travel (`sac::signature_travels`: a queen or bishop travel onto a square next to an
/// enemy royal on a past board, capturing or checking) is searched to SAC_NODES nodes (default
/// 1M, one thread); when its best action holds such a travel and scores SAC_MIN (default 150)
/// or more, the position goes to `out.g` as `# sac played|missed <file>:<game> best <action>`
/// ("missed": the game's engine played something else). At most `max` positions are searched;
/// positions seen before are skipped.
fn sacmine(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::Limits;
    let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| v.parse::<i64>().ok()).unwrap_or(d);
    let (max_turn, nodes, min_cp) = (env("SAC_TURN", 10) as i32, env("SAC_NODES", 1_000_000) as u64, env("SAC_MIN", 150) as i32);
    let path = &args[0];
    let max: usize = args[1].parse().expect("max positions");
    let mut file = std::fs::File::create(path).expect("output suite");
    let mut seen = std::collections::HashSet::new();
    let (mut searched, mut kept) = (0usize, 0usize);
    'files: for games in &args[2..] {
        let text = std::fs::read_to_string(games).expect("games file");
        let fname = std::path::Path::new(games).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        for line in text.lines() {
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let game = json_field(line, "game").unwrap_or("?");
            let Ok(mut s) = position_from_uci(pos) else { continue };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            for (i, act) in acts.iter().enumerate() {
                if s.get_present().0 > max_turn {
                    break;
                }
                let travels = kairos::engine::sac::signature_travels(&s);
                if !travels.is_empty() && seen.insert(s.hash()) {
                    if searched >= max {
                        break 'files;
                    }
                    searched += 1;
                    let mut e = AlphaBeta::new();
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    let mut last = String::new();
                    let best = e.find_best_move(&s, &Limits { nodes: Some(nodes), ..Default::default() }, &stop, &mut |m| last = m);
                    let mut w = last.split_whitespace().skip_while(|w| *w != "score").skip(1);
                    let cp = match (w.next(), w.next().and_then(|v| v.parse::<i32>().ok())) {
                        (Some("cp"), Some(v)) => v,
                        (Some("mate"), Some(v)) if v > 0 => 100_000,
                        _ => -100_000,
                    };
                    if let Some(a) = best {
                        let lan = kairos::web::tree::action_lan(&s, &a);
                        if cp >= min_cp && travels.iter().any(|t| lan.contains(&t.to_string())) {
                            let played = travels.iter().any(|t| act.contains(&t.to_string()));
                            let g = format!("G 1 {} moves {}", pos, acts[..i].iter().map(|a| format!("{} submit", a)).collect::<Vec<_>>().join(" "));
                            writeln!(file, "# sac {} {}:{} T{} cp {} best {}", if played { "played" } else { "missed" }, fname, game, s.get_present().0, cp.min(9999), lan).unwrap();
                            writeln!(file, "{}", g.trim_end()).unwrap();
                            kept += 1;
                        }
                    }
                    writeln!(out, "{} searched, {} kept", searched, kept).unwrap();
                    out.flush().unwrap();
                }
                if apply_uci_moves(&mut s, &format!("{} submit", act)).is_err() {
                    break;
                }
            }
        }
    }
    writeln!(out, "done: {} searched, {} kept -> {}", searched, kept, path).unwrap();
}

/// Nominal material (P 1, N/B 3, R 5, Q 9, ...) of colour `c` on active timelines' latest boards.
fn nominal_material(sd: &kairos::engine::hce::Sides, c: usize) -> i32 {
    const V: [i32; 10] = [1, 1, 3, 3, 5, 9, 9, 3, 3, 3];
    (0..10).map(|k| V[k] * sd.side[c][kairos::engine::hce::si::MAT_A + k]).sum()
}

/// (richer colour, material lead, richer side's king exposed, sheltered) of `s`, if one side
/// leads by 2+ nominal pawns.
fn bias_class(s: &kairos::core::state::State) -> Option<(usize, i32, bool, bool)> {
    use kairos::engine::hce::{self, si};
    let sd = hce::sides(s);
    let (w, b) = (nominal_material(&sd, 0), nominal_material(&sd, 1));
    if (w - b).abs() < 2 {
        return None;
    }
    let r = if w > b { 0 } else { 1 };
    let f = &sd.side[r];
    let exposed = f[si::K_SHIELD] <= 1 || f[si::KING_OFF] > 0;
    let sheltered = f[si::K_SHIELD] >= 2 && f[si::KING_OFF] == 0;
    Some((r, (w - b).abs(), exposed, sheltered))
}

/// `biasmine <exposed.g> <sheltered.g> <max each> <games.jsonl>...`: positions where one side
/// is 2+ nominal pawns of material up (for two plies running, side to move not in check) and its
/// king is exposed (K_SHIELD <= 1 or king off its home rank) or sheltered (the control). One
/// position of each kind per game, present turns BIAS_MIN_TURN..=BIAS_MAX_TURN (4..=20).
fn biasmine(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::hce::{self, si};
    let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse::<i32>().ok()).unwrap_or(d);
    let (tmin, tmax) = (env("BIAS_MIN_TURN", 4), env("BIAS_MAX_TURN", 20));
    let max: usize = args[2].parse().expect("max");
    let mut files = [std::fs::File::create(&args[0]).expect("out"), std::fs::File::create(&args[1]).expect("out")];
    let mut counts = [0usize; 2];
    let mut seen = std::collections::HashSet::new();
    'files: for games in &args[3..] {
        let text = std::fs::read_to_string(games).expect("games file");
        let fname = std::path::Path::new(games).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        for line in text.lines() {
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let game = json_field(line, "game").or(json_field(line, "id")).unwrap_or("?");
            let Ok(mut s) = position_from_uci(pos) else { continue };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            let mut prev: Option<usize> = None;
            let mut done = [false; 2];
            for (i, act) in acts.iter().enumerate() {
                let t = s.get_present().0;
                if t > tmax {
                    break;
                }
                let cls = if t >= tmin { bias_class(&s) } else { None };
                if let Some((r, lead, exposed, sheltered)) = cls {
                    let stm = s.get_present().1 as usize;
                    let in_check = hce::sides(&s).side[stm][si::ROYAL_ATT] > 0;
                    let kind = if exposed { Some(0) } else if sheltered { Some(1) } else { None };
                    if let Some(k) = kind {
                        if prev == Some(r) && !in_check && !done[k] && counts[k] < max && seen.insert(s.hash()) {
                            let g = format!("G 1 {} moves {}", pos, acts[..i].iter().map(|a| format!("{} submit", a)).collect::<Vec<_>>().join(" "));
                            writeln!(files[k], "# {} {}:{} T{} rich {} lead {}", if k == 0 { "exposed" } else { "sheltered" }, fname, game, t, if r == 0 { "w" } else { "b" }, lead).unwrap();
                            writeln!(files[k], "{}", g.trim_end()).unwrap();
                            counts[k] += 1;
                            done[k] = true;
                        }
                    }
                    prev = Some(r);
                } else {
                    prev = None;
                }
                if counts[0] >= max && counts[1] >= max {
                    break 'files;
                }
                if apply_uci_moves(&mut s, &format!("{} submit", act)).is_err() {
                    break;
                }
            }
        }
    }
    writeln!(out, "exposed {} sheltered {}", counts[0], counts[1]).unwrap();
}

/// `branchgen <out.jsonl> <every> <plies> <nodes> <games.jsonl>...`: NNUE data near human play.
/// Each game (`position` + `moves`, e.g. site games) is written as a record with every action
/// scored (null scores, labels come from `labelrun`), and from every `every`th position (offset
/// by game) the engine plays `plies` actions at `nodes` +-30% (single thread), written as a record
/// whose human prefix is its opening and whose branch actions carry the search's scores. All
/// records are "action limit" draws, so `nnuedata` trains them on scores only.
fn branchgen(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::Limits;
    let (every, plies, nodes): (usize, usize, u64) = (args[1].parse().expect("every"), args[2].parse().expect("plies"), args[3].parse().expect("nodes"));
    let mut lines: Vec<String> = Vec::new();
    for f in &args[4..] {
        lines.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sink = std::sync::Mutex::new(std::fs::File::create(&args[0]).expect("create output"));
    let count = std::sync::atomic::AtomicUsize::new(0);
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    std::thread::scope(|sc| {
        for _ in 0..threads {
            let (lines, next, sink, count) = (&lines, &next, &sink, &count);
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(sc, move || loop {
                    let g = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(line) = lines.get(g) else { break };
                    let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let mut ok = 0;
                    let mut recs: Vec<String> = Vec::new();
                    let mut z = (g as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
                    let mut rnd = move || {
                        z ^= z << 13;
                        z ^= z >> 7;
                        z ^= z << 17;
                        z
                    };
                    let mut e = AlphaBeta::new();
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    for (i, a) in acts.iter().enumerate() {
                        if i >= 2 && (i + g) % every == 0 {
                            let prefix: String = acts[..i].iter().map(|x| format!("{} submit ", x)).collect();
                            let mut b = s.clone();
                            let (mut bm, mut evs) = (String::new(), Vec::new());
                            for _ in 0..plies {
                                let n = nodes * (70 + rnd() % 61) / 100;
                                e.new_game();
                                let Some(act) = e.find_best_move(&b, &Limits { nodes: Some(n), ..Default::default() }, &stop, &mut |_| {}) else { break };
                                let mut text = String::new();
                                for em in act.moves() {
                                    text += &em.lan(&b);
                                    text.push(' ');
                                    let Some(nm) = b.normalize_promotion(*em) else { break };
                                    b.apply_ext::<false>(nm);
                                }
                                if !b.submit::<false>() {
                                    break;
                                }
                                evs.push(e.last_score().to_string());
                                bm += &format!("{}submit ", text);
                            }
                            if !evs.is_empty() {
                                recs.push(format!(
                                    "{{\"game\": \"{}b{}\", \"new_first\": true, \"score\": 0.5, \"reason\": \"action limit\", \"actions\": {}, \"evals\": [{}], \"position\": \"{}\", \"moves\": \"{}{}\"}}",
                                    g, i, evs.len(), evs.join(","), esc(pos), prefix, bm.trim_end()
                                ));
                            }
                        }
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                        ok += 1;
                    }
                    if ok > 0 {
                        let mv: String = acts[..ok].iter().map(|x| format!("{} submit", x)).collect::<Vec<_>>().join(" ");
                        recs.push(format!(
                            "{{\"game\": \"{}h\", \"new_first\": true, \"score\": 0.5, \"reason\": \"action limit\", \"actions\": {}, \"evals\": [{}], \"position\": \"{}\", \"moves\": \"{}\"}}",
                            g, ok, vec!["null"; ok].join(","), esc(pos), mv
                        ));
                    }
                    let mut f = sink.lock().unwrap();
                    for r in &recs {
                        writeln!(f, "{}", r).unwrap();
                    }
                    count.fetch_add(recs.len(), std::sync::atomic::Ordering::Relaxed);
                })
                .unwrap();
        }
    });
    writeln!(out, "{} records from {} games -> {}", count.into_inner(), lines.len(), args[0]).unwrap();
}

/// `sacgen <out.jsonl> <plies> <nodes> <per_game> <games.jsonl>...`: positions around king-side
/// travel sacrifices, for deep relabelling (`labelrun`). In every position of each game where
/// the side to move has an exposure travel (`sac::exposure_travels`, any turn: a queen or bishop
/// travelling onto a square next to an enemy royal on a past board, capturing or checking) that
/// is a legal action on its own, up to `per_game` of them (spread by a per-game seed) are
/// played, followed by `plies` engine actions of `nodes` nodes (+-30%). Each is written as a
/// `labelpick` record: the game's actions up to there as opening, the sacrifice and the engine
/// actions as the record's actions (no scores), and `label_plies` = the position before the
/// sacrifice and every position from the reply on (the static evaluation misjudges these by
/// pawns; a deep search does not).
fn sacgen(args: &[String], out: &mut impl Write) {
    use kairos::core::action::ExtMove;
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::Limits;
    let (plies, nodes, per_game): (usize, u64, usize) = (args[1].parse().expect("plies"), args[2].parse().expect("nodes"), args[3].parse().expect("per_game"));
    let mut lines: Vec<String> = Vec::new();
    for f in &args[4..] {
        lines.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sink = std::sync::Mutex::new(std::fs::File::create(&args[0]).expect("create output"));
    let count = std::sync::atomic::AtomicUsize::new(0);
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    std::thread::scope(|sc| {
        for _ in 0..threads {
            let (lines, next, sink, count) = (&lines, &next, &sink, &count);
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(sc, move || loop {
                    let g = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(line) = lines.get(g) else { break };
                    let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
                    let Ok(mut s) = position_from_uci(pos) else { continue };
                    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
                    let mut z = (g as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
                    let mut rnd = move || {
                        z ^= z << 13;
                        z ^= z >> 7;
                        z ^= z << 17;
                        z
                    };
                    // (random key, actions played before, the position, the sacrifice's text, the position after it)
                    let mut cands: Vec<(u64, usize, String, State)> = Vec::new();
                    for (i, a) in acts.iter().enumerate() {
                        for fm in kairos::engine::sac::exposure_travels(&s, i32::MAX) {
                            let mut b = s.clone();
                            let Some(em) = b.normalize_promotion(ExtMove::new(fm, kairos::core::piece::NO_PIECE)) else { continue };
                            let text = em.lan(&b);
                            if b.apply_ext::<false>(em) && b.submit::<false>() && !b.royal_capturable(b.get_present().1) {
                                cands.push((rnd(), i, text, b));
                            }
                        }
                        if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                            break;
                        }
                    }
                    cands.sort_by_key(|c| c.0);
                    let mut recs: Vec<String> = Vec::new();
                    let mut e = AlphaBeta::new();
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    for (_, i, sac, mut b) in cands.into_iter().take(per_game) {
                        let prefix: String = acts[..i].iter().map(|x| format!("{} submit ", x)).collect();
                        let mut bm = format!("{} submit ", sac);
                        let mut n_act = 1;
                        for _ in 0..plies {
                            let n = nodes * (70 + rnd() % 61) / 100;
                            e.new_game();
                            let Some(act) = e.find_best_move(&b, &Limits { nodes: Some(n), ..Default::default() }, &stop, &mut |_| {}) else { break };
                            let mut text = String::new();
                            let mut ok = true;
                            for em in act.moves() {
                                text += &em.lan(&b);
                                text.push(' ');
                                let Some(nm) = b.normalize_promotion(*em) else { ok = false; break };
                                b.apply_ext::<false>(nm);
                            }
                            if !ok || !b.submit::<false>() {
                                break;
                            }
                            bm += &format!("{}submit ", text);
                            n_act += 1;
                        }
                        // Position 2 (the reply to the sacrifice) is in check more often than not.
                        if n_act < 3 {
                            continue;
                        }
                        let label: Vec<String> = std::iter::once(1).chain(3..=n_act).map(|p| p.to_string()).collect();
                        recs.push(format!(
                            "{{\"game\": \"{}s{}\", \"new_first\": true, \"score\": 0.5, \"reason\": \"action limit\", \"actions\": {}, \"evals\": [{}], \"position\": \"{}\", \"moves\": \"{}{}\",\"label_plies\":[{}]}}",
                            g, i, n_act, vec!["null"; n_act].join(","), esc(pos), prefix, bm.trim_end(), label.join(",")
                        ));
                    }
                    let mut f = sink.lock().unwrap();
                    for r in &recs {
                        writeln!(f, "{}", r).unwrap();
                    }
                    count.fetch_add(recs.len(), std::sync::atomic::Ordering::Relaxed);
                })
                .unwrap();
        }
    });
    writeln!(out, "{} sacrifice lines from {} games -> {}", count.into_inner(), lines.len(), args[0]).unwrap();
}

/// `biasprobe <file.g> <short nodes> <deep nodes>`: per G line, from the side to move's view:
/// material lead of the side to move (nominal pawns), whether the richer side's king is exposed,
/// timelines, the static evaluation (blended), the NNUE and handcrafted parts, and the scores
/// (internal units) of a short and a deep single-thread search. Mates are +-100000.
/// BIAS_EVALFILE=<net.nnue>: the static scores with that network instead of the built-in one.
fn biasprobe(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{hce, Limits};
    let text = std::fs::read_to_string(&args[0]).expect("positions");
    let short: u64 = args[1].parse().expect("short nodes");
    let deep: u64 = args[2].parse().expect("deep nodes");
    let search = |s: &kairos::core::state::State, nodes: u64| -> i32 {
        let mut e = AlphaBeta::new();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut last = String::new();
        e.find_best_move(s, &Limits { nodes: Some(nodes), ..Default::default() }, &stop, &mut |m| last = m);
        let mut w = last.split_whitespace().skip_while(|w| *w != "score").skip(1);
        match (w.next(), w.next().and_then(|v| v.parse::<i32>().ok())) {
            (Some("cp"), Some(v)) => kairos::engine::internal_cp(v),
            (Some("mate"), Some(v)) if v > 0 => 100_000,
            _ => -100_000,
        }
    };
    writeln!(out, "idx stm_lead rich_exposed lines static nnue hce short deep").unwrap();
    for (idx, line) in text.lines().filter(|l| l.starts_with("G ")).enumerate() {
        let s = parse_g_line(line).unwrap();
        let stm = s.get_present().1 as usize;
        let sd = hce::sides(&s);
        let lead = nominal_material(&sd, stm) - nominal_material(&sd, 1 - stm);
        let exposed = bias_class(&s).map_or(-1, |c| c.2 as i32);
        let mut e = AlphaBeta::new();
        if let Ok(p) = std::env::var("BIAS_EVALFILE") {
            assert!(e.set_option("EvalFile", &kairos::engine::OptionValue::Str(p)), "BIAS_EVALFILE");
        }
        let stat = e.eval_of(&s);
        let (h, n) = e.eval_parts(&s);
        let (a, b) = (search(&s, short), search(&s, deep));
        writeln!(out, "{} {} {} {} {} {} {} {} {}", idx, lead, exposed, sd.active, stat, n.unwrap_or(0), h, a, b).unwrap();
        out.flush().unwrap();
    }
}

/// `exposedmine <out.g> <max> <games.jsonl>...`: opening book of exposed-king positions for
/// teacher games (docs/design/teacher_games_plan.md). A position an engine played from qualifies
/// when the enemy's latest L0 board shows its king opened (its f-pawn gone, or its king off
/// e/g/c/b of its back rank) while the side to move has a queen (with EXP_TRAVEL=1 also a queen
/// or bishop travel onto a past board next to the enemy royal, capturing or checking:
/// `sac::exposure_travels`, any turn; the site losses' attacks start before one exists), and the game's own
/// score is within EXP_MAX_CP (default 300) of level. Present turns EXP_MIN_TURN..=EXP_MAX_TURN
/// (default 5..=16), at most EXP_MAX_LINES timelines (default 1: the attack before any travel);
/// one position per game (its first), positions seen before skipped.
fn exposedmine(args: &[String], out: &mut impl Write) {
    use kairos::core::bitboard::pmask;
    let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| v.parse::<i64>().ok()).unwrap_or(d);
    let (min_turn, max_turn, max_cp) = (env("EXP_MIN_TURN", 5) as i32, env("EXP_MAX_TURN", 16) as i32, env("EXP_MAX_CP", 300) as i32);
    let max_lines = env("EXP_MAX_LINES", 1) as i32;
    let need_travel = env("EXP_TRAVEL", 0) != 0;
    // Internal units per reported centipawn.
    let max_int = (max_cp as f64 * kairos::engine::REPORT_SCALE as f64 / 100.0).round() as i32;
    let path = &args[0];
    let max: usize = args[1].parse().expect("max positions");
    let mut file = std::fs::File::create(path).expect("output book");
    let mut seen = std::collections::HashSet::new();
    let (mut games, mut kept) = (0usize, 0usize);
    let exposed = |s: &kairos::core::state::State| -> bool {
        let m = s.multiverse();
        let d = !s.get_present().1;
        let (t, col) = m.get_timeline_end(0);
        let b = m.board(0, t, col);
        let back = if d { 56 } else { 0 };
        let f_pawn = pmask(back + if d { -8 } else { 8 } + 5);
        let homes = [4, 6, 2, 1].iter().fold(0, |acc, &x| acc | pmask(back + x));
        let king = b.royal() & b.friendly(d) & !b.hostile(d);
        b.queen() & b.hostile(d) != 0 && (b.pawn() & b.friendly(d) & f_pawn == 0 || (king != 0 && king & homes == 0))
    };
    'files: for f in &args[2..] {
        let text = std::fs::read_to_string(f).expect("games file");
        let fname = std::path::Path::new(f).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        for line in text.lines() {
            if kept >= max {
                break 'files;
            }
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            games += 1;
            let mut found: Option<(u64, i32, i32)> = None;
            replay_game(line, |s, t, _| {
                let turn = s.get_present().0;
                let (lo, hi) = s.multiverse().get_lines_range();
                if found.is_some() || turn < min_turn || turn > max_turn || hi - lo + 1 > max_lines || t.is_none_or(|v| v.abs() > max_int) {
                    return;
                }
                if exposed(s) && (!need_travel || !kairos::engine::sac::exposure_travels(s, i32::MAX).is_empty()) && seen.insert(s.hash()) {
                    found = Some((s.hash(), turn, t.unwrap_or(0)));
                }
            });
            // The number of actions that reach the found position.
            let reach = |hash: u64| -> Option<usize> {
                let mut s = kairos::core::variants::position_from_uci(pos).ok()?;
                for (i, a) in acts.iter().enumerate() {
                    if s.hash() == hash {
                        return Some(i);
                    }
                    kairos::core::variants::apply_uci_moves(&mut s, &format!("{} submit", a)).ok()?;
                }
                None
            };
            if let Some((i, turn, t)) = found.and_then(|(h, turn, t)| reach(h).map(|i| (i, turn, t))) {
                writeln!(file, "# exposed {}:{} T{} score {}", fname, json_field(line, "game").unwrap_or("?"), turn, t).unwrap();
                writeln!(file, "{}", format!("G 1 {} moves {}", pos, acts[..i].iter().map(|a| format!("{} submit", a)).collect::<Vec<_>>().join(" ")).trim_end()).unwrap();
                kept += 1;
            }
        }
    }
    writeln!(out, "{} games, {} positions -> {}", games, kept, path).unwrap();
}

/// Tactics regression suite (`kairos::misc::tactics`): searches each position for `ms` and
/// reports whether the played action is correct, and from when every reported line agreed.
fn tactics(path: &str, ms: u64, threads: usize, out: &mut impl Write) {
    use kairos::core::action::Action;
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    use kairos::web::tree::parse_lan_moves;
    let text = std::fs::read_to_string(path).expect("tactics suite");
    let suite = match kairos::misc::tactics::parse(&text) {
        Ok(s) => s,
        Err(e) => {
            writeln!(out, "{}", e).unwrap();
            std::process::exit(1);
        }
    };
    let (mut solved, mut time_sum) = (0, 0.0);
    let t_all = Instant::now();
    for t in &suite {
        let mut e = AlphaBeta::new();
        e.set_option("Threads", &OptionValue::Int(threads as i64));
        // NNUE_FILE: search with that network's evaluation (`EvalFile`).
        if let Ok(f) = std::env::var("NNUE_FILE") {
            assert!(e.set_option("EvalFile", &OptionValue::Str(f)), "NNUE_FILE");
        }
        let stop = std::sync::atomic::AtomicBool::new(false);
        let t0 = Instant::now();
        // Time of the first info line of the current run of lines starting with a correct action.
        let mut since: Option<f64> = None;
        let mut last = String::new();
        // A proven mate as fast as the known one also solves a `mate <n>` position.
        let fast_mate = |line: &str| -> bool {
            let mut w = line.split_whitespace().skip_while(|w| *w != "score").skip(1);
            w.next() == Some("mate") && w.next().and_then(|k| k.parse::<i64>().ok()).is_some_and(|k| k > 0 && t.mate.is_some_and(|n| k <= n as i64))
        };
        let first_action = |line: &str| -> Option<Action> {
            let pv = line.split(" pv ").nth(1)?;
            let first = pv.split("submit").next()?.trim();
            parse_lan_moves(first).ok().filter(|m| !m.is_empty()).map(|m| Action::from_vector(&m, &t.state))
        };
        let best = e.find_best_move(&t.state, &Limits { movetime: Some(ms), ..Default::default() }, &stop, &mut |m| {
            match first_action(&m) {
                Some(a) if t.solved_by(&a) || fast_mate(&m) => {
                    since.get_or_insert(t0.elapsed().as_secs_f64());
                }
                Some(_) => since = None,
                None => {}
            }
            last = m;
        });
        let secs = t0.elapsed().as_secs_f64();
        let depth = last.split_whitespace().nth(1).unwrap_or("?").to_string();
        let score = last.split_whitespace().skip_while(|w| *w != "score").take(3).collect::<Vec<_>>().join(" ");
        match best {
            Some(a) if t.solved_by(&a) || (fast_mate(&last) && first_action(&last).as_ref() == Some(&a)) => {
                let at = since.unwrap_or(secs);
                solved += 1;
                time_sum += at;
                writeln!(out, "solved   {:>6.2}s  depth {:>2}  {:<16} {}", at, depth, score, t.name).unwrap();
            }
            other => {
                let played = other.map(|a| kairos::web::tree::action_lan(&t.state, &a)).unwrap_or_else(|| "none".into());
                let wanted = if t.avoid { format!("not {}", t.best_lan.join(" | ")) } else { t.best_lan.join(" | ") };
                writeln!(out, "UNSOLVED {:>6.2}s  depth {:>2}  {:<16} {}  (played {}, wanted {})", secs, depth, score, t.name, played, wanted).unwrap();
            }
        }
        out.flush().unwrap();
    }
    writeln!(
        out,
        "solved {}/{} | {} ms per position, {} thread(s) | mean time to solve {:.2}s | total {:.1}s",
        solved,
        suite.len(),
        ms,
        threads,
        time_sum / solved.max(1) as f64,
        t_all.elapsed().as_secs_f64()
    )
    .unwrap();
}

/// Replay one harness game record (`sprt` JSONL), calling `f` with each position an engine
/// played from, that engine's reported score of it (internal units, None when unscored, or
/// when the record says the score's line did not begin with the action played) and the action
/// it played (5DUCI moves, without `submit`). Returns the
/// result for white (1, 0.5, 0), or None for a game without a usable result or that does not
/// replay (engine failures, missing fields, illegal moves).
fn replay_game(line: &str, mut f: impl FnMut(&State, Option<i32>, &str)) -> Option<f32> {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    // A game lost to an engine failure has no real result.
    if json_field(line, "reason").is_some_and(|r| r.starts_with("protocol")) {
        return None;
    }
    let (pos, moves, score) = (json_field(line, "position")?, json_field(line, "moves")?, json_field(line, "score")?);
    let score = score.parse::<f32>().ok()?;
    let new_first = json_field(line, "new_first") == Some("true");
    // Older files have no scores: label with the result only.
    let evs: Vec<Option<i32>> = match line.find("\"evals\":") {
        Some(e) => {
            let t = &line[e + 8..];
            let t = t[t.find('[').unwrap_or(0) + 1..t.find(']').unwrap_or(0)].to_string();
            t.split(',').map(|x| x.trim().parse().ok()).collect()
        }
        None => vec![None; json_field(line, "actions").and_then(|a| a.parse().ok()).unwrap_or(0)],
    };
    // Scores on the reported scale ("eval_scale": internal * 100 / scale) back to internal
    // units; older records hold internal units. (Mates, +-20000 on either scale, still land
    // outside the kept range.)
    let mut evs: Vec<Option<i32>> = match json_field(line, "eval_scale").and_then(|x| x.parse::<f64>().ok()) {
        Some(scale) => evs.into_iter().map(|e| e.map(|v| (v as f64 * scale / 100.0).round() as i32)).collect(),
        None => evs,
    };
    // A score of another action (the clock cut a change of mind short) is no label for this one.
    if let Some(e) = line.find("\"pv_played\":[") {
        let t = &line[e + 13..];
        for (ev, played) in evs.iter_mut().zip(t[..t.find(']').unwrap_or(0)].split(',')) {
            if played.trim() == "0" {
                *ev = None;
            }
        }
    }
    let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    let n_eng = evs.len();
    if n_eng == 0 || acts.len() < n_eng {
        return None;
    }
    let opening = acts.len() - n_eng;
    let mut s = position_from_uci(pos).ok()?;
    let mut first_player = None;
    for (i, a) in acts.iter().enumerate() {
        if i == opening {
            first_player = Some(s.get_present().1);
        }
        if i >= opening {
            f(&s, evs[i - opening], a);
        }
        apply_uci_moves(&mut s, &format!("{} submit", a)).ok()?;
    }
    // NEW's colour and the result for white.
    let first = first_player?;
    let new_black = if new_first { first } else { !first };
    Some(if score == 0.5 { 0.5 } else if (score == 1.0) != new_black { 1.0 } else { 0.0 })
}

/// `nnuedata out games.jsonl...`: NNUE training records (`engine::nnue`, read by
/// scripts/nnue/train.py), in files next to `out`:
/// - `out.rec`: per record, f32 teacher score (internal units, side to move's view; NaN when
///   none or a mate), result for the side to move (NaN for an action-limit game), game number
///   and ply, then the `nnue::ND`
///   dense inputs as i16 (they are counts);
/// - `out.idx`: per record, u64 index of its first row in `out.brd` (its rows follow) and u64
///   index of its first relation feature in `out.rel`;
/// - `out.brd`: per latest board, u32 record, u16 role (low byte) and board height (high byte),
///   u16 feature count n, u64 offset in `out.ft1` (u16 units) of its n features from the side to
///   move's view;
/// - `out.lnk`: per row of `out.brd`, u8 active timeline (rank) * 8 + half-turns back, 255 for
///   boards of inactive timelines and timelines past the 31st (`nnue::linked`);
/// - `out.ft1`: u16 board features; `out.rel`: u16 relation features (`nnue::relation_features`).
///   (Older exports have `out.ftr` instead, with both views stored, and no height.)
///
/// NETDATA_NO_CHECK=1 leaves out positions with the side to move in check (test sets).
/// NNUE_QUIET=1 keeps only quiet positions, as the search evaluates them statically: the side to
/// move not in check, with no capture quiescence would credit (`local::capture_gain` on its
/// boards of the present), and its played action neither capturing nor checking; the teacher's
/// score of the others includes tactics the search resolves itself.
/// NNUE_TEACHER_SIDE=new|old (teacher games, `sprt --tc-new`): only that engine's positions keep
/// their search score; the other side's become result-only (NaN score), as its shallower search
/// is the eval being corrected.
/// NNUE_EVERY=n keeps every n-th position that passes the filters (offset by game), for more
/// games in the same number of records.
/// NNUE_LABELS=file (`labelrun` output, for the same games file): only the relabelled positions,
/// with their new scores (or, with NNUE_LABELS_KEEP=1, their old ones, for comparison).
fn nnuedata(args: &[String], out: &mut impl Write) {
    use kairos::engine::{hce, nnue};
    use std::io::BufWriter;
    struct Sample {
        head: [f32; 4],
        dense: [i16; nnue::ND],
        /// Role, height, link place, features.
        boards: Vec<(u8, i32, u8, Vec<u16>)>,
        rel: Vec<u16>,
        /// Per board: threat features from the side to move's view, then the other's (NNUE_THREATS).
        thr: Vec<(Vec<u16>, Vec<u16>)>,
    }
    let base = &args[0];
    let mut lines: Vec<String> = Vec::new();
    for f in &args[1..] {
        let text = std::fs::read_to_string(f).expect("games");
        lines.extend(text.lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    let no_check = std::env::var_os("NETDATA_NO_CHECK").is_some();
    let keep_teacher = std::env::var_os("NNUE_LABELS_KEEP").is_some();
    let quiet = std::env::var_os("NNUE_QUIET").is_some();
    let threats = std::env::var_os("NNUE_THREATS").is_some();
    let every: usize = std::env::var("NNUE_EVERY").ok().map(|v| v.parse().expect("NNUE_EVERY")).unwrap_or(1).max(1);
    // Some(true): NEW is the teacher; Some(false): BASE is.
    let teacher_new: Option<bool> = std::env::var("NNUE_TEACHER_SIDE").ok().map(|v| match v.as_str() {
        "new" => true,
        "old" | "base" => false,
        _ => panic!("NNUE_TEACHER_SIDE=new|old, got {v}"),
    });
    let local_vals = kairos::engine::local::values_from(&hce::tuned_weights()[hce::fi::MAT_A..hce::fi::MAT_A + 10]);
    let labels: Option<std::collections::HashMap<(usize, usize), f32>> = std::env::var("NNUE_LABELS").ok().map(|p| {
        std::fs::read_to_string(p)
            .expect("labels")
            .lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let line: usize = f.first()?.parse().ok()?;
                let ply: usize = f.get(1)?.parse().ok()?;
                let score: i32 = f.get(2)?.parse().ok()?;
                let mate = f.get(4) == Some(&"1");
                Some(((line, ply), if mate || score.abs() >= 20000 { f32::NAN } else { score as f32 }))
            })
            .collect()
    });
    let open = |ext: &str| BufWriter::with_capacity(1 << 20, std::fs::File::create(format!("{}.{}", base, ext)).expect("create output"));
    let (mut rec, mut idx, mut brd, mut ftr, mut relf) = (open("rec"), open("idx"), open("brd"), open("ft1"), open("rel"));
    let mut lnk = open("lnk");
    // Threat files (NNUE_THREATS): per board (in .brd order) u64 offset into .thr, u16 count from
    // the side to move's view, u16 from the other's; .thr holds the u16 features.
    let (mut tix, mut thrf) = if threats { (Some(open("tix")), Some(open("thr"))) } else { (None, None) };
    let mut n_thr = 0u64;
    let (mut n_rec, mut n_brd, mut n_ftr, mut n_rel) = (0u64, 0u64, 0u64, 0u64);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<Sample>>(256);
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let (lines, tx, labels, local_vals) = (&lines, tx.clone(), &labels, &local_vals);
            sc.spawn(move || {
                let mut g = tid;
                while g < lines.len() {
                    let line = &lines[g];
                    let game = g;
                    g += threads;
                    let mut samples: Vec<(Sample, bool)> = Vec::new();
                    let mut ply = 0;
                    // Positions past the filters so far (NNUE_EVERY keeps every n-th).
                    let mut kept = 0usize;
                    // The side to move at the first engine action (the opening's end).
                    let mut first_stm: Option<bool> = None;
                    let Some(white) = replay_game(line, |s, t, played| {
                        ply += 1;
                        first_stm.get_or_insert(s.get_present().1);
                        if (no_check || quiet) && s.has_phantom_check() {
                            return;
                        }
                        if quiet && !is_quiet(s, played, local_vals) {
                            return;
                        }
                        kept += 1;
                        if (kept + game) % every != 0 {
                            return;
                        }
                        let relabelled = match labels {
                            Some(m) => match m.get(&(game, ply)) {
                                Some(&v) => Some(v),
                                None => return,
                            },
                            None => None,
                        };
                        let stm = s.get_present().1;
                        let h = s.get_board_size().1;
                        let sd = hce::sides(s);
                        let teacher = match (relabelled, t) {
                            (Some(v), _) if !keep_teacher => v,
                            (_, Some(v)) if v.abs() < 20000 => v as f32,
                            _ => f32::NAN,
                        };
                        let (head, dense) = ([teacher, 0.0, game as f32, ply as f32], nnue::dense(&sd, s));
                        let mut fb = [0u16; nnue::MAX_BOARD_FEATURES];
                        let boards = nnue::boards(s)
                            .map(|bi| {
                                let n = nnue::board_features(bi.board, h, stm, &mut fb);
                                (bi.role, h, nnue::linked(s, &bi).map_or(255, |(line, back)| (line * 8 + back) as u8), fb[..n].to_vec())
                            })
                            .collect();
                        let mut rel = Vec::new();
                        nnue::relation_features(s, &mut rel);
                        let thr = if threats {
                            nnue::boards(s)
                                .map(|bi| {
                                    let (mut a, mut b) = (Vec::new(), Vec::new());
                                    nnue::threat_features(bi.board, h, stm, &mut a);
                                    nnue::threat_features(bi.board, h, !stm, &mut b);
                                    (a, b)
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        samples.push((Sample { head, dense, boards, rel, thr }, stm));
                    }) else {
                        continue;
                    };
                    // An action-limit draw is a game cut off, not a result: scores only.
                    let censored = json_field(line, "reason").is_some_and(|r| r.starts_with("action limit"));
                    // The teacher's colour (true = black): NEW moved first after the opening iff new_first.
                    let teacher_black = teacher_new.zip(first_stm).map(|(tn, first)| {
                        let new_black = if json_field(line, "new_first") == Some("true") { first } else { !first };
                        new_black == tn
                    });
                    let done: Vec<Sample> = samples
                        .into_iter()
                        .map(|(mut x, black)| {
                            if teacher_black.is_some_and(|tb| tb != black) {
                                x.head[0] = f32::NAN;
                            }
                            x.head[1] = if censored { f32::NAN } else if black { 1.0 - white } else { white };
                            x
                        })
                        .collect();
                    if tx.send(done).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        for batch in rx {
            for x in batch {
                for v in &x.head {
                    rec.write_all(&v.to_le_bytes()).unwrap();
                }
                for v in &x.dense {
                    rec.write_all(&v.to_le_bytes()).unwrap();
                }
                idx.write_all(&n_brd.to_le_bytes()).unwrap();
                idx.write_all(&n_rel.to_le_bytes()).unwrap();
                for f in &x.rel {
                    relf.write_all(&f.to_le_bytes()).unwrap();
                }
                n_rel += x.rel.len() as u64;
                if let (Some(ti), Some(tf)) = (tix.as_mut(), thrf.as_mut()) {
                    for (a, b) in &x.thr {
                        ti.write_all(&n_thr.to_le_bytes()).unwrap();
                        ti.write_all(&(a.len() as u16).to_le_bytes()).unwrap();
                        ti.write_all(&(b.len() as u16).to_le_bytes()).unwrap();
                        for f in a.iter().chain(b) {
                            tf.write_all(&f.to_le_bytes()).unwrap();
                        }
                        n_thr += (a.len() + b.len()) as u64;
                    }
                }
                for (role, h, place, own) in &x.boards {
                    lnk.write_all(&[*place]).unwrap();
                    brd.write_all(&(n_rec as u32).to_le_bytes()).unwrap();
                    brd.write_all(&(*role as u16 | (*h as u16) << 8).to_le_bytes()).unwrap();
                    brd.write_all(&(own.len() as u16).to_le_bytes()).unwrap();
                    brd.write_all(&n_ftr.to_le_bytes()).unwrap();
                    for f in own {
                        ftr.write_all(&f.to_le_bytes()).unwrap();
                    }
                    n_ftr += own.len() as u64;
                    n_brd += 1;
                }
                n_rec += 1;
            }
        }
    });
    for w in [&mut rec, &mut idx, &mut brd, &mut ftr, &mut relf, &mut lnk].into_iter().chain(tix.as_mut()).chain(thrf.as_mut()) {
        w.flush().expect("write records");
    }
    writeln!(out, "{} records, {} boards, {} board features, {} relation features ({} dense inputs) from {} games -> {}.*", n_rec, n_brd, n_ftr, n_rel, nnue::ND, lines.len(), base).unwrap();
}

/// Whether `s` is quiet, as the search evaluates positions statically (`nnuedata` NNUE_QUIET):
/// the side to move not in check, no capture quiescence would credit it (`local::capture_gain`
/// on its boards of the present), and the action it played neither capturing nor checking.
fn is_quiet(s: &State, played: &str, local_vals: &kairos::engine::local::Values) -> bool {
    if s.has_phantom_check() {
        return false;
    }
    let present = s.get_present();
    let (amin, amax) = s.get_active_range();
    let h = s.get_board_size().1;
    let gain: i32 = (amin..=amax)
        .filter(|&l| s.get_timeline_end(l) == present)
        .map(|l| kairos::engine::local::capture_gain(s.board(l, present.0, present.1), present.1, h, local_vals))
        .sum();
    gain <= 0 && !tactical(s, played)
}

/// `xthreat games...`: candidate evaluation terms on quiet positions (as `NNUE_QUIET` exports),
/// the side to move's view, one row each: result, static eval, 10 move stats for the side to move
/// and 10 for the opponent (after a null move; -1 when that leaves a royal in check), then 6
/// timeline stats. Move stats: same-board captures (max victim, max victim - attacker, count),
/// cross-board captures (the same), captures by a lesser piece (same-board, cross-board count),
/// physical and superphysical move counts. Values are kind_value10 units, royals excluded.
fn xthreat(args: &[String], out: &mut impl Write) {
    use kairos::core::bitboard::{marked_pos, pmask};
    use kairos::core::vec4::Vec4;
    use kairos::engine::hce;
    let local_vals = kairos::engine::local::values_from(&hce::tuned_weights()[hce::fi::MAT_A..hce::fi::MAT_A + 10]);
    let stats = |s: &State| -> [i32; 10] {
        let c = s.get_present().1;
        let (amin, amax) = s.get_active_range();
        let m = s.multiverse();
        let mut r = [0i32; 10];
        let mut ml = Vec::new();
        for l in amin..=amax {
            let (t, bc) = s.get_timeline_end(l);
            if bc != c {
                continue;
            }
            let b = m.board(l, t, c);
            for sq in marked_pos(b.hostile(!c)) {
                let p = Vec4::from_xy(sq, Vec4::new(0, 0, t, l));
                let av = if b.royal() & pmask(sq) != 0 { 1000 } else { hce::kind_value10(b, sq) };
                ml.clear();
                m.gen_moves(p, c, &mut ml);
                for &(tl, bb) in ml.iter() {
                    let same = tl == p.tl();
                    r[if same { 8 } else { 9 }] += bb.count_ones() as i32;
                    let tb = m.board(tl.l(), tl.t(), c);
                    for v in marked_pos(bb & tb.hostile(c) & !tb.royal()) {
                        let vv = hce::kind_value10(tb, v);
                        let k = if same { 0 } else { 3 };
                        r[k] = r[k].max(vv);
                        r[k + 1] = r[k + 1].max(vv - av.min(vv + 1000));
                        r[k + 2] += 1;
                        if vv > av {
                            r[if same { 6 } else { 7 }] += 1;
                        }
                    }
                }
            }
        }
        r
    };
    let lines_of = |s: &State| -> [i32; 6] {
        let (pt, pc) = s.get_present();
        let (lo, hi) = s.get_lines_range();
        let (amin, amax) = s.get_active_range();
        let (i0, i1) = s.get_initial_lines_range();
        let mine = (lo..=hi).filter(|&l| l > i1).count() as i32 - (lo..=hi).filter(|&l| l < i0).count() as i32;
        let bal = if pc { -mine } else { mine };
        let (mut ahead, mut n_ahead, mut mand) = (0, 0, 0);
        for l in amin..=amax {
            let (t, c) = s.get_timeline_end(l);
            let d = 2 * (t - pt) + (c as i32 - pc as i32);
            ahead += d;
            n_ahead += (d != 0) as i32;
            mand += (d == 0) as i32;
        }
        [bal, amax - amin + 1, (hi - lo + 1) - (amax - amin + 1), ahead, n_ahead, mand]
    };
    let mut e = kairos::engine::ab::AlphaBeta::new();
    for f in args {
        let text = std::fs::read_to_string(f).expect("games");
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let mut rows: Vec<(bool, i32, [i32; 10], [i32; 10], [i32; 6])> = Vec::new();
            let Some(white) = replay_game(line, |s, _t, played| {
                if !is_quiet(s, played, &local_vals) {
                    return;
                }
                let ev = e.eval_of(s);
                let me = stats(s);
                let mut n = s.clone();
                n.make_null();
                let opp = if n.has_phantom_check() { [-1; 10] } else { stats(&n) };
                rows.push((s.get_present().1, ev, me, opp, lines_of(s)));
            }) else {
                continue;
            };
            for (black, ev, me, opp, ln) in rows {
                let res = if black { 1.0 - white } else { white };
                let j = |a: &[i32]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("	");
                writeln!(out, "{}	{}	{}	{}	{}", res, ev, j(&me), j(&opp), j(&ln)).unwrap();
            }
        }
    }
}

/// Whether action `played` (5DUCI moves) of the side to move in `s` captures or gives check.
fn tactical(s: &State, played: &str) -> bool {
    use kairos::core::action::ExtMove;
    let c = s.get_present().1;
    let captures = played.split_whitespace().filter_map(|t| ExtMove::parse(t).ok()).any(|m| {
        let to = m.fm.to;
        s.get_board_ptr(to.l(), to.t(), c).is_some_and(|b| b.hostile(c) & kairos::core::bitboard::pmask(to.xy()) != 0)
    });
    if captures {
        return true;
    }
    let mut after = s.clone();
    kairos::core::variants::apply_uci_moves(&mut after, &format!("{} submit", played)).is_ok() && after.has_phantom_check()
}

/// `nnueeval model.nnue file.g`: the NNUE evaluation of each position (internal units, side to
/// move's view), for checking the trainer's export against the engine.
fn nnueeval(args: &[String], out: &mut impl Write) {
    use kairos::engine::{hce, nnue};
    let m = nnue::Model::from_bytes(&std::fs::read(&args[0]).expect("model")).expect("model");
    let mut cache = nnue::Cache::new();
    let text = std::fs::read_to_string(&args[1]).expect("positions");
    for line in text.lines().filter(|l| l.starts_with("G ")) {
        let s = parse_g_line(line).unwrap();
        writeln!(out, "{}", m.evaluate(&s, &hce::sides(&s), &mut cache)).unwrap();
    }
}

/// `nnuerecs model.nnue prefix [n]`: the NNUE evaluation of the first `n` records `nnuedata`
/// wrote to `prefix.*`, one per line (the trainer's `--parity` prints its own for comparison).
fn nnuerecs(args: &[String], out: &mut impl Write) {
    use kairos::engine::nnue::{Model, ND};
    let m = Model::from_bytes(&std::fs::read(&args[0]).expect("model")).expect("model");
    let read = |ext: &str| std::fs::read(format!("{}.{}", args[1], ext)).expect("records");
    // One view stored (`.ft1`), or both (older exports, `.ftr`).
    let one_view = std::path::Path::new(&format!("{}.ft1", args[1])).exists();
    let (rec, idx, brd, ftr) = (read("rec"), read("idx"), read("brd"), read(if one_view { "ft1" } else { "ftr" }));
    let lnk = std::fs::read(format!("{}.lnk", args[1])).unwrap_or_default();
    let u = |b: &[u8], at: usize, n: usize| b[at..at + n].iter().rev().fold(0u64, |a, &x| a << 8 | x as u64);
    let rec_len = 16 + 2 * ND;
    let total = rec.len() / rec_len;
    let n: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(20).min(total);
    let boards_total = brd.len() / 16;
    let feat = |i: u64| u(&ftr, 2 * i as usize, 2) as u16;
    for r in 0..n {
        let mut d = [0i16; ND];
        for (i, v) in d.iter_mut().enumerate() {
            *v = u(&rec, r * rec_len + 16 + 2 * i, 2) as u16 as i16;
        }
        let first = u(&idx, 16 * r, 8) as usize;
        let end = if r + 1 < total { u(&idx, 16 * (r + 1), 8) as usize } else { boards_total };
        let mut feats: Vec<(u8, Vec<u16>)> = Vec::new();
        // (prefix.lnk: line * 8 + half-turns back, 255 none.)
        let at: Vec<_> = (first..end).map(|b| lnk.get(b).filter(|&&x| x != 255).map(|&x| ((x >> 3) as usize, (x & 7) as usize))).collect();
        for b in first..end {
            let (rh, k, off) = (u(&brd, 16 * b + 4, 2), u(&brd, 16 * b + 6, 2), u(&brd, 16 * b + 8, 8));
            let own: Vec<u16> = (0..k).map(|j| feat(off + j)).collect();
            feats.push(((rh & 0xff) as u8, own));
        }
        let refs: Vec<(u8, &[u16])> = feats.iter().map(|(r, o)| (*r, &o[..])).collect();
        writeln!(out, "{}", m.evaluate_features((u(&brd, 16 * first + 4, 2) >> 8) as i32, &refs, &at, &d, None)).unwrap();
    }
}

/// `nnuerel file.g [reps]`: the cost of the NNUE relation features against the handcrafted
/// evaluation's counting pass (`hce::sides`), per position, and how many features positions have.
fn nnuerel(args: &[String], out: &mut impl Write) {
    use kairos::engine::{hce, nnue};
    let text = std::fs::read_to_string(&args[0]).expect("positions");
    let reps: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(200);
    let states: Vec<State> = text.lines().filter(|l| l.starts_with("G ")).filter_map(|l| parse_g_line(l).ok()).collect();
    let mut f = Vec::new();
    let (mut n, mut most) = (0, 0);
    let t = Instant::now();
    for _ in 0..reps {
        for s in &states {
            f.clear();
            nnue::relation_features(s, &mut f);
            n += f.len();
            most = most.max(f.len());
        }
    }
    let rel = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let mut sink = 0i64;
    for _ in 0..reps {
        for s in &states {
            sink += hce::sides(s).active as i64;
        }
    }
    let sides = t.elapsed().as_secs_f64();
    // The time-travel move generation alone.
    let t = Instant::now();
    let mut ml = kairos::core::multiverse::MoveList::new();
    for _ in 0..reps {
        for s in &states {
            let (lo, hi) = s.get_lines_range();
            for l in lo..=hi {
                let (tt, c) = s.get_timeline_end(l);
                let b = s.board(l, tt, c);
                for sq in kairos::core::bitboard::marked_pos(b.hostile(!c) & !b.wall()) {
                    ml.clear();
                    s.multiverse().gen_superphysical_moves(kairos::core::vec4::Vec4::from_xy(sq, kairos::core::vec4::Vec4::new(0, 0, tt, l)), c, &mut ml);
                    sink += ml.len() as i64;
                }
            }
        }
    }
    let movegen = t.elapsed().as_secs_f64();
    let calls = (reps * states.len()) as f64;
    writeln!(out, "move generation alone {:.2} us", movegen * 1e6 / calls).unwrap();
    writeln!(out, "{} positions: relations {:.2} us ({:.1} features, most {}), hce sides {:.2} us ({})", states.len(), rel * 1e6 / calls, n as f64 / calls, most, sides * 1e6 / calls, sink % 2).unwrap();
}

/// `labelpick out.jsonl per_game min_weight games.jsonl...`: positions to relabel by deeper
/// search, a few per game (`per_game`), favouring positions with more active timelines and more
/// moves through time onto royals and pieces (`nnue::relation_features`): weight 1, plus the
/// active timelines past the first (up to 4), plus half the relations (up to 8); only positions
/// of weight `min_weight` or more. LABEL_QUIET=1: quiet positions only (`is_quiet`), the ones
/// an NNUE trains on. Writes each game with any picked
/// positions as its record plus `"label_plies":[..]` (1-based engine positions, as `nnuedata`'s
/// ply).
fn labelpick(args: &[String], out: &mut impl Write) {
    use kairos::engine::nnue;
    let per_game: usize = args[1].parse().expect("per_game");
    let min_weight: f64 = args[2].parse().expect("min_weight");
    let quiet = std::env::var_os("LABEL_QUIET").is_some();
    let local_vals = kairos::engine::local::values_from(&kairos::engine::hce::tuned_weights()[kairos::engine::hce::fi::MAT_A..kairos::engine::hce::fi::MAT_A + 10]);
    let mut lines: Vec<String> = Vec::new();
    for f in &args[3..] {
        lines.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    let picked: Vec<Vec<(usize, Vec<usize>)>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|tid| {
                let (lines, local_vals) = (&lines, &local_vals);
                sc.spawn(move || {
                    let mut res = Vec::new();
                    let mut g = tid;
                    while g < lines.len() {
                        let (line, game) = (&lines[g], g);
                        g += threads;
                        // (weight, ply) of each engine position.
                        let mut cands: Vec<(f64, usize)> = Vec::new();
                        let mut rel = Vec::new();
                        if replay_game(line, |s, _, played| {
                            let ply = cands.len() + 1;
                            if quiet && !is_quiet(s, played, local_vals) {
                                cands.push((0.0, ply));
                                return;
                            }
                            rel.clear();
                            nnue::relation_features(s, &mut rel);
                            let active = { let (a, b) = s.get_active_range(); (b - a + 1) as f64 };
                            cands.push((1.0 + (active - 1.0).min(4.0) + (rel.len() as f64).min(8.0) / 2.0, ply));
                        })
                        .is_none()
                        {
                            continue;
                        }
                        // Weighted sampling without replacement (exponential keys), seeded by game.
                        let mut z = (game as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
                        let mut keyed: Vec<(f64, usize)> = cands
                            .iter()
                            .filter(|c| c.0 >= min_weight)
                            .map(|&(w, ply)| {
                                z ^= z >> 31;
                                z = z.wrapping_mul(0xbf58476d1ce4e5b9).wrapping_add(0x94d049bb133111eb);
                                let u = ((z >> 11) as f64 + 0.5) / (1u64 << 53) as f64;
                                (u.ln() / w, ply)
                            })
                            .collect();
                        keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
                        let mut plies: Vec<usize> = keyed.iter().take(per_game).map(|x| x.1).collect();
                        plies.sort();
                        if !plies.is_empty() {
                            res.push((game, plies));
                        }
                    }
                    res
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all: Vec<(usize, Vec<usize>)> = picked.into_iter().flatten().collect();
    all.sort();
    let mut text = String::new();
    let mut n = 0;
    for (g, plies) in &all {
        let line = lines[*g].trim_end();
        let line = line.strip_suffix('}').expect("a JSON object");
        n += plies.len();
        text.push_str(&format!("{},\"label_plies\":[{}]}}\n", line, plies.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",")));
    }
    std::fs::write(&args[0], text).expect("write");
    writeln!(out, "{} positions from {} games -> {}", n, all.len(), args[0]).unwrap();
}

/// `labelrun picks.jsonl out.tsv nodes [shard shards threads max_seconds]`: search each picked
/// position of `labelpick`'s games (those with line % shards == shard) to `nodes` nodes, one
/// search per thread, a fresh small table per game; no game is started after `max_seconds`.
/// Each label is written (and flushed) as soon as its search ends, so a job cut short keeps them. Writes per position: line, ply, score (internal units,
/// side to move's view), depth, 1 for a proven mate.
fn labelrun(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    use std::sync::atomic::AtomicBool;
    let text = std::fs::read_to_string(&args[0]).expect("picks");
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let nodes: u64 = args[2].parse().expect("nodes");
    let n = |i: usize, d: usize| args.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
    let (shard, shards) = (n(3, 0), n(4, 1));
    let threads = n(5, std::thread::available_parallelism().map_or(1, |x| x.get()));
    let max_seconds = n(6, 0) as f64;
    let mine: Vec<usize> = (0..lines.len()).filter(|i| i % shards == shard).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let t0 = Instant::now();
    let sink = std::sync::Mutex::new(std::fs::File::create(&args[1]).expect("create labels"));
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                let (lines, mine, next, sink, done) = (&lines, &mine, &next, &sink, &done);
                sc.spawn(move || {
                    let stop = AtomicBool::new(false);
                    loop {
                        if max_seconds > 0.0 && t0.elapsed().as_secs_f64() > max_seconds {
                            break;
                        }
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&li) = mine.get(k) else { break };
                        let line = lines[li];
                        let Some(e) = line.find("\"label_plies\":[") else { continue };
                        let t = &line[e + 15..];
                        let plies: Vec<usize> = t[..t.find(']').unwrap_or(0)].split(',').filter_map(|x| x.trim().parse().ok()).collect();
                        let mut e = AlphaBeta::new();
                        e.set_option("Hash", &OptionValue::Int(16));
                        let mut ply = 0;
                        let mut states = Vec::new();
                        let _ = replay_game(line, |s, _, _| {
                            ply += 1;
                            if plies.contains(&ply) {
                                states.push((ply, s.clone()));
                            }
                        });
                        for (ply, s) in states {
                            let mut last = String::new();
                            let limits = Limits { nodes: Some(nodes), ..Default::default() };
                            if e.find_best_move(&s, &limits, &stop, &mut |m| last = m).is_none() {
                                continue;
                            }
                            let depth: i32 = last.split_whitespace().skip_while(|w| *w != "depth").nth(1).and_then(|d| d.parse().ok()).unwrap_or(0);
                            let row = format!("{}\t{}\t{}\t{}\t{}\n", li, ply, e.last_score(), depth, e.last_proven() as u8);
                            let mut f = sink.lock().unwrap();
                            f.write_all(row.as_bytes()).expect("write labels");
                            f.flush().expect("write labels");
                            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
    });
    let (secs, n) = (t0.elapsed().as_secs_f64(), done.into_inner());
    writeln!(out, "{} positions of {} games in {:.1}s ({:.2} s per position per thread, {} threads)", n, mine.len(), secs, secs * threads as f64 / n.max(1) as f64, threads).unwrap();
}

/// `nnuerandom out.nnue`: a model with random weights, to measure the evaluation's cost before
/// any training.
fn nnuerandom(args: &[String], out: &mut impl Write) {
    std::fs::write(&args[0], kairos::engine::nnue::Model::random(1).to_bytes()).expect("write model");
    writeln!(out, "random model -> {}", args[0]).unwrap();
}

/// `netdata out.bin games.jsonl...`: eval-net records (NI + 4 f32: inputs, base, teacher or NaN,
/// wdl, game; side to move's view). NETDATA_FEN=<path> also writes single-timeline FENs.
/// NETDATA_NO_CHECK drops in-check positions; use it for held-out sets, as check leaks the result.
fn netdata(args: &[String], out: &mut impl Write) {
    use kairos::engine::evalnet::{inputs, NI};
    use kairos::engine::hce::{evaluate, tuned_weights};
    let out_path = &args[0];
    let mut lines: Vec<String> = Vec::new();
    for f in &args[1..] {
        let text = std::fs::read_to_string(f).expect("games");
        lines.extend(text.lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    let no_check = std::env::var_os("NETDATA_NO_CHECK").is_some();
    let fen_path = std::env::var("NETDATA_FEN").ok();
    let want_fen = fen_path.is_some();
    // NETDATA_NN=<path>: the NNUE evaluation of every record (f32, side to move, NaN without a
    // network) as a sidecar, for training the residual on the blended evaluation.
    let nn_path = std::env::var("NETDATA_NN").ok();
    let want_nn = nn_path.is_some();
    // Base score: the evaluation the search uses (the tuned feature HCE).
    let ep = tuned_weights();
    let chunks: Vec<(Vec<f32>, Vec<String>, Vec<f32>)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|tid| {
                let (lines, ep) = (&lines, &ep);
                sc.spawn(move || {
                    let mut rec: Vec<f32> = Vec::new();
                    let mut fens: Vec<String> = Vec::new();
                    let mut nns: Vec<f32> = Vec::new();
                    let mut eng = want_nn.then(kairos::engine::ab::AlphaBeta::new);
                    let mut g = tid;
                    while g < lines.len() {
                        let line = &lines[g];
                        g += threads;
                        let mut pending: Vec<(String, Vec<f32>, bool, f32)> = Vec::new();
                        let Some(white) = replay_game(line, |s, t, _| {
                            if no_check && s.has_phantom_check() {
                                return;
                            }
                            let base = evaluate(s, ep);
                            let x = inputs(s, base);
                            let mut r = x.to_vec();
                            r.push(base as f32);
                            r.push(match t {
                                Some(v) if v.abs() < 20000 => v as f32,
                                _ => f32::NAN,
                            });
                            let mut fen = String::from("-");
                            if want_fen {
                                let (lo, hi) = s.get_lines_range();
                                if lo == hi {
                                    let (t, c) = s.get_timeline_end(lo);
                                    fen = format!("{}|{}", s.board(lo, t, c).get_fen(true), if c { "b" } else { "w" });
                                }
                            }
                            let nn = match eng.as_mut() {
                                Some(e) => e.eval_parts(s).1.map_or(f32::NAN, |v| v as f32),
                                None => f32::NAN,
                            };
                            pending.push((fen, r, s.get_present().1, nn));
                        }) else {
                            continue;
                        };
                        for (fen, mut r, stm_black, nn) in pending {
                            r.push(if stm_black { 1.0 - white } else { white });
                            r.push(g as f32 - threads as f32);
                            rec.extend(r);
                            if want_fen {
                                fens.push(fen);
                            }
                            if want_nn {
                                nns.push(nn);
                            }
                        }
                    }
                    (rec, fens, nns)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut bytes: Vec<u8> = Vec::new();
    let mut n = 0usize;
    for (c, _, _) in &chunks {
        n += c.len() / (NI + 4);
        for v in c {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    std::fs::write(out_path, &bytes).expect("write records");
    if let Some(p) = &fen_path {
        let mut text = String::new();
        for (_, f, _) in &chunks {
            for line in f {
                text.push_str(line);
                text.push('\n');
            }
        }
        std::fs::write(p, text).expect("write fens");
    }
    if let Some(p) = &nn_path {
        let v: Vec<u8> = chunks.iter().flat_map(|(_, _, nn)| nn.iter().flat_map(|x| x.to_le_bytes())).collect();
        std::fs::write(p, v).expect("write nnue sidecar");
    }
    writeln!(out, "{} records ({} inputs + 4) from {} games -> {}", n, NI, lines.len(), out_path).unwrap();
}

/// One position of `ktools hcverify`: (reference action count, whether it is complete, the
/// first generator that repeated an action).
fn hcverify(s: &State, cap: usize, seeds: u64) -> Result<(usize, bool, Option<String>), String> {
    use kairos::core::hypercuboid::{BestFirstCursor, HcCursor};
    use kairos::core::naive::is_legal_action;
    use kairos::engine::ab::AlphaBeta;
    use kairos::misc::ordering::AxisOrders;
    use std::collections::BTreeSet;
    let (w, ss) = HcInfo::build_hc(s);
    let mut reference: BTreeSet<String> = BTreeSet::new();
    for a in w.search(s, ss.clone()) {
        reference.insert(seq_string(&a));
        if reference.len() > cap {
            break;
        }
    }
    let full = reference.len() <= cap;
    let mut repeats: Option<String> = None;
    let mut compare = |name: &str, acts: &[MoveSeq]| -> Result<(), String> {
        let got: BTreeSet<String> = acts.iter().map(seq_string).collect();
        if got.len() != acts.len() && repeats.is_none() {
            let mut seen = BTreeSet::new();
            let dups: Vec<String> = acts.iter().map(seq_string).filter(|a| !seen.insert(a.clone())).take(3).collect();
            repeats = Some(format!("{}: {} actions but {} distinct (repeated {:?})", name, acts.len(), got.len(), dups));
        }
        if full {
            if got != reference {
                let extra: Vec<&String> = got.difference(&reference).take(3).collect();
                let missing: Vec<&String> = reference.difference(&got).take(3).collect();
                return Err(format!("{}: {} actions vs hc {} (extra {:?} missing {:?})", name, got.len(), reference.len(), extra, missing));
            }
        } else {
            if got.len() < cap {
                return Err(format!("{}: only {} actions, hc has more than {}", name, got.len(), cap));
            }
            if let Some(a) = acts.iter().take(cap).find(|a| !is_legal_action(s, a)) {
                return Err(format!("{}: illegal action {}", name, seq_string(a)));
            }
        }
        Ok(())
    };
    // Mate status: no action exactly when the hypercuboid search has none.
    let mate = s.get_mate_type();
    if reference.is_empty() != matches!(mate, MateType::Checkmate | MateType::Stalemate) {
        return Err(format!("mate type {} but hc has {} actions", mate_name(mate), reference.len()));
    }
    // Generators are run to the end (allowing for repeats) or to `cap` distinct actions.
    let limit = 4 * reference.len().min(cap) + 16;
    let take = |next: &mut dyn FnMut() -> Option<MoveSeq>| -> Vec<MoveSeq> {
        let mut acts = Vec::new();
        let mut seen = BTreeSet::new();
        while acts.len() < limit && seen.len() < cap {
            match next() {
                Some(a) => {
                    seen.insert(seq_string(&a));
                    acts.push(a);
                }
                None => break,
            }
        }
        acts
    };
    // The engine's interior-node enumeration.
    let engine = AlphaBeta::new();
    compare("best-first (engine order)", &engine.node_order(s, limit))?;
    // Best-first under random scores (orders sorted by them, as the cursor requires).
    let mut st = (s.hash() | 1).wrapping_mul(0x9E3779B97F4A7C15);
    let mut rnd = move || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        st
    };
    for seed in 0..seeds {
        let (w2, ss2) = HcInfo::build_hc(s);
        let u = w2.get_universe();
        let mut cur = BestFirstCursor::default();
        {
            let (orders, scores) = cur.ordering_mut();
            let mut lists = Vec::new();
            scores.clear();
            for n in 0..u.dimension() {
                let len = u[n].max().map(|i| i as usize + 1).unwrap_or(0);
                // Few distinct values, so ties are common.
                let sc: Vec<i32> = (0..len).map(|_| (rnd() % 7) as i32 - 3).collect();
                let mut v: Vec<u32> = u[n].iter().collect();
                v.sort_by_key(|&i| (std::cmp::Reverse(sc[i as usize]), i));
                lists.push(v);
                scores.push(sc);
            }
            *orders = AxisOrders::new(lists);
        }
        cur.restart(&w2, ss2);
        let acts = take(&mut || cur.next(&w2, s));
        compare(&format!("best-first (random order {})", seed), &acts)?;
    }
    // The evasion cursor under the engine ordering.
    let (w3, ss3) = HcInfo::build_hc(s);
    let mut cur = HcCursor::new(ss3, engine.ordering(s, &w3));
    let acts = take(&mut || cur.next(&w3, s));
    compare("depth-first (engine order)", &acts)?;
    Ok((reference.len(), full, repeats))
}

/// `overrunpos <file.g>... [threads=1,4] [ms=100,1000] [clock=2000+100,30000+300]`: reports
/// how far each search runs past its hard time limit, and searches returning no or illegal
/// actions. `clock` is time left + increment in ms; 30 s past the limit counts as hung.
fn overrunpos(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::time::TimePlan;
    use kairos::engine::{Limits, OptionValue};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let mut threads: Vec<usize> = vec![1, 4];
    let mut limits: Vec<(String, Limits)> = Vec::new();
    let mut items: Vec<(String, State)> = Vec::new();
    let list = |v: &str| v.split(',').map(|x| x.to_string()).collect::<Vec<_>>();
    let (mut mss, mut clocks) = (list("100,1000"), list("2000+100,30000+300"));
    for a in args {
        if let Some(v) = a.strip_prefix("threads=") {
            threads = v.split(',').filter_map(|x| x.parse().ok()).collect();
        } else if let Some(v) = a.strip_prefix("ms=") {
            mss = list(v);
        } else if let Some(v) = a.strip_prefix("clock=") {
            clocks = list(v);
        } else {
            let text = std::fs::read_to_string(a).expect("positions");
            let mut label = String::new();
            for line in text.lines() {
                if let Some(l) = line.strip_prefix("# ") {
                    label = l.to_string();
                } else if line.starts_with("G ") {
                    let s = parse_g_line(line).unwrap();
                    let name = if label.is_empty() { format!("{} #{}", a, items.len()) } else { std::mem::take(&mut label) };
                    items.push((name, s));
                }
            }
        }
    }
    for m in mss.iter().filter(|m| !m.is_empty()) {
        limits.push((format!("movetime {}", m), Limits { movetime: m.parse().ok(), ..Default::default() }));
    }
    for c in clocks.iter().filter(|c| !c.is_empty()) {
        let (t, i) = c.split_once('+').unwrap_or((c, "0"));
        limits.push((format!("clock {}", c), Limits { time_left: t.parse().ok(), increment: i.parse().ok(), ..Default::default() }));
    }
    let mut worst_all = 0.0f64;
    for &th in &threads {
        for (lname, lim) in &limits {
            let (mut worst, mut late, mut bad, mut n) = (f64::MIN, 0, 0, 0);
            let mut worst_at = String::new();
            for (name, s) in &items {
                let boards = {
                    let present = s.get_present();
                    let (amin, amax) = s.get_active_range();
                    (amin..=amax).filter(|&l| s.get_timeline_end(l) == present).count()
                };
                let hard = TimePlan::new(lim, boards, s.active_timelines()).map(|p| p.maximum).unwrap_or(0) as f64;
                let stop = Arc::new(AtomicBool::new(false));
                let (tx, rx) = std::sync::mpsc::channel();
                let (s2, lim2, stop2) = (s.clone(), lim.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut e = AlphaBeta::new();
                    e.set_option("Threads", &OptionValue::Int(th as i64));
                    let t0 = Instant::now();
                    let a = e.find_best_move(&s2, &lim2, &stop2, &mut |_| {});
                    let legal = a.as_ref().map(|a| s2.can_apply_action(a).is_some());
                    let _ = tx.send((t0.elapsed().as_secs_f64() * 1e3, legal));
                });
                n += 1;
                let (ms, legal) = match rx.recv_timeout(std::time::Duration::from_millis(hard as u64 + 30_000)) {
                    Ok(r) => r,
                    Err(_) => {
                        stop.store(true, Ordering::Relaxed);
                        (f64::INFINITY, None)
                    }
                };
                let over = ms - hard;
                if over > worst {
                    worst = over;
                    worst_at = name.clone();
                }
                let note = match legal {
                    Some(true) => "",
                    Some(false) => " ILLEGAL ACTION",
                    None if ms.is_finite() => " no action",
                    None => " HUNG",
                };
                if !note.is_empty() && note != " no action" {
                    bad += 1;
                }
                if over > 50.0 || !note.is_empty() {
                    late += (over > 50.0) as usize;
                    writeln!(out, "  threads {} {} | {} | limit {:.0} ms, took {:.0} ms ({:+.0}){}", th, lname, name, hard, ms, over, note).unwrap();
                }
                out.flush().unwrap();
            }
            worst_all = worst_all.max(worst);
            writeln!(out, "threads {} {}: {} searches, {} over by more than 50 ms, {} hung/illegal, worst {:+.0} ms ({})", th, lname, n, late, bad, worst, worst_at).unwrap();
            out.flush().unwrap();
        }
    }
    writeln!(out, "worst overrun {:+.0} ms", worst_all).unwrap();
    out.flush().unwrap();
    std::process::exit(0);
}

/// Time to the first legal action under several enumeration strategies (each capped).
///   ktools firstact <file.g> [cap ms]
fn firstact(path: &str, cap: u64, out: &mut impl Write) {
    use kairos::core::hypercuboid::{interrupt_on, interrupted, HcCursor};
    let text = std::fs::read_to_string(path).expect("positions");
    let e = kairos::engine::ab::AlphaBeta::new();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let deadline = || Some(Instant::now() + std::time::Duration::from_millis(cap));
    for line in text.lines().filter(|l| l.starts_with("G ")) {
        let s = parse_g_line(line).unwrap();
        let t = Instant::now();
        let (w, ss) = HcInfo::build_hc(&s);
        writeln!(out, "dim {} playable {} hcs {} in_check {} build {:.1}ms", w.dimension(), w.first_branch_axis(), ss.len(), s.has_phantom_check(), t.elapsed().as_secs_f64() * 1e3).unwrap();
        out.flush().unwrap();
        {
            let _g = interrupt_on(&stop, deadline());
            let t = Instant::now();
            let a = w.search(&s, ss.clone()).next();
            writeln!(out, "  natural, full: {} in {:.0}ms (interrupted {})", a.is_some(), t.elapsed().as_secs_f64() * 1e3, interrupted()).unwrap();
            out.flush().unwrap();
        }
        {
            let _g = interrupt_on(&stop, deadline());
            let t = Instant::now();
            let mut cur = HcCursor::new(ss.clone(), e.ordering(&s, &w));
            let a = cur.next(&w, &s);
            writeln!(out, "  engine order depth-first, full: {} in {:.0}ms (interrupted {})", a.is_some(), t.elapsed().as_secs_f64() * 1e3, interrupted()).unwrap();
            out.flush().unwrap();
        }
        {
            let _g = interrupt_on(&stop, deadline());
            let t = Instant::now();
            let a = e.node_order(&s, 1);
            writeln!(out, "  best-first, full: {} in {:.0}ms (interrupted {})", !a.is_empty(), t.elapsed().as_secs_f64() * 1e3, interrupted()).unwrap();
            out.flush().unwrap();
        }
    }
}

/// Run the calling process below normal priority (long diagnostic runs share the machine).
fn lower_priority() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn SetPriorityClass(process: *mut std::ffi::c_void, class: u32) -> i32;
        }
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        // SAFETY: plain Win32 call on the current process' pseudo-handle.
        unsafe { SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS) };
    }
}

/// One `matecheck` case: a start position, its G line, and (replaying a record) the actions to
/// play instead of the engines' own.
struct McCase {
    id: String,
    start: State,
    g: String,
    forced: Option<Vec<String>>,
}

/// One searched ply of a `matecheck` line.
struct McPly {
    /// Side to move (true: black).
    black: bool,
    /// The engine's score (internal units, side to move's view), whether a mate score is
    /// proven, and the depth of its last report.
    score: i32,
    proven: bool,
    depth: i32,
    /// The mate (in moves, < 0: mated) of the last depth reported, when it was one.
    reported: Option<i32>,
    /// The action played (as moves for a G line, and in LAN).
    uci: String,
    lan: String,
}

/// Mate distance in moves of an internal score: > 0 the side to move mates, < 0 it is mated.
fn mc_mate(score: i32) -> Option<i32> {
    use kairos::engine::ab::MATE;
    if score > MATE - 1000 {
        Some((MATE - score + 1) / 2)
    } else if score < -(MATE - 1000) {
        Some(-((MATE + score + 1) / 2))
    } else {
        None
    }
}

/// The G line of `s` (its moves continued by `acts`).
fn mc_g_line(base: &str, acts: &[&str]) -> String {
    let mut g = base.to_string();
    if !acts.is_empty() {
        if !g.contains(" moves") {
            g += " moves";
        }
        for a in acts {
            g += &format!(" {} submit", a);
        }
    }
    g
}

/// Cases from `path`: G lines (one start each), `R <id>\t<G line>\t<action>;<action>...`
/// records (replayed with these actions), or harness JSONL games (each game's first claimed
/// mate: the position two actions before the first `evals` entry with a mate score).
fn mc_cases(path: &str, max: usize) -> Vec<McCase> {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    let text = std::fs::read_to_string(path).expect("cases");
    let mut cases = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if cases.len() >= max {
            break;
        }
        if line.starts_with("G ") {
            let Ok(s) = parse_g_line(line) else { continue };
            cases.push(McCase { id: format!("{}:{}", path.rsplit(['/', '\\']).next().unwrap_or(path), n + 1), start: s, g: line.to_string(), forced: None });
        } else if let Some(r) = line.strip_prefix("R ") {
            let mut f = r.split('\t');
            let (Some(id), Some(g), acts) = (f.next(), f.next(), f.next().unwrap_or("")) else { continue };
            let Ok(s) = parse_g_line(g) else { continue };
            let forced = acts.split(';').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
            cases.push(McCase { id: id.to_string(), start: s, g: g.to_string(), forced: Some(forced) });
        } else if line.starts_with('{') {
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let Some(e) = line.find("\"evals\":") else { continue };
            let Some(list) = line[e + 8..].trim_start().strip_prefix('[') else { continue };
            let evals: Vec<Option<i32>> = list.split(']').next().unwrap_or("").split(',').map(|x| x.trim().parse().ok()).collect();
            let mate = if json_field(line, "eval_scale").is_some() { 20000 } else { kairos::engine::ab::MATE - 1000 };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            // The evals are of the actions after the opening's.
            let book: usize = json_field(line, "book").and_then(|b| b.parse().ok()).unwrap_or(0);
            if evals.len() + book != acts.len() {
                continue;
            }
            let Some(claim) = evals.iter().position(|v| v.is_some_and(|v| v >= mate)).map(|i| i + book) else { continue };
            let start = claim.saturating_sub(2);
            let Ok(mut s) = position_from_uci(pos) else { continue };
            if !acts[..start].iter().all(|a| apply_uci_moves(&mut s, &format!("{} submit", a)).is_ok()) {
                continue;
            }
            let g = mc_g_line(&format!("G {} {}", s.get_promotion_options().0, pos), &acts[..start]);
            let game = json_field(line, "game").unwrap_or("?");
            cases.push(McCase { id: format!("{}:{}#{}@{}", path.rsplit(['/', '\\']).next().unwrap_or(path), n + 1, game, start), start: s, g, forced: None });
        }
    }
    cases
}

/// Plays one case with one engine per side (or along the record), searching every position.
/// Stops at mate, at `max_plies`, if no mate is claimed in 4 plies, or soon after a claimed
/// mate is overdue.
fn mc_play(case: &McCase, nodes: u64, max_plies: usize, depth_limit: u32, max_ms: u64) -> (Vec<McPly>, bool) {
    use kairos::engine::ab::AlphaBeta;
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut engines = [AlphaBeta::new(), AlphaBeta::new()];
    let mut s = case.start.clone();
    let mut plies: Vec<McPly> = Vec::new();
    // Ply by which the first claimed mate should be over.
    let mut due: Option<usize> = None;
    for j in 0..max_plies {
        // A ply gets `max_ms` at most (finding a first action, or the root's actions, can take
        // minutes in big positions): then the search is stopped.
        let stop = AtomicBool::new(false);
        let done = AtomicBool::new(false);
        let r = std::thread::scope(|sc| {
            sc.spawn(|| {
                let t = Instant::now();
                while !done.load(Ordering::Relaxed) {
                    if t.elapsed().as_millis() as u64 >= max_ms {
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            });
            let r = mc_ply(case, j, &s, &mut engines, &stop, nodes, depth_limit);
            done.store(true, Ordering::Relaxed);
            r
        });
        let Some((ply, next)) = r else { break };
        if due.is_none()
            && case.forced.is_none()
            && let Some(m) = mc_mate(ply.score).filter(|&m| m > 0)
        {
            due = Some(j + 2 * m as usize - 2);
        }
        plies.push(ply);
        s = next;
        if let Some(f) = &case.forced {
            if j + 1 >= f.len() {
                break;
            }
        } else if due.is_some_and(|d| j + 1 > d + 4) || (due.is_none() && j + 1 >= 4) {
            break;
        }
    }
    let mated = s.get_mate_type() == MateType::Checkmate;
    (plies, mated)
}

/// One ply of `mc_play`: the search of `s` and the position after the action played (None: the
/// game is over, or the record's action does not apply).
#[allow(clippy::too_many_arguments)]
fn mc_ply(
    case: &McCase,
    j: usize,
    s: &State,
    engines: &mut [kairos::engine::ab::AlphaBeta; 2],
    stop: &std::sync::atomic::AtomicBool,
    nodes: u64,
    depth_limit: u32,
) -> Option<(McPly, State)> {
    use kairos::engine::Limits;
    {
        let _g = kairos::core::hypercuboid::interrupt_on(stop, None);
        let (w, ss) = HcInfo::build_hc(s);
        w.search(s, ss).next()?;
    }
    let forced = match &case.forced {
        Some(f) => Some(f.get(j)?.as_str()),
        None => None,
    };
    let black = s.get_present().1;
    let e = &mut engines[black as usize];
    let mut last = String::new();
    let limits = Limits { nodes: Some(nodes).filter(|&n| n > 0), depth: Some(depth_limit), ..Default::default() };
    let best = e.find_best_move(s, &limits, stop, &mut |m| last = m)?;
    let depth: i32 = last.split_whitespace().nth(1).and_then(|d| d.parse().ok()).unwrap_or(0);
    let reported: Option<i32> = last.split_whitespace().skip_while(|w| *w != "score").nth(2).filter(|_| last.contains(" score mate ")).and_then(|m| m.parse().ok());
    let (score, proven) = (e.last_score(), e.last_proven());
    if let Some(uci) = forced {
        let mut c = s.clone();
        kairos::core::variants::apply_uci_moves(&mut c, &format!("{} submit", uci)).ok()?;
        return Some((McPly { black, score, proven, depth, reported, uci: uci.to_string(), lan: uci.to_string() }, c));
    }
    let uci = best.moves().iter().map(|m| m.to_string()).collect::<Vec<_>>().join(" ");
    let lan = kairos::web::tree::action_lan(s, &best);
    let next = s.can_apply_action(&best)?;
    Some((McPly { black, score, proven, depth, reported, uci, lan }, next))
}

/// Inconsistencies of a played line (see `matecheck`), as (ply, kind, detail).
/// (ply, kind, detail) of one inconsistency.
type McFlag = (usize, &'static str, String);

fn mc_flags(plies: &[McPly], mated: bool) -> (Option<(usize, i32)>, Vec<McFlag>) {
    let mut flags = Vec::new();
    for (j, p) in plies.iter().enumerate() {
        if let Some(m) = p.reported.filter(|&m| mc_mate(p.score) != Some(m)) {
            flags.push((j, "DROPPED", format!("depth {} reported mate {}, the action played scored {}", p.depth, m, mc_text(p.score))));
        }
    }
    let Some(k) = plies.iter().position(|p| mc_mate(p.score).is_some_and(|m| m > 0)) else {
        return (None, flags);
    };
    let n = mc_mate(plies[k].score).unwrap();
    let winner = plies[k].black;
    // Before the claim: the loser's search let the mate in although it searched deep enough
    // to see it, and the winner's search one move earlier saw no mate that deep.
    if k >= 1 && plies[k - 1].black != winner && mc_mate(plies[k - 1].score).is_none_or(|m| m > 0) && plies[k - 1].depth >= 2 * n {
        flags.push((k - 1, "WALKED", format!("loser depth {} saw {}, then mate {}", plies[k - 1].depth, mc_text(plies[k - 1].score), n)));
    }
    if k >= 2 && plies[k - 2].black == winner && plies[k - 2].depth > 2 * n {
        flags.push((k - 2, "EARLY", format!("winner depth {} saw {}, then mate {} after the reply", plies[k - 2].depth, mc_text(plies[k - 2].score), n)));
    }
    let mut bound = n;
    for (j, p) in plies.iter().enumerate().skip(k + 1) {
        let m = mc_mate(p.score);
        if bound < 1 || (p.black == winner && bound < 2) {
            // Past the claimed mate (see UNREALIZED).
            break;
        }
        if p.black == winner {
            let want = bound - 1;
            match m {
                Some(m) if m > 0 => {
                    if m > want {
                        flags.push((j, "LONGER", format!("mate {} where mate <= {}", m, want)));
                    }
                    bound = m;
                }
                _ => {
                    let kind = if p.depth >= 2 * want - 1 { "LOST" } else { "FADED" };
                    flags.push((j, kind, format!("{} at depth {} where mate <= {}", mc_text(p.score), p.depth, want)));
                    bound = want;
                }
            }
        } else if m.is_none_or(|m| m > 0) {
            let kind = if m.is_some() { "REFUTED" } else if p.depth >= 2 * bound { "BLIND" } else { "UNSEEN" };
            flags.push((j, kind, format!("loser {} at depth {} where mated in <= {}", mc_text(p.score), p.depth, bound)));
        }
    }
    let end = plies.len();
    // The mating action is due at this ply.
    let due = k + 2 * n as usize - 2;
    if !mated || plies.last().is_some_and(|p| p.black != winner) {
        flags.push((end, "UNREALIZED", format!("no mate by ply {} (due at {})", end, due)));
    } else if end - 1 > due {
        flags.push((end, "SLOW", format!("mated at ply {} (due at {})", end - 1, due)));
    }
    (Some((k, n)), flags)
}

fn mc_text(score: i32) -> String {
    match mc_mate(score) {
        Some(m) => format!("M{}", m),
        None => format!("cp{}", kairos::engine::report_cp(score)),
    }
}

/// `matecheck <cases> [nodes] [max_cases] [threads] [records_out]`: plays out each case and
/// checks that a claimed mate in N becomes mate in N-1 or less and the loser sees it coming.
/// Cases: G lines, records or JSONL games. Env: MC_DEPTH, MC_MAX_PLIES, MC_MS.
fn matecheck(args: &[String], out: &mut impl Write) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    lower_priority();
    let path = args.first().map(|s| s.as_str()).unwrap_or("data/matecheck.g");
    let nodes: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(40_000);
    let max: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
    let threads: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4).max(1);
    let records = args.get(4);
    let max_plies: usize = std::env::var("MC_MAX_PLIES").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let depth_limit: u32 = std::env::var("MC_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(64);
    let max_ms: u64 = std::env::var("MC_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(60_000);
    let cases = mc_cases(path, max);
    let next = AtomicUsize::new(0);
    let t0 = Instant::now();
    let mut counts: std::collections::BTreeMap<&'static str, usize> = std::collections::BTreeMap::new();
    let (mut claimed, mut clean, mut proven_false, mut total) = (0, 0, 0, 0);
    let mut rec = records.map(|p| std::io::BufWriter::new(std::fs::File::create(p).expect("records file")));
    std::thread::scope(|sc| {
        let (tx, rx) = std::sync::mpsc::channel::<(usize, Vec<McPly>, bool)>();
        for _ in 0..threads {
            let (cases, next, tx) = (&cases, &next, tx.clone());
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(sc, move || loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(c) = cases.get(i) else { break };
                    let (plies, mated) = mc_play(c, nodes, max_plies, depth_limit, max_ms);
                    if tx.send((i, plies, mated)).is_err() {
                        break;
                    }
                })
                .unwrap();
        }
        drop(tx);
        // Reported as they finish.
        for (i, plies, mated) in rx {
            total += 1;
            let c = &cases[i];
            let (claim, flags) = mc_flags(&plies, mated);
            let line: Vec<String> = plies
                .iter()
                .map(|p| {
                    let was = match p.reported.filter(|&m| Some(m) != mc_mate(p.score)) {
                        Some(m) => format!("(M{})", m),
                        None => String::new(),
                    };
                    format!("{}{}/{}{}", mc_text(p.score), if p.proven && mc_mate(p.score).is_some() { "!" } else { "" }, p.depth, was)
                })
                .collect();
            writeln!(out, "case {} | {}{}", c.id, line.join(" "), if mated { " #" } else { "" }).unwrap();
            let kinds: std::collections::BTreeSet<&str> = flags.iter().map(|f| f.1).collect();
            for kd in &kinds {
                *counts.entry(kd).or_insert(0) += 1;
            }
            if let Some((k, n)) = claim {
                claimed += 1;
                if flags.iter().all(|f| f.1 == "EARLY") {
                    clean += 1;
                }
                // A proven mate the line then failed to deliver would be a bug in the proof.
                if plies[k].proven && kinds.contains("UNREALIZED") {
                    proven_false += 1;
                }
                writeln!(out, "  claim ply {} mate {} ({}){}", k, n, if plies[k].black { "black" } else { "white" }, if plies[k].proven { " proven" } else { "" }).unwrap();
            }
            for (j, kind, detail) in &flags {
                let act = plies.get(*j).map(|p| format!(" [played {}]", p.lan)).unwrap_or_default();
                writeln!(out, "  {:<10} ply {:>2} {}{}", kind, j, detail, act).unwrap();
            }
            if let Some(w) = rec.as_mut() {
                writeln!(w, "R {}\t{}\t{}", c.id, c.g, plies.iter().map(|p| p.uci.as_str()).collect::<Vec<_>>().join(";")).unwrap();
                w.flush().unwrap();
            }
            out.flush().unwrap();
        }
    });
    writeln!(out, "cases {} | mate claimed {} | consistent {} | flagged cases by kind {:?} | proven claims undelivered {} | {} nodes/search, {:.0}s", total, claimed, clean, counts, proven_false, nodes, t0.elapsed().as_secs_f64()).unwrap();
}

/// `bookexact [book_file]`: book positions whose moves change with the move order reaching
/// them. The book keys positions by the boards in play (`State::frontier_hash`), so another
/// order of the same moves finds the same entry; but past boards decide travels, checks through
/// time and escapes from mate. Every legal reordering of a line's own moves (each side's moves
/// among themselves; lines of one-board moves only) that reaches the same boards with a history
/// the book does not know is replayed, and each book move of the position compared: legal in
/// both, the same check and mate, the same boards after it. A line listed needs `{exact}`.
fn bookexact(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::apply_uci_moves;
    use std::collections::{HashMap, HashSet};
    let path = args.first().cloned().unwrap_or_else(|| "data/book_theory.txt".to_string());
    let text = std::fs::read_to_string(&path).expect("book file");
    struct Pos {
        line: usize,
        g: String,
        exact: bool,
        moves: Vec<(String, String)>,
    }
    let mut positions: Vec<Pos> = Vec::new();
    for (n, l) in text.lines().enumerate() {
        let l = l.trim();
        if let Some(g) = l.strip_prefix("P ") {
            positions.push(Pos { line: n + 1, g: g.to_string(), exact: false, moves: Vec::new() });
        } else if l == "E" {
            if let Some(p) = positions.last_mut() {
                p.exact = true;
            }
        } else if let Some(m) = l.strip_prefix("m ") {
            let (head, pgn) = m.split_once(';').unwrap_or((m, ""));
            let lan = head.split_whitespace().skip(2).collect::<Vec<_>>().join(" ");
            if let Some(p) = positions.last_mut() {
                p.moves.push((lan, pgn.trim().to_string()));
            }
        }
    }
    let mut known: HashMap<u64, HashSet<u64>> = HashMap::new();
    let mut exact_frontiers: HashSet<u64> = HashSet::new();
    let states: Vec<Option<State>> = positions.iter().map(|p| parse_g_line(&p.g).ok()).collect();
    for (p, s) in positions.iter().zip(&states) {
        if let Some(s) = s {
            known.entry(s.frontier_hash()).or_default().insert(s.hash());
            if p.exact {
                exact_frontiers.insert(s.frontier_hash());
            }
        }
    }
    // `s` after `action`, if legal (the mover leaves no royal capturable).
    let play = |s: &State, action: &str| -> Option<State> {
        let mut t = s.clone();
        apply_uci_moves(&mut t, &format!("{action} submit")).ok()?;
        (!t.royal_capturable(t.get_present().1)).then_some(t)
    };
    let outcome = |s: &State| -> (bool, bool) {
        let (info, ss) = HcInfo::build_hc(s);
        let none = info.search(s, ss).next().is_none();
        let check = s.has_phantom_check();
        (check, none && check)
    };
    let (mut checked, mut skipped, mut flagged) = (0usize, 0usize, 0usize);
    let mut reported: HashSet<(u64, String)> = HashSet::new();
    for (p, s) in positions.iter().zip(&states) {
        let Some(s) = s else { continue };
        let frontier = s.frontier_hash();
        // Already only valid for its own order, or nothing to compare.
        if exact_frontiers.contains(&frontier) || p.moves.is_empty() {
            continue;
        }
        let Some((start_g, moves)) = p.g.split_once(" moves ") else { continue };
        let actions: Vec<String> = moves.split("submit").map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
        // One-board moves only (a travel's own target depends on the order), at most 7 a side.
        if actions.iter().any(|a| a.split_whitespace().count() != 1 || a.matches('(').count() != 1) || actions.len() > 14 {
            skipped += 1;
            continue;
        }
        let Ok(start) = parse_g_line(start_g) else { continue };
        checked += 1;
        let first = start.get_present().1;
        let sides: [Vec<&String>; 2] = [
            actions.iter().enumerate().filter(|(i, _)| i % 2 == 0).map(|x| x.1).collect(),
            actions.iter().enumerate().filter(|(i, _)| i % 2 == 1).map(|x| x.1).collect(),
        ];
        // Every legal reordering: the next action of the side to move from those it has left.
        let mut alts: Vec<(State, Vec<String>)> = Vec::new();
        let mut seen: HashSet<u64> = HashSet::new();
        let mut stack: Vec<(State, [u32; 2], Vec<String>)> = vec![(start.clone(), [0, 0], Vec::new())];
        while let Some((st, used, order)) = stack.pop() {
            if alts.len() >= 64 {
                break;
            }
            if order.len() == actions.len() {
                if st.frontier_hash() == frontier && !known[&frontier].contains(&st.hash()) && seen.insert(st.hash()) {
                    alts.push((st, order));
                }
                continue;
            }
            let side = usize::from(st.get_present().1 != first);
            for (k, a) in sides[side].iter().enumerate() {
                if used[side] >> k & 1 != 0 {
                    continue;
                }
                // The same move from the same square on another turn: rename the turn.
                let Some(rest) = a.split_once(')').map(|x| x.1) else { continue };
                let renamed = format!("(0T{}){}", st.get_present().0, rest);
                if let Some(next) = play(&st, &renamed) {
                    let mut u = used;
                    u[side] |= 1 << k;
                    let mut o = order.clone();
                    o.push(renamed);
                    stack.push((next, u, o));
                }
            }
        }
        for (alt, order) in &alts {
            for (lan, pgn) in &p.moves {
                let a = play(s, lan);
                let b = play(alt, lan);
                let why = match (&a, &b) {
                    (Some(_), None) => Some("illegal in this order".to_string()),
                    (Some(x), Some(y)) => {
                        let (ox, oy) = (outcome(x), outcome(y));
                        if ox.1 != oy.1 {
                            Some(format!("mate {} here, {} in the book's order", oy.1, ox.1))
                        } else if ox.0 != oy.0 {
                            Some(format!("check {} here, {} in the book's order", oy.0, ox.0))
                        } else if x.frontier_hash() != y.frontier_hash() {
                            Some("reaches other boards".to_string())
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(why) = why
                    && reported.insert((frontier, lan.clone()))
                {
                    flagged += 1;
                    writeln!(out, "book line {}: {} ({}): {}\n  book order: {}\n  other order: {}", p.line, pgn, lan, why, actions.join(" "), order.join(" ")).unwrap();
                }
            }
        }
    }
    writeln!(out, "{} positions checked ({} with travels or several boards skipped), {} moves that depend on the order", checked, skipped, flagged).unwrap();
}

/// `bookeval [nodes] [threads] [out.tsv] [max_secs] [depth_cap] [book_file]`: searches every
/// book position once with a fixed node budget and writes its score, best action and PV.
/// Also writes `<out>.edges.tsv` and `<out>.positions.tsv`; resumes past rows already written.
fn bookeval(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    use kairos::web::tree::{parse_lan_moves, play_action};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    let nodes: u64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(2_000_000);
    let threads: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    let path = args.get(2).cloned().unwrap_or_else(|| "docs/theory/book_evals.tsv".to_string());
    let max_secs: u64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(600);
    let depth_cap: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(30);
    let book_file = args.get(5).cloned().unwrap_or_else(|| "data/book_theory.txt".to_string());
    let text = std::fs::read_to_string(&book_file).expect("book file");
    // Positions by frontier key (the book's own key), the first state seen; edges between them.
    let mut states: HashMap<u64, State> = HashMap::new();
    let mut order: Vec<u64> = Vec::new();
    struct Edge {
        parent: u64,
        child: u64,
        tag: String,
        weight: String,
        lan: String,
        pgn: String,
    }
    let mut edges: Vec<Edge> = Vec::new();
    let mut names: HashMap<u64, String> = HashMap::new();
    // The source comment block printed before a position (the guides' notes on the line it starts).
    let mut notes: HashMap<u64, String> = HashMap::new();
    let mut pending: Vec<String> = Vec::new();
    let mut cur: Option<(u64, State)> = None;
    // The distinct histories (full hashes) that reach one frontier position: the book keys by the boards in
    // play, so these are merged, but the search of the first one does not tell about the others.
    let mut histories: HashMap<u64, std::collections::HashSet<u64>> = HashMap::new();
    let mut add = |s: &State, states: &mut HashMap<u64, State>, order: &mut Vec<u64>| -> u64 {
        let k = s.frontier_hash();
        histories.entry(k).or_default().insert(s.hash());
        if let std::collections::hash_map::Entry::Vacant(e) = states.entry(k) {
            e.insert(s.clone());
            order.push(k);
        }
        k
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            pending.clear();
        } else if let Some(c) = line.strip_prefix('#') {
            pending.push(c.trim().to_string());
        }
        if let Some(g) = line.strip_prefix("P ") {
            let s = parse_g_line(g).expect("book position");
            let k = add(&s, &mut states, &mut order);
            if !pending.is_empty() {
                notes.entry(k).or_insert_with(|| pending.join(" "));
            }
            pending.clear();
            cur = Some((k, s));
        } else if let Some(n) = line.strip_prefix("N ") {
            let (k, _) = cur.as_ref().expect("name after position");
            names.entry(*k).or_insert_with(|| n.trim().to_string());
        } else if let Some(m) = line.strip_prefix("m ") {
            let (k, s) = cur.as_ref().expect("move after position");
            let (head, pgn) = m.split_once(';').unwrap_or((m, ""));
            let mut it = head.split_whitespace();
            let tag = it.next().unwrap_or("").to_string();
            let weight = it.next().unwrap_or("0").to_string();
            let lan = it.collect::<Vec<_>>().join(" ");
            let moves = parse_lan_moves(&lan).expect("lan");
            let child = play_action(s, &moves).expect("legal book action");
            let ck = add(&child, &mut states, &mut order);
            if !edges.iter().any(|e| e.parent == *k && e.lan == lan) {
                edges.push(Edge { parent: *k, child: ck, tag, weight, lan, pgn: pgn.trim().to_string() });
            }
        }
    }
    // A line (PGN actions) from a root to every position, by breadth-first search.
    let mut children: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        children.entry(e.parent).or_default().push(i);
    }
    let is_child: std::collections::HashSet<u64> = edges.iter().map(|e| e.child).collect();
    let mut line_to: HashMap<u64, String> = HashMap::new();
    let mut queue = std::collections::VecDeque::new();
    for &k in &order {
        if !is_child.contains(&k) {
            line_to.insert(k, String::new());
            queue.push_back(k);
        }
    }
    while let Some(k) = queue.pop_front() {
        let here = line_to[&k].clone();
        for &i in children.get(&k).map(|v| v.as_slice()).unwrap_or(&[]) {
            let e = &edges[i];
            if let std::collections::hash_map::Entry::Vacant(v) = line_to.entry(e.child) {
                v.insert(if here.is_empty() { e.pgn.clone() } else { format!("{} {}", here, e.pgn) });
                queue.push_back(e.child);
            }
        }
    }
    let turn_of = |k: u64| -> (i32, bool) {
        let (t, c) = states[&k].get_present();
        (t, c)
    };
    {
        let mut f = std::fs::File::create(format!("{}.edges.tsv", path)).expect("edges file");
        writeln!(f, "parent\tchild\ttag\tweight\tlan\tpgn\tparent_line").unwrap();
        for e in &edges {
            writeln!(f, "{:016x}\t{:016x}\t{}\t{}\t{}\t{}\t{}", e.parent, e.child, e.tag, e.weight, e.lan, e.pgn, line_to.get(&e.parent).cloned().unwrap_or_default()).unwrap();
        }
        let mut f = std::fs::File::create(format!("{}.positions.tsv", path)).expect("positions file");
        writeln!(f, "key\tturn\tside\tname\tline\tnote\thistories").unwrap();
        for &k in &order {
            let (t, c) = turn_of(k);
            writeln!(f, "{:016x}\t{}\t{}\t{}\t{}\t{}\t{}", k, t, if c { "b" } else { "w" }, names.get(&k).cloned().unwrap_or_default(), line_to.get(&k).cloned().unwrap_or_default(), notes.get(&k).cloned().unwrap_or_default().replace('\t', " "), histories.get(&k).map_or(1, |h| h.len())).unwrap();
        }
    }
    let done: std::collections::HashSet<String> = std::fs::read_to_string(&path)
        .map(|t| t.lines().filter_map(|l| l.split('\t').next().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let mut todo: Vec<u64> = order.iter().copied().filter(|k| !done.contains(&format!("{:016x}", k))).collect();
    // BOOKEVAL_ONLY=<file>: only the positions whose keys (hex) are in it, one per line.
    if let Ok(only) = std::env::var("BOOKEVAL_ONLY") {
        let text = std::fs::read_to_string(only).expect("keys file");
        let keys: std::collections::HashSet<&str> = text.split_whitespace().collect();
        todo.retain(|k| keys.contains(format!("{:016x}", k).as_str()));
    }
    todo.sort_by_key(|&k| turn_of(k));
    if let Ok(n) = std::env::var("BOOKEVAL_LIMIT") {
        todo.truncate(n.parse().unwrap_or(usize::MAX));
    }
    writeln!(out, "{} positions, {} actions, {} to search ({} nodes each, {} threads)", order.len(), edges.len(), todo.len(), nodes, threads).unwrap();
    out.flush().ok();
    let file = {
        let new = !std::path::Path::new(&path).exists();
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).expect("out file");
        if new {
            writeln!(f, "key\tturn\tside\tdepth\tkind\tscore\tbest\tnodes\tsecs\tpv").unwrap();
        }
        Arc::new(Mutex::new(f))
    };
    let total = todo.len();
    let todo = Arc::new(todo);
    let states = Arc::new(states);
    let next = Arc::new(AtomicUsize::new(0));
    let t0 = Instant::now();
    let mut handles = Vec::new();
    for _ in 0..threads {
        let (todo, states, next, file) = (todo.clone(), states.clone(), next.clone(), file.clone());
        handles.push(
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn(move || {
                    let stop = AtomicBool::new(false);
                    let mut e = AlphaBeta::new();
                    e.set_option("Hash", &OptionValue::Int(64));
                    e.set_option("Threads", &OptionValue::Int(1));
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= todo.len() {
                            break;
                        }
                        let k = todo[i];
                        let s = &states[&k];
                        e.new_game();
                        let mut last = String::new();
                        let t = Instant::now();
                        let limits = Limits { depth: Some(depth_cap), nodes: Some(nodes), movetime: Some(max_secs * 1000), ..Default::default() };
                        let best = e.find_best_move(s, &limits, &stop, &mut |m| {
                            if m.contains("score ") && m.starts_with("depth ") {
                                last = m;
                            }
                        });
                        let toks: Vec<&str> = last.split_whitespace().collect();
                        let after = |key: &str, n: usize| -> String { toks.iter().position(|w| *w == key).and_then(|p| toks.get(p + n)).map(|s| s.to_string()).unwrap_or_default() };
                        let kind = after("score", 1);
                        let score = after("score", 2);
                        let pv: Vec<&str> = toks.iter().skip_while(|w| **w != "pv").skip(1).take(6).copied().collect();
                        let (tt, c) = s.get_present();
                        let line = format!(
                            "{:016x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{}",
                            k,
                            tt,
                            if c { "b" } else { "w" },
                            after("depth", 1),
                            kind,
                            score,
                            best.map(|a| kairos::web::tree::action_lan(s, &a)).unwrap_or_default(),
                            after("nodes", 1),
                            t.elapsed().as_secs_f64(),
                            pv.join(" ")
                        );
                        let mut f = file.lock().unwrap();
                        writeln!(f, "{}", line).unwrap();
                        f.flush().ok();
                        if (i + 1) % 50 == 0 {
                            eprintln!("{}/{} {:.0}s", i + 1, total, t0.elapsed().as_secs_f64());
                        }
                    }
                })
                .expect("spawn"),
        );
    }
    for h in handles {
        h.join().expect("worker");
    }
    writeln!(out, "done in {:.0}s", t0.elapsed().as_secs_f64()).unwrap();
}

/// `mate1recall <games.jsonl|positions.g>... [-n max] [-t threads]`: how often a depth-1 search
/// finds the mate in one before each checkmate game's final action, and how long it takes.
/// Env: MATE_VERIFY (engine `MateVerify`), M1_DEPTH, M1_CLOCK (ms), M1_STRIDE.
fn mate1recall(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let mut files = Vec::new();
    let (mut max, mut threads) = (usize::MAX, 8usize);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-n" => max = it.next().and_then(|v| v.parse().ok()).unwrap_or(max),
            "-t" => threads = it.next().and_then(|v| v.parse().ok()).unwrap_or(threads),
            f => files.push(f.to_string()),
        }
    }
    let stride: usize = std::env::var("M1_STRIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let k0: usize = std::env::var("M1_K").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let depth: u32 = std::env::var("M1_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(if k0 == 1 { 1 } else { 2 * k0 as u32 });
    let verify = std::env::var("MATE_VERIFY").ok();
    let clock: Option<u64> = std::env::var("M1_CLOCK").ok().and_then(|v| v.parse().ok());
    let k: usize = std::env::var("M1_K").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let mut positions: Vec<State> = Vec::new();
    let mut n = 0usize;
    'files: for f in &files {
        let text = std::fs::read_to_string(f).expect("games file");
        // A `.g` file lists positions (G lines) that have a mate in one.
        if f.ends_with(".g") {
            for line in text.lines().filter(|l| l.starts_with("G ")) {
                if positions.len() < max {
                    positions.push(parse_g_line(line).expect("G line"));
                }
            }
            continue;
        }
        for line in text.lines() {
            if positions.len() >= max {
                break 'files;
            }
            if json_field(line, "reason") != Some("checkmate") {
                continue;
            }
            n += 1;
            if !n.is_multiple_of(stride) {
                continue;
            }
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            if acts.len() < 3 {
                continue;
            }
            let Ok(mut s) = position_from_uci(pos) else { continue };
            let mut ok = true;
            // The position `k` own actions before the final mate (the winner to move).
            let keep = 2 * k - 1;
            if acts.len() < keep + 1 {
                continue;
            }
            for a in &acts[..acts.len() - keep] {
                if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                    ok = false;
                    break;
                }
            }
            // For k > 1 only positions with a forced mate in k count (the exact solver decides).
            if ok && !is_mated(&s) && (k == 1 || exact_mate(&s, k as u32).is_some()) {
                positions.push(s);
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::<(usize, bool, f64, String)>::new());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let stop = std::sync::atomic::AtomicBool::new(false);
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(16));
                e.set_option("Threads", &OptionValue::Int(1));
                if let Some(v) = &verify {
                    e.set_option("MateVerify", &OptionValue::Str(v.clone()));
                }
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(p) = positions.get(i) else { break };
                    e.new_game();
                    let t = Instant::now();
                    let mut last = String::new();
                    let limits = match clock {
                        Some(ms) => Limits { depth: Some(depth), time_left: Some(ms), increment: Some(100), ..Default::default() },
                        None => Limits { depth: Some(depth), ..Default::default() },
                    };
                    let a = e.find_best_move(p, &limits, &stop, &mut |m| last = m);
                    let secs = t.elapsed().as_secs_f64();
                    let mated = if k == 1 {
                        a.and_then(|a| p.can_apply_action(&a)).is_some_and(|q| is_mated(&q))
                    } else {
                        // the last reported score is a mate in at most k
                        last.split_whitespace().skip_while(|w| *w != "score").nth(1) == Some("mate")
                            && last.split_whitespace().skip_while(|w| *w != "score").nth(2).and_then(|n| n.parse::<i32>().ok()).is_some_and(|n| n > 0 && n as usize <= k)
                    };
                    results.lock().unwrap().push((i, mated, secs, last));
                }
            });
        }
    });
    let mut r = results.into_inner().unwrap();
    r.sort_by_key(|x| x.0);
    let missed: Vec<&(usize, bool, f64, String)> = r.iter().filter(|x| !x.1).collect();
    let mut times: Vec<f64> = r.iter().map(|x| x.2).collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| times.get(((times.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(0.0);
    writeln!(out, "positions {} | mate played {} ({:.2}%) | missed {} | time p50 {:.3}s p99 {:.3}s max {:.3}s total {:.1}s", r.len(), r.len() - missed.len(), 100.0 * (r.len() - missed.len()) as f64 / r.len().max(1) as f64, missed.len(), q(0.5), q(0.99), q(1.0), times.iter().sum::<f64>()).unwrap();
    for m in missed.iter().take(20) {
        writeln!(out, "missed #{} ({:.3}s): {}", m.0, m.2, m.3.chars().take(120).collect::<String>()).unwrap();
    }
}

/// `matescan <file.g>... [-n max] [-t threads]`: runs the root mate-in-one scan (depth 1) on each
/// position and reports whether it played a mate, what the scan reported, and the time.
/// Env as for `mate1recall`, plus M1_PLY (for jsonl games) and M1_SAVE=<path> for mated lines.
/// How games end in checkmate: the checks on the mated side in the final position, by the
/// checking piece, physical (same board) or across time/timelines, adjacent or from a distance,
/// and whether the mating action travelled.
///   matekinds games.jsonl...
fn matekinds(args: &[String], out: &mut impl Write) {
    use kairos::core::check_position::CheckPosition;
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use std::collections::BTreeMap;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let (mut games, mut mates) = (0usize, 0usize);
    for f in args {
        let text = std::fs::read_to_string(f).expect("games file");
        for line in text.lines() {
            games += 1;
            if json_field(line, "reason") != Some("checkmate") {
                continue;
            }
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let Ok(mut s) = position_from_uci(pos) else { continue };
            if apply_uci_moves(&mut s, moves).is_err() {
                continue;
            }
            mates += 1;
            let last = moves.trim_end().trim_end_matches("submit").trim_end();
            let last = &last[last.rfind("submit").map(|i| i + 6).unwrap_or(0)..];
            // A move whose destination names another board: "(0T5)b3(0T1)f7".
            let travelled = last.split_whitespace().any(|m| m.matches('(').count() > 1);
            let stm = s.get_present().1;
            let checks = CheckPosition::for_phantom(&s).checks(!stm, true);
            let mut seen = std::collections::BTreeSet::new();
            for m in &checks {
                // The phantom pass may leave the attacker's board a half-turn off: either colour's board.
                let p = [!stm, stm].iter().find_map(|&c| s.get_board_ptr(m.from.l(), m.from.t(), c).map(|b| b.get_piece(m.from.xy()))).unwrap_or(b'?') & 0x7f;
                let (dx, dy, dl, dt) = (m.to.x() - m.from.x(), m.to.y() - m.from.y(), m.to.l() - m.from.l(), m.to.t() - m.from.t());
                let dist = dx.abs().max(dy.abs()).max(dl.abs()).max(dt.abs());
                let axes = [dx, dy, dl, dt].iter().filter(|&&v| v != 0).count();
                let plane = if dl == 0 && dt == 0 { "board" } else if dl == 0 { "time" } else if dt == 0 { "timelines" } else { "time+timelines" };
                let _ = axes;
                let knight = (p as char).eq_ignore_ascii_case(&'n');
                let reach = if knight { "knight" } else if dist > 1 { "line, distant" } else { "adjacent" };
                let k = format!("{:15} {:14} {}", plane, reach, if travelled { "mating action travelled" } else { "" });
                if seen.insert(k.clone()) {
                    *kinds.entry(k).or_default() += 1;
                }
            }
            if checks.is_empty() {
                *kinds.entry("no check found".into()).or_default() += 1;
            }
        }
    }
    writeln!(out, "{} games, {} checkmates; check kinds per mate (a mate may have several):", games, mates).unwrap();
    let mut v: Vec<_> = kinds.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n) in v {
        writeln!(out, "{:6} {:5.1}%  {}", n, 100.0 * n as f64 / mates.max(1) as f64, k).unwrap();
    }
}

/// The depth the engines reached in recorded games (`depths`) by the number of active
/// timelines (and of all timelines) of the position they searched, and around the first
/// timeline a game creates.
///   depthtl games.jsonl...
fn depthtl(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use std::collections::BTreeMap;
    let mut by_active: BTreeMap<i32, (f64, usize)> = BTreeMap::new();
    let mut around: BTreeMap<i32, (f64, usize)> = BTreeMap::new();
    for f in args {
        let text = std::fs::read_to_string(f).expect("games file");
        for line in text.lines() {
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let Some(e) = line.find("\"depths\":") else { continue };
            let t = &line[e..];
            let t = &t[t.find('[').unwrap_or(0) + 1..];
            let depths: Vec<i32> = t[..t.find(']').unwrap_or(0)].split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let Ok(mut s) = position_from_uci(pos) else { continue };
            let mut active = Vec::new();
            let mut prefix = Vec::new();
            for act in moves.split("submit").map(str::trim).filter(|a| !a.is_empty()) {
                active.push(s.active_timelines() as i32);
                prefix.push(act);
                if apply_uci_moves(&mut s, &format!("{} submit", act)).is_err() {
                    break;
                }
            }
            let first = active.iter().position(|&a| a > 1);
            // DEPTHTL_SAVE=<file>: the positions searched one action before and one, five after
            // the first with two active timelines, as .g lines tagged -1, +1, +5.
            if let (Ok(path), Some(f)) = (std::env::var("DEPTHTL_SAVE"), first) {
                let mut g = String::new();
                for k in [-1i32, 1, 5] {
                    let i = f as i32 + k;
                    if i >= 0 && (i as usize) < prefix.len() {
                        let m: String = prefix[..i as usize].iter().map(|a| format!(" {} submit", a)).collect();
                        g += &format!("G {} {} moves{}
", k, pos, m);
                    }
                }
                use std::io::Write as _;
                std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap().write_all(g.as_bytes()).unwrap();
            }
            for (i, (&a, &d)) in active.iter().zip(&depths).enumerate() {
                let x = by_active.entry(a.min(9)).or_default();
                x.0 += d as f64;
                x.1 += 1;
                if let Some(f) = first {
                    let k = i as i32 - f as i32;
                    if (-6..=6).contains(&k) {
                        let y = around.entry(k).or_default();
                        y.0 += d as f64;
                        y.1 += 1;
                    }
                }
            }
        }
    }
    writeln!(out, "mean depth by active timelines (9: 9 or more):").unwrap();
    for (a, (d, n)) in &by_active {
        writeln!(out, "  {:2} {:6.2} ({} searches)", a, d / *n as f64, n).unwrap();
    }
    writeln!(out, "mean depth by actions from the first one searched with two or more active timelines:").unwrap();
    for (k, (d, n)) in &around {
        writeln!(out, "  {:+3} {:6.2} ({})", k, d / *n as f64, n).unwrap();
    }
}

fn matescan(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::{apply_uci_moves, position_from_uci};
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let mut files = Vec::new();
    let (mut max, mut threads) = (usize::MAX, 8usize);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-n" => max = it.next().and_then(|v| v.parse().ok()).unwrap_or(max),
            "-t" => threads = it.next().and_then(|v| v.parse().ok()).unwrap_or(threads),
            f => files.push(f.to_string()),
        }
    }
    let verify = std::env::var("MATE_VERIFY").ok();
    let clock: Option<u64> = std::env::var("M1_CLOCK").ok().and_then(|v| v.parse().ok());
    if std::env::var_os("MREGION_VERIFY").is_some() {
        kairos::engine::ab::REGION_VERIFY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let back: usize = std::env::var("M1_PLY").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let stride: usize = std::env::var("M1_STRIDE").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let save = std::env::var("M1_SAVE").ok();
    let mut positions: Vec<State> = Vec::new();
    let mut sources: Vec<String> = Vec::new();
    let mut n = 0usize;
    'files: for f in &files {
        let text = std::fs::read_to_string(f).expect("positions file");
        if f.ends_with(".g") {
            for line in text.lines().filter(|l| l.starts_with("G ")) {
                if positions.len() >= max {
                    break 'files;
                }
                positions.push(parse_g_line(line).expect("G line"));
                sources.push(line.to_string());
            }
            continue;
        }
        for line in text.lines() {
            if positions.len() >= max {
                break 'files;
            }
            n += 1;
            if !n.is_multiple_of(stride) {
                continue;
            }
            let (Some(pos), Some(moves)) = (json_field(line, "position"), json_field(line, "moves")) else { continue };
            let acts: Vec<&str> = moves.split(" submit").map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            if acts.len() < back + 2 {
                continue;
            }
            let Ok(mut s) = position_from_uci(pos) else { continue };
            if acts[..acts.len() - back].iter().all(|a| apply_uci_moves(&mut s, &format!("{} submit", a)).is_ok()) && !is_mated(&s) {
                positions.push(s);
                sources.push(line.to_string());
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    // (index, mate played, scan line, seconds)
    let results = std::sync::Mutex::new(Vec::<(usize, bool, String, f64)>::new());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let stop = std::sync::atomic::AtomicBool::new(false);
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(16));
                e.set_option("Threads", &OptionValue::Int(1));
                if let Some(v) = &verify {
                    e.set_option("MateVerify", &OptionValue::Str(v.clone()));
                }
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(p) = positions.get(i) else { break };
                    e.new_game();
                    let mut scan = String::new();
                    let limits = match clock {
                        Some(ms) => Limits { depth: Some(1), time_left: Some(ms), increment: Some(100), ..Default::default() },
                        None => Limits { depth: Some(1), ..Default::default() },
                    };
                    let t = Instant::now();
                    let a = e.find_best_move(p, &limits, &stop, &mut |m| {
                        if let Some(k) = m.find("mate1 ") {
                            scan = m[k + 6..].to_string();
                        }
                    });
                    let secs = t.elapsed().as_secs_f64();
                    let mated = a.and_then(|a| p.can_apply_action(&a)).is_some_and(|q| is_mated(&q));
                    results.lock().unwrap().push((i, mated, scan, secs));
                }
            });
        }
    });
    let mut r = results.into_inner().unwrap();
    r.sort_by_key(|x| x.0);
    for x in &r {
        writeln!(out, "#{} {} {:.4}s {}", x.0, if x.1 { "MATE" } else { "-" }, x.3, x.2).unwrap();
    }
    if let Some(path) = &save {
        let lines: Vec<&str> = r.iter().filter(|x| x.1).map(|x| sources[x.0].as_str()).collect();
        std::fs::write(path, lines.join("\n") + "\n").expect("M1_SAVE file");
    }
    let mates = r.iter().filter(|x| x.1).count();
    let none = r.iter().filter(|x| x.2.starts_with("none")).count();
    let partial = r.iter().filter(|x| x.2.starts_with("partial")).count();
    let unresolved: usize = r.iter().filter_map(|x| x.2.split(", ").find(|w| w.ends_with("unresolved")).and_then(|w| w.split(' ').next()?.parse::<usize>().ok())).sum();
    let mut times: Vec<f64> = r.iter().map(|x| x.3).collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| times.get(((times.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(0.0);
    write!(out, "{}", kairos::misc::prof::report()).unwrap();
    if kairos::engine::ab::REGION_VERIFY.load(std::sync::atomic::Ordering::Relaxed) {
        let st = |i: usize| kairos::engine::ab::REGION_STATS[i].load(std::sync::atomic::Ordering::Relaxed);
        writeln!(out, "regions {} | actions checked {} | broken {}", st(0), st(1), st(2)).unwrap();
    }
    writeln!(out, "positions {} | mate {} | none {} | partial {} (unresolved checks {}) | time p50 {:.4}s p90 {:.4}s p99 {:.4}s max {:.4}s total {:.2}s", r.len(), mates, none, partial, unresolved, q(0.5), q(0.9), q(0.99), q(1.0), times.iter().sum::<f64>()).unwrap();
}

/// `blendfit games.jsonl...`: per quiet position (as `NNUE_QUIET` keeps them) of games with a
/// result: active timelines, all timelines, handcrafted and NNUE evaluation (side to move's view)
/// and the result for the side to move, tab-separated, for fitting `EvalBlend` per timeline count.
/// `corrbias <labels.tsv> <games.jsonl>`: per labelled position (labels keyed by game line and
/// ply, as `nnuedata` reads them), the deep score, the engine's static evaluation (blend as in
/// play) and the correction-history keys of the corrhist5d patch with readable 5D features, as
/// TSV, to measure which keys explain the static evaluation's error.
/// `reachaudit <games.jsonl> <labels.tsv|-> <nodes> <stride> [plies]`: where a deep search's
/// line sits in the interior ordering. For every `stride`-th labelled position (with `-`: every
/// `stride`-th position from the 10th ply on), a `nodes` search gives the principal variation;
/// for each of its first `plies` actions (default 3) prints the position's id, the ply down the
/// PV, the action's rank in `node_order` without optional boards, as interior nodes enumerate
/// (-1: not among the first 6000), its rank with them (`full`), the boards the side to move
/// must play, and the action's kind.
fn reachaudit(args: &[String], out: &mut impl Write) {
    use kairos::core::variants::apply_uci_moves;
    use kairos::engine::Limits;
    let lines: Vec<String> = std::fs::read_to_string(&args[0]).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let labels: Option<std::collections::HashSet<(usize, usize)>> = (args[1] != "-").then(|| {
        std::fs::read_to_string(&args[1]).expect("labels").lines().filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let score: i32 = f.get(2)?.parse().ok()?;
            (f.get(4) != Some(&"1") && score.abs() < 20000).then_some((f[0].parse().ok()?, f[1].parse().ok()?))
        }).collect()
    });
    let nodes: u64 = args[2].parse().expect("nodes");
    let stride: usize = args[3].parse().expect("stride");
    let plies: usize = args.get(4).and_then(|x| x.parse().ok()).unwrap_or(3);
    let mut pos: Vec<(String, State)> = Vec::new();
    let mut k = 0usize;
    for (game, line) in lines.iter().enumerate() {
        let mut ply = 0;
        let _ = replay_game(line, |s, _, _| {
            ply += 1;
            let take = match &labels {
                Some(l) => l.contains(&(game, ply)),
                None => ply >= 10,
            };
            // RA_MULTI=1: only positions with two or more boards to play.
            let multi_only = std::env::var_os("RA_MULTI").is_some();
            let (amin, amax) = s.get_active_range();
            let mand = (amin..=amax).filter(|&l| s.get_timeline_end(l) == s.get_present()).count();
            if take && !s.has_phantom_check() && (!multi_only || mand >= 2) {
                if k % stride == 0 {
                    pos.push((format!("{game}:{ply}"), s.clone()));
                }
                k += 1;
            }
        });
    }
    eprintln!("{} positions", pos.len());
    let key = |a: &[String]| { let mut v = a.to_vec(); v.sort(); v.join(" ") };
    let threads = 14;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let (pos, tx) = (&pos, tx.clone());
            sc.spawn(move || {
                let mut i = tid;
                while i < pos.len() {
                    let (id, root) = &pos[i];
                    i += threads;
                    let mut e = kairos::engine::ab::AlphaBeta::new();
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    let mut last = String::new();
                    e.find_best_move(root, &Limits { nodes: Some(nodes), ..Default::default() }, &stop, &mut |m| if m.contains(" pv ") && !m.contains("bound") { last = m });
                    let Some(pv) = last.split(" pv ").nth(1) else { continue };
                    let acts: Vec<Vec<String>> = pv.split("submit").map(|a| a.split_whitespace().map(String::from).collect::<Vec<_>>()).filter(|a: &Vec<String>| !a.is_empty()).collect();
                    let mut s = root.clone();
                    let mut text = String::new();
                    for (d, act) in acts.iter().take(plies).enumerate() {
                        let player = s.get_present().1;
                        let (amin, amax) = s.get_active_range();
                        let mand = (amin..=amax).filter(|&l| s.get_timeline_end(l) == s.get_present()).count();
                        let want = key(act);
                        // The searched engine: its history orders quiet moves as the search did.
                        let e0 = &e;
                        let order = e0.node_order_with(&s, 6000, true);
                        let rank = order.iter().position(|a| key(&a.iter().map(|m| m.to_string()).collect::<Vec<_>>()) == want).map_or(-1, |r| r as i64);
                        let full = e0.node_order_with(&s, 6000, false);
                        let rank_full = full.iter().position(|a| key(&a.iter().map(|m| m.to_string()).collect::<Vec<_>>()) == want).map_or(-1, |r| r as i64);
                        let mut child = s.clone();
                        if apply_uci_moves(&mut child, &format!("{} submit", act.join(" "))).is_err() {
                            break;
                        }
                        let mv = full.iter().find(|a| key(&a.iter().map(|m| m.to_string()).collect::<Vec<_>>()) == want);
                        let (mut travel, mut branch, mut capture, mut pawn, mut king, mut optional) = (false, false, false, false, false, false);
                        if let Some(mv) = mv {
                            for m in mv.iter() {
                                let b = s.board(m.from.l(), m.from.t(), player);
                                let p = b.kind(m.from.xy());
                                pawn |= p == kairos::core::piece::PAWN_W;
                                king |= b.royal() & kairos::core::bitboard::pmask(m.from.xy()) != 0;
                                let l = m.from.l();
                                optional |= !(l >= amin && l <= amax && s.get_timeline_end(l) == s.get_present());
                                if m.from.tl() != m.to.tl() {
                                    travel = true;
                                    branch |= s.get_timeline_end(m.to.l()) != (m.to.t(), player);
                                }
                                let tb = s.board(m.to.l(), m.to.t(), player);
                                capture |= tb.hostile(player) & kairos::core::bitboard::pmask(m.to.xy()) != 0;
                            }
                        }
                        let check = child.has_phantom_check();
                        // Each move's rank in its board's own order: the order of first appearance
                        // of that board's moves in the best-first enumeration. A star action has
                        // at most one move off its board's first.
                        let mut ranks: Vec<String> = Vec::new();
                        let mut off = 0;
                        if act.len() > 1 {
                            for m in act {
                                let board = &m[..m.find(')').map_or(0, |i| i + 1)];
                                let mut seen: Vec<String> = Vec::new();
                                for a in order.iter() {
                                    for x in a.iter().map(|x| x.to_string()) {
                                        if x.starts_with(board) && !seen.contains(&x) {
                                            seen.push(x);
                                        }
                                    }
                                }
                                let r = seen.iter().position(|x| x == m).map_or(-1, |r| r as i64);
                                off += (r != 0) as usize;
                                ranks.push(r.to_string());
                            }
                        }
                        let star = act.len() > 1 && off <= 1;
                        text.push_str(&format!("{id}\t{d}\t{rank}\t{rank_full}\t{mand}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", act.len(), travel as u8, branch as u8, capture as u8, check as u8, pawn as u8, king as u8, optional as u8, mv.is_some() as u8, ranks.join(","), star as u8, act.join(" ")));
                        s = child;
                    }
                    let _ = tx.send(text);
                }
            });
        }
        drop(tx);
        writeln!(out, "id\tply\trank\trank_full\tmand\tmoves\ttravel\tbranch\tcapture\tcheck\tpawn\tking\toptional\tfound\tboard_ranks\tstar\taction").unwrap();
        for t in rx {
            out.write_all(t.as_bytes()).unwrap();
            out.flush().unwrap();
        }
    });
}

fn corrbias(args: &[String], out: &mut impl Write) {
    let labels: std::collections::HashMap<(usize, usize), i32> = std::fs::read_to_string(&args[0])
        .expect("labels")
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let mate = f.get(4) == Some(&"1");
            let score: i32 = f.get(2)?.parse().ok()?;
            (!mate && score.abs() < 20000).then_some(((f[0].parse().ok()?, f[1].parse().ok()?), score))
        })
        .collect();
    let lines: Vec<String> = std::fs::read_to_string(&args[1]).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let threads = 14;
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(256);
    fn mix(k: u64, x: u64) -> u64 {
        let k = (k ^ x).wrapping_mul(0xbf58476d1ce4e5b9);
        k ^ (k >> 29)
    }
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let (lines, tx, labels) = (&lines, tx.clone(), &labels);
            sc.spawn(move || {
                let mut e = kairos::engine::ab::AlphaBeta::new();
                let mut g = tid;
                while g < lines.len() {
                    let game = g;
                    g += threads;
                    let mut ply = 0;
                    let mut text = String::new();
                    let _ = replay_game(&lines[game], |s, _, _| {
                        ply += 1;
                        let Some(&deep) = labels.get(&(game, ply)) else { return };
                        let (h, n) = e.eval_parts(s);
                        let stat = n.map_or(h, |n| (h * 25 + n * 75) / 100);
                        let (amin, amax) = s.get_active_range();
                        let (lmin, lmax) = s.get_lines_range();
                        let (pt, pc) = s.get_present();
                        let mut k = [0x9e3779b97f4a7c15u64, 0x6a09e667f3bcc909, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1];
                        k[3] = mix(mix(k[3], (amin as u64) << 32 | amax as u32 as u64), (lmin as u64) << 32 | lmax as u32 as u64);
                        let mut lags = String::new();
                        let (mut roy_w, mut roy_b) = (0u32, 0u32);
                        for l in amin..=amax {
                            let (t, c) = s.get_timeline_end(l);
                            let b = s.board(l, t, c);
                            let (w, bl) = (b.white(), b.black());
                            let pawns = b.lpawn();
                            let line = l as u64;
                            k[0] = mix(mix(mix(k[0], pawns & w), pawns & bl), line);
                            for (i, own) in [(1, w), (2, bl)] {
                                let pieces = own & !pawns;
                                k[i] = mix(mix(mix(mix(k[i], pieces), pieces & b.sliding()), pieces & b.lknight()), line);
                            }
                            let lag = ((pt * 2 + pc as i32) - (t * 2 + c as i32)).clamp(-3, 3);
                            lags.push_str(&lag.to_string());
                            lags.push(',');
                            k[3] = mix(k[3], (lag + 4) as u64);
                            k[4] = mix(mix(mix(k[4], b.royal() & w), b.royal() & bl), line);
                            roy_w += (b.royal() & w).count_ones();
                            roy_b += (b.royal() & bl).count_ones();
                        }
                        text.push_str(&format!(
                            "{deep}\t{stat}\t{h}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{amin}\t{amax}\t{lmin}\t{lmax}\t{lags}\t{roy_w}\t{roy_b}\t{game}\t{ply}\n",
                            n.unwrap_or(h), pc as u8, k[0], k[1], k[2], k[3], k[4]
                        ));
                    });
                    if !text.is_empty() && tx.send(text).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        writeln!(out, "deep\tstatic\thce\tnn\tblack\tk_pawn\tk_npw\tk_npb\tk_shape\tk_royal\tamin\tamax\tlmin\tlmax\tlags\troy_w\troy_b\tgame\tply").unwrap();
        for t in rx {
            out.write_all(t.as_bytes()).unwrap();
        }
    });
}

/// `corrsim <dump dir>`: replays the correction-history learning events an instrumented
/// corrhist5d build logged (CORR_DUMP) and scores settings prequentially (each event predicted
/// before it updates the tables, as in the search). An event bounds the true value (lower when
/// the node raised alpha, upper on a fail low): the loss counts only misses on the side the
/// bound vouches for, capped at 3000.
fn corrsim(args: &[String], out: &mut impl Write) {
    const SLOTS: usize = 1 << 14;
    #[derive(Clone, Copy)]
    struct Ev {
        raw: i32,
        best: i32,
        raised: bool,
        depth: i32,
        keys: [u32; 5],
    }
    let mut runs: Vec<Vec<Ev>> = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&args[0]).expect("dir").filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).expect("read");
        let mut v = Vec::new();
        for l in text.lines() {
            let x: Vec<i64> = l.split('\t').filter_map(|t| t.parse().ok()).collect();
            if x.len() < 10 {
                continue;
            }
            let keys = std::array::from_fn(|i| (x[5 + i] as usize - i * 2 * SLOTS) as u32);
            v.push(Ev { raw: x[0] as i32, best: x[1] as i32, raised: x[2] != 0, depth: x[3] as i32, keys });
        }
        runs.push(v);
    }
    let n: usize = runs.iter().map(|r| r.len()).sum();
    writeln!(out, "{} runs, {} events", runs.len(), n).unwrap();
    struct Cfg {
        name: String,
        weight: [i64; 5],
        share: [i64; 5],
        limit: i64,
        mul: (i64, i64),
        cap: i64,
    }
    let sim = |c: &Cfg| -> f64 {
        let (mut loss, mut base) = (0f64, 0f64);
        for r in &runs {
            let mut corr = vec![[0i64; 2 * SLOTS]; 5];
            for e in r {
                let pred: i64 = (0..5).map(|i| corr[i][e.keys[i] as usize] * c.weight[i]).sum::<i64>() / c.limit;
                let ev = e.raw as i64 + pred;
                let (best, raw) = (e.best as i64, e.raw as i64);
                let (m, m0) = if e.raised { ((best - ev).max(0), (best - raw).max(0)) } else { ((ev - best).max(0), (raw - best).max(0)) };
                loss += (m.min(3000) as f64).powi(2);
                base += (m0.min(3000) as f64).powi(2);
                if (best > ev) != e.raised {
                    continue;
                }
                let b = ((best - ev) * e.depth as i64 * if e.raised { c.mul.0 } else { c.mul.1 } / 128).clamp(-c.cap, c.cap);
                for i in 0..5 {
                    if c.weight[i] == 0 {
                        continue;
                    }
                    let bi = b * c.share[i] / 128;
                    let h = &mut corr[i][e.keys[i] as usize];
                    *h = (*h + bi - *h * bi.abs() / c.limit).clamp(-c.limit, c.limit);
                }
            }
        }
        1.0 - loss / base
    };
    let pw = [60i64, 50, 50, 80, 60];
    let ps = [128i64, 179, 179, 128, 144];
    let names = ["pawn", "np_w", "np_b", "shape", "royal"];
    let cfg = |name: String, weight: [i64; 5], share: [i64; 5]| Cfg { name, weight, share, limit: 1024, mul: (12, 19), cap: 256 };
    let mut best = (f64::MIN, String::new(), [0i64; 5]);
    let report = |c: Cfg, best: &mut (f64, String, [i64; 5]), out: &mut dyn Write| {
        let g = sim(&c);
        writeln!(out, "{:48} gain {:+.4}", c.name, g).unwrap();
        out.flush().unwrap();
        if g > best.0 {
            *best = (g, c.name.clone(), c.weight);
        }
    };
    for m in [1i64, 2, 4, 8, 16, 32] {
        report(cfg(format!("patch weights x{m}"), pw.map(|w| w * m), ps), &mut best, out);
    }
    let w = best.2;
    for i in 0..5 {
        let mut w2 = w;
        w2[i] = 0;
        report(cfg(format!("best without {}", names[i]), w2, ps), &mut best, out);
    }
    let w = best.2;
    for i in 0..5 {
        for f in [2i64, 4] {
            let mut w2 = w;
            w2[i] *= f;
            report(cfg(format!("best with {} x{f}", names[i]), w2, ps), &mut best, out);
        }
    }
    let w = best.2;
    for i in 0..5 {
        let mut w2 = w;
        w2[i] /= 2;
        report(cfg(format!("best with {} halved", names[i]), w2, ps), &mut best, out);
    }
    let w = best.2;
    report(cfg("best, equal shares".into(), w, [128; 5]), &mut best, out);
    for (a, b) in [(6i64, 10i64), (24, 38), (48, 76)] {
        let mut c = cfg(format!("best, bonus {a}/{b}"), w, ps);
        c.mul = (a, b);
        report(c, &mut best, out);
    }
    for cap in [128i64, 512] {
        let mut c = cfg(format!("best, bonus cap {cap}"), w, ps);
        c.cap = cap;
        report(c, &mut best, out);
    }
    writeln!(out, "best: {:+.4} {} weights {:?}", best.0, best.1, best.2).unwrap();
    // Coordinate descent from the best weights with equal shares and a 128 bonus cap.
    let mut c = Cfg { name: "descent".into(), weight: best.2, share: [128; 5], limit: 1024, mul: (12, 19), cap: 128 };
    let mut g = sim(&c);
    for round in 0..3 {
        for p in 0..8 {
            for f in [7i64, 14] {
                let mut t = Cfg { name: String::new(), ..c };
                match p {
                    0..=4 => t.weight[p] = (t.weight[p] * f / 10).max(1),
                    5 => t.cap = (t.cap * f / 10).max(8),
                    6 => t.mul.0 = (t.mul.0 * f / 10).max(1),
                    _ => t.mul.1 = (t.mul.1 * f / 10).max(1),
                }
                let gt = sim(&t);
                if gt > g + 0.0005 {
                    g = gt;
                    c = t;
                }
            }
        }
        writeln!(out, "round {round}: gain {g:+.4} weights {:?} cap {} bonus {}/{}", c.weight, c.cap, c.mul.0, c.mul.1).unwrap();
        out.flush().unwrap();
    }
}

fn blendfit(args: &[String], out: &mut impl Write) {
    use kairos::engine::hce;
    let mut lines: Vec<String> = Vec::new();
    for f in args {
        let text = std::fs::read_to_string(f).expect("games");
        lines.extend(text.lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    let local_vals = kairos::engine::local::values_from(&hce::tuned_weights()[hce::fi::MAT_A..hce::fi::MAT_A + 10]);
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(256);
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let (lines, tx, local_vals) = (&lines, tx.clone(), &local_vals);
            sc.spawn(move || {
                let mut e = kairos::engine::ab::AlphaBeta::new();
                let mut g = tid;
                while g < lines.len() {
                    let line = &lines[g];
                    g += threads;
                    if json_field(line, "reason").is_some_and(|r| r.starts_with("action limit")) {
                        continue;
                    }
                    let mut rows: Vec<(usize, usize, i32, i32, bool)> = Vec::new();
                    let Some(white) = replay_game(line, |s, _, played| {
                        if s.has_phantom_check() || !is_quiet(s, played, local_vals) {
                            return;
                        }
                        let (h, n) = e.eval_parts(s);
                        let (lo, hi) = s.get_lines_range();
                        rows.push((s.active_timelines(), (hi - lo + 1) as usize, h, n.unwrap_or(h), s.get_present().1));
                    }) else {
                        continue;
                    };
                    let mut text = String::new();
                    for (a, t, h, n, black) in rows {
                        let r = if black { 1.0 - white } else { white };
                        text.push_str(&format!("{}	{}	{}	{}	{}
", a, t, h, n, r));
                    }
                    if tx.send(text).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        for t in rx {
            out.write_all(t.as_bytes()).unwrap();
        }
    });
}


/// A sampling profiler for one thread without ETW or admin rights: a helper thread suspends the
/// target about every half millisecond, copies its registers and the top of its stack, resumes
/// it, and unwinds the copy with the x64 unwind tables (nothing that takes a lock runs while the
/// target is suspended: it may hold the heap lock). Reports self time per function, inclusive
/// time, and the engine functions that call system code (the allocator, memmove). Build with
/// `--profile profiling` for function names.
#[cfg(all(windows, target_arch = "x86_64"))]
mod sampler {
    use std::collections::{HashMap, HashSet};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    type Handle = *mut c_void;
    #[repr(C, align(16))]
    struct Context([u8; 1232]);
    impl Context {
        fn get(&self, off: usize) -> u64 {
            u64::from_le_bytes(self.0[off..off + 8].try_into().unwrap())
        }
        fn set(&mut self, off: usize, v: u64) {
            self.0[off..off + 8].copy_from_slice(&v.to_le_bytes());
        }
    }
    const RSP: usize = 0x98;
    const RBP: usize = 0xA0;
    const RIP: usize = 0xF8;
    #[repr(C)]
    struct SymbolInfo {
        size_of_struct: u32,
        type_index: u32,
        reserved: [u64; 2],
        index: u32,
        size: u32,
        mod_base: u64,
        flags: u32,
        value: u64,
        address: u64,
        register: u32,
        scope: u32,
        tag: u32,
        name_len: u32,
        max_name_len: u32,
        name: [u8; 512],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
        fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
        fn SuspendThread(h: Handle) -> u32;
        fn ResumeThread(h: Handle) -> u32;
        fn GetThreadContext(h: Handle, c: *mut Context) -> i32;
        fn GetCurrentProcess() -> Handle;
        fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, history: *mut c_void) -> *mut c_void;
        fn RtlVirtualUnwind(kind: u32, base: u64, pc: u64, entry: *mut c_void, ctx: *mut Context, handler_data: *mut *mut c_void, frame: *mut u64, ptrs: *mut c_void) -> *mut c_void;
    }
    #[link(name = "dbghelp")]
    unsafe extern "system" {
        fn SymInitialize(p: Handle, path: *const u8, invade: i32) -> i32;
        fn SymFromAddr(p: Handle, addr: u64, disp: *mut u64, sym: *mut SymbolInfo) -> i32;
        fn SymGetLineFromAddr64(p: Handle, addr: u64, disp: *mut u32, line: *mut Line64) -> i32;
    }
    #[repr(C)]
    struct Line64 {
        size_of_struct: u32,
        key: *mut c_void,
        line: u32,
        file: *const u8,
        address: u64,
    }
    const THREAD_ALL_ACCESS: u32 = 0x1F_FFFF;
    const CONTEXT_FULL: u32 = 0x0010_000B;
    const STACK_COPY: usize = 1 << 16;
    const MAX_FRAMES: usize = 32;

    pub struct Sampler {
        stop: Arc<AtomicBool>,
        handle: std::thread::JoinHandle<Vec<Vec<u64>>>,
    }

    impl Sampler {
        /// Start sampling the calling thread.
        pub fn start() -> Sampler {
            let id = unsafe { GetCurrentThreadId() };
            let (mut low, mut high) = (0usize, 0usize);
            unsafe { GetCurrentThreadStackLimits(&mut low, &mut high) };
            let stop = Arc::new(AtomicBool::new(false));
            let st = stop.clone();
            let handle = std::thread::spawn(move || {
                let h = unsafe { OpenThread(THREAD_ALL_ACCESS, 0, id) };
                let mut stacks: Vec<Vec<u64>> = Vec::with_capacity(1 << 16);
                let mut ctx = Box::new(Context([0; 1232]));
                let mut copy = vec![0u8; STACK_COPY];
                while !st.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_micros(500));
                    // Only copies while the target is suspended.
                    let (ok, rsp, len) = unsafe {
                        if SuspendThread(h) == u32::MAX {
                            continue;
                        }
                        ctx.0[0x30..0x34].copy_from_slice(&CONTEXT_FULL.to_le_bytes());
                        let ok = GetThreadContext(h, &mut *ctx) != 0;
                        let rsp = ctx.get(RSP) as usize;
                        let len = if ok && rsp >= low && rsp < high { (high - rsp).min(STACK_COPY) } else { 0 };
                        if len > 0 {
                            std::ptr::copy_nonoverlapping(rsp as *const u8, copy.as_mut_ptr(), len);
                        }
                        ResumeThread(h);
                        (ok, rsp, len)
                    };
                    if ok {
                        stacks.push(unwind(&mut ctx, rsp, &copy[..len]));
                    }
                }
                stacks
            });
            Sampler { stop, handle }
        }

        /// Stop and report the `top` functions: self, inclusive, and system code by caller.
        pub fn finish(self, top: usize) -> String {
            self.stop.store(true, Ordering::Relaxed);
            let stacks = self.handle.join().unwrap();
            let p = unsafe { GetCurrentProcess() };
            // The PDB is next to the executable.
            let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_string_lossy().into_owned())).unwrap_or_default();
            let path = std::ffi::CString::new(dir).unwrap_or_default();
            unsafe { SymInitialize(p, path.as_ptr() as *const u8, 1) };
            let mut names: HashMap<u64, String> = HashMap::new();
            let mut name = |addr: u64| -> String {
                names
                    .entry(addr)
                    .or_insert_with(|| {
                        let mut sym: Box<SymbolInfo> = Box::new(unsafe { std::mem::zeroed() });
                        sym.size_of_struct = 88;
                        sym.max_name_len = 512;
                        let mut disp = 0u64;
                        if unsafe { SymFromAddr(p, addr, &mut disp, &mut *sym) } != 0 {
                            String::from_utf8_lossy(&sym.name[..(sym.name_len as usize).min(512)]).into_owned()
                        } else {
                            "?".into()
                        }
                    })
                    .clone()
            };
            let total = stacks.len().max(1) as f64;
            // SAMPLE_LINES=<name part>: the self samples of matching functions by source line.
            let mut lines: HashMap<String, u32> = HashMap::new();
            let want = std::env::var("SAMPLE_LINES").ok();
            // SAMPLE_UNDER=<name part>: samples inside a matching function, by the function it
            // called (its line there with SAMPLE_LINES unset).
            let mut under: HashMap<String, u32> = HashMap::new();
            let under_fn = std::env::var("SAMPLE_UNDER").ok();
            let mut selfs: HashMap<String, u32> = HashMap::new();
            let mut incl: HashMap<String, u32> = HashMap::new();
            let mut sys: HashMap<String, u32> = HashMap::new();
            for st in &stacks {
                // Return addresses point after the call: name the call itself.
                let fns: Vec<String> = st.iter().enumerate().map(|(i, &a)| name(if i == 0 { a } else { a - 1 })).collect();
                if let Some(f) = fns.first() {
                    *selfs.entry(f.clone()).or_default() += 1;
                    if want.as_deref().is_some_and(|w| f.contains(w)) {
                        let mut l: Line64 = unsafe { std::mem::zeroed() };
                        l.size_of_struct = std::mem::size_of::<Line64>() as u32;
                        let mut d = 0u32;
                        let key = if unsafe { SymGetLineFromAddr64(p, st[0], &mut d, &mut l) } != 0 {
                            let file = unsafe { std::ffi::CStr::from_ptr(l.file as *const std::ffi::c_char) }.to_string_lossy().into_owned();
                            format!("{}:{}", file.rsplit(['\\', '/']).next().unwrap_or(&file), l.line)
                        } else {
                            "?".into()
                        };
                        *lines.entry(key).or_default() += 1;
                    }
                    if !f.contains("::") {
                        if let Some(c) = fns.iter().find(|g| g.starts_with("kairos::") || g.starts_with("ktools::")) {
                            *sys.entry(format!("{} <- {}", f, c)).or_default() += 1;
                        }
                    }
                }
                if let Some(w) = under_fn.as_deref()
                    && let Some(k) = fns.iter().rposition(|f| f.contains(w)) {
                        let callee = if k == 0 { "(self)".to_string() } else { fns[k - 1].clone() };
                        *under.entry(callee).or_default() += 1;
                    }
                let mut seen = HashSet::new();
                for f in &fns {
                    if seen.insert(f.as_str()) {
                        *incl.entry(f.clone()).or_default() += 1;
                    }
                }
            }
            let list = |m: HashMap<String, u32>, title: &str| -> String {
                let mut v: Vec<_> = m.into_iter().collect();
                v.sort_by(|a, b| b.1.cmp(&a.1));
                let mut s = format!("{}:\n", title);
                for (n, c) in v.into_iter().take(top) {
                    s += &format!("  {:5.1}%  {}\n", 100.0 * c as f64 / total, n);
                }
                s
            };
            format!("samples {}\n{}{}{}{}{}", stacks.len(), list(selfs, "self"), list(incl, "inclusive"), list(sys, "system code by first engine caller"), list(lines, "self lines of SAMPLE_LINES"), list(under, "callees of SAMPLE_UNDER (outermost match)"))
        }
    }

    /// Return addresses of the stack copied from `rsp` (`copy`), innermost first, unwinding from
    /// `ctx` with its stack registers moved onto the copy.
    fn unwind(ctx: &mut Context, rsp: usize, copy: &[u8]) -> Vec<u64> {
        let base = copy.as_ptr() as u64;
        let delta = base.wrapping_sub(rsp as u64);
        let (sp, bp) = (ctx.get(RSP), ctx.get(RBP));
        ctx.set(RSP, sp.wrapping_add(delta));
        if bp >= rsp as u64 && bp < rsp as u64 + copy.len() as u64 {
            ctx.set(RBP, bp.wrapping_add(delta));
        }
        let (lo, hi) = (base, base + copy.len() as u64);
        let mut out = Vec::with_capacity(MAX_FRAMES);
        for _ in 0..MAX_FRAMES {
            let pc = ctx.get(RIP);
            if pc == 0 {
                break;
            }
            out.push(pc);
            let sp = ctx.get(RSP);
            if sp < lo || sp + 8 > hi {
                break;
            }
            let mut image = 0u64;
            let fe = unsafe { RtlLookupFunctionEntry(pc, &mut image, std::ptr::null_mut()) };
            if fe.is_null() {
                // A leaf function: the return address is on top of the stack.
                ctx.set(RIP, unsafe { *(sp as *const u64) });
                ctx.set(RSP, sp + 8);
            } else {
                let (mut hd, mut ef) = (std::ptr::null_mut(), 0u64);
                unsafe { RtlVirtualUnwind(0, image, pc, fe, ctx, &mut hd, &mut ef, std::ptr::null_mut()) };
            }
            let sp2 = ctx.get(RSP);
            if sp2 < lo || sp2 > hi {
                break;
            }
        }
        out
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod sampler {
    pub struct Sampler;
    impl Sampler {
        pub fn start() -> Sampler {
            Sampler
        }
        pub fn finish(self, _top: usize) -> String {
            "sampling profiler: Windows x86-64 only
".into()
        }
    }
}

/// `leafgen out-prefix roots leaves nodes label_nodes games.jsonl...`: `nnuedata` records of quiet
/// positions quiescence evaluated in searches from game positions, each labelled by its own search.
/// The records' game number is the root's. Mates are labelled +-20000. `.xc`: the cross checks.
fn leafgen(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::{AlphaBeta, LEAVES, TREE};
    use kairos::engine::{hce, nnue, Limits, OptionValue};
    let v = |i: usize| args[i].parse::<usize>().unwrap();
    let (n, leaves, nodes, lab) = (v(1), v(2), v(3), v(4));
    let mut all: Vec<String> = Vec::new();
    for f in &args[5..] {
        all.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let step = (all.len() / n).max(1);
    // LEAF_ALL: positions with captures pending too; the record's game is then negative and its
    // ply field holds the gain quiescence adds (`train.py` adds it to the network's output).
    let quiet = std::env::var_os("LEAF_ALL").is_none();
    // LEAF_TL: only positions with at least this many active timelines (roots and leaves).
    let least: i32 = std::env::var("LEAF_TL").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    // LEAF_ROOT_MAX, LEAF_LEVEL: roots with at most this many active timelines, and scored within this in their game.
    let most: i32 = std::env::var("LEAF_ROOT_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(99);
    let level: i32 = std::env::var("LEAF_LEVEL").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let active = |s: &State| { let (a, z) = s.get_active_range(); z - a + 1 };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let open = |e: &str| std::io::BufWriter::new(std::fs::File::create(format!("{}.{e}", args[0])).unwrap());
    let sink = std::sync::Mutex::new((open("rec"), open("idx"), open("brd"), open("ft1"), open("rel"), [0u64; 4], open("xc"), open("lnk"), open("bnd")));
    let cap: f64 = std::env::var("LEAF_SECONDS").ok().and_then(|v| v.parse().ok()).unwrap_or(f64::MAX);
    let t0 = Instant::now();
    // LEAF_TREE=n: also up to n quiet positions each labelling search scored itself, with their
    // bounds in <prefix>.bnd (0 own search or exact, 1 at least, 2 at most; plus 4 x depth).
    let tree: usize = std::env::var("LEAF_TREE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    // LEAF_FILTER="nodes points": only positions where a search of so many nodes moves the static win
    // chance by so many points get their label (the ones the network misjudges).
    let filter: Option<(u64, f64)> = std::env::var("LEAF_FILTER").ok().and_then(|v| { let (a, b) = v.split_once(' ')?; Some((a.parse().ok()?, b.parse().ok()?)) });
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get());
    // A minute past the time limit whatever is written is kept and the rest given up (one search
    // of a huge position can go on for hours).
    let working = std::sync::atomic::AtomicUsize::new(threads.min(13));
    std::thread::scope(|sc| { sc.spawn(|| while working.load(std::sync::atomic::Ordering::Relaxed) > 0 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if t0.elapsed().as_secs_f64() > cap + 60.0 {
            let mut o = sink.lock().unwrap();
            let o = &mut *o;
            for w in [&mut o.0, &mut o.1, &mut o.2, &mut o.3, &mut o.4, &mut o.6, &mut o.7, &mut o.8] { w.flush().unwrap(); }
            eprintln!("{} records -> {}.* (gave up on stuck searches)", o.5[0], args[0]);
            std::process::exit(0);
        }
    }); for _ in 0..threads.min(13) {
        let (all, next, sink, working) = (&all, &next, &sink, &working);
        std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let vals = kairos::engine::local::values_from(&hce::tuned_weights()[hce::fi::MAT_A..hce::fi::MAT_A + 10]);
            let vals1 = kairos::engine::local::values_lone(&hce::tuned_weights());
            let mut cache = nnue::Cache::new();
            loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if k >= n || k * step >= all.len() || t0.elapsed().as_secs_f64() > cap { break; }
                let mut st = Vec::new();
                let _ = replay_game(&all[k * step], |s, ev, _| st.push((s.clone(), ev)));
                if st.len() < 6 { continue; }
                let z = (k as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
                st.pop();
                st.drain(..2);
                st.retain(|(s, ev)| active(s) >= least && active(s) <= most && (level == 0 || ev.is_some_and(|e| e.abs() <= level)));
                if st.is_empty() { continue; }
                let root = st[(z >> 20) as usize % st.len()].0.clone();
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(16));
                e.set_option("MateVerify", &OptionValue::Int(3));
                LEAVES.with_borrow_mut(|l| { *l = Default::default(); l.cap = if quiet { leaves * 3 } else { leaves }; l.rng = z | 1; });
                e.find_best_move(&root, &Limits { nodes: Some(nodes as u64), ..Default::default() }, &stop, &mut |_| {});
                let got = LEAVES.with_borrow_mut(|l| { l.cap = 0; std::mem::take(&mut l.got) });
                if e.last_score().abs() > 20000 { continue; }
                let mut kept = 0;
                for (s, ..) in got {
                    if kept >= leaves { break; }
                    if active(&s) < least { continue; }
                    let p = s.get_present();
                    let (a, z) = s.get_active_range();
                    let h = s.get_board_size().1;
                    let g: i32 = (a..=z).filter(|&l| s.get_timeline_end(l) == p).map(|l| kairos::engine::local::capture_gain(s.board(l, p.0, p.1), p.1, h, &vals)).sum();
                    if quiet && g > 0 { continue; }
                    // What quiescence adds to the static evaluation here (as in `qsearch_inner`).
                    let lone = a == z && s.get_board_size() == (8, 8);
                    let lv = if lone { &vals1 } else { &vals };
                    let g: i32 = (a..=z).filter(|&l| s.get_timeline_end(l) == p).map(|l| kairos::engine::local::capture_gain(s.board(l, p.0, p.1), p.1, h, lv)).sum();
                    let gain = match z - a + 1 { _ if lone => g * 3 / 2, 2 => g * 7 / 4, 3 | 4 => g * 3 / 2, _ => g * 5 / 4 };
                    // (And what the static evaluation adds to the network: `present_behind`, `locked`.)
                    let Some(nn) = e.eval_parts(&s).1 else { continue };
                    let add = gain + e.eval_of(&s) - nn;
                    kept += 1;
                    if let Some((few, points)) = filter {
                        let win = |v: i32| 1.0 / (1.0 + (-v.clamp(-20000, 20000) as f64 / 4350.0).exp());
                        if e.find_best_move(&s, &Limits { nodes: Some(few), ..Default::default() }, &stop, &mut |_| {}).is_none() { continue; }
                        if (win(e.last_score()) - win(nn + add)).abs() < points / 100.0 { continue; }
                    }
                    TREE.with_borrow_mut(|t| { *t = Default::default(); t.cap = tree * 4; t.rng = z as u64 ^ s.hash() | 1; });
                    let found = e.find_best_move(&s, &Limits { nodes: Some(lab as u64), ..Default::default() }, &stop, &mut |_| {}).is_some();
                    let inner = TREE.with_borrow_mut(|t| { t.cap = 0; t.keys.clear(); std::mem::take(&mut t.got) });
                    if !found { continue; }
                    let mut rows = vec![(s, 0u8, e.last_score(), add)];
                    for (s, d, b, v) in inner {
                        if rows.len() > tree { break; }
                        let p = s.get_present();
                        let (x, y) = s.get_active_range();
                        if (x..=y).filter(|&l| s.get_timeline_end(l) == p).map(|l| kairos::engine::local::capture_gain(s.board(l, p.0, p.1), p.1, s.get_board_size().1, &vals)).sum::<i32>() > 0 { continue; }
                        let Some(nn) = e.eval_parts(&s).1 else { continue };
                        let add = e.eval_of(&s) - nn;
                        rows.push((s, b + 4 * d.min(31) as u8, v, add));
                    }
                    for (s, bnd, score, add) in rows {
                    let p = s.get_present();
                    let score = score.clamp(-20000, 20000) as f32;
                    let sd = hce::sides(&s);
                    let dense = nnue::dense(&sd, &s);
                    let mut fb = [0u16; nnue::MAX_BOARD_FEATURES];
                    let boards: Vec<(u8, u8, Vec<u16>)> = nnue::boards(&s).map(|bi| { let n = nnue::board_features(bi.board, h, p.1, &mut fb); (bi.role, nnue::linked(&s, &bi).map_or(255, |(line, back)| (line * 8 + back) as u8), fb[..n].to_vec()) }).collect();
                    let cross = nnue::embedded().expect("net").cross_of(&s, &sd, &mut cache);
                    let mut rf = Vec::new(); nnue::relation_features(&s, &mut rf); let mut o = sink.lock().unwrap();
                    let (rec, idx, brd, ftr, rel, c, xc, lnk, bn) = &mut *o;
                    bn.write_all(&[bnd]).unwrap();
                    for x in &cross { xc.write_all(&(*x as i16).to_le_bytes()).unwrap(); }
                    for x in [score, f32::NAN, if quiet { k as f32 } else { -1.0 - k as f32 }, if quiet { kept as f32 } else { add as f32 }] { rec.write_all(&x.to_le_bytes()).unwrap(); }
                    for x in &dense { rec.write_all(&x.to_le_bytes()).unwrap(); }
                    idx.write_all(&c[1].to_le_bytes()).unwrap();
                    idx.write_all(&c[3].to_le_bytes()).unwrap(); for x in &rf { rel.write_all(&x.to_le_bytes()).unwrap(); } c[3] += rf.len() as u64;
                    for (role, place, f) in &boards {
                        lnk.write_all(&[*place]).unwrap();
                        brd.write_all(&(c[0] as u32).to_le_bytes()).unwrap();
                        brd.write_all(&(*role as u16 | (h as u16) << 8).to_le_bytes()).unwrap();
                        brd.write_all(&(f.len() as u16).to_le_bytes()).unwrap();
                        brd.write_all(&c[2].to_le_bytes()).unwrap();
                        for x in f { ftr.write_all(&x.to_le_bytes()).unwrap(); }
                        c[2] += f.len() as u64;
                        c[1] += 1;
                    }
                    c[0] += 1;
                    }
                }
            }
            working.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }).unwrap();
    } });
    let mut o = sink.into_inner().unwrap();
    for w in [&mut o.0, &mut o.1, &mut o.2, &mut o.3, &mut o.4, &mut o.6, &mut o.7, &mut o.8] { w.flush().unwrap(); }
    writeln!(out, "{} records -> {}.*", o.5[0], args[0]).unwrap();
}

/// `missprobe missed.jsonl n maxnodes off,off,...`: the position after the loser's move, searched to
/// the depth its mate needed with some rules switched off. Rows: index, left, off, mate seen, nodes, depth done.
fn missprobe(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::{AlphaBeta, OFF};
    use kairos::engine::{Limits, OptionValue};
    let text = std::fs::read_to_string(&args[0]).expect("file");
    let all: Vec<&str> = text.lines().collect();
    let (n, cap) = (args[1].parse::<usize>().unwrap(), args[2].parse::<u64>().unwrap());
    let extra: i32 = args.get(4).map_or(0, |x| x.parse().unwrap());
    let step = (all.len() / n).max(1);
    let int = |l: &str, k: &str| l.rsplit(&format!("\"{k}\": ")).next().unwrap().split([',', '}']).next().unwrap().trim().parse::<i32>().unwrap();
    for off in args[3].split(',') {
        OFF.store(off.parse().unwrap(), std::sync::atomic::Ordering::Relaxed);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let sink = std::sync::Mutex::new(Vec::<String>::new());
        std::thread::scope(|sc| for _ in 0..12 {
            let (all, next, sink) = (&all, &next, &sink);
            std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || {
                let stop = std::sync::atomic::AtomicBool::new(false);
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if k >= n || k * step >= all.len() { break; }
                    let l = all[k * step];
                    let (at, left) = (int(l, "at") as usize, int(l, "left"));
                    let mut st = Vec::new();
                    let _ = replay_game(l, |s, _, _| st.push(s.clone()));
                    let Some(s) = st.get(at + 1) else { continue };
                    let mut e = AlphaBeta::new();
                    e.set_option("Hash", &OptionValue::Int(32));
                    let mut last = (0u64, 0i32);
                    e.find_best_move(s, &Limits { nodes: Some(cap), depth: Some((left + extra) as _), ..Default::default() }, &stop, &mut |i| {
                        let get = |k: &str| i.split_whitespace().skip_while(|w| *w != k).nth(1).and_then(|w| w.parse::<u64>().ok());
                        if let (Some(d), Some(n)) = (get("depth"), get("nodes")) { last = (n, d as i32); }
                    });
                    sink.lock().unwrap().push(format!("{k}\t{left}\t{off}\t{}\t{}\t{}", (e.last_score() >= 90000000 || e.last_proven() && e.last_score() > 0) as u8, last.0, last.1));
                }
            }).unwrap();
        });
        for l in sink.into_inner().unwrap() { writeln!(out, "{l}").unwrap(); }
    }
}

/// `weak games.jsonl per_bucket nodes deep_nodes`: how much the action chosen with `nodes` gives away
/// by searches of `deep_nodes`, on undecided game positions with 1, 2, 3-4 and 5+ active timelines: the
/// action, the deep search's own, and both looked at deeply from the position after them.
fn weak(args: &[String]) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let text = std::fs::read_to_string(&args[0]).expect("file");
    let (n, nodes, deep) = (args[1].parse::<usize>().unwrap(), args[2].parse::<u64>().unwrap(), args[3].parse::<u64>().unwrap());
    let (mut jobs, mut have) = (Vec::new(), [0usize; 4]);
    for (g, l) in text.lines().enumerate().skip(700) {
        let mut st = Vec::new();
        replay_game(l, |s, ev, _| st.push((s.clone(), ev)));
        let want = (0..4).min_by_key(|&b| have[b]).unwrap();
        let fit: Vec<usize> = (6..st.len()).filter(|&i| {
            let (a, y) = st[i].0.get_active_range();
            (match y - a + 1 { 1 => 0, 2 => 1, 3 | 4 => 2, _ => 3 }) == want && st[i].1.is_some_and(|e| e.abs() < 7200)
        }).collect();
        if fit.is_empty() { continue; }
        let z = (g as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
        let i = fit[(z >> 20) as usize % fit.len()];
        have[want] += 1;
        jobs.push((want, g, i, st[i].0.clone()));
        if have.iter().all(|&h| h >= n) { break; }
    }
    // (Hardest first, so that no long one runs alone at the end.)
    jobs.sort_by_key(|j| std::cmp::Reverse(j.0));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sink = std::sync::Mutex::new(());
    std::thread::scope(|sc| for _ in 0..12 {
        let (jobs, next, sink) = (&jobs, &next, &sink);
        std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let run = |s: &State, nodes: u64| {
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(192));
                let mut last = String::new();
                let a = e.find_best_move(s, &Limits { nodes: Some(nodes), ..Default::default() }, &stop, &mut |x| if x.contains(" score ") && !x.contains("bound") { last = x });
                let w: Vec<&str> = last.split_whitespace().skip_while(|x| *x != "score").collect();
                let v = match w[..] {
                    ["score", "cp", c, ..] => 1.0 / (1.0 + 3f64.powf(-c.parse::<f64>().unwrap() / 100.0)),
                    ["score", "mate", m, ..] => if m.starts_with('-') { 0.0 } else { 1.0 },
                    _ => f64::NAN,
                };
                (a, v, last)
            };
            loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if k >= jobs.len() { break; }
                let (b, g, i, s) = &jobs[k];
                let (Some(a), va, la) = run(s, nodes) else { continue };
                let (Some(d), vd, ld) = run(s, deep) else { continue };
                let after = |x: &_| s.can_apply_action(x).map_or(f64::NAN, |q| 1.0 - run(&q, deep).1);
                let (pa, pd) = if a == d { (vd, vd) } else { (after(&a), after(&d)) };
                let _one = sink.lock().unwrap();
                eprintln!("{b}\t{g}\t{i}\t{}\t{va:.4}\t{vd:.4}\t{pa:.4}\t{pd:.4}\t{la}\t{ld}", (a == d) as u8);
            }
        }).unwrap();
    });
}

/// `swings games.jsonl per_bucket nodes`: the score after each finished depth on game positions with
/// 1, 2, 3-4 and 5+ active timelines. Rows: bucket, game, ply, then depth:score:move.
fn swings(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{Limits, OptionValue};
    let text = std::fs::read_to_string(&args[0]).expect("file");
    let all: Vec<&str> = text.lines().collect();
    let (n, nodes) = (args[1].parse::<usize>().unwrap(), args[2].parse::<u64>().unwrap());
    let mut jobs = Vec::new();
    let mut have = [0usize; 4];
    for (g, l) in all.iter().enumerate() {
        let mut st = Vec::new();
        let res = replay_game(l, |s, ev, _| st.push((s.clone(), ev)));
        let by_boards = std::env::var_os("SW_BOARDS").is_some();
        let mut z = (g as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
        let want = (0..4).min_by_key(|&b| have[b]).unwrap();
        let fit: Vec<usize> = (4..st.len()).filter(|&i| {
            let (a, y) = st[i].0.get_active_range();
            let b = if by_boards { let p = st[i].0.get_present(); let k = (a..=y).filter(|&l| st[i].0.get_timeline_end(l) == p).count(); if a == y { 0 } else { k.clamp(1, 3) } } else { match y - a + 1 { 1 => 0, 2 => 1, 3 | 4 => 2, _ => 3 } };
            b == want && st[i].1.is_some_and(|e| e.abs() < 9600)
        }).collect();
        if fit.is_empty() { continue; }
        z ^= z >> 29;
        let i = fit[z as usize % fit.len()];
        have[want] += 1;
        jobs.push((want, g, i, st[i].0.clone(), res.map_or(f32::NAN, |r| if (st[i].0.get_present().1) { 1.0 - r } else { r })));
        if have.iter().all(|&h| h >= n) { break; }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sink = std::sync::Mutex::new(Vec::<String>::new());
    std::thread::scope(|sc| for _ in 0..12 {
        let (jobs, next, sink) = (&jobs, &next, &sink);
        std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if k >= jobs.len() { break; }
                let (b, g, i, s, r) = &jobs[k];
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(64));
                let mut rows = Vec::new();
                e.set_option("MateVerify", &OptionValue::Int(3));
                if let Ok(f) = std::env::var("SW_NET") { e.set_option("EvalFile", &OptionValue::Str(f)); }
                e.find_best_move(s, &Limits { nodes: Some(nodes), ..Default::default() }, &stop, &mut |x| rows.push(x));
                sink.lock().unwrap().push(format!("{b}\t{g}\t{i}\tresult {r} static {}|{}", e.eval_of(s), rows.join("|")));
            }
        }).unwrap();
    });
    for l in sink.into_inner().unwrap() { writeln!(out, "{l}").unwrap(); }
}

/// `hardgen out-prefix nodes start_nodes games.jsonl`: games played to the end from hard positions: one
/// of a recorded game (three times out of four with 3+ active timelines), then a playable action the
/// engine did not choose (a travel where one is playable, twice out of three). Records as `nnuedata`'s
/// (score, result, -1 - game, what the engine adds to the net), quiet positions after that action only;
/// `.td`: how the game went on (lambda HARD_TDL, .95), per record. `.sta`, per game: game, timelines,
/// kind (0 plain, 1 travel to a latest board, 2 a new timeline), turns back, active timelines after it, score
/// before it, after it (both at start_nodes, the mover's view), the mover's result, plies, plies till the score left +-1.00.
fn hardgen(args: &[String], out: &mut impl Write) {
    use kairos::engine::ab::AlphaBeta;
    use kairos::engine::{hce, nnue, Limits, OptionValue};
    let (nodes, start_nodes) = (args[1].parse::<u64>().unwrap(), args[2].parse::<u64>().unwrap());
    let text = std::fs::read_to_string(&args[3]).expect("games");
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let env = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (cap, tdl) = (env("LEAF_SECONDS", f64::MAX), env("HARD_TDL", 0.95) as f32);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let open = |e: &str| std::io::BufWriter::new(std::fs::File::create(format!("{}.{e}", args[0])).unwrap());
    let sink = std::sync::Mutex::new((open("rec"), open("idx"), open("brd"), open("ft1"), open("rel"), [0u64; 4], open("xc"), open("lnk"), open("td"), open("sta")));
    let t0 = Instant::now();
    let threads = std::thread::available_parallelism().map_or(1, |x| x.get()).min(13);
    let working = std::sync::atomic::AtomicUsize::new(threads);
    std::thread::scope(|sc| { sc.spawn(|| while working.load(std::sync::atomic::Ordering::Relaxed) > 0 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if t0.elapsed().as_secs_f64() > cap + 90.0 {
            let mut o = sink.lock().unwrap();
            let o = &mut *o;
            for w in [&mut o.0, &mut o.1, &mut o.2, &mut o.3, &mut o.4, &mut o.6, &mut o.7, &mut o.8, &mut o.9] { w.flush().unwrap(); }
            std::process::exit(0);
        }
    }); for _ in 0..threads {
        let (all, next, sink, working) = (&all, &next, &sink, &working);
        std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(sc, move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let vals = kairos::engine::local::values_from(&hce::tuned_weights()[hce::fi::MAT_A..hce::fi::MAT_A + 10]);
            let mut cache = nnue::Cache::new();
            let lines = |s: &State| { let (a, y) = s.get_active_range(); y - a + 1 };
            let win = |x: f32| 1.0 / (1.0 + (-x / 4350.0).exp());
            loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if t0.elapsed().as_secs_f64() > cap || k >= all.len() * 8 { break; }
                let mut z = (k as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15) | 1;
                let mut rnd = |n: usize| { z ^= z << 13; z ^= z >> 7; z ^= z << 17; (z >> 11) as usize % n.max(1) };
                for _ in 0..4 { rnd(2); }
                let mut st = Vec::new();
                let _ = replay_game(all[k % all.len()], |s, ev, _| st.push((s.clone(), ev)));
                let many = rnd(4) > 0;
                let fit: Vec<usize> = (3..st.len()).filter(|&i| st[i].1.is_some_and(|e| e.abs() < 9600) && (!many || lines(&st[i].0) >= 3)).collect();
                if fit.is_empty() { continue; }
                let root = st[fit[rnd(fit.len())]].0.clone();
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(16));
                e.set_option("MateVerify", &OptionValue::Int(3)); // (the mate-in-one scan before depth 1 takes up to a second without a clock)
                let Some(best) = e.find_best_move(&root, &Limits { nodes: Some(start_nodes), ..Default::default() }, &stop, &mut |_| {}) else { continue };
                let before = e.last_score();
                if before.abs() > 12000 { continue; }
                let chosen: Vec<_> = best.moves().iter().map(|m| (m.fm.from.0, m.fm.to.0)).collect();
                let order = e.node_order(&root, 600);
                let jumps = |a: &kairos::core::action::MoveSeq| a.iter().any(|m| m.from.tl() != m.to.tl());
                let want = rnd(3) > 0;
                let pool: Vec<_> = if want { order.iter().filter(|a| jumps(a)).collect() } else { order.iter().take(40).filter(|a| !jumps(a)).collect() };
                let low = if want { (before - 14400).max(-16000) } else { before - 7200 };
                let mut start = None;
                for t in 0..14 {
                    let _ = t;
                    if pool.is_empty() { break; }
                    let a = pool[rnd(pool.len())];
                    if a.iter().map(|m| (m.from.0, m.to.0)).eq(chosen.iter().copied()) { continue; }
                    let mut b = root.clone();
                    if !a.iter().all(|m| b.apply_move::<false>(*m)) || !b.submit::<false>() { continue; }
                    e.new_game();
                    if e.find_best_move(&b, &Limits { nodes: Some(start_nodes / 8), ..Default::default() }, &stop, &mut |_| {}).is_none() || -e.last_score() < low { continue; }
                    e.new_game();
                    if e.find_best_move(&b, &Limits { nodes: Some(start_nodes), ..Default::default() }, &stop, &mut |_| {}).is_none() || -e.last_score() < low { continue; }
                    let made = b.get_lines_range() != root.get_lines_range();
                    let back = a.iter().filter(|m| m.from.tl() != m.to.tl()).map(|m| root.get_timeline_end(m.to.l()).0 - m.to.t()).max().unwrap_or(0);
                    start = Some((b, if made { 2 } else if jumps(a) { 1 } else { 0 }, back, -e.last_score()));
                    if std::env::var_os("HARD_DRY").is_some() {
                        // The start alone: `.why`: game, score before and after, then per move of the action
                        // kind, taken kind, from line/turn/boards behind the newest, to line/turn, active lines.
                        let (b2, _) = (&start.as_ref().unwrap().0, ());
                        let (p, (x, y)) = (root.get_present(), root.get_active_range());
                        let mut q = root.clone();
                        let mut t = format!("{k}\t{before}\t{}\t{}\t{}\t{x}\t{y}\t{}", start.as_ref().unwrap().3, b2.has_phantom_check() as u8, p.0, mover_boards(&root));
                        for m in a.iter() {
                            let (fl, ft, tl, tt) = (m.from.l(), m.from.t(), m.to.l(), m.to.t());
                            let c = p.1;
                            let (ka, kb) = (q.board(fl, ft, c).kind(m.from.xy()), q.board(tl, tt, c).kind(m.to.xy()));
                            t += &format!("\t{ka:?},{kb:?},{fl},{ft},{tl},{tt},{}", (root.get_timeline_end(tl) == (tt, c)) as u8);
                            q.apply_move::<false>(*m);
                        }
                        let mut o = sink.lock().unwrap();
                        writeln!(o.9, "{t}").unwrap();
                        start = None;
                    }
                    break;
                }
                let Some((mut s, kind, back, after)) = start else { continue };
                let mover = root.get_present().1;
                let after_lines = lines(&s);
                e.new_game();
                // Played on: (position, the side to move's score).
                let mut game: Vec<(State, f32)> = Vec::new();
                let (mut sure, mut res) = (0, f32::NAN); // (res: White's result)
                for _ in 0..160 {
                    let white = !s.get_present().1;
                    let n = nodes * (80 + rnd(41) as u64) / 100;
                    let Some(act) = e.find_best_move(&s, &Limits { nodes: Some(n), ..Default::default() }, &stop, &mut |_| {}) else {
                        res = if s.has_phantom_check() { if white { 0.0 } else { 1.0 } } else { 0.5 };
                        break;
                    };
                    let v = e.last_score();
                    if v.abs() > 20000 && e.last_proven() { res = if (v > 0) == white { 1.0 } else { 0.0 }; break; }
                    game.push((s.clone(), v.clamp(-40000, 40000) as f32));
                    sure = if v.abs() > 24000 { sure + 1 } else { 0 };
                    if sure >= 4 { res = if (v > 0) == white { 1.0 } else { 0.0 }; break; }
                    let mut ok = true;
                    for em in act.moves() {
                        let Some(nm) = s.normalize_promotion(*em) else { ok = false; break };
                        ok &= s.apply_ext::<false>(nm);
                    }
                    if !ok || !s.submit::<false>() { break; }
                }
                if game.is_empty() { continue; }
                // How each position's game went on, White's view.
                let w = |i: usize| { let q = win(game[i].1); if game[i].0.get_present().1 { 1.0 - q } else { q } };
                let mut g = vec![0f32; game.len()];
                let mut ahead = if res.is_nan() { w(game.len() - 1) } else { res };
                for i in (0..game.len()).rev() {
                    g[i] = ahead;
                    ahead = (1.0 - tdl) * w(i) + tdl * ahead;
                }
                let open_plies = game.iter().position(|x| x.1.abs() > 4800.0).unwrap_or(game.len());
                let mut rows = Vec::new();
                for (i, (s, v)) in game.iter().enumerate() {
                    let p = s.get_present();
                    let (x, y) = s.get_active_range();
                    if s.has_phantom_check() || (x..=y).filter(|&l| s.get_timeline_end(l) == p).map(|l| kairos::engine::local::capture_gain(s.board(l, p.0, p.1), p.1, s.get_board_size().1, &vals)).sum::<i32>() > 0 { continue; }
                    let Some(nn) = e.eval_parts(s).1 else { continue };
                    let add = e.eval_of(s) - nn;
                    if add.abs() > 12000 { continue; }
                    let h = s.get_board_size().1;
                    let sd = hce::sides(s);
                    let dense = nnue::dense(&sd, s);
                    let mut fb = [0u16; nnue::MAX_BOARD_FEATURES];
                    let boards: Vec<(u8, u8, Vec<u16>)> = nnue::boards(s).map(|bi| { let n = nnue::board_features(bi.board, h, p.1, &mut fb); (bi.role, nnue::linked(s, &bi).map_or(255, |(line, back)| (line * 8 + back) as u8), fb[..n].to_vec()) }).collect();
                    let cross = nnue::embedded().expect("net").cross_of(s, &sd, &mut cache);
                    let mut rf = Vec::new(); nnue::relation_features(s, &mut rf);
                    let side = |x: f32| if p.1 { 1.0 - x } else { x };
                    rows.push(([if v.abs() > 20000.0 { f32::NAN } else { *v }, side(res), -1.0 - k as f32, add as f32], side(g[i]), dense, boards, cross, rf, h));
                }
                let mut o = sink.lock().unwrap();
                let (rec, idx, brd, ftr, rel, c, xc, lnk, td, sta) = &mut *o;
                let mres = if mover { 1.0 - res } else { res };
                writeln!(sta, "{k}\t{}\t{kind}\t{back}\t{after_lines}\t{before}\t{after}\t{mres}\t{}\t{open_plies}", lines(&root), game.len()).unwrap();
                for (head, g, dense, boards, cross, rf, h) in rows {
                    td.write_all(&g.to_le_bytes()).unwrap();
                    for x in &cross { xc.write_all(&(*x as i16).to_le_bytes()).unwrap(); }
                    for x in head { rec.write_all(&x.to_le_bytes()).unwrap(); }
                    for x in &dense { rec.write_all(&x.to_le_bytes()).unwrap(); }
                    idx.write_all(&c[1].to_le_bytes()).unwrap();
                    idx.write_all(&c[3].to_le_bytes()).unwrap();
                    for x in &rf { rel.write_all(&x.to_le_bytes()).unwrap(); }
                    c[3] += rf.len() as u64;
                    for (role, place, f) in &boards {
                        lnk.write_all(&[*place]).unwrap();
                        brd.write_all(&(c[0] as u32).to_le_bytes()).unwrap();
                        brd.write_all(&(*role as u16 | (h as u16) << 8).to_le_bytes()).unwrap();
                        brd.write_all(&(f.len() as u16).to_le_bytes()).unwrap();
                        brd.write_all(&c[2].to_le_bytes()).unwrap();
                        for x in f { ftr.write_all(&x.to_le_bytes()).unwrap(); }
                        c[2] += f.len() as u64;
                        c[1] += 1;
                    }
                    c[0] += 1;
                }
            }
            working.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }).unwrap();
    } });
    let mut o = sink.into_inner().unwrap();
    for w in [&mut o.0, &mut o.1, &mut o.2, &mut o.3, &mut o.4, &mut o.6, &mut o.7, &mut o.8, &mut o.9] { w.flush().unwrap(); }
    writeln!(out, "{} records -> {}.*", o.5[0], args[0]).unwrap();
}

/// Boards the side to move must play on.
fn mover_boards(s: &State) -> usize {
    let (p, (x, y)) = (s.get_present(), s.get_active_range());
    (x..=y).filter(|&l| s.get_timeline_end(l) == p).count()
}
