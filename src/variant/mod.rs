//! The rule variants of the site (5d-chess-lab): Atomic 5D, Duck 5D and Hex 5D, played and
//! analysed by their own search, apart from the standard engine (nothing here is called by it,
//! so the standard engine is the same code with or without the `variants` feature).
//!
//! Positions come from the site's variant core as JSON (see [`parse_state`]): the core is the
//! source of truth for the rules, and [`pos`] follows it function by function. Each variant is
//! a [`pos::Rules`] type; the search and the rules are generic over it, so every variant's code
//! is compiled for it alone (as Peras compiles its variants), with no runtime switches.

pub mod eval;
pub mod four;
pub mod four_api;
pub mod four_search;
pub mod net;
pub mod pnet;
pub mod play;
pub mod pos;
pub mod search;
pub mod skill;
#[cfg(test)]
mod tests;

use crate::obj;
use crate::web::json::Json;
use pos::*;
use std::sync::Arc;

/// Which variant a request is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Atomic,
    Duck,
    Hex,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "atomic" => Kind::Atomic,
            "duck" => Kind::Duck,
            "hex" => Kind::Hex,
            _ => return None,
        })
    }
}

/// Run `$body` with `$R` the variant's rules type.
#[macro_export]
macro_rules! with_rules {
    ($kind:expr, $R:ident, $body:expr) => {
        match $kind {
            $crate::variant::Kind::Atomic => {
                type $R = $crate::variant::pos::Atomic;
                $body
            }
            $crate::variant::Kind::Duck => {
                type $R = $crate::variant::pos::Duck;
                $body
            }
            $crate::variant::Kind::Hex => {
                type $R = $crate::variant::pos::Hex;
                $body
            }
        }
    };
}

fn mask(s: Option<&str>, n: usize, default: bool) -> [bool; MAXSQ] {
    let mut m = [false; MAXSQ];
    match s {
        Some(s) => {
            for (i, c) in s.bytes().take(n).enumerate() {
                m[i] = c == b'1';
            }
        }
        None => m[..n].iter_mut().for_each(|x| *x = default),
    }
    m
}

fn mask_str(m: &[bool; MAXSQ], n: usize) -> String {
    m[..n].iter().map(|&b| if b { '1' } else { '0' }).collect()
}

/// A board from its tokens: per square (y * w + x, y from 0) `.` empty, `@` the duck, or a piece
/// letter (upper case White, lower case Black) followed by `*` if it has not moved.
pub fn parse_board(s: &str, n: usize) -> Result<Board, String> {
    let mut b = Board::empty();
    let bytes = s.as_bytes();
    let (mut i, mut j) = (0, 0);
    while i < bytes.len() {
        if j >= n {
            return Err("board has too many squares".into());
        }
        let c = bytes[i];
        i += 1;
        b.sq[j] = match c {
            b'.' => 0,
            b'@' => DUCK,
            _ => {
                let lower = c.to_ascii_lowercase();
                let k = LETTERS.iter().position(|&x| x == lower).filter(|&k| k > 0).ok_or_else(|| format!("bad piece {}", c as char))? as u8;
                let s = if c.is_ascii_lowercase() { 1 } else { 0 };
                let star = i < bytes.len() && bytes[i] == b'*';
                if star {
                    i += 1;
                }
                piece(k, s) | if star { 0 } else { MOVED }
            }
        };
        j += 1;
    }
    if j != n {
        return Err(format!("board has {j} squares, not {n}"));
    }
    b.rehash();
    Ok(b)
}

pub fn board_str(b: &Board, n: usize) -> String {
    let mut s = String::with_capacity(n + 8);
    for &c in &b.sq[..n] {
        if c == 0 {
            s.push('.');
        } else if kind(c) == DUCK {
            s.push('@');
        } else {
            let l = LETTERS[kind(c) as usize] as char;
            s.push(if seat(c) == 0 { l.to_ascii_uppercase() } else { l });
            if !moved(c) {
                s.push('*');
            }
        }
    }
    s
}

