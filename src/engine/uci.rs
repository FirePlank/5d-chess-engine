//! 5DUCI protocol loop (engine side).

use super::ab::AlphaBeta;
use super::{Limits, OptionValue};
use crate::core::state::State;
use crate::core::variants::{apply_uci_moves, position_from_uci, startpos};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

fn out(line: &str) {
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let _ = writeln!(lock, "{}", line);
    let _ = lock.flush();
}

/// Parse the limits of a `go` command for the side to move (`black`). Besides the usual
/// tokens, `wdelay/bdelay` set a fixed delay and `wtldelay/btldelay` a per-timeline delay (ms).
/// Unknown tokens are skipped.
pub fn parse_go(toks: &[&str], black: bool) -> Limits {
    let mut limits = Limits::default();
    let mut k = 0;
    while k < toks.len() {
        let v = toks.get(k + 1).and_then(|x| x.parse::<u64>().ok());
        match toks[k] {
            "movetime" => limits.movetime = v,
            "depth" => limits.depth = v.map(|d| d as u32),
            "nodes" => limits.nodes = v,
            "wtime" if !black => limits.time_left = v,
            "btime" if black => limits.time_left = v,
            "winc" if !black => limits.increment = v,
            "binc" if black => limits.increment = v,
            "wdelay" if !black => limits.delay = v,
            "bdelay" if black => limits.delay = v,
            "wtldelay" if !black => limits.delay_per_timeline = v,
            "btldelay" if black => limits.delay_per_timeline = v,
            "wtime" | "btime" | "winc" | "binc" | "wdelay" | "bdelay" | "wtldelay" | "btldelay" => {}
            _ => {
                k += 1;
                continue;
            }
        }
        k += 2;
    }
    limits
}

