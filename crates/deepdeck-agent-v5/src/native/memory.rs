//! Running out of memory ends the work of one agent, not the process.
//!
//! Rust ends the process when an allocation fails, and an allocator may not unwind. So a reserve is held: when the system
//! refuses an allocation, the reserve is given back, the allocation is made from it, and the thread that asked is `starved`. Its
//! work then ends at its next step (`stop::fed`). One allocation larger than the reserve still ends the process.

use deepdeck_net::stop::starve;
use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};

pub const RESERVE: usize = 64 << 20;
const PLACE: Layout = Layout::new::<[u8; RESERVE]>();

/// `A`, with the reserve. The caller declares it as its global allocator.
pub struct Reserved<A = System> {
    under: A,
    held: AtomicPtr<u8>,
}

impl<A: GlobalAlloc> Reserved<A> {
    pub const fn new(under: A) -> Self {
        Self {
            under,
            held: AtomicPtr::new(null_mut()),
        }
    }

    /// Holds the reserve, again when it was given back. False when there is no room for it: nothing may begin then, for the first
    /// allocation refused would end the process.
    pub fn reserve(&self) -> bool {
        if !self.held.load(Ordering::Acquire).is_null() {
            return true;
        }
        // SAFETY: `PLACE` is not empty; what is not kept in `held` is given back at once, as it was asked.
        unsafe {
            let made = self.under.alloc(PLACE);
            if !made.is_null()
                && self
                    .held
                    .compare_exchange(null_mut(), made, Ordering::AcqRel, Ordering::Acquire)
                    .is_err()
            {
                self.under.dealloc(made, PLACE);
            }
            !made.is_null()
        }
    }

    /// `ask` again once the reserve is given back.
    #[cold]
    fn again(&self, ask: impl Fn() -> *mut u8) -> *mut u8 {
        starve();
        let held = self.held.swap(null_mut(), Ordering::AcqRel);
        if !held.is_null() {
            // SAFETY: `held` was made with `PLACE` by `reserve`, and the swap lets one thread alone have it.
            unsafe { self.under.dealloc(held, PLACE) };
        }
        ask() // (another thread may have given it back meanwhile)
    }
}

// SAFETY: each call is the system allocator's, made once more when it has failed.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Reserved<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let made = unsafe { self.under.alloc(layout) };
        if made.is_null() {
            self.again(|| unsafe { self.under.alloc(layout) })
        } else {
            made
        }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let made = unsafe { self.under.alloc_zeroed(layout) };
        if made.is_null() {
            self.again(|| unsafe { self.under.alloc_zeroed(layout) })
        } else {
            made
        }
    }
    unsafe fn realloc(&self, held: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let made = unsafe { self.under.realloc(held, layout, size) };
        if made.is_null() {
            self.again(|| unsafe { self.under.realloc(held, layout, size) })
        } else {
            made
        }
    }
    unsafe fn dealloc(&self, held: *mut u8, layout: Layout) {
        unsafe { self.under.dealloc(held, layout) }
    }
}
