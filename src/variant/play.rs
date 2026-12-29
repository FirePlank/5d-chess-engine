//! Start positions, a random player and engine matches for the rule variants (`ktools vmatch`),
//! to measure strength natively.

use super::pos::*;
use super::search::{Limits, Search, MATE};
use super::Kind;
use crate::with_rules;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The square board's start (classic/ruleset.js): every piece unmoved.
pub fn classic_start() -> Pos {
    let army = [R, N, B, Q, K, B, N, R];
    let mut b = Board::empty();
    for x in 0..8 {
        b.sq[x] = piece(army[x], 0);
        b.sq[8 + x] = piece(P, 0);
        b.sq[56 + x] = piece(army[x], 1);
        b.sq[48 + x] = piece(P, 1);
    }
    let mut promo = [[false; MAXSQ]; 2];
    for x in 0..8 {
        promo[0][56 + x] = true;
        promo[1][x] = true;
    }
    let mut on = [false; MAXSQ];
    on[..64].iter_mut().for_each(|o| *o = true);
    let geo = Arc::new(Geo::new(8, 8, on, promo, [[false; MAXSQ]; 2], false));
    Pos::new(geo, false, vec![(0, 0, -1, vec![b])])
}

/// Gliński's start on the 11 x 13 lattice (hex/ruleset.js).
pub fn hex_start() -> Pos {
    let (w, h) = (11, 13);
    let len = |x: i32| 11 - (x - 5).abs();
    let base = |x: i32| (x - 5).max(0);
    let at = |x: i32, r: i32| (x, r - 1 + base(x) + 1);
    let mut on = [false; MAXSQ];
    let mut promo = [[false; MAXSQ]; 2];
    for x in 0..w {
        for y in 0..h {
            let r = y - 1;
            if r >= base(x) && r <= (x + 5).min(10) {
                let i = (y * w + x) as usize;
                on[i] = true;
                promo[0][i] = y - 1 == (x + 5).min(10);
                promo[1][i] = y - 1 == base(x);
            }
        }
    }
    let files = b"abcdefghikl";
    let f = |c: u8| files.iter().position(|&x| x == c).unwrap() as i32;
    let mut white: Vec<(u8, i32, i32)> = vec![
        (K, f(b'g'), 1),
        (Q, f(b'e'), 1),
        (R, f(b'c'), 1),
        (R, f(b'i'), 1),
        (N, f(b'd'), 1),
        (N, f(b'h'), 1),
        (B, f(b'f'), 1),
        (B, f(b'f'), 2),
        (B, f(b'f'), 3),
    ];
    for (c, r) in [(b'b', 1), (b'c', 2), (b'd', 3), (b'e', 4), (b'f', 5), (b'g', 4), (b'h', 3), (b'i', 2), (b'k', 1)] {
        white.push((P, f(c), r));
    }
    let mut b = Board::empty();
    let mut home = [[false; MAXSQ]; 2];
    for (k, x, r) in white {
        let (wx, wy) = at(x, r);
        let (bx, by) = at(x, len(x) + 1 - r);
        b.sq[(wy * w + wx) as usize] = piece(k, 0);
        b.sq[(by * w + bx) as usize] = piece(k, 1);
        if k == P {
            home[0][(wy * w + wx) as usize] = true;
            home[1][(by * w + bx) as usize] = true;
        }
    }
    let geo = Arc::new(Geo::new(w, h, on, promo, home, true));
    Pos::new(geo, false, vec![(0, 0, -1, vec![b])])
}

