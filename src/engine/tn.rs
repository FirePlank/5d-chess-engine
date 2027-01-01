//! Search settings of a factorial match (games/fact).
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering::Relaxed};

/// 0 while one timeline is active at the root, else the number of settings: the second half of the list counts.
pub static HALF: AtomicUsize = AtomicUsize::new(0);

pub fn root(timelines: usize) {
    HALF.store(if timelines > 1 { FACTORS.len() / 2 } else { 0 }, Relaxed);
}

/// (now, up, down)
const FACTORS: [(i32, i32, i32); 164] = [
    (200, 245, 200), // rfp@1
    (3, 2, 3), // rfp_depth@1
    (75, 41, 75), // rfp_imp@1
    (30, -4, 30), // rfp_worse@1
    (5600, 7100, 5600), // razor_base@1
    (3200, 3200, 3200), // razor_sq@1
    (4600, 4600, 4600), // probcut@1
    (3, 3, 3), // probcut_r@1
    (800, 312, 800), // fut_base@1
    (1200, 1200, 1200), // fut_ply@1
    (150, 124, 150), // nmp_r@1
    (29, 23, 29), // nmp_rd@1
    (3, 2, 3), // iir_depth@1
    (100, 138, 100), // sing_margin@1
    (4, 5, 4), // sing_depth@1
    (4, 4, 4), // sing_cap@1
    (40, 31, 40), // sing_r@1
    (90, 106, 90), // lmr_base@1
    (300, 300, 300), // lmr_div@1
    (4, 4, 4), // lmr_index@1
    (800, 425, 800), // lmr_pv@1
    (1400, 1925, 1400), // lmr_cut@1
    (1300, 1300, 1300), // lmr_ttcap@1
    (2800, 2800, 2800), // lmr_eval@1
    (2048, 2816, 2048), // lmr_eval_hi@1
    (10000, 13375, 10000), // hist_lmr@1
    (3, 4, 3), // cut_count@1
    (5, 3, 5), // root_lmr_index@1
    (3, 4, 3), // pv_cap@1
    (100, 79, 100), // lmp@1
    (-8, -13, -8), // lmp_tl@1
    (900, 1500, 900), // cap_short@1
    (60, 45, 60), // cap_short_pct@1
    (20, 11, 20), // see_quiet@1
    (100, 160, 100), // see_quiet_min@1
    (200, 200, 200), // combo_margin@1
    (1024, 1606, 1024), // combo_red@1
    (210, 210, 210), // hist_mul@1
    (1600, 2200, 1600), // hist_cap@1
    (115, 145, 115), // hist_malus@1
    (150, 188, 150), // cap_mul@1
    (200, 200, 200), // cap_malus@1
    (712, 712, 712), // cont2@1
    (512, 512, 512), // cont_div@1
    (16384, 22528, 16384), // hist_max@1
    (1000, 1900, 1000), // hist_over@1
    (400, 550, 400), // ord_cap@1
    (1000, 1375, 1000), // ord_quiet@1
    (-250, -812, -250), // ord_travel@1
    (1700, 1700, 1700), // ord_king@1
    (22, 28, 22), // ord_exch@1
    (8000, 8000, 8000), // killer@1
    (12, 8, 12), // batch@1
    (4, 6, 4), // lone_checks@1
    (3, 2, 3), // qcap@1
    (2, 1, 2), // qcap_last@1
    (2, 2, 2), // qdepth@1
    (112, 112, 112), // gain_two@1
    (96, 96, 96), // gain_three@1
    (80, 80, 80), // gain_more@1
    (750, 750, 750), // asp@1
    (2160, 2160, 2160), // behind_cost@1
    (270, 345, 270), // behind_turn@1
    (2000, 1400, 2000), // branch_cost@1
    (260, 328, 260), // branch_turn@1
    (125, 125, 125), // pv_learn@1
    (24, 20, 24), // tm_moves@1
    (450, 450, 450), // tm_max@1
    (130, 152, 130), // tm_check@1
    (142, 142, 142), // tm_branch@1
    (170, 170, 170), // tm_narrow@1
    (86, 86, 86), // tm_effort@1
    (75, 75, 75), // tm_settled@1
    (7200, 7200, 7200), // tm_fall_div@1
    (160, 160, 160), // tm_fall_hi@1
    (75, 75, 75), // tm_fall_lo@1
    (135, 161, 135), // tm_inst@1
    (270, 338, 270), // tm_inst_cap@1
    (73, 73, 73), // tm_start@1
    (25, 44, 25), // tm_late@1
    (20, 5, 20), // tm_tl@1
    (40, 78, 40), // clock_lead@1
    (200, 245, 200), // rfp@2
    (2, 2, 2), // rfp_depth@2
    (75, 41, 75), // rfp_imp@2
    (30, -4, 30), // rfp_worse@2
    (5600, 7100, 5600), // razor_base@2
    (3200, 3200, 3200), // razor_sq@2
    (4600, 4600, 4600), // probcut@2
    (3, 3, 3), // probcut_r@2
    (800, 312, 800), // fut_base@2
    (1200, 1200, 1200), // fut_ply@2
    (150, 124, 150), // nmp_r@2
    (29, 23, 29), // nmp_rd@2
    (2, 1, 2), // iir_depth@2
    (150, 195, 150), // sing_margin@2
    (6, 7, 6), // sing_depth@2
    (3, 3, 3), // sing_cap@2
    (40, 31, 40), // sing_r@2
    (112, 129, 112), // lmr_base@2
    (262, 262, 262), // lmr_div@2
    (4, 4, 4), // lmr_index@2
    (800, 425, 800), // lmr_pv@2
    (1750, 2312, 1750), // lmr_cut@2
    (1300, 1300, 1300), // lmr_ttcap@2
    (2800, 2800, 2800), // lmr_eval@2
    (2048, 2816, 2048), // lmr_eval_hi@2
    (10000, 13375, 10000), // hist_lmr@2
    (3, 4, 3), // cut_count@2
    (7, 5, 7), // root_lmr_index@2
    (4, 5, 4), // pv_cap@2
    (100, 79, 100), // lmp@2
    (-8, -13, -8), // lmp_tl@2
    (900, 1500, 900), // cap_short@2
    (60, 45, 60), // cap_short_pct@2
    (20, 11, 20), // see_quiet@2
    (100, 160, 100), // see_quiet_min@2
    (200, 200, 200), // combo_margin@2
    (1024, 1606, 1024), // combo_red@2
    (210, 210, 210), // hist_mul@2
    (1600, 2200, 1600), // hist_cap@2
    (115, 145, 115), // hist_malus@2
    (150, 188, 150), // cap_mul@2
    (200, 200, 200), // cap_malus@2
    (712, 712, 712), // cont2@2
    (512, 512, 512), // cont_div@2
    (16384, 22528, 16384), // hist_max@2
    (1000, 1900, 1000), // hist_over@2
    (400, 550, 400), // ord_cap@2
    (1000, 1375, 1000), // ord_quiet@2
    (-250, -812, -250), // ord_travel@2
    (1700, 1700, 1700), // ord_king@2
    (22, 28, 22), // ord_exch@2
    (8000, 8000, 8000), // killer@2
    (12, 8, 12), // batch@2
    (3, 5, 3), // lone_checks@2
    (2, 1, 2), // qcap@2
    (1, 1, 1), // qcap_last@2
    (2, 2, 2), // qdepth@2
    (112, 112, 112), // gain_two@2
    (96, 96, 96), // gain_three@2
    (80, 80, 80), // gain_more@2
    (750, 750, 750), // asp@2
    (2160, 2160, 2160), // behind_cost@2
    (270, 345, 270), // behind_turn@2
    (2000, 1400, 2000), // branch_cost@2
    (260, 328, 260), // branch_turn@2
    (125, 125, 125), // pv_learn@2
    (24, 20, 24), // tm_moves@2
    (450, 450, 450), // tm_max@2
    (130, 152, 130), // tm_check@2
    (142, 142, 142), // tm_branch@2
    (170, 170, 170), // tm_narrow@2
    (86, 86, 86), // tm_effort@2
    (75, 75, 75), // tm_settled@2
    (7200, 7200, 7200), // tm_fall_div@2
    (160, 160, 160), // tm_fall_hi@2
    (75, 75, 75), // tm_fall_lo@2
    (135, 161, 135), // tm_inst@2
    (270, 338, 270), // tm_inst_cap@2
    (73, 73, 73), // tm_start@2
    (25, 44, 25), // tm_late@2
    (20, 5, 20), // tm_tl@2
    (40, 78, 40), // clock_lead@2
];

