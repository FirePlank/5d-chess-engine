//! Search settings of a factorial match (games/fact).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (now, up, down)
const FACTORS: [(i32, i32, i32); 93] = [
    (200, 250, 160), // rfp
    (5600, 7200, 4000), // razor_base
    (3200, 4300, 2100), // razor_sq
    (3800, 5000, 2800), // probcut
    (3, 4, 2), // probcut_r
    (800, 1400, 250), // fut_base
    (1200, 1500, 900), // fut_ply
    (300, 700, 0), // nmp_near
    (150, 180, 125), // nmp_r
    (29, 37, 22), // nmp_rd
    (3, 4, 2), // iir_depth
    (100, 145, 60), // sing_margin
    (4, 5, 3), // sing_depth
    (4, 6, 3), // sing_cap
    (90, 110, 70), // lmr_base
    (300, 345, 255), // lmr_div
    (4, 5, 3), // lmr_index
    (800, 1300, 300), // lmr_pv
    (1400, 2000, 800), // lmr_cut
    (1300, 1900, 700), // lmr_ttcap
    (2800, 3800, 2000), // lmr_eval
    (2048, 3072, 1024), // lmr_eval_hi
    (10000, 14000, 7000), // hist_lmr
    (3, 4, 2), // cut_count
    (6, 8, 4), // root_lmr_index
    (3, 4, 2), // pv_cap
    (100, 125, 78), // lmp
    (20, 40, 8), // see_quiet
    (100, 170, 40), // see_quiet_min
    (210, 270, 155), // hist_mul
    (1600, 2400, 900), // hist_cap
    (115, 153, 82), // hist_malus
    (150, 195, 110), // cap_mul
    (200, 260, 150), // cap_malus
    (712, 1000, 430), // cont2
    (512, 700, 350), // cont_div
    (341, 500, 200), // ord_cap
    (341, 500, 220), // ord_quiet
    (-250, 350, -850), // ord_travel
    (1700, 2600, 900), // ord_king
    (15, 20, 10), // ord_exch
    (300, 1500, -1500), // act_travel
    (3000, 8000, 0), // act_board
    (12, 16, 8), // batch
    (4, 7, 2), // lone_checks
    (3, 4, 2), // qcap
    (2, 3, 1), // qcap_last
    (96, 112, 80), // gain_lone
    (112, 131, 93), // gain_two
    (96, 116, 76), // gain_three
    (80, 100, 56), // gain_more
    (750, 1000, 530), // asp
    (2160, 2900, 1450), // behind_cost
    (270, 360, 190), // behind_turn
    (2000, 2700, 1400), // branch_cost
    (260, 340, 190), // branch_turn
    (24, 28, 20), // tm_moves
    (15, 23, 7), // tm_boards
    (500, 650, 362), // tm_max
    (130, 155, 108), // tm_check
    (142, 165, 120), // tm_branch
    (170, 210, 130), // tm_narrow
    (86, 95, 75), // tm_effort
    (75, 92, 58), // tm_settled
    (7200, 10000, 5000), // tm_fall_div
    (160, 185, 135), // tm_fall_hi
    (75, 88, 60), // tm_fall_lo
    (135, 165, 105), // tm_inst
    (270, 350, 220), // tm_inst_cap
    (73, 84, 62), // tm_start
    (3, 4, 2), // rfp_depth
    (16384, 24576, 10922), // hist_max
    (100, 160, 50), // pv_learn
    (25, 45, 5), // tm_late
    (8, 16, 0), // tm_tl
    (40, 50, 30), // sing_r
    (40, 80, 0), // clock_lead
    (100, 150, 50), // fut_travel
    (-8, -2, -14), // lmp_tl
    (100, 140, 70), // val_p
    (400, 480, 330), // val_n
    (450, 540, 370), // val_b
    (330, 440, 250), // val_r
    (1400, 1700, 1150), // val_q
    (100, 150, 50), // rfp_imp
    (0, 50, -50), // rfp_worse
    (0, 400, -400), // lmr_imp
    (0, 400, -400), // lmr_worse
    (0, 1, 0), // imp_all
    (0, 1, 0), // tt_eval
    (0, 600, -600), // lmr_ttd
    (0, 1, 0), // hist_over
    (0, 1, 0), // breply_pv
];

