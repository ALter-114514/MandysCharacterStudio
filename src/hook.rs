//! Small hooks in the game's code, ported from Darner's `darner_loader::callhook` (GPL-3.0-or-later,
//! by TrustNo1 and Darner's contributors): a `call rel32` redirected to a thunk, or a function
//! entry turned into a jump to one. The thunk saves every volatile register, the flags and
//! xmm0-5, calls a routine of ours with a pointer to the saved general registers ([`Regs`]),
//! restores everything, runs the bytes it replaced and jumps on to the original code.
//!
//! The difference from Darner: Darner writes the game's code before any game thread runs; a
//! DLL comes in while the game runs. So every write here is made with all other threads of the
//! process suspended and none of them inside the bytes being changed ([`write_live`]).

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_NO_MORE_FILES, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    FlushInstructionCache, GetThreadContext, CONTEXT, CONTEXT_CONTROL_AMD64,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::Memory::{
    VirtualAlloc, VirtualProtect, VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_FREE,
    MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// The general registers as the thunk saved them, lowest address first; `ret` is the return
/// address on the stack.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Regs {
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rax: u64,
    pub flags: u64,
    pub ret: u64,
}

/// Called before the hooked code, with the saved registers.
pub type Before = unsafe extern "C" fn(*mut Regs);

/// Whether `code` (5 bytes at address `site`) is `call target`.
pub fn is_call_to(code: &[u8], site: usize, target: usize) -> bool {
    code.len() >= 5
        && code[0] == 0xE8
        && (site as i64 + 5 + i64::from(i32::from_le_bytes([code[1], code[2], code[3], code[4]])))
            as usize
            == target
}

/// The thunk: saves, calls `before`, restores, runs `replaced`, jumps to `resume`.
fn before_thunk(before: usize, replaced: &[u8], resume: usize) -> Vec<u8> {
    let mut c = vec![
        0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
    ];
    c.extend([0x48, 0x81, 0xEC, 0x88, 0, 0, 0]); // sub rsp, 0x88
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x7F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu [rsp+..], xmmN
    }
    c.extend([0x48, 0x8D, 0x8C, 0x24, 0x88, 0, 0, 0]); // lea rcx, [rsp+0x88]: the saved registers
    c.extend([0x48, 0xB8]);
    c.extend((before as u64).to_le_bytes()); // mov rax, before
    c.extend([0xFF, 0xD0]); // call rax
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x6F, 0x44 | x << 3, 0x24, 0x20 + 0x10 * x]); // movdqu xmmN, [rsp+..]
    }
    c.extend([0x48, 0x81, 0xC4, 0x88, 0, 0, 0]); // add rsp, 0x88
    c.extend([
        0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D,
    ]);
    c.extend(replaced);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// A fresh 64 KiB allocation within rel32 reach of `near_to`, read-write.
