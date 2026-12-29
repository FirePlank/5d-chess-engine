//! Static evaluation of the rule variants, generic over the variant: material, centralisation
//! and pawn progress on every timeline's latest board (inactive timelines count half), plus each
//! variant's own terms (Atomic's exposed kings, Duck's open kings, Hex's mobility-weighted
//! values), and the move-ordering helpers (Atomic's explosion gain, Duck's placement scores).

use super::pos::*;

/// Piece values (centipawns) by kind code; the king's material is not counted (every board has
/// one and losing it ends the game).
pub fn values<RU: Rules>() -> [i32; 16] {
    let mut v = [0; 16];
    if RU::ATOMIC {
        // Atomic (Multi-Variant Stockfish's ratios): pawns survive blasts so gain value, a
        // knight is about two pawns, the queen about six.
        v[P as usize] = 100;
        v[N as usize] = 190;
        v[B as usize] = 230;
        v[R as usize] = 330;
        v[Q as usize] = 600;
    } else if RU::HEX {
        // Gliński's board (Jocly's values, the knight raised for its twelve targets and three
        // colours, the rook for its six long lines).
        v[P as usize] = 100;
        v[N as usize] = 310;
        v[B as usize] = 290;
        v[R as usize] = 520;
        v[Q as usize] = 920;
    } else {
        // Duck (wakwak's hand-written eval, PeSTO middlegame values).
        v[P as usize] = 90;
        v[N as usize] = 330;
        v[B as usize] = 360;
        v[R as usize] = 490;
        v[Q as usize] = 1000;
    }
    v[C as usize] = 300;
    v[U as usize] = 380;
    v[D as usize] = 330;
    v[S as usize] = 800;
    v
}

/// The value of a piece code for move ordering (kings big).
#[inline]
pub fn order_value(vals: &[i32; 16], c: u8) -> i32 {
    if kind(c) == K { 20000 } else { vals[kind(c) as usize] }
}

/// Centralisation weight per kind (centipawns per step towards the centre).
const CENTRE_W: [i32; 16] = [0, 2, 8, 4, 1, 2, 0, 4, 4, 4, 2, 0, 0, 0, 0, 0];
/// Hex: large for knights and kings, linear for rooks and queens, near zero for bishops.
const CENTRE_HEX: [i32; 16] = [0, 2, 10, 1, 4, 3, 0, 4, 4, 4, 2, 0, 0, 0, 0, 0];

/// Features per side of the residual net (src/variant/net.rs), in [`eval_full`]'s order.
pub const NS: usize = 17;
/// Global features.
pub const NG: usize = 5;
/// Net inputs: the side to move's block, the other side's, the globals.
pub const NI: usize = 2 * NS + NG;

/// The position's value for seat `s` (centipawns): the handcrafted value plus the variant's
/// residual net, if one is embedded.
pub fn eval<RU: Rules>(p: &Pos, s: usize) -> i32 {
    let (net, pnet) = (super::net::get::<RU>(), super::pnet::get::<RU>());
    if net.is_none() && pnet.is_none() {
        return eval_full::<RU>(p, s, None);
    }
    // The nets know positions from the side to move's view (their records are turn starts): a
    // finished turn not yet handed over is valued as the next seat's.
    let stm = p.to_move();
    let mut v = match net {
        None => eval_full::<RU>(p, stm, None),
        Some(net) => {
            let mut x = [0f32; NI];
            eval_full::<RU>(p, stm, Some(&mut x)) + net.residual(&x)
        }
    };
    v += pnet.map_or(0, |n| n.value(p, stm));
    if stm == s { v } else { -v }
}

/// The handcrafted value for seat `s`, and with `feats` the net's inputs from `s`'s view
/// (`s` is the seat to move whenever the search evaluates).
pub fn eval_full<RU: Rules>(p: &Pos, s: usize, feats: Option<&mut [f32; NI]>) -> i32 {
    eval_parts::<RU>(p, s, feats).0
}

/// Kairos's weaker levels: the value as a player who understands only `understanding` percent
/// of the multiverse sees it. The board-local part (material, centralisation, pawn progress,
/// king safety, every timeline's board at full weight) is always seen; the rest (timeline slots,
/// boards to move, inactive timelines counting half, the residual net) only in part.
pub fn eval_skill<RU: Rules>(p: &Pos, s: usize, understanding: i32) -> i32 {
    let full = eval::<RU>(p, s);
    if understanding >= 100 {
        return full;
    }
    let local = eval_parts::<RU>(p, s, None).1;
    local + ((full as i64 - local as i64) * understanding as i64 / 100) as i32
}

