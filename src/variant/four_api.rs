//! The JSON commands for 4-player 5D (`variant: "four"`): vmoves, vplay, vperft, vsearch, on
//! the site's state (static/js/variants/engine.js `engineState` for the four ruleset):
//! `{mode: "ffa" | "teams", lines: [{l, start, creator, boards: [tokens]}], alive: [4],
//! points: [4], outOrder: [4], outs, over: null | {winners, draw}, sleeping: [{seat, pts, l}]}`.
//! A board's tokens, square by square (y * 14 + x): `.` empty (also the cut corners), else the
//! kind letter, the seat digit, `*` if unmoved and `+` if a promoted queen.

use super::four::*;
use crate::obj;
use crate::web::json::Json;

pub fn parse_board(s: &str) -> Result<Board, String> {
    let mut b = Board::empty();
    let by = s.as_bytes();
    let (mut i, mut j) = (0, 0);
    while i < by.len() {
        if j >= N {
            return Err("board has too many squares".into());
        }
        let c = by[i];
        i += 1;
        if c != b'.' {
            let k = LETTERS.iter().position(|&x| x == c).filter(|&k| k > 0).ok_or_else(|| format!("bad piece {}", c as char))? as u8;
            let s = by.get(i).filter(|d| d.is_ascii_digit()).map(|d| (d - b'0') as usize).ok_or("piece without seat")?;
            i += 1;
            let mut pc = piece(k, s) | MOVED;
            if by.get(i) == Some(&b'*') {
                pc &= !MOVED;
                i += 1;
            }
            if by.get(i) == Some(&b'+') {
                pc |= PROMO;
                i += 1;
            }
            b.sq[j] = pc;
        }
        j += 1;
    }
    if j != N {
        return Err(format!("board has {j} squares, not {N}"));
    }
    b.rehash();
    Ok(b)
}

pub fn board_str(b: &Board) -> String {
    let mut s = String::with_capacity(N * 2);
    for &c in &b.sq {
        if c == 0 {
            s.push('.');
            continue;
        }
        s.push(LETTERS[kind(c) as usize] as char);
        s.push((b'0' + seat(c) as u8) as char);
        if !moved(c) {
            s.push('*');
        }
        if c & PROMO != 0 {
            s.push('+');
        }
    }
    s
}

pub fn parse_state(j: &Json) -> Result<Pos, String> {
    let teams = j.get("mode").str() == Some("teams");
    let mut lines = Vec::new();
    for line in j.get("lines").arr() {
        let l = line.get("l").int().ok_or("line without l")? as i32;
        if !(-LOFF + 2..LOFF - 2).contains(&l) {
            return Err("too many timelines".into());
        }
        let start = line.get("start").int().ok_or("line without start")? as i32;
        let creator = line.get("creator").int().unwrap_or(-1) as i8;
        let boards = line.get("boards").arr().iter().map(|b| parse_board(b.str().unwrap_or(""))).collect::<Result<Vec<_>, _>>()?;
        if boards.is_empty() {
            return Err("timeline without boards".into());
        }
        lines.push((l, start, creator, boards));
    }
    if lines.is_empty() {
        return Err("no timelines".into());
    }
    let mut p = Pos::new(teams, lines);
    p.king_capture = j.get("kingCapture").bool().unwrap_or(false);
    for s in 0..4 {
        p.alive[s] = j.get("alive").arr().get(s).and_then(|a| a.bool()).unwrap_or(true);
        p.points[s] = j.get("points").arr().get(s).and_then(|a| a.int()).unwrap_or(0) as i32;
        p.out_order[s] = j.get("outOrder").arr().get(s).and_then(|a| a.int()).unwrap_or(0) as u8;
    }
    p.outs = j.get("outs").int().unwrap_or(0) as u8;
    let over = j.get("over");
    if !over.is_null() {
        let winners = over.get("winners").arr().iter().filter_map(|x| x.int()).fold(0u8, |a, s| a | 1 << s);
        p.over = Some(Over { winners, draw: over.get("draw").bool() == Some(true) });
    }
    for d in j.get("sleeping").arr() {
        p.sleeping.push(SleepPts { seat: d.get("seat").int().unwrap_or(0) as u8, pts: d.get("pts").int().unwrap_or(0) as i32, l: d.get("l").int().unwrap_or(0) as i32 });
    }
    Ok(p)
}

