//! UAC elevation handoff and small Win32 process helpers.
//!
//! Restarting as Administrator launches a second, elevated copy of the current
//! executable with `--wait-for-pid <pid>`. The elevated copy waits for this
//! process to release the single-instance lock and ETW/SQLite resources, then
//! takes over. If the user cancels the UAC prompt nothing changes and this
//! instance keeps running.

use crate::state::AppState;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError};
use windows_sys::Win32::Security::{
    AllocateAndInitializeSid, CheckTokenMembership, FreeSid, PSID, SECURITY_NT_AUTHORITY,
};
use windows_sys::Win32::System::SystemServices::{
    DOMAIN_ALIAS_RID_ADMINS, SECURITY_BUILTIN_DOMAIN_RID,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Arguments passed to the elevated restarted instance.
pub(crate) fn elevation_arguments(pid: u32) -> String {
    format!("--wait-for-pid {pid}")
}

/// Interpret the raw `ShellExecuteW` return value and `GetLastError()`.
///
/// Returns `Ok(true)` when the elevated process was launched, `Ok(false)` when
/// the user dismissed the UAC prompt, and `Err` for any other failure.
pub(crate) fn interpret_shell_execute_result(
    result: isize,
    last_error: u32,
) -> Result<bool, String> {
    if result > 32 {
        Ok(true)
    } else if last_error == ERROR_CANCELLED {
        Ok(false)
    } else {
        Err(format!(
            "Could not start NetWatch as Administrator (Windows error {last_error}, code {result})."
        ))
    }
}

/// Wait up to `timeout_ms` for `pid` to exit. Returns immediately if the
/// process is already gone or cannot be opened.
pub(crate) fn wait_for_process_exit(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return;
        }
        let _ = WaitForSingleObject(handle, timeout_ms);
        let _ = CloseHandle(handle);
    }
}

/// True when the current process token is a member of the local
/// Administrators group (i.e. it is running elevated under UAC).
pub(crate) fn is_admin() -> bool {
    unsafe {
        let mut administrators: PSID = std::ptr::null_mut();
        let allocated = AllocateAndInitializeSid(
            &SECURITY_NT_AUTHORITY,
            2,
            SECURITY_BUILTIN_DOMAIN_RID as u32,
            DOMAIN_ALIAS_RID_ADMINS as u32,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut administrators,
        );
        if allocated == 0 {
            return false;
        }
        let mut is_member = 0;
        let checked = CheckTokenMembership(std::ptr::null_mut(), administrators, &mut is_member);
        FreeSid(administrators);
        checked != 0 && is_member != 0
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Launch `exe` elevated via the `runas` verb.
fn shell_execute_runas(exe: &Path, params: &str) -> Result<bool, String> {
    let verb = wide(OsStr::new("runas"));
    let file = wide(exe.as_os_str());
    let params = wide(OsStr::new(params));

    let raw = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    let result = raw as isize;
    let last_error = if result <= 32 {
        unsafe { GetLastError() }
    } else {
        0
    };
    interpret_shell_execute_result(result, last_error)
}

/// Restart NetWatch as Administrator.
///
/// On success (`Ok(true)`) this instance has already begun a clean shutdown
/// and the elevated copy is starting up behind it. `Ok(false)` means the UAC
/// prompt was cancelled and the current instance keeps running; `Err` means
/// the elevated process could not be started, also leaving this instance up.
pub(crate) fn restart_as_admin(app: &AppHandle) -> Result<bool, String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("Could not locate the NetWatch executable: {err}"))?;
    let params = elevation_arguments(std::process::id());

    if !shell_execute_runas(&exe, &params)? {
        return Ok(false);
    }

    let state = app.state::<AppState>();
    state.quitting.store(true, Ordering::SeqCst);
    state.stop_background();
    app.exit(0);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn elevation_arguments_request_waiting_for_the_current_process() {
        assert_eq!(elevation_arguments(1234), "--wait-for-pid 1234");
        assert_eq!(elevation_arguments(0), "--wait-for-pid 0");
    }

    #[test]
    fn shell_execute_result_maps_success_cancel_and_failures() {
        assert_eq!(interpret_shell_execute_result(33, 0), Ok(true));
        assert_eq!(interpret_shell_execute_result(42, 0), Ok(true));
        assert_eq!(interpret_shell_execute_result(282, 0), Ok(true));

        // UAC prompt dismissed: ShellExecuteW can report 0 or a legacy error
        // code, but GetLastError is ERROR_CANCELLED.
        assert_eq!(interpret_shell_execute_result(0, 1223), Ok(false));
        assert_eq!(interpret_shell_execute_result(5, 1223), Ok(false));
        assert_eq!(interpret_shell_execute_result(32, 1223), Ok(false));

        // Any other value <= 32 is a genuine launch failure.
        let err = interpret_shell_execute_result(2, 0).expect_err("code 2 is a failure");
        assert!(
            err.contains("Could not start NetWatch as Administrator"),
            "got: {err}"
        );
        assert!(err.contains("code 2"), "got: {err}");
        let err = interpret_shell_execute_result(0, 5).expect_err("error 5 is a failure");
        assert!(err.contains("Windows error 5"), "got: {err}");
        assert!(interpret_shell_execute_result(32, 0).is_err());
    }

    #[test]
    fn wait_for_process_exit_returns_when_the_process_exits() {
        // `cmd /C exit 0` terminates immediately; the process object becomes
        // signaled even though we have not called wait() yet.
        let mut child = Command::new("cmd")
            .args(["/C", "exit", "0"])
            .spawn()
            .expect("spawn cmd");
        let started = Instant::now();
        wait_for_process_exit(child.id(), 5_000);
        let elapsed = started.elapsed();
        let _ = child.wait();
        assert!(
            elapsed < Duration::from_secs(4),
            "should not have waited the full timeout: {elapsed:?}"
        );
    }

    #[test]
    fn wait_for_process_exit_times_out_for_a_running_process() {
        // The test process itself stays alive, so this exercises the timeout.
        let started = Instant::now();
        wait_for_process_exit(std::process::id(), 100);
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(50),
            "returned before the timeout: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "waited far past the timeout: {elapsed:?}"
        );
    }

    #[test]
    fn wait_for_process_exit_ignores_missing_or_zero_pids() {
        let started = Instant::now();
        wait_for_process_exit(0, 5_000);
        wait_for_process_exit(u32::MAX - 1, 5_000);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "missing pids must not block"
        );
    }

    #[test]
    fn is_admin_returns_a_bool_without_panicking() {
        // The result depends on how the test runner was launched, but the
        // membership check itself must always complete cleanly and be stable.
        let first = is_admin();
        let second = is_admin();
        assert_eq!(first, second);
    }
}
