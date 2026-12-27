//! Search settings of a factorial match (games/fact).
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// (now, up, down)
const FACTORS: [(i32, i32, i32); 118] = [
    (200, 260, 140), // rfp
    (5600, 7200, 4000), // razor_base
    (3200, 4300, 2100), // razor_sq
    (3200, 4267, 2370), // probcut
    (3, 4, 2), // probcut_r
    (800, 1500, 167), // fut_base
    (1200, 1500, 900), // fut_ply
    (300, 700, 0), // nmp_near
    (150, 180, 125), // nmp_r
    (25, 32, 19), // nmp_rd
    (3, 4, 2), // iir_depth
    (100, 145, 60), // sing_margin
    (4, 5, 3), // sing_depth
    (4, 6, 3), // sing_cap
    (90, 110, 70), // lmr_base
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
    (3, 4, 2), // pv_cap
    (80, 96, 60), // lmp
    (30, 60, 12), // see_quiet
    (100, 170, 40), // see_quiet_min
    (190, 247, 139), // hist_mul
    (1600, 2400, 900), // hist_cap
    (115, 153, 82), // hist_malus
    (150, 195, 110), // cap_mul
    (200, 260, 150), // cap_malus
    (712, 1000, 430), // cont2
    (512, 700, 350), // cont_div
    (256, 400, 130), // ord_cap
    (341, 500, 220), // ord_quiet
    (2000, 4000, 0), // ord_threat
    (150, 1200, -800), // ord_travel
    (900, 1800, 300), // ord_king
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
    (112, 131, 93), // gain_two
    (96, 116, 76), // gain_three
    (80, 100, 56), // gain_more
    (750, 1000, 530), // asp
    (2160, 2900, 1450), // behind_cost
    (192, 270, 120), // behind_turn
    (2500, 3300, 1900), // branch_cost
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
    (120, 150, 95), // tm_inst
    (240, 310, 200), // tm_inst_cap
    (73, 84, 62), // tm_start
    (0, 0, 0), // chk_ext
    (0, 1, 0), // from_to
    (0, 0, 0), // deeper
    (0, 0, 0), // alpha_red
    (0, 0, 0), // nmp_eval
    (0, 0, 0), // soft_rfp
    (0, 0, 0), // soft_cut
    (0, 1, 0), // hind_ext
    (0, 0, 0), // hind_red
    (0, 0, 0), // qs_soft
    (0, 0, 0), // small_pc
    (0, 0, 0), // iir_tt
    (0, 0, 0), // hist_prune
    (0, 0, 0), // imp_lmp
    (0, 1, 0), // hist_keep
    (0, 0, 0), // fl_bonus
    (0, 0, 0), // tt_hist
    (0, 1, 0), // dbl_ext
    (0, 1, 0), // multicut
    (0, 1, 0), // neg_ext
    (0, 1, 0), // lmr_tac
    (0, 0, 0), // chk_leaf
    (0, 1, 0), // pv_bonus
    (1, 1, 1), // x_wincap
    (1, 1, 1), // x_breply
    (1, 1, 1), // x_sacext
    (1, 1, 1), // x_lonecc
    (1, 1, 1), // x_press
    (0, 0, 0), // x_verify
    (1, 1, 1), // x_probcut
    (1, 1, 1), // x_razor
    (0, 1, 0), // cut_two
    (0, 1, 0), // bfill
    (0, 1, 0), // multicap
    (0, 1, 0), // counter
    (0, 1, 0), // gpkill
    (0, 1, 0), // wincap_chk
    (0, 1, 0), // tackill
    (0, 1, 0), // lone_red
    (0, 1, 0), // lone_win
    (0, 10, 0), // escape
    (0, 25, -25), // tm_late
    (0, 8, -8), // tm_tl
    (0, 25, -25), // tm_dec
];

