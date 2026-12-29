//! Kairos's levels 1 to 7 in the rule variants, as standard 5D's (src/engine/skill.rs): two
//! strength axes, board-local chess (search depth and nodes) and multiverse understanding (the
//! share of the evaluation's timeline terms seen, extra plies to reason through a move to another
//! board), and a root that samples plausible mistakes among a few candidate turns instead of
//! always playing the best, never giving material away for nothing.
use super::eval::{order_value, values};
use super::pos::*;

#[derive(Clone, Copy)]
pub struct Config {
    /// Search depth (moves) and nodes.
    pub depth: i32,
    pub nodes: u64,
    /// Root turns compared (MultiPV).
    pub candidates: usize,
    /// Percent of the evaluation's multiverse terms understood.
    pub understanding: i32,
    /// Extra plies spent on a move to another board (time travel, a jump across timelines).
    pub travel_reduction: i32,
    /// Gumbel sampling temperature (centipawns).
    pub temperature: f64,
    /// Extra immediate material loss allowed against the safest candidate (centipawns).
    pub material_slack: i32,
    /// Most a candidate may score below the best plausible one (centipawns).
    pub max_loss: i32,
}

/// Standard's ladder (its temperature and loss bound in its internal units, eight to the
/// centipawn, here in centipawns); depths in moves, as the variant search counts them.
const CONFIGS: [Config; 7] = [
    Config { depth: 2, nodes: 6_000, candidates: 8, understanding: 8, travel_reduction: 2, temperature: 140.0 / 8.0, material_slack: 100, max_loss: 600 / 8 },
    Config { depth: 2, nodes: 12_000, candidates: 8, understanding: 16, travel_reduction: 2, temperature: 110.0 / 8.0, material_slack: 85, max_loss: 480 / 8 },
    Config { depth: 3, nodes: 24_000, candidates: 8, understanding: 27, travel_reduction: 2, temperature: 85.0 / 8.0, material_slack: 70, max_loss: 380 / 8 },
    Config { depth: 3, nodes: 48_000, candidates: 8, understanding: 35, travel_reduction: 2, temperature: 65.0 / 8.0, material_slack: 55, max_loss: 290 / 8 },
    Config { depth: 4, nodes: 96_000, candidates: 8, understanding: 55, travel_reduction: 1, temperature: 45.0 / 8.0, material_slack: 40, max_loss: 210 / 8 },
    Config { depth: 5, nodes: 243_000, candidates: 6, understanding: 72, travel_reduction: 1, temperature: 28.0 / 8.0, material_slack: 25, max_loss: 140 / 8 },
    Config { depth: 7, nodes: 729_000, candidates: 4, understanding: 100, travel_reduction: 0, temperature: 12.0 / 8.0, material_slack: 10, max_loss: 70 / 8 },
];

/// Level 1 to 7's settings (8: full strength, none of these).
pub fn config(level: u8) -> Config {
    CONFIGS[usize::from(level.clamp(1, 7) - 1)]
}

/// Material of each seat on every timeline's latest board (kings and ducks not counted).
pub fn material(p: &Pos, vals: &[i32; 16], seats: usize) -> [i32; 4] {
    let mut m = [0; 4];
    let n = (p.geo.w * p.geo.h) as usize;
    for l in p.line_ids() {
        let Some(line) = p.line(l) else { continue };
        let b = line.last();
        for i in 0..n {
            let c = b.sq[i];
            if c == 0 || kind(c) == DUCK || kind(c) == K {
                continue;
            }
            let s = seat(c);
            if s < seats {
                m[s] += vals[kind(c) as usize];
            }
        }
    }
    m
}

/// What `mover` stands to lose at once after its turn (two players): on each board the opponent
/// moves next, its best capture on that board less `mover`'s best recapture there (so an equal
/// trade is no loss), summed over boards. Only captures on the same board: overlooking an attack
/// across time stays possible.
pub fn material_risk<RU: Rules>(p: &mut Pos, mover: usize) -> i32 {
    let vals = values::<RU>();
    let opp = 1 - mover;
    let ids: Vec<i32> = p.line_ids().collect();
    let mut loss = 0;
    let mut caps = Vec::new();
    let mut backs = Vec::new();
    for l in ids {
        let Some(line) = p.line(l) else { continue };
        if seat_of(line.end()) != opp {
            continue;
        }
        caps.clear();
        p.board_moves_f::<RU>(l, &mut caps, true);
        let mut worst = 0;
        for m in caps.clone() {
            if !m.same_board() {
                continue;
            }
            let before = material(p, &vals, 2);
            let u = p.apply::<RU>(&m);
            let gain = if matches!(p.over, Some(Some(w)) if w as usize == opp) {
                order_value(&vals, K)
            } else {
                let after = material(p, &vals, 2);
                let gain = (before[mover] - after[mover]) - (before[opp] - after[opp]);
                let mut back = 0;
                if gain > 0 && p.over.is_none() {
                    backs.clear();
                    p.board_moves_f::<RU>(l, &mut backs, true);
                    for r in backs.clone() {
                        if !r.same_board() {
                            continue;
                        }
                        let u2 = p.apply::<RU>(&r);
                        let a2 = material(p, &vals, 2);
                        let won_king = matches!(p.over, Some(Some(w)) if w as usize == mover);
                        p.undo(u2);
                        back = back.max(if won_king { gain } else { (after[opp] - a2[opp]) - (after[mover] - a2[mover]) });
                    }
                }
                gain - back.min(gain)
            };
            p.undo(u);
            worst = worst.max(gain);
        }
        loss += worst;
    }
    loss
}

/// Sample plausible mistakes (standard's `pick`): among the candidates whose immediate material
/// risk is near the safest one's (unless the search sees enough compensation), each scoring at
/// most `max_loss` below the best, the Gumbel-noised best. Mates are never thrown away.
pub fn pick(scores: &[i32], risks: &[i32], level: u8, mate_bound: i32, mut seed: u64) -> Option<usize> {
    if scores.is_empty() || risks.len() != scores.len() {
        return None;
    }
    let cfg = config(level);
    let best = (0..scores.len()).max_by_key(|&k| scores[k])?;
    if scores[best].abs() >= mate_bound {
        return Some(best);
    }
    let viable = |k: usize| scores[k] > -mate_bound;
    let safest = (0..scores.len()).filter(|&k| viable(k)).map(|k| risks[k]).min()?;
    let safe_score = (0..scores.len()).filter(|&k| viable(k) && risks[k] <= safest.saturating_add(cfg.material_slack)).map(|k| scores[k]).max()?;
    let plausible = |k: usize| {
        let compensation = (i64::from(scores[k]) - i64::from(safe_score)).max(0) * i64::from(cfg.understanding) / 100;
        viable(k) && i64::from(risks[k]) <= i64::from(safest) + i64::from(cfg.material_slack) + compensation
    };
    let best_score = scores.iter().enumerate().filter(|(k, _)| plausible(*k)).map(|(_, s)| *s).max()?;
    let mut best = None;
    let mut value = f64::NEG_INFINITY;
    for (k, &score) in scores.iter().enumerate() {
        if !plausible(k) || best_score.saturating_sub(score) > cfg.max_loss {
            continue;
        }
        seed = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        let u = ((z >> 11) as f64 + 0.5) / ((1u64 << 53) as f64);
        let noisy = f64::from(score) - cfg.temperature * (-u.ln()).ln();
        if noisy > value {
            value = noisy;
            best = Some(k);
        }
    }
    best
}

/// A seed for the sampling: the clock's nanoseconds (wasi has a clock), mixed with `salt`.
pub fn seed(salt: u64) -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    t ^ salt
}
