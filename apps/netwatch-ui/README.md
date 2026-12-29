# NetWatch Desktop UI

Tauri v2 + React + TypeScript + Tailwind CSS v4 shell around `monitor-core`.
Live per-app network monitoring when running elevated, recorded SQLite history
for everyone else. Version 1.0.0, Windows installer built with NSIS.

## Prerequisites

- Windows 10/11 with the WebView2 Runtime (preinstalled on Windows 11; the
  installer for Windows 10 ships with Edge).
- Rust toolchain (workspace root `Cargo.toml`).
- Bun (the Tauri CLI is a local dev dependency, no global install needed).

```powershell
cd apps/netwatch-ui
bun install
```

## Dev mode

Normal (non-elevated) PowerShell opens in **History Only** mode: the UI shows
an amber strip explaining that live capture needs Administrator, and history
works normally.

```powershell
bun run tauri dev
```

Live mode: start an **elevated** terminal (Run as Administrator) and run the
same command. ETW network tracing requires Administrator rights.

```powershell
bun run tauri dev
```

For UI-only work without Rust/WebView2, `bun run dev` serves the frontend at
`http://127.0.0.1:1420/` with a deterministic in-browser mock backend. Append
`?preview=history` to preview the non-elevated History Only state (including
the disabled startup toggle and the UAC-cancel path of the restart button).
Real app runs never use the mock.

## Launch flags

| Flag | Effect |
| --- | --- |
| `--minimized` | Start in the tray only. `tauri.conf.json` sets `create: false` on the main window and the setup hook skips opening it, so no WebView2 process is spawned until the window is first opened. The scheduled autostart task uses this. |
| `--wait-for-pid <pid>` | Before registering the single-instance plugin, wait up to 5 s for process `<pid>` to exit. The elevated restart passes the old instance's PID so the new copy does not collide with the still-exiting original. |

## Settings, elevation, and autostart

- **Gear icon in the header** opens the Settings modal (loads fresh data each
  time via `get_settings`; Escape and backdrop click close it except while a
  write is in flight).
  - *Startup*: **Start with Windows (minimized, no UAC)**. Backed by the
    per-user scheduled task `NetWatchAutostart`:
    `schtasks /Create /TN NetWatchAutostart /TR "\"<exe>\" --minimized" /SC ONLOGON /RL HIGHEST /F`.
    Because the task runs with highest privileges, sign-in launches the app
    elevated with no UAC prompt and live capture works. Creating or deleting
    the task needs an elevated session (`/RL HIGHEST` is denied otherwise), so
    for non-admin sessions the switch is disabled with the note *Requires
    Administrator privileges to modify*. Disabling deletes the task (`/Delete
    /F`); "task not found" is treated as success.
  - *Storage*: shows the history database path (truncated with the full path
    in a tooltip) and its size (main `.db` plus `-wal`/`-shm`). **Open Folder**
    creates the data directory if needed and opens it in Explorer. **Clear
    History** uses an inline two-step confirmation (`Confirm Clear` /
    `Cancel`); the backend deletes every row from `usage_hourly` and `apps`
    (including cached icons) in one transaction, then runs `VACUUM` and a
    `PRAGMA wal_checkpoint(TRUNCATE)` so the files actually shrink. On success
    the modal re-reads the size, the History view reloads immediately, and the
    in-memory icon cache is dropped.
- **Restart as Administrator** appears on the History Only notice (with a
  spinner while the UAC prompt is up) and in the tray menu when the app is not
  live and not elevated. The backend resolves `current_exe()`, passes
  `--wait-for-pid <current pid>`, and calls `ShellExecuteW("runas")`:
  - UAC accepted (`ShellExecuteW` returns `> 32`): flags `quitting`, stops
    background capture (final SQLite flush + ETW cleanup), and exits.
  - UAC dismissed (`ERROR_CANCELLED`): returns `false` and the app keeps
    running; the notice says the restart was cancelled and the button resets.
  - Any other failure is returned as a readable error string.
