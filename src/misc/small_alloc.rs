//! A global allocator for the native binaries: the system allocator, with small blocks kept on
//! per-thread free lists. The search allocates and frees millions of small buffers (sets, slices,
//! action lists) per second; a free list hands them back without the system heap's locks.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr::null_mut;

/// Size classes: multiples of `STEP` up to `MAX` bytes.
const STEP: usize = 16;
const MAX: usize = 2048;
const CLASSES: usize = MAX / STEP;
/// Blocks a thread keeps per class (beyond them, frees go back to the system): up to
/// `KEEP_BYTES` of each class, at most `KEEP` blocks (a thread holds at most ~32 MB).
const KEEP: u32 = 4096;
const KEEP_BYTES: usize = 256 << 10;

#[inline(always)]
fn keep(c: usize) -> u32 {
    (KEEP_BYTES / ((c + 1) * STEP)).min(KEEP as usize) as u32
}

thread_local! {
    static HEADS: [Cell<*mut u8>; CLASSES] = const { [const { Cell::new(null_mut()) }; CLASSES] };
    static LENS: [Cell<u32>; CLASSES] = const { [const { Cell::new(0) }; CLASSES] };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    /// Returns the thread's blocks to the system when it exits (the UCI loop starts a thread
    /// per search).
    static GUARD: Guard = const { Guard };
}

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = HEADS.try_with(|h| {
            let _ = LENS.try_with(|n| {
                for c in 0..CLASSES {
                    let mut p = h[c].get();
                    while !p.is_null() {
                        // SAFETY: a free block's first word holds the next free block.
                        let next = unsafe { *(p as *mut *mut u8) };
                        unsafe { System.dealloc(p, class_layout(c)) };
                        p = next;
                    }
                    h[c].set(null_mut());
                    // Frees after this (later thread-local destructors) go to the system.
                    n[c].set(KEEP);
                }
            });
        });
    }
}

/// The class of a layout served from the free lists, if any.
#[inline(always)]
fn class(l: Layout) -> Option<usize> {
    if l.size() == 0 || l.size() > MAX || l.align() > STEP {
        return None;
    }
    Some((l.size() - 1) / STEP)
}

#[inline(always)]
fn class_layout(c: usize) -> Layout {
    // SAFETY: (c + 1) * STEP is a nonzero multiple of STEP, a power of two.
    unsafe { Layout::from_size_align_unchecked((c + 1) * STEP, STEP) }
}

pub struct SmallAlloc;

unsafe impl GlobalAlloc for SmallAlloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let Some(c) = class(l) else { return unsafe { System.alloc(l) } };
        let p = HEADS
            .try_with(|h| {
                let p = h[c].get();
                if !p.is_null() {
                    // SAFETY: a free block's first word holds the next free block.
                    h[c].set(unsafe { *(p as *mut *mut u8) });
                    LENS.with(|n| n[c].set(n[c].get() - 1));
                }
                p
            })
            .unwrap_or(null_mut());
        if p.is_null() { unsafe { System.alloc(class_layout(c)) } } else { p }
    }

    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(c) = class(l) else { return unsafe { System.dealloc(p, l) } };
        let kept = LENS
            .try_with(|n| {
                if n[c].get() >= keep(c) {
                    return false;
                }
                n[c].set(n[c].get() + 1);
                if !REGISTERED.replace(true) {
                    let _ = GUARD.try_with(|_| ());
                }
                HEADS.with(|h| {
                    // SAFETY: the block is at least STEP bytes and STEP-aligned.
                    unsafe { *(p as *mut *mut u8) = h[c].get() };
                    h[c].set(p);
                });
                true
            })
            .unwrap_or(false);
        if !kept {
            unsafe { System.dealloc(p, class_layout(c)) }
        }
    }

    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller guarantees `new_size` with `l.align()` is a valid layout.
        let nl = unsafe { Layout::from_size_align_unchecked(new_size, l.align()) };
        match (class(l), class(nl)) {
            (None, None) => unsafe { System.realloc(p, l, new_size) },
            (Some(a), Some(b)) if a == b => p,
            _ => {
                let q = unsafe { self.alloc(nl) };
                if !q.is_null() {
                    unsafe {
                        std::ptr::copy_nonoverlapping(p, q, l.size().min(new_size));
                        self.dealloc(p, l);
                    }
                }
                q
            }
        }
    }
}
