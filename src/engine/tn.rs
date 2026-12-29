//! Search settings of a match of groups (games/fact/factpatch8.py).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (group, now, up, down)
const FACTORS: [(usize, i32, i32, i32); 13] = [
    (0, 16, 23, 11), // d_moves
    (1, 40, 62, 26), // d_max
    (2, 33, 50, 22), // d_third
    (3, 25, 65, -15), // late
    (4, 5, 18, -8), // lines
    (5, 15, 32, 0), // boards
    (6, 40, 90, -10), // lead
    (7, 135, 180, 95), // change
    (8, 160, 205, 125), // fall
    (9, 170, 225, 125), // narrow
    (10, 142, 185, 108), // branch
    (11, 73, 92, 58), // start
    (12, 75, 96, 57), // settled
];

static V: [AtomicI32; 13] = [AtomicI32::new(16), AtomicI32::new(40), AtomicI32::new(33), AtomicI32::new(25), AtomicI32::new(5), AtomicI32::new(15), AtomicI32::new(40), AtomicI32::new(135), AtomicI32::new(160), AtomicI32::new(170), AtomicI32::new(142), AtomicI32::new(73), AtomicI32::new(75)];

#[inline(always)]
pub fn d_moves() -> i32 {
    V[0].load(Relaxed)
}
#[inline(always)]
pub fn d_max() -> i32 {
    V[1].load(Relaxed)
}
#[inline(always)]
pub fn d_third() -> i32 {
    V[2].load(Relaxed)
}
#[inline(always)]
pub fn late() -> i32 {
    V[3].load(Relaxed)
}
#[inline(always)]
pub fn lines() -> i32 {
    V[4].load(Relaxed)
}
#[inline(always)]
pub fn boards() -> i32 {
    V[5].load(Relaxed)
}
#[inline(always)]
pub fn lead() -> i32 {
    V[6].load(Relaxed)
}
#[inline(always)]
pub fn change() -> i32 {
    V[7].load(Relaxed)
}
#[inline(always)]
pub fn fall() -> i32 {
    V[8].load(Relaxed)
}
#[inline(always)]
pub fn narrow() -> i32 {
    V[9].load(Relaxed)
}
#[inline(always)]
pub fn branch() -> i32 {
    V[10].load(Relaxed)
}
#[inline(always)]
pub fn start() -> i32 {
    V[11].load(Relaxed)
}
#[inline(always)]
pub fn settled() -> i32 {
    V[12].load(Relaxed)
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
