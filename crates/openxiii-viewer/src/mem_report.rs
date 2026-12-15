//! "memory:" log lines: the process's memory, the heap by family (openxiii_package::mem_census)
//! and the graphics card's textures and buffers, at each loading stage and every few seconds of
//! play, so that a player's log tells where memory goes. On Android also the system's available
//! memory and the system's requests to trim memory (onTrimMemory).

use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use openxiii_package::mem_census;

const MB: f64 = 1024.0 * 1024.0;

/// Graphics memory wgpu counts (bytes of textures and of buffers), when it counts it.
#[derive(Clone, Copy, Default)]
pub struct Gpu {
    pub textures: i64,
    pub buffers: i64,
    /// How many textures, buffers and bind groups the device holds.
    pub counts: [i64; 3],
}

/// The process's memory (bytes): resident now and at most so far, private (Windows) or
/// proportional (Linux, Android).
#[derive(Default)]
struct Process {
    resident: u64,
    peak: u64,
    own: u64,
    own_name: &'static str,
}

#[cfg(windows)]
fn process() -> Process {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged_pool: usize,
        quota_paged_pool: usize,
        quota_peak_non_paged_pool: usize,
        quota_non_paged_pool: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn K32GetProcessMemoryInfo(process: *mut core::ffi::c_void, counters: *mut Counters, cb: u32) -> i32;
    }
    let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
    // SAFETY: a counters structure of the size given, for this process.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0;
    if !ok {
        return Process::default();
    }
    Process { resident: c.working_set as u64, peak: c.peak_working_set as u64, own: c.private_usage as u64, own_name: "private" }
}

/// "Key:   1234 kB" lines of a /proc file, in bytes.
#[cfg(not(windows))]
fn proc_kb(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()).map(|k| k * 1024)
}

#[cfg(not(windows))]
fn process() -> Process {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    Process { resident: proc_kb(&status, "VmRSS").unwrap_or(0), peak: proc_kb(&status, "VmHWM").unwrap_or(0), own: proc_kb(&rollup, "Pss").unwrap_or(0), own_name: "pss" }
}

/// The heap's total as the allocator sees it, when the census does not count small allocations.
#[cfg(target_os = "android")]
fn heap_total() -> Option<u64> {
    #[repr(C)]
    struct MallInfo {
        arena: usize,
        ordblks: usize,
        smblks: usize,
        hblks: usize,
        hblkhd: usize,
        usmblks: usize,
        fsmblks: usize,
        uordblks: usize,
        fordblks: usize,
        keepcost: usize,
    }
    extern "C" {
        fn mallinfo() -> MallInfo;
    }
    // SAFETY: bionic's mallinfo takes nothing and returns the structure above (size_t fields).
    Some(unsafe { mallinfo() }.uordblks as u64)
}

#[cfg(not(target_os = "android"))]
fn heap_total() -> Option<u64> {
    None
}

/// The system's memory still available (Linux, Android), bytes.
fn available() -> Option<u64> {
    #[cfg(not(windows))]
    {
        proc_kb(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemAvailable")
    }
    #[cfg(windows)]
    {
        None
    }
}

/// The rest of the system's memory and how likely the system is to end this process (Linux,
/// Android): ", total .. MB, free .. MB, cached .. MB, swap free .. MB, oom_score_adj N (score N)".
fn system_text() -> String {
    #[cfg(not(windows))]
    {
        let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let mut s = String::new();
        for (key, name) in [("MemTotal", "total"), ("MemFree", "free"), ("Cached", "cached"), ("SwapFree", "swap free")] {
            if let Some(b) = proc_kb(&info, key) {
                s += &format!(", {name} {:.0} MB", b as f64 / MB);
            }
        }
        let read = |f: &str| std::fs::read_to_string(format!("/proc/self/{f}")).map(|t| t.trim().to_string()).unwrap_or_else(|_| "?".to_string());
        s + &format!(", oom_score_adj {} (score {})", read("oom_score_adj"), read("oom_score"))
    }
    #[cfg(windows)]
    String::new()
}

/// The last onTrimMemory level (Android), and how many came.
static TRIM_LEVEL: AtomicI32 = AtomicI32::new(0);
static TRIMS: AtomicU32 = AtomicU32::new(0);
static TRIMS_LOGGED: AtomicU32 = AtomicU32::new(0);

/// Android: the activity's onTrimMemory(level).
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_org_openxiii_NativeInput_trimMemory(_env: *mut core::ffi::c_void, _cls: *mut core::ffi::c_void, level: i32) {
    TRIM_LEVEL.store(level, Relaxed);
    TRIMS.fetch_add(1, Relaxed);
}

/// The whole line for `stage`.
pub fn line(stage: &str, gpu: Option<Gpu>) -> String {
    let p = process();
    let mb = |b: u64| b as f64 / MB;
    let mut s = format!("memory: {stage}: resident {:.0} MB (peak {:.0}), {} {:.0} MB", mb(p.resident), mb(p.peak), p.own_name, mb(p.own));
    if let Some(a) = available() {
        s += &format!(", system available {:.0} MB", mb(a));
    }
    s += &system_text();
    if let Some(c) = mem_census::snapshot() {
        let big: i64 = c.big.iter().sum();
        let small = if c.small >= 0 { Some(c.small as u64) } else { heap_total().map(|t| t.saturating_sub((big + c.headers).max(0) as u64)) };
        s += &format!("; heap {:.0} MB", (big + c.headers) as f64 / MB + small.map_or(0.0, mb));
        if let Some(x) = small {
            s += &format!(" (small {:.0}", mb(x));
        } else {
            s += " (small ?";
        }
        for (name, v) in mem_census::NAMES.iter().zip(c.big.iter()) {
            if *v >= 512 * 1024 {
                s += &format!(", {name} {:.0}", *v as f64 / MB);
            }
        }
        s += ")";
    }
    if let Some(g) = gpu {
        s += &format!("; gpu textures {:.0} MB, buffers {:.0} MB ({} textures, {} buffers, {} bind groups)", g.textures as f64 / MB, g.buffers as f64 / MB, g.counts[0], g.counts[1], g.counts[2]);
    }
    s
}

/// Logs the line for `stage`.
pub fn note(stage: &str, gpu: Option<Gpu>) {
    crate::renderer::diag(&line(stage, gpu));
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// The line for `stage` unless one was written less than `gap` ago (a wait or a run of long
/// frames: at most one line a second).
pub fn at_most_every(gap: Duration, stage: &str, gpu: impl FnOnce() -> Option<Gpu>) {
    let due = LAST.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= gap);
    if due {
        note(stage, gpu());
    }
}

/// Every frame: a line every few seconds of play (`playing`), and one at each onTrimMemory.
pub fn tick(playing: bool, gpu: impl FnOnce() -> Option<Gpu>) {
    let trims = TRIMS.load(Relaxed);
    if trims != TRIMS_LOGGED.swap(trims, Relaxed) {
        note(&format!("system asked to trim memory (level {})", TRIM_LEVEL.load(Relaxed)), gpu());
        return;
    }
    if !playing {
        return;
    }
    let due = LAST.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
    if due {
        note("playing", gpu());
    }
}

pub fn gpu_buffer(label: &str, size: u64) {
    let _ = (label, size);
}
