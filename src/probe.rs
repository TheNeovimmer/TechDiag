//! Platform probing: gather raw OS facts only (no interpretation here).
//! Windows is the primary target (PowerShell CIM + COM); Linux is fully
//! implemented from /proc, /sys and standard tools. Unknown facts stay
//! None/empty so detectors remain silent instead of guessing.
#[cfg(windows)]
use crate::model::DisplayInfo;
#[cfg(windows)]
use crate::model::ProblemDevice;
use crate::model::{
    BatteryInfo, BenchmarkInfo, DiskInfo, FanInfo, GpuInfo, NetworkInfo, ProcInfo, RawSystem,
};
#[cfg(windows)]
use serde_json::Value;
#[cfg(target_os = "linux")]
use std::time::SystemTime;

pub fn collect(quick: bool) -> RawSystem {
    #[allow(unused_mut)]
    let mut raw = {
        #[cfg(target_os = "linux")]
        {
            collect_linux(quick)
        }
        #[cfg(windows)]
        {
            collect_windows(quick)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            collect_generic()
        }
    };
    if !quick {
        raw.benchmarks = run_benchmarks();
    }
    raw
}

/// Light, safe benchmarks (indicative only; regression vs the machine's own
/// previous scan is the meaningful signal). Skipped in --quick mode.
fn run_benchmarks() -> BenchmarkInfo {
    use std::hint::black_box;
    use std::time::Instant;
    let mut bench = BenchmarkInfo::default();

    // CPU: fixed arithmetic workload.
    let iters: u64 = 30_000_000;
    let start = Instant::now();
    let mut acc: u64 = 0;
    for i in 0..iters {
        acc = acc.wrapping_add(i ^ (acc << 1)).rotate_left(3);
    }
    let cpu_secs = start.elapsed().as_secs_f64().max(0.001);
    bench.cpu_ops_per_sec = Some((iters as f64 / cpu_secs) as u64);
    black_box(acc);

    // RAM: copy a 64 MiB buffer repeatedly.
    let buf = vec![7u8; 64 * 1024 * 1024];
    let passes = 8u64;
    let start = Instant::now();
    let mut sum: u64 = 0;
    for _ in 0..passes {
        let copy = buf.clone();
        sum = sum.wrapping_add(copy[12345] as u64);
        black_box(&copy);
    }
    let ram_secs = start.elapsed().as_secs_f64().max(0.001);
    bench.ram_mb_per_sec = Some(((64 * passes) as f64 / ram_secs) as u64);
    black_box(sum);

    // Disk: write + read a 64 MiB temp file, always cleaned up.
    let path = std::env::temp_dir().join(format!("techdiag-bench-{}.bin", std::process::id()));
    let data = vec![0x5au8; 64 * 1024 * 1024];
    let start = Instant::now();
    let write_ok = std::fs::write(&path, &data).is_ok();
    let write_secs = start.elapsed().as_secs_f64().max(0.001);
    if write_ok {
        bench.disk_write_mb_per_sec = Some((64.0 / write_secs) as u64);
        let start = Instant::now();
        if let Ok(back) = std::fs::read(&path) {
            let read_secs = start.elapsed().as_secs_f64().max(0.001);
            bench.disk_read_mb_per_sec = Some((64.0 / read_secs) as u64);
            black_box(back.len());
        }
    }
    let _ = std::fs::remove_file(&path);
    bench
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

fn run_any_code(program: &str, args: &[&str]) -> Option<(i32, String)> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    Some((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
    ))
}

/// Reject OEM placeholder identifiers ("To be filled by OEM", etc.).
fn clean_id(v: Option<String>) -> Option<String> {
    let s = v?.trim().to_string();
    if s.is_empty() {
        return None;
    }
    let l = s.to_lowercase();
    for bad in [
        "to be filled",
        "default string",
        "not applicable",
        "not specified",
        "none",
        "unknown",
        "system serial number",
    ] {
        if l.contains(bad) {
            return None;
        }
    }
    Some(s)
}