/// A position from the core's state as JSON (the site's `variantState`):
/// `{w, h, even, mask, promo: [m0, m1], home: [m0, m1], hex, branchSpares, lines: [{l, start,
/// creator, boards: [tokens]}], alive, over: null | {winners, draw}, sleeping: [{seat, by, l}],
/// pending: [[l, v]]}`; masks are '0'/'1' strings over the squares.
pub fn parse_state(j: &Json) -> Result<Pos, String> {
    let w = j.get("w").int().ok_or("missing w")? as i32;
    let h = j.get("h").int().ok_or("missing h")? as i32;
    let n = (w * h) as usize;
    if w <= 0 || h <= 0 || n > MAXSQ {
        return Err(format!("board size {w}x{h} is not supported"));
    }
    let on = mask(j.get("mask").str(), n, true);
    let pr = j.get("promo").arr();
    let mut promo = [[false; MAXSQ]; 2];
    let mut home = [[false; MAXSQ]; 2];
    for s in 0..2 {
        promo[s] = match pr.get(s).and_then(|x| x.str()) {
            Some(m) => mask(Some(m), n, false),
            None => {
                // The square boards' rule: the far rank.
                let mut m = [false; MAXSQ];
                for x in 0..w {
                    m[(if s == 0 { (h - 1) * w } else { 0 } + x) as usize] = true;
                }
                m
            }
        };
        home[s] = mask(j.get("home").arr().get(s).and_then(|x| x.str()), n, false);
    }
    let hex = j.get("hex").bool().unwrap_or(false);
    let geo = Arc::new(Geo::new(w, h, on, promo, home, hex));
    let mut lines = Vec::new();
    for line in j.get("lines").arr() {
        let l = line.get("l").int().ok_or("line without l")? as i32;
        if !(-LOFF + 2..LOFF - 2).contains(&l) {
            return Err("too many timelines".into());
        }
        let start = line.get("start").int().ok_or("line without start")? as i32;
        let creator = line.get("creator").int().unwrap_or(-1) as i8;
        let boards = line.get("boards").arr().iter().map(|b| parse_board(b.str().unwrap_or(""), n)).collect::<Result<Vec<_>, _>>()?;
        if boards.is_empty() {
            return Err("timeline without boards".into());
        }
        lines.push((l, start, creator, boards));
    }
    if lines.is_empty() {
        return Err("no timelines".into());
    }
    let mut p = Pos::new(geo, j.get("even").bool().unwrap_or(false), lines);
    p.branch_spares = j.get("branchSpares").bool().unwrap_or(true);
    p.young_spares = j.get("youngSpares").bool().unwrap_or(false);
    p.plus_blast = j.get("plusBlast").bool().unwrap_or(false);
    p.royals_sleep = j.get("royalsSleep").bool().unwrap_or(false);
    let alive = j.get("alive").arr();
    for s in 0..2 {
        p.alive[s] = alive.get(s).and_then(|a| a.bool()).unwrap_or(true);
    }
    let over = j.get("over");
    if !over.is_null() {
        p.over = Some(if over.get("draw").bool() == Some(true) { None } else { over.get("winners").arr().first().and_then(|x| x.int()).map(|x| x as u8) });
    }
    for d in j.get("sleeping").arr() {
        p.sleeping.push(Sleep { seat: d.get("seat").int().unwrap_or(0) as u8, by: d.get("by").int().unwrap_or(0) as u8, l: d.get("l").int().unwrap_or(0) as i32 });
    }
    for q in j.get("pending").arr() {
        let a = q.arr();
        if a.len() >= 2 {
            p.pending.push((a[0].int().unwrap_or(0) as i32, a[1].int().unwrap_or(0) as i32));
        }
    }
    Ok(p)
}

/// The position as JSON in [`parse_state`]'s form.
pub fn state_json(p: &Pos) -> Json {
    let g = &*p.geo;
    let n = (g.w * g.h) as usize;
    let lines: Vec<Json> = p
        .line_ids()
        .map(|l| {
            let line = p.line(l).unwrap();
            obj![("l", l), ("start", line.start), ("creator", line.creator as i32), ("boards", Json::Arr(line.boards.iter().map(|b| Json::from(board_str(b, n))).collect()))]
        })
        .collect();
    let over = match p.over {
        None => Json::Null,
        Some(None) => obj![("winners", Json::Arr(vec![])), ("draw", true)],
        Some(Some(s)) => obj![("winners", Json::Arr(vec![Json::from(s as i32)])), ("draw", false)],
    };
    obj![
        ("w", g.w),
        ("h", g.h),
        ("even", p.even),
        ("hex", g.hex),
        ("mask", mask_str(&g.on, n)),
        ("promo", Json::Arr(vec![mask_str(&g.promo[0], n).into(), mask_str(&g.promo[1], n).into()])),
        ("home", Json::Arr(vec![mask_str(&g.home[0], n).into(), mask_str(&g.home[1], n).into()])),
        ("branchSpares", p.branch_spares),
        ("youngSpares", p.young_spares),
        ("plusBlast", p.plus_blast),
        ("royalsSleep", p.royals_sleep),
        ("lines", Json::Arr(lines)),
        ("alive", Json::Arr(vec![p.alive[0].into(), p.alive[1].into()])),
        ("over", over),
        ("sleeping", Json::Arr(p.sleeping.iter().map(|d| obj![("seat", d.seat as i32), ("by", d.by as i32), ("l", d.l)]).collect())),
        ("pending", Json::Arr(p.pending.iter().map(|&(l, v)| Json::Arr(vec![l.into(), v.into()])).collect())),
    ]
}

