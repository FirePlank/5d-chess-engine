//! Inference of the intuition network (scripts/intuition/model.py): plain f32, one thread, a
//! fixed order of operations and its own `exp`, so a position always gets the same output.

use super::tokens::{Encoded, FIELD_SIZES, MOVE_FIELDS, NO_TOKEN, TOKEN_FIELDS};

const MAGIC: &[u8; 8] = b"KINTNET1";
const MOVE_SIZES: [usize; MOVE_FIELDS] = [8, 8, 21, 20, 27, 6];
const DXY: usize = 15 * 15;
const DLT: usize = 41 * 39;

struct Linear {
    w: Vec<f32>, // [out][in]
    b: Vec<f32>,
    n_in: usize,
    n_out: usize,
}

struct Norm {
    g: Vec<f32>,
    b: Vec<f32>,
}

struct Block {
    ln1: Norm,
    qkv: Linear,
    out: Linear,
    ln2: Norm,
    ff1: Linear,
    ff2: Linear,
    bxy: Vec<f32>, // [heads][DXY]
    blt: Vec<f32>, // [heads][DLT]
}

pub struct Net {
    d: usize,
    heads: usize,
    emb: Vec<Vec<f32>>, // per field [size][d]
    blocks: Vec<Block>,
    ln: Norm,
    v1: Linear,
    v2: Linear,
    memb: Vec<Vec<f32>>,
    mfrom: Linear,
    mdest: Linear, // no bias (zeros)
    m2: Linear,
}

/// The network's output for a position: the value (logit of the expected score for the side
/// to move) and per scored move a policy logit and an action-value logit.
pub struct Output {
    pub value: f32,
    pub moves: Vec<[f32; 2]>,
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl Reader<'_> {
    fn u32(&mut self) -> Option<u32> {
        let v = u32::from_le_bytes(self.b.get(self.p..self.p + 4)?.try_into().ok()?);
        self.p += 4;
        Some(v)
    }
    fn f32s(&mut self, n: usize) -> Option<Vec<f32>> {
        let s = self.b.get(self.p..self.p + 4 * n)?;
        self.p += 4 * n;
        Some(s.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }
    fn linear(&mut self, n_in: usize, n_out: usize, bias: bool) -> Option<Linear> {
        let w = self.f32s(n_in * n_out)?;
        let b = if bias { self.f32s(n_out)? } else { vec![0.0; n_out] };
        Some(Linear { w, b, n_in, n_out })
    }
    fn norm(&mut self, d: usize) -> Option<Norm> {
        Some(Norm { g: self.f32s(d)?, b: self.f32s(d)? })
    }
}

/// Deterministic `exp` for the softmax (x <= 0 there): 2^(x log2 e) by an integer power of two
/// and a degree-6 polynomial of the remainder.
#[inline(always)]
fn exp_det(x: f32) -> f32 {
    if x < -87.0 {
        return 0.0;
    }
    let t = x * std::f32::consts::LOG2_E;
    let k = t.floor();
    let f = (t - k) * std::f32::consts::LN_2; // in [0, ln 2)
    let p = 1.0 + f * (1.0 + f * (0.5 + f * (1.0 / 6.0 + f * (1.0 / 24.0 + f * (1.0 / 120.0 + f * (1.0 / 720.0))))));
    p * f32::from_bits(((k as i32 + 127) as u32) << 23)
}

#[inline(always)]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0.0f32; 8];
    let (ca, cb) = (a.chunks_exact(8), b.chunks_exact(8));
    let (ra, rb) = (ca.remainder(), cb.remainder());
    for (x, y) in ca.zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    let mut s = ((acc[0] + acc[4]) + (acc[1] + acc[5])) + ((acc[2] + acc[6]) + (acc[3] + acc[7]));
    for (x, y) in ra.iter().zip(rb) {
        s += x * y;
    }
    s
}

/// `dot` of one weight row with four input rows at once (each sum in `dot`'s order).
#[inline(always)]
fn dot4(w: &[f32], x: [&[f32]; 4]) -> [f32; 4] {
    let (mut a0, mut a1, mut a2, mut a3) = ([0.0f32; 8], [0.0f32; 8], [0.0f32; 8], [0.0f32; 8]);
    let wc = w.chunks_exact(8);
    let rest = wc.remainder().len();
    for ((((wv, x0), x1), x2), x3) in wc.zip(x[0].chunks_exact(8)).zip(x[1].chunks_exact(8)).zip(x[2].chunks_exact(8)).zip(x[3].chunks_exact(8)) {
        for k in 0..8 {
            a0[k] += wv[k] * x0[k];
            a1[k] += wv[k] * x1[k];
            a2[k] += wv[k] * x2[k];
            a3[k] += wv[k] * x3[k];
        }
    }
    let fold = |a: &[f32; 8]| ((a[0] + a[4]) + (a[1] + a[5])) + ((a[2] + a[6]) + (a[3] + a[7]));
    let mut out = [fold(&a0), fold(&a1), fold(&a2), fold(&a3)];
    let n8 = w.len() - rest;
    for (r, o) in out.iter_mut().enumerate() {
        for k in n8..w.len() {
            *o += w[k] * x[r][k];
        }
    }
    out
}

