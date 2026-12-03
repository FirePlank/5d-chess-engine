//! The browser's threaded build (wasm32 with atomics) runs every search thread on one shared
//! WebAssembly memory. When one thread grows it (the allocator asking for more), the browser
//! updates the other threads' idea of its size lazily, and their bulk copies and fills
//! (`memory.copy` / `memory.fill`, i.e. every `memcpy` / `memset`) are bounds-checked against
//! that idea: a thread copying into or out of a block that lies in memory another thread just
//! grew trapped with "memory access out of bounds" (Chromium; WebKit had the same bug). That
//! killed Lazy SMP helpers mid-search on the site, and the main thread later aborted
//! ("unreachable") out of memory.
//!
//! `memory.grow(0)` brings the calling thread's view up to date. The allocator does it for
//! every block it hands out that lies past what this thread has seen, or once the memory has
//! grown since it last looked; `sync` does it where a thread picks up another thread's data.
//!
//! The C allocator under it (wasi-libc's dlmalloc) has one lock for every thread, and a search
//! with many timelines allocates and frees small blocks all the time: with 8 threads each spent
//! about three quarters of its time in `malloc` / `free` and waiting for that lock, and depth 1
//! took ten times as long as on one thread. So small blocks freed by a thread are kept in that
//! thread's own lists, by size class, and handed out again without the lock (as native
//! allocators do).
//!
//! The C allocator also grows the memory by as little as it needs (a 64 KB page at a time), and
//! growing a shared memory is slow: a search that built 675 MB of hypercuboids spent 84% of its
//! time there. So once it has grown the memory, a block of a sixteenth of the memory (16 to
//! 64 MB) is allocated and freed at once: the space stays free at the top for the next blocks.
//!
//! Elsewhere all of this compiles to nothing.

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod imp {
    use core::arch::wasm32::{memory_grow, memory_size};
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    const PAGE: usize = 65536;

    thread_local! {
        /// Pages of the memory this thread is known to see.
        static SEEN: Cell<usize> = const { Cell::new(0) };
    }

    /// Refresh this thread's view if the memory has grown since it last looked, or if it must
    /// reach `pages` pages (counted in pages: 4 GB is past `usize` in bytes).
    #[inline]
    pub fn sync_pages(pages: usize) {
        SEEN.with(|seen| {
            if pages > seen.get() || memory_size::<0>() > seen.get() {
                memory_grow::<0>(0);
                seen.set(memory_size::<0>());
            }
        });
    }

    /// `System` with the view refreshed before and after each allocation, and small blocks kept
    /// in per-thread lists. Zeroing is the trait's default and reallocating goes through `alloc`
    /// too, so their `memset` / `memcpy` run here, after the refresh, not inside the C allocator
    /// before it.
    pub struct Allocator;

    /// Size classes of the per-thread lists: powers of two from 16 bytes (`16 << class`).
    const CLASSES: usize = 13;
    const SMALLEST: usize = 16;
    const LARGEST: usize = SMALLEST << (CLASSES - 1);
    /// Bytes a thread keeps in each class's list; what it frees beyond goes back to the C allocator.
    const KEEP_BYTES: usize = 256 << 10;

    thread_local! {
        /// Each class's list of free blocks (0: empty), linked through their first word. No
        /// destructor: the allocator may run while the thread exits.
        static FREE: [Cell<usize>; CLASSES] = const { [const { Cell::new(0) }; CLASSES] };
        /// Blocks in each list.
        static KEPT: [Cell<usize>; CLASSES] = const { [const { Cell::new(0) }; CLASSES] };
    }

    /// The size class of a block of `layout`, if the lists take it.
    #[inline]
    fn class(layout: Layout) -> Option<usize> {
        if layout.size() > LARGEST || layout.align() > SMALLEST {
            return None;
        }
        let size = layout.size().max(SMALLEST);
        Some((usize::BITS - (size - 1).leading_zeros()) as usize - SMALLEST.trailing_zeros() as usize)
    }

    /// The least the memory grows by at a time, and the most.
    const GROW_MIN: usize = 16 << 20;
    const GROW_MAX: usize = 64 << 20;

    /// `System.alloc`, and when it had to grow the memory, a reserve grown with it in one step.
    #[inline]
    unsafe fn system_alloc(layout: Layout) -> *mut u8 {
        let before = memory_size::<0>();
        // SAFETY: as `GlobalAlloc::alloc`, forwarded.
        let p = unsafe { System.alloc(layout) };
        if memory_size::<0>() > before {
            let step = (memory_size::<0>() * PAGE / 16).clamp(GROW_MIN, GROW_MAX);
            // SAFETY: a valid layout; the block is freed at once (it may not fit: then nothing).
            unsafe {
                let reserve = Layout::from_size_align_unchecked(step, SMALLEST);
                let q = System.alloc(reserve);
                if !q.is_null() {
                    System.dealloc(q, reserve);
                }
            }
        }
        p
    }

    /// The C allocator's layout of a block of `class`.
    #[inline]
    fn class_layout(class: usize) -> Layout {
        // SAFETY: a power of two size, 16-byte aligned.
        unsafe { Layout::from_size_align_unchecked(SMALLEST << class, SMALLEST) }
    }

    unsafe impl GlobalAlloc for Allocator {
        #[inline]
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            sync_pages(0);
            let (p, size) = match class(layout) {
                Some(c) => {
                    let kept = FREE.with(|free| {
                        let p = free[c].get();
                        if p != 0 {
                            // SAFETY: a block of this class this thread freed, holding the next one.
                            free[c].set(unsafe { *(p as *const usize) });
                            KEPT.with(|kept| kept[c].set(kept[c].get() - 1));
                        }
                        p as *mut u8
                    });
                    if kept.is_null() {
                        // SAFETY: a valid non-zero layout.
                        (unsafe { system_alloc(class_layout(c)) }, SMALLEST << c)
                    } else {
                        (kept, SMALLEST << c)
                    }
                }
                // SAFETY: as `GlobalAlloc::alloc`, forwarded.
                None => (unsafe { system_alloc(layout) }, layout.size()),
            };
            if !p.is_null() {
                sync_pages((p as usize).saturating_add(size).div_ceil(PAGE));
            }
            p
        }

        #[inline]
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            match class(layout) {
                Some(c) => {
                    let keep = KEPT.with(|kept| {
                        let n = kept[c].get();
                        let keep = n < (KEEP_BYTES / (SMALLEST << c)).max(64);
                        if keep {
                            kept[c].set(n + 1);
                        }
                        keep
                    });
                    if keep {
                        FREE.with(|free| {
                            // SAFETY: the block is this class's size (at least a word) and free.
                            unsafe { *(p as *mut usize) = free[c].get() };
                            free[c].set(p as usize);
                        });
                    } else {
                        // SAFETY: allocated by `System` with the class's layout.
                        unsafe { System.dealloc(p, class_layout(c)) }
                    }
                }
                // SAFETY: as `GlobalAlloc::dealloc`, forwarded.
                None => unsafe { System.dealloc(p, layout) },
            }
        }

        #[inline]
        unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: as `GlobalAlloc::realloc`: `new_size` with the old alignment is valid.
            let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
            if let (Some(a), Some(b)) = (class(layout), class(new_layout))
                && a == b
            {
                return p; // Still fits its block.
            }
            // SAFETY: as the trait's default (the copy runs after `alloc`'s refresh).
            unsafe {
                let q = self.alloc(new_layout);
                if !q.is_null() {
                    std::ptr::copy_nonoverlapping(p, q, layout.size().min(new_size));
                    self.dealloc(p, layout);
                }
                q
            }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Allocator = Allocator;
}

/// Bring this thread's view of the shared memory up to date (before reading data another thread
/// allocated); a no-op outside the threaded browser build.
#[inline]
pub fn sync() {
    #[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
    imp::sync_pages(0);
}