fn alloc_near(near_to: usize) -> Result<*mut u8, String> {
    const GRANULE: usize = 0x1_0000;
    const REACH: usize = 0x7000_0000;
    let low = near_to.saturating_sub(REACH).max(0x1_0000);
    let high = near_to.saturating_add(REACH);
    // Downward from the target first, then upward.
    for upward in [false, true] {
        let mut at = (near_to & !(GRANULE - 1)).wrapping_sub(if upward { 0 } else { GRANULE });
        loop {
            if (!upward && at < low) || (upward && at > high) {
                break;
            }
            let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: a query of our own address space.
            if unsafe {
                VirtualQuery(
                    at as *const c_void,
                    &mut info,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            } == 0
            {
                break;
            }
            if info.State == MEM_FREE {
                let start = (info.BaseAddress as usize + GRANULE - 1) & !(GRANULE - 1);
                let end = info.BaseAddress as usize + info.RegionSize;
                let try_at = if upward {
                    start
                } else {
                    (end - GRANULE) & !(GRANULE - 1)
                };
                if try_at >= start && try_at + GRANULE <= end {
                    // SAFETY: an allocation at a free address of our process.
                    let p = unsafe {
                        VirtualAlloc(
                            try_at as *const c_void,
                            GRANULE,
                            MEM_RESERVE | MEM_COMMIT,
                            PAGE_READWRITE,
                        )
                    };
                    if !p.is_null() {
                        return Ok(p.cast());
                    }
                }
            }
            at = if upward {
                info.BaseAddress as usize + info.RegionSize
            } else {
                let start = if info.State == MEM_FREE || info.AllocationBase.is_null() {
                    info.BaseAddress as usize
                } else {
                    info.AllocationBase as usize
                };
                if start < low + GRANULE {
                    break;
                }
                (start - GRANULE) & !(GRANULE - 1)
            };
        }
    }
    Err(format!("no free memory within reach of {near_to:#x}"))
}

/// Our code on a fresh page near `near_to`, made executable.
fn place(near_to: usize, code: &[u8]) -> Result<usize, String> {
    let page = alloc_near(near_to)?;
    // SAFETY: a fresh writable allocation of ours, 64 KiB.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len()) };
    let mut old = 0;
    // SAFETY: our page.
    if unsafe { VirtualProtect(page as _, 4096, PAGE_EXECUTE_READ, &mut old) } == 0 {
        return Err("VirtualProtect(thunk) failed".into());
    }
    Ok(page as usize)
}

fn rel32(from_end: usize, to: usize) -> Result<[u8; 4], String> {
    i32::try_from(to as i64 - from_end as i64)
        .map(i32::to_le_bytes)
        .map_err(|_| "thunk out of rel32 reach".to_string())
}

/// A change to the game's code: `new` over `expected` at `at`.
pub struct Patch {
    pub at: usize,
    pub expected: Vec<u8>,
    pub new: Vec<u8>,
    pub what: &'static str,
}

/// The patch that redirects the `call target` at `site` to a thunk running `before`. With
/// `skippable`, `before` may leave the call out: it sets `Regs::rax` to 0 for the call to be made,
/// or to the value the caller is to see in its place.
pub fn redirect_call(
    site: usize,
    target: usize,
    before: Before,
    skippable: bool,
    what: &'static str,
) -> Result<Patch, String> {
    let mut found = [0u8; 5];
    if !crate::mem::bytes(site, &mut found) || !is_call_to(&found, site, target) {
        return Err(format!(
            "{what}: bytes at {site:#x} are {found:02x?}, not a call to {target:#x}"
        ));
    }
    let mut code = before_thunk(before as usize, &[], target);
    if skippable {
        let at = code.len() - 14;
        code.splice(at..at, [0x48, 0x85, 0xC0, 0x74, 0x01, 0xC3]); // test rax, rax; jz +1; ret
    }
    let thunk = place(site, &code)?;
    let mut call = vec![0xE8];
    call.extend(rel32(site + 5, thunk)?);
    Ok(Patch {
        at: site,
        expected: found.to_vec(),
        new: call,
        what,
    })
}

/// The patch that turns the entry `entry`, whose first bytes must be `prologue` (whole,
/// position-independent instructions, at least 5 bytes), into a jump to a thunk running `before`.
pub fn hook_entry(
    entry: usize,
    prologue: &[u8],
    before: Before,
    what: &'static str,
) -> Result<Patch, String> {
    let mut found = vec![0u8; prologue.len()];
    if !crate::mem::bytes(entry, &mut found) || found != prologue {
        return Err(format!(
            "{what}: bytes at {entry:#x} are {found:02x?}, expected {prologue:02x?}"
        ));
    }
    let thunk = place(
        entry,
        &before_thunk(before as usize, prologue, entry + prologue.len()),
    )?;
    let mut jump = vec![0xE9];
    jump.extend(rel32(entry + 5, thunk)?);
    jump.resize(prologue.len(), 0x90);
    Ok(Patch {
        at: entry,
        expected: prologue.to_vec(),
        new: jump,
        what,
    })
}

#[repr(C, align(16))]
struct AlignedContext(CONTEXT);

fn validate_patch_group(patches: &[Patch]) -> Result<(), String> {
    for (index, patch) in patches.iter().enumerate() {
        if patch.expected.is_empty() || patch.expected.len() != patch.new.len() {
            return Err(format!(
                "{}: patch has invalid expected/new lengths",
                patch.what
            ));
        }
        let end = patch
            .at
            .checked_add(patch.new.len())
            .ok_or_else(|| format!("{}: patch address overflows", patch.what))?;
        for other in &patches[..index] {
            let other_end = other
                .at
                .checked_add(other.new.len())
                .ok_or_else(|| format!("{}: patch address overflows", other.what))?;
            if patch.at < other_end && other.at < end {
                return Err(format!(
                    "{}: patch overlaps another patch at {:#x}",
                    patch.what, other.at
                ));
            }
        }
    }
    Ok(())
}

/// Writes a complete patch group with all other process threads suspended, and only when every
/// observed thread has a readable context outside the bytes being changed. Any incomplete
/// snapshot or failed suspend/context read aborts the attempt; it is never treated as an empty or
/// safe thread set. No error string or temporary allocation is created while threads are stopped.
pub fn write_live(patches: &[Patch]) -> Result<(), String> {
    validate_patch_group(patches)?;
    if patches.is_empty() {
        return Ok(());
    }

    // All scratch storage is allocated before any game thread is suspended.
    let mut observed: Vec<Vec<u8>> = patches
        .iter()
        .map(|patch| vec![0; patch.expected.len()])
        .collect();
    let mut last_failure = "thread snapshot was incomplete".to_string();
    for attempt in 0..50 {
        let threads = match other_threads() {
            Ok(threads) => threads,
            Err(reason) => {
                last_failure = reason;
                std::thread::sleep(std::time::Duration::from_millis(5 + attempt));
                continue;
            }
        };
        let mut suspended: Vec<HANDLE> = Vec::with_capacity(threads.len());
        let mut freeze_failure = None;
        for &h in &threads {
            // SAFETY: a handle of a thread of ours opened with the right to suspend it.
            if unsafe { SuspendThread(h) } == u32::MAX {
                freeze_failure = Some(FreezeFailure::Suspend);
                break;
            }
            suspended.push(h);
        }
        if freeze_failure.is_none() {
            for &h in &suspended {
                let mut ctx: AlignedContext = unsafe { std::mem::zeroed() };
                ctx.0.ContextFlags = CONTEXT_CONTROL_AMD64;
                // SAFETY: a suspended thread and a context of ours, aligned.
                if unsafe { GetThreadContext(h, &mut ctx.0) } == 0 {
                    freeze_failure = Some(FreezeFailure::Context);
                    break;
                }
                let rip = ctx.0.Rip as usize;
                if patches.iter().any(|patch| {
                    let end = patch.at + patch.new.len();
                    rip >= patch.at && rip < end
                }) {
                    freeze_failure = Some(FreezeFailure::ThreadInPatch);
                    break;
                }
            }
        }

        let mut write_failure = None;
        if freeze_failure.is_none() {
            // Verify the whole patch group before writing any part of it.
            for (index, (patch, bytes)) in patches.iter().zip(&mut observed).enumerate() {
                if !crate::mem::bytes(patch.at, bytes) || bytes != &patch.expected {
                    write_failure = Some((patch.what, WriteFailure::ExpectedChanged, index));
                    break;
                }
            }
        }

        if freeze_failure.is_none() && write_failure.is_none() {
            for (index, patch) in patches.iter().enumerate() {
                // SAFETY: the mapped game code; all other threads are suspended. This routine
                // uses only stack scratch and returns a small error code while the game is frozen.
                if let Err(reason) = unsafe { write_code(patch) } {
                    let mut rollback_ok = true;
                    for prior in (0..index).rev() {
                        rollback_ok &= unsafe { rollback_code(&patches[prior]) };
                    }
                    let retry_protection = match reason {
                        WriteFailure::Rollback { original_protect } => Some(original_protect),
                        _ => None,
                    };
                    if let Some(original_protect) = retry_protection {
                        rollback_ok &=
                            unsafe { rollback_code_with_protection(patch, Some(original_protect)) };
                    }
                    write_failure = Some((
                        patch.what,
                        if !rollback_ok {
                            WriteFailure::RollbackFailed
                        } else if retry_protection.is_some() {
                            WriteFailure::RecoveredRollback
                        } else {
                            reason
                        },
                        index,
                    ));
                    break;
                }
            }
        }

        let mut resume_failed = false;
        for &h in &suspended {
            // SAFETY: as above.
            if unsafe { ResumeThread(h) } == u32::MAX {
                resume_failed = true;
            }
        }
        for h in threads {
            // SAFETY: our handle.
            unsafe { CloseHandle(h) };
        }

        if resume_failed {
            return Err(
                "a suspended game thread could not be resumed; hook installation aborted".into(),
            );
        }
        if let Some((what, reason, index)) = write_failure {
            return Err(format!(
                "{what}: patch {index} failed ({})",
                reason.message()
            ));
        }
        if freeze_failure.is_none() {
            return Ok(());
        }
        last_failure = freeze_failure.unwrap().message().to_string();
        std::thread::sleep(std::time::Duration::from_millis(5 + attempt));
    }
    Err(format!(
        "could not safely freeze all game threads for hook installation: {last_failure}"
    ))
}

#[derive(Clone, Copy)]
enum FreezeFailure {
    Suspend,
    Context,
    ThreadInPatch,
}

impl FreezeFailure {
    fn message(self) -> &'static str {
        match self {
            Self::Suspend => "a process thread could not be suspended",
            Self::Context => "a suspended thread context could not be read",
            Self::ThreadInPatch => "a thread instruction pointer overlapped a patch",
        }
    }
}

