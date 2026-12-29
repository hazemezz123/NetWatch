<div align="center">
  <img src="apps/netwatch-ui/src-tauri/icons/128x128.png" width="112" height="112" alt="NetWatch app icon">
  <h1>NetWatch</h1>
  <p><strong>See which Windows app is using your network — live, per process, with history that survives reboots.</strong></p>
  <p>
    <a href="https://github.com/hazemezz123/NetWatch/releases/latest"><img src="https://img.shields.io/github/v/release/hazemezz123/NetWatch?style=flat-square&color=0ea5e9&label=release" alt="Latest release"></a>
    <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License: MIT OR Apache-2.0"></a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Platform: Windows 10 and 11">
    <img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%20v2%20%2B%20React-24C8DB?style=flat-square" alt="Built with Rust, Tauri v2, and React">
  </p>
  <p>
    <a href="#features">Features</a> ·
    <a href="#screenshots">Screenshots</a> ·
    <a href="#download-and-install">Download</a> ·
    <a href="#using-netwatch">Usage</a> ·
    <a href="#command-line-interface">CLI</a> ·
    <a href="#build-from-source">Build</a>
  </p>
</div>

![NetWatch live dashboard showing download/upload speeds and per-app traffic](docs/screenshots/live.png)

**NetWatch** is a native Windows network monitor that tells you **which executable is using your bandwidth**. It listens to Windows' built-in `Microsoft-Windows-Kernel-Network` ETW provider, attributes TCP/UDP traffic to the owning process, separates Internet traffic from local-network traffic, and shows it in a dark desktop dashboard with a tray icon and a terminal companion.

Live traffic is kept in memory for a 1-second rolling view. Totals are flushed to a local SQLite database in hourly buckets, so you can come back later and see usage for **Today**, **7 Days**, **30 Days**, or **All Time** — even without Administrator rights.

