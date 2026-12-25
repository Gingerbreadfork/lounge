//! Counts what a piece of code takes from the heap, for tests of what it copies or reads.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static TAKEN: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

struct Counting;

fn note(bytes: usize) {
    // A thread that is ending has no counter left, and nothing measures it.
    let _ = TAKEN.try_with(|taken| {
        let (times, total) = taken.get();
        taken.set((times + 1, total + bytes as u64));
    });
}

// SAFETY: every call is passed on to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What `work` gives back, with how many times it took memory on this thread and how many bytes in all.
pub(crate) fn taken<T>(work: impl FnOnce() -> T) -> (T, u64, u64) {
    let before = TAKEN.get();
    let out = work();
    let after = TAKEN.get();
    (out, after.0 - before.0, after.1 - before.1)
}
