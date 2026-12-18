//! Hypercuboids, slices and search spaces for the hypercuboid action search.

use super::integer_set::{Bits, Index, IntegerSet};

pub type Point = Vec<Index>;

/// A product of per-axis coordinate sets, stored flat: the axes before `split` get `k0` words
/// each, the rest `k1` (`Layout`). Word buffers are recycled through a per-thread pool.
#[derive(Default, PartialEq, Eq)]
pub struct Hc {
    layout: Layout,
    w: Vec<u64>,
}

/// Where each axis of a hypercuboid lies in its words: two widths, so the many narrow axes of
/// boards' moves don't take the width of the arrival axes after them (with many timelines an
/// arrival axis needs 34 words and a board's moves one or two: one width for all doubled the
/// words every hypercuboid copy moves).
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Layout {
    k0: u32,
    k1: u32,
    split: u32,
    dim: u32,
}

impl Layout {
    /// For axes of `widths` words: `k1` the widest, from the first axis that wide on.
    fn of(widths: impl Iterator<Item = usize> + Clone) -> Layout {
        let k1 = widths.clone().max().unwrap_or(0).max(1);
        let split = widths.clone().position(|w| w == k1).unwrap_or(0);
        let k0 = widths.clone().take(split).max().unwrap_or(0).max(1);
        Layout { k0: k0 as u32, k1: k1 as u32, split: split as u32, dim: widths.count() as u32 }
    }
    /// Words in all.
    #[inline(always)]
    fn words(&self) -> usize {
        self.split as usize * self.k0 as usize + (self.dim - self.split) as usize * self.k1 as usize
    }
    /// The words of axis `i`.
    #[inline(always)]
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        let (split, k0, k1) = (self.split as usize, self.k0 as usize, self.k1 as usize);
        if i < split {
            i * k0..(i + 1) * k0
        } else {
            let start = split * k0 + (i - split) * k1;
            start..start + k1
        }
    }
}

thread_local! {
    static HC_POOL: std::cell::RefCell<Vec<Vec<u64>>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Words held by the pool's buffers (their capacities).
    static HC_POOL_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
const HC_POOL_MAX: usize = 1 << 16;
/// Words a thread's pool holds at most (64 MB; 8 MB in the browser, whose threads share one
/// memory of at most 4 GB and whose allocator keeps small blocks per thread anyway): with many
/// timelines a buffer is ~14 KB, and 65,536 of them per search thread ran that memory out.
const HC_POOL_WORDS: usize = if cfg!(target_arch = "wasm32") { 1 << 20 } else { 8 << 20 };

/// A word buffer holding a copy of `src` (from the pool when one is free).
#[inline]
fn pooled_copy(src: &[u64]) -> Vec<u64> {
    let mut w = HC_POOL.with(|p| p.borrow_mut().pop()).unwrap_or_default();
    HC_POOL_HELD.with(|h| h.set(h.get() - w.capacity()));
    fit(&mut w, src.len());
    w.extend_from_slice(src);
    w
}

/// Empty `w`, holding at least `n` words. A buffer too small is replaced by one of exactly `n`
/// words, not grown: growing doubles it, and the pool then held buffers two to four times the
/// size of the hypercuboids (with 57 timelines, a quarter of a search's memory).
#[inline]
fn fit(w: &mut Vec<u64>, n: usize) {
    w.clear();
    if w.capacity() < n {
        *w = Vec::with_capacity(n);
    }
}

impl Clone for Hc {
    #[inline]
    fn clone(&self) -> Self {
        Hc { layout: self.layout, w: pooled_copy(&self.w) }
    }

    fn clone_from(&mut self, source: &Self) {
        self.layout = source.layout;
        fit(&mut self.w, source.w.len());
        self.w.extend_from_slice(&source.w);
    }
}

impl Drop for Hc {
    #[inline]
    fn drop(&mut self) {
        if self.w.capacity() != 0 {
            let w = std::mem::take(&mut self.w);
            HC_POOL.with(|p| {
                let mut p = p.borrow_mut();
                HC_POOL_HELD.with(|h| {
                    if p.len() < HC_POOL_MAX && h.get() + w.capacity() <= HC_POOL_WORDS {
                        h.set(h.get() + w.capacity());
                        p.push(w);
                    }
                });
            });
        }
    }
}

impl std::ops::Index<usize> for Hc {
    type Output = Bits;
    #[inline(always)]
    fn index(&self, i: usize) -> &Bits {
        Bits::from_words(&self.w[self.layout.range(i)])
    }
}
impl std::ops::IndexMut<usize> for Hc {
    #[inline(always)]
    fn index_mut(&mut self, i: usize) -> &mut Bits {
        let r = self.layout.range(i);
        Bits::from_words_mut(&mut self.w[r])
    }
}

impl std::fmt::Debug for Hc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries((0..self.dimension()).map(|n| &self[n])).finish()
    }
}