pub fn state_json(p: &Pos) -> Json {
    let lines: Vec<Json> = p
        .line_ids()
        .map(|l| {
            let line = p.line(l).unwrap();
            obj![("l", l), ("start", line.start), ("creator", line.creator as i32), ("boards", Json::Arr(line.boards.iter().map(|b| Json::from(board_str(b))).collect()))]
        })
        .collect();
    let over = match p.over {
        None => Json::Null,
        Some(o) => obj![("winners", Json::Arr((0..4).filter(|s| o.winners >> s & 1 != 0).map(|s| Json::from(s as i32)).collect())), ("draw", o.draw)],
    };
    obj![
        ("mode", if p.teams { "teams" } else { "ffa" }),
        ("kingCapture", p.king_capture),
        ("lines", Json::Arr(lines)),
        ("alive", Json::Arr(p.alive.iter().map(|&a| Json::from(a)).collect())),
        ("points", Json::Arr(p.points.iter().map(|&a| Json::from(a)).collect())),
        ("outOrder", Json::Arr(p.out_order.iter().map(|&a| Json::from(a as i32)).collect())),
        ("outs", p.outs as i32),
        ("over", over),
        ("sleeping", Json::Arr(p.sleeping.iter().map(|d| obj![("seat", d.seat as i32), ("pts", d.pts), ("l", d.l)]).collect())),
        ("pending", Json::Arr(vec![])),
    ]
}

pub fn step_json(m: &Move) -> Json {
    let (x, y) = xy(m.fs as usize);
    let (x2, y2) = xy(m.ts as usize);
    Json::Arr([m.fl, m.fv, x, y, m.tl, m.tv, x2, y2].iter().map(|&c| Json::from(c)).collect())
}

/// The legal move of `s` that record `r` names.
pub fn parse_step(p: &Pos, s: usize, r: &Json) -> Result<Move, String> {
    let a: Vec<i64> = r.arr().iter().filter_map(|x| x.int()).collect();
    if a.len() != 8 {
        return Err(format!("bad step {r}"));
    }
    let (fl, fv, fs, tl, tv, ts) = (a[0] as i32, a[1] as i32, idx(a[2] as i32, a[3] as i32) as u8, a[4] as i32, a[5] as i32, idx(a[6] as i32, a[7] as i32) as u8);
    if p.line_end(fl) != fv || seat_of(fv) != s {
        return Err(format!("not a latest board of the seat: {r}"));
    }
    let mut ms = Vec::new();
    p.piece_moves(fl, fv, fs as usize, false, &mut ms);
    ms.into_iter().find(|m| m.tl == tl && m.tv == tv && m.ts == ts).ok_or_else(|| format!("illegal step {r}"))
}

/// Every move of `s` from its latest boards, and whether it may submit now.
pub fn steps(p: &mut Pos, s: usize) -> (Vec<Move>, bool) {
    let mut out = Vec::new();
    if p.over.is_some() {
        return (out, false);
    }
    p.seat_moves(s, &mut out, |_, _| true);
    let sub = p.to_move() != s && p.can_submit(s);
    (out, sub)
}

pub fn perft(p: &mut Pos, s: usize, depth: u32) -> u64 {
    if depth == 0 || p.over.is_some() {
        return 1;
    }
    let (ms, sub) = steps(p, s);
    let mut n = 0;
    for m in &ms {
        let u = p.apply(m);
        n += perft(p, s, depth - 1);
        p.undo(u);
    }
    if sub {
        let us = p.submit(s);
        let next = if p.over.is_some() { s } else { p.to_move() };
        n += perft(p, next, depth - 1);
        p.undo_many(us);
    }
    n
}

pub fn command(cmd: &str, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
    let mut p = parse_state(j.get("state"))?;
    let to_move = p.to_move();
    let seat = j.get("seat").int().map(|s| s as usize).unwrap_or(to_move);
    match cmd {
        "vmoves" => {
            let (ms, sub) = steps(&mut p, seat);
            let mut moves: Vec<Json> = ms.iter().map(step_json).collect();
            moves.sort_by_key(|a| a.to_string());
            let active: Vec<Json> = p.line_ids().filter(|&l| p.is_active(l)).map(Json::from).collect();
            Ok(obj![
                ("steps", Json::Arr(moves)),
                ("submit", sub),
                ("toMove", to_move as i32),
                ("present", p.present_v()),
                ("must", Json::Arr(p.must(seat).into_iter().map(Json::from).collect())),
                ("may", Json::Arr(p.may(seat).into_iter().map(Json::from).collect())),
                ("active", Json::Arr(active)),
            ])
        }
        "vplay" => {
            for r in j.get("steps").arr() {
                if r.str() == Some("submit") {
                    if !p.can_submit(seat) {
                        return Err("the turn may not be submitted".into());
                    }
                    std::mem::forget(p.submit(seat));
                } else {
                    let m = parse_step(&p, seat, r)?;
                    std::mem::forget(p.apply(&m));
                }
            }
            Ok(obj![("state", state_json(&p))])
        }
        "vperft" => {
            let d = j.get("depth").int().unwrap_or(1).max(0) as u32;
            Ok(obj![("count", perft(&mut p, seat, d) as f64)])
        }
        "vsearch" => super::four_search::search_json(&mut p, j, info),
        // Debugging: the legal-turn search's answer and turn.
        "vlegal" => {
            let budget = j.get("budget").int().unwrap_or(LEGAL_BUDGET as i64) as usize;
            let lg = p.clone().find_legal_turn(seat, budget);
            let mut o = |_: &Pos, _: &mut Vec<Move>| {};
            let path = p.legal_path(seat, budget, &mut o);
            Ok(obj![("legal", format!("{lg:?}")), ("turn", Json::Arr(path.unwrap_or_default().iter().map(step_json).collect()))])
        }
        _ => Err(format!("unknown command {cmd}")),
    }
}

