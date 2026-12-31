//! Search settings of a match of groups (games/fact/factpatch10.py).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (group, now, up, down)
const FACTORS: [(usize, i32, i32, i32); 22] = [
    (0, 100, 140, 72), // lmp
    (1, 90, 68, 112), // lmr_base
    (1, 300, 340, 262), // lmr_div
    (2, 150, 120, 185), // nmp_r
    (2, 29, 22, 37), // nmp_rd
    (3, 200, 260, 150), // rfp
    (3, 5600, 7200, 4000), // razor_base
    (3, 3200, 4300, 2300), // razor_sq
    (3, 800, 1500, 200), // fut_base
    (3, 1200, 1500, 900), // fut_ply
    (4, 4600, 6200, 3300), // probcut
    (5, 20, 42, 8), // see_quiet
    (5, 100, 170, 40), // see_quiet_min
    (6, 3, 4, 2), // iir_depth
    (7, 100, 60, 150), // sing_margin
    (7, 4, 3, 5), // sing_depth
    (7, 4, 6, 3), // sing_cap
    (8, 3, 4, 2), // qcap
    (8, 2, 3, 1), // qcap_last
    (8, 4, 7, 2), // lone_checks
    (9, 3, 4, 2), // pv_cap
    (9, 5, 7, 3), // root_lmr_index
];

static V: [AtomicI32; 22] = [AtomicI32::new(100), AtomicI32::new(90), AtomicI32::new(300), AtomicI32::new(150), AtomicI32::new(29), AtomicI32::new(200), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(800), AtomicI32::new(1200), AtomicI32::new(4600), AtomicI32::new(20), AtomicI32::new(100), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(4), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(4), AtomicI32::new(3), AtomicI32::new(5)];

#[inline(always)]
pub fn lmp() -> i32 {
    V[0].load(Relaxed)
}
#[inline(always)]
pub fn lmr_base() -> i32 {
    V[1].load(Relaxed)
}
#[inline(always)]
pub fn lmr_div() -> i32 {
    V[2].load(Relaxed)
}
#[inline(always)]
pub fn nmp_r() -> i32 {
    V[3].load(Relaxed)
}
#[inline(always)]
pub fn nmp_rd() -> i32 {
    V[4].load(Relaxed)
}
#[inline(always)]
pub fn rfp() -> i32 {
    V[5].load(Relaxed)
}
#[inline(always)]
pub fn razor_base() -> i32 {
    V[6].load(Relaxed)
}
#[inline(always)]
pub fn razor_sq() -> i32 {
    V[7].load(Relaxed)
}
#[inline(always)]
pub fn fut_base() -> i32 {
    V[8].load(Relaxed)
}
#[inline(always)]
pub fn fut_ply() -> i32 {
    V[9].load(Relaxed)
}
#[inline(always)]
pub fn probcut() -> i32 {
    V[10].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet() -> i32 {
    V[11].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet_min() -> i32 {
    V[12].load(Relaxed)
}
#[inline(always)]
pub fn iir_depth() -> i32 {
    V[13].load(Relaxed)
}
#[inline(always)]
pub fn sing_margin() -> i32 {
    V[14].load(Relaxed)
}
#[inline(always)]
pub fn sing_depth() -> i32 {
    V[15].load(Relaxed)
}
#[inline(always)]
pub fn sing_cap() -> i32 {
    V[16].load(Relaxed)
}
#[inline(always)]
pub fn qcap() -> i32 {
    V[17].load(Relaxed)
}
#[inline(always)]
pub fn qcap_last() -> i32 {
    V[18].load(Relaxed)
}
#[inline(always)]
pub fn lone_checks() -> i32 {
    V[19].load(Relaxed)
}
#[inline(always)]
pub fn pv_cap() -> i32 {
    V[20].load(Relaxed)
}
#[inline(always)]
pub fn root_lmr_index() -> i32 {
    V[21].load(Relaxed)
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
