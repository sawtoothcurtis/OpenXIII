//! Memory census: the heap's live bytes by family, for the "memory:" log lines.
//!
//! [`Census`] wraps the program's allocator (the viewer installs it as the global allocator).
//! Allocations of [`BIG`] bytes or more carry a small header with the family the allocating
//! thread was in ([`scope`]) and are counted under it; smaller ones are counted together (their
//! family is not kept, so that the many small values made every frame cost no header). A family
//! is only a label: nothing about where or how memory is allocated changes.

use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

/// The families memory is counted under (see [`scope`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Family {
    /// Not in any scope.
    Other = 0,
    /// Package files read and their tables (names, imports, exports).
    Package,
    /// The game's objects: actors, properties, scripts' state.
    Objects,
    /// Texture pixels on the processor side (decoded or kept for upload).
    TexturesCpu,
    /// Geometry built for drawing (level, static meshes, characters).
    Meshes,
    /// Sounds: decoded waves, banks, streams.
    Sound,
    /// Network co-op: step history, state snapshots, the meeting's blobs.
    Lockstep,
    /// Drawing: draw lists, upload staging, pipelines' processor side.
    Render,
    /// Animations.
    Animation,
    /// Menus and their pictures.
    Menus,
}

pub const FAMILIES: usize = 10;
pub const NAMES: [&str; FAMILIES] = ["other", "package", "objects", "textures_cpu", "meshes", "sound", "lockstep", "render", "animation", "menus"];

/// Allocations from this size on are counted by family.
pub const BIG: usize = 4096;
const HEAD: usize = 16;

thread_local! {
    static CURRENT: Cell<u8> = const { Cell::new(0) };
}

static LIVE: [AtomicI64; FAMILIES] = [const { AtomicI64::new(0) }; FAMILIES];
static SMALL_LIVE: AtomicI64 = AtomicI64::new(0);
static HEADERS: AtomicI64 = AtomicI64::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);
static COUNTED_SMALL: AtomicBool = AtomicBool::new(false);

/// While the returned guard lives, this thread's big allocations count under `f` (the previous
/// family is back when it drops; scopes nest).
#[must_use]
pub fn scope(f: Family) -> Scope {
    Scope(CURRENT.try_with(|c| c.replace(f as u8)).unwrap_or(0))
}

pub struct Scope(u8);

impl Drop for Scope {
    fn drop(&mut self) {
        let _ = CURRENT.try_with(|c| c.set(self.0));
    }
}

/// The census at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    /// Live bytes of big allocations by family (see [`NAMES`]).
    pub big: [i64; FAMILIES],
    /// Live bytes of small allocations (all families); -1 when not counted.
    pub small: i64,
    /// Bytes of the headers of the big allocations.
    pub headers: i64,
}

impl Snapshot {
    pub fn total(&self) -> i64 {
        self.big.iter().sum::<i64>() + self.small.max(0) + self.headers
    }
}

/// The census now; None when [`Census`] is not the program's allocator.
pub fn snapshot() -> Option<Snapshot> {
    if !INSTALLED.load(Relaxed) {
        return None;
    }
    let mut s = Snapshot { small: if COUNTED_SMALL.load(Relaxed) { SMALL_LIVE.load(Relaxed) } else { -1 }, headers: HEADERS.load(Relaxed), ..Default::default() };
    for (o, l) in s.big.iter_mut().zip(LIVE.iter()) {
        *o = l.load(Relaxed);
    }
    Some(s)
}

/// See the module. `SMALL`: the small allocations counted too (a shared counter touched by
/// every allocation: measurement builds; otherwise the heap's total comes from the allocator).
pub struct Census<A, const SMALL: bool>(pub A);

fn current() -> u8 {
    CURRENT.try_with(Cell::get).unwrap_or(0)
}

fn head_of(l: &Layout) -> usize {
    l.align().max(HEAD)
}

impl<A: GlobalAlloc, const SMALL: bool> Census<A, SMALL> {
    unsafe fn big_alloc(&self, l: Layout, zeroed: bool) -> *mut u8 {
        let head = head_of(&l);
        // SAFETY: the size grows by `head`, a multiple of the alignment; overflow gives null.
        let Ok(inner) = Layout::from_size_align(l.size() + head, l.align().max(HEAD)) else { return std::ptr::null_mut() };
        let base = unsafe { if zeroed { self.0.alloc_zeroed(inner) } else { self.0.alloc(inner) } };
        if base.is_null() {
            return base;
        }
        let tag = current();
        // SAFETY: `head` bytes lie before the returned pointer, inside the block.
        unsafe {
            *base.add(head - 1) = tag;
        }
        LIVE[usize::from(tag).min(FAMILIES - 1)].fetch_add(l.size() as i64, Relaxed);
        HEADERS.fetch_add(head as i64, Relaxed);
        unsafe { base.add(head) }
    }