#[derive(Clone, Copy)]
enum WriteFailure {
    ExpectedChanged,
    Protect,
    RestoreProtection,
    InstructionCache,
    Rollback { original_protect: u32 },
    RecoveredRollback,
    RollbackFailed,
}

impl WriteFailure {
    fn message(self) -> &'static str {
        match self {
            Self::ExpectedChanged => "the target bytes changed before the patch",
            Self::Protect => "VirtualProtect could not make the target writable",
            Self::RestoreProtection => "VirtualProtect could not restore the target protection",
            Self::InstructionCache => "FlushInstructionCache failed",
            Self::Rollback { .. } => "patch failed and rollback was incomplete",
            Self::RecoveredRollback => {
                "patch failed; a retry restored its original bytes and protection"
            }
            Self::RollbackFailed => "patch failed and rollback remained incomplete",
        }
    }
}

/// Writes one prevalidated patch without allocating. It restores the original bytes itself if
/// the instruction-cache flush or protection restoration fails after the copy.
unsafe fn write_code(p: &Patch) -> Result<(), WriteFailure> {
    // This routine is called while other game threads are suspended. Avoid heap allocation here;
    // use a bounded stack buffer for the small, fixed-size game prologues and call sites.
    if p.expected.len() > 64 {
        return Err(WriteFailure::ExpectedChanged);
    }
    let mut expected = [0u8; 64];
    let current = &mut expected[..p.expected.len()];
    if !crate::mem::bytes(p.at, current) || current != p.expected.as_slice() {
        return Err(WriteFailure::ExpectedChanged);
    }
    let mut old = 0;
    // SAFETY: the game's code range of this patch.
    if unsafe { VirtualProtect(p.at as _, p.new.len(), PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
        return Err(WriteFailure::Protect);
    }
    // SAFETY: writable now; every other thread is suspended and none is inside these bytes.
    unsafe { std::ptr::copy_nonoverlapping(p.new.as_ptr(), p.at as *mut u8, p.new.len()) };
    let flushed =
        unsafe { FlushInstructionCache(GetCurrentProcess(), p.at as _, p.new.len()) } != 0;
    let mut ignored = 0;
    let restored = unsafe { VirtualProtect(p.at as _, p.new.len(), old, &mut ignored) } != 0;
    if !flushed || !restored {
        if unsafe { rollback_code_with_protection(p, Some(old)) } {
            return Err(if flushed {
                WriteFailure::RestoreProtection
            } else {
                WriteFailure::InstructionCache
            });
        }
        return Err(WriteFailure::Rollback {
            original_protect: old,
        });
    }
    Ok(())
}

/// Restores the original bytes after a failed patch attempt. No formatting or heap allocation.
unsafe fn rollback_code(p: &Patch) -> bool {
    unsafe { rollback_code_with_protection(p, None) }
}

/// If `restore_protection` is supplied, it is the page protection captured before the original
/// write. This matters when that write failed to restore protection: querying it again would
/// otherwise capture PAGE_EXECUTE_READWRITE and accidentally leave the game page writable.
unsafe fn rollback_code_with_protection(p: &Patch, restore_protection: Option<u32>) -> bool {
    let mut old = 0;
    if unsafe {
        VirtualProtect(
            p.at as _,
            p.expected.len(),
            PAGE_EXECUTE_READWRITE,
            &mut old,
        )
    } == 0
    {
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(p.expected.as_ptr(), p.at as *mut u8, p.expected.len())
    };
    let flushed =
        unsafe { FlushInstructionCache(GetCurrentProcess(), p.at as _, p.expected.len()) } != 0;
    let mut ignored = 0;
    let protection = restore_protection.unwrap_or(old);
    let restored =
        unsafe { VirtualProtect(p.at as _, p.expected.len(), protection, &mut ignored) } != 0;
    flushed && restored
}

/// Handles of every other thread of this process, opened to suspend and read them.
fn other_threads() -> Result<Vec<HANDLE>, String> {
    let mut out = Vec::with_capacity(512);
    // SAFETY: a snapshot of the system's threads, filtered to ours.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return Err(format!(
                "CreateToolhelp32Snapshot failed ({})",
                GetLastError()
            ));
        }
        let (pid, me) = (GetCurrentProcessId(), GetCurrentThreadId());
        let mut e: THREADENTRY32 = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut saw_current_thread = false;
        if Thread32First(snap, &mut e) != 0 {
            loop {
                if e.th32OwnerProcessID == pid && e.th32ThreadID == me {
                    saw_current_thread = true;
                } else if e.th32OwnerProcessID == pid {
                    let h = OpenThread(
                        THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                        0,
                        e.th32ThreadID,
                    );
                    if h.is_null() {
                        let error = GetLastError();
                        CloseHandle(snap);
                        for handle in out {
                            CloseHandle(handle);
                        }
                        return Err(format!(
                            "OpenThread failed for thread {} ({error})",
                            e.th32ThreadID
                        ));
                    }
                    out.push(h);
                }
                if Thread32Next(snap, &mut e) == 0 {
                    let error = GetLastError();
                    if error != ERROR_NO_MORE_FILES {
                        CloseHandle(snap);
                        for handle in out {
                            CloseHandle(handle);
                        }
                        return Err(format!("Thread32Next failed ({error})"));
                    }
                    break;
                }
            }
        } else {
            let error = GetLastError();
            if error != ERROR_NO_MORE_FILES {
                CloseHandle(snap);
                for handle in out {
                    CloseHandle(handle);
                }
                return Err(format!("Thread32First failed ({error})"));
            }
        }
        CloseHandle(snap);
        if !saw_current_thread {
            for handle in out {
                CloseHandle(handle);
            }
            return Err("thread snapshot did not include the current process thread".into());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{validate_patch_group, Patch};

    fn patch(at: usize, expected_len: usize, new_len: usize) -> Patch {
        Patch {
            at,
            expected: vec![0x90; expected_len],
            new: vec![0xCC; new_len],
            what: "test patch",
        }
    }

    #[test]
    fn patch_group_rejects_mismatched_lengths() {
        assert!(validate_patch_group(&[patch(0x1000, 5, 6)]).is_err());
        assert!(validate_patch_group(&[patch(0x1000, 0, 0)]).is_err());
    }

    #[test]
    fn patch_group_rejects_overlapping_or_overflowing_ranges() {
        assert!(validate_patch_group(&[patch(0x1000, 5, 5), patch(0x1004, 2, 2)]).is_err());
        assert!(validate_patch_group(&[patch(usize::MAX - 1, 4, 4)]).is_err());
    }

    #[test]
    fn patch_group_accepts_disjoint_ranges() {
        assert!(validate_patch_group(&[patch(0x1000, 5, 5), patch(0x1005, 2, 2)]).is_ok());
        assert!(validate_patch_group(&[]).is_ok());
    }
}
