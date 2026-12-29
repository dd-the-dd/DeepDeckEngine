//! Running out of memory ends the work of one agent, not the process.
//!
//! Rust ends the process when an allocation fails, and an allocator may not unwind. So a reserve is held: when the system
//! refuses an allocation, the reserve is given back, the allocation is made from it, and the thread that asked is `starved`. Its
//! work then ends at its next step (`stop::fed`). One allocation larger than the reserve still ends the process.

use deepdeck_net::stop::starve;
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

const RESERVE: usize = 64 << 20;
const PLACE: Layout = Layout::new::<[u8; RESERVE]>();

static HELD: AtomicPtr<u8> = AtomicPtr::new(null_mut());

struct Reserved;

#[global_allocator]
static MEMORY: Reserved = Reserved;

/// Holds the reserve again, when there is room for it.
pub fn reserve() {
    if !HELD.load(Ordering::Acquire).is_null() {
        return;
    }
    // SAFETY: `PLACE` is not empty; what is not kept in `HELD` is given back at once, as it was asked.
    unsafe {
        let made = System.alloc(PLACE);
        if !made.is_null()
            && HELD
                .compare_exchange(null_mut(), made, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
        {
            System.dealloc(made, PLACE);
        }
    }
}

/// `ask` again once the reserve is given back.
#[cold]
fn again(ask: impl Fn() -> *mut u8) -> *mut u8 {
    starve();
    let held = HELD.swap(null_mut(), Ordering::AcqRel);
    if !held.is_null() {
        // SAFETY: `held` was made with `PLACE` by `reserve`, and the swap lets one thread alone have it.
        unsafe { System.dealloc(held, PLACE) };
    }
    ask() // (another thread may have given it back meanwhile)
}

// SAFETY: each call is the system allocator's, made once more when it has failed.
unsafe impl GlobalAlloc for Reserved {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let made = unsafe { System.alloc(layout) };
        if made.is_null() {
            again(|| unsafe { System.alloc(layout) })
        } else {
            made
        }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let made = unsafe { System.alloc_zeroed(layout) };
        if made.is_null() {
            again(|| unsafe { System.alloc_zeroed(layout) })
        } else {
            made
        }
    }
    unsafe fn realloc(&self, held: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let made = unsafe { System.realloc(held, layout, size) };
        if made.is_null() {
            again(|| unsafe { System.realloc(held, layout, size) })
        } else {
            made
        }
    }
    unsafe fn dealloc(&self, held: *mut u8, layout: Layout) {
        unsafe { System.dealloc(held, layout) }
    }
}