static V: [AtomicI32; 164] = [AtomicI32::new(200), AtomicI32::new(3), AtomicI32::new(75), AtomicI32::new(30), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(4600), AtomicI32::new(3), AtomicI32::new(800), AtomicI32::new(1200), AtomicI32::new(150), AtomicI32::new(29), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(4), AtomicI32::new(40), AtomicI32::new(90), AtomicI32::new(300), AtomicI32::new(4), AtomicI32::new(800), AtomicI32::new(1400), AtomicI32::new(1300), AtomicI32::new(2800), AtomicI32::new(2048), AtomicI32::new(10000), AtomicI32::new(3), AtomicI32::new(5), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(-8), AtomicI32::new(900), AtomicI32::new(60), AtomicI32::new(20), AtomicI32::new(100), AtomicI32::new(200), AtomicI32::new(1024), AtomicI32::new(210), AtomicI32::new(1600), AtomicI32::new(115), AtomicI32::new(150), AtomicI32::new(200), AtomicI32::new(712), AtomicI32::new(512), AtomicI32::new(16384), AtomicI32::new(1000), AtomicI32::new(400), AtomicI32::new(1000), AtomicI32::new(-250), AtomicI32::new(1700), AtomicI32::new(22), AtomicI32::new(8000), AtomicI32::new(12), AtomicI32::new(4), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(2), AtomicI32::new(112), AtomicI32::new(96), AtomicI32::new(80), AtomicI32::new(750), AtomicI32::new(2160), AtomicI32::new(270), AtomicI32::new(2000), AtomicI32::new(260), AtomicI32::new(125), AtomicI32::new(24), AtomicI32::new(450), AtomicI32::new(130), AtomicI32::new(142), AtomicI32::new(170), AtomicI32::new(86), AtomicI32::new(75), AtomicI32::new(7200), AtomicI32::new(160), AtomicI32::new(75), AtomicI32::new(135), AtomicI32::new(270), AtomicI32::new(73), AtomicI32::new(25), AtomicI32::new(20), AtomicI32::new(40), AtomicI32::new(200), AtomicI32::new(2), AtomicI32::new(75), AtomicI32::new(30), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(4600), AtomicI32::new(3), AtomicI32::new(800), AtomicI32::new(1200), AtomicI32::new(150), AtomicI32::new(29), AtomicI32::new(2), AtomicI32::new(150), AtomicI32::new(6), AtomicI32::new(3), AtomicI32::new(40), AtomicI32::new(112), AtomicI32::new(262), AtomicI32::new(4), AtomicI32::new(800), AtomicI32::new(1750), AtomicI32::new(1300), AtomicI32::new(2800), AtomicI32::new(2048), AtomicI32::new(10000), AtomicI32::new(3), AtomicI32::new(7), AtomicI32::new(4), AtomicI32::new(100), AtomicI32::new(-8), AtomicI32::new(900), AtomicI32::new(60), AtomicI32::new(20), AtomicI32::new(100), AtomicI32::new(200), AtomicI32::new(1024), AtomicI32::new(210), AtomicI32::new(1600), AtomicI32::new(115), AtomicI32::new(150), AtomicI32::new(200), AtomicI32::new(712), AtomicI32::new(512), AtomicI32::new(16384), AtomicI32::new(1000), AtomicI32::new(400), AtomicI32::new(1000), AtomicI32::new(-250), AtomicI32::new(1700), AtomicI32::new(22), AtomicI32::new(8000), AtomicI32::new(12), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(1), AtomicI32::new(2), AtomicI32::new(112), AtomicI32::new(96), AtomicI32::new(80), AtomicI32::new(750), AtomicI32::new(2160), AtomicI32::new(270), AtomicI32::new(2000), AtomicI32::new(260), AtomicI32::new(125), AtomicI32::new(24), AtomicI32::new(450), AtomicI32::new(130), AtomicI32::new(142), AtomicI32::new(170), AtomicI32::new(86), AtomicI32::new(75), AtomicI32::new(7200), AtomicI32::new(160), AtomicI32::new(75), AtomicI32::new(135), AtomicI32::new(270), AtomicI32::new(73), AtomicI32::new(25), AtomicI32::new(20), AtomicI32::new(40)];

