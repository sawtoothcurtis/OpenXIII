//! Priority of the threads that make pictures in the background (the improved menus' pictures,
//! the co-op arms): below the game's own threads, so that on a computer with few cores the game
//! keeps its frames and the pictures take the time left over.

/// Windows thread priority of the background makers (THREAD_PRIORITY_LOWEST).
#[cfg(windows)]
const LOWEST: i32 = -2;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> isize;
    fn GetThreadPriority(thread: isize) -> i32;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
}

/// Lowers the calling thread's priority (on Windows; elsewhere nothing changes).
pub fn lower_this_thread() {
    #[cfg(windows)]
    unsafe {
        SetThreadPriority(GetCurrentThread(), LOWEST);
    }
}

/// The calling thread's priority, to give a helper thread it starts (see `take`).
#[derive(Clone, Copy, Debug)]
pub struct Priority(#[allow(dead_code)] i32);

/// The calling thread's priority.
pub fn current() -> Priority {
    #[cfg(windows)]
    unsafe {
        let p = GetThreadPriority(GetCurrentThread());
        // THREAD_PRIORITY_ERROR_RETURN: keep the default.
        return Priority(if p == 0x7fff_ffff { 0 } else { p });
    }
    #[cfg(not(windows))]
    Priority(0)
}

/// Gives the calling thread priority `p` (a helper thread started by a background maker works
/// at its maker's priority; one started by the game's thread at the game's).
pub fn take(p: Priority) {
    #[cfg(windows)]
    unsafe {
        if p.0 != 0 {
            SetThreadPriority(GetCurrentThread(), p.0);
        }
    }
    #[cfg(not(windows))]
    let _ = p;
}

/// Helper threads of `par_map` working now, all callers together.
static HELPERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Logical cores this process may run on (on Windows, the cores of its affinity mask: the
/// standard library counts every core of the computer).
pub fn cores() -> usize {
    static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *CORES.get_or_init(|| {
        let all = std::thread::available_parallelism().map_or(1, |n| n.get());
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetCurrentProcess() -> isize;
                fn GetProcessAffinityMask(process: isize, mask: *mut usize, system: *mut usize) -> i32;
            }
            let (mut mask, mut system) = (0usize, 0usize);
            // SAFETY: the current process's pseudo handle and two writable words.
            if unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut mask, &mut system) } != 0 && mask != 0 {
                return all.min(mask.count_ones() as usize).max(1);
            }
        }
        all
    })
}

/// Takes up to `wanted` helper threads among the cores no other helper uses (one core is left to
/// the thread that started the work); the number taken, to be given back by `give_back`.
fn take_helpers(wanted: usize) -> usize {
    use std::sync::atomic::Ordering;
    let free = cores().saturating_sub(1);
    let mut now = HELPERS.load(Ordering::Relaxed);
    loop {
        let n = wanted.min(free.saturating_sub(now));
        if n == 0 {
            return 0;
        }
        match HELPERS.compare_exchange_weak(now, now + n, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return n,
            Err(seen) => now = seen,
        }
    }
}

fn give_back(n: usize) {
    HELPERS.fetch_sub(n, std::sync::atomic::Ordering::AcqRel);
}

/// `job(0)` to `job(n - 1)`, in that order in the result, computed by the calling thread and by
/// helper threads on the cores left free (none when every core is already used by other calls:
/// calls inside calls then share the cores instead of piling up threads). Each thread takes the
/// next index not taken yet, so the work spreads evenly whatever each job costs; the result
/// never depends on how many threads there were. The helpers work at the caller's priority.
pub fn par_map<T: Send>(n: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if n == 0 {
        return Vec::new();
    }
    let helpers = if n > 1 && !ONE_THREAD.get() { take_helpers(n - 1) } else { 0 };
    if helpers == 0 {
        return (0..n).map(job).collect();
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<T>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        if i >= n {
            break;
        }
        let out = job(i);
        *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
    };
    let priority = current();
    std::thread::scope(|s| {
        let running: Vec<_> = (0..helpers)
            .map(|_| {
                let work = &work;
                std::thread::Builder::new().spawn_scoped(s, move || {
                    // Given back as soon as there is nothing left to take (another call can then
                    // use the core), or if the job panics.
                    struct Back;
                    impl Drop for Back {
                        fn drop(&mut self) {
                            give_back(1);
                        }
                    }
                    let _back = Back;
                    take(priority);
                    work();
                })
            })
            .collect();
        // A helper that could not start leaves its share to the others.
        give_back(running.iter().filter(|r| r.is_err()).count());
        work();
        for r in running.into_iter().flatten() {
            if r.join().is_err() {
                panic!("picture helper thread");
            }
        }
    });
    slots.into_iter().map(|s| s.into_inner().unwrap_or_else(|e| e.into_inner()).expect("job not done")).collect()
}

thread_local! {
    /// Set by `one_thread`: `par_map` starts no helper on this thread.
    static ONE_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `f()` with every `par_map` it calls done by the calling thread alone (tests: the same result
/// as on any number of cores).
pub fn one_thread<R>(f: impl FnOnce() -> R) -> R {
    let before = ONE_THREAD.replace(true);
    let out = f();
    ONE_THREAD.set(before);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uneven jobs, calls inside calls: the same values in the same order as one thread alone.
    #[test]
    fn par_map_is_in_order_whatever_the_threads() {
        let job = |i: usize| -> Vec<u64> {
            let inner = par_map(i % 7 + 1, |j| (0..(i * 37 % 1000) as u64).fold(j as u64, |a, b| a.wrapping_mul(31).wrapping_add(b)));
            inner.into_iter().map(|v| v ^ i as u64).collect()
        };
        let alone = one_thread(|| par_map(300, job));
        assert_eq!(alone, (0..300).map(job).collect::<Vec<_>>());
        for _ in 0..5 {
            assert_eq!(par_map(300, job), alone);
        }
        assert!(par_map(0, job).is_empty());
        assert_eq!(par_map(1, job), vec![job(0)]);
    }

    /// A job that panics reaches the caller, and its helper is given back.
    #[test]
    fn par_map_panic_gives_helpers_back() {
        let r = std::panic::catch_unwind(|| par_map(64, |i| assert!(i != 40, "job 40")));
        assert!(r.is_err());
        assert_eq!(par_map(8, |i| i * 2), vec![0, 2, 4, 6, 8, 10, 12, 14]);
    }
}