pub fn start(kind: Kind) -> Pos {
    let mut p = match kind {
        Kind::Hex => hex_start(),
        _ => classic_start(),
    };
    // VYOUNG=1: Atomic's proposed shield rule (a capture on a new timeline's first board spares
    // kings), for testing it.
    p.young_spares = std::env::var("VYOUNG").is_ok();
    // The site's Atomic: the plus-shaped blast (VBLAST3=1: the old 3x3 blast).
    p.plus_blast = std::env::var("VBLAST3").is_err();
    p
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A random legal turn of the seat to move: random moves on the timelines that must move (a
/// branch that moves the present now and then), random duck squares; None if it finds none.
fn random_turn<RU: Rules>(p: &mut Pos, rng: &mut Rng) -> Option<Vec<Step>> {
    let mover = p.to_move();
    for _ in 0..30 {
        let mut steps = Vec::new();
        let mut undos = Vec::new();
        let mut ok = false;
        for _ in 0..64 {
            if p.over.is_some() {
                ok = true;
                break;
            }
            if !p.pending.is_empty() {
                let mut o = Vec::new();
                p.place_options(&mut o);
                if o.is_empty() {
                    break;
                }
                let (l, v, i) = o[rng.below(o.len())];
                steps.push(Step::Place(l, v, i));
                undos.push(p.place(l, v, i));
                continue;
            }
            if p.to_move() != mover {
                ok = p.can_submit::<RU>(mover);
                break;
            }
            let Some(first) = p.first_must(mover) else { break };
            let mut ms = Vec::new();
            p.candidates::<RU>(mover, first, &mut ms);
            if ms.is_empty() || rng.below(20) == 0 {
                p.shifts::<RU>(mover, Some(first), &mut ms);
            }
            if ms.is_empty() {
                break;
            }
            let m = ms[rng.below(ms.len())];
            steps.push(Step::Move(m));
            undos.push(p.apply::<RU>(&m));
        }
        while let Some(u) = undos.pop() {
            p.undo(u);
        }
        if ok {
            return Some(steps);
        }
    }
    None
}

/// A player: Kairos at a level with a node budget per turn, or random turns.
#[derive(Clone, Copy, Debug)]
pub enum Player {
    /// `tw`: the eval's timeline weights (slot, board to move), None for the defaults.
    Kairos { level: u8, nodes: u64, tw: Option<(i32, i32)> },
    Random,
}

fn parse_player(s: &str) -> Player {
    if s == "random" {
        return Player::Random;
    }
    // "L8:20000" (level 8, 20000 nodes a turn) or "20000"; "L8:20000:150,40" sets the eval's
    // timeline weights (slot, board to move).
    let parts: Vec<&str> = s.split(':').collect();
    let (lv, n) = if parts.len() >= 2 { (parts[0].trim_start_matches('L').parse().unwrap_or(8), parts[1]) } else { (8, s) };
    let tw = parts.get(2).map(|w| {
        let v: Vec<i32> = w.split(',').filter_map(|x| x.parse().ok()).collect();
        (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0))
    });
    Player::Kairos { level: lv, nodes: n.parse().unwrap_or(20000), tw }
}

/// One game from the start: `white`/`black` players; returns 1 (White wins), 0 draw, -1.
pub fn play_game<RU: Rules>(start: &Pos, players: [Player; 2], seed: u64, max_turns: usize, verbose: bool) -> i32 {
    let mut p = start.clone();
    let mut rng = Rng(seed | 1);
    for turn in 0..max_turns {
        if p.over.is_some() {
            break;
        }
        let mover = p.to_move();
        // VOPEN: the first turns random (engine against engine: varied openings).
        let open: usize = std::env::var("VOPEN").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let player = if turn < open { Player::Random } else { players[mover] };
        let steps = match player {
            Player::Random => random_turn::<RU>(&mut p, &mut rng),
            Player::Kairos { level, nodes, tw } => {
                super::eval::set_tl_weights(tw);
                let mut s = Search::<RU>::new(p.clone(), 8);
                let lim = Limits { depth: 64, nodes, movetime: Some(Duration::from_secs(30)), level, multipv: 1 };
                let t = s.think(&lim, &mut |_| {});
                if verbose {
                    eprintln!("turn {turn} seat {mover} depth {} score {} nodes {} steps {}", t.depth, t.score, t.nodes, t.turn.len());
                }
                if t.turn.is_empty() && verbose {
                    let lg = p.clone().find_legal_turn::<RU>(mover, 1_000_000);
                    eprintln!("no turn found; core legal-turn search says {lg:?}; lines {} check {}", p.line_ids().count(), p.in_check::<RU>(mover));
                    let _ = std::fs::write(format!("vfail_{}_{seed}.json", RU::NAME), super::state_json(&p).to_string());
                }
                if t.turn.is_empty() { None } else { Some(t.turn) }
            }
        };
        let Some(steps) = steps else {
            // No legal turn: the variant's rule.
            p.no_legal_turn::<RU>(mover);
            break;
        };
        for st in &steps {
            let u = match *st {
                Step::Move(m) => p.apply::<RU>(&m),
                Step::Place(l, v, i) => p.place(l, v, i),
                Step::Submit => unreachable!(),
            };
            std::mem::forget(u);
            if p.over.is_some() {
                break;
            }
        }
        if p.over.is_none() {
            let u = p.begin_turn::<RU>();
            std::mem::forget(u);
        }
    }
    match p.over {
        Some(Some(0)) => 1,
        Some(Some(_)) => -1,
        _ => 0,
    }
}

/// `ktools vthink <variant> <state.json> [nodes]`: the search on a saved position, with why a
/// turn was or was not found.
pub fn vthink_cli(args: &[String]) {
    let kind = Kind::parse(&args[0]).expect("variant");
    let nodes: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(40000);
    // "start": the variant's start position; VTW=slot,move sets the eval's timeline weights.
    let p = if args[1] == "start" {
        start(kind)
    } else {
        let text = std::fs::read_to_string(&args[1]).expect("state file");
        let j = crate::web::json::Json::parse(&text).expect("json");
        super::parse_state(&j).expect("state")
    };
    if let Ok(w) = std::env::var("VTW") {
        let v: Vec<i32> = w.split(',').filter_map(|x| x.parse().ok()).collect();
        super::eval::set_tl_weights(Some((v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0))));
    }
    with_rules!(kind, RU, {
        let mover = p.to_move();
        eprintln!("lines {} present {} mover {} must {:?} check {}", p.line_ids().count(), p.present_v(), mover, p.must(mover), p.in_check::<RU>(mover));
        let mut s = Search::<RU>::new(p.clone(), 16);
        let t = s.think(&Limits { depth: 64, nodes, movetime: Some(Duration::from_secs(60)), level: 8, multipv: 1 }, &mut |it| eprintln!("depth {} score {} nodes {}", it.depth, it.lines[0].0, it.nodes));
        eprintln!("turn {} steps, score {}, depth {}, nodes {}, pv {}", t.turn.len(), t.score, t.depth, t.nodes, t.pv.len());
        if std::env::var("VPV").is_ok() {
            for st in &t.pv {
                eprintln!("  pv {st:?}");
            }
        }
        let mut s2 = Search::<RU>::new(p.clone(), 4);
        eprintln!("legal_path cut: {:?}", s2.debug_legal(true));
        let mut s3 = Search::<RU>::new(p.clone(), 4);
        eprintln!("legal_path no cut: {:?}", s3.debug_legal(false));
        eprintln!("core search: {:?}", p.clone().find_legal_turn::<RU>(mover, 3_000_000));
    });
}