- `is_admin` is checked with `CheckTokenMembership` against the built-in
  Administrators group (reliable under UAC split-token sessions).

## Tray and single instance

- The tray tooltip is refreshed by the 1-second ticker while live:
  `NetWatch — ↓ 1.42 MB/s  ↑ 84 KB/s` (units scale from B/s to PB/s, two
  decimals below 10, whole numbers above). Non-live sessions show
  `NetWatch (History Only)`.
- Menu: `Open NetWatch`, `Restart as Administrator` (History Only, non-admin
  only), a separator, and `Quit`.
- Single instance: `tauri-plugin-single-instance` is registered first. The
  mutex/window names derive from the bundle identifier (`com.netwatch.app`), so
  a second launch — including a desktop shortcut or the installer — forwards
  to the running copy and exits 0. The running copy shows and focuses the
  `main` window, or recreates it from `tauri.conf.json` if it had been closed.

## Checks and builds

```powershell
bun test                          # frontend tests (53 across 7 files)
bun run typecheck                 # tsc --noEmit
bun run build                     # typecheck + vite production bundle
bun run tauri build --debug --no-bundle
bun run tauri build               # release exe + NSIS installer
```

`bun run tauri build --debug --no-bundle` produces a self-contained
`target/debug/netwatch-ui.exe` with the frontend embedded. `bun run tauri build`
builds the optimized release binary and bundles the installer:

- `target/release/netwatch-ui.exe` — 11,486,720 bytes (10.95 MiB)
- `target/release/bundle/nsis/NetWatch_1.0.0_x64-setup.exe` — 3,085,531 bytes (2.94 MiB)

The installer uses `installMode: "currentUser"` (no admin prompt to install,
per-user Start Menu shortcut and uninstaller). Plain `cargo build -p
netwatch-ui` (from the workspace root) builds against `devUrl` for `tauri dev`.