/// A step as the core records it: a move [l, v, x, y, l2, v2, x2, y2], a placement [l, v, x, y].
pub fn step_json(p: &Pos, st: &Step) -> Json {
    let g = &*p.geo;
    match *st {
        Step::Move(m) => {
            let (x, y) = g.xy(m.fs as usize);
            let (x2, y2) = g.xy(m.ts as usize);
            Json::Arr([m.fl, m.fv, x, y, m.tl, m.tv, x2, y2].iter().map(|&c| Json::from(c)).collect())
        }
        Step::Place(l, v, i) => {
            let (x, y) = g.xy(i as usize);
            Json::Arr([l, v, x, y].iter().map(|&c| Json::from(c)).collect())
        }
        Step::Submit => Json::from("submit"),
    }
}

/// The step of `seat` that record `r` names in position `p`, if it is legal.
pub fn parse_step<RU: Rules>(p: &Pos, s: usize, r: &Json) -> Result<Step, String> {
    let a: Vec<i64> = r.arr().iter().filter_map(|x| x.int()).collect();
    let g = &*p.geo;
    if a.len() == 4 {
        let (l, v, x, y) = (a[0] as i32, a[1] as i32, a[2] as i32, a[3] as i32);
        let mut opts = Vec::new();
        p.place_options(&mut opts);
        if !g.on_xy(x, y) || !opts.contains(&(l, v, g.idx(x, y) as u8)) {
            return Err(format!("illegal placement {a:?}"));
        }
        return Ok(Step::Place(l, v, g.idx(x, y) as u8));
    }
    if a.len() != 8 {
        return Err("bad step".into());
    }
    let (l, v, x, y) = (a[0] as i32, a[1] as i32, a[2] as i32, a[3] as i32);
    if !g.on_xy(x, y) || !g.on_xy(a[6] as i32, a[7] as i32) || p.line_end(l) != v || seat_of(v) != s || !p.pending.is_empty() || p.over.is_some() {
        return Err(format!("illegal move {a:?}"));
    }
    let mut ms = Vec::new();
    p.piece_moves::<RU>(l, v, g.idx(x, y), &mut ms);
    let ts = g.idx(a[6] as i32, a[7] as i32) as u8;
    ms.into_iter()
        .find(|m| m.tl == a[4] as i32 && m.tv == a[5] as i32 && m.ts == ts && p.allowed::<RU>(m))
        .map(Step::Move)
        .ok_or_else(|| format!("illegal move {a:?}"))
}

/// Play a step (a submit runs the next turn's start, as the core's `submitTurn`).
pub fn play_step<RU: Rules>(p: &mut Pos, st: &Step) -> Undo {
    match *st {
        Step::Move(m) => p.apply::<RU>(&m),
        Step::Place(l, v, i) => p.place(l, v, i),
        Step::Submit => p.begin_turn::<RU>(),
    }
}

/// The steps `seat` may take now: placements, moves (every one of its latest boards'), and
/// whether it may submit.
pub fn steps<RU: Rules>(p: &Pos, s: usize) -> (Vec<Step>, bool) {
    let mut out = Vec::new();
    if p.over.is_some() {
        return (out, false);
    }
    if !p.pending.is_empty() {
        let mut o = Vec::new();
        p.place_options(&mut o);
        out.extend(o.into_iter().map(|(l, v, i)| Step::Place(l, v, i)));
        return (out, false);
    }
    let mut ms = Vec::new();
    p.seat_moves::<RU>(s, &mut ms, |_, _| true);
    out.extend(ms.into_iter().map(Step::Move));
    let sub = p.to_move() != s && p.can_submit::<RU>(s);
    (out, sub)
}

