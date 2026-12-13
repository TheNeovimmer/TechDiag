<div align="center">

# TechDiag

**Portable hardware & software diagnostics for SAV technicians.**

Deterministic checks detect the problems · a safe, coded fix catalog repairs the common ones ·
an AI provider you choose only *explains* the findings.

`English 🇬🇧 first` · `Français 🇫🇷 second` · `Windows first, Linux probing included`

![license](https://img.shields.io/badge/license-MIT-green)
![platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue)
![database](https://img.shields.io/badge/database-SQLite%20(bundled)-lightgrey)
![language](https://img.shields.io/badge/built%20with-Rust-orange)

</div>

---

## Why TechDiag

SAV work needs tools that are **fast, honest, and safe on client machines**:

- **Deterministic first** — diagnosis is done by testable Rust rules, not by hoping an LLM guesses right.
- **AI explains, never executes** — the model summarizes findings and ranks actions. It cannot run commands, invent fixes, or touch the system.
- **Safe fixes only** — every repair is a coded catalog entry with confirmation, risk level, audit log, and (on Windows L2 fixes) a restore-point request first.
- **Portable by design** — one folder, one binary, no installer, nothing installed system-wide. Carry it on a USB key to any client PC.
- **Bilingual from day one** — English (default) and French, switchable at any time. The database stores finding *codes*, so any past report can be regenerated in the other language.

## Features

| Area | What it does |
|---|---|
| 🔍 **Full diagnostic scan** | Hardware inventory, device errors, driver gaps, pending updates, failed services, system errors, disk/RAM/battery health, Defender status → coded findings + deterministic 0–100 health score |
| 🗄️ **SQLite history** | Every run, finding, AI explanation and applied fix is stored per machine — before/after proof for SAV work |
| 🌍 **English / Français** | `--lang en\|fr` everywhere: CLI, reports, offline templates, and AI explanations |
| 🤖 **Your choice of AI** | OpenRouter (online, default today) or built-in offline templates |
| 🛠️ **Safe fix catalog** | 16 coded fixes (temp/DNS/service, OS + driver updates, SFC/DISM, Defender scan, network reset, journal vacuum, reboot, memory test, disk check, hog termination, package-cache clean, driver export) — confirmed by you, logged, honestly reported |
| 🧾 **SAV job workflow** | Customer / ticket / technician / serial / notes per scan, serial-based machine history, one-command backup, plain-language client report, automatic re-scan after fixes |
| 🖥️ **Optional egui GUI** | `cargo build --release --features gui` → `techdiag-gui.exe` sharing the same core, config and database |
| 🧭 **Repair guides** | Step-by-step hardware repair guides (safety → backup → isolate → replace → verify) in every affected report |
| 📄 **Client-ready reports** | Single-file HTML (inline CSS, no assets) + JSON export, generated next to the database |
| 🎒 **Truly portable** | Copy the folder anywhere (USB, Desktop…). Delete it to uninstall completely |

## Quick start

### Build (Windows — primary target)

```powershell
cargo build --release
# -> target\release\techdiag.exe
```

### Build the GUI too (optional, egui)

```powershell
cargo build --release --features gui
# -> target\release\techdiag-gui.exe  (copy next to techdiag.exe; same folder = same data)
```

### Build (Linux — development)

```bash
cargo build --release
# -> target/release/techdiag
```

### Run on any PC

1. Copy the resulting binary into a fresh folder — **that folder is the app**:

   ```
   TechDiag/
   ├─ techdiag.exe        ← the whole application
   ├─ config.toml         ← created on first run (language, AI provider, model)
   ├─ data/diagnose.db    ← created on first run (SQLite history)
   └─ reports/            ← created on first run (HTML + JSON reports)
   ```

2. Run it. First launch asks for language (English/Français) and AI provider.
3. Scan, review findings, apply fixes only after confirmation:

   ```powershell
   .\techdiag.exe scan
   .\techdiag.exe fixes
   .\techdiag.exe fix CLEAR_TEMP
   ```

No Rust, Python, .NET, or SQLite is needed on the target PC. Internet is required only for the OpenRouter explanation and for downloading OS updates/drivers — diagnostics and reports work fully offline (built-in templates).

> **Note:** the executable is unsigned, so Windows SmartScreen may warn on first launch (*More info → Run anyway*). A code-signing certificate is planned.

## Example output

```text
$ techdiag scan --lang en
Running diagnostic scan...
Saved to database (run #1)
AI unavailable (OPENROUTER_API_KEY environment variable is not set); using built-in offline templates.
Health score: 84/100
Findings: 3
[HIGH] SYSTEM_ERRORS_MANY - Many system errors in the last 7 days (186)
[LOW] BATTERY_LOW_HEALTH - Worn battery (health 65%)
[LOW] UPDATES_PENDING - 6 pending update(s) (pacman)
Scan complete.
HTML report: .\reports\EXAMPLE-PC-run1.html
JSON report: .\reports\EXAMPLE-PC-run1.json
```

## Commands

| Command | Description |
|---|---|
| `techdiag scan` | Full diagnostic → SQLite + HTML/JSON reports |
| `techdiag history` | List saved diagnostics |
| `techdiag report <id\|latest>` | Regenerate a saved report in en/fr (`--json` for JSON, `--client` for the plain-language client summary) |
| `techdiag backup` | Timestamped backup (database snapshot + reports + config) under `backups/` |
| `techdiag fixes` | List the safe fix catalog (marks fixes applicable to your latest run) |
| `techdiag fix <CODE>` | Apply a catalog fix — confirmation required unless `--yes` |
| `techdiag guide [CODE]` | Step-by-step hardware repair guide(s) for the latest run (safety → repair → verify) |
| `techdiag test` | Hardware tests: automatic checks + interactive technician prompts (screen, keyboard, audio, USB, webcam) |
| `techdiag ui` | Technician terminal UI: scan / guides / language toggle / quit |
| `techdiag config` | Show effective configuration (never secrets) |
| `techdiag help` | Show help in the selected language |

**Global options:** `--lang en|fr` · `--quick` (skip slow log/update checks) · `--no-ai` · `--provider <name>` · `--model <id>` · `--yes` · `--home <path>` · `--json` · `--rescan` (after a fix) · `--client` · job fields for scans: `--customer`, `--ticket`, `--tech`, `--serial`, `--notes`

## Configuration & AI providers

`config.toml` (created next to the executable on first run):

```toml
[app]
language = "en"            # "en" (first/default) or "fr"

[ai]
provider = "openrouter"    # "openrouter" | "template"
model    = "openai/gpt-4o-mini"   # any OpenRouter model id you choose
```

| Provider | Mode | Status |
|---|---|---|
| `openrouter` | Online (OpenAI-compatible API) | ✅ Implemented (default) |
| `template` | Built-in offline explanations (en/fr) | ✅ Always available fallback |

Set your OpenRouter key in the environment — **never** in `config.toml`, the database, or reports:

```powershell
# Windows PowerShell (current session)
$env:OPENROUTER_API_KEY = "sk-or-..."
```

```bash
# Linux / macOS
export OPENROUTER_API_KEY="sk-or-..."
```

**Privacy:** only sanitized finding codes, severities and generic parameters are sent to an online provider. Serial numbers, hostnames, usernames and file paths are stripped before sending. Without a key or network, TechDiag automatically falls back to the built-in localized templates.

## What it detects

| Area | Windows | Linux | Example finding codes |
|---|---|---|---|
| Devices & drivers | ✅ CIM + `Get-PnpDevice` problem codes | ✅ PCI devices with no kernel driver bound | `DEVICE_PROBLEM`, `DRIVER_NO_MODULE` |
| Pending updates | ✅ Windows Update (COM) | ✅ apt / pacman / dnf / zypper detection | `UPDATES_PENDING` |
| Services & errors | ✅ Stopped auto-services, Event Log (7 days) | ✅ `systemctl --failed`, `journalctl` errors | `FAILED_SERVICE`, `SYSTEM_ERRORS_MANY` |
| Disk | ✅ Usage + Storage health | ✅ Usage + `smartctl` where available | `DISK_HIGH_USAGE`, `DISK_CRITICAL_USAGE`, `SMART_UNHEALTHY` |
| RAM / CPU | ✅ Totals, pressure, uptime | ✅ `/proc` memory, load average, uptime | `LOW_TOTAL_RAM`, `RAM_PRESSURE`, `LOAD_HIGH`, `LONG_UPTIME` |
| Battery | ✅ Charge % | ✅ Charge % + wear (design vs full capacity) | `BATTERY_LOW_HEALTH`, `BATTERY_SEVERE_WEAR` |
| Security posture | ✅ Defender realtime + signature age | — | `DEFENDER_DISABLED`, `DEFENDER_STALE` |
| Windows activation | ✅ License status via CIM | — | `WINDOWS_NOT_ACTIVATED` |
| Crashes & boot | ✅ Minidump count/latest, boot duration (event 100), startup programs, pending-reboot markers | ✅ Crash/coredump dirs, `systemd-analyze` boot time + blame, `/run/reboot-required` | `BSOD_DUMPS_FOUND`, `SLOW_BOOT`, `STARTUP_MANY`, `REBOOT_PENDING` |
| Thermals & firmware age | ✅ ACPI thermal zones (best effort), BIOS release year | ✅ `sensors` max temp, DMI BIOS date | `OVERHEAT_RISK`, `BIOS_OLD` |
| GPU (NVIDIA/AMD/Intel) | ✅ `Win32_VideoController`: vendor, driver version/age, generic-driver fallback, status | ✅ `lspci -nnk` + `nvidia-smi`: vendor PCI IDs, bound module, generic framebuffer detection | `GPU_DRIVER_GENERIC`, `GPU_DRIVER_OLD` |
| Freezes & reliability | ✅ 30-day event counts: app hangs, Kernel-Power 41 dirty shutdowns, WHEA, Display TDR resets | ✅ Journal patterns: hung tasks/lockups, OOM-killer | `SYSTEM_FREEZES_SUSPECTED`, `UNEXPECTED_SHUTDOWNS`, `HARDWARE_ERRORS_WHEA`, `GPU_TDR_RESETS`, `OOM_KILLER` |
| Memory errors | ✅ Last Memory Diagnostic result + WHEA | ✅ ECC counters (EDAC) | `RAM_ERRORS_FOUND` |
| Fans / audio / mic / camera / displays / network | ✅ CIM + PnP enumeration per device class | ✅ hwmon fans, ALSA/PipeWire, V4L2, sysfs NICs | `FAN_NOT_SPINNING` (only if *every* fan is stopped under heat), `AUDIO_DEVICE_MISSING`, `MIC_DEVICE_MISSING`, `CAMERA_DEVICE_MISSING`, `DISPLAY_NOT_DETECTED` |
| Performance | ✅ Light CPU/RAM/disk benchmarks + regression vs this machine's previous scan, top-process hogs | ✅ Same benchmarks, `ps` top processes | `TOP_PROCESS_HOG`, `PERF_REGRESSION` |

Facts that cannot be measured on a given machine stay *unknown* — detectors stay silent instead of guessing. Software checks also cannot certify intermittent hardware faults (RAM errors, LCD cables, fans); those are reported as needing a manual technician test.

## Safe fix catalog (v0.1)

| Code | Risk | What it does | Reboot |
|---|---|---|---|
| `CLEAR_TEMP` | L1 — safe | Deletes system temp files older than 7 days (symlinks never followed; user documents untouched) | No |
| `FLUSH_DNS` | L1 — safe | Flushes the local DNS resolver cache | No |
| `RESTART_SERVICE` | L2 — confirm + admin | Restarts the service named by a `FAILED_SERVICE` finding; requests a Windows restore point first | No |
| `UPDATE_SYSTEM` | L2 — confirm + backup | Applies pending Windows Updates, or upgrades packages via apt/pacman/dnf/zypper on Linux | Possibly |
| `UPDATE_DRIVERS` | L2 — confirm + backup | Windows Update driver offers, or `fwupd` firmware updates on Linux | Possibly |
| `SFC_REPAIR` / `DISM_REPAIR` | L2 — confirm + admin | Windows system-file / component-store repair (DISM first, then SFC) | Possibly |
| `DEFENDER_SCAN` | L2 — confirm | Microsoft Defender quick scan via MpCmdRun (detections stay in Windows Security) | No |
| `NETWORK_RESET` | L1 — safe | Windows: DNS flush + winsock/IP reset · Linux: resolver flush | Possibly |
| `VACUUM_JOURNAL` | L1 — safe | Linux: `journalctl --vacuum-time=7d` to reclaim disk space | No |
| `REBOOT_SYSTEM` | L2 — confirm | Reboots now (Windows: 60 s delay, cancel with `shutdown /a`) | Yes |
| `SCHEDULE_MEMTEST` | L2 — confirm | Windows Memory Diagnostic at next reboot (`mdsched`), or `memtester` on Linux | Yes |
| `CHECK_DISK` | L2 — confirm + admin | Windows `chkdsk /scan` of the system drive | No |
| `TERMINATE_HOG_PROCESS` | L2 — confirm | Stops the `TOP_PROCESS_HOG` process only after re-verifying PID + name | No |
| `CLEAR_PKG_CACHE` | L1 — safe | Linux package cache clean (pacman/apt/dnf) | No |
| `EXPORT_DRIVERS` | L1 — safe | Windows: `pnputil /export-driver` backup next to the reports | No |

Every fix is **coded, confirmed by the technician, audit-logged in SQLite, and verified/reported honestly** — failure is reported as failure. Hardware jobs (battery/disk replacement, BIOS updates) are *guided manual* instructions, never applied automatically. The AI may recommend catalog fixes; it can never invent or execute its own commands.

## How it works

```mermaid
flowchart LR
    A[Probe<br/>OS facts only] --> B[Detect<br/>pure Rust rules]
    B --> C[(SQLite history<br/>codes, not sentences)]
    C --> D[Explain<br/>OpenRouter / offline templates]
    C --> E[Report<br/>en/fr HTML + JSON]
    B --> F{Safe fix catalog}
    F -->|you confirm| G[Apply + audit log]
    G --> H[Re-check & report honest result]
```

Pipeline: **probe → detect → store → explain → (optional confirmed fix) → verify → report.**

## Project structure

```
.
├── Cargo.toml
├── locales/
│   ├── en.txt          # English strings (embedded in the binary)
│   └── fr.txt          # French strings — key parity enforced by test
├── src/
│   ├── main.rs         # CLI (scan / history / report / fixes / fix / config)
│   ├── probe.rs        # OS facts: Windows CIM/COM + Linux /proc, /sys, tools
│   ├── detect.rs       # Pure detection rules over probe facts
│   ├── model.rs        # Findings, severity, health score, fix catalog types
│   ├── db.rs           # SQLite (rusqlite, bundled) history & audit log
│   ├── ai.rs           # OpenRouter + offline template providers + sanitizer
│   ├── fixes.rs        # Safe fix execution (confirmation is enforced by CLI)
│   ├── guide.rs        # Step-by-step hardware repair guides (safety → repair → verify)
│   ├── ui.rs           # Technician terminal UI (ratatui)
│   ├── scan.rs         # Shared scan pipeline (CLI/TUI/GUI)
│   ├── hwtest.rs       # Automatic hardware-presence tests
│   ├── lib.rs          # Library root shared by all binaries
│   └── bin/
│       └── techdiag-gui.rs  # Optional egui GUI (--features gui)
│   ├── report.rs       # Single-file HTML reports in en/fr
│   ├── i18n.rs         # Embedded localization with English fallback
│   └── config.rs       # Project-folder config (first-run prompts, no secrets)
└── tests/
    └── cli.rs          # End-to-end CLI tests in isolated temp folders
```

## Development

```bash
cargo test        # unit tests + end-to-end CLI tests
cargo fmt --check
```

Current status: **32 unit tests + 5 end-to-end CLI tests passing; the egui GUI compiles (`cargo check --features gui`).** The Windows probing module (`#[cfg(windows)]`, PowerShell CIM/COM) is written for the Windows build and type-checks there; the core (detectors, DB, i18n, AI, reports, fixes) and the Linux probe are fully tested in CI-style local runs.

### Database schema (summary)

`machines` (identity per hostname/model/OS) → `runs` (timestamp, locale, health score, raw facts JSON) → `findings` (code, severity, params JSON) · `ai_explanations` (provider, model, locale, text) · `actions` (fix audit log).

## Roadmap

- [x] One-click application of pending OS/driver updates (restore point requested first on Windows)
- [x] Interactive hardware test wizard (`techdiag test`: screen, keyboard, audio, USB, webcam) recorded per run
- [x] BSOD/minidump detection, slow-boot + startup-program ranking, pending-reboot and thermal/BIOS-age checks
- [x] Step-by-step hardware repair guides in reports and via `techdiag guide`
- [x] Larger verified fix catalog (11 coded fixes); terminal UI (`techdiag ui`)
- [x] Graphical desktop GUI (egui, optional `--features gui` binary) over the same core
- [ ] Windows validation pass on real Windows 10/11 hardware (see checklist below) — Windows code paths are implemented but were developed on Linux
- [ ] Code-signing for the Windows binary (needs your certificate); optional installer
- [ ] More fault-injection tests and fix-catalog entries grown from real SAV cases

## Windows validation checklist (for the first real Windows test)

The Windows code paths are implemented but were developed on Linux — please run this pass on a Windows 10/11 PC and report anything unexpected:

- [ ] First launch: SmartScreen click-through, first-run language/provider prompts
- [ ] Clean machine scan: GPU detected with correct vendor (Intel/AMD/NVIDIA), no false `GPU_DRIVER_GENERIC`
- [ ] Broken-driver scenario: disable the GPU in Device Manager → expect `DEVICE_PROBLEM`/`GPU_DRIVER_GENERIC`; re-enable → expect clean
- [ ] Non-admin run: scan completes, advanced fields degrade to unknown instead of errors
- [ ] `UPDATE_DRIVERS` and `SFC_REPAIR` live runs (restore point created first)
- [ ] `SCHEDULE_MEMTEST` reboot-into-test round-trip; next scan reads the result
- [ ] `EXPORT_DRIVERS` creates the backup folder under `reports/`
- [ ] GUI binary launches, scan runs without freezing the window, EN/FR toggle works
- [ ] `backup` + `report latest --client` outputs look right

## FAQ

**Does the target PC need admin rights?**
Basic scan and reports work as a normal user. Advanced checks and fixes may need elevation — TechDiag degrades gracefully and tells you what could not be measured.

**What if there is no internet / no API key?**
Everything except the AI explanation still works. Built-in templates generate the explanation in English or French from the finding codes.

**How do I uninstall?**
Delete the folder. Nothing is installed system-wide (back up `data/` and `reports/` first if you need the history).

**How do I update the app?**
Replace the `.exe` in the folder. `config.toml`, `data/` and `reports/` are preserved.

**Can the AI fix any bug by itself?**
No — by design. The AI explains findings and can recommend catalog fixes; coded checks detect and repair, you confirm, and the result is verified and logged. This is deliberate: autonomous "fixes" are how client machines get broken.

## Contributing

Issues and pull requests are welcome. Please run `cargo test` and `cargo fmt --check` before submitting, keep new user-visible strings in **both** `locales/en.txt` and `locales/fr.txt` (key parity is tested), and never commit secrets, databases, or generated reports (see `.gitignore`).

## License

MIT — see `Cargo.toml`. Use it on your SAV bench, at client sites, wherever it helps.