There is no packet capture, no proxy, no driver to install, no account, and no cloud service. Everything stays on your PC.

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Download and install](#download-and-install)
- [Using NetWatch](#using-netwatch)
- [Command-line interface](#command-line-interface)
- [Privacy and data](#privacy-and-data)
- [Architecture](#architecture)
- [Build from source](#build-from-source)
- [Testing and verification](#testing-and-verification)
- [Troubleshooting](#troubleshooting)
- [Project layout](#project-layout)
- [Contributing](#contributing)
- [License](#license)
- [Acknowledgments](#acknowledgments)

## Features

- **Per-app attribution, not just adapter totals.** Every row is an executable (for example `chrome.exe`, `Code.exe`, `Spotify.exe`). Processes that share the same executable path are grouped into one app.
- **Download and upload, separately.** See live speed in each direction and cumulative bytes for the session or the selected history range.
- **Internet vs local traffic.** Remote endpoints on loopback, private, link-local, multicast, broadcast, or unspecified addresses are counted as **Local**; everything else is **Internet**. Toggle **Show local-only apps** to see LAN and loopback-only programs.
- **Live dashboard.** Updates once per second with a 60-second throughput chart, download/upload KPIs, peak speeds in the last 60 seconds, session Internet/local totals, and a sortable, searchable application table.
- **History that persists.** Hourly totals are stored in SQLite and charted by hour for **Today** or by day for **7 Days**, **30 Days**, and **All Time**, alongside per-app totals for each range.
- **Works without elevation for history.** A non-elevated launch opens in **History Only** mode with full access to recorded usage. One click on **Restart as Administrator** relaunches through UAC for live capture.
- **Lives in the tray.** Closing the window destroys the WebView2 instance and releases its memory while capture continues. Left-click the tray icon or choose **Open NetWatch** to recreate the window. The tray tooltip shows live speeds or `NetWatch (History Only)`.
- **Single instance.** Launching NetWatch again — from a shortcut or the installer — surfaces the running window instead of starting a second monitor.
- **Start with Windows, no UAC prompt at sign-in.** Settings can register a per-user logon scheduled task that launches NetWatch elevated and minimized to the tray. This requires the app to be running as Administrator to change.
- **Settings built in.** View the real database path and on-disk size, open the data folder in Explorer, and clear all history (rows, cached icons, `VACUUM`, WAL truncate) with an inline confirmation.
- **Terminal companion.** `monitor-cli` offers a live per-app table (elevated) and printable history reports (no elevation) over the same database.
- **Small footprint.** The v1.0.0 installer is **2.94 MiB** and the portable executable is **10.95 MiB**. A tray-only `--minimized` start used about **23 MB** of working set with no WebView2 process during release verification.

## Screenshots

| History | History Only |
| --- | --- |
| ![History view with timeline chart and per-app totals](docs/screenshots/history.png) | ![History Only mode with an elevated-restart banner](docs/screenshots/history-only.png) |
| **History view** — Today, 7 Days, 30 Days, and All Time with an interactive timeline and sortable app table. | **History Only** — non-elevated sessions still show recorded history and offer a UAC restart for live capture. |

![Settings modal showing Start with Windows, database details, Open Folder, and Clear History](docs/screenshots/settings.png)

<sub>Screenshots use the built-in browser preview fixture (`bun run dev`) and sample data. The desktop app renders the same React UI with real ETW and SQLite data.</sub>

## Download and install

Get the latest build from the [**Releases page**](https://github.com/hazemezz123/NetWatch/releases/latest). The v1.0.0 release contains:

| Asset | Size | What it is |
| --- | ---: | --- |
| [`NetWatch_1.0.0_x64-setup.exe`](https://github.com/hazemezz123/NetWatch/releases/download/v1.0.0/NetWatch_1.0.0_x64-setup.exe) | 3,085,531 bytes | Per-user NSIS installer (`installMode: currentUser`): no Administrator prompt to install, per-user Start Menu shortcut, and an uninstaller. |
| [`NetWatch-1.0.0-x64-portable.exe`](https://github.com/hazemezz123/NetWatch/releases/download/v1.0.0/NetWatch-1.0.0-x64-portable.exe) | 11,486,720 bytes | Stand-alone release executable. Run it directly from any folder without installing. It still keeps its database in `%LOCALAPPDATA%\NetWatch`. |
| [`SHA256SUMS.txt`](https://github.com/hazemezz123/NetWatch/releases/download/v1.0.0/SHA256SUMS.txt) | 193 bytes | SHA-256 checksums for both binaries. |

### Requirements

- **Windows 10 or 11, 64-bit.** Published builds target x64 Windows.
- **WebView2 Runtime.** Preinstalled on Windows 11 and most up-to-date Windows 10 systems; the installer for Windows 10 ships with Microsoft Edge.
- **Administrator rights for live capture.** History and normal browsing work as a standard user. Creating or removing the startup task also requires elevation.

### Install

1. Download `NetWatch_1.0.0_x64-setup.exe` and run it. Installation is per-user and does not need an Administrator prompt.
2. Start **NetWatch** from the Start Menu.
   - If Windows starts it non-elevated, it opens in **History Only** mode. Click **Restart as Administrator** in the amber banner (or in the tray menu) and accept the UAC prompt to enable live capture.
   - If you want live capture immediately, right-click the executable (or shortcut) and choose **Run as administrator**.
3. Recording begins as soon as a live session starts. Totals are flushed every 15 seconds and once more on a clean exit.

### Portable executable

Download `NetWatch-1.0.0-x64-portable.exe`, move it wherever you like, and run it. No installer is needed. The database remains in `%LOCALAPPDATA%\NetWatch\usage.db`, and the autostart task always points at the executable's current path — re-toggle **Start with Windows** if you move the file.

> **Unsigned builds.** NetWatch is not code-signed. Windows SmartScreen may show *"Windows protected your PC"*; choose **More info → Run anyway** if you trust the release, or [build it yourself](#build-from-source). You can verify the downloads before running them.

### Verify downloads

In PowerShell, from the folder containing the downloaded files:

```powershell
Get-FileHash .\NetWatch_1.0.0_x64-setup.exe -Algorithm SHA256
Get-FileHash .\NetWatch-1.0.0-x64-portable.exe -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

Each computed hash should match the corresponding line in `SHA256SUMS.txt`.

## Using NetWatch

### Live vs History Only

| Mode | How it starts | Live tab | History tab | Tray tooltip |
| --- | --- | --- | --- | --- |
| **Live** | Elevated: *Run as administrator*, **Restart as Administrator**, or the `NetWatchAutostart` task | Capturing via ETW | Available | `NetWatch — ↓ 1.42 MB/s  ↑ 84 KB/s` |
| **History Only** | Any normal, non-elevated launch | Explains why capture is unavailable and links to History | Available | `NetWatch (History Only)` |

Even when live capture cannot start, the History tab remains usable. ETW session startup failures are shown in the app instead of blocking startup.

### First run

1. Launch NetWatch.
   - An elevated launch opens on the **Live** tab and immediately begins capturing.
   - A non-elevated launch opens on **History** with an amber **History Only** banner.
2. To enable live capture, click **Restart as Administrator** in the banner or the tray menu and accept the UAC prompt.
   - **Accepted:** the old instance stops capture, performs a final SQLite flush, and exits; the elevated copy starts capturing and opens the window.
   - **Cancelled:** nothing changes, the current instance keeps running, and the banner reports that the restart was cancelled.
3. Browse the **Live** tab for current activity, or switch to **History** to review recorded usage.

### Live tab

- **KPI cards:** Download Speed, Upload Speed, and Session Internet (with local traffic in the subtitle). Peak download/upload speeds cover the last 60 seconds.
- **Throughput chart:** rolling 60-second chart for Internet download and upload.
- **Applications table:** one row per executable, showing current **Down** and **Up** speed, cumulative **Total Internet** with a relative-share bar, and cumulative **Local** bytes. Sort by any column, search by app name or path, or filter to **Show local-only apps**.
- App icons are extracted from the executable the first time it is flushed and cached in the database; when no icon is available, the UI shows a monogram tile.

Session totals on the Live tab reset when live capture restarts. History totals persist across restarts.

### History tab

- Choose **Today** (hourly bars), **7 Days**, **30 Days**, or **All Time** (daily bars).
- Hover the timeline to inspect Internet download/upload totals for an hour or day.
- KPI cards summarize total Internet, active apps, top consumer, and local traffic for the selected range.
- The application table shows Internet down/up, total Internet, and total local bytes for the range, with the same search, local-only filter, and sorting controls.

### Settings

Open Settings with the gear icon in the header. Every open reloads fresh data from the backend.

- **Startup → Start with Windows.** Creates or removes the per-user scheduled task `NetWatchAutostart`:
  ```text
  schtasks /Create /TN NetWatchAutostart /TR "\"<current NetWatch exe>\" --minimized" /SC ONLOGON /RL HIGHEST /F
  ```
  Because the task runs with highest privileges, sign-in starts NetWatch elevated, minimized to the tray, with live capture active and **no UAC prompt**. The switch is disabled with *"Requires Administrator privileges to modify"* when NetWatch is not running as Administrator.
- **Storage.** Shows the active database path and its total on-disk size (main `.db` plus `-wal` and `-shm` sidecars).
  - **Open Folder** creates the data directory if needed and opens it in Explorer.
  - **Clear History** uses an inline two-step confirmation. It deletes every row from `usage_hourly` and `apps` (including cached icons) in one transaction, runs `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)`, refreshes the displayed size, clears the in-memory icon cache, and reloads the History view.

### Tray and window lifecycle

- Closing the window with **X** destroys the window and its WebView2 process; the tray icon and any live capture keep running in the background.
- **Left-click** the tray icon, double-click it, or choose **Open NetWatch** to show the window. If it was closed, it is recreated from the configuration.
- The tray tooltip updates every second while live and shows current download/upload speed.
- The tray menu contains **Open NetWatch**, **Restart as Administrator** (only when not live and not elevated), a separator, and **Quit**.
- **Quit** stops ETW capture, performs the final SQLite flush, and exits the process.
- NetWatch allows only one instance. Starting it again forwards to the running copy, which shows/focuses its window (recreating it if necessary); the second process exits.

### Launch flags

| Flag | Effect |
| --- | --- |
| `--minimized` | Start in the tray only. No window or WebView2 process is created until you open NetWatch from the tray. The autostart task uses this flag. |
| `--wait-for-pid <pid>` | Internal handoff flag: wait up to 5 seconds for process `<pid>` to exit before claiming the single-instance lock. Used by **Restart as Administrator** so the elevated copy does not collide with the exiting original. |

## Command-line interface

`monitor-cli` is a small terminal companion built on the same `monitor-core` engine and database as the desktop app. Build it from the repository root:

```powershell
cargo build --release -p monitor-cli
# -> target\release\monitor-cli.exe
```

Run `monitor-cli.exe` from any terminal:

```text
Usage:
  monitor-cli                                         live per-app table (requires Administrator)
  monitor-cli --history <today|7d|30d|all>            recorded usage history (no Administrator required)
```

| Command | What it does |
| --- | --- |
| `monitor-cli.exe` | Opens live ETW capture in an elevated terminal and refreshes a table once per second: top 15 apps by current Internet speed with Down/Up speed, total Internet bytes, and total Local bytes, plus a totals row. Press `Ctrl+C` to stop; ETW is cleaned up and pending totals are flushed. |
| `monitor-cli.exe --history today` | Prints per-app history for today since local midnight. |
| `monitor-cli.exe --history 7d` | Prints per-app history for today plus the previous six local calendar days. |
| `monitor-cli.exe --history 30d` | Prints per-app history for today plus the previous 29 local calendar days. |
| `monitor-cli.exe --history all` | Prints all recorded history. |
| `monitor-cli.exe --help` | Prints usage. |

History output is sorted by total Internet bytes descending and needs no elevation:

```text
NetWatch usage history - Today

App Name                     Icon    Internet Down    Internet Up   Total Internet    Total Local
-------------------------------------------------------------------------------------------------
chrome.exe                   [icon]      104.56 MB        8.85 MB        113.41 MB        4.40 MB
Code.exe                     [icon]       12.30 MB        1.20 MB         13.50 MB      892.00 KB
Spotify.exe                  [icon]        8.10 MB      640.00 KB          8.74 MB       12.00 KB
Discord.exe                  [icon]        4.25 MB      912.00 KB          5.16 MB       48.00 KB
explorer.exe                 [icon]            0 B            0 B              0 B        2.10 MB

TOTAL Internet: 140.89 MB (Down 129.21 MB / Up 11.58 MB)   Local: 7.42 MB   | Apps: 5
```

**Notes**

- The CLI and desktop app share `%LOCALAPPDATA%\NetWatch\usage.db`. Running `--history` while NetWatch is capturing is safe (WAL mode plus a busy timeout).
- Run **either** the desktop live capture **or** `monitor-cli` live capture at a time. Both own the ETW session `NetWatchEtwSession`; a newly started live monitor stops and replaces the previous session.

## Privacy and data

NetWatch is local-first. The application does not include telemetry, analytics, ads, update pings, or cloud sync, and it makes no network connections of its own to report usage.

| Data | Stored? | Details |
| --- | --- | --- |
| App identity | Yes | Display name (executable file name), normalized lowercase executable path, cached PNG icon, first/last seen timestamps |
| Hourly counters | Yes | Per app and per hour: Internet received/sent bytes and local received/sent bytes |
| Packet contents, URLs, DNS names, remote IPs, ports | No | Capture reads the PID, transfer size, and addresses to attribute and classify traffic; only byte counters and app identity are persisted |
| Telemetry or uploaded data | No | Nothing leaves the machine |

- **Database location:** `%LOCALAPPDATA%\NetWatch\usage.db` (plus `-wal` and `-shm` sidecars while open). The parent folder is created automatically.
- **Schema:** `apps` holds one row per executable with its cached icon; `usage_hourly` holds cumulative byte counters keyed by `(app_id, bucket_ts)` where `bucket_ts` is the start of an hourly bucket.
- **Retention:** history is kept until you clear it. Use **Settings → Clear History** or delete `%LOCALAPPDATA%\NetWatch` after quitting NetWatch and any CLI monitor. Uninstalling the app does not automatically erase this folder.
- **Fallback:** if the desktop app cannot open the default database, it logs the error and starts with an in-memory history store so the window can still open. In-memory data is not written to disk.

## Architecture

```mermaid
flowchart TB
    ETW["Kernel-Network ETW"] --> CORE["monitor-core"]
    CORE -->|"1 s snapshots"| UI["Desktop UI"]
    CORE -->|"15 s + final flush"| DB[("SQLite usage.db")]
    DB -->|"history queries"| UI
    CORE -->|"live table"| CLI["monitor-cli"]
    DB -->|"history queries"| CLI
```

The desktop UI is the Tauri v2 + React application; the component details are below.

| Component | Responsibility |
| --- | --- |
| `crates/monitor-core` | Rust library: real-time ETW capture, process resolution, local/Internet classification, in-memory aggregation with interval speeds, icon extraction, SQLite schema and queries, background flusher |
| `apps/netwatch-ui/src-tauri` | Tauri v2 desktop backend: IPC commands, 1-second `traffic-tick` events, tray icon and menu, single-instance handling, launch flags, UAC restart handoff, scheduled-task autostart |
| `apps/netwatch-ui/src` | React 19 + TypeScript + Tailwind CSS v4 interface: Live and History views, custom SVG charts, sortable/filterable tables, Settings modal, browser preview fixture |
| `crates/monitor-cli` | Terminal live table and history reports over the same core library and database |

### How capture works

1. **ETW session.** `NetworkMonitor` starts a real-time ETW session named `NetWatchEtwSession` using [`ferrisetw`](https://crates.io/crates/ferrisetw). It subscribes to the `Microsoft-Windows-Kernel-Network` provider for IPv4 and IPv6 keywords at verbose level. Send/receive events for TCP and UDP are decoded (event IDs 10/11, 26/27, 42/43, 58/59, with opcode/name fallbacks). Before starting, any stale session with the same name left by an earlier crash is stopped.
2. **Process attribution.** Each event's payload PID (falling back to the ETW header PID) is resolved through `sysinfo` to an executable path, cached per PID. PIDs 0/4 appear as `System`; an unresolvable PID appears as `Unknown (PID n)`. Traffic is keyed by lowercased executable path, so multiple processes from the same executable combine into one app row.
3. **Local vs Internet.** The remote address is classified by `monitor-core::filter::classify`:
   - **Local:** IPv4 loopback `127.0.0.0/8`, private `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, link-local `169.254.0.0/16`, multicast, broadcast, unspecified; IPv6 loopback, unspecified, unique-local `fc00::/7`, link-local `fe80::/10`, and multicast. IPv4-mapped IPv6 addresses use the IPv4 rules.
   - **Internet:** every other address.
4. **Aggregation.** Per-app counters track cumulative Internet/local bytes in each direction and pending deltas. Snapshots compute interval speeds from cumulative Internet counters for the 1-second UI ticker; the desktop and CLI each group apps for display.
5. **Persistence.** A dedicated flusher thread drains pending deltas every 15 seconds and on shutdown, upserting hourly buckets in a single SQLite transaction. If a flush fails, deltas are restored to the aggregator and retried on the next flush. Icons are extracted lazily on first flush and stored as PNG blobs. SQLite runs in WAL mode with `synchronous=NORMAL`, foreign keys on, and a 5-second busy timeout.
6. **Presentation.** The Tauri backend emits `traffic-tick` events every second while live. History and settings are loaded on demand through Tauri commands. The frontend has no charting library — charts and tables are custom React/SVG components.

> Byte counts reflect the transfer sizes reported by the Kernel-Network ETW send/receive events for TCP and UDP, not raw packet-capture or adapter-level byte counters. Protocols or traffic that do not produce these events are not represented.

## Build from source

### Prerequisites

- Windows 10/11 x64.
- [Rust](https://rustup.rs/) stable toolchain with the MSVC target (the workspace uses edition 2024).
- [Bun](https://bun.sh/) 1.x. The Tauri CLI is a local dev dependency, so no global Tauri install is required.
- Tauri v2 Windows prerequisites: Microsoft C++ Build Tools and the WebView2 Runtime. The first bundling run downloads the NSIS tooling automatically.
- An internet connection for the first dependency install.

### Clone and install frontend dependencies

```powershell
git clone https://github.com/hazemezz123/NetWatch.git
cd NetWatch
cd apps\netwatch-ui
bun install
```

### Run in development

```powershell
# From apps\netwatch-ui
bun run tauri dev
```

A normal terminal launches the app in **History Only** mode. To develop live capture, run the same command from an elevated (Run as Administrator) terminal.

For UI-only work without Rust or WebView2:

```powershell
# From apps\netwatch-ui
bun run dev
```

This serves `http://127.0.0.1:1420/` with a deterministic in-browser mock backend. Append `?preview=history` to preview the non-elevated History Only state, including the disabled startup switch and the UAC-cancel restart path. Real desktop runs never use the mock backend.

### Build the desktop app

```powershell
# From apps\netwatch-ui
bun run tauri build
```

Outputs (relative to the repository root):

| Output | Size at v1.0.0 |
| --- | ---: |
| `target\release\netwatch-ui.exe` | 11,486,720 bytes (10.95 MiB) — portable release executable |
| `target\release\bundle\nsis\NetWatch_1.0.0_x64-setup.exe` | 3,085,531 bytes (2.94 MiB) — NSIS installer |

The workspace release profile uses `lto = "thin"`, `codegen-units = 1`, `strip = true`, and `opt-level = 3`. For a debug build with the frontend embedded, use `bun run tauri build --debug --no-bundle` from `apps\netwatch-ui`.

### Build the CLI

```powershell
# From the repository root
cargo build --release -p monitor-cli
# -> target\release\monitor-cli.exe
```

### Run the checks

```powershell
# From the repository root
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets
cargo test --workspace
```

```powershell
# From apps\netwatch-ui
bun test
bun run typecheck
bun run build
```

More desktop-specific details and implementation notes live in [`apps/netwatch-ui/README.md`](apps/netwatch-ui/README.md).

## Testing and verification

At v1.0.0:

- **Rust:** `cargo fmt --all -- --check`, `cargo check --workspace`, and `cargo clippy --workspace --all-targets` (no warnings) are clean. `cargo test --workspace` passes **108 tests**: 55 in `monitor-core`, 8 in `monitor-cli`, and 45 in `netwatch-ui`.
- **Frontend:** `bun test` passes **53 tests** across 7 files; `bun run typecheck` and `bun run build` succeed.
- **Coverage highlights:** unit tests cover ETW event classification and endpoint rules, IP scope classification, process metadata, speed aggregation, icon encoding, SQLite storage/flush/clear/vacuum behavior, CLI formatting and argument handling, Tauri DTO/command helpers, launch flags, tray tooltip/menu rules, elevation argument/result handling, autostart `schtasks` argument/error mapping, and frontend formatting, row filtering/sorting, timeline grouping, chart geometry, icon caching, and error messages.
- **UI flows:** browser-preview checks exercised the Settings modal (admin toggle, Clear History confirmation with database-size shrink and History reload), the non-admin disabled startup toggle, and the restart-cancelled message.
- **Release runtime:** a release-profile build verified `--minimized` tray-only startup (no window or WebView2 process, about 23 MB working set), single-instance handoff surfacing the window, window close leaving the tray process alive, and relaunch recreating the window. These lifecycle checks ran with an isolated bundle identifier; the shipping v1.0.0 artifacts were then rebuilt with `com.netwatch.app`.
- **Not exercised in the build environment:** the build machine had no elevated interactive session, so the real UAC prompt/handoff, creating the `/RL HIGHEST` logon task, live ETW capture from the final release executable, and running the NSIS installer were not tested end-to-end there. Their pure logic is covered by the unit tests above. See [`apps/netwatch-ui/README.md`](apps/netwatch-ui/README.md#verification-notes-phase-4) for details.

## Troubleshooting

**The app says History Only and Live capture is unavailable.**
Live ETW capture needs an elevated token. Click **Restart as Administrator** in the banner or tray menu and accept UAC, or right-click `netwatch-ui.exe` and choose **Run as administrator**. If you cancel UAC, the existing instance stays open. If you are already elevated and see a live-capture error, another monitor may have replaced the ETW session; quit other NetWatch live monitors and use **Quit** / relaunch to restart capture.

**Start with Windows is greyed out.**
The startup task has `/RL HIGHEST`, so it can only be created or removed from an elevated session. Run NetWatch as Administrator and reopen Settings. The task is named `NetWatchAutostart` in Windows Task Scheduler.

**History is empty after a fresh install.**
History is recorded only while a live session is running (desktop elevated or `monitor-cli` from an elevated terminal). Start live capture, generate some traffic, wait at least 15 seconds or quit cleanly, then check History again. Both the desktop app and CLI use `%LOCALAPPDATA%\NetWatch\usage.db`.

**Live numbers differ from Task Manager or my router.**
NetWatch counts ETW-reported TCP/UDP send/receive sizes, attributes traffic to the owning PID/executable, and separates local-network bytes from Internet bytes. Task Manager, adapter counters, and router statistics use different vantage points and may include headers, retransmissions, or protocols NetWatch does not attribute. Also check that the **Local** column or **Show local-only apps** filter is not hiding what you expect.

**The Live tab stopped updating after I started the CLI live monitor (or vice versa).**
Both live monitors use the ETW session name `NetWatchEtwSession`; starting one stops the other. Run only one live monitor at a time. `--history` queries are read-only and safe to run alongside the desktop app.

**Launching NetWatch again seems to do nothing.**
That is the single-instance behavior. The new process hands off to the running copy, which should show or recreate its window. If the running copy was started with `--minimized`, look for the tray icon — Windows 11 may place new tray icons in the hidden-icons overflow menu. Choose **Open NetWatch** from the tray menu.

**SmartScreen or antivirus warns about the download.**
The binaries are unsigned. Verify the SHA-256 hashes against `SHA256SUMS.txt`, or build from source with the steps above.

**I moved the portable executable and autostart stopped working.**
The `NetWatchAutostart` task stores the absolute executable path. Run the moved executable as Administrator and toggle **Start with Windows** off and on again, or update the task's action in Task Scheduler.

## Project layout

```text
.
├── apps/
│   └── netwatch-ui/              Tauri v2 + React desktop app
│       ├── src/                  React UI, hooks, chart/table helpers, mock preview backend
│       ├── src-tauri/            Rust backend: commands, tray, flags, elevation, autostart
│       ├── README.md             Detailed desktop notes, build details, verification notes
│       ├── package.json          Frontend scripts and Tauri CLI dependency
│       └── vite.config.ts        Vite + Tailwind CSS setup
├── crates/
│   ├── monitor-core/             ETW capture, classification, aggregation, icons, SQLite history
│   └── monitor-cli/              Terminal live monitor and history reports
├── docs/screenshots/             Screenshots used in this README
├── Cargo.toml                    Cargo workspace, shared dependencies, release profile
├── Cargo.lock                    Locked Rust dependency graph
├── LICENSE-MIT                   MIT license text
├── LICENSE-APACHE                Apache License 2.0 text
└── README.md
```

## Contributing

Issues and pull requests are welcome.

- Search existing issues before opening a new one.
- For bugs, include your Windows version, how you ran NetWatch (installer, portable, or dev build), whether it was elevated, and the exact error text or steps to reproduce.
- Before opening a pull request, run the Rust and frontend checks listed under [Build from source](#build-from-source) and keep changes focused.
- Please do not include personal network traces, executable paths you consider sensitive, or database files in reports unless necessary.

## License

NetWatch is dual-licensed under either of:

- **MIT License** — see [`LICENSE-MIT`](LICENSE-MIT)
- **Apache License, Version 2.0** — see [`LICENSE-APACHE`](LICENSE-APACHE)

at your option. Third-party dependencies remain under their own licenses.

## Acknowledgments

NetWatch is built with the help of these open-source projects and platform APIs:

- [Rust](https://www.rust-lang.org/), [Tauri v2](https://tauri.app/), [React](https://react.dev/), [TypeScript](https://www.typescriptlang.org/), [Vite](https://vite.dev/), [Tailwind CSS](https://tailwindcss.com/), and [Bun](https://bun.sh/)
- [`ferrisetw`](https://crates.io/crates/ferrisetw) for ETW tracing, [`rusqlite`](https://crates.io/crates/rusqlite) for SQLite, [`sysinfo`](https://crates.io/crates/sysinfo) for process metadata, and [`windows-sys`](https://crates.io/crates/windows-sys) for Win32 APIs
- Windows ETW provider `Microsoft-Windows-Kernel-Network`

Windows is a trademark of Microsoft Corporation. NetWatch is an independent project and is not affiliated with or endorsed by Microsoft.
