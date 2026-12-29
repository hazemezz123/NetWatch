//! Startup command-line flags shared by the tray autostart and UAC handoff.
//!
//! Parsing is deliberately hand-rolled and allocation-light: the app only
//! understands `--minimized` and `--wait-for-pid <pid>` (or `=<pid>`), and
//! ignores anything else so Tauri/WebView2 switches pass through untouched.

/// How long an elevated restart waits for its predecessor process to exit.
pub(crate) const WAIT_FOR_PID_TIMEOUT_MS: u32 = 5_000;

/// Flags parsed from the process command line (excluding the executable path).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct LaunchFlags {
    /// Boot to the tray without creating the main window or a WebView2.
    pub(crate) minimized: bool,
    /// Wait for this process id to exit before claiming the single-instance lock.
    pub(crate) wait_for_pid: Option<u32>,
}

/// Parse `--minimized` and `--wait-for-pid` from an argument iterator.
///
/// Unknown arguments are ignored. A missing, non-numeric, or zero pid is
/// ignored rather than treated as an error so stale shortcuts never block
/// startup.
pub(crate) fn parse_launch_flags<I, S>(args: I) -> LaunchFlags
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut flags = LaunchFlags::default();
    let mut iter = args.into_iter().peekable();

    while let Some(arg) = iter.next() {
        let arg = arg.as_ref();
        if arg == "--minimized" {
            flags.minimized = true;
        } else if arg == "--wait-for-pid" {
            // Leave a following `--flag` for the next iteration instead of
            // swallowing it as a (non-numeric) pid.
            let candidate = iter
                .peek()
                .map(|value| value.as_ref())
                .filter(|value| !value.starts_with("--"))
                .and_then(parse_pid);
            if let Some(pid) = candidate {
                flags.wait_for_pid = Some(pid);
                iter.next();
            }
        } else if let Some(value) = arg.strip_prefix("--wait-for-pid=")
            && let Some(pid) = parse_pid(value)
        {
            flags.wait_for_pid = Some(pid);
        }
    }

    flags
}

fn parse_pid(raw: &str) -> Option<u32> {
    let pid = raw.trim().parse::<u32>().ok()?;
    (pid != 0).then_some(pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_yields_default_flags() {
        assert_eq!(
            parse_launch_flags(Vec::<&str>::new()),
            LaunchFlags::default()
        );
        assert_eq!(
            parse_launch_flags(["", "--unknown", "-h"]),
            LaunchFlags::default()
        );
        assert!(!parse_launch_flags(Vec::<&str>::new()).minimized);
        assert_eq!(parse_launch_flags(Vec::<&str>::new()).wait_for_pid, None);
    }

    #[test]
    fn minimized_and_separate_pid_are_parsed_in_any_order() {
        let flags = parse_launch_flags(["--minimized", "--wait-for-pid", "4321"]);
        assert!(flags.minimized);
        assert_eq!(flags.wait_for_pid, Some(4321));

        let reversed = parse_launch_flags(["--wait-for-pid", "42", "--minimized"]);
        assert!(reversed.minimized);
        assert_eq!(reversed.wait_for_pid, Some(42));
    }

    #[test]
    fn equals_form_and_whitespace_around_pid_are_accepted() {
        let flags = parse_launch_flags(["--wait-for-pid= 9876 "]);
        assert_eq!(
            flags,
            LaunchFlags {
                minimized: false,
                wait_for_pid: Some(9876),
            }
        );
    }

    #[test]
    fn invalid_or_missing_pid_is_ignored_without_consuming_the_next_flag() {
        assert_eq!(
            parse_launch_flags(["--wait-for-pid", "abc", "--minimized"]),
            LaunchFlags {
                minimized: true,
                wait_for_pid: None,
            }
        );
        assert_eq!(
            parse_launch_flags(["--wait-for-pid", "--minimized"]),
            LaunchFlags {
                minimized: true,
                wait_for_pid: None,
            }
        );
        assert_eq!(parse_launch_flags(["--wait-for-pid"]).wait_for_pid, None);
        assert_eq!(parse_launch_flags(["--wait-for-pid=0"]).wait_for_pid, None);
        assert_eq!(
            parse_launch_flags(["--wait-for-pid=abc"]).wait_for_pid,
            None
        );
        assert_eq!(
            parse_launch_flags(["--wait-for-pid=99999999999999999999"]).wait_for_pid,
            None
        );
    }

    #[test]
    fn last_valid_pid_wins() {
        let flags = parse_launch_flags([
            "--wait-for-pid",
            "111",
            "--wait-for-pid=222",
            "--wait-for-pid",
            "nope",
        ]);
        assert_eq!(flags.wait_for_pid, Some(222));
    }
}
