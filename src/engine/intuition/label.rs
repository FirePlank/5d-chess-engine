//! Training data for the intuition network: positions picked from archived games (`pick`) and
//! labelled by deep searches (`label`): the position's own value and, for every legal board
//! move, the value of the best action that plays it (a restricted root search).

use crate::core::action::FullMove;
use crate::core::bitboard::marked_pos;
use crate::core::state::State;
use crate::core::variants::{apply_uci_moves, position_from_uci};
use crate::core::vec4::Vec4;
use crate::core::action::MoveSeq;
use crate::engine::ab::AlphaBeta;
use crate::engine::{Limits, OptionValue};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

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

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn str_hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Win probability of an internal (non-mate) score for the side it belongs to.
pub fn win_prob(internal: i32, timelines: usize) -> f64 {
    if internal.abs() >= 20000 {
        return if internal > 0 { 1.0 } else { 0.0 };
    }
    let cp = internal as f64 * 100.0 / crate::engine::display_scale(timelines);
    1.0 / (1.0 + 3f64.powf(-cp / 100.0))
}

/// Every pseudo-legal board move of the side to move: each piece on a playable board's last
/// board, every destination (physical and through time). Moves no legal action plays are
/// found by the restricted search (it returns no action).
pub fn board_moves(s: &State) -> Vec<FullMove> {
    let c = s.player();
    let mut out = Vec::new();
    let mut ml = Vec::new();
    for l in s.get_timeline_status().playable() {
        let (t, _) = s.get_timeline_end(l);
        let b = s.board(l, t, c);
        for src in marked_pos(b.friendly(c) & !b.wall()) {
            let p = Vec4::from_xy(src, Vec4::new(0, 0, t, l));
            ml.clear();
            s.multiverse().gen_moves(p, c, &mut ml);
            for &(q0, bb) in &ml {
                for dst in marked_pos(bb) {
                    out.push(FullMove::new(p, Vec4::from_xy(dst, q0)));
                }
            }
        }
    }
    out
}

/// A game record's engine positions: (start position, actions before it, recorded score for
/// the side to move in internal units or None).
fn game_positions(line: &str) -> Option<(String, Vec<String>, Vec<Option<i32>>, usize)> {
    if json_field(line, "reason").is_some_and(|r| r.starts_with("protocol")) {
        return None;
    }
    let pos = json_field(line, "position")?.to_string();
    let moves = json_field(line, "moves")?;
    let acts_n = moves.split(" submit").filter(|x| !x.trim().is_empty()).count();
    // Games without scores (site games): every position, unscored.
    let mut evs: Vec<Option<i32>> = match line.find("\"evals\":") {
        Some(e) => {
            let t = &line[e + 8..];
            let t = &t[t.find('[')? + 1..t.find(']')?];
            t.split(',').map(|x| x.trim().parse().ok()).collect()
        }
        None => vec![None; acts_n],
    };
    if let Some(scale) = json_field(line, "eval_scale").and_then(|x| x.parse::<f64>().ok()) {
        evs = evs.into_iter().map(|e| e.map(|v| (v as f64 * scale / 100.0).round() as i32)).collect();
    }
    if let Some(e) = line.find("\"pv_played\":[") {
        let t = &line[e + 13..];
        for (ev, played) in evs.iter_mut().zip(t[..t.find(']').unwrap_or(0)].split(',')) {
            if played.trim() == "0" {
                *ev = None;
            }
        }
    }
    let acts: Vec<String> = moves.split(" submit").map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if evs.is_empty() || acts.len() < evs.len() {
        return None;
    }
    let opening = acts.len() - evs.len();
    Some((pos, acts, evs, opening))
}

