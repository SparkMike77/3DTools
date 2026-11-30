//! The engine's memory allowance, so one heavy task cannot take the whole machine.
//!
//! * A step that knows it is about to need a lot asks `need(nbytes, what)` first. If the process's
//!   current use plus that would pass the allowance (8 GB unless set otherwise), the command
//!   fails with "NEEDS_MEMORY <total bytes> <what>" before anything is allocated; the editor asks
//!   whether to go on and, if so, sends the command again with that much approved ("_memory_ok").
//! * `install()` puts the process in a Windows job object with a hard limit above the allowance,
//!   so a step whose estimate was wrong fails (the allocation fails and the engine stops; the app
//!   restarts it) instead of pushing the machine into swap. Approving more raises the limit too.
//!
//! THREEDTOOLS_MEMORY_ASK_GB sets the allowance (default 8).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub const GB: u64 = 1 << 30;
const MARGIN: u64 = 2 * GB; // the hard limit sits this far above what was allowed: estimates are rough

static ALLOWED: AtomicU64 = AtomicU64::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn ask_above() -> u64 {
    let gb: f64 = std::env::var("THREEDTOOLS_MEMORY_ASK_GB").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(8.0);
    (gb * GB as f64) as u64
}

/// What the engine may use, in bytes, before a step has to ask.
pub fn allowed() -> u64 {
    match ALLOWED.load(Ordering::Relaxed) {
        0 => ask_above(),
        a => a,
    }
}

/// The hard limit now in force (None when there is none).
pub fn limit() -> Option<u64> {
    INSTALLED.load(Ordering::Relaxed).then(|| allowed() + MARGIN)
}

/// Call before allocating about `nbytes` for `what`: Err("NEEDS_MEMORY total what") when that
/// would take the engine past what is allowed.
pub fn need(nbytes: f64, what: &str) -> Result<(), String> {
    let total = used() as f64 + nbytes;
    if total > allowed() as f64 {
        return Err(format!("NEEDS_MEMORY {} {what}", total as u64));
    }
    Ok(())
}

/// Run `f` with `total` bytes approved (None: the usual allowance).
pub fn approved<T>(total: Option<u64>, f: impl FnOnce() -> T) -> T {
    let before = allowed();
    let now = ask_above().max(total.unwrap_or(0));
    ALLOWED.store(now, Ordering::Relaxed);
    sys::set_limit(now + MARGIN);
    let out = f();
    ALLOWED.store(before, Ordering::Relaxed);
    sys::set_limit(before + MARGIN);
    out
}

/// Bytes this process has committed (Windows), or 0 where that is not known.
pub fn used() -> u64 {
    sys::used()
}

/// Put this process under the hard limit (Windows; elsewhere nothing happens). True if done.
pub fn install() -> bool {
    if INSTALLED.load(Ordering::Relaxed) {
        return true;
    }
    if sys::install(allowed() + MARGIN) {
        INSTALLED.store(true, Ordering::Relaxed);
    }
    INSTALLED.load(Ordering::Relaxed)
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static JOB: AtomicUsize = AtomicUsize::new(0);

    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Extended {
        basic: Basic,
        io_info: [u64; 6],
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> *mut c_void;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn SetInformationJobObject(job: *mut c_void, class: i32, info: *mut c_void, size: u32) -> i32;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, size: u32) -> i32;
    }

    pub fn used() -> u64 {
        let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
        // SAFETY: a plain query about this process into a struct of the size given
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        if ok != 0 { c.private_usage as u64 } else { 0 }
    }

    pub fn set_limit(nbytes: u64) {
        let job = JOB.load(Ordering::Relaxed);
        if job == 0 {
            return;
        }
        let mut info = Extended::default();
        info.basic.limit_flags = 0x100; // JOB_OBJECT_LIMIT_PROCESS_MEMORY
        info.process_memory_limit = nbytes as usize;
        // SAFETY: the job handle is ours and the struct is JOBOBJECT_EXTENDED_LIMIT_INFORMATION (class 9)
        unsafe {
            SetInformationJobObject(job as *mut c_void, 9, &mut info as *mut Extended as *mut c_void, std::mem::size_of::<Extended>() as u32);
        }
    }

    pub fn install(nbytes: u64) -> bool {
        // SAFETY: creating an unnamed job object and putting this process in it
        let job = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
        if job.is_null() || unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } == 0 {
            return false;
        }
        JOB.store(job as usize, Ordering::Relaxed);
        set_limit(nbytes);
        true
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn used() -> u64 {
        0
    }
    pub fn set_limit(_: u64) {}
    pub fn install(_: u64) -> bool {
        false
    }
}
