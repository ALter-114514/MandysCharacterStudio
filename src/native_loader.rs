//! C++ bridge for the GTA VI model/outfit residency cache and persistent outfit retry worker.

use std::ffi::{c_char, CStr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HoldResult {
    pub code: i32,
    pub requested_new: u32,
    pub held_for_model: u32,
    pub loaded_for_model: u32,
    pub outfits_seen: u32,
}

static CONFIGURED: AtomicBool = AtomicBool::new(false);
static AVAILABLE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn ml_native_set_log(callback: Option<extern "C" fn(*const c_char)>);
    fn ml_native_configure(base: usize, dress: usize, outfit_record: usize);
    fn ml_native_shutdown();
    fn ml_native_configured() -> i32;
    fn ml_native_hold_all_outfits(model_key: u64) -> HoldResult;
    fn ml_native_hold_look(model_key: u64, look16: *const u8) -> HoldResult;
    fn ml_native_hold_preferred(model_key: u64) -> HoldResult;
    fn ml_native_look_loaded(model_key: u64, look16: *const u8) -> i32;
    fn ml_native_model_counts(model_key: u64, held: *mut u32, loaded: *mut u32);
    fn ml_native_retry_submit(
        look16: *const u8,
        source_look: usize,
        ped: u64,
        kind: u32,
        model_generation: u64,
        outfit_generation: u64,
    ) -> i32;
    fn ml_native_retry_cancel(model_generation: u64, outfit_generation: u64, cancel_all: i32);
    fn ml_native_retry_poll(
        model_generation: u64,
        outfit_generation: u64,
        expected_ped: usize,
        accepted_look: *mut usize,
        accepted_model_generation: *mut u64,
        accepted_outfit_generation: *mut u64,
        attempts_out: *mut u32,
    ) -> i32;
    fn ml_native_retry_pending() -> i32;
    fn ml_native_retry_source_look() -> usize;
    fn ml_native_retry_kind() -> u32;
    fn ml_native_retry_cancel_source(source_look: usize) -> i32;
}

extern "C" fn native_log(message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: C++ supplies a NUL-terminated fixed message buffer only for the duration of this
    // callback; copy it into the Rust logger before returning.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    crate::log(&text);
}

pub(crate) fn configure(base: usize, dress: usize, outfit_record: usize) {
    if CONFIGURED.swap(true, Relaxed) {
        return;
    }
    // SAFETY: called once while the game image and its verified direct-call addresses are live.
    unsafe {
        ml_native_set_log(Some(native_log));
        ml_native_configure(base, dress, outfit_record);
        AVAILABLE.store(ml_native_configured() != 0, Relaxed);
    }
}

pub(crate) fn shutdown() {
    if !CONFIGURED.swap(false, Relaxed) {
        return;
    }
    AVAILABLE.store(false, Relaxed);
    // SAFETY: VISE plugin shutdown runs after the game worker is stopped.
    unsafe { ml_native_shutdown() };
}

pub(crate) fn available() -> bool {
    CONFIGURED.load(Relaxed) && AVAILABLE.load(Relaxed)
}

pub(crate) fn hold_all_outfits(model_key: u64) -> HoldResult {
    // SAFETY: the C++ cache only reads the verified game build addresses and copies the result.
    unsafe { ml_native_hold_all_outfits(model_key) }
}

pub(crate) fn hold_look(model_key: u64, look16: &[u8; 16]) -> HoldResult {
    // SAFETY: `look16` is a live 16-byte record; C++ consumes it synchronously.
    unsafe { ml_native_hold_look(model_key, look16.as_ptr()) }
}

pub(crate) fn hold_preferred(model_key: u64) -> HoldResult {
    // SAFETY: the C++ cache only reads the verified game build addresses.
    unsafe { ml_native_hold_preferred(model_key) }
}

pub(crate) fn look_loaded(model_key: u64, look16: &[u8; 16]) -> Option<bool> {
    // SAFETY: `look16` is a live 16-byte record consumed synchronously.
    match unsafe { ml_native_look_loaded(model_key, look16.as_ptr()) } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn model_counts(model_key: u64) -> (u32, u32) {
    let mut held = 0;
    let mut loaded = 0;
    // SAFETY: both output pointers refer to our stack variables.
    unsafe { ml_native_model_counts(model_key, &mut held, &mut loaded) };
    (held, loaded)
}

pub(crate) fn submit_retry(
    look: usize,
    ped: u64,
    kind: u32,
    model_generation: u64,
    outfit_generation: u64,
) -> bool {
    if look < 0x1_0000 {
        return false;
    }
    // SAFETY: `look` is an owned 16-byte composed look and C++ copies it before returning.
    unsafe {
        ml_native_retry_submit(
            look as *const u8,
            look,
            ped,
            kind,
            model_generation,
            outfit_generation,
        ) != 0
    }
}

pub(crate) fn cancel_retry(model_generation: u64, outfit_generation: u64, all: bool) {
    // SAFETY: the worker only mutates its process-local fixed job structure.
    unsafe { ml_native_retry_cancel(model_generation, outfit_generation, i32::from(all)) };
}

pub(crate) fn cancel_all_retries() {
    cancel_retry(0, 0, true);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RetryPoll {
    Idle,
    Pending { attempts: u32 },
    Accepted { look: usize },
    Expired { attempts: u32 },
    Superseded,
}

pub(crate) fn poll_retry(
    model_generation: u64,
    outfit_generation: u64,
    expected_ped: usize,
) -> RetryPoll {
    let mut accepted_look = 0usize;
    let mut accepted_model_generation = 0u64;
    let mut accepted_outfit_generation = 0u64;
    let mut attempts = 0u32;
    // SAFETY: every output pointer refers to a local stack variable.
    let state = unsafe {
        ml_native_retry_poll(
            model_generation,
            outfit_generation,
            expected_ped,
            &mut accepted_look,
            &mut accepted_model_generation,
            &mut accepted_outfit_generation,
            &mut attempts,
        )
    };
    match state {
        1 => RetryPoll::Pending { attempts },
        2 => RetryPoll::Accepted {
            look: accepted_look,
        },
        3 => RetryPoll::Expired { attempts },
        4 => RetryPoll::Superseded,
        _ => RetryPoll::Idle,
    }
}

pub(crate) fn retry_pending() -> bool {
    // SAFETY: process-local state read.
    unsafe { ml_native_retry_pending() != 0 }
}

pub(crate) fn retry_source_look() -> usize {
    // SAFETY: process-local state read; zero means no active worker job.
    unsafe { ml_native_retry_source_look() }
}

pub(crate) fn retry_kind() -> u32 {
    // SAFETY: the kind is copied from the last fixed-size worker job.
    unsafe { ml_native_retry_kind() }
}

pub(crate) fn cancel_retry_source(source_look: usize) {
    if source_look >= 0x1_0000 {
        // SAFETY: only cancels when the worker's copied source address matches.
        unsafe {
            ml_native_retry_cancel_source(source_look);
        }
    }
}