/// `ktools vmatch <variant> <games> <playerA> <playerB> [threads] [max_turns]`: A against B,
/// colours alternating; a player is `random` or `L<level>:<nodes>`. Prints A's score.
pub fn vmatch_cli(args: &[String]) {
    let kind = Kind::parse(args.first().map(|s| s.as_str()).unwrap_or("atomic")).expect("variant");
    let games: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let a = parse_player(args.get(2).map(|s| s.as_str()).unwrap_or("L8:20000"));
    let b = parse_player(args.get(3).map(|s| s.as_str()).unwrap_or("random"));
    let threads: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(4);
    let max_turns: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(160);
    let verbose = std::env::var("VERBOSE").is_ok();
    let start = start(kind);
    let next = AtomicUsize::new(0);
    let res = Mutex::new([0usize; 3]); // A wins, draws, A losses
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let g = next.fetch_add(1, Ordering::SeqCst);
                if g >= games {
                    break;
                }
                let a_white = g % 2 == 0;
                let players = if a_white { [a, b] } else { [b, a] };
                let r = with_rules!(kind, RU, play_game::<RU>(&start, players, 0x9e37 + (g / 2) as u64 * 7919, max_turns, verbose));
                let ra = if a_white { r } else { -r };
                let mut t = res.lock().unwrap();
                t[(1 - ra) as usize] += 1;
                eprintln!("game {g}: A {} ({:?} as {})", ["wins", "draws", "loses"][(1 - ra) as usize], a, if a_white { "White" } else { "Black" });
            });
        }
    });
    let t = *res.lock().unwrap();
    let n = (t[0] + t[1] + t[2]).max(1) as f64;
    let score = (t[0] as f64 + 0.5 * t[1] as f64) / n;
    let elo = if score > 0.0 && score < 1.0 { -400.0 * (1.0 / score - 1.0).log10() } else if score >= 1.0 { f64::INFINITY } else { f64::NEG_INFINITY };
    println!("{:?} vs {:?} in {:?}: +{} ={} -{}  score {:.3}  elo {:+.0}", a, b, kind, t[0], t[1], t[2], score, elo);
    let _ = MATE;
}

