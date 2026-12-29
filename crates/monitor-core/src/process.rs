//! Process lookup and grouping metadata.

use dashmap::DashMap;
use std::sync::Mutex;
use sysinfo::{Pid, ProcessesToUpdate, System};

/// Cap on cached PID entries before the cache is cleared, so a long-running
/// monitor does not grow without bound as PIDs are recycled.
const MAX_CACHED_PIDS: usize = 16_384;

/// Display name and normalized grouping key for a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessMeta {
    /// Human-readable name, e.g. `chrome.exe`, `System`, or `Unknown (PID 1234)`.
    pub name: String,
    /// Normalized (lowercase) executable path used to group related processes, or a
    /// fallback label when the executable could not be resolved.
    pub exe_path: String,
}

/// Resolves PIDs to process metadata, caching results so each PID is looked up
/// through `sysinfo` only once.
pub(crate) struct ProcessResolver {
    cache: DashMap<u32, ProcessMeta>,
    // `sysinfo::System` is not cheap to share concurrently; the ETW callback is
    // single-threaded, so a mutex only guards the occasional cache miss.
    system: Mutex<System>,
}

impl ProcessResolver {
    pub(crate) fn new() -> Result<Self, sysinfo::Error> {
        Ok(Self {
            cache: DashMap::new(),
            system: Mutex::new(System::new()?),
        })
    }

    /// Return metadata for `pid`, resolving and caching it on first sight.
    pub(crate) fn resolve(&self, pid: u32) -> ProcessMeta {
        if let Some(meta) = self.cache.get(&pid) {
            return meta.clone();
        }

        let meta = self.lookup(pid);
        if self.cache.len() >= MAX_CACHED_PIDS {
            self.cache.clear();
        }
        self.cache.insert(pid, meta.clone());
        meta
    }

    fn lookup(&self, pid: u32) -> ProcessMeta {
        if pid == 0 || pid == 4 {
            return ProcessMeta {
                name: "System".to_string(),
                exe_path: "system".to_string(),
            };
        }

        let mut system = self.system.lock().unwrap_or_else(|e| e.into_inner());
        let sys_pid = Pid::from_u32(pid);
        // Refresh only this PID so idle tracking costs next to nothing.
        system.refresh_processes(ProcessesToUpdate::Some(&[sys_pid]), true);

        if let Some(process) = system.process(sys_pid)
            && let Some(exe) = process.exe()
            && !exe.as_os_str().is_empty()
        {
            let exe_display = exe.to_string_lossy();
            let exe_path = exe_display.trim_matches('"').to_lowercase();
            let name = exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| process.name().to_string_lossy().into_owned());
            return ProcessMeta { name, exe_path };
        }

        let label = format!("Unknown (PID {pid})");
        ProcessMeta {
            exe_path: label.to_lowercase(),
            name: label,
        }
    }

    #[cfg(test)]
    fn cache_len(&self) -> usize {
        self.cache.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_pids_fall_back_to_system() {
        let resolver = ProcessResolver::new().expect("sysinfo system");
        for pid in [0, 4] {
            let meta = resolver.resolve(pid);
            assert_eq!(meta.name, "System", "pid {pid}");
            assert_eq!(meta.exe_path, "system", "pid {pid}");
        }
    }

    #[test]
    fn unresolved_pid_falls_back_to_unknown_with_pid() {
        let resolver = ProcessResolver::new().expect("sysinfo system");
        let missing_pid = u32::MAX - 1;
        let meta = resolver.resolve(missing_pid);
        assert_eq!(meta.name, format!("Unknown (PID {missing_pid})"));
        assert_eq!(meta.exe_path, format!("unknown (pid {missing_pid})"));
    }

    #[test]
    fn resolves_current_process_to_its_executable() {
        let resolver = ProcessResolver::new().expect("sysinfo system");
        let pid = std::process::id();
        let current_exe = std::env::current_exe().expect("current exe");
        let expected_path = current_exe.to_string_lossy().to_lowercase();
        let expected_name = current_exe
            .file_name()
            .expect("exe file name")
            .to_string_lossy()
            .into_owned();

        let meta = resolver.resolve(pid);
        assert_eq!(meta.exe_path, expected_path);
        assert_eq!(meta.name, expected_name);
    }

    #[test]
    fn repeated_lookups_are_served_from_the_cache() {
        let resolver = ProcessResolver::new().expect("sysinfo system");
        let pid = std::process::id();
        let first = resolver.resolve(pid);
        assert_eq!(resolver.cache_len(), 1);
        let second = resolver.resolve(pid);
        assert_eq!(first, second);
        assert_eq!(resolver.cache_len(), 1);
    }

    #[test]
    fn unresolved_results_are_cached_too() {
        let resolver = ProcessResolver::new().expect("sysinfo system");
        let missing_pid = u32::MAX - 2;
        let first = resolver.resolve(missing_pid);
        let second = resolver.resolve(missing_pid);
        assert_eq!(first, second);
        assert_eq!(resolver.cache_len(), 1);
    }
}
