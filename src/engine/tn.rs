//! Search settings of a match of groups (games/fact/factpatch9.py).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (group, now, up, down)
const FACTORS: [(usize, i32, i32, i32); 18] = [
    (0, 5, 6, 4), // lmp1
    (1, 8, 10, 6), // lmp2
    (2, 11, 14, 8), // lmp3
    (3, 14, 18, 11), // lmp4
    (4, 900, 1800, 300), // short_at
    (5, 100, 130, 60), // short_pv
    (6, 100, 130, 75), // over
    (7, 100, 130, 75), // no_tt
    (8, 100, 130, 75), // tt_cap
    (9, 100, 130, 75), // falling
    (10, 100, 140, 70), // refuted
    (11, 100, 140, 70), // was_pv
    (12, 100, 130, 75), // after_null
    (13, 50, 70, 35), // chk_low
    (14, 100, 130, 70), // chk_high
    (15, 100, 150, 60), // pruned_w
    (16, 4, 6, 1), // lone_short
    (17, 2800, 3500, 2200), // lmr_eval
];

static V: [AtomicI32; 18] = [AtomicI32::new(5), AtomicI32::new(8), AtomicI32::new(11), AtomicI32::new(14), AtomicI32::new(900), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(50), AtomicI32::new(100), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(2800)];

#[inline(always)]
pub fn lmp1() -> i32 {
    V[0].load(Relaxed)
}
#[inline(always)]
pub fn lmp2() -> i32 {
    V[1].load(Relaxed)
}
#[inline(always)]
pub fn lmp3() -> i32 {
    V[2].load(Relaxed)
}
#[inline(always)]
pub fn lmp4() -> i32 {
    V[3].load(Relaxed)
}
#[inline(always)]
pub fn short_at() -> i32 {
    V[4].load(Relaxed)
}
#[inline(always)]
pub fn short_pv() -> i32 {
    V[5].load(Relaxed)
}
#[inline(always)]
pub fn over() -> i32 {
    V[6].load(Relaxed)
}
#[inline(always)]
pub fn no_tt() -> i32 {
    V[7].load(Relaxed)
}
#[inline(always)]
pub fn tt_cap() -> i32 {
    V[8].load(Relaxed)
}
#[inline(always)]
pub fn falling() -> i32 {
    V[9].load(Relaxed)
}
#[inline(always)]
pub fn refuted() -> i32 {
    V[10].load(Relaxed)
}
#[inline(always)]
pub fn was_pv() -> i32 {
    V[11].load(Relaxed)
}
#[inline(always)]
pub fn after_null() -> i32 {
    V[12].load(Relaxed)
}
#[inline(always)]
pub fn chk_low() -> i32 {
    V[13].load(Relaxed)
}
#[inline(always)]
pub fn chk_high() -> i32 {
    V[14].load(Relaxed)
}
#[inline(always)]
pub fn pruned_w() -> i32 {
    V[15].load(Relaxed)
}
#[inline(always)]
pub fn lone_short() -> i32 {
    V[16].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval() -> i32 {
    V[17].load(Relaxed)
}

fn bit(seed: u64, i: usize) -> bool {
    let mut z = seed.wrapping_add((i as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    (z ^ (z >> 31)) & 1 == 1
}

/// `<seed>:<+|->`: every group up or down, the other side's the other way; `one:<group>:<+|->` a single one.
pub fn set(v: &str) {
    for (x, f) in V.iter().zip(&FACTORS) {
        x.store(f.1, Relaxed);
    }
    if let Some(r) = v.strip_prefix("one:") {
        let (g, side) = r.split_once(':').expect("one:<group>:<+|->");
        let g: usize = g.parse().expect("group");
        for (x, f) in V.iter().zip(&FACTORS).filter(|(_, f)| f.0 == g) {
            x.store(if side == "+" { f.2 } else { f.3 }, Relaxed);
        }
    } else if let Some((seed, side)) = v.split_once(':') {
        let seed: u64 = seed.parse().expect("seed");
        for (x, f) in V.iter().zip(&FACTORS) {
            x.store(if bit(seed, f.0) == (side == "+") { f.2 } else { f.3 }, Relaxed);
        }
    }
}