/// One engine process of [`vsprt_cli`]: a Kairos build with the `variants` feature, asked
/// for turns with 5DUCI `vsearch` (as the site and the desktop app ask).
struct Proc {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    rx: std::sync::mpsc::Receiver<String>,
}

impl Proc {
    fn spawn(cmd: &str) -> Result<Proc, String> {
        use std::io::BufRead;
        use std::process::{Command, Stdio};
        let mut parts = cmd.split_whitespace();
        let exe = parts.next().ok_or("empty engine command")?;
        let mut child = Command::new(exe).args(parts).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("{exe}: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut p = Proc { child, stdin, rx };
        p.send("5duci")?;
        p.wait_for("5duciok", Duration::from_secs(30))?;
        Ok(p)
    }

    fn send(&mut self, s: &str) -> Result<(), String> {
        use std::io::Write;
        writeln!(self.stdin, "{s}").and_then(|_| self.stdin.flush()).map_err(|e| e.to_string())
    }

    fn wait_for(&mut self, prefix: &str, timeout: Duration) -> Result<String, String> {
        let end = std::time::Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(l) if l.starts_with(prefix) => return Ok(l),
                Ok(_) => {}
                Err(_) => return Err(format!("no {prefix} in {timeout:?}")),
            }
        }
    }

    /// The engine's turn for the position: its step records (empty: it found none).
    fn turn(&mut self, variant: &str, p: &Pos, movetime: u64) -> Result<Vec<crate::web::json::Json>, String> {
        let req = crate::obj![("variant", variant), ("state", super::state_json(p)), ("movetime", movetime as f64), ("hashMb", 16.0)];
        self.send(&format!("vsearch {req}"))?;
        let line = self.wait_for("vresult ", Duration::from_millis(movetime * 10 + 30_000))?;
        let j = crate::web::json::Json::parse(&line["vresult ".len()..])?;
        if let Some(e) = j.get("error").str() {
            return Err(e.to_string());
        }
        Ok(j.get("turn").arr().to_vec())
    }
}

