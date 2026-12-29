//! Piece-placement nets of the rule variants: every latest board's pieces, seen from the side to
//! move and from the other side, add up to two sums, which a small layer (its weights by the
//! board's role: the other side plays it, the side to move does, inactive) turns into one value;
//! the boards' values add up. A board's value is cached by its hash, as most boards stay the
//! same from node to node. Trained on self-play records of whole boards.

use super::pos::*;
use std::cell::RefCell;
use std::sync::OnceLock;

/// Kinds seen by the net: 10 of either side's and the duck.
const KINDS: usize = 21;

pub struct Net {
    w: usize,
    n: usize,
    acc: usize,
    hid: usize,
    /// [kind * n + square][acc]
    emb: Vec<f32>,
    /// [kind * n + square][role]
    pst: Vec<f32>,
    bias: Vec<f32>,
    /// [role][2 * acc][hid]
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
}

const MAX_ACC: usize = 64;
const MAX_HID: usize = 16;

impl Net {
    fn from_bytes(b: &[u8]) -> Option<Net> {
        if b.len() < 28 || &b[..8] != b"KVPN0002" {
            return None;
        }
        let u = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let (n, w, acc, hid) = (u(8), u(12), u(16), u(20));
        if n > MAXSQ || acc > MAX_ACC || hid > MAX_HID {
            return None;
        }
        let scale = f32::from_le_bytes(b[24..28].try_into().unwrap());
        let mut at = 28 + KINDS * n * acc;
        let emb = b.get(28..at)?.iter().map(|&x| x as i8 as f32 * scale).collect();
        let mut take = |k: usize| -> Option<Vec<f32>> {
            let v = b.get(at..at + 4 * k)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            at += 4 * k;
            Some(v)
        };
        Some(Net {
            w,
            n,
            acc,
            hid,
            emb,
            pst: take(KINDS * n * 3)?,
            bias: take(acc)?,
            w1: take(3 * 2 * acc * hid)?,
            b1: take(3 * hid)?,
            w2: take(3 * hid)?,
            b2: take(3)?,
        })
    }

    /// One board's value (pawns) for seat `us`.
    fn board(&self, b: &Board, us: usize, role: usize) -> f32 {
        let (n, w, acc, hid) = (self.n, self.w, self.acc, self.hid);
        let mut a = [[0f32; MAX_ACC]; 2];
        a[0][..acc].copy_from_slice(&self.bias);
        a[1][..acc].copy_from_slice(&self.bias);
        let mut v = self.b2[role];
        for (i, &c) in b.sq[..n].iter().enumerate() {
            if c == 0 {
                continue;
            }
            let flip = (n / w - 1 - i / w) * w + i % w;
            for (side, a) in a.iter_mut().enumerate() {
                let view = us ^ side;
                let k = if kind(c) == DUCK { 20 } else { kind(c) as usize - 1 + if seat(c) != view { 10 } else { 0 } };
                let x = k * n + if view == 0 { i } else { flip };
                for (a, e) in a[..acc].iter_mut().zip(&self.emb[x * acc..(x + 1) * acc]) {
                    *a += e;
                }
                if side == 0 {
                    v += self.pst[x * 3 + role];
                }
            }
        }
        let mut h = [0f32; MAX_HID];
        h[..hid].copy_from_slice(&self.b1[role * hid..(role + 1) * hid]);
        let w1 = &self.w1[role * 2 * acc * hid..];
        for (i, x) in a[0][..acc].iter().chain(&a[1][..acc]).enumerate() {
            let x = x.clamp(0.0, 1.0);
            if x != 0.0 {
                for (h, w) in h[..hid].iter_mut().zip(&w1[i * hid..(i + 1) * hid]) {
                    *h += x * w;
                }
            }
        }
        v + h[..hid].iter().zip(&self.w2[role * hid..]).map(|(h, w)| h.clamp(0.0, 1.0) * w).sum::<f32>()
    }

    /// The boards' values added up (centipawns) for seat `us`.
    pub fn value(&self, p: &Pos, us: usize) -> i32 {
        if (p.geo.w * p.geo.h) as usize != self.n || p.geo.w as usize != self.w {
            return 0;
        }
        let (lo, hi) = p.active_range();
        CACHE.with_borrow_mut(|cache| {
            let mut v = 0.0;
            for l in p.lmin..=p.lmax {
                let Some(line) = p.line(l) else { continue };
                let role = if l < lo || l > hi { 2 } else { ((line.end() + 1) & 1) as usize ^ us };
                let b = line.last();
                let key = b.hash ^ (1 + role as u64 * 2 + us as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                let slot = &mut cache[key as usize & (CACHE_SIZE - 1)];
                if slot.0 != key {
                    *slot = (key, self.board(b, us, role));
                }
                v += slot.1;
            }
            (v * 100.0) as i32
        })
    }
}

const CACHE_SIZE: usize = 1 << 14;

thread_local! {
    static CACHE: RefCell<Vec<(u64, f32)>> = RefCell::new(vec![(0, 0.0); CACHE_SIZE]);
}

static NETS: [OnceLock<Option<Net>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];

/// The variant's net: data/vpnet_<variant>.bin (the piece weights in bytes).
pub fn get<RU: Rules>() -> Option<&'static Net> {
    let i = if RU::ATOMIC { 0 } else if RU::DUCK { 1 } else { 2 };
    NETS[i].get_or_init(|| Net::from_bytes([&include_bytes!("../../data/vpnet_atomic.bin")[..], &include_bytes!("../../data/vpnet_duck.bin")[..], &include_bytes!("../../data/vpnet_hex.bin")[..]][i])).as_ref()
}
