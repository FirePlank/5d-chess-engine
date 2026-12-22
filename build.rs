// Generates the rook/bishop attack tables as a little-endian binary blob: indexed by PEXT, or by
// magic multiplication where the target has no BMI2 (WebAssembly, ARM), whose PEXT would be a loop.
use std::env;
use std::fs;
use std::path::Path;

fn ray_attacks(sq: i32, occ: u64, dirs: &[(i32, i32)]) -> u64 {
    let (x0, y0) = (sq & 7, sq >> 3);
    let mut out = 0u64;
    for &(dx, dy) in dirs {
        let (mut x, mut y) = (x0 + dx, y0 + dy);
        while (0..8).contains(&x) && (0..8).contains(&y) {
            let b = 1u64 << (x + 8 * y);
            out |= b;
            if occ & b != 0 {
                break;
            }
            x += dx;
            y += dy;
        }
    }
    out
}

fn relevant_mask(sq: i32, dirs: &[(i32, i32)]) -> u64 {
    let (x0, y0) = (sq & 7, sq >> 3);
    let mut out = 0u64;
    for &(dx, dy) in dirs {
        let (mut x, mut y) = (x0 + dx, y0 + dy);
        // Edge squares never block anything beyond themselves.
        while (0..8).contains(&(x + dx)) && (0..8).contains(&(y + dy)) {
            out |= 1u64 << (x + 8 * y);
            x += dx;
            y += dy;
        }
    }
    out
}

fn pdep(mut src: u64, mut mask: u64) -> u64 {
    let mut out = 0u64;
    while mask != 0 {
        let low = mask & mask.wrapping_neg();
        if src & 1 != 0 {
            out |= low;
        }
        src >>= 1;
        mask &= mask - 1;
    }
    out
}

/// A multiplier sending every subset of `mask` to a slot of its own, or of the same attacks, in
/// the top bits of the product, and the table it fills.
fn magic(sq: i32, mask: u64, dirs: &[(i32, i32)], seed: &mut u64) -> (u64, Vec<u64>) {
    let n = mask.count_ones();
    let subsets: Vec<(u64, u64)> = (0..1u64 << n).map(|i| pdep(i, mask)).map(|occ| (occ, ray_attacks(sq, occ, dirs))).collect();
    let mut next = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    };
    loop {
        let m = next() & next() & next();
        if (mask.wrapping_mul(m) >> 56).count_ones() < 6 {
            continue;
        }
        // (0 marks a free slot: a slider attacks at least one square.)
        let mut t = vec![0u64; 1 << n];
        let fits = subsets.iter().all(|&(occ, att)| {
            let e = &mut t[(occ.wrapping_mul(m) >> (64 - n)) as usize];
            let ok = *e == 0 || *e == att;
            *e = att;
            ok
        });
        if fits {
            return (m, t);
        }
    }
}

fn main() {
    let bmi2 = env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "x86_64")
        && env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|f| f.split(',').any(|x| x == "bmi2"));
    let rook_dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let bishop_dirs = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
    let mut blob: Vec<u64> = Vec::new();
    // Layout: rook masks[64], rook offsets[64], bishop masks[64], bishop offsets[64], then
    // without BMI2 rook magics[64], bishop magics[64] (the offsets hold the shift from bit 32
    // up), table...
    let mut header = vec![0u64; if bmi2 { 256 } else { 384 }];
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut table: Vec<u64> = Vec::new();
    for (k, dirs) in [&rook_dirs[..], &bishop_dirs[..]].into_iter().enumerate() {
        for sq in 0..64 {
            let mask = relevant_mask(sq, dirs);
            header[k * 128 + sq as usize] = mask;
            header[k * 128 + 64 + sq as usize] = table.len() as u64;
            let n = mask.count_ones();
            if !bmi2 {
                let (m, t) = magic(sq, mask, dirs, &mut seed);
                header[k * 128 + 64 + sq as usize] |= ((64 - n) as u64) << 32;
                header[256 + k * 64 + sq as usize] = m;
                table.extend(t);
                continue;
            }
            for idx in 0..(1u64 << n) {
                let occ = pdep(idx, mask);
                table.push(ray_attacks(sq, occ, dirs));
            }
        }
    }
    blob.extend_from_slice(&header);
    blob.extend_from_slice(&table);
    let bytes: Vec<u8> = blob.iter().flat_map(|w| w.to_le_bytes()).collect();
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("sliders.bin");
    fs::write(out, bytes).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
}