impl Proc {
    /// The engine's 4-player turn (variant `four`): its moves (empty: it found none).
    fn turn4(&mut self, p: &super::four::Pos, movetime: u64) -> Result<Vec<super::four::Move>, String> {
        let req = crate::obj![("variant", "four"), ("state", super::four_api::state_json(p)), ("movetime", movetime as f64), ("hashMb", 16.0)];
        self.send(&format!("vsearch {req}"))?;
        let line = self.wait_for("vresult ", Duration::from_millis(movetime * 10 + 30_000))?;
        let j = crate::web::json::Json::parse(&line["vresult ".len()..])?;
        if let Some(e) = j.get("error").str() {
            return Err(e.to_string());
        }
        let mover = p.to_move();
        let mut q = p.clone();
        let mut out = Vec::new();
        for r in j.get("turn").arr() {
            let m = super::four_api::parse_step(&q, mover, r)?;
            std::mem::forget(q.apply(&m));
            out.push(m);
        }
        Ok(out)
    }
}

/// One 4-player game of [`vsprt_cli`] (`teams`: Teams, else free-for-all): `new_seats` are
/// played by `new`, the other two seats by `old`. New's score: Teams 1 / 0.5 / 0; free-for-all
/// its seats' placement points (3/2/1/0) over 6. Games end at 160 turns as in `ktools v4match`
/// (ranking by points, Teams a draw). An engine whose turn can't be read or played loses.
fn vsprt_four(start: &super::four::Pos, engines: [&mut Proc; 2], new_seats: [usize; 2], movetime: u64) -> Result<f64, (usize, String)> {
    use super::four::LOFF;
    let [old, new] = engines;
    let teams = start.teams;
    let mut p = start.clone();
    let mut turns = 0;
    while p.over.is_none() && turns < 160 && p.lmax - p.lmin < 2 * LOFF - 40 {
        let mover = p.to_move();
        let is_new = new_seats.contains(&mover);
        let e: &mut Proc = if is_new { &mut *new } else { &mut *old };
        // The position of a failed turn, for `ktools v4json` (as vmatch's vfail files).
        let dump = |p: &super::four::Pos| {
            let _ = std::fs::write(format!("vfail4_{}_{turns}.json", std::process::id()), super::four_api::state_json(p).to_string());
        };
        let turn = e.turn4(&p, movetime).map_err(|x| {
            dump(&p);
            (is_new as usize, x)
        })?;
        if turn.is_empty() {
            std::mem::forget(p.stuck(mover));
        } else {
            let before = p.clone();
            for m in &turn {
                std::mem::forget(p.apply(m));
            }
            if !p.can_submit(mover) {
                dump(&before);
                return Err((is_new as usize, "a turn that may not be submitted".into()));
            }
            std::mem::forget(p.submit(mover));
        }
        turns += 1;
    }
    Ok(if teams {
        match p.over {
            Some(o) if !o.draw => {
                if new_seats.iter().any(|&s| o.winners >> s & 1 != 0) { 1.0 } else { 0.0 }
            }
            _ => 0.5,
        }
    } else {
        let pts: usize = p.ranking().iter().enumerate().filter(|(_, s)| new_seats.contains(s)).map(|(place, _)| 3 - place).sum();
        pts as f64 / 6.0
    })
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.send("quit");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One game of [`vsprt_cli`] from `start`: `engines[seat]` plays that seat. The result for
/// White (1, 0, -1). A turn that can't be read or played loses for its engine.
fn vsprt_game<RU: Rules>(variant: &str, start: &Pos, engines: [&mut Proc; 2], movetime: u64, max_turns: usize) -> Result<i32, (usize, String)> {
    let mut p = start.clone();
    for _ in 0..max_turns {
        if p.over.is_some() {
            break;
        }
        let mover = p.to_move();
        let recs = engines[mover].turn(variant, &p, movetime).map_err(|e| (mover, e))?;
        if recs.is_empty() {
            p.no_legal_turn::<RU>(mover);
            break;
        }
        for r in &recs {
            let st = super::parse_step::<RU>(&p, mover, r).map_err(|e| (mover, format!("illegal step {r}: {e}")))?;
            std::mem::forget(super::play_step::<RU>(&mut p, &st));
            if p.over.is_some() {
                break;
            }
        }
        if p.over.is_none() {
            if !p.can_submit::<RU>(mover) {
                return Err((mover, "a turn that may not be submitted".into()));
            }
            std::mem::forget(p.begin_turn::<RU>());
        }
    }
    Ok(match p.over {
        Some(Some(0)) => 1,
        Some(Some(_)) => -1,
        _ => 0,
    })
}

/// A 4-player start after `turns` random legal seat turns (each board's moves shuffled; a seat
/// with no turn found is stuck), for [`vsprt_cli`].
fn four_opening(teams: bool, turns: usize, rng: &mut Rng) -> super::four::Pos {
    use super::four::{Move, Pos as P4};
    let mut p = P4::start(teams);
    for _ in 0..turns {
        if p.over.is_some() {
            break;
        }
        let s = p.to_move();
        let mut order = |_: &P4, ms: &mut Vec<Move>| {
            for i in (1..ms.len()).rev() {
                ms.swap(i, rng.below(i + 1));
            }
        };
        match p.legal_path(s, 3000, &mut order) {
            Some(path) => {
                for m in &path {
                    std::mem::forget(p.apply(m));
                }
                std::mem::forget(p.submit(s));
            }
            None => std::mem::forget(p.stuck(s)),
        }
    }
    p
}

/// `ktools vsprt <variants,...> <old-cmd> <new-cmd> <pairs> <movetime-ms> <seed> <out.jsonl>
/// [concurrency] [max-seconds]`: old against new over separate engine processes (the remote
/// SPRT's shards: scripts/vsprt_run.sh). Each pair is one variant (cycling through the list)
/// from a random opening of VOPEN turns (default 2), played with each engine on each side; the
/// out file gets one line per game, `{"pair", "score"}` for new, as scripts/sprt_merge.py reads.
/// `ffa` and `teams` are 4-player 5D: a pair is new on seats 0 and 2, then on 1 and 3, from
/// 2 * VOPEN random seat turns (without them the engines replay the same game).
pub fn vsprt_cli(args: &[String]) {
    use std::io::Write;
    let kinds: Vec<(Option<Kind>, String)> =
        args[0].split(',').map(|s| (if s == "ffa" || s == "teams" { None } else { Some(Kind::parse(s).expect("variant")) }, s.to_string())).collect();
    let (old_cmd, new_cmd) = (args[1].clone(), args[2].clone());
    let pairs: usize = args[3].parse().expect("pairs");
    let movetime: u64 = args[4].parse().expect("movetime");
    let seed: u64 = args[5].parse().expect("seed");
    let out = Mutex::new(std::fs::File::create(&args[6]).expect("out file"));
    let conc: usize = args.get(7).and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let max_s: u64 = args.get(8).and_then(|s| s.parse().ok()).unwrap_or(0);
    let open: usize = std::env::var("VOPEN").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let max_turns = 200;
    let t0 = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..conc {
            sc.spawn(|| {
                let mut old = Proc::spawn(&old_cmd).expect("old engine");
                let mut new = Proc::spawn(&new_cmd).expect("new engine");
                loop {
                    if max_s > 0 && t0.elapsed().as_secs() >= max_s {
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    if k >= pairs {
                        break;
                    }
                    let (kind, name) = &kinds[k % kinds.len()];
                    let mut rng = Rng((seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (k as u64 + 1).wrapping_mul(7919)) | 1);
                    let mut scores = [0.0f64; 2];
                    if let (None, name) = (kind, name) {
                        let st = four_opening(name == "teams", 2 * open, &mut rng);
                        for (g, seats) in [[0, 2], [1, 3]].into_iter().enumerate() {
                            scores[g] = match vsprt_four(&st, [&mut old, &mut new], seats, movetime) {
                                Ok(s) => s,
                                Err((is_new, e)) => {
                                    eprintln!("pair {k} game {g} ({name}): {} failed: {e}", if is_new == 1 { "new" } else { "old" });
                                    if is_new == 1 {
                                        new = Proc::spawn(&new_cmd).expect("new engine");
                                        0.0
                                    } else {
                                        old = Proc::spawn(&old_cmd).expect("old engine");
                                        1.0
                                    }
                                }
                            };
                        }
                    } else if let (Some(kind), name) = (kind, name) {
                    with_rules!(*kind, RU, {
                        let mut st = start(*kind);
                        for _ in 0..open {
                            if st.over.is_some() {
                                break;
                            }
                            let Some(steps) = random_turn::<RU>(&mut st, &mut rng) else { break };
                            for s in &steps {
                                std::mem::forget(super::play_step::<RU>(&mut st, s));
                                if st.over.is_some() {
                                    break;
                                }
                            }
                            if st.over.is_none() {
                                std::mem::forget(st.begin_turn::<RU>());
                            }
                        }
                        for g in 0..2 {
                            // Game 0: new plays the first seat to move; game 1: old does.
                            let new_seat = (st.to_move() + g) % 2;
                            let r = if new_seat == 0 { vsprt_game::<RU>(name, &st, [&mut new, &mut old], movetime, max_turns) } else { vsprt_game::<RU>(name, &st, [&mut old, &mut new], movetime, max_turns) };
                            scores[g] = match r {
                                Ok(w) => {
                                    let for_new = if new_seat == 0 { w } else { -w };
                                    (for_new + 1) as f64 / 2.0
                                }
                                Err((seat, e)) => {
                                    eprintln!("pair {k} game {g} ({name}): seat {seat} failed: {e}");
                                    // A failing engine loses; it is restarted.
                                    if seat == new_seat {
                                        new = Proc::spawn(&new_cmd).expect("new engine");
                                        0.0
                                    } else {
                                        old = Proc::spawn(&old_cmd).expect("old engine");
                                        1.0
                                    }
                                }
                            };
                        }
                    });
                    }
                    let mut f = out.lock().unwrap();
                    let i = done.fetch_add(1, Ordering::SeqCst);
                    for s in scores {
                        let _ = writeln!(f, "{{\"pair\":{i},\"score\":{s},\"variant\":\"{name}\",\"reason\":\"{name}\"}}");
                    }
                    let _ = f.flush();
                }
            });
        }
    });
    eprintln!("vsprt: {} pairs in {:.0} s", done.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
}

/// `ktools vdata <variants,...> <games> <nodes> <seed> <out-dir> [threads] [max-seconds]`:
/// self-play records for the residual nets (scripts/evalnet/train.py --ni 39). Every game
/// starts with 2 to 4 random turns; then, at each turn start where the mover is not in check,
/// one record: eval_full's inputs for the mover, its handcrafted value, the search's score
/// (teacher), the result for the mover (1, 0.5, 0) and the game number, as float32. Searches
/// use `nodes` +-15%. Files: <out-dir>/vdata_<variant>_<seed>.bin.
pub fn vdata_cli(args: &[String]) {
    use super::eval::eval;
    use std::io::Write;
    let kinds: Vec<(Kind, String)> = args[0].split(',').map(|s| (Kind::parse(s).expect("variant"), s.to_string())).collect();
    let games: usize = args[1].parse().expect("games");
    let nodes: u64 = args[2].parse().expect("nodes");
    let seed: u64 = args[3].parse().expect("seed");
    let dir = args[4].clone();
    let threads: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let max_s: u64 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(0);
    let files: Vec<Mutex<std::io::BufWriter<std::fs::File>>> = kinds
        .iter()
        .map(|(_, n)| Mutex::new(std::io::BufWriter::new(std::fs::File::create(format!("{dir}/vdata_{n}_{seed}.bin")).expect("out file"))))
        .collect();
    let t0 = std::time::Instant::now();
    let next = AtomicUsize::new(0);
    let recs = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                if max_s > 0 && t0.elapsed().as_secs() >= max_s {
                    break;
                }
                let g = next.fetch_add(1, Ordering::SeqCst);
                if g >= games {
                    break;
                }
                let vi = g % kinds.len();
                let kind = kinds[vi].0;
                let mut rng = Rng((seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (g as u64 + 1).wrapping_mul(104_729)) | 1);
                let mut out: Vec<(usize, Vec<u8>)> = Vec::new();
                let result = with_rules!(kind, RU, {
                    let mut p = start(kind);
                    let open = 2 + rng.below(6);
                    let mut turn = 0;
                    let mut last = (0usize, 0i32);
                    // (Past 12 timelines a game goes to the side its last search liked.)
                    while p.over.is_none() && turn < 200 && p.lmax - p.lmin < 12 {
                        let mover = p.to_move();
                        let steps = if turn < open {
                            random_turn::<RU>(&mut p, &mut rng)
                        } else {
                            let n = nodes * (85 + rng.below(31) as u64) / 100;
                            let mut s = Search::<RU>::new(p.clone(), 8);
                            let t = s.think(&Limits { depth: 64, nodes: n, movetime: Some(Duration::from_millis(400)), level: 8, multipv: 1 }, &mut |_| {});
                            last = (mover, t.score);
                            if !t.turn.is_empty() && !p.in_check::<RU>(mover) {
                                let n = (p.geo.w * p.geo.h) as usize;
                                let (a, z) = p.active_range();
                                let mut raw = vec![0u8, n as u8, p.geo.w as u8, mover as u8];
                                raw.extend_from_slice(&(eval::<RU>(&p, mover).clamp(-3000, 3000) as i16).to_le_bytes());
                                raw.extend_from_slice(&(t.score.clamp(-3000, 3000) as i16).to_le_bytes());
                                raw.extend_from_slice(&[0, p.must(mover).len() as u8]);
                                raw.extend_from_slice(&(turn as u16).to_le_bytes());
                                raw.extend_from_slice(&(g as u32).to_le_bytes());
                                for l in p.lmin..=p.lmax {
                                    let Some(line) = p.line(l) else { continue };
                                    let v = line.start + line.boards.len() as i32 - 1;
                                    raw[0] += 1;
                                    raw.push(if l < a || l > z { 2 } else { (((v + 1) & 1) as usize != mover) as u8 });
                                    raw.extend_from_slice(&line.last().sq[..n]);
                                }
                                out.push((mover, raw));
                            }
                            if t.turn.is_empty() { None } else { Some(t.turn) }
                        };
                        turn += 1;
                        let Some(steps) = steps else {
                            p.no_legal_turn::<RU>(mover);
                            break;
                        };
                        for st in &steps {
                            std::mem::forget(super::play_step::<RU>(&mut p, st));
                            if p.over.is_some() {
                                break;
                            }
                        }
                        if p.over.is_none() {
                            std::mem::forget(p.begin_turn::<RU>());
                        }
                    }
                    match p.over {
                        Some(Some(w)) => w as i32,
                        None if last.1.abs() >= 200 => (if last.1 > 0 { last.0 } else { 1 - last.0 }) as i32,
                        _ => -1,
                    }
                });
                let mut buf = Vec::new();
                for (mover, raw) in &mut out {
                    raw[8] = if result < 0 { 1 } else if result as usize == *mover { 2 } else { 0 };
                    buf.extend_from_slice(raw);
                }
                recs.fetch_add(out.len(), Ordering::SeqCst);
                let mut f = files[vi].lock().unwrap();
                let _ = f.write_all(&buf);
                let _ = f.flush();
            });
        }
    });
    eprintln!("vdata: {} games, {} records in {:.0} s", next.load(Ordering::SeqCst).min(games), recs.load(Ordering::SeqCst), t0.elapsed().as_secs_f64());
}
