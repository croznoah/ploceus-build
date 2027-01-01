//! Large tables in large pages, on Linux: a solve makes gigabytes of them anew round by round, and the system
//! handed each out and cleared it four kilobytes at a time. In pages of two megabytes, where it has them, three joints
//! took 9, 7 and 2% less time with 5, 12 and 16% more memory. It changes nothing in what is worked out.

use std::alloc::{GlobalAlloc, Layout, System};

/// From this size on.
const LARGE: usize = 4 << 20;
const PAGE: usize = 2 << 20;

struct Pages;

#[global_allocator]
static PAGES: Pages = Pages;

unsafe extern "C" {
    fn madvise(at: *mut std::ffi::c_void, len: usize, what: std::ffi::c_int) -> std::ffi::c_int;
}

/// Asks for large pages for what lies whole in this. (Refused, it stays as it was.)
#[inline]
fn large(at: *mut u8, size: usize) -> *mut u8 {
    if size >= LARGE && !at.is_null() {
        let from = (at as usize).next_multiple_of(PAGE);
        let to = (at as usize + size) / PAGE * PAGE;
        if from < to {
            const HUGEPAGE: std::ffi::c_int = 14;
            // Safety: all of it was just handed out, and the advice changes nothing that is in it.
            unsafe { madvise(at.wrapping_add(from - at as usize).cast(), to - from, HUGEPAGE) };
        }
    }
    at
}

// Safety: all of it is the system's own.
unsafe impl GlobalAlloc for Pages {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        large(unsafe { System.alloc(l) }, l.size())
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        large(unsafe { System.alloc_zeroed(l) }, l.size())
    }
    unsafe fn dealloc(&self, at: *mut u8, l: Layout) {
        unsafe { System.dealloc(at, l) }
    }
    unsafe fn realloc(&self, at: *mut u8, l: Layout, size: usize) -> *mut u8 {
        large(unsafe { System.realloc(at, l, size) }, size)
    }
}