pub fn run(engine: AlphaBeta) {
    let engine = Arc::new(Mutex::new(engine));
    let stop = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicBool::new(false));
    let debug = Arc::new(AtomicBool::new(false));
    let mut state: Option<State> = None;
    // `State::repetition_key` of every position of the game so far, the current one included.
    let mut game_keys: Vec<u64> = Vec::new();
    let mut worker: Option<JoinHandle<()>> = None;
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        if let Some(w) = worker.take() {
            if busy.load(Ordering::SeqCst) {
                worker = Some(w);
            } else {
                let _ = w.join();
            }
        }
        let mut it = line.split_whitespace();
        let cmd = it.next().unwrap_or("");
        match cmd {
            "5duci" => {
                out("id name kairos");
                out("id author kairos");
                // Scores are displayed per timeline count (engine::display_cp), not linear.
                out("id scale timelines");
                out("option name Hash type spin default 64 min 1 max 65536");
                out(&format!("option name Threads type spin default 1 min 1 max {}", super::ab::MAX_THREADS));
                out(&format!("option name MultiPV type spin default 1 min 1 max {}", super::ab::MAX_MULTIPV));
                out("option name OwnBook type check default false");
                #[cfg(feature = "allocation")]
                out("option name LearnedAllocation type combo default off var off var early var extend var paired var selective var fast var plan");
                out("option name MateVerify type string default auto");
                out("option name Skill Level type spin default 8 min 1 max 8");
                out("option name EvalFile type string default <empty>");
                out("option name EvalBlend type spin default 75 min 0 max 100");
                // The site's rule variants this build searches with `vsearch` (desktop app proto 3).
                #[cfg(feature = "variants")]
                out("option name RuleVariants type string default atomic,duck,hex");
                out("5duciok");
            }
            "isready" => out("readyok"),
            // The site's rule variants (`variants` feature): `vsearch <json>`, the JSON API's
            // vsearch request, searched in the background (`stop` ends it); progress as
            // `info string vinfo {...}`, the answer as `vresult {...}`.
            #[cfg(feature = "variants")]
            "vsearch" => {
                if busy.load(Ordering::SeqCst) {
                    out("info search already running");
                    continue;
                }
                let req = line["vsearch".len()..].trim().to_string();
                crate::variant::search::VSTOP.store(false, Ordering::SeqCst);
                busy.store(true, Ordering::SeqCst);
                let busy = busy.clone();
                worker = Some(std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
                    let r = crate::web::json::Json::parse(&req)
                        .and_then(|j| crate::variant::command("vsearch", &j, &mut |l| out(&format!("info string {l}"))));
                    busy.store(false, Ordering::SeqCst);
                    match r {
                        Ok(j) => out(&format!("vresult {j}")),
                        Err(e) => out(&format!("vresult {}", crate::obj![("error", e)])),
                    }
                }).expect("spawn search thread"));
            }
            "5ducinewgame" => {
                if busy.load(Ordering::SeqCst) {
                    out("info engine is busy, please run 'stop' first");
                } else {
                    state = None;
                    game_keys.clear();
                    engine.lock().unwrap().new_game();
                }
            }
            "position" => {
                if busy.load(Ordering::SeqCst) {
                    out("info engine is busy, please run 'stop' first");
                    continue;
                }
                let rest = line["position".len()..].trim();
                let (pos, moves) = match rest.find(" moves") {
                    Some(i) => (&rest[..i], &rest[i + 6..]),
                    None => match rest.find(" move ") {
                        Some(i) => (&rest[..i], &rest[i + 5..]),
                        None => (rest, ""),
                    },
                };
                let base = if pos.trim() == "startpos" { Ok(startpos()) } else { position_from_uci(pos) };
                match base {
                    Ok(mut s) => {
                        // Move by move, keeping the key of each position after a submit.
                        let mut keys = vec![s.repetition_key()];
                        let applied = moves.split_whitespace().try_for_each(|tok| {
                            apply_uci_moves(&mut s, tok)?;
                            if tok == "submit" {
                                keys.push(s.repetition_key());
                            }
                            Ok::<(), String>(())
                        });
                        match applied {
                            Ok(()) => {
                                state = Some(s);
                                game_keys = keys;
                            }
                            Err(e) => out(&format!("info {}", e)),
                        }
                    }
                    Err(e) => out(&format!("info position error: {}", e)),
                }
            }
            "go" => {
                if busy.load(Ordering::SeqCst) {
                    out("info search already running");
                    continue;
                }
                let Some(s) = state.clone() else {
                    out("nobestmove");
                    continue;
                };
                let toks: Vec<&str> = it.collect();
                let limits = parse_go(&toks, s.get_present().1);
                stop.store(false, Ordering::SeqCst);
                busy.store(true, Ordering::SeqCst);
                let (engine, stop, busy) = (engine.clone(), stop.clone(), busy.clone());
                let keys = game_keys.clone();
                worker = Some(std::thread::Builder::new().stack_size(64 << 20).spawn(move || {
                    let mut eng = engine.lock().unwrap();
                    eng.set_game_history(&keys);
                    let best = eng.find_best_move(&s, &limits, &stop, &mut |msg| out(&format!("info {}", msg)));
                    let reply = match best {
                        Some(act) => {
                            let mut text = String::from("bestmove");
                            let mut os = s.clone();
                            for em in act.moves() {
                                text.push(' ');
                                text += &em.lan(&os);
                                if let Some(n) = os.normalize_promotion(*em) {
                                    os.apply_ext::<false>(n);
                                }
                            }
                            text
                        }
                        None => "nobestmove".to_string(),
                    };
                    busy.store(false, Ordering::SeqCst);
                    out(&reply);
                }).expect("spawn search thread"));
            }
            "stop" => {
                stop.store(true, Ordering::SeqCst);
                #[cfg(feature = "variants")]
                crate::variant::search::VSTOP.store(true, Ordering::SeqCst);
            }
            "setoption" => {
                let rest = line["setoption".len()..].trim();
                let Some(rest) = rest.strip_prefix("name ") else { continue };
                let (key, value) = match rest.find(" value ") {
                    Some(i) => (rest[..i].trim(), OptionValue::parse(rest[i + 7..].trim())),
                    None => (rest.trim(), OptionValue::None),
                };
                if key == "debug" {
                    debug.store(!matches!(value, OptionValue::Bool(false)), Ordering::SeqCst);
                    continue;
                }
                let ok = engine.lock().unwrap().set_option(key, &value);
                if !ok && debug.load(Ordering::SeqCst) {
                    out(&format!("info [debug] unknown option {}", key));
                }
            }
            "print" => {
                if let Some(s) = &state {
                    out(&s.show_fen());
                }
            }
            "quit" => {
                stop.store(true, Ordering::SeqCst);
                if let Some(w) = worker.take() {
                    let _ = w.join();
                }
                out("bye");
                return;
            }
            _ => {
                if debug.load(Ordering::SeqCst) {
                    out(&format!("info [debug] unknown command: {}", line));
                }
            }
        }
    }
    stop.store(true, Ordering::SeqCst);
    if let Some(w) = worker.take() {
        let _ = w.join();
    }
}

#[cfg(test)]
mod tests {
    use super::parse_go;

    #[test]
    fn go_delay_params() {
        let toks: Vec<&str> = "wtime 300000 btime 290000 winc 0 binc 0 wdelay 500 bdelay 700 wtldelay 3000 btldelay 2000".split(' ').collect();
        let w = parse_go(&toks, false);
        assert_eq!((w.time_left, w.increment, w.delay, w.delay_per_timeline), (Some(300000), Some(0), Some(500), Some(3000)));
        let b = parse_go(&toks, true);
        assert_eq!((b.time_left, b.increment, b.delay, b.delay_per_timeline), (Some(290000), Some(0), Some(700), Some(2000)));
        let m = parse_go(&["movetime", "100", "foo", "nodes", "5"], false);
        assert_eq!((m.movetime, m.nodes, m.delay), (Some(100), Some(5), None));
    }
}