impl Linear {
    /// out[r] = W x[r] + b for each row of `x` ([rows][n_in]).
    fn apply(&self, x: &[f32], out: &mut Vec<f32>) {
        let rows = x.len() / self.n_in;
        out.clear();
        out.resize(rows * self.n_out, 0.0);
        let n = self.n_in;
        let mut r0 = 0;
        while r0 + 4 <= rows {
            let xs = [&x[r0 * n..(r0 + 1) * n], &x[(r0 + 1) * n..(r0 + 2) * n], &x[(r0 + 2) * n..(r0 + 3) * n], &x[(r0 + 3) * n..(r0 + 4) * n]];
            for j in 0..self.n_out {
                let s = dot4(&self.w[j * n..(j + 1) * n], xs);
                for r in 0..4 {
                    out[(r0 + r) * self.n_out + j] = s[r] + self.b[j];
                }
            }
            r0 += 4;
        }
        for r in r0..rows {
            let xr = &x[r * self.n_in..(r + 1) * self.n_in];
            let o = &mut out[r * self.n_out..(r + 1) * self.n_out];
            for (j, oj) in o.iter_mut().enumerate() {
                *oj = dot(&self.w[j * self.n_in..(j + 1) * self.n_in], xr) + self.b[j];
            }
        }
    }
}

impl Norm {
    fn apply(&self, x: &[f32], out: &mut Vec<f32>) {
        let d = self.g.len();
        out.clear();
        out.resize(x.len(), 0.0);
        for (xr, o) in x.chunks_exact(d).zip(out.chunks_exact_mut(d)) {
            let mean = xr.iter().sum::<f32>() / d as f32;
            let var = xr.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / d as f32;
            let inv = 1.0 / (var + 1e-5).sqrt();
            for i in 0..d {
                o[i] = (xr[i] - mean) * inv * self.g[i] + self.b[i];
            }
        }
    }
}

impl Net {
    /// A network written by scripts/intuition/export.py; None if the bytes are not one.
    pub fn from_bytes(bytes: &[u8]) -> Option<Net> {
        if bytes.get(..8)? != MAGIC {
            return None;
        }
        let mut r = Reader { b: bytes, p: 8 };
        let (d, layers, heads, ff) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
        let emb = FIELD_SIZES.iter().map(|&n| r.f32s(n * d)).collect::<Option<Vec<_>>>()?;
        let mut blocks = Vec::new();
        for _ in 0..layers {
            blocks.push(Block {
                ln1: r.norm(d)?,
                qkv: r.linear(d, 3 * d, true)?,
                out: r.linear(d, d, true)?,
                ln2: r.norm(d)?,
                ff1: r.linear(d, ff, true)?,
                ff2: r.linear(ff, d, true)?,
                bxy: r.f32s(heads * DXY)?,
                blt: r.f32s(heads * DLT)?,
            });
        }
        let ln = r.norm(d)?;
        let v1 = r.linear(d, d, true)?;
        let v2 = r.linear(d, 1, true)?;
        let memb = MOVE_SIZES.iter().map(|&n| r.f32s(n * d)).collect::<Option<Vec<_>>>()?;
        let mfrom = r.linear(d, d, true)?;
        let mdest = r.linear(d, d, false)?;
        let m2 = r.linear(d, 2, true)?;
        (r.p == bytes.len()).then_some(Net { d, heads, emb, blocks, ln, v1, v2, memb, mfrom, mdest, m2 })
    }

