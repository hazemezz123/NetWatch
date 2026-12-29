//! Launch-at-logon via Windows Task Scheduler.
//!
//! A scheduled task is used instead of a Run-key registry entry because the
//! task runs with `/RL HIGHEST`, so Windows starts NetWatch elevated without a
//! UAC prompt at sign-in. The task launches the current executable with
//! `--minimized`, which boots straight to the tray.

use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// Scheduled task name shown in Task Scheduler.
pub(crate) const TASK_NAME: &str = "NetWatchAutostart";

/// `CREATE_NO_WINDOW` from `CreateProcess` flags (no console flash from schtasks).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn os_args(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// `schtasks /Create` arguments for the elevated logon task.
pub(crate) fn create_args(exe_path: &Path) -> Vec<OsString> {
    vec![
        OsString::from("/Create"),
        OsString::from("/TN"),
        OsString::from(TASK_NAME),
        OsString::from("/TR"),
        OsString::from(format!("\"{}\" --minimized", exe_path.display())),
        OsString::from("/SC"),
        OsString::from("ONLOGON"),
        OsString::from("/RL"),
        OsString::from("HIGHEST"),
        OsString::from("/F"),
    ]
}

/// `schtasks /Delete` arguments for the logon task.
pub(crate) fn delete_args() -> Vec<OsString> {
    os_args(&["/Delete", "/TN", TASK_NAME, "/F"])
}

/// `schtasks /Query` arguments used to test whether the task exists.
pub(crate) fn query_args() -> Vec<OsString> {
    os_args(&["/Query", "/TN", TASK_NAME])
}

/// Turn a raw `schtasks` failure into a user-facing message.
pub(crate) fn map_schtasks_error(action: &str, detail: &str) -> String {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("access is denied") || lower.contains("0x80070005") {
        format!("Administrator privileges are required to {action}.")
    } else {
        let detail = detail.trim();
        if detail.is_empty() {
            format!("Failed to {action}.")
        } else {
            format!("Failed to {action}: {detail}")
        }
    }
}

fn run_schtasks(args: &[OsString]) -> Result<(), String> {
    let output = Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("could not run schtasks.exe: {err}"))?;

    if output.status.success() {
        return Ok(());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if detail.is_empty() {
        Err(format!("schtasks.exe exited with {}", output.status))
    } else {
        Err(detail)
    }
}

/// True when the `NetWatchAutostart` scheduled task exists.
pub(crate) fn is_autostart_enabled() -> bool {
    run_schtasks(&query_args()).is_ok()
}

fn set_autostart_impl<Q, R>(
    enabled: bool,
    exe_path: &Path,
    mut query: Q,
    mut run: R,
) -> Result<(), String>
where
    Q: FnMut() -> bool,
    R: FnMut(&[OsString]) -> Result<(), String>,
{
    if enabled {
        run(&create_args(exe_path))
            .map_err(|detail| map_schtasks_error("enable launch at startup", &detail))
    } else {
        match run(&delete_args()) {
            Ok(()) => Ok(()),
            Err(detail) => {
                // Deleting a task that no longer exists already achieves the
                // requested state; only report failures for tasks still present.
                if query() {
                    Err(map_schtasks_error("disable launch at startup", &detail))
                } else {
                    Ok(())
                }
            }
        }
    }
}

/// Create/update or remove the elevated logon task.
pub(crate) fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe = if enabled {
        Some(
            std::env::current_exe()
                .map_err(|err| format!("Could not locate the NetWatch executable: {err}"))?,
        )
    } else {
        None
    };
    let exe = exe.as_deref().unwrap_or_else(|| Path::new(""));
    set_autostart_impl(enabled, exe, is_autostart_enabled, run_schtasks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn create_args_quote_the_executable_and_request_highest_on_logon() {
        let exe = Path::new(r"C:\Users\O'Brien\App Files\NetWatch\netwatch-ui.exe");
        let args = create_args(exe);
        assert_eq!(
            args,
            vec![
                OsString::from("/Create"),
                OsString::from("/TN"),
                OsString::from("NetWatchAutostart"),
                OsString::from("/TR"),
                OsString::from(
                    r#""C:\Users\O'Brien\App Files\NetWatch\netwatch-ui.exe" --minimized"#
                ),
                OsString::from("/SC"),
                OsString::from("ONLOGON"),
                OsString::from("/RL"),
                OsString::from("HIGHEST"),
                OsString::from("/F"),
            ]
        );
    }

    #[test]
    fn delete_and_query_args_target_the_netwatch_task() {
        assert_eq!(
            delete_args(),
            vec!["/Delete", "/TN", "NetWatchAutostart", "/F"]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            query_args(),
            vec!["/Query", "/TN", "NetWatchAutostart"]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn schtasks_errors_map_access_denied_to_an_administrator_hint() {
        let denied = map_schtasks_error("enable launch at startup", "ERROR: Access is denied.");
        assert_eq!(
            denied,
            "Administrator privileges are required to enable launch at startup."
        );
        let hresult = map_schtasks_error("disable launch at startup", "0x80070005");
        assert!(hresult.contains("Administrator privileges are required"));

        let other = map_schtasks_error("enable launch at startup", "  ERROR: bad argument  \n");
        assert_eq!(
            other,
            "Failed to enable launch at startup: ERROR: bad argument"
        );
        assert_eq!(
            map_schtasks_error("disable launch at startup", "   "),
            "Failed to disable launch at startup."
        );
    }

    #[test]
    fn enabling_creates_the_task_for_the_current_executable() {
        let exe = Path::new(r"C:\Apps\netwatch-ui.exe");
        let mut calls: Vec<Vec<OsString>> = Vec::new();
        let result = set_autostart_impl(
            true,
            exe,
            || false,
            |args| {
                calls.push(args.to_vec());
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(calls, vec![create_args(exe)]);
    }

    #[test]
    fn enabling_reports_access_denied_from_schtasks() {
        let result = set_autostart_impl(
            true,
            Path::new(r"C:\Apps\netwatch-ui.exe"),
            || false,
            |_| Err("ERROR: Access is denied.".to_string()),
        );
        let err = result.expect_err("must fail");
        assert_eq!(
            err,
            "Administrator privileges are required to enable launch at startup."
        );
    }

    #[test]
    fn disabling_deletes_the_task_without_needing_to_query() {
        let queried = Cell::new(false);
        let mut calls: Vec<Vec<OsString>> = Vec::new();
        let result = set_autostart_impl(
            false,
            Path::new("ignored"),
            || {
                queried.set(true);
                true
            },
            |args| {
                calls.push(args.to_vec());
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(calls, vec![delete_args()]);
        assert!(!queried.get());
    }

    #[test]
    fn disabling_treats_a_missing_task_as_success() {
        let result = set_autostart_impl(
            false,
            Path::new("ignored"),
            || false,
            |_| Err("ERROR: The system cannot find the file specified.".to_string()),
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn disabling_reports_failures_when_the_task_still_exists() {
        let denied = set_autostart_impl(
            false,
            Path::new("ignored"),
            || true,
            |_| Err("ERROR: Access is denied.".to_string()),
        );
        assert_eq!(
            denied.expect_err("task still exists"),
            "Administrator privileges are required to disable launch at startup."
        );

        let other = set_autostart_impl(
            false,
            Path::new("ignored"),
            || true,
            |_| Err("ERROR: something else".to_string()),
        );
        assert_eq!(
            other.expect_err("task still exists"),
            "Failed to disable launch at startup: ERROR: something else"
        );
    }
}
