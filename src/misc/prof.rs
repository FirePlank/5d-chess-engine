//! Feature-gated wall-clock section counters (`--features prof`); free when disabled.

pub const NAMES: [&str; 36] = [
    "build_hc", "hc_movegen", "take_point", "jump+present", "find_checks", "space_ops",
    "ordering", "state_clone", "qsearch", "eval", "in_check", "tt_validate",
    "hc_entries", "hc_branch", "hc_finish", "hc_status", "local_captures", "null_move",
    "hc_physical", "hc_jumps", "nnue_boards", "nnue_embed", "nnue_head", "nnue_relations",
    "nnue_ft", "nnue_l2", "hce_sides", "hce_hand", "hce_resid", "ord_detector", "ord_axes", "ord_sort",
    "ord_activated", "ord_gives_check", "spare1", "spare2",
];

#[cfg(feature = "prof")]
pub static COUNTERS: [std::sync::atomic::AtomicU64; 36] = [const { std::sync::atomic::AtomicU64::new(0) }; 36];
#[cfg(feature = "prof")]
pub static CALLS: [std::sync::atomic::AtomicU64; 36] = [const { std::sync::atomic::AtomicU64::new(0) }; 36];

/// Times its section until dropped: bind it (`let _prof = scope(i);`), or it measures nothing.
#[cfg(feature = "prof")]
pub struct Scope(usize, std::time::Instant, usize);
#[cfg(feature = "prof")]
thread_local! {
    pub static CUR: std::cell::Cell<usize> = const { std::cell::Cell::new(63) };
}
#[cfg(feature = "prof")]
pub static ALLOCS: [std::sync::atomic::AtomicU64; 64] = [const { std::sync::atomic::AtomicU64::new(0) }; 64];
/// Count an allocation against the innermost open section (63: none).
#[cfg(feature = "prof")]
pub fn note_alloc() {
    let i = CUR.try_with(|c| c.get()).unwrap_or(63);
    let k = ALLOCS[i].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // (Reading `SAMPLE` the first time allocates: the guard is set before.)
    if IN_SAMPLE.try_with(|f| f.replace(true)).unwrap_or(true) {
        return;
    }
    let (every, section) = *SAMPLE;
    if every > 0 && i == section && k % every == 0 {
        sample_alloc();
    }
    let _ = IN_SAMPLE.try_with(|f| f.set(false));
}
/// `ALLOC_SAMPLE=every[:section]`: every `every`-th allocation of `section` (default 63, none)
/// has its call stack (the first `kairos` frames, needs line tables) counted for the report.
#[cfg(feature = "prof")]
static SAMPLE: std::sync::LazyLock<(u64, usize)> = std::sync::LazyLock::new(|| {
    let v = std::env::var("ALLOC_SAMPLE").unwrap_or_default();
    let mut it = v.split(':');
    let every = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let section = it.next().and_then(|x| x.parse().ok()).unwrap_or(63);
    (every, section)
});
#[cfg(feature = "prof")]
thread_local! {
    static IN_SAMPLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(feature = "prof")]
static STACKS: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> = std::sync::Mutex::new(None);
#[cfg(feature = "prof")]
fn sample_alloc() {
    let bt = std::backtrace::Backtrace::force_capture().to_string();
    let frames: Vec<&str> = bt
        .lines()
        .map(str::trim)
        .filter(|l| l.contains(": kairos::") && !l.contains("kairos::misc::prof") && !l.contains("CountAlloc"))
        .take(4)
        .map(|l| l.split_once(": ").map_or(l, |x| x.1))
        .collect();
    let key = frames.join(" < ");
    if let Ok(mut m) = STACKS.lock() {
        *m.get_or_insert_with(Default::default).entry(key).or_insert(0) += 1;
    }
}
#[cfg(not(feature = "prof"))]
pub struct Scope;
#[cfg(feature = "prof")]
impl Drop for Scope {
    fn drop(&mut self) {
        COUNTERS[self.0].fetch_add(self.1.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        let _ = CUR.try_with(|c| c.set(self.2));
        CALLS[self.0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}
#[cfg(feature = "prof")]
#[inline(always)]
#[must_use = "a section is timed until its guard is dropped"]
pub fn scope(i: usize) -> Scope {
    let prev = CUR.try_with(|c| c.replace(i)).unwrap_or(63);
    Scope(i, std::time::Instant::now(), prev)
}
#[cfg(not(feature = "prof"))]
#[inline(always)]
#[must_use = "a section is timed until its guard is dropped"]
pub fn scope(_: usize) -> Scope {
    Scope
}

/// Event counters (`count`), reported by index when non-zero.
#[cfg(feature = "prof")]
pub static EVENTS: [std::sync::atomic::AtomicU64; 32] = [const { std::sync::atomic::AtomicU64::new(0) }; 32];
#[cfg(feature = "prof")]
#[inline(always)]
pub fn count(i: usize) {
    EVENTS[i].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
#[cfg(not(feature = "prof"))]
#[inline(always)]
pub fn count(_: usize) {}

pub fn report() -> String {
    #[cfg(feature = "prof")]
    {
        let mut s = String::new();
        for (i, e) in EVENTS.iter().enumerate() {
            let v = e.load(std::sync::atomic::Ordering::Relaxed);
            if v > 0 {
                s += &format!("  event {:<2} {:>12}\n", i, v);
            }
        }
        if let Ok(m) = STACKS.lock()
            && let Some(m) = m.as_ref() {
                let mut v: Vec<_> = m.iter().collect();
                v.sort_by(|a, b| b.1.cmp(a.1));
                for (k, n) in v.iter().take(30) {
                    s += &format!("  stack {:>6} {}\n", n, k);
                }
            }
        for (i, a) in ALLOCS.iter().enumerate() {
            let v = a.load(std::sync::atomic::Ordering::Relaxed);
            if v > 0 {
                s += &format!("  allocs {:<14} {:>12}\n", NAMES.get(i).copied().unwrap_or("(none)"), v);
            }
        }
        for (i, n) in NAMES.iter().enumerate() {
            let v = COUNTERS[i].load(std::sync::atomic::Ordering::Relaxed);
            let calls = CALLS[i].load(std::sync::atomic::Ordering::Relaxed);
            if v > 0 {
                s += &format!("  {:<14} {:>9.3}s {:>10} calls {:>8.2}us/call\n", n, v as f64 * 1e-9, calls, v as f64 * 1e-3 / calls.max(1) as f64);
            }
        }
        s
    }
    #[cfg(not(feature = "prof"))]
    String::new()
}
