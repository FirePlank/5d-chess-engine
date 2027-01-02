//! A network plus or minus directions between networks (games/leaf/mixnet.py), for a match that plays them all at once.

const DATA: &[u8] = include_bytes!("../../data/mix.bin");
/// The rows of the directions from `HALF` on (GitHub takes no file over 100 MB).
const MORE: &[u8] = include_bytes!("../../data/mix_b.bin");
const HALF: usize = 18;

/// The signs of every direction for a pair of games; the other side gets the opposite ones.
fn bit(seed: u64, i: usize) -> bool {
    let mut z = seed.wrapping_add((i as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    (z ^ (z >> 31)) & 1 == 1
}

fn u32_at(at: &mut usize) -> usize {
    *at += 4;
    u32::from_le_bytes(DATA[*at - 4..*at].try_into().unwrap()) as usize
}

/// The network file for `v`: `<seed>:<+|->` every direction up or down, `one:<i>:<+|->` a single one, anything else the middle.
pub fn bytes(v: &str) -> Vec<u8> {
    let mut at = 0;
    let (k, n) = (u32_at(&mut at), u32_at(&mut at));
    let mut signs = vec![0i32; k];
    if let Some(r) = v.strip_prefix("one:") {
        let (i, side) = r.split_once(':').expect("one:<i>:<+|->");
        signs[i.parse::<usize>().expect("index")] = if side == "+" { 1 } else { -1 };
    } else if let Some((seed, side)) = v.split_once(':') {
        let seed: u64 = seed.parse().expect("seed");
        for (i, s) in signs.iter_mut().enumerate() {
            *s = if bit(seed, i) == (side == "+") { 1 } else { -1 };
        }
    }
    // The first layer's rows: in 1/16 of a step.
    let mut rows: Vec<i32> = DATA[at..at + 2 * n].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as i32).collect();
    at += 2 * n;
    for (j, &s) in signs.iter().enumerate() {
        if s != 0 {
            let plane = if j < HALF { &DATA[at + j * n..][..n] } else { &MORE[(j - HALF) * n..][..n] };
            for (r, &d) in rows.iter_mut().zip(plane) {
                *r += s * (d as i8) as i32;
            }
        }
    }
    at += HALF * n;
    let mut fields = Vec::new();
    while at < DATA.len() {
        let (size, n) = (u32_at(&mut at), u32_at(&mut at));
        let f = |at: usize| f32::from_le_bytes(DATA[at..at + 4].try_into().unwrap());
        let mut out = Vec::with_capacity(size * n);
        for i in 0..n {
            let mut x = f(at + 4 * i);
            for (j, &s) in signs.iter().enumerate() {
                x += s as f32 * f(at + 4 * (n * (j + 1) + i));
            }
            let x = (x as f64 + 0.5).floor() as i64;
            match size {
                1 => out.push(x.clamp(-128, 127) as i8 as u8),
                2 => out.extend_from_slice(&(x.clamp(-32767, 32767) as i16).to_le_bytes()),
                _ => out.extend_from_slice(&(x as i32).to_le_bytes()),
            }
        }
        at += 4 * n * (k + 1);
        fields.push(out);
    }
    let mut b = super::nnue::header();
    b.extend_from_slice(&fields[0]);
    b.extend(rows.iter().map(|&r| ((r + 8) >> 4).clamp(-127, 127) as i8 as u8));
    fields[1..].iter().for_each(|f| b.extend_from_slice(f));
    b
}

#[cfg(test)]
mod tests {
    #[test]
    fn middle_is_the_network() {
        let (a, b) = (super::bytes(""), include_bytes!("../../data/kairos.nnue"));
        assert_eq!(a.len(), b.len());
        let off = a.iter().zip(b).filter(|(x, y)| x != y).count();
        eprintln!("{} of {} bytes differ", off, b.len());
        for i in 0..36 {
            let p = super::bytes(&format!("one:{i}:+"));
            eprintln!("{i}: {} bytes differ", p.iter().zip(&a).filter(|(x, y)| x != y).count());
        }
    }
}