fn read_trim(path: &str) -> Option<String> {
    let s = std::fs::read_to_string(path).ok()?;
    let t = s.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

fn has_cmd(name: &str) -> bool {
    // Minimal PATH lookup (std only).
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(name);
            if cand.is_file() {
                return true;
            }
            #[cfg(windows)]
            {
                if dir.join(format!("{name}.exe")).is_file() {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(not(any(target_os = "linux", windows)))]
fn collect_generic() -> RawSystem {
    RawSystem {
        hostname: std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .unwrap_or_else(|_| "unknown-pc".to_string()),
        os_name: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu_cores: std::thread::available_parallelism().ok().map(|n| n.get()),
        ..Default::default()
    }
}

// ---------------------------------------------------------------- Linux

#[cfg(target_os = "linux")]
fn collect_linux(quick: bool) -> RawSystem {
    let mut raw = RawSystem::default();
    raw.hostname = read_trim("/etc/hostname")
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown-pc".to_string());
    raw.arch = std::env::consts::ARCH.to_string();
    raw.cpu_cores = std::thread::available_parallelism().ok().map(|n| n.get());
    raw.machine_model = read_trim("/sys/class/dmi/id/product_name");
    raw.system_manufacturer = clean_id(read_trim("/sys/class/dmi/id/sys_vendor"));
    raw.serial_number = clean_id(read_trim("/sys/class/dmi/id/product_serial"));
    raw.is_virtual = linux_is_virtual();

    if let Some(text) = std::fs::read_to_string("/etc/os-release").ok() {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().trim_matches('"');
            match k {
                "PRETTY_NAME" => raw.os_name = v.to_string(),
                "VERSION_ID" => raw.os_version = v.to_string(),
                _ => {}
            }
        }
    }
    if raw.os_name.is_empty() {
        raw.os_name = "Linux".to_string();
    }

    if let Some(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo").ok() {
        for line in cpuinfo.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim() == "model name" {
                    raw.cpu_model = Some(v.trim().to_string());
                    break;
                }
            }
        }
    }
    if let Some(mem) = std::fs::read_to_string("/proc/meminfo").ok() {
        for line in mem.lines() {
            let mut parts = line.split_whitespace();
            match (parts.next(), parts.next()) {
                (Some("MemTotal:"), Some(v)) => {
                    raw.total_ram_mb = v.parse::<u64>().ok().map(|kb| kb / 1024)
                }
                (Some("MemAvailable:"), Some(v)) => {
                    raw.available_ram_mb = v.parse::<u64>().ok().map(|kb| kb / 1024)
                }
                _ => {}
            }
        }
    }
    if let Some(load) = read_trim("/proc/loadavg") {
        raw.load_1m = load.split_whitespace().next().and_then(|t| t.parse().ok());
    }
    if let Some(up) = read_trim("/proc/uptime") {
        raw.uptime_secs = up
            .split_whitespace()
            .next()
            .and_then(|t| t.parse::<f64>().ok())
            .map(|f| f as u64);
    }

    if let Some(df) = run("df", &["-P", "-k"]) {
        for line in df.lines().skip(1) {
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.len() < 6 {
                continue;
            }
            let total_mb = toks.get(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) / 1024;
            let free_mb = toks.get(3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) / 1024;
            if total_mb == 0 {
                continue;
            }
            raw.disks.push(DiskInfo {
                mount: toks[5..].join(" "),
                total_mb,
                free_mb,
                model: None,
            });
        }
    }

    // Battery via power_supply sysfs.
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("BAT") || name.to_lowercase().contains("battery")) {
                continue;
            }
            let base = format!("/sys/class/power_supply/{name}");
            let percent = read_trim(&format!("{base}/capacity")).and_then(|v| v.parse().ok());
            let full: Option<i64> = read_trim(&format!("{base}/energy_full"))
                .or_else(|| read_trim(&format!("{base}/charge_full")))
                .and_then(|v| v.parse().ok());
            let design: Option<i64> = read_trim(&format!("{base}/energy_full_design"))
                .or_else(|| read_trim(&format!("{base}/charge_full_design")))
                .and_then(|v| v.parse().ok());
            let health_pct = match (full, design) {
                (Some(f), Some(d)) if d > 0 => Some(f * 100 / d),
                _ => None,
            };
            let cycle_count = read_trim(&format!("{base}/charge_cycles"))
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|v| *v >= 0);
            raw.battery = Some(BatteryInfo {
                percent,
                health_pct,
                cycle_count,
            });
            break;
        }
    }

    (raw.driverless_devices, raw.gpus) = linux_pci_scan();

    if !quick {
        if has_cmd("systemctl") {
            if let Some(out) = run(
                "systemctl",
                &["--failed", "--no-legend", "--plain", "--no-pager"],
            ) {
                for line in out.lines() {
                    if let Some(first) = line.split_whitespace().next() {
                        let unit = first.trim_matches('●').trim();
                        if unit.ends_with(".service") || unit.ends_with(".mount") {
                            raw.failed_services.push(unit.to_string());
                        }
                    }
                }
            }
        }
        if has_cmd("journalctl") {
            if let Some(out) = run(
                "journalctl",
                &["--since", "7 days ago", "-p", "err", "--no-pager", "-q"],
            ) {
                // --no-pager output can be large; count without keeping it.
                raw.system_errors_7d = Some(out.lines().count() as i64);
            }
            // Freeze / OOM patterns over 30 days (journal grep; exit 1 = no matches).
            if let Some((_code, out)) = run_any_code(
                "journalctl",
                &[
                    "--since",
                    "30 days ago",
                    "-g",
                    "hung_task|soft lockup|hard lockup|watchdog: BUG",
                    "--no-pager",
                    "-q",
                ],
            ) {
                raw.hang_events_30d = Some(out.lines().count() as i64);
            }
            if let Some((_code, out)) = run_any_code(
                "journalctl",
                &[
                    "--since",
                    "30 days ago",
                    "-g",
                    "oom_killer|Out of memory: Kill process",
                    "--no-pager",
                    "-q",
                ],
            ) {
                raw.oom_kills_30d = Some(out.lines().count() as i64);
            }
        }
        if has_cmd("systemd-analyze") {
            if let Some(out) = run("systemd-analyze", &["blame"]) {
                for line in out.lines() {
                    let toks: Vec<&str> = line.split_whitespace().collect();
                    if toks.len() >= 2 && raw.startup_programs.len() < 50 {
                        raw.startup_programs.push(toks[1].to_string());
                    }
                }
            }
            if let Some(out) = run("systemd-analyze", &[]) {
                for line in out.lines() {
                    if let Some(rest) = line.strip_prefix("Startup finished in ") {
                        let num: String = rest
                            .chars()
                            .take_while(|c| c.is_ascii_digit() || *c == '.')
                            .collect();
                        if let Ok(secs) = num.parse::<f64>() {
                            raw.boot_time_secs = Some(secs as i64);
                        }
                    }
                }
            }
        }
    }

    let (mgr, updates) = linux_updates(quick);
    raw.pkg_manager = mgr;
    raw.pending_updates = updates;
    raw.smart_health = linux_smart_health();
    raw.pending_reboot = Some(std::path::Path::new("/run/reboot-required").exists());
    let (count, latest) = linux_crash_dumps();
    raw.crash_dumps_count = count;
    raw.crash_dump_latest = latest;
    raw.max_temp_c = linux_max_temp();
    raw.bios_age_years = linux_bios_age_years();
    raw.fans = linux_fans();
    (
        raw.audio_devices,
        raw.audio_known,
        raw.mic_devices,
        raw.mic_known,
    ) = linux_audio();
    (raw.camera_devices, raw.camera_known) = linux_cameras();
    raw.network_adapters = linux_network();
    raw.network_known = true;
    raw.top_processes = linux_top_processes();
    raw.ecc_errors = linux_ecc_errors();
    raw
}

