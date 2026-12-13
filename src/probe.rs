//! Platform probing: gather raw OS facts only (no interpretation here).
//! Windows is the primary target (PowerShell CIM + COM); Linux is fully
//! implemented from /proc, /sys and standard tools. Unknown facts stay
//! None/empty so detectors remain silent instead of guessing.
#[cfg(windows)]
use crate::model::ProblemDevice;
use crate::model::{BatteryInfo, DiskInfo, RawSystem};
#[cfg(windows)]
use serde_json::Value;

pub fn collect(quick: bool) -> RawSystem {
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
            raw.battery = Some(BatteryInfo {
                percent,
                health_pct,
            });
            break;
        }
    }

    raw.driverless_devices = linux_driverless_devices();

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
        }
        if has_cmd("systemd-analyze") {
            if let Some(out) = run("systemd-analyze", &["blame"]) {
                for line in out.lines().take(3) {
                    let toks: Vec<&str> = line.split_whitespace().collect();
                    if toks.len() >= 2 {
                        raw.startup_top.push(toks[1].to_string());
                    }
                }
            }
        }
    }

    let (mgr, updates) = linux_updates(quick);
    raw.pkg_manager = mgr;
    raw.pending_updates = updates;
    raw.smart_health = linux_smart_health();
    raw
}

#[cfg(target_os = "linux")]
fn linux_driverless_devices() -> Vec<String> {
    let Some(out) = run("lspci", &["-nnk"]) else {
        return Vec::new();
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
    let mut current: Option<(String, String, bool)> = None; // (slot, display, relevant)
    let mut driver_in_use = false;
    let flush = |current: &Option<(String, String, bool)>,
                 driver_in_use: bool,
                 result: &mut Vec<String>| {
        if let Some((slot, display, rel)) = current {
            if *rel && !driver_in_use {
                result.push(format!("{display} ({slot})"));
            }
        }
    };
    for line in out.lines() {
        if !line.starts_with('\t') && !line.starts_with(' ') && line.contains(": ") {
            flush(&current, driver_in_use, &mut result);
            let slot = line
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            let rest = line[slot.len()..].trim().to_string();
            let class_part = rest.split('[').next().unwrap_or("").to_lowercase();
            let rel = relevant.iter().any(|k| class_part.contains(k));
            current = Some((slot, rest, rel));
            driver_in_use = false;
        } else if line.trim().starts_with("Kernel driver in use:") {
            driver_in_use = true;
        }
    }
    flush(&current, driver_in_use, &mut result);
    result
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
            });
        }
    }

    if let Ok(pct) = ps("(Get-CimInstance Win32_Battery -EA SilentlyContinue | Select-Object -First 1).EstimatedChargeRemaining").parse::<i64>() {
        raw.battery = Some(BatteryInfo { percent: Some(pct), health_pct: None });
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

    if !quick {
        let errs = ps("(Get-WinEvent -FilterHashtable @{LogName='System'; Level=2; StartTime=(Get-Date).AddDays(-7)} -EA SilentlyContinue | Measure-Object).Count");
        if let Ok(n) = errs.parse::<i64>() {
            raw.system_errors_7d = Some(n);
        }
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
        let startup = ps("Get-CimInstance Win32_StartupCommand -EA SilentlyContinue | Select-Object -First 3 -ExpandProperty Name");
        for line in startup.lines() {
            let t = line.trim();
            if !t.is_empty() {
                raw.startup_top.push(t.to_string());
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
