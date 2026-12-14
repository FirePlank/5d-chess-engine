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