#[cfg(target_os = "linux")]
fn linux_is_virtual() -> bool {
    if has_cmd("systemd-detect-virt") {
        if let Some(out) = run("systemd-detect-virt", &[]) {
            let v = out.trim().to_lowercase();
            if !v.is_empty() && v != "none" {
                return true;
            }
        }
    }
    let hay = format!(
        "{} {}",
        read_trim("/sys/class/dmi/id/sys_vendor").unwrap_or_default(),
        read_trim("/sys/class/dmi/id/product_name").unwrap_or_default()
    )
    .to_lowercase();
    [
        "virtualbox",
        "vmware",
        "qemu",
        "kvm",
        "bochs",
        "hyper-v",
        "virtual machine",
    ]
    .iter()
    .any(|k| hay.contains(k))
}

#[cfg(target_os = "linux")]
fn linux_crash_dumps() -> (Option<i64>, Option<String>) {
    let mut total: i64 = 0;
    let mut latest: Option<SystemTime> = None;
    let mut saw_dir = false;
    for dir in ["/var/crash", "/var/lib/systemd/coredump"] {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        saw_dir = true;
        for e in rd.flatten() {
            total += 1;
            if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                if latest.map_or(true, |l| m > l) {
                    latest = Some(m);
                }
            }
        }
    }
    if !saw_dir {
        return (None, None);
    }
    let latest_str = latest.and_then(|t| {
        t.duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| crate::db::format_iso(d.as_secs() as i64))
    });
    (Some(total), latest_str)
}

#[cfg(target_os = "linux")]
fn linux_max_temp() -> Option<i64> {
    let out = run("sensors", &[])?;
    let mut max: Option<i64> = None;
    for line in out.lines() {
        let lower = line.to_lowercase();
        if !lower.contains("temp") {
            continue;
        }
        if let Some((_, rest)) = line.split_once(':') {
            for tok in rest.split_whitespace() {
                let cleaned = tok
                    .trim()
                    .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '.');
                if let Ok(v) = cleaned.parse::<f64>() {
                    if v > -50.0 && v < 200.0 {
                        let iv = v as i64;
                        max = Some(max.map_or(iv, |m: i64| m.max(iv)));
                    }
                    break;
                }
            }
        }
    }
    max
}