/// The handcrafted value for seat `s` and its board-local part (see [`eval_skill`]).
fn eval_parts<RU: Rules>(p: &Pos, s: usize, feats: Option<&mut [f32; NI]>) -> (i32, i32) {
    let g = &*p.geo;
    let mut local = [0i32; 2];
    // Per seat: [0..5) material counts P N B R Q on active boards, [5..10) on inactive ones,
    // 10 other pieces (active), 11 centralisation, 12 pawn progress, 13 king terms (pawns,
    // active), 14 active boards without its king, 15 timelines it created, 16 active boards it
    // moves next on.
    let mut f = [[0f32; NS]; 2];
    let want = feats.is_some();
    let mut n_active = 0;
    let mut n_inactive = 0;
    let vals = values::<RU>();
    let n = (g.w * g.h) as usize;
    let maxc = g.centre[..n].iter().zip(g.on.iter()).filter(|p| *p.1).map(|p| *p.0).max().unwrap_or(4);
    let mut sc = [0i32; 2];
    let (a, b) = p.active_range();
    let tw = tl_weights();
    let mut created = [0i32; 2];
    for l in p.lmin..=p.lmax {
        let Some(line) = p.line(l) else { continue };
        if line.creator >= 0 {
            created[line.creator as usize & 1] += 1;
        }
        let brd = line.last();
        let active = l >= a && l <= b;
        let wt = if active { 2 } else { 1 };
        if active {
            // Kairos's "boards to move": every active board the seat moves next on.
            let v = line.start + line.boards.len() as i32 - 1;
            sc[((v + 1) & 1) as usize] += 2 * tw.1;
            n_active += 1;
            if want {
                f[((v + 1) & 1) as usize][16] += 1.0;
            }
        } else {
            n_inactive += 1;
        }
        let mut side = [0i32; 2];
        let mut kings = [usize::MAX; 2];
        for i in 0..n {
            let c = brd.sq[i];
            if c == 0 || kind(c) == DUCK {
                continue;
            }
            let k = kind(c) as usize;
            let t = seat(c);
            let cw = if RU::HEX { CENTRE_HEX[k] } else { CENTRE_W[k] };
            let mut v = vals[k] + cw * (maxc - g.centre[i]);
            let mut prog = 0;
            if k == P as usize {
                // Progress towards promotion.
                let (_, y) = g.xy(i);
                let adv = if t == 0 { y } else { g.h - 1 - y };
                prog = adv * adv * 2;
                v += prog;
            }
            if want && k != K as usize {
                let slot = match kind(c) {
                    P => Some(0),
                    N => Some(1),
                    B => Some(2),
                    R => Some(3),
                    Q => Some(4),
                    _ => None,
                };
                match slot {
                    Some(j) => f[t][j + if active { 0 } else { 5 }] += 1.0,
                    None if active => f[t][10] += 1.0,
                    None => {}
                }
                if active {
                    f[t][11] += (cw * (maxc - g.centre[i])) as f32 / 100.0;
                    f[t][12] += prog as f32 / 100.0;
                }
            }
            if k == K as usize {
                kings[t] = i;
            }
            side[t] += v;
        }
        let before = side;
        if RU::ATOMIC {
            atomic_kings(brd, g, &kings, &mut side);
        } else if RU::DUCK {
            duck_kings(brd, g, &kings, &mut side);
        } else {
            hex_kings(brd, g, &kings, &mut side);
        }
        if want && active {
            for t in 0..2 {
                f[t][13] += (side[t] - before[t]) as f32 / 100.0;
                if kings[t] == usize::MAX {
                    f[t][14] += 1.0;
                }
            }
        }
        sc[0] += side[0] * wt;
        sc[1] += side[1] * wt;
        local[0] += side[0];
        local[1] += side[1];
    }
    // Kairos's timeline slots: each seat may lead the other by one timeline and keep it active,
    // so a spare slot is a threat (a new active board) the other side can't answer in kind.
    for t in 0..2 {
        sc[t] += 2 * tw.0 * (1 + created[1 - t] - created[t]).clamp(0, 4);
    }
    // Tempo: the side to move's next step is worth something (without it, a search ending on
    // the mover's own step reads higher than one ending on the reply: scores flip by depth).
    // Half the score swing between odd and even depths from the start position; not in Duck
    // chess, where it lost (-18).
    let tempo = if RU::HEX { 25 } else if RU::ATOMIC { 13 } else { 0 };
    let base = (sc[s] - sc[1 - s]) / 2 + if p.to_move() == s { tempo } else { -tempo };
    if let Some(x) = feats {
        for t in 0..2 {
            f[t][15] = created[t] as f32;
        }
        x[..NS].copy_from_slice(&f[s]);
        x[NS..2 * NS].copy_from_slice(&f[1 - s]);
        let gl = &mut x[2 * NS..];
        gl[0] = n_active as f32;
        gl[1] = n_inactive as f32;
        gl[2] = (base as f32 / 100.0).clamp(-30.0, 30.0);
        gl[3] = p.must(s).len() as f32;
        gl[4] = if p.to_move() == s { 1.0 } else { 0.0 };
    }
    (base, local[s] - local[1 - s] + if p.to_move() == s { tempo } else { -tempo })
}

