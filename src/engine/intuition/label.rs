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
                    let limits = Limits { nodes: Some(pos_nodes), movetime: Some(120_000), ..Default::default() };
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
                        let limits = Limits { nodes: Some(n), movetime: Some(30_000), ..Default::default() };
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

/// `intexport out_prefix picks.jsonl rows.tsv...`: training arrays for scripts/intuition/train.py
/// from `intlabel` rows (matched to their picks by id): `out.pos` (32 bytes per position),
/// `out.tok` (8 bytes per token), `out.mov` (20 bytes per labelled move), `out.ids`.
/// INT_HUMAN=<picks>: positions with those ids are flagged as from site games.
pub fn export(args: &[String], out: &mut impl Write) {
    use super::tokens::{encode, TOKEN_FIELDS};
    use crate::core::action::ExtMove;
    let prefix = &args[0];
    let picks = std::fs::read_to_string(&args[1]).expect("picks");
    let mut by_id: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    for l in picks.lines() {
        if let Some(id) = json_field(l, "id") {
            by_id.insert(id, l);
        }
    }
    let human: std::collections::HashSet<String> = std::env::var("INT_HUMAN")
        .ok()
        .map(|p| std::fs::read_to_string(p).expect("human picks").lines().filter_map(|l| json_field(l, "id").map(String::from)).collect())
        .unwrap_or_default();
    let mut rows: Vec<String> = Vec::new();
    for f in &args[2..] {
        rows.extend(std::fs::read_to_string(f).expect("rows").lines().filter(|l| !l.is_empty()).map(String::from));
    }
    let threads = 14;
    type Part = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<String>);
    let parts: Vec<Vec<(usize, Part)>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|tid| {
                let (rows, by_id, human) = (&rows, &by_id, &human);
                sc.spawn(move || {
                    let mut res = Vec::new();
                    let mut i = tid;
                    while i < rows.len() {
                        let row = &rows[i];
                        i += threads;
                        let c: Vec<&str> = row.split('\t').collect();
                        if c.len() < 8 {
                            continue;
                        }
                        let id = c[1];
                        let Some(line) = by_id.get(id) else { continue };
                        let Some(s) = pick_state(line) else { continue };
                        let best: Vec<FullMove> = c[7].split_whitespace().filter_map(|m| ExtMove::parse(m).ok().map(|e| e.fm)).collect();
                        let mut mvs: Vec<FullMove> = Vec::new();
                        let mut lab: Vec<(i32, u8, u8, u8)> = Vec::new();
                        for col in &c[8..] {
                            let w: Vec<&str> = col.split(' ').collect();
                            if w.len() < 5 {
                                continue;
                            }
                            let Ok(m) = FullMove::parse(w[0]) else { continue };
                            mvs.push(m);
                            lab.push((w[1].parse().unwrap_or(0), w[2].parse().unwrap_or(0), w[3].parse().unwrap_or(0), w[4].parse().unwrap_or(0)));
                        }
                        let enc = encode(&s, &mvs);
                        let (mut tok, mut mov, mut pos) = (Vec::new(), Vec::new(), Vec::new());
                        for t in &enc.tokens {
                            tok.extend_from_slice(t);
                            tok.extend(std::iter::repeat_n(0u8, 8 - TOKEN_FIELDS));
                        }
                        let mut k = 0;
                        for (j, m) in mvs.iter().enumerate() {
                            if enc.dropped.contains(&j) {
                                continue;
                            }
                            let f = enc.moves[k];
                            k += 1;
                            let (sc, d, p, tier) = lab[j];
                            mov.extend_from_slice(&f.from.to_le_bytes());
                            mov.extend_from_slice(&f.dest.to_le_bytes());
                            mov.extend_from_slice(&f.f);
                            mov.extend_from_slice(&sc.to_le_bytes());
                            mov.extend_from_slice(&[d, p, tier, best.contains(m) as u8, 0, 0]);
                        }
                        let split = match json_field(line, "split") {
                            Some("hold") => 1u8,
                            Some("ohold") => 2,
                            _ => 0,
                        };
                        let swing: f32 = json_field(line, "swing").and_then(|x| x.parse().ok()).unwrap_or(0.0);
                        let ntl = { let (a, b) = s.get_lines_range(); (b - a + 1) as u8 };
                        // Offsets are filled in when the parts are joined.
                        pos.extend_from_slice(&[0u8; 8]);
                        pos.extend_from_slice(&(enc.tokens.len() as u16).to_le_bytes());
                        pos.extend_from_slice(&(k as u16).to_le_bytes());
                        pos.extend_from_slice(&c[2].parse::<i32>().unwrap_or(0).to_le_bytes());
                        pos.extend_from_slice(&[c[3].parse().unwrap_or(0), c[4].parse().unwrap_or(0), split, human.contains(id) as u8]);
                        pos.extend_from_slice(&swing.to_le_bytes());
                        pos.extend_from_slice(&[ntl, 0]);
                        pos.extend_from_slice(&c[5].parse::<u16>().unwrap_or(0).to_le_bytes());
                        pos.extend_from_slice(&[0u8; 4]);
                        res.push((i - threads, (pos, tok, mov, vec![id.to_string()])));
                    }
                    res
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut all: Vec<(usize, Part)> = parts.into_iter().flatten().collect();
    all.sort_by_key(|x| x.0);
    let (mut pos, mut tok, mut mov, mut ids) = (Vec::new(), Vec::new(), Vec::new(), String::new());
    for (_, (mut p, t, m, id)) in all {
        p[0..4].copy_from_slice(&((tok.len() / 8) as u32).to_le_bytes());
        p[4..8].copy_from_slice(&((mov.len() / 20) as u32).to_le_bytes());
        pos.extend_from_slice(&p);
        tok.extend_from_slice(&t);
        mov.extend_from_slice(&m);
        ids.push_str(&id[0]);
        ids.push('\n');
    }
    std::fs::write(format!("{}.pos", prefix), &pos).expect("write");
    std::fs::write(format!("{}.tok", prefix), &tok).expect("write");
    std::fs::write(format!("{}.mov", prefix), &mov).expect("write");
    std::fs::write(format!("{}.ids", prefix), ids).expect("write");
    writeln!(out, "{} positions, {} tokens, {} moves -> {}.*", pos.len() / 32, tok.len() / 8, mov.len() / 20, prefix).unwrap();
}

/// `intcheck net.bin prefix n out.txt`: the network's outputs on the first `n` positions of an
/// `intexport` (value, then policy and action value per move), for scripts/intuition/parity.py.
pub fn check(args: &[String], out: &mut impl Write) {
    use super::tokens::{Encoded, MoveFeat};
    let net = super::net::Net::from_bytes(&std::fs::read(&args[0]).expect("net")).expect("a network file");
    let pos = std::fs::read(format!("{}.pos", args[1])).expect("pos");
    let tok = std::fs::read(format!("{}.tok", args[1])).expect("tok");
    let mov = std::fs::read(format!("{}.mov", args[1])).expect("mov");
    let n: usize = args[2].parse().expect("n");
    let mut text = String::new();
    let t0 = Instant::now();
    let mut toks = 0;
    for i in 0..n.min(pos.len() / 32) {
        let p = &pos[i * 32..(i + 1) * 32];
        let u32_at = |o: usize| u32::from_le_bytes(p[o..o + 4].try_into().unwrap()) as usize;
        let u16_at = |o: usize| u16::from_le_bytes(p[o..o + 2].try_into().unwrap()) as usize;
        let (to, mo, nt, nm) = (u32_at(0), u32_at(4), u16_at(8), u16_at(10));
        let mut enc = Encoded::default();
        for k in 0..nt {
            let r = &tok[(to + k) * 8..(to + k) * 8 + 7];
            enc.tokens.push(r.try_into().unwrap());
        }
        for k in 0..nm {
            let r = &mov[(mo + k) * 20..(mo + k + 1) * 20];
            enc.moves.push(MoveFeat { from: u16::from_le_bytes([r[0], r[1]]), dest: u16::from_le_bytes([r[2], r[3]]), f: r[4..10].try_into().unwrap() });
        }
        toks += nt;
        let o = net.eval(&enc);
        text.push_str(&format!("{}", o.value));
        for m in &o.moves {
            text.push_str(&format!(" {} {}", m[0], m[1]));
        }
        text.push('\n');
    }
    let secs = t0.elapsed().as_secs_f64();
    std::fs::write(&args[3], text).expect("write");
    writeln!(out, "{} positions in {:.3}s ({:.2} ms each, {:.0} tokens avg)", n, secs, secs * 1e3 / n as f64, toks as f64 / n as f64).unwrap();
}

/// `intgate net.bin|- nodes in.tsv out.tsv [threads]`: for each row `id \t answer \t G-line`,
/// the network's five most likely board moves among the root actions' (net given) and the
/// action a cold `nodes` search plays (nodes > 0; counted mate scan, one thread). Rows: id,
/// moves (comma separated), value, searched action (`-` when not searched), position hash.
pub fn gate(args: &[String], out: &mut impl Write) {
    let net = (args[0] != "-").then(|| super::net::Net::from_bytes(&std::fs::read(&args[0]).expect("net")).expect("a network file"));
    let nodes: u64 = args[1].parse().expect("nodes");
    let text = std::fs::read_to_string(&args[2]).expect("input");
    let rows: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    let threads: usize = args.get(4).and_then(|x| x.parse().ok()).unwrap_or(1);
    let next = AtomicUsize::new(0);
    let res = std::sync::Mutex::new(vec![String::new(); rows.len()]);
    let t0 = Instant::now();
    let net_time = std::sync::Mutex::new(0.0f64);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            let (rows, next, res, net, net_time) = (&rows, &next, &res, &net, &net_time);
            sc.spawn(move || {
                let stop = AtomicBool::new(false);
                let mut e = AlphaBeta::new();
                e.set_option("Hash", &OptionValue::Int(32));
                e.set_option("MateVerify", &OptionValue::Str("counted".into()));
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(row) = rows.get(k) else { break };
                    let c: Vec<&str> = row.split('\t').collect();
                    let Ok(s) = crate::core::perft::parse_g_line(c[2]) else { continue };
                    let mut line = format!("{}\t", c[0]);
                    if let Some(net) = net {
                        let tn = Instant::now();
                        let roots = e.root_actions(&s);
                        let mut moves: Vec<FullMove> = Vec::new();
                        for a in &roots {
                            for m in a.iter() {
                                if !moves.contains(m) {
                                    moves.push(*m);
                                }
                            }
                        }
                        let enc = super::tokens::encode(&s, &moves);
                        let o = net.eval(&enc);
                        *net_time.lock().unwrap() += tn.elapsed().as_secs_f64();
                        let kept: Vec<FullMove> = moves.iter().enumerate().filter(|(i, _)| !enc.dropped.contains(i)).map(|x| *x.1).collect();
                        let mut idx: Vec<usize> = (0..kept.len()).collect();
                        idx.sort_by(|&a, &b| o.moves[b][0].total_cmp(&o.moves[a][0]));
                        line.push_str(&idx.iter().take(5).map(|&i| kept[i].to_string()).collect::<Vec<_>>().join(","));
                        line.push_str(&format!("\t{:.4}\t", 1.0 / (1.0 + (-o.value).exp())));
                    } else {
                        line.push_str("-\t-\t");
                    }
                    if nodes > 0 {
                        e.new_game();
                        let limits = Limits { nodes: Some(nodes), ..Default::default() };
                        match e.find_best_move(&s, &limits, &stop, &mut |_| {}) {
                            Some(a) => line.push_str(&a.moves().iter().map(|m| m.fm.to_string()).collect::<Vec<_>>().join(" ")),
                            None => line.push('-'),
                        }
                    } else {
                        line.push('-');
                    }
                    line.push_str(&format!("\t{:016x}", s.hash()));
                    res.lock().unwrap()[k] = line;
                }
            });
        }
    });
    let res = res.into_inner().unwrap();
    std::fs::write(&args[3], res.iter().filter(|l| !l.is_empty()).map(|l| format!("{}\n", l)).collect::<String>()).expect("write");
    writeln!(out, "{} positions in {:.1}s (network {:.2} ms per position)", rows.len(), t0.elapsed().as_secs_f64(), *net_time.lock().unwrap() * 1e3 / rows.len().max(1) as f64).unwrap();
}

