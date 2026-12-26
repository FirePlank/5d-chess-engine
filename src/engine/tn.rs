//! Search settings of a factorial match (games/fact).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (now, up, down)
const FACTORS: [(i32, i32, i32); 74] = [
    (200, 260, 140), // rfp
    (5600, 7200, 4000), // razor_base
    (3200, 4300, 2100), // razor_sq
    (2000, 2700, 1300), // probcut
    (4, 5, 3), // probcut_r
    (480, 900, 100), // fut_base
    (1200, 1500, 900), // fut_ply
    (1000, 1700, 300), // nmp_near
    (128, 150, 106), // nmp_r
    (16, 21, 11), // nmp_rd
    (4, 5, 3), // iir_depth
    (100, 145, 60), // sing_margin
    (4, 5, 3), // sing_depth
    (3, 4, 2), // sing_cap
    (100, 122, 78), // lmr_base
    (300, 345, 255), // lmr_div
    (4, 5, 3), // lmr_index
    (1024, 1500, 550), // lmr_pv
    (1024, 1600, 450), // lmr_cut
    (1024, 1600, 450), // lmr_ttcap
    (1024, 1600, 450), // lmr_threat
    (2400, 3400, 1700), // lmr_eval
    (2048, 3072, 1024), // lmr_eval_hi
    (10000, 14000, 7000), // hist_lmr
    (2, 3, 1), // cut_count
    (6, 8, 4), // root_lmr_index
    (4, 6, 3), // pv_cap
    (100, 125, 80), // lmp
    (30, 60, 12), // see_quiet
    (100, 170, 40), // see_quiet_min
    (150, 195, 110), // hist_mul
    (1600, 2400, 900), // hist_cap
    (147, 195, 105), // hist_malus
    (150, 195, 110), // cap_mul
    (147, 195, 105), // cap_malus
    (712, 1000, 430), // cont2
    (512, 700, 350), // cont_div
    (256, 400, 130), // ord_cap
    (341, 500, 220), // ord_quiet
    (2000, 4000, 0), // ord_threat
    (150, 1200, -800), // ord_travel
    (200, 900, -400), // ord_king
    (10, 14, 7), // ord_exch
    (85, 200, 0), // act_quiet
    (300, 1500, -1500), // act_travel
    (3000, 8000, 0), // act_board
    (12, 16, 8), // batch
    (4, 7, 2), // lone_checks
    (400, 700, 150), // big_threat
    (3, 4, 2), // qcap
    (2, 3, 1), // qcap_last
    (96, 112, 80), // gain_lone
    (128, 150, 106), // gain_two
    (96, 116, 76), // gain_three
    (80, 100, 56), // gain_more
    (750, 1000, 530), // asp
    (2160, 2900, 1450), // behind_cost
    (192, 270, 120), // behind_turn
    (1800, 2500, 1100), // branch_cost
    (180, 260, 100), // branch_turn
    (24, 28, 20), // tm_moves
    (15, 23, 7), // tm_boards
    (400, 520, 290), // tm_max
    (130, 155, 108), // tm_check
    (120, 142, 100), // tm_branch
    (170, 210, 130), // tm_narrow
    (90, 96, 80), // tm_effort
    (75, 92, 58), // tm_settled
    (7200, 10000, 5000), // tm_fall_div
    (160, 185, 135), // tm_fall_hi
    (75, 88, 60), // tm_fall_lo
    (90, 120, 60), // tm_inst
    (200, 240, 160), // tm_inst_cap
    (65, 75, 55), // tm_start
];

static V: [AtomicI32; 74] = [AtomicI32::new(200), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(2000), AtomicI32::new(4), AtomicI32::new(480), AtomicI32::new(1200), AtomicI32::new(1000), AtomicI32::new(128), AtomicI32::new(16), AtomicI32::new(4), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(300), AtomicI32::new(4), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(2400), AtomicI32::new(2048), AtomicI32::new(10000), AtomicI32::new(2), AtomicI32::new(6), AtomicI32::new(4), AtomicI32::new(100), AtomicI32::new(30), AtomicI32::new(100), AtomicI32::new(150), AtomicI32::new(1600), AtomicI32::new(147), AtomicI32::new(150), AtomicI32::new(147), AtomicI32::new(712), AtomicI32::new(512), AtomicI32::new(256), AtomicI32::new(341), AtomicI32::new(2000), AtomicI32::new(150), AtomicI32::new(200), AtomicI32::new(10), AtomicI32::new(85), AtomicI32::new(300), AtomicI32::new(3000), AtomicI32::new(12), AtomicI32::new(4), AtomicI32::new(400), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(96), AtomicI32::new(128), AtomicI32::new(96), AtomicI32::new(80), AtomicI32::new(750), AtomicI32::new(2160), AtomicI32::new(192), AtomicI32::new(1800), AtomicI32::new(180), AtomicI32::new(24), AtomicI32::new(15), AtomicI32::new(400), AtomicI32::new(130), AtomicI32::new(120), AtomicI32::new(170), AtomicI32::new(90), AtomicI32::new(75), AtomicI32::new(7200), AtomicI32::new(160), AtomicI32::new(75), AtomicI32::new(90), AtomicI32::new(200), AtomicI32::new(65)];

