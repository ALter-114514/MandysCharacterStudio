//! The VISE menu command is a one-slot mailbox, not a persistent preference.
use std::io::{self, Read};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, GENERIC_READ,
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

const MAX_COMMAND_BYTES: u64 = 4096;

pub(crate) fn directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("VISE")
}

/// Recognize exactly the leading fields written by our publisher. Other scripts share this
/// mailbox: unknown, malformed and foreign commands are intentionally left alone.
fn command_owner(raw: &str) -> Option<(&str, u32)> {
    let (session, rest) = raw.strip_prefix("{\"session\":\"")?.split_once('"')?;
    let (pid, millis) = session.strip_prefix("protagonist-swap-")?.split_once('-')?;
    let pid: u32 = pid.parse().ok()?;
    if pid == 0 || millis.parse::<u128>().ok()? == 0 {
        return None;
    }
    let (seq, rest) = rest.strip_prefix(",\"seq\":")?.split_once(',')?;
    seq.parse::<u64>().ok()?;
    rest.strip_prefix("\"menu_id\":\"mandy_live_preview\",\"item_id\":\"")?;
    Some((session, pid))
}

fn owner_exited(pid: u32) -> bool {
    // SAFETY: no borrowed memory; close the handle on success. An inaccessible process is
    // conservatively treated as live; ERROR_INVALID_PARAMETER is the missing-PID result.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            GetLastError() == ERROR_INVALID_PARAMETER
        } else {
            CloseHandle(handle);
            false
        }
    }
}

pub(crate) fn discard_old_command(current_session: &str) -> io::Result<bool> {
    discard_at(
        &directory().join("custom_menu_cmd.json"),
        current_session,
        std::process::id(),
        owner_exited,
    )
}

fn discard_at(
    path: &Path,
    current_session: &str,
    current_pid: u32,
    exited: impl FnOnce(u32) -> bool,
) -> io::Result<bool> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_COMMAND_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_COMMAND_BYTES {
        return Ok(false);
    }
    let Some((session, pid)) = std::str::from_utf8(&bytes).ok().and_then(command_owner) else {
        return Ok(false);
    };
    if session == current_session || (pid != current_pid && !exited(pid)) {
        return Ok(false);
    }
    // SAFETY: the opened handle has DELETE access and prevents a publisher from replacing
    // this mailbox while it is checked. Mark that exact file, never a later pathname occupant.
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_mailbox_cleanup_leaves_other_mods_and_current_sessions_intact() {
        let dir = std::env::temp_dir().join(format!("mandy-mailbox-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mail = dir.join("custom_menu_cmd.json");
        let current = "protagonist-swap-1-200";
        let write = |session, menu| {
            std::fs::write(
                &mail,
                format!(
                    r#"{{"session":"{session}","seq":1,"menu_id":"{menu}","item_id":"load_outfit"}}"#
                ),
            )
            .unwrap();
        };

        write("protagonist-swap-2-100", "another_menu");
        assert!(!discard_at(&mail, current, 1, |_| true).unwrap());
        write(current, "mandy_live_preview");
        assert!(!discard_at(&mail, current, 1, |_| true).unwrap());
        write("protagonist-swap-2-100", "mandy_live_preview");
        assert!(!discard_at(&mail, current, 1, |_| false).unwrap());
        assert!(mail.is_file());
        assert!(discard_at(&mail, current, 1, |pid| pid == 2).unwrap());
        assert!(!mail.exists());

        write("protagonist-swap-1-100", "mandy_live_preview");
        assert!(discard_at(&mail, current, 1, |_| unreachable!()).unwrap());
        assert!(!mail.exists());
        assert!(!discard_at(&mail, current, 1, |_| unreachable!()).unwrap());
        std::fs::remove_dir(dir).unwrap();
    }
}
