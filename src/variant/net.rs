//! Residual nets of the rule variants: a small MLP per variant over the handcrafted
//! evaluation's terms (eval::eval_full's features) that adds a capped correction, as Kairos's
//! eval net does for standard 5D. Weights: data/vnet_<variant>.bin, written by
//! scripts/evalnet/train.py --ni 39 from `ktools vdata` records; an empty file means no net.

use super::eval::NI;
use super::pos::Rules;
use std::sync::OnceLock;

/// Float MLP NI -> h1 -> h2 -> 1 with clipped ReLU (input normalization folded in).
pub struct Net {
    h1: usize,
    h2: usize,
    /// Input-major [ni][h1].
    w1t: Vec<f32>,
    b1: Vec<f32>,
    /// [h1][h2]
    w2t: Vec<f32>,
    b2: Vec<f32>,
    w3: Vec<f32>,
    b3: f32,
    scale: f32,
    cap: f32,
    /// KNET0002: antisymmetric, r(x) = (f(x) - f(swap(x))) / 2 (the sides' blocks exchanged,
    /// the base score negated), so a position's correction for one side is minus the other's.
    anti: bool,
}

const MAX_H: usize = 256;

fn transpose(w: &[f32], rows: usize, cols: usize) -> Vec<f32> {
    let mut t = vec![0f32; w.len()];
    for r in 0..rows {
        for c in 0..cols {
            t[c * rows + r] = w[r * cols + c];
        }
    }
    t
}

impl Net {
    /// Kairos's KNET0001 format (src/engine/evalnet.rs) with NI inputs.
    pub fn from_bytes(bytes: &[u8]) -> Option<Net> {
        if bytes.len() < 28 || (&bytes[..8] != b"KNET0001" && &bytes[..8] != b"KNET0002") {
            return None;
        }
        let anti = &bytes[..8] == b"KNET0002";
        let u = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let (ni, h1, h2) = (u(8), u(12), u(16));
        if ni != NI || h1 > MAX_H || h2 > MAX_H {
            return None;
        }
        let mut pos = 20;
        let mut take = |n: usize| -> Option<Vec<f32>> {
            let end = pos + 4 * n;
            let v = bytes.get(pos..end)?.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            pos = end;
            Some(v)
        };
        let sc = take(2)?;
        let w1 = take(h1 * ni)?;
        let b1 = take(h1)?;
        let w2 = take(h2 * h1)?;
        Some(Net { h1, h2, w1t: transpose(&w1, h1, ni), b1, w2t: transpose(&w2, h2, h1), b2: take(h2)?, w3: take(h2)?, b3: take(1)?[0], scale: sc[0], cap: sc[1], anti })
    }

    /// The correction in centipawns (for the inputs' side).
    pub fn residual(&self, x: &[f32; NI]) -> i32 {
        let out = if self.anti {
            use super::eval::NS;
            let mut xs = *x;
            xs[..NS].copy_from_slice(&x[NS..2 * NS]);
            xs[NS..2 * NS].copy_from_slice(&x[..NS]);
            xs[2 * NS + 2] = -x[2 * NS + 2];
            (self.forward(x) - self.forward(&xs)) / 2.0
        } else {
            self.forward(x)
        };
        (out * self.scale).clamp(-self.cap, self.cap) as i32
    }

    fn forward(&self, x: &[f32; NI]) -> f32 {
        let (h1, h2) = (self.h1, self.h2);
        let mut a1 = [0f32; MAX_H];
        a1[..h1].copy_from_slice(&self.b1);
        for (i, &xi) in x.iter().enumerate() {
            if xi != 0.0 {
                let row = &self.w1t[i * h1..(i + 1) * h1];
                for (a, w) in a1[..h1].iter_mut().zip(row) {
                    *a += w * xi;
                }
            }
        }
        let mut a2 = [0f32; MAX_H];
        a2[..h2].copy_from_slice(&self.b2);
        for j in 0..h1 {
            let aj = a1[j].clamp(0.0, 1.0);
            if aj != 0.0 {
                let row = &self.w2t[j * h2..(j + 1) * h2];
                for (a, w) in a2[..h2].iter_mut().zip(row) {
                    *a += w * aj;
                }
            }
        }
        let mut out = self.b3;
        for k in 0..h2 {
            out += self.w3[k] * a2[k].clamp(0.0, 1.0);
        }
        out
    }
}

static NETS: [OnceLock<Option<Net>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];

fn index<RU: Rules>() -> usize {
    if RU::ATOMIC { 0 } else if RU::DUCK { 1 } else { 2 }
}

fn embedded(i: usize) -> &'static [u8] {
    [&include_bytes!("../../data/vnet_atomic.bin")[..], &include_bytes!("../../data/vnet_duck.bin")[..], &include_bytes!("../../data/vnet_hex.bin")[..]][i]
}

/// The variant's net: VNET_<VARIANT>=<file> (tools: a candidate net; "none" for no net), else
/// the embedded one, if any.
pub fn get<RU: Rules>() -> Option<&'static Net> {
    let i = index::<RU>();
    NETS[i]
        .get_or_init(|| {
            let var = ["VNET_ATOMIC", "VNET_DUCK", "VNET_HEX"][i];
            match std::env::var(var) {
                Ok(f) if f == "none" => None,
                Ok(f) => Net::from_bytes(&std::fs::read(&f).unwrap_or_default()),
                Err(_) => Net::from_bytes(embedded(i)),
            }
        })
        .as_ref()
}