From the workspace root:

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets
cargo test --workspace
```

Test totals: `cargo test --workspace` runs 108 tests (monitor-core 55,
monitor-cli 8, netwatch-ui 45); `bun test` runs 53 tests.

## Behaviour notes

- **Tray + window lifecycle.** Closing the window with `X` destroys it (and its
  WebView2 instance) instead of hiding it; the tray icon and background capture
  keep running. `Open NetWatch` or clicking the tray icon recreates the window
  from `tauri.conf.json`, so WebView2 starts fresh. `Quit` is the only path
  that stops capture, performs the final SQLite flush, and exits.
- **Data source.** Live data arrives over the `traffic-tick` event once per
  second; the history tab queries `get_history_apps` / `get_history_timeline`
  for the selected range. App icons are fetched lazily via `get_app_icon`,
  cached per executable, and fall back to a monogram tile.
- **Database.** `%LOCALAPPDATA%\NetWatch\usage.db` (shared with the CLI). If it
  cannot be opened the GUI logs the error and falls back to an in-memory store
  so the window still starts.
- **Release profile.** The workspace root sets `lto = "thin"`,
  `codegen-units = 1`, `strip = true`, `opt-level = 3`; the release build takes
  roughly 5–6 minutes cold, around 2 minutes for a UI-only rebuild.

## Windows / Tauri v2 notes

- `src-tauri/build.rs` stages `icons/icon.ico` in the temp directory before
  calling `tauri-build`. This workspace's absolute path contains an apostrophe,
  which `tauri-winres` escapes in a way `rc.exe` cannot open; the staged copy
  avoids that. NSIS bundling itself was verified from this path.
- `src-tauri/Cargo.toml` defines a `custom-protocol` feature. `tauri build`
  enables it automatically (embedded assets); plain `cargo build` leaves it off
  and uses `devUrl` from `tauri.conf.json`, matching the Tauri CLI's
  dev/release split.
- `tauri.conf.json` keeps `"create": false` on the `main` window. Normal
  launches create it from `setup` via `WebviewWindowBuilder::from_config`; a
  `--minimized` launch (and a second-instance handoff to a tray-only copy)
  creates it later only when the user opens the window. That is what keeps
  autostart RAM low.
- `--config '{\"identifier\":\"...\"}'` (PowerShell escaping for native
  arguments) overrides the bundle identifier for isolated test builds.
- The bundle identifier `com.netwatch.app` ends in `.app`, which Tauri warns
  about for macOS bundle compatibility. It is harmless on Windows and is kept
  as the shipping identifier.
- `capabilities/default.json` grants `core:default` to the `main` window. That
  covers the event API used for `traffic-tick`; app commands registered in
  `lib.rs` need no extra permissions.
- Tauri v2 IPC arguments are camelCase on the JavaScript side: `exeKey` maps to
  Rust `exe_key`.
- The release build sets `windows_subsystem = "windows"`; debug builds keep the
  console for diagnostics (`eprintln!` messages from the backend).
- `src/lib/mockBackend.ts` and the `isTauriRuntime()` branch exist purely for
  browser preview; inside WebView2 the app always talks to Rust.

## Verification notes (Phase 4)

Verified in this non-admin environment:

- `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo clippy
  --workspace --all-targets` (no warnings) and `cargo test --workspace` (108
  passing) are clean.
- `bun test` (53 passing), `bun run typecheck`, `bun run build`.
- Browser previews: admin preview toggle works, Clear History confirm flow
  empties History and shrinks the mock DB size; `?preview=history` shows the
  disabled startup toggle with the admin note and the restart button's
  UAC-cancel message.
- Release exe runtime checks: `--minimized` stays alive in the tray at ~23 MB
  working set with zero WebView2 child processes and no `NetWatch` window; a
  second launch exits 0 and surfaces the window; closing the window with
  `WM_CLOSE` leaves the tray process running; a third launch recreates the
  window. These checks ran against a variant built with an isolated identifier
  because an elevated `tauri dev` instance already held the production lock; a
  launch of the final release exe correctly detected that lock and exited 0 in
  0.3 s.
- Not exercisable without elevation here: the real UAC prompt/elevation
  handoff, creating the `/RL HIGHEST` scheduled task via `schtasks`, and live
  ETW capture from the release build. Their pure logic (argument building,
  schtasks error mapping, `ShellExecuteW` result handling, tooltip formatting)
  is covered by the 45 netwatch-ui unit tests.
- The NSIS installer was built successfully but not executed as part of
  verification.

## Layout

```
src/
  App.tsx                 state, data loading, tab/range wiring, restart flow
  types.ts                DTOs mirrored from src-tauri/src/dto.rs
  lib/
    backend.ts            invoke/listen wrappers
    errors.ts             unknown-error -> display string helper
    format.ts             number/speed/time formatting
    scale.ts              niceCeil axis scaling
    rows.ts               unified rows, filtering, sorting, shares
    series.ts             live chart geometry + smoothing
    history.ts            timeline grouping into hour/day bars
    iconCache.ts          per-exe icon cache + in-flight dedupe + reset
    mockBackend.ts        browser-preview backend (live / ?preview=history)
  hooks/                  useElementWidth, useAppIcons
  components/             Header, AdminNotice, SettingsModal, KpiCards,
                          LiveChart, HistoryChart, AppTable, AppIcon, ...
src-tauri/
  src/lib.rs              tray, single instance, flags, window lifecycle, ticker
  src/state.rs            AppState, speed ring, tick accumulator
  src/commands.rs         Tauri commands over monitor-core (+ settings/storage)
  src/dto.rs              JSON DTOs + range parsing + error mapping
  src/flags.rs            --minimized / --wait-for-pid parsing
  src/tray.rs             tooltip formatting + tray visibility rules
  src/elevate.rs          admin check, --wait-for-pid wait, runas relaunch
  src/autostart.rs        schtasks NetWatchAutostart create/delete/query
```