static V: [AtomicI32; 118] = [AtomicI32::new(200), AtomicI32::new(5600), AtomicI32::new(3200), AtomicI32::new(3200), AtomicI32::new(3), AtomicI32::new(800), AtomicI32::new(1200), AtomicI32::new(300), AtomicI32::new(150), AtomicI32::new(25), AtomicI32::new(3), AtomicI32::new(100), AtomicI32::new(4), AtomicI32::new(4), AtomicI32::new(90), AtomicI32::new(300), AtomicI32::new(4), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(1024), AtomicI32::new(2400), AtomicI32::new(2048), AtomicI32::new(10000), AtomicI32::new(2), AtomicI32::new(6), AtomicI32::new(3), AtomicI32::new(80), AtomicI32::new(30), AtomicI32::new(100), AtomicI32::new(190), AtomicI32::new(1600), AtomicI32::new(115), AtomicI32::new(150), AtomicI32::new(200), AtomicI32::new(712), AtomicI32::new(512), AtomicI32::new(256), AtomicI32::new(341), AtomicI32::new(2000), AtomicI32::new(150), AtomicI32::new(900), AtomicI32::new(10), AtomicI32::new(85), AtomicI32::new(300), AtomicI32::new(3000), AtomicI32::new(12), AtomicI32::new(4), AtomicI32::new(400), AtomicI32::new(3), AtomicI32::new(2), AtomicI32::new(96), AtomicI32::new(112), AtomicI32::new(96), AtomicI32::new(80), AtomicI32::new(750), AtomicI32::new(2160), AtomicI32::new(192), AtomicI32::new(2500), AtomicI32::new(260), AtomicI32::new(24), AtomicI32::new(15), AtomicI32::new(500), AtomicI32::new(130), AtomicI32::new(142), AtomicI32::new(170), AtomicI32::new(86), AtomicI32::new(75), AtomicI32::new(7200), AtomicI32::new(160), AtomicI32::new(75), AtomicI32::new(120), AtomicI32::new(240), AtomicI32::new(73), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(0), AtomicI32::new(1), AtomicI32::new(1), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];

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
#[inline(always)]
pub fn chk_ext() -> i32 {
    V[74].load(Relaxed)
}
#[inline(always)]
pub fn from_to() -> i32 {
    V[75].load(Relaxed)
}
#[inline(always)]
pub fn deeper() -> i32 {
    V[76].load(Relaxed)
}
#[inline(always)]
pub fn alpha_red() -> i32 {
    V[77].load(Relaxed)
}
#[inline(always)]
pub fn nmp_eval() -> i32 {
    V[78].load(Relaxed)
}
#[inline(always)]
pub fn soft_rfp() -> i32 {
    V[79].load(Relaxed)
}
#[inline(always)]
pub fn soft_cut() -> i32 {
    V[80].load(Relaxed)
}
#[inline(always)]
pub fn hind_ext() -> i32 {
    V[81].load(Relaxed)
}
#[inline(always)]
pub fn hind_red() -> i32 {
    V[82].load(Relaxed)
}
#[inline(always)]
pub fn qs_soft() -> i32 {
    V[83].load(Relaxed)
}
#[inline(always)]
pub fn small_pc() -> i32 {
    V[84].load(Relaxed)
}
#[inline(always)]
pub fn iir_tt() -> i32 {
    V[85].load(Relaxed)
}
#[inline(always)]
pub fn hist_prune() -> i32 {
    V[86].load(Relaxed)
}
#[inline(always)]
pub fn imp_lmp() -> i32 {
    V[87].load(Relaxed)
}
#[inline(always)]
pub fn hist_keep() -> i32 {
    V[88].load(Relaxed)
}
#[inline(always)]
pub fn fl_bonus() -> i32 {
    V[89].load(Relaxed)
}
#[inline(always)]
pub fn tt_hist() -> i32 {
    V[90].load(Relaxed)
}
#[inline(always)]
pub fn dbl_ext() -> i32 {
    V[91].load(Relaxed)
}
#[inline(always)]
pub fn multicut() -> i32 {
    V[92].load(Relaxed)
}
#[inline(always)]
pub fn neg_ext() -> i32 {
    V[93].load(Relaxed)
}
#[inline(always)]
pub fn lmr_tac() -> i32 {
    V[94].load(Relaxed)
}
#[inline(always)]
pub fn chk_leaf() -> i32 {
    V[95].load(Relaxed)
}
#[inline(always)]
pub fn pv_bonus() -> i32 {
    V[96].load(Relaxed)
}
#[inline(always)]
pub fn x_wincap() -> i32 {
    V[97].load(Relaxed)
}
#[inline(always)]
pub fn x_breply() -> i32 {
    V[98].load(Relaxed)
}
#[inline(always)]
pub fn x_sacext() -> i32 {
    V[99].load(Relaxed)
}
#[inline(always)]
pub fn x_lonecc() -> i32 {
    V[100].load(Relaxed)
}
#[inline(always)]
pub fn x_press() -> i32 {
    V[101].load(Relaxed)
}
#[inline(always)]
pub fn x_verify() -> i32 {
    V[102].load(Relaxed)
}
#[inline(always)]
pub fn x_probcut() -> i32 {
    V[103].load(Relaxed)
}
#[inline(always)]
pub fn x_razor() -> i32 {
    V[104].load(Relaxed)
}
#[inline(always)]
pub fn cut_two() -> i32 {
    V[105].load(Relaxed)
}
#[inline(always)]
pub fn bfill() -> i32 {
    V[106].load(Relaxed)
}
#[inline(always)]
pub fn multicap() -> i32 {
    V[107].load(Relaxed)
}
#[inline(always)]
pub fn counter() -> i32 {
    V[108].load(Relaxed)
}
#[inline(always)]
pub fn gpkill() -> i32 {
    V[109].load(Relaxed)
}
#[inline(always)]
pub fn wincap_chk() -> i32 {
    V[110].load(Relaxed)
}
#[inline(always)]
pub fn tackill() -> i32 {
    V[111].load(Relaxed)
}
#[inline(always)]
pub fn lone_red() -> i32 {
    V[112].load(Relaxed)
}
#[inline(always)]
pub fn lone_win() -> i32 {
    V[113].load(Relaxed)
}
#[inline(always)]
pub fn escape() -> i32 {
    V[114].load(Relaxed)
}
#[inline(always)]
pub fn tm_late() -> i32 {
    V[115].load(Relaxed)
}
#[inline(always)]
pub fn tm_tl() -> i32 {
    V[116].load(Relaxed)
}
#[inline(always)]
pub fn tm_dec() -> i32 {
    V[117].load(Relaxed)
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