/// Points sharing chosen coordinates on some axes; unlisted axes are free. Axes are kept in
/// ascending order.
#[derive(Clone, Debug, Default)]
pub struct Slice {
    pub fixed: Vec<(usize, IntegerSet)>,
}

impl Slice {
    pub fn new() -> Self {
        Slice { fixed: Vec::new() }
    }
    /// Room for `n` fixed axes (one allocation for a slice built axis by axis).
    pub fn with_capacity(n: usize) -> Self {
        Slice { fixed: Vec::with_capacity(n) }
    }
    /// Fix axis `n` to `values` (replacing an earlier choice for it).
    pub fn fix_axis(&mut self, n: usize, values: IntegerSet) {
        match self.fixed.binary_search_by_key(&n, |e| e.0) {
            Ok(i) => self.fixed[i].1 = values,
            Err(i) => self.fixed.insert(i, (n, values)),
        }
    }
    /// Restrict axis `n` to `values` (intersecting an earlier choice for it).
    pub fn restrict_axis(&mut self, n: usize, values: IntegerSet) {
        match self.fixed.binary_search_by_key(&n, |e| e.0) {
            Ok(i) => self.fixed[i].1.and_assign(&values),
            Err(i) => self.fixed.insert(i, (n, values)),
        }
    }
    pub fn contains(&self, p: &Point) -> bool {
        self.fixed.iter().all(|(n, c)| c.contains(p[*n]))
    }
}

