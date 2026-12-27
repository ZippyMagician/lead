// Copyright 2019 Octavian Oncescu
//
// Permission is hereby granted, free of charge, to any
// person obtaining a copy of this software and associated
// documentation files (the "Software"), to deal in the
// Software without restriction, including without
// limitation the rights to use, copy, modify, merge,
// publish, distribute, sublicense, and/or sell copies of
// the Software, and to permit persons to whom the Software
// is furnished to do so, subject to the following
// conditions:
//
// The above copyright notice and this permission notice
// shall be included in all copies or substantial portions
// of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
// ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
// TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
// PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
// SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
// CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
// OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
// IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
// DEALINGS IN THE SOFTWARE.

use std::alloc::{GlobalAlloc, Layout};

use libmimalloc_sys as sys;

#[inline]
pub fn init() {
    unsafe {
        // kinda relevant if you leave a cli doing a lot of things for
        // a very long time, but whatever.
        sys::mi_option_set_default(sys::mi_option_purge_delay, -1);
    }
}

pub struct MiMalloc;
// NOTE: According to docs,
// > These are meant for runtime systems that know the size
// > is small, and do not check the size – use with care!
// (in regards to `libmimalloc_sys::mi_malloc_small` and related functions). Since that is
// definitely *not* guaranteed for `lead`, and `mimalloc::MiMalloc` 3.7.3 (as of 12/24/26)
// uses branches to call both dependent on data, I manually implement the version provided by
// <https://github.com/purpleprotocol/mimalloc_rust>, which has been replaced with microsoft's
// official implementation now. See [../Cargo.toml] for more info.
//
// EDIT: Looking at <https://github.com/purpleprotocol/mimalloc_rust/issues/177>, it seems it may be
// because the `libmimalloc_sys::mi_wmalloc_small` calls don't really get inlined due to how the
// interpreter can't really know any sizes beforehand, leading to the majority of allocations having
// the conditional check each time, which really impacts performance.
unsafe impl GlobalAlloc for MiMalloc {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { sys::mi_malloc_aligned(l.size(), l.align()) as *mut u8 }
    }
    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        unsafe { sys::mi_zalloc_aligned(l.size(), l.align()) as *mut u8 }
    }
    #[inline]
    unsafe fn dealloc(&self, p: *mut u8, _l: Layout) {
        unsafe { sys::mi_free(p as *mut _) }
    }
    #[inline]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        unsafe { sys::mi_realloc_aligned(p as *mut _, n, l.align()) as *mut u8 }
    }
}