    /// Evaluate an encoded position.
    pub fn eval(&self, enc: &Encoded) -> Output {
        let (d, h) = (self.d, self.heads);
        let dh = d / h;
        let t = enc.tokens.len();
        let mut x = vec![0.0f32; t * d];
        for (i, tok) in enc.tokens.iter().enumerate() {
            let xr = &mut x[i * d..(i + 1) * d];
            for f in 0..TOKEN_FIELDS {
                let e = &self.emb[f][tok[f] as usize * d..(tok[f] as usize + 1) * d];
                for k in 0..d {
                    xr[k] += e[k];
                }
            }
        }
        // Geometry bias indices of every token pair.
        let mut rel_xy = vec![0u16; t * t];
        let mut rel_lt = vec![0u16; t * t];
        for i in 0..t {
            let a = &enc.tokens[i];
            for j in 0..t {
                let b = &enc.tokens[j];
                rel_xy[i * t + j] = ((a[2] as i32 - b[2] as i32 + 7) * 15 + (a[3] as i32 - b[3] as i32 + 7)) as u16;
                rel_lt[i * t + j] = ((a[4] as i32 - b[4] as i32 + 20) * 39 + (a[5] as i32 - b[5] as i32 + 19)) as u16;
            }
        }
        let (mut y, mut qkv, mut att, mut tmp, mut ffh) = (Vec::new(), Vec::new(), vec![0.0f32; t * d], Vec::new(), Vec::new());
        let mut scores = vec![0.0f32; t];
        let mut qh = vec![0.0f32; dh];
        let scale = 1.0 / (dh as f32).sqrt();
        for blk in &self.blocks {
            blk.ln1.apply(&x, &mut y);
            blk.qkv.apply(&y, &mut qkv);
            // Keys and values per head, contiguous.
            let mut kh = vec![0.0f32; h * t * dh];
            let mut vh = vec![0.0f32; h * t * dh];
            for j in 0..t {
                for hh in 0..h {
                    kh[(hh * t + j) * dh..(hh * t + j + 1) * dh].copy_from_slice(&qkv[j * 3 * d + d + hh * dh..j * 3 * d + d + (hh + 1) * dh]);
                    vh[(hh * t + j) * dh..(hh * t + j + 1) * dh].copy_from_slice(&qkv[j * 3 * d + 2 * d + hh * dh..j * 3 * d + 2 * d + (hh + 1) * dh]);
                }
            }
            for hh in 0..h {
                let bxy = &blk.bxy[hh * DXY..(hh + 1) * DXY];
                let blt = &blk.blt[hh * DLT..(hh + 1) * DLT];
                for i in 0..t {
                    for k in 0..dh {
                        qh[k] = qkv[i * 3 * d + hh * dh + k] * scale;
                    }
                    let mut mx = f32::NEG_INFINITY;
                    for j in 0..t {
                        let s = dot(&qh, &kh[(hh * t + j) * dh..(hh * t + j + 1) * dh]) + bxy[rel_xy[i * t + j] as usize] + blt[rel_lt[i * t + j] as usize];
                        scores[j] = s;
                        mx = mx.max(s);
                    }
                    let mut sum = 0.0f32;
                    for s in scores.iter_mut() {
                        *s = exp_det(*s - mx);
                        sum += *s;
                    }
                    let inv = 1.0 / sum;
                    let o = &mut att[i * d + hh * dh..i * d + (hh + 1) * dh];
                    o.iter_mut().for_each(|v| *v = 0.0);
                    for j in 0..t {
                        let w = scores[j] * inv;
                        let v = &vh[(hh * t + j) * dh..(hh * t + j + 1) * dh];
                        for k in 0..dh {
                            o[k] += w * v[k];
                        }
                    }
                }
            }
            blk.out.apply(&att, &mut tmp);
            for (a, b) in x.iter_mut().zip(&tmp) {
                *a += b;
            }
            blk.ln2.apply(&x, &mut y);
            blk.ff1.apply(&y, &mut ffh);
            ffh.iter_mut().for_each(|v| *v = v.max(0.0));
            blk.ff2.apply(&ffh, &mut tmp);
            for (a, b) in x.iter_mut().zip(&tmp) {
                *a += b;
            }
        }
        self.ln.apply(&x, &mut y);
        let hid = y;
        let mut v1 = Vec::new();
        self.v1.apply(&hid[..d], &mut v1);
        v1.iter_mut().for_each(|v| *v = v.max(0.0));
        let mut v2 = Vec::new();
        self.v2.apply(&v1, &mut v2);
        // Moves: relu(mfrom h_from + mdest (e_dest + h_dest)) -> m2.
        let mut moves = Vec::with_capacity(enc.moves.len());
        let (mut e, mut a1, mut a2, mut o) = (vec![0.0f32; d], Vec::new(), Vec::new(), Vec::new());
        for mv in &enc.moves {
            e.iter_mut().for_each(|v| *v = 0.0);
            for f in 0..MOVE_FIELDS {
                let t = &self.memb[f][mv.f[f] as usize * d..(mv.f[f] as usize + 1) * d];
                for k in 0..d {
                    e[k] += t[k];
                }
            }
            if mv.dest != NO_TOKEN {
                let hd = &hid[mv.dest as usize * d..(mv.dest as usize + 1) * d];
                for k in 0..d {
                    e[k] += hd[k];
                }
            }
            self.mfrom.apply(&hid[mv.from as usize * d..(mv.from as usize + 1) * d], &mut a1);
            self.mdest.apply(&e, &mut a2);
            for (a, b) in a1.iter_mut().zip(&a2) {
                *a = (*a + b).max(0.0);
            }
            self.m2.apply(&a1, &mut o);
            moves.push([o[0], o[1]]);
        }
        Output { value: v2[0], moves }
    }
}