/// `intgames out_prefix seed every games.jsonl...`: imitation data from the archived games, as
/// `intexport` writes it (split 3): every `every`-th engine position with a recorded score whose
/// action was played as searched, every pseudo-legal board move, the played action's moves
/// flagged (`inbest`), the position's score the recorded one. Games `intpick` (same seed) holds
/// out are left out.
pub fn games(args: &[String], out: &mut impl Write) {
    use super::tokens::{encode, TOKEN_FIELDS};
    use crate::core::action::ExtMove;
    let prefix = &args[0];
    let seed: u64 = args[1].parse().expect("seed");
    let every: usize = args[2].parse().expect("every");
    let mut lines: Vec<String> = Vec::new();
    for f in &args[3..] {
        lines.extend(std::fs::read_to_string(f).expect("games").lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    let threads = 14;
    type Part = (Vec<u8>, Vec<u8>, Vec<u8>);
    let parts: Vec<Part> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|tid| {
                let lines = &lines;
                sc.spawn(move || {
                    let (mut pos, mut tok, mut mov) = (Vec::new(), Vec::new(), Vec::new());
                    let mut g = tid;
                    while g < lines.len() {
                        let line = &lines[g];
                        g += threads;
                        let Some((p0, acts, evs, opening)) = game_positions(line) else { continue };
                        let Ok(mut s) = position_from_uci(&p0) else { continue };
                        if s.get_board_size() != (8, 8) {
                            continue;
                        }
                        let okey = str_hash(&acts[..acts.len().min(8)].join(" "));
                        let gkey = mix(str_hash(line) ^ seed);
                        if mix(okey ^ seed ^ 0x5eed) % 100 < 3 || gkey % 100 < 3 {
                            continue;
                        }
                        let off = (mix(gkey) as usize) % every;
                        for (i, a) in acts.iter().enumerate() {
                            let k = i.wrapping_sub(opening);
                            if i >= opening && (k + off) % every == 0
                                && let Some(ev) = evs[k].filter(|e| e.abs() < 20000) {
                                    let played: Vec<FullMove> = a.split_whitespace().filter_map(|m| ExtMove::parse(m).ok().map(|e| e.fm)).collect();
                                    let moves = board_moves(&s);
                                    if moves.len() >= 2 && played.iter().all(|m| moves.contains(m)) {
                                        let enc = encode(&s, &moves);
                                        let t0 = (tok.len() / 8) as u32;
                                        let m0 = (mov.len() / 20) as u32;
                                        for t in &enc.tokens {
                                            tok.extend_from_slice(t);
                                            tok.extend(std::iter::repeat_n(0u8, 8 - TOKEN_FIELDS));
                                        }
                                        let mut kk = 0;
                                        for (j, m) in moves.iter().enumerate() {
                                            if enc.dropped.contains(&j) {
                                                continue;
                                            }
                                            let f = enc.moves[kk];
                                            kk += 1;
                                            mov.extend_from_slice(&f.from.to_le_bytes());
                                            mov.extend_from_slice(&f.dest.to_le_bytes());
                                            mov.extend_from_slice(&f.f);
                                            mov.extend_from_slice(&ev.to_le_bytes());
                                            mov.extend_from_slice(&[0, 0, 0, played.contains(m) as u8, 0, 0]);
                                        }
                                        let ntl = { let (a, b) = s.get_lines_range(); (b - a + 1) as u8 };
                                        pos.extend_from_slice(&t0.to_le_bytes());
                                        pos.extend_from_slice(&m0.to_le_bytes());
                                        pos.extend_from_slice(&(enc.tokens.len() as u16).to_le_bytes());
                                        pos.extend_from_slice(&(kk as u16).to_le_bytes());
                                        pos.extend_from_slice(&ev.to_le_bytes());
                                        pos.extend_from_slice(&[0, 0, 3, 0]);
                                        pos.extend_from_slice(&0f32.to_le_bytes());
                                        pos.extend_from_slice(&[ntl, 0, 0, 0, 0, 0, 0, 0]);
                                    }
                                }
                            if apply_uci_moves(&mut s, &format!("{} submit", a)).is_err() {
                                break;
                            }
                        }
                    }
                    (pos, tok, mov)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (mut pos, mut tok, mut mov) = (Vec::new(), Vec::new(), Vec::new());
    for (mut p, t, m) in parts {
        let (tb, mb) = ((tok.len() / 8) as u32, (mov.len() / 20) as u32);
        for r in p.chunks_exact_mut(32) {
            let a = u32::from_le_bytes(r[0..4].try_into().unwrap()) + tb;
            let b = u32::from_le_bytes(r[4..8].try_into().unwrap()) + mb;
            r[0..4].copy_from_slice(&a.to_le_bytes());
            r[4..8].copy_from_slice(&b.to_le_bytes());
        }
        pos.extend_from_slice(&p);
        tok.extend_from_slice(&t);
        mov.extend_from_slice(&m);
    }
    std::fs::write(format!("{}.pos", prefix), &pos).expect("write");
    std::fs::write(format!("{}.tok", prefix), &tok).expect("write");
    std::fs::write(format!("{}.mov", prefix), &mov).expect("write");
    std::fs::write(format!("{}.ids", prefix), "-\n".repeat(pos.len() / 32)).expect("write");
    writeln!(out, "{} positions, {} tokens, {} moves -> {}.*", pos.len() / 32, tok.len() / 8, mov.len() / 20, prefix).unwrap();
}