/// The default timeline weights (slot, board to move), in centipawns.
const TL_WEIGHTS: (i32, i32) = (500, 0);

thread_local! {
    static TW: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

/// Tuning (ktools vmatch): this thread's timeline weights, None for the defaults.
pub fn set_tl_weights(w: Option<(i32, i32)>) {
    TW.with(|c| c.set(w));
}

fn tl_weights() -> (i32, i32) {
    TW.with(|c| c.get()).unwrap_or(TL_WEIGHTS)
}

#[inline]
fn neighbours(g: &Geo, i: usize, mut f: impl FnMut(usize)) {
    let (x, y) = g.xy(i);
    for dx in -1..=1 {
        for dy in -1..=1 {
            if (dx != 0 || dy != 0) && g.on_xy(x + dx, y + dy) {
                f(g.idx(x + dx, y + dy));
            }
        }
    }
}

/// Atomic: a king touching the enemy king can't be blown up; otherwise every piece next to it
/// is a fuse (capturing it explodes the king), worse with enemy pieces close by.
fn atomic_kings(b: &Board, g: &Geo, kings: &[usize; 2], side: &mut [i32; 2]) {
    if kings[0] == usize::MAX || kings[1] == usize::MAX {
        return;
    }
    let (x0, y0) = g.xy(kings[0]);
    let (x1, y1) = g.xy(kings[1]);
    if (x0 - x1).abs() <= 1 && (y0 - y1).abs() <= 1 {
        return; // touching kings: neither can be exploded
    }
    for t in 0..2 {
        let ki = kings[t];
        let mut fuses = 0;
        neighbours(g, ki, |j| {
            let c = b.sq[j];
            if c != 0 && kind(c) != DUCK {
                fuses += 1;
            }
        });
        // Enemy pieces within two steps (they can reach the fuses).
        let (kx, ky) = g.xy(ki);
        let mut near = 0;
        for dx in -2..=2 {
            for dy in -2..=2 {
                if g.on_xy(kx + dx, ky + dy) {
                    let c = b.sq[g.idx(kx + dx, ky + dy)];
                    if c != 0 && kind(c) != DUCK && seat(c) != t && kind(c) != K {
                        near += if kind(c) == P { 1 } else { 2 };
                    }
                }
            }
        }
        side[t] -= fuses * (6 + 10 * near) + near * 8;
    }
}

/// Duck chess: no check, so an open king is lost to one slider; pawn cover and few enemy
/// pieces close by keep it safe.
fn duck_kings(b: &Board, g: &Geo, kings: &[usize; 2], side: &mut [i32; 2]) {
    for t in 0..2 {
        let ki = kings[t];
        if ki == usize::MAX {
            continue;
        }
        let mut cover = 0;
        neighbours(g, ki, |j| {
            let c = b.sq[j];
            if c != 0 && kind(c) != DUCK && seat(c) == t {
                cover += 1;
            }
        });
        let (kx, ky) = g.xy(ki);
        let mut near = 0;
        for dx in -2..=2 {
            for dy in -2..=2 {
                if g.on_xy(kx + dx, ky + dy) {
                    let c = b.sq[g.idx(kx + dx, ky + dy)];
                    if c != 0 && kind(c) != DUCK && seat(c) != t {
                        near += 1;
                    }
                }
            }
        }
        side[t] += cover.min(3) * 12 - near * 14;
    }
}

/// Hex: cover around the king and enemies near it.
fn hex_kings(b: &Board, g: &Geo, kings: &[usize; 2], side: &mut [i32; 2]) {
    for t in 0..2 {
        let ki = kings[t];
        if ki == usize::MAX {
            continue;
        }
        let (kx, ky) = g.xy(ki);
        let mut cover = 0;
        let mut near = 0;
        for dx in -2..=2 {
            for dy in -2..=2 {
                if (dx != 0 || dy != 0) && g.on_xy(kx + dx, ky + dy) {
                    let c = b.sq[g.idx(kx + dx, ky + dy)];
                    if c == 0 || kind(c) == DUCK {
                        continue;
                    }
                    if seat(c) == t {
                        cover += 1;
                    } else {
                        near += 1;
                    }
                }
            }
        }
        side[t] += cover.min(4) * 6 - near * 10;
    }
}

/// Atomic: what a capture gains for its mover, by the explosion's victims (the capture square
/// and its non-pawn neighbours, the capturing piece included). Kings: +-20000.
pub fn atomic_gain<RU: Rules>(p: &Pos, m: &Move, vals: &[i32; 16]) -> i32 {
    let g = &*p.geo;
    let src = p.board_at(m.fl, m.fv).unwrap();
    let pc = src.sq[m.fs as usize];
    let s = seat(pc);
    let tb = p.board_at(m.tl, m.tv).unwrap();
    let spare = p.spares_kings(m);
    let mut gain = order_value(vals, m.cap) - order_value(vals, pc);
    let (x, y) = g.xy(m.ts as usize);
    for dx in -1..=1 {
        for dy in -1..=1 {
            if (dx == 0 && dy == 0) || !g.on_xy(x + dx, y + dy) || (p.plus_blast && dx != 0 && dy != 0) {
                continue;
            }
            let j = g.idx(x + dx, y + dy);
            if j == m.fs as usize && m.same_board() {
                continue; // the capturer's own square, counted above
            }
            let c = tb.sq[j];
            if c == 0 || kind(c) == DUCK || kind(c) == P || (spare && kind(c) == K) {
                continue;
            }
            let v = order_value(vals, c);
            gain += if seat(c) == s { -v } else { v };
        }
    }
    gain
}

/// Duck placements on board (l, v) for the seat that just moved (`s`), scored: blocking the
/// other side's slider lines onto `s`'s pieces (the king most), cutting the other side's pawn
/// pushes, taking squares next to its king, and not blocking `s`'s own lines.
pub fn duck_scores<RU: Rules>(p: &Pos, s: usize, opts: &[(i32, i32, u8)], out: &mut Vec<i32>) {
    out.clear();
    let Some(&(l, v, _)) = opts.first() else { return };
    let g = &*p.geo;
    let b = p.board_at(l, v).unwrap();
    let vals = values::<RU>();
    let n = (g.w * g.h) as usize;
    let mut score = [0i32; MAXSQ];
    for i in 0..n {
        let c = b.sq[i];
        if c == 0 || kind(c) == DUCK {
            continue;
        }
        let t = seat(c);
        let k = kind(c);
        let (x, y) = g.xy(i);
        let slides = &g.slides[k as usize];
        for &[dx, dy, dt, dl] in slides {
            if dt != 0 || dl != 0 {
                continue;
            }
            let mut j = 1;
            let mut path: [u8; 16] = [0; 16];
            let mut np = 0;
            loop {
                let (tx, ty) = (x + dx * j, y + dy * j);
                if !g.on_xy(tx, ty) {
                    break;
                }
                let ti = g.idx(tx, ty);
                let q = b.sq[ti];
                if q == 0 {
                    if np < 16 {
                        path[np] = ti as u8;
                        np += 1;
                    }
                    j += 1;
                    continue;
                }
                if kind(q) != DUCK && seat(q) != t {
                    let target = order_value(&vals, q).min(3000);
                    let worth = if t != s {
                        // The other side's line onto our piece: block it.
                        (target - vals[k as usize] / 3).max(target / 4)
                    } else {
                        // Our line onto theirs: keep it open.
                        -(target / 3)
                    };
                    for &pi in &path[..np] {
                        score[pi as usize] = if worth > 0 { score[pi as usize].max(worth) } else { score[pi as usize] + worth };
                    }
                }
                break;
            }
        }
        if t != s {
            if k == P {
                // The square in front of their pawn.
                let fy = FWD[t];
                if g.on_xy(x, y + fy) {
                    score[g.idx(x, y + fy)] += 15;
                }
            } else if k == K {
                neighbours(g, i, |j| score[j] += 20);
            }
        }
    }
    for &(_, _, i) in opts {
        out.push(score[i as usize] - g.centre[i as usize]);
    }
}