#[cfg(target_os = "linux")]
fn linux_bios_age_years() -> Option<i64> {
    let date = read_trim("/sys/class/dmi/id/bios_date")?;
    // Formats: MM/DD/YYYY or YYYY-MM-DD.
    let year: i64 = if date.len() >= 4
        && date[..4].chars().all(|c| c.is_ascii_digit())
        && date.as_bytes().get(4) == Some(&b'-')
    {
        date[..4].parse().ok()?
    } else {
        date.rsplit('/').next()?.trim().parse().ok()?
    };
    let now_year: i64 = crate::db::utc_now_iso()[..4].parse().ok()?;
    let age = now_year - year;
    if age >= 0 {
        Some(age)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn linux_pci_scan() -> (Vec<String>, Vec<GpuInfo>) {
    let Some(out) = run("lspci", &["-nnk"]) else {
        return (Vec::new(), Vec::new());
    };
    let relevant = [
        "vga",
        "3d controller",
        "network",
        "ethernet",
        "usb",
        "audio",
        "multimedia",
    ];
    let mut result = Vec::new();
    let mut gpus: Vec<GpuInfo> = Vec::new();
    // (slot, display, relevant, is_gpu)
    let mut current: Option<(String, String, bool, bool)> = None;
    let mut driver_name = String::new();
    fn flush2(
        current: &Option<(String, String, bool, bool)>,
        driver_name: &str,
        result: &mut Vec<String>,
        gpus: &mut Vec<GpuInfo>,
    ) {
        let Some((slot, display, rel, is_gpu)) = current else {
            return;
        };
        let driver_in_use = !driver_name.is_empty();
        if *rel && !driver_in_use {
            result.push(format!("{display} ({slot})"));
        }
        if *is_gpu {
            let lower = display.to_lowercase();
            let vendor = if lower.contains("[10de:") {
                "NVIDIA"
            } else if lower.contains("[1002:") {
                "AMD"
            } else if lower.contains("[8086:") {
                "Intel"
            } else if lower.contains("nvidia") {
                "NVIDIA"
            } else if lower.contains("advanced micro devices") || lower.contains("amd") {
                "AMD"
            } else if lower.contains("intel") {
                "Intel"
            } else {
                "Unknown"
            }
            .to_string();
            let generic = driver_name.is_empty()
                || matches!(
                    driver_name,
                    "simple-framebuffer" | "vesafb" | "efifb" | "bochs-drm"
                );
            gpus.push(GpuInfo {
                name: display.clone(),
                vendor,
                driver_version: if driver_name.is_empty() {
                    None
                } else {
                    Some(driver_name.to_string())
                },
                driver_age_years: None,
                generic_driver: generic,
                status_ok: driver_in_use && !generic,
            });
        }
    }
    for line in out.lines() {
        if !line.starts_with('\t') && !line.starts_with(' ') && line.contains(": ") {
            flush2(&current, &driver_name, &mut result, &mut gpus);
            let slot = line
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            let rest = line[slot.len()..].trim().to_string();
            let class_part = rest.split('[').next().unwrap_or("").to_lowercase();
            let rel = relevant.iter().any(|k| class_part.contains(k));
            let is_gpu = class_part.contains("vga")
                || class_part.contains("3d controller")
                || class_part.contains("display");
            current = Some((slot, rest, rel, is_gpu));
            driver_name = String::new();
        } else if let Some(rest) = line.trim().strip_prefix("Kernel driver in use:") {
            driver_name = rest.trim().to_string();
        }
    }
    flush2(&current, &driver_name, &mut result, &mut gpus);

    // NVIDIA proprietary driver version from nvidia-smi when present.
    if has_cmd("nvidia-smi") {
        if let Some(smi) = run(
            "nvidia-smi",
            &["--query-gpu=name,driver_version", "--format=csv,noheader"],
        ) {
            if let Some(first) = smi.lines().next() {
                let parts: Vec<&str> = first.split(',').map(|p| p.trim()).collect();
                if parts.len() >= 2 {
                    for g in gpus.iter_mut().filter(|g| g.vendor == "NVIDIA") {
                        g.driver_version = Some(parts[1].to_string());
                        g.generic_driver = false;
                        g.status_ok = true;
                    }
                }
            }
        }
    }
    (result, gpus)
}

#[cfg(target_os = "linux")]
fn linux_fans() -> Vec<FanInfo> {
    let mut fans = Vec::new();
    let Some(out) = run("sensors", &[]) else {
        return fans;
    };
    for line in out.lines() {
        let lower = line.to_lowercase();
        if !lower.contains("fan") || !lower.contains("rpm") {
            continue;
        }
        let name = line.split(':').next().unwrap_or("fan").trim().to_string();
        // Last numeric token before "RPM" is the speed.
        let mut rpm: Option<i64> = None;
        for tok in line.split_whitespace() {
            if let Ok(v) = tok.parse::<i64>() {
                rpm = Some(v);
            }
        }
        if let Some(rpm) = rpm {
            fans.push(FanInfo { name, rpm });
        }
    }
    fans
}

#[cfg(target_os = "linux")]
fn linux_audio() -> (Vec<String>, bool, Vec<String>, bool) {
    let mut outputs = Vec::new();
    let mut known = false;
    if let Ok(cards) = std::fs::read_to_string("/proc/asound/cards") {
        known = true;
        for line in cards.lines() {
            if line.contains("]:") {
                if let Some(open) = line.find('[') {
                    if let Some(close) = line[open..].find(']') {
                        outputs.push(line[open + 1..open + close].trim().to_string());
                    }
                }
            }
        }
    }
    let mut mics = Vec::new();
    let mut mic_known = false;
    if has_cmd("pactl") {
        mic_known = true;
        if let Some(out) = run("pactl", &["list", "sources", "short"]) {
            for line in out.lines() {
                let name = line.split_whitespace().nth(1).unwrap_or_default();
                if !name.is_empty() && !name.contains(".monitor") {
                    mics.push(name.to_string());
                }
            }
        }
        if outputs.is_empty() {
            if let Some(out) = run("pactl", &["list", "sinks", "short"]) {
                known = true;
                for line in out.lines() {
                    let name = line.split_whitespace().nth(1).unwrap_or_default();
                    if !name.is_empty() {
                        outputs.push(name.to_string());
                    }
                }
            }
        }
    }
    (outputs, known, mics, mic_known)
}

#[cfg(target_os = "linux")]
fn linux_cameras() -> (Vec<String>, bool) {
    let mut cams = Vec::new();
    if has_cmd("v4l2-ctl") {
        if let Some(out) = run("v4l2-ctl", &["--list-devices"]) {
            for line in out.lines() {
                if !line.starts_with('\t') && !line.starts_with(' ') && line.contains(':') {
                    cams.push(line.trim_end_matches(':').trim().to_string());
                }
            }
            return (cams, true);
        }
    }
    if let Ok(rd) = std::fs::read_dir("/dev") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("video") && name[5..].chars().all(|c| c.is_ascii_digit()) {
                cams.push(name);
            }
        }
        return (cams, true);
    }
    (cams, false)
}

#[cfg(target_os = "linux")]
fn linux_network() -> Vec<NetworkInfo> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/net") else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name == "lo" {
            continue;
        }
        let state = read_trim(&format!("/sys/class/net/{name}/operstate"));
        let speed: Option<i64> = read_trim(&format!("/sys/class/net/{name}/speed"))
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v > 0);
        out.push(NetworkInfo {
            name,
            is_up: state.as_deref().map(|s| s == "up"),
            link_mbps: speed,
        });
    }
    out
}