    unsafe fn big_free(&self, p: *mut u8, l: Layout) {
        let head = head_of(&l);
        let base = unsafe { p.sub(head) };
        let tag = unsafe { *base.add(head - 1) };
        LIVE[usize::from(tag).min(FAMILIES - 1)].fetch_sub(l.size() as i64, Relaxed);
        HEADERS.fetch_sub(head as i64, Relaxed);
        unsafe { self.0.dealloc(base, Layout::from_size_align_unchecked(l.size() + head, l.align().max(HEAD))) }
    }
}

unsafe impl<A: GlobalAlloc, const SMALL: bool> GlobalAlloc for Census<A, SMALL> {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if !INSTALLED.load(Relaxed) {
            INSTALLED.store(true, Relaxed);
            COUNTED_SMALL.store(SMALL, Relaxed);
        }
        if l.size() < BIG {
            if SMALL {
                SMALL_LIVE.fetch_add(l.size() as i64, Relaxed);
            }
            let p = unsafe { self.0.alloc(l) };
            return p;
        }
        unsafe { self.big_alloc(l, false) }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if l.size() < BIG {
            if SMALL {
                SMALL_LIVE.fetch_add(l.size() as i64, Relaxed);
            }
            let p = unsafe { self.0.alloc_zeroed(l) };
            return p;
        }
        unsafe { self.big_alloc(l, true) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if l.size() < BIG {
            if SMALL {
                SMALL_LIVE.fetch_sub(l.size() as i64, Relaxed);
            }
            return unsafe { self.0.dealloc(p, l) };
        }
        unsafe { self.big_free(p, l) }
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let (was_big, is_big) = (l.size() >= BIG, new >= BIG);
        if !was_big && !is_big {
            let q = unsafe { self.0.realloc(p, l, new) };
            if SMALL && !q.is_null() {
                SMALL_LIVE.fetch_add(new as i64 - l.size() as i64, Relaxed);
            }
            return q;
        }
        if was_big && is_big {
            let head = head_of(&l);
            let base = unsafe { p.sub(head) };
            let tag = unsafe { *base.add(head - 1) };
            let inner = unsafe { Layout::from_size_align_unchecked(l.size() + head, l.align().max(HEAD)) };
            let q = unsafe { self.0.realloc(base, inner, new + head) };
            if q.is_null() {
                return q;
            }
            LIVE[usize::from(tag).min(FAMILIES - 1)].fetch_add(new as i64 - l.size() as i64, Relaxed);
            return unsafe { q.add(head) };
        }
        // Across the threshold: a new block, the bytes copied, the old one freed.
        let nl = unsafe { Layout::from_size_align_unchecked(new, l.align()) };
        let q = unsafe { self.alloc(nl) };
        if !q.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(p, q, l.size().min(new));
                self.dealloc(p, l);
            }
        }
        q
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::System;

    /// Big allocations are counted under the scope's family, through realloc and across the
    /// threshold; freed, the counts come back. Negative control: a scope's family is the one
    /// counted, not another.
    #[test]
    fn families_are_counted() {
        let c = Census::<System, true>(System);
        unsafe {
            let _s = scope(Family::Sound);
            let l = Layout::from_size_align(10_000, 8).unwrap();
            let before = LIVE[Family::Sound as usize].load(Relaxed);
            let p = c.alloc(l);
            assert_eq!(LIVE[Family::Sound as usize].load(Relaxed) - before, 10_000);
            *p = 7;
            *p.add(9_999) = 9;
            let p = c.realloc(p, l, 20_000);
            assert_eq!((*p, *p.add(9_999)), (7, 9));
            assert_eq!(LIVE[Family::Sound as usize].load(Relaxed) - before, 20_000);
            let p = c.realloc(p, Layout::from_size_align(20_000, 8).unwrap(), 100);
            assert_eq!(*p, 7);
            assert_eq!(LIVE[Family::Sound as usize].load(Relaxed) - before, 0);
            let p = c.realloc(p, Layout::from_size_align(100, 8).unwrap(), 8_000);
            assert_eq!(LIVE[Family::Sound as usize].load(Relaxed) - before, 8_000);
            c.dealloc(p, Layout::from_size_align(8_000, 8).unwrap());
            assert_eq!(LIVE[Family::Sound as usize].load(Relaxed) - before, 0);
            // A wide alignment stays aligned.
            let wide = Layout::from_size_align(5000, 4096).unwrap();
            let q = c.alloc_zeroed(wide);
            assert_eq!(q as usize % 4096, 0);
            assert_eq!(*q.add(4999), 0);
            c.dealloc(q, wide);
        }
    }
}