static V: [AtomicI32; 93] = [AtomicI32::new(200), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(3800), AtomicI32::new(3), AtomicI32::new(800), AtomicI32::new(1200), AtomicI32::new(300), AtomicI32::new(150), AtomicI32::new(29), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(4), AtomicI32::new(90), AtomicI32::new(300), AtomicI32::new(4), AtomicI32::new(800), AtomicI32::new(1400), AtomicI32::new(1300), AtomicI32::new(2800), AtomicI32::new(2048), AtomicI32::new(10000), AtomicI32::new(3), AtomicI32::new(6), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(20), AtomicI32::new(100), AtomicI32::new(210), AtomicI32::new(1600), AtomicI32::new(115), AtomicI32::new(150), AtomicI32::new(200), AtomicI32::new(712), AtomicI32::new(512), AtomicI32::new(341), AtomicI32::new(341), AtomicI32::new(-250), AtomicI32::new(1700), AtomicI32::new(15), AtomicI32::new(300), AtomicI32::new(3000), AtomicI32::new(12), AtomicI32::new(4), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(96), AtomicI32::new(112), AtomicI32::new(96), AtomicI32::new(80), AtomicI32::new(750), AtomicI32::new(2160), AtomicI32::new(270), AtomicI32::new(2000), AtomicI32::new(260), AtomicI32::new(24), AtomicI32::new(15), AtomicI32::new(500), AtomicI32::new(130), AtomicI32::new(142), AtomicI32::new(170), AtomicI32::new(86), AtomicI32::new(75), AtomicI32::new(7200), AtomicI32::new(160), AtomicI32::new(75), AtomicI32::new(135), AtomicI32::new(270), AtomicI32::new(73), AtomicI32::new(3), AtomicI32::new(16384), AtomicI32::new(100), AtomicI32::new(25), AtomicI32::new(8), AtomicI32::new(40), AtomicI32::new(40), AtomicI32::new(100), AtomicI32::new(-8), AtomicI32::new(100), AtomicI32::new(400), AtomicI32::new(450), AtomicI32::new(330), AtomicI32::new(1400), AtomicI32::new(100), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];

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
pub fn lmr_eval() -> i32 {
    V[20].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval_hi() -> i32 {
    V[21].load(Relaxed)
}
#[inline(always)]
pub fn hist_lmr() -> i32 {
    V[22].load(Relaxed)
}
#[inline(always)]
pub fn cut_count() -> i32 {
    V[23].load(Relaxed)
}
#[inline(always)]
pub fn root_lmr_index() -> i32 {
    V[24].load(Relaxed)
}
#[inline(always)]
pub fn pv_cap() -> i32 {
    V[25].load(Relaxed)
}
#[inline(always)]
pub fn lmp() -> i32 {
    V[26].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet() -> i32 {
    V[27].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet_min() -> i32 {
    V[28].load(Relaxed)
}
#[inline(always)]
pub fn hist_mul() -> i32 {
    V[29].load(Relaxed)
}
#[inline(always)]
pub fn hist_cap() -> i32 {
    V[30].load(Relaxed)
}
#[inline(always)]
pub fn hist_malus() -> i32 {
    V[31].load(Relaxed)
}
#[inline(always)]
pub fn cap_mul() -> i32 {
    V[32].load(Relaxed)
}
#[inline(always)]
pub fn cap_malus() -> i32 {
    V[33].load(Relaxed)
}
#[inline(always)]
pub fn cont2() -> i32 {
    V[34].load(Relaxed)
}
#[inline(always)]
pub fn cont_div() -> i32 {
    V[35].load(Relaxed)
}
#[inline(always)]
pub fn ord_cap() -> i32 {
    V[36].load(Relaxed)
}
#[inline(always)]
pub fn ord_quiet() -> i32 {
    V[37].load(Relaxed)
}
#[inline(always)]
pub fn ord_travel() -> i32 {
    V[38].load(Relaxed)
}
#[inline(always)]
pub fn ord_king() -> i32 {
    V[39].load(Relaxed)
}
#[inline(always)]
pub fn ord_exch() -> i32 {
    V[40].load(Relaxed)
}
#[inline(always)]
pub fn act_travel() -> i32 {
    V[41].load(Relaxed)
}
#[inline(always)]
pub fn act_board() -> i32 {
    V[42].load(Relaxed)
}
#[inline(always)]
pub fn batch() -> i32 {
    V[43].load(Relaxed)
}
#[inline(always)]
pub fn lone_checks() -> i32 {
    V[44].load(Relaxed)
}
#[inline(always)]
pub fn qcap() -> i32 {
    V[45].load(Relaxed)
}
#[inline(always)]
pub fn qcap_last() -> i32 {
    V[46].load(Relaxed)
}
#[inline(always)]
pub fn gain_lone() -> i32 {
    V[47].load(Relaxed)
}
#[inline(always)]
pub fn gain_two() -> i32 {
    V[48].load(Relaxed)
}
#[inline(always)]
pub fn gain_three() -> i32 {
    V[49].load(Relaxed)
}
#[inline(always)]
pub fn gain_more() -> i32 {
    V[50].load(Relaxed)
}
#[inline(always)]
pub fn asp() -> i32 {
    V[51].load(Relaxed)
}
#[inline(always)]
pub fn behind_cost() -> i32 {
    V[52].load(Relaxed)
}
#[inline(always)]
pub fn behind_turn() -> i32 {
    V[53].load(Relaxed)
}
#[inline(always)]
pub fn branch_cost() -> i32 {
    V[54].load(Relaxed)
}
#[inline(always)]
pub fn branch_turn() -> i32 {
    V[55].load(Relaxed)
}
#[inline(always)]
pub fn tm_moves() -> i32 {
    V[56].load(Relaxed)
}
#[inline(always)]
pub fn tm_boards() -> i32 {
    V[57].load(Relaxed)
}
#[inline(always)]
pub fn tm_max() -> i32 {
    V[58].load(Relaxed)
}
#[inline(always)]
pub fn tm_check() -> i32 {
    V[59].load(Relaxed)
}
#[inline(always)]
pub fn tm_branch() -> i32 {
    V[60].load(Relaxed)
}
#[inline(always)]
pub fn tm_narrow() -> i32 {
    V[61].load(Relaxed)
}
#[inline(always)]
pub fn tm_effort() -> i32 {
    V[62].load(Relaxed)
}
#[inline(always)]
pub fn tm_settled() -> i32 {
    V[63].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_div() -> i32 {
    V[64].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_hi() -> i32 {
    V[65].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_lo() -> i32 {
    V[66].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst() -> i32 {
    V[67].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst_cap() -> i32 {
    V[68].load(Relaxed)
}
#[inline(always)]
pub fn tm_start() -> i32 {
    V[69].load(Relaxed)
}
#[inline(always)]
pub fn rfp_depth() -> i32 {
    V[70].load(Relaxed)
}
#[inline(always)]
pub fn hist_max() -> i32 {
    V[71].load(Relaxed)
}
#[inline(always)]
pub fn pv_learn() -> i32 {
    V[72].load(Relaxed)
}
#[inline(always)]
pub fn tm_late() -> i32 {
    V[73].load(Relaxed)
}
#[inline(always)]
pub fn tm_tl() -> i32 {
    V[74].load(Relaxed)
}
#[inline(always)]
pub fn sing_r() -> i32 {
    V[75].load(Relaxed)
}
#[inline(always)]
pub fn clock_lead() -> i32 {
    V[76].load(Relaxed)
}
#[inline(always)]
pub fn fut_travel() -> i32 {
    V[77].load(Relaxed)
}
#[inline(always)]
pub fn lmp_tl() -> i32 {
    V[78].load(Relaxed)
}
#[inline(always)]
pub fn val_p() -> i32 {
    V[79].load(Relaxed)
}
#[inline(always)]
pub fn val_n() -> i32 {
    V[80].load(Relaxed)
}
#[inline(always)]
pub fn val_b() -> i32 {
    V[81].load(Relaxed)
}
#[inline(always)]
pub fn val_r() -> i32 {
    V[82].load(Relaxed)
}
#[inline(always)]
pub fn val_q() -> i32 {
    V[83].load(Relaxed)
}
#[inline(always)]
pub fn rfp_imp() -> i32 {
    V[84].load(Relaxed)
}
#[inline(always)]
pub fn rfp_worse() -> i32 {
    V[85].load(Relaxed)
}
#[inline(always)]
pub fn lmr_imp() -> i32 {
    V[86].load(Relaxed)
}
#[inline(always)]
pub fn lmr_worse() -> i32 {
    V[87].load(Relaxed)
}
#[inline(always)]
pub fn imp_all() -> i32 {
    V[88].load(Relaxed)
}
#[inline(always)]
pub fn tt_eval() -> i32 {
    V[89].load(Relaxed)
}
#[inline(always)]
pub fn lmr_ttd() -> i32 {
    V[90].load(Relaxed)
}
#[inline(always)]
pub fn hist_over() -> i32 {
    V[91].load(Relaxed)
}
#[inline(always)]
pub fn breply_pv() -> i32 {
    V[92].load(Relaxed)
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