#[cfg(target_os = "linux")]
fn linux_top_processes() -> Vec<ProcInfo> {
    let mut procs = Vec::new();
    let Some(out) = run("ps", &["-eo", "pid=,comm=,%cpu=,rss=", "--sort=-%mem"]) else {
        return procs;
    };
    for line in out.lines().take(6) {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.len() < 4 {
            continue;
        }
        let pid: i64 = toks[0].parse().unwrap_or(0);
        let cpu: Option<f64> = toks[2].parse().ok();
        let rss_kb: u64 = toks[3].parse().unwrap_or(0);
        procs.push(ProcInfo {
            pid,
            name: toks[1].to_string(),
            cpu_pct: cpu,
            mem_mb: rss_kb / 1024,
        });
    }
    procs
}

#[cfg(target_os = "linux")]
fn linux_ecc_errors() -> Option<i64> {
    let rd = std::fs::read_dir("/sys/devices/system/edac/mc").ok()?;
    let mut total: i64 = 0;
    let mut any = false;
    for e in rd.flatten() {
        for f in ["ce_count", "ue_count"] {
            if let Some(v) = read_trim(&format!("{}/{f}", e.path().display())) {
                if let Ok(n) = v.parse::<i64>() {
                    total += n;
                    any = true;
                }
            }
        }
    }
    if any {
        Some(total)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn linux_updates(quick: bool) -> (Option<String>, Vec<String>) {
    let manager = if has_cmd("apt") || has_cmd("apt-get") {
        Some("apt".to_string())
    } else if has_cmd("pacman") {
        Some("pacman".to_string())
    } else if has_cmd("dnf") {
        Some("dnf".to_string())
    } else if has_cmd("zypper") {
        Some("zypper".to_string())
    } else {
        None
    };
    if quick {
        return (manager, Vec::new());
    }
    let mut updates = Vec::new();
    match manager.as_deref() {
        Some("apt") => {
            if let Some(out) = run("apt", &["list", "--upgradable"]) {
                for line in out.lines() {
                    if let Some(first) = line.split_whitespace().next() {
                        if first.contains('/') {
                            updates.push(first.to_string());
                        }
                    }
                }
            }
        }
        Some("pacman") => {
            let checked = if has_cmd("checkupdates") {
                run("checkupdates", &[])
            } else {
                run("pacman", &["-Qu"])
            };
            if let Some(out) = checked {
                for line in out.lines() {
                    if let Some(first) = line.split_whitespace().next() {
                        updates.push(first.to_string());
                    }
                }
            }
        }
        Some("dnf") => {
            // dnf check-update exits 100 when updates exist: accept both codes.
            if let Some((_code, out)) = run_any_code("dnf", &["check-update", "-q"]) {
                for line in out.lines() {
                    let t = line.trim_start();
                    if t.is_empty() || line.starts_with(|c: char| c.is_whitespace()) {
                        continue;
                    }
                    let toks: Vec<&str> = t.split_whitespace().collect();
                    if toks.len() >= 2 && toks[0].contains('.') {
                        updates.push(toks[0].to_string());
                    }
                }
            }
        }
        Some("zypper") => {
            if let Some(out) = run("zypper", &["-non-interactive", "list-updates"]) {
                for line in out.lines() {
                    if line.starts_with('v') {
                        let toks: Vec<&str> = line.split_whitespace().collect();
                        if toks.len() > 1 {
                            updates.push(toks[1].to_string());
                        }
                    }
                }
            }
        }
        _ => {}
    }
    (manager, updates)
}

#[cfg(target_os = "linux")]
fn linux_smart_health() -> Option<String> {
    if !has_cmd("smartctl") {
        return None;
    }
    let scan = run("smartctl", &["--scan"])?;
    let mut saw_pass = false;
    for line in scan.lines() {
        let Some(dev) = line.split_whitespace().next() else {
            continue;
        };
        if !dev.starts_with("/dev/") {
            continue;
        }
        if let Some(out) = run("smartctl", &["-H", dev]) {
            if out.contains("FAILED") {
                return Some("FAILED".to_string());
            }
            if out.contains("PASSED") {
                saw_pass = true;
            }
        }
    }
    if saw_pass {
        Some("PASSED".to_string())
    } else {
        None
    }
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
fn ps(script: &str) -> String {
    // Best-effort PowerShell: errors yield empty output (facts stay unknown).
    let full = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}");
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &full])
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => String::new(),
    }
}

#[cfg(windows)]
fn ps_json(script: &str) -> Option<Value> {
    let text = ps(&format!("{script} | ConvertTo-Json -Compress -Depth 4"));
    if text.is_empty() {
        return None;
    }
    serde_json::from_str(&text).ok()
}