#[inline(always)]
pub fn rfp() -> i32 {
    V[0 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn rfp_depth() -> i32 {
    V[1 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn rfp_imp() -> i32 {
    V[2 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn rfp_worse() -> i32 {
    V[3 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn razor_base() -> i32 {
    V[4 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn razor_sq() -> i32 {
    V[5 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn probcut() -> i32 {
    V[6 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn probcut_r() -> i32 {
    V[7 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn fut_base() -> i32 {
    V[8 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn fut_ply() -> i32 {
    V[9 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn nmp_r() -> i32 {
    V[10 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn nmp_rd() -> i32 {
    V[11 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn iir_depth() -> i32 {
    V[12 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn sing_margin() -> i32 {
    V[13 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn sing_depth() -> i32 {
    V[14 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn sing_cap() -> i32 {
    V[15 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn sing_r() -> i32 {
    V[16 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_base() -> i32 {
    V[17 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_div() -> i32 {
    V[18 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_index() -> i32 {
    V[19 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_pv() -> i32 {
    V[20 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_cut() -> i32 {
    V[21 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_ttcap() -> i32 {
    V[22 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval() -> i32 {
    V[23 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmr_eval_hi() -> i32 {
    V[24 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_lmr() -> i32 {
    V[25 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cut_count() -> i32 {
    V[26 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn root_lmr_index() -> i32 {
    V[27 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn pv_cap() -> i32 {
    V[28 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmp() -> i32 {
    V[29 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lmp_tl() -> i32 {
    V[30 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cap_short() -> i32 {
    V[31 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cap_short_pct() -> i32 {
    V[32 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet() -> i32 {
    V[33 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn see_quiet_min() -> i32 {
    V[34 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn combo_margin() -> i32 {
    V[35 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn combo_red() -> i32 {
    V[36 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_mul() -> i32 {
    V[37 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_cap() -> i32 {
    V[38 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_malus() -> i32 {
    V[39 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cap_mul() -> i32 {
    V[40 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cap_malus() -> i32 {
    V[41 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cont2() -> i32 {
    V[42 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn cont_div() -> i32 {
    V[43 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_max() -> i32 {
    V[44 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn hist_over() -> i32 {
    V[45 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn ord_cap() -> i32 {
    V[46 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn ord_quiet() -> i32 {
    V[47 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn ord_travel() -> i32 {
    V[48 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn ord_king() -> i32 {
    V[49 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn ord_exch() -> i32 {
    V[50 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn killer() -> i32 {
    V[51 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn batch() -> i32 {
    V[52 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn lone_checks() -> i32 {
    V[53 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn qcap() -> i32 {
    V[54 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn qcap_last() -> i32 {
    V[55 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn qdepth() -> i32 {
    V[56 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn gain_two() -> i32 {
    V[57 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn gain_three() -> i32 {
    V[58 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn gain_more() -> i32 {
    V[59 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn asp() -> i32 {
    V[60 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn behind_cost() -> i32 {
    V[61 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn behind_turn() -> i32 {
    V[62 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn branch_cost() -> i32 {
    V[63 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn branch_turn() -> i32 {
    V[64 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn pv_learn() -> i32 {
    V[65 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_moves() -> i32 {
    V[66 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_max() -> i32 {
    V[67 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_check() -> i32 {
    V[68 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_branch() -> i32 {
    V[69 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_narrow() -> i32 {
    V[70 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_effort() -> i32 {
    V[71 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_settled() -> i32 {
    V[72 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_div() -> i32 {
    V[73 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_hi() -> i32 {
    V[74 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_fall_lo() -> i32 {
    V[75 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst() -> i32 {
    V[76 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_inst_cap() -> i32 {
    V[77 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_start() -> i32 {
    V[78 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_late() -> i32 {
    V[79 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn tm_tl() -> i32 {
    V[80 + HALF.load(Relaxed)].load(Relaxed)
}
#[inline(always)]
pub fn clock_lead() -> i32 {
    V[81 + HALF.load(Relaxed)].load(Relaxed)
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
            V[i].store(if bit(seed, i % (FACTORS.len() / 2)) == (side == "+") { f.1 } else { f.2 }, Relaxed);
        }
    }
}