/// `intpick out.jsonl seed games.jsonl...`: positions to label. Per game, the position before the
/// largest swing of the recorded scores (the mover's win chance by its own search against its
/// opponent's next search differing by 0.25 or more), plus one position at random; 8x8 only,
/// no repeats of a position (hash). Each line: id, split ("train", "hold": 3% of games, "ohold":
/// every game of 3% of openings, keyed by the first 8 actions), swing, position and actions.
pub fn pick(args: &[String], out: &mut impl Write) {
    let seed: u64 = args[1].parse().expect("seed");
    let mut lines: Vec<String> = Vec::new();
    for f in &args[2..] {
        lines.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    let every: Option<usize> = std::env::var("INT_EVERY").ok().and_then(|x| x.parse().ok());
    let picked: Vec<Vec<(u64, String)>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|tid| {
                let lines = &lines;
                sc.spawn(move || {
                    let mut res = Vec::new();
                    let mut g = tid;
                    while g < lines.len() {
                        let line = &lines[g];
                        g += threads;
                        let Some((pos, acts, evs, opening)) = game_positions(line) else { continue };
                        let Ok(mut s) = position_from_uci(&pos) else { continue };
                        if s.get_board_size() != (8, 8) {
                            continue;
                        }
                        let okey = str_hash(&acts[..acts.len().min(8)].join(" "));
                        let gkey = mix(str_hash(line) ^ seed);
                        let split = if mix(okey ^ seed ^ 0x5eed) % 100 < 3 {
                            "ohold"
                        } else if gkey % 100 < 3 {
                            "hold"
                        } else {
                            "train"
                        };
                        // Swing of engine position i: own win chance vs 1 - the opponent's next.
                        let mut states: Vec<(u64, usize)> = Vec::new();
                        let mut best_swing = (0.0f64, usize::MAX);
                        let mut ok = true;
                        for (i, a) in acts.iter().enumerate() {
                            if i >= opening {
                                let k = i - opening;
                                let tl = { let (a, b) = s.get_lines_range(); (b - a + 1) as usize };
                                if let (Some(e0), Some(Some(e1))) = (evs[k], evs.get(k + 1))
                                    && e0.abs() < 20000 && e1.abs() < 20000 {
                                        let sw = (win_prob(e0, tl) - (1.0 - win_prob(*e1, tl))).abs();
                                        if sw >= 0.25 && sw > best_swing.0 {
                                            best_swing = (sw, k);
                                        }
                                    }
                                states.push((s.hash(), i));
                            }
                            if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                                ok = false;
                                break;
                            }
                        }
                        if !ok || states.is_empty() {
                            continue;
                        }
                        let r = mix(gkey) as usize % states.len();
                        let mut chosen = vec![(r, 0.0)];
                        // INT_EVERY=k: every k-th position as well (site games: few, all wanted).
                        if let Some(k) = every {
                            chosen = (0..states.len()).filter(|i| (i + r) % k == 0).map(|i| (i, 0.0)).collect();
                        }
                        if best_swing.1 != usize::MAX && best_swing.1 != r {
                            chosen.push((best_swing.1, best_swing.0));
                        }
                        for (k, sw) in chosen {
                            let (h, i) = states[k];
                            let id = format!("{:016x}", h);
                            res.push((h, format!(
                                "{{\"id\":\"{}\",\"split\":\"{}\",\"okey\":\"{:016x}\",\"swing\":{:.3},\"ply\":{},\"position\":\"{}\",\"moves\":\"{}\"}}",
                                id, split, okey, sw, i, pos, acts[..i].join(" submit ") + if i > 0 { " submit" } else { "" }
                            )));
                        }
                    }
                    res
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut seen = std::collections::HashSet::new();
    let mut text = String::new();
    let (mut n, mut dup) = (0, 0);
    for (h, l) in picked.into_iter().flatten() {
        if !seen.insert(h) {
            dup += 1;
            continue;
        }
        text.push_str(&l);
        text.push('\n');
        n += 1;
    }
    std::fs::write(&args[0], text).expect("write");
    writeln!(out, "{} positions from {} games ({} repeats dropped) -> {}", n, lines.len(), dup, args[0]).unwrap();
}

/// The state of a pick line.
pub fn pick_state(line: &str) -> Option<State> {
    let mut s = position_from_uci(json_field(line, "position")?).ok()?;
    apply_uci_moves(&mut s, json_field(line, "moves")?).ok()?;
    Some(s)
}

/// `intlabel picks.jsonl out.tsv move_nodes,top,deep_nodes,pos_nodes [shard shards threads
/// max_seconds]`: per picked position (lines with index % shards == shard): a `pos_nodes` search
/// of the position, then for each board move of its root actions (`AlphaBeta::root_actions`) a
/// `move_nodes` search of the actions playing it, the best `top` of them again at `deep_nodes`
/// (one table per position). Rows: index, id, score, depth, proven, root actions, nodes, best
/// action, then `move score depth proven tier` per move, tab separated (scores internal, side
/// to move's view). Written as each position finishes; none is started after `max_seconds`.
pub fn label(args: &[String], out: &mut impl Write) {
    let text = std::fs::read_to_string(&args[0]).expect("picks");
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut budget = args[2].split(',').map(|x| x.parse::<u64>().expect("nodes"));
    let (move_nodes, top, deep_nodes, pos_nodes) = (budget.next().unwrap(), budget.next().unwrap() as usize, budget.next().unwrap(), budget.next().unwrap());
    let n = |i: usize, d: usize| args.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
    let (shard, shards) = (n(3, 0), n(4, 1));
    let threads = n(5, std::thread::available_parallelism().map_or(1, |x| x.get()));
    let max_seconds = n(6, 0) as f64;
    let mine: Vec<usize> = (0..lines.len()).filter(|i| i % shards == shard).collect();
    let next = AtomicUsize::new(0);
    let t0 = Instant::now();
    let sink = std::sync::Mutex::new(std::fs::File::create(&args[1]).expect("create labels"));
    let done = AtomicUsize::new(0);
    let total_nodes = std::sync::atomic::AtomicU64::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            let (lines, mine, next, sink, done, total_nodes) = (&lines, &mine, &next, &sink, &done, &total_nodes);
            sc.spawn(move || {
                let stop = AtomicBool::new(false);
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(32));
                // A fixed scan of mates in one (an analysis would spend up to a second on it per search).
                e.set_option("MateVerify", &OptionValue::Str("counted".into()));
                loop {
                    if max_seconds > 0.0 && t0.elapsed().as_secs_f64() > max_seconds {
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&li) = mine.get(k) else { break };
                    let line = lines[li];
                    let Some(s) = pick_state(line) else { continue };
                    let id = json_field(line, "id").unwrap_or("-");
                    if std::env::var_os("INT_DEBUG").is_some() {
                        eprintln!("{} state {:.1}s", li, t0.elapsed().as_secs_f64());
                    }
                    e.new_game();
                    let mut info = String::new();
                    let limits = Limits { nodes: Some(pos_nodes), ..Default::default() };
                    let Some(best) = e.find_best_move(&s, &limits, &stop, &mut |m| if m.starts_with("depth ") { info = m }) else { continue };
                    let depth = |info: &str| -> i32 { info.split_whitespace().skip_while(|w| *w != "depth").nth(1).and_then(|d| d.parse().ok()).unwrap_or(0) };
                    let mut nodes = e.last_search_nodes();
                    if std::env::var_os("INT_DEBUG").is_some() {
                        eprintln!("{} position {} nodes {:.1}s", li, nodes, t0.elapsed().as_secs_f64());
                    }
                    let best_s: Vec<String> = best.moves().iter().map(|m| m.to_string()).collect();
                    let mut row = format!("{}\t{}\t{}\t{}\t{}\t", li, id, e.last_score(), depth(&info), e.last_proven() as u8);
                    let mut cols = String::new();
                    // A lost position that is proven lost: every move loses, nothing to rank.
                    let lost = e.last_proven() && e.last_score() <= -20000;
                    let roots = if lost { Vec::new() } else { e.root_actions(&s) };
                    let mut moves: Vec<FullMove> = Vec::new();
                    for a in &roots {
                        for m in a.iter() {
                            if !moves.contains(m) {
                                moves.push(*m);
                            }
                        }
                    }
                    // Every move at `move_nodes`, then the best `top` again at `deep_nodes`.
                    let mut res: Vec<(FullMove, i32, i32, bool, u8)> = Vec::new();
                    let mut run = |e: &mut AlphaBeta, m: FullMove, n: u64| -> Option<(i32, i32, bool)> {
                        let acts: Vec<MoveSeq> = roots.iter().filter(|a| a.iter().any(|x| *x == m)).cloned().collect();
                        e.set_root_actions(Some(acts));
                        let mut info = String::new();
                        let limits = Limits { nodes: Some(n), ..Default::default() };
                        let r = e.find_best_move(&s, &limits, &stop, &mut |x| if x.starts_with("depth ") { info = x });
                        nodes += e.last_search_nodes();
                        r.map(|_| (e.last_score(), depth(&info), e.last_proven()))
                    };
                    for m in moves {
                        if let Some((sc, d, p)) = run(&mut e, m, move_nodes) {
                            res.push((m, sc, d, p, 1));
                        }
                    }
                    let mut order: Vec<usize> = (0..res.len()).collect();
                    order.sort_by_key(|&i| -res[i].1);
                    for &i in order.iter().take(top) {
                        if res[i].3 {
                            continue;
                        }
                        if let Some((sc, d, p)) = run(&mut e, res[i].0, deep_nodes) {
                            res[i] = (res[i].0, sc, d, p, 2);
                        }
                    }
                    for (m, sc, d, p, tier) in &res {
                        cols.push_str(&format!("\t{} {} {} {} {}", m, sc, d, *p as u8, tier));
                    }
                    e.set_root_actions(None);
                    row = format!("{}{}\t", row, roots.len());
                    row.push_str(&format!("{}\t{}{}\n", nodes, best_s.join(" "), cols));
                    total_nodes.fetch_add(nodes, Ordering::Relaxed);
                    let mut f = sink.lock().unwrap();
                    f.write_all(row.as_bytes()).expect("write labels");
                    f.flush().expect("write labels");
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    let (secs, n) = (t0.elapsed().as_secs_f64(), done.into_inner());
    writeln!(
        out,
        "{} positions of {} in {:.1}s ({:.2} s per position per thread, {} threads, {:.0} knps per thread)",
        n,
        mine.len(),
        secs,
        secs * threads as f64 / n.max(1) as f64,
        threads,
        total_nodes.into_inner() as f64 / secs / threads as f64 / 1000.0
    )
    .unwrap();
}