#[cfg(windows)]
fn json_array(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

#[cfg(windows)]
fn collect_windows(quick: bool) -> RawSystem {
    let mut raw = RawSystem::default();
    raw.hostname = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown-pc".to_string());
    raw.arch = std::env::var("PROCESSOR_ARCHITECTURE")
        .unwrap_or_else(|_| std::env::consts::ARCH.to_string());
    raw.cpu_cores = std::thread::available_parallelism().ok().map(|n| n.get());

    raw.os_name = ps("(Get-CimInstance Win32_OperatingSystem -EA SilentlyContinue).Caption");
    if raw.os_name.is_empty() {
        raw.os_name = "Windows".to_string();
    }
    raw.os_version = ps("(Get-CimInstance Win32_OperatingSystem -EA SilentlyContinue).Version");
    raw.machine_model = {
        let m = ps("(Get-CimInstance Win32_ComputerSystem -EA SilentlyContinue).Model");
        if m.is_empty() {
            None
        } else {
            Some(m)
        }
    };
    raw.system_manufacturer = clean_id({
        let m = ps("(Get-CimInstance Win32_ComputerSystem -EA SilentlyContinue).Manufacturer");
        if m.is_empty() {
            None
        } else {
            Some(m)
        }
    });
    raw.serial_number = clean_id({
        let s = ps("(Get-CimInstance Win32_BIOS -EA SilentlyContinue).SerialNumber");
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    });
    raw.is_virtual = ps("$c=Get-CimInstance Win32_ComputerSystem -EA SilentlyContinue; [bool](($c.Manufacturer + ' ' + $c.Model) -match 'VMware|VirtualBox|QEMU|KVM|Bochs|Virtual Machine|Hyper-V')") == "True";
    raw.windows_activated = match ps("(Get-CimInstance SoftwareLicensingProduct -EA SilentlyContinue | Where-Object { $_.PartialProductKey -ne $null } | Select-Object -First 1).LicenseStatus").as_str() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    };
    raw.cpu_model = {
        let c = ps(
            "(Get-CimInstance Win32_Processor -EA SilentlyContinue | Select-Object -First 1).Name",
        );
        if c.is_empty() {
            None
        } else {
            Some(c.trim().to_string())
        }
    };
    if let Ok(bytes) =
        ps("(Get-CimInstance Win32_ComputerSystem -EA SilentlyContinue).TotalPhysicalMemory")
            .parse::<u64>()
    {
        raw.total_ram_mb = Some(bytes / 1024 / 1024);
    }
    if let Ok(kb) =
        ps("(Get-CimInstance Win32_OperatingSystem -EA SilentlyContinue).FreePhysicalMemory")
            .parse::<u64>()
    {
        raw.available_ram_mb = Some(kb / 1024);
    }
    if let Ok(secs) = ps("[int64]((Get-Date) - (Get-CimInstance Win32_OperatingSystem -EA SilentlyContinue).LastBootUpTime).TotalSeconds").parse::<u64>() {
        raw.uptime_secs = Some(secs);
    }

    if let Some(v) = ps_json("Get-CimInstance Win32_LogicalDisk -Filter \"DriveType=3\" -EA SilentlyContinue | Select-Object DeviceID, Size, FreeSpace") {
        for d in json_array(v) {
            let size = d.get("Size").and_then(|x| x.as_u64()).unwrap_or(0);
            let free = d.get("FreeSpace").and_then(|x| x.as_u64()).unwrap_or(0);
            if size == 0 {
                continue;
            }
            raw.disks.push(DiskInfo {
                mount: d.get("DeviceID").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                total_mb: size / 1024 / 1024,
                free_mb: free / 1024 / 1024,
                model: None,
            });
        }
    }

    if let Ok(pct) = ps("(Get-CimInstance Win32_Battery -EA SilentlyContinue | Select-Object -First 1).EstimatedChargeRemaining").parse::<i64>() {
        raw.battery = Some(BatteryInfo { percent: Some(pct), health_pct: None, cycle_count: None });
    }

    if let Some(v) = ps_json("Get-PnpDevice -Status Error -EA SilentlyContinue | Select-Object FriendlyName, Class, Problem") {
        for d in json_array(v) {
            raw.problem_devices.push(ProblemDevice {
                name: d.get("FriendlyName").and_then(|x| x.as_str()).unwrap_or("unknown").to_string(),
                class: d.get("Class").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                problem: match d.get("Problem") {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                },
            });
        }
    }

    if let Some(v) = ps_json("Get-CimInstance Win32_Service -Filter \"StartMode='Auto' AND State='Stopped'\" -EA SilentlyContinue | Select-Object Name") {
        for d in json_array(v) {
            if let Some(name) = d.get("Name").and_then(|x| x.as_str()) {
                raw.failed_services.push(name.to_string());
            }
        }
    }

    // Windows Defender state.
    match ps("(Get-MpComputerStatus -EA SilentlyContinue).RealTimeProtectionEnabled").as_str() {
        "True" => raw.defender_realtime = Some(true),
        "False" => raw.defender_realtime = Some(false),
        _ => {}
    }
    if raw.defender_realtime.is_some() {
        let age = ps("[int]((Get-Date) - (Get-MpComputerStatus -EA SilentlyContinue).AntivirusSignatureLastUpdated).TotalDays");
        if let Ok(days) = age.parse::<i64>() {
            raw.defender_signature_age_days = Some(days);
        }
    }

    // Storage health via Storage cmdlets (best effort).
    if let Some(v) = ps_json("Get-PhysicalDisk -EA SilentlyContinue | Select-Object HealthStatus") {
        let mut any = false;
        let mut bad = false;
        for d in json_array(v) {
            any = true;
            if let Some(h) = d.get("HealthStatus").and_then(|x| x.as_str()) {
                if !h.eq_ignore_ascii_case("Healthy") {
                    bad = true;
                }
            }
        }
        raw.smart_health = Some(if bad {
            "FAILED"
        } else if any {
            "HEALTHY"
        } else {
            return_none_marker()
        });
        if raw.smart_health.as_deref() == Some("") {
            raw.smart_health = None;
        }
    }

    // Pending reboot (CBS / Windows Update registry markers).
    match ps("[bool]((Test-Path 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Component Based Servicing\\RebootPending') -or (Test-Path 'HKLM:\\SOFTWARE\\Microsoft\\WindowsUpdate\\Auto Update\\RebootRequired'))").as_str() {
        "True" => raw.pending_reboot = Some(true),
        "False" => raw.pending_reboot = Some(false),
        _ => {}
    }
    // Crash dumps in C:\Windows\Minidump.
    if let Ok(n) = ps("$d='C:\\Windows\\Minidump'; if (Test-Path $d) { (Get-ChildItem $d -Filter *.dmp -EA SilentlyContinue | Measure-Object).Count } else { 0 }").parse::<i64>() {
        raw.crash_dumps_count = Some(n);
    }
    let latest_dump = ps("$f=Get-ChildItem 'C:\\Windows\\Minidump' -Filter *.dmp -EA SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1; if ($f) { $f.LastWriteTime.ToString('yyyy-MM-dd') }");
    if !latest_dump.is_empty() {
        raw.crash_dump_latest = Some(latest_dump);
    }
    // Thermal zones (best effort; needs WMI ACPI namespace).
    if let Ok(t) = ps("(Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -EA SilentlyContinue | ForEach-Object { [math]::Round(($_.CurrentTemperature / 10) - 273.15) } | Measure-Object -Maximum).Maximum").parse::<i64>() {
        raw.max_temp_c = Some(t);
    }
    // BIOS age: script outputs "releaseYear|ageYears".
    let bios = ps("$b=Get-CimInstance Win32_BIOS -EA SilentlyContinue; if ($b) { $y=$b.ReleaseDate.Year; Write-Output ($y.ToString() + '|' + ((Get-Date).Year - $y).ToString()) }");
    if let Some(age_part) = bios.rsplit('|').next() {
        if let Ok(age) = age_part.trim().parse::<i64>() {
            if age >= 0 {
                raw.bios_age_years = Some(age);
            }
        }
    }

    // --- Deep device enumeration (every piece of the machine) ---
    let current_year: i64 = ps("(Get-Date).Year").parse().unwrap_or(2026);
    if let Some(v) = ps_json("Get-CimInstance Win32_VideoController -EA SilentlyContinue | Select-Object Name, DriverVersion, DriverDate, Status, PNPDeviceID, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate") {
        raw.displays_known = true;
        for d in json_array(v) {
            let name = d.get("Name").and_then(|x| x.as_str()).unwrap_or("GPU").to_string();
            let pnp = d.get("PNPDeviceID").and_then(|x| x.as_str()).unwrap_or("").to_uppercase();
            let lower = name.to_lowercase();
            let vendor = if pnp.contains("VEN_10DE") || lower.contains("nvidia") {
                "NVIDIA"
            } else if pnp.contains("VEN_1002") || lower.contains("amd") || lower.contains("radeon") {
                "AMD"
            } else if pnp.contains("VEN_8086") || lower.contains("intel") {
                "Intel"
            } else {
                "Unknown"
            }
            .to_string();
            let driver_age = d
                .get("DriverDate")
                .and_then(|x| x.as_str())
                .and_then(|s| s.get(..4))
                .and_then(|y| y.parse::<i64>().ok())
                .map(|y| current_year - y)
                .filter(|a| *a >= 0);
            let generic = lower.contains("basic display");
            let status_ok = d.get("Status").and_then(|x| x.as_str()).map_or(false, |s| s.eq_ignore_ascii_case("OK"));
            let res_x = d.get("CurrentHorizontalResolution").and_then(|x| x.as_u64()).unwrap_or(0);
            let res_y = d.get("CurrentVerticalResolution").and_then(|x| x.as_u64()).unwrap_or(0);
            if res_x > 0 && res_y > 0 {
                raw.displays.push(DisplayInfo {
                    name: name.clone(),
                    resolution: Some(format!("{res_x}x{res_y}")),
                    refresh_hz: d.get("CurrentRefreshRate").and_then(|x| x.as_u64()).map(|v| v as i64),
                });
            }
            raw.gpus.push(GpuInfo {
                name,
                vendor,
                driver_version: d.get("DriverVersion").and_then(|x| x.as_str()).map(|s| s.to_string()),
                driver_age_years: driver_age,
                generic_driver: generic,
                status_ok,
            });
        }
    }
    if let Some(v) =
        ps_json("Get-CimInstance Win32_SoundDevice -EA SilentlyContinue | Select-Object Name")
    {
        raw.audio_known = true;
        for d in json_array(v) {
            if let Some(n) = d.get("Name").and_then(|x| x.as_str()) {
                if !n.is_empty() {
                    raw.audio_devices.push(n.to_string());
                }
            }
        }
    }
    // Audio endpoints classified as microphones (best effort).
    raw.mic_known = true;
    for line in ps("(Get-PnpDevice -Class AudioEndpoint -EA SilentlyContinue).FriendlyName").lines()
    {
        let t = line.trim();
        let l = t.to_lowercase();
        if !t.is_empty() && (l.contains("microphone") || l.contains("mic ") || l.ends_with(" mic"))
        {
            raw.mic_devices.push(t.to_string());
        }
    }
    raw.camera_known = true;
    for class in ["Camera", "Image"] {
        for line in ps(&format!(
            "(Get-PnpDevice -Class {class} -EA SilentlyContinue).FriendlyName"
        ))
        .lines()
        {
            let t = line.trim().to_string();
            if !t.is_empty() && !raw.camera_devices.contains(&t) {
                raw.camera_devices.push(t);
            }
        }
    }
    if let Some(v) = ps_json("Get-CimInstance Win32_NetworkAdapter -Filter \"PhysicalAdapter=True\" -EA SilentlyContinue | Select-Object Name, NetConnectionID, NetEnabled, Speed") {
        raw.network_known = true;
        for d in json_array(v) {
            let name = d
                .get("NetConnectionID")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| d.get("Name").and_then(|x| x.as_str()))
                .unwrap_or("adapter")
                .to_string();
            raw.network_adapters.push(NetworkInfo {
                name,
                is_up: d.get("NetEnabled").and_then(|x| x.as_bool()),
                link_mbps: d.get("Speed").and_then(|x| x.as_u64()).map(|s| (s / 1_000_000) as i64),
            });
        }
    }
    // Top processes by working set (PID|name|MB).
    for line in ps("Get-Process -EA SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 5 | ForEach-Object { \"$($_.Id)|$($_.ProcessName)|$([math]::Round($_.WorkingSet64/1MB))\" }").lines() {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() == 3 {
            raw.top_processes.push(ProcInfo {
                pid: parts[0].parse().unwrap_or(0),
                name: parts[1].to_string(),
                cpu_pct: None,
                mem_mb: parts[2].parse().unwrap_or(0),
            });
        }
    }
    // Last Windows Memory Diagnostic result message (best effort).
    let mem_msg = ps("(Get-WinEvent -LogName 'Microsoft-Windows-MemoryDiagnostics-Results/Operational' -MaxEvents 1 -EA SilentlyContinue).Message");
    if !mem_msg.is_empty() {
        raw.memtest_detail = Some(
            mem_msg
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(180)
                .collect(),
        );
    }

    if !quick {
        let errs = ps("(Get-WinEvent -FilterHashtable @{LogName='System'; Level=2; StartTime=(Get-Date).AddDays(-7)} -EA SilentlyContinue | Measure-Object).Count");
        if let Ok(n) = errs.parse::<i64>() {
            raw.system_errors_7d = Some(n);
        }
        // Reliability counters (30 days): hangs, dirty shutdowns, WHEA, GPU TDR.
        let count_event = |script: &str| ps(script).parse::<i64>().ok();
        raw.hang_events_30d = count_event("(Get-WinEvent -FilterHashtable @{LogName='Application'; Id=1002; StartTime=(Get-Date).AddDays(-30)} -EA SilentlyContinue | Measure-Object).Count");
        raw.unexpected_shutdowns_30d = count_event("(Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-Kernel-Power'; Id=41; StartTime=(Get-Date).AddDays(-30)} -EA SilentlyContinue | Measure-Object).Count");
        raw.whea_errors_30d = count_event("(Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Microsoft-Windows-WHEA-Logger'; StartTime=(Get-Date).AddDays(-30)} -EA SilentlyContinue | Measure-Object).Count");
        raw.gpu_tdr_count_30d = count_event("(Get-WinEvent -FilterHashtable @{LogName='System'; ProviderName='Display'; Id=4101; StartTime=(Get-Date).AddDays(-30)} -EA SilentlyContinue | Measure-Object).Count");
        // Windows Update pending items via COM (admin not required to search).
        raw.pkg_manager = Some("WindowsUpdate".to_string());
        let script = "try { $s = New-Object -ComObject Microsoft.Update.Session; $s.ClientApplicationID = 'TechDiag'; $q = $s.CreateUpdateSearcher(); $r = $q.Search('IsInstalled=0'); Write-Output $r.Updates.Count; for ($i=0; $i -lt $r.Updates.Count; $i++) { Write-Output $r.Updates.Item($i).Title } } catch { Write-Output 0 }";
        let out = ps(script);
        let mut lines = out.lines();
        if let Some(first) = lines.next() {
            if first.trim() != "0" {
                for line in lines {
                    let t = line.trim();
                    if !t.is_empty() {
                        raw.pending_updates.push(t.to_string());
                    }
                }
            }
        }
        let startup = ps("Get-CimInstance Win32_StartupCommand -EA SilentlyContinue | Select-Object -ExpandProperty Name");
        for line in startup.lines() {
            let t = line.trim();
            if !t.is_empty() && raw.startup_programs.len() < 50 {
                raw.startup_programs.push(t.to_string());
            }
        }
        // Boot duration from Diagnostics-Performance event 100 message.
        let boot_msg = ps("(Get-WinEvent -LogName 'Microsoft-Windows-Diagnostics-Performance/Operational' -FilterXPath \"*[System[EventID=100]]\" -MaxEvents 1 -EA SilentlyContinue).Message");
        if let Some(pos) = boot_msg.find("Boot Duration") {
            let tail = &boot_msg[pos..];
            let digits: String = tail
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(ms) = digits.parse::<i64>() {
                if ms > 0 {
                    raw.boot_time_secs = Some(ms / 1000);
                }
            }
        }
    } else {
        raw.pkg_manager = Some("WindowsUpdate".to_string());
    }

    let _ = run_any_code; // (used on Linux; silence dead-code on Windows)
    raw
}

#[cfg(windows)]
fn return_none_marker() -> &'static str {
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_never_panics() {
        let raw = collect(true);
        assert!(!raw.hostname.is_empty());
        assert!(!raw.os_name.is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_probe_finds_memory_and_cpu() {
        let raw = collect_linux(true);
        assert!(raw.total_ram_mb.unwrap_or(0) > 0);
        assert!(raw.cpu_cores.unwrap_or(0) > 0);
        assert!(!raw.os_name.is_empty());
    }
}