#[inline(always)]
pub fn rfp() -> i32 {
    V[0].load(Relaxed)
}
#[inline(always)]
pub fn razor_base() -> i32 {
    V[1].load(Relaxed)
}
#[inline(always)]
pub fn razor_sq() -> i32 {
    V[2].load(Relaxed)
}
#[inline(always)]
pub fn probcut() -> i32 {
    V[3].load(Relaxed)
}
#[inline(always)]
pub fn probcut_r() -> i32 {
    V[4].load(Relaxed)
}
#[inline(always)]
pub fn fut_base() -> i32 {
    V[5].load(Relaxed)
}
#[inline(always)]
pub fn fut_ply() -> i32 {
    V[6].load(Relaxed)
}
#[inline(always)]
pub fn nmp_near() -> i32 {
    V[7].load(Relaxed)
}
#[inline(always)]
pub fn nmp_r() -> i32 {
    V[8].load(Relaxed)
}
#[inline(always)]
pub fn nmp_rd() -> i32 {
    V[9].load(Relaxed)
}
#[inline(always)]
pub fn iir_depth() -> i32 {
    V[10].load(Relaxed)
}
#[inline(always)]
pub fn sing_margin() -> i32 {
    V[11].load(Relaxed)
}
#[inline(always)]
pub fn sing_depth() -> i32 {
    V[12].load(Relaxed)
}
#[inline(always)]
pub fn sing_cap() -> i32 {
    V[13].load(Relaxed)
}
#[inline(always)]
pub fn lmr_base() -> i32 {
    V[14].load(Relaxed)
}
#[inline(always)]
pub fn lmr_div() -> i32 {
    V[15].load(Relaxed)
}
#[inline(always)]
pub fn lmr_index() -> i32 {
    V[16].load(Relaxed)
}
#[inline(always)]
pub fn lmr_pv() -> i32 {
    V[17].load(Relaxed)
}
#[inline(always)]
pub fn lmr_cut() -> i32 {
    V[18].load(Relaxed)
}
#[inline(always)]
pub fn lmr_ttcap() -> i32 {
    V[19].load(Relaxed)
}
#[inline(always)]
pub fn lmr_threat() -> i32 {
    V[20].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval() -> i32 {
    V[21].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval_hi() -> i32 {
    V[22].load(Relaxed)
}
#[inline(always)]
pub fn hist_lmr() -> i32 {
    V[23].load(Relaxed)
}
#[inline(always)]
pub fn cut_count() -> i32 {
    V[24].load(Relaxed)
}
#[inline(always)]
pub fn root_lmr_index() -> i32 {
    V[25].load(Relaxed)
}
#[inline(always)]
pub fn pv_cap() -> i32 {
    V[26].load(Relaxed)
}
#[inline(always)]
pub fn lmp() -> i32 {
    V[27].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet() -> i32 {
    V[28].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet_min() -> i32 {
    V[29].load(Relaxed)
}
#[inline(always)]
pub fn hist_mul() -> i32 {
    V[30].load(Relaxed)
}
#[inline(always)]
pub fn hist_cap() -> i32 {
    V[31].load(Relaxed)
}
#[inline(always)]
pub fn hist_malus() -> i32 {
    V[32].load(Relaxed)
}
#[inline(always)]
pub fn cap_mul() -> i32 {
    V[33].load(Relaxed)
}
#[inline(always)]
pub fn cap_malus() -> i32 {
    V[34].load(Relaxed)
}
#[inline(always)]
pub fn cont2() -> i32 {
    V[35].load(Relaxed)
}
#[inline(always)]
pub fn cont_div() -> i32 {
    V[36].load(Relaxed)
}
#[inline(always)]
pub fn ord_cap() -> i32 {
    V[37].load(Relaxed)
}
#[inline(always)]
pub fn ord_quiet() -> i32 {
    V[38].load(Relaxed)
}
#[inline(always)]
pub fn ord_threat() -> i32 {
    V[39].load(Relaxed)
}
#[inline(always)]
pub fn ord_travel() -> i32 {
    V[40].load(Relaxed)
}
#[inline(always)]
pub fn ord_king() -> i32 {
    V[41].load(Relaxed)
}
#[inline(always)]
pub fn ord_exch() -> i32 {
    V[42].load(Relaxed)
}
#[inline(always)]
pub fn act_quiet() -> i32 {
    V[43].load(Relaxed)
}
#[inline(always)]
pub fn act_travel() -> i32 {
    V[44].load(Relaxed)
}
#[inline(always)]
pub fn act_board() -> i32 {
    V[45].load(Relaxed)
}
#[inline(always)]
pub fn batch() -> i32 {
    V[46].load(Relaxed)
}
#[inline(always)]
pub fn lone_checks() -> i32 {
    V[47].load(Relaxed)
}
#[inline(always)]
pub fn big_threat() -> i32 {
    V[48].load(Relaxed)
}
#[inline(always)]
pub fn qcap() -> i32 {
    V[49].load(Relaxed)
}
#[inline(always)]
pub fn qcap_last() -> i32 {
    V[50].load(Relaxed)
}
#[inline(always)]
pub fn gain_lone() -> i32 {
    V[51].load(Relaxed)
}
#[inline(always)]
pub fn gain_two() -> i32 {
    V[52].load(Relaxed)
}
#[inline(always)]
pub fn gain_three() -> i32 {
    V[53].load(Relaxed)
}
#[inline(always)]
pub fn gain_more() -> i32 {
    V[54].load(Relaxed)
}
#[inline(always)]
pub fn asp() -> i32 {
    V[55].load(Relaxed)
}
#[inline(always)]
pub fn behind_cost() -> i32 {
    V[56].load(Relaxed)
}
#[inline(always)]
pub fn behind_turn() -> i32 {
    V[57].load(Relaxed)
}
#[inline(always)]
pub fn branch_cost() -> i32 {
    V[58].load(Relaxed)
}
#[inline(always)]
pub fn branch_turn() -> i32 {
    V[59].load(Relaxed)
}
#[inline(always)]
pub fn tm_moves() -> i32 {
    V[60].load(Relaxed)
}
#[inline(always)]
pub fn tm_boards() -> i32 {
    V[61].load(Relaxed)
}
#[inline(always)]
pub fn tm_max() -> i32 {
    V[62].load(Relaxed)
}
#[inline(always)]
pub fn tm_check() -> i32 {
    V[63].load(Relaxed)
}
#[inline(always)]
pub fn tm_branch() -> i32 {
    V[64].load(Relaxed)
}
#[inline(always)]
pub fn tm_narrow() -> i32 {
    V[65].load(Relaxed)
}
#[inline(always)]
pub fn tm_effort() -> i32 {
    V[66].load(Relaxed)
}
#[inline(always)]
pub fn tm_settled() -> i32 {
    V[67].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_div() -> i32 {
    V[68].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_hi() -> i32 {
    V[69].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_lo() -> i32 {
    V[70].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst() -> i32 {
    V[71].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst_cap() -> i32 {
    V[72].load(Relaxed)
}
#[inline(always)]
pub fn tm_start() -> i32 {
    V[73].load(Relaxed)
}

fn bit(seed: u64, i: usize) -> bool {
    let mut z = seed.wrapping_add((i as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    (z ^ (z >> 31)) & 1 == 1
}

/// `<seed>:<+|->`: every setting up or down, the other side's the other way; `one:<i>:<+|->` a single one.
pub fn set(v: &str) {
    for (x, f) in V.iter().zip(&FACTORS) {
        x.store(f.0, Relaxed);
    }
    if let Some(r) = v.strip_prefix("one:") {
        let (i, side) = r.split_once(':').expect("one:<i>:<+|->");
        let i: usize = i.parse().expect("index");
        V[i].store(if side == "+" { FACTORS[i].1 } else { FACTORS[i].2 }, Relaxed);
    } else if let Some((seed, side)) = v.split_once(':') {
        let seed: u64 = seed.parse().expect("seed");
        for (i, f) in FACTORS.iter().enumerate() {
            V[i].store(if bit(seed, i) == (side == "+") { f.1 } else { f.2 }, Relaxed);
        }
    }
}