#[cfg(test)]
mod four_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// The bot's legal-turn finder against the core's search in random games (at turn starts
    /// and part way through turns): never "none" where the core finds a turn or the other way
    /// round, every turn it finds may be submitted, and it answers fast.
    #[test]
    fn four_find_turn_agrees_with_core() {
        // (FOUR_GAMES=40 FOUR_TURNS=120 for a longer run.)
        let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let (games, turns) = (env("FOUR_GAMES", 3), env("FOUR_TURNS", 50));
        let mut decided = 0;
        for g in 0..games {
            let mut rng = (g + 1).wrapping_mul(0x9e3779b97f4a7c15) | 1;
            let mut next = move || {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng
            };
            let mut p = Pos::start(g % 3 == 2);
            std::mem::forget(p.begin_turn());
            for turn in 0..turns {
                if p.over.is_some() {
                    break;
                }
                let s = p.to_move();
                let mut us = Vec::new();
                for _ in 0..next() % 3 {
                    let Some(l) = p.first_must(s) else { break };
                    let mut ms = Vec::new();
                    p.candidates(s, l, &mut ms, false);
                    if ms.is_empty() {
                        break;
                    }
                    us.push(p.apply(&ms[(next() % ms.len() as u64) as usize]));
                    if p.to_move() != s {
                        break;
                    }
                }
                if p.to_move() == s && p.over.is_none() {
                    let core = p.clone().find_legal_turn(s, LEGAL_BUDGET);
                    let t = Instant::now();
                    let mut path = Vec::new();
                    let mine = p.find_turn(s, usize::MAX, Some(t + Duration::from_secs(2)), &mut path);
                    assert!(t.elapsed() < Duration::from_millis(2500), "game {g} turn {turn}: {:?}", t.elapsed());
                    if mine == Legal::Found {
                        let vs: Vec<Undo> = path.iter().map(|m| p.apply(m)).collect();
                        assert!(p.can_submit(s), "game {g} turn {turn}: the turn found may not be submitted");
                        p.undo_many(vs);
                    }
                    assert!(!matches!((core, mine), (Legal::Found, Legal::None) | (Legal::None, Legal::Found)), "game {g} turn {turn}: core {core:?}, finder {mine:?}");
                    decided += (core != Legal::Unknown && mine != Legal::Unknown) as usize;
                }
                p.undo_many(us);
                let mut r2 = next();
                let mut order = |_: &Pos, ms: &mut Vec<Move>| {
                    for i in (1..ms.len()).rev() {
                        r2 ^= r2 << 13;
                        r2 ^= r2 >> 7;
                        r2 ^= r2 << 17;
                        ms.swap(i, (r2 % (i as u64 + 1)) as usize);
                    }
                };
                match p.legal_path(s, 3000, &mut order) {
                    Some(path) => {
                        for m in &path {
                            std::mem::forget(p.apply(m));
                        }
                        std::mem::forget(p.submit(s));
                    }
                    None => {
                        std::mem::forget(p.stuck(s));
                        std::mem::forget(p.begin_turn());
                    }
                }
            }
        }
        assert!(decided > 50, "{decided} positions decided");
    }

    /// Two free-for-all positions (vsprt dumps) where the search's turn could not be submitted:
    /// the active-timeline cache, keyed without creators, kept seat 0's new timeline's activity
    /// for seat 2's (or 1's for 3's) in the same place. Every cache hit is checked in tests.
    #[test]
    fn four_search_turn_submits() {
        for f in ["vfail4_32544_54.json", "vfail4_32544_62.json"] {
            let Ok(text) = std::fs::read_to_string(format!("games/v4sprt/unsub/{f}")) else { continue };
            let st = Json::parse(&text).unwrap();
            let p = parse_state(&st).unwrap();
            let mover = p.to_move();
            for ms in [50.0, 100.0, 200.0] {
                let req = crate::obj![("variant", "four"), ("state", st.clone()), ("movetime", ms), ("hashMb", 16.0)];
                let r = command("vsearch", &req, &mut |_| {}).unwrap();
                let mut q = parse_state(&st).unwrap();
                for s in r.get("turn").arr() {
                    let m = parse_step(&q, mover, s).unwrap();
                    std::mem::forget(q.apply(&m));
                }
                assert!(!r.get("turn").arr().is_empty() && q.can_submit(mover), "{f} at {ms} ms: {}", r.get("turn"));
            }
        }
    }
}