/// Perft over steps: moves and placements of the seat moving, plus the submit (which starts
/// the next turn); a finished game is one leaf. The site's harness counts the same with the core.
pub fn perft<RU: Rules>(p: &mut Pos, s: usize, depth: u32) -> u64 {
    if depth == 0 || p.over.is_some() {
        return 1;
    }
    let (st, sub) = steps::<RU>(p, s);
    let mut n = 0;
    for x in &st {
        let u = play_step::<RU>(p, x);
        n += perft::<RU>(p, s, depth - 1);
        p.undo(u);
    }
    if sub {
        let u = p.begin_turn::<RU>();
        let next = if p.over.is_some() { s } else { p.to_move() };
        n += perft::<RU>(p, next, depth - 1);
        p.undo(u);
    }
    n
}

/// Debugging: perft that checks every undo gives the position back (state and hash).
fn undo_check<RU: Rules>(p: &mut Pos, s: usize, depth: u32) -> Option<(Vec<Json>, Json, Json)> {
    if depth == 0 || p.over.is_some() {
        return None;
    }
    let (st, sub) = steps::<RU>(p, s);
    let before = state_json(p);
    let h = p.hash;
    for x in &st {
        let rec = step_json(p, x);
        let u = play_step::<RU>(p, x);
        let deeper = undo_check::<RU>(p, s, depth - 1);
        p.undo(u);
        if let Some((mut path, b, a)) = deeper {
            path.insert(0, rec);
            return Some((path, b, a));
        }
        let after = state_json(p);
        if after.to_string() != before.to_string() || p.hash != h {
            return Some((vec![rec], before, after));
        }
    }
    if sub {
        let u = p.begin_turn::<RU>();
        let next = if p.over.is_some() { s } else { p.to_move() };
        let deeper = undo_check::<RU>(p, next, depth - 1);
        p.undo(u);
        if let Some((mut path, b, a)) = deeper {
            path.insert(0, Json::from("submit"));
            return Some((path, b, a));
        }
        let after = state_json(p);
        if after.to_string() != before.to_string() || p.hash != h {
            return Some((vec![Json::from("submit")], before, after));
        }
    }
    None
}

/// The rules commands of the JSON API (`vmoves`, `vplay`, `vperft`, `vsearch`).
pub fn command(cmd: &str, j: &Json, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
    if j.get("variant").str() == Some("four") {
        return four_api::command(cmd, j, info);
    }
    let kind = Kind::parse(j.get("variant").str().unwrap_or("")).ok_or("unknown variant")?;
    let mut p = parse_state(j.get("state"))?;
    with_rules!(kind, RU, command_for::<RU>(cmd, j, &mut p, info))
}

fn command_for<RU: Rules>(cmd: &str, j: &Json, p: &mut Pos, info: &mut dyn FnMut(&str)) -> Result<Json, String> {
    let to_move = p.to_move();
    let seat = j.get("seat").int().map(|s| s as usize).unwrap_or(to_move);
    match cmd {
        "vmoves" => {
            let (st, sub) = steps::<RU>(p, seat);
            let mut moves: Vec<Json> = st.iter().map(|x| step_json(p, x)).collect();
            moves.sort_by_key(|a| a.to_string());
            Ok(obj![
                ("steps", Json::Arr(moves)),
                ("submit", sub),
                ("toMove", to_move as i32),
                ("present", p.present_v()),
                ("must", Json::Arr(p.must(seat).into_iter().map(Json::from).collect())),
                ("may", Json::Arr(p.may(seat).into_iter().map(Json::from).collect())),
                ("active", Json::Arr(p.line_ids().filter(|&l| p.is_active(l)).map(Json::from).collect())),
            ])
        }
        "vplay" => {
            for r in j.get("steps").arr() {
                let st = if r.str() == Some("submit") {
                    if !p.can_submit::<RU>(seat) {
                        return Err("the turn may not be submitted".into());
                    }
                    Step::Submit
                } else {
                    parse_step::<RU>(p, seat, r)?
                };
                let u = play_step::<RU>(p, &st);
                std::mem::forget(u);
            }
            Ok(obj![("state", state_json(p))])
        }
        "vperft" => {
            let d = j.get("depth").int().unwrap_or(1).max(0) as u32;
            if j.get("check").bool() == Some(true) {
                // Debugging: the first step whose undo does not give the position back.
                return Ok(match undo_check::<RU>(p, seat, d) {
                    Some((path, before, after)) => obj![("path", Json::Arr(path)), ("before", before), ("after", after)],
                    None => obj![("ok", true)],
                });
            }
            Ok(obj![("count", perft::<RU>(p, seat, d) as f64)])
        }
        "vsearch" => search::search_json::<RU>(p, j, info),
        _ => Err(format!("unknown command {cmd}")),
    }
}