thread_local! {
    /// Scratch of the pieces a hypercuboid is cut into (kept between cuts).
    pub static PIECES: std::cell::RefCell<Vec<Hc>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Hc {
    /// Axes sized to hold every value of the given sets (and of any subset of them).
    pub fn new(axes: Vec<IntegerSet>) -> Self {
        let layout = Layout::of(axes.iter().map(|a| a.words().len()));
        let mut w = vec![0u64; layout.words()];
        for (n, a) in axes.iter().enumerate() {
            let start = layout.range(n).start;
            w[start..start + a.words().len()].copy_from_slice(a.words());
        }
        Hc { layout, w }
    }
    /// Make this `dim` axes, axis `n` holding {0, ..., len(n) - 1} (reusing the storage).
    pub fn set_ranges(&mut self, dim: usize, len: impl Fn(usize) -> usize) {
        let layout = Layout::of((0..dim).map(|n| len(n).div_ceil(64)));
        self.layout = layout;
        fit(&mut self.w, layout.words());
        self.w.resize(layout.words(), 0);
        for n in 0..dim {
            let l = len(n);
            let ax = &mut self.w[layout.range(n)];
            ax[..l / 64].fill(u64::MAX);
            if !l.is_multiple_of(64) {
                ax[l / 64] = (1u64 << (l % 64)) - 1;
            }
        }
    }
    /// The words it holds (its axes' sets).
    #[inline]
    pub fn words(&self) -> usize {
        self.w.len()
    }
    #[inline(always)]
    pub fn dimension(&self) -> usize {
        self.layout.dim as usize
    }
    pub fn contains(&self, p: &Point) -> bool {
        (0..self.dimension()).all(|n| self[n].contains(p[n]))
    }
    pub fn intersects(&self, s: &Slice) -> bool {
        s.fixed.iter().all(|(i, c)| self[*i].intersects(c))
    }
    pub fn is_empty(&self) -> bool {
        (0..self.dimension()).any(|n| self[n].is_empty())
    }
    pub fn volume(&self) -> usize {
        (0..self.dimension()).map(|n| self[n].len()).product()
    }

    /// Remove a slice the HC is known to intersect; the pieces go to `out` in order.
    pub fn remove_slice_with(&self, s: &Slice, out: impl FnMut(Hc)) {
        self.clone().into_remove_slice_with(s, out);
    }

    /// Remove a slice while reusing the owned HC as the remaining intersection.
    pub fn into_remove_slice_with(self, s: &Slice, mut out: impl FnMut(Hc)) {
        let mut remaining = self;
        for (i, fixed) in &s.fixed {
            let i = *i;
            if remaining[i].is_subset_of(fixed) {
                continue;
            }
            let mut x = remaining.clone();
            x[i].minus(fixed);
            // A slice may list coordinates outside this HC: the later pieces must not gain them.
            remaining[i].and_assign(fixed);
            if !x[i].is_empty() {
                out(x);
            }
        }
    }

    pub fn remove_slice(&self, s: &Slice) -> SearchSpace {
        let mut r = SearchSpace::default();
        self.remove_slice_with(s, |h| r.hcs.push(h));
        r
    }

    /// Everything but the point `p`, as disjoint pieces (in axis order) passed to `out`.
    pub fn remove_point_with(&self, p: &Point, out: impl FnMut(Hc)) {
        self.clone().into_remove_point_with(p, out);
    }

    /// Remove a point while reusing the owned HC as the remaining prefix.
    pub fn into_remove_point_with(self, p: &Point, mut out: impl FnMut(Hc)) {
        let mut remaining = self;
        for i in 0..p.len() {
            if remaining[i].has_other_than(p[i]) {
                let mut x = remaining.clone();
                x[i].erase(p[i]);
                out(x);
            }
            remaining[i].assign_singleton(p[i]);
        }
    }

    pub fn remove_point(&self, p: &Point) -> SearchSpace {
        let mut r = SearchSpace::default();
        self.remove_point_with(p, |h| r.hcs.push(h));
        r
    }

    pub fn remove_slice_carefully(&self, s: &Slice) -> SearchSpace {
        for (i, fixed) in &s.fixed {
            if !self[*i].intersects(fixed) {
                return SearchSpace { hcs: vec![self.clone()] };
            }
        }
        self.remove_intersected(s)
    }

    fn remove_intersected(&self, s: &Slice) -> SearchSpace {
        let mut result = SearchSpace::default();
        self.remove_slice_with(s, |h| result.hcs.push(h));
        result
    }

    pub fn is_slice_good(&self, s: &Slice, max_codim: usize) -> bool {
        let mut count = 0;
        for (i, fixed) in &s.fixed {
            if !self[*i].intersects(fixed) {
                return false;
            }
            if !self[*i].is_subset_of(fixed) {
                if count >= max_codim {
                    return false;
                }
                count += 1;
            }
        }
        true
    }

    pub fn remove_slice_if_good(&self, s: &Slice, max_codim: usize) -> SearchSpace {
        if !self.is_slice_good(s, max_codim) {
            return SearchSpace { hcs: vec![self.clone()] };
        }
        self.remove_intersected(s)
    }

    /// (part with value i on axis n, part without it)
    pub fn split(&self, n: usize, i: Index) -> (Hc, Hc) {
        let mut a = self.clone();
        let mut b = self.clone();
        a[n].assign_singleton(i);
        b[n].erase(i);
        (a, b)
    }
}

/// Hypercuboids `SearchSpace::remove_slice_backwards` looks at, from the back, at most (as
/// `REGION_LOOKBACK` for regions). A slice met by most of them walked a list of thousands every
/// time (an escape search with 57 timelines spent 0.4 ms per slice); the pieces it leaves meet
/// the same problem again later and are cut then.
const SLICE_LOOKBACK: usize = 64;

/// Union of hypercuboids, consumed from the back.
#[derive(Clone, Debug, Default)]
pub struct SearchSpace {
    pub hcs: Vec<Hc>,
}

impl SearchSpace {
    pub fn from_vec(hcs: Vec<Hc>) -> Self {
        SearchSpace { hcs }
    }
    pub fn is_empty(&self) -> bool {
        self.hcs.iter().all(|h| h.is_empty())
    }
    pub fn len(&self) -> usize {
        self.hcs.len()
    }
    pub fn volume(&self) -> usize {
        self.hcs.iter().map(|h| h.volume()).sum()
    }
    pub fn contains(&self, p: &Point) -> bool {
        self.hcs.iter().any(|h| h.contains(p))
    }
    pub fn concat(&mut self, other: SearchSpace) {
        self.hcs.extend(other.hcs);
    }
    pub fn prune_empty(&mut self) {
        self.hcs.retain(|h| !h.is_empty());
    }
    pub fn push_back(&mut self, hc: Hc) {
        self.hcs.push(hc);
    }
    pub fn push_front(&mut self, hc: Hc) {
        self.hcs.insert(0, hc);
    }
    pub fn back(&mut self) -> &mut Hc {
        self.hcs.last_mut().unwrap()
    }
    pub fn pop_back(&mut self) -> Option<Hc> {
        self.hcs.pop()
    }
    pub fn iter(&self) -> std::slice::Iter<'_, Hc> {
        self.hcs.iter()
    }
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Hc> {
        self.hcs.iter_mut()
    }

    /// Starting at the back, remove `s` while intersections stay dense, replacing each HC in place.
    pub fn remove_slice_backwards(&mut self, s: &Slice, mut force_back: bool, disjoint_weight: usize, max_codim: usize) {
        if self.hcs.is_empty() {
            return;
        }
        let mut intersect = 0usize;
        let mut disjoint = 0usize;
        let mut current = self.hcs.len() - 1;
        loop {
            let has_previous = current != 0;
            let hc = &self.hcs[current];
            if hc.intersects(s) {
                // As `remove_slice_carefully` / `remove_slice_if_good`, without copying a
                // hypercuboid they leave whole (with many timelines one is tens of KB).
                let split = if force_back { s.fixed.iter().all(|(i, fixed)| hc[*i].intersects(fixed)) } else { hc.is_slice_good(s, max_codim) };
                if split {
                    // Its pieces replace it: it is taken, not copied.
                    let hc = std::mem::take(&mut self.hcs[current]);
                    PIECES.with(|p| {
                        let mut pieces = p.borrow_mut();
                        pieces.clear();
                        hc.into_remove_slice_with(s, |h| pieces.push(h));
                        self.hcs.splice(current..current + 1, pieces.drain(..));
                    });
                }
                intersect += 1;
            } else {
                disjoint += 1;
            }
            if !has_previous || disjoint * disjoint_weight >= intersect || intersect + disjoint >= SLICE_LOOKBACK {
                break;
            }
            force_back = false;
            current -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_slice(hc: &Hc, s: &Slice) -> Vec<Hc> {
        let mut out = Vec::new();
        let mut remaining = hc.clone();
        for (i, fixed) in &s.fixed {
            let mut x = remaining.clone();
            x[*i].minus(fixed);
            remaining[*i].and_assign(fixed);
            if !x[*i].is_empty() { out.push(x); }
        }
        out
    }

    fn reference_point(hc: &Hc, p: &Point) -> Vec<Hc> {
        let mut out = Vec::new();
        let mut remaining = hc.clone();
        for (i, &v) in p.iter().enumerate() {
            if remaining[i].has_other_than(v) {
                let mut x = remaining.clone();
                x[i].erase(v);
                out.push(x);
            }
            remaining[i].assign_singleton(v);
        }
        out
    }

    #[test]
    fn splits_preserve_the_exact_piece_sequence() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
        for case in 0..2048 {
            let dim = (next() % 12 + 1) as usize;
            let width = (next() % 4 + 1) as usize * 64;
            let axes: Vec<_> = (0..dim).map(|_| {
                let mut set = IntegerSet::new();
                for _ in 0..next() % 40 { set.insert((next() as usize % width) as Index); }
                set
            }).collect();
            let hc = Hc::new(axes.clone());
            let mut slice = Slice::new();
            let mut point = Vec::new();
            for (i, axis) in axes.iter().enumerate() {
                if next() & 1 == 0 {
                    let mut fixed = if next() & 1 == 0 { axis.clone() } else { IntegerSet::new() };
                    // Include values outside the live set and across word boundaries.
                    for _ in 0..next() % 40 { fixed.insert((next() as usize % width) as Index); }
                    slice.fix_axis(i, fixed);
                }
                point.push((next() as usize % (hc.layout.range(i).len() * 64)) as Index);
            }
            let expected = reference_slice(&hc, &slice);
            let mut got = Vec::new();
            hc.clone().into_remove_slice_with(&slice, |h| got.push(h));
            assert_eq!(got, expected, "slice case {case}");
            assert_eq!(hc.remove_slice(&slice).hcs, expected);
            let expected = reference_point(&hc, &point);
            let mut got = Vec::new();
            hc.clone().into_remove_point_with(&point, |h| got.push(h));
            assert_eq!(got, expected, "point case {case}");
            assert_eq!(hc.remove_point(&point).hcs, expected);
            let mut copy = Hc::new(vec![IntegerSet::range(512)]);
            copy.clone_from(&hc);
            assert_eq!(copy, hc);
        }
    }
}
