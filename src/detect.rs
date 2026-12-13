//! Deterministic detectors: pure functions over RawSystem facts.
//! This is where diagnosis actually happens; the AI only explains these.
use crate::model::{Finding, RawSystem, Severity};

macro_rules! f {
    ($code:expr, $sev:expr) => {
        Finding::new($code, $sev, vec![])
    };
    ($code:expr, $sev:expr, $(($k:expr, $v:expr)),* $(,)?) => {
        Finding::new($code, $sev, vec![$((($k).to_string(), ($v).to_string())),*])
    };
}

pub fn detect(raw: &RawSystem) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();

    // --- RAM ---
    if let Some(total) = raw.total_ram_mb {
        if total > 0 && total < 2048 {
            out.push(f!("LOW_TOTAL_RAM", Severity::High, ("total_mb", total)));
        } else if total > 0 && total < 4096 {
            out.push(f!("LOW_TOTAL_RAM", Severity::Medium, ("total_mb", total)));
        }
        if let Some(avail) = raw.available_ram_mb {
            let pct = avail * 100 / total.max(1);
            if pct < 10 {
                out.push(f!("RAM_PRESSURE", Severity::High, ("available_pct", pct)));
            } else if pct < 20 {
                out.push(f!("RAM_PRESSURE", Severity::Medium, ("available_pct", pct)));
            }
        }
    }

    // --- Disks ---
    for d in &raw.disks {
        if d.total_mb == 0 {
            continue;
        }
        let used_pct = (d.total_mb - d.free_mb.min(d.total_mb)) * 100 / d.total_mb;
        if used_pct >= 95 {
            out.push(f!(
                "DISK_CRITICAL_USAGE",
                Severity::Critical,
                ("mount", d.mount.clone()),
                ("used_pct", used_pct),
                ("free_mb", d.free_mb)
            ));
        } else if used_pct >= 85 {
            out.push(f!(
                "DISK_HIGH_USAGE",
                Severity::High,
                ("mount", d.mount.clone()),
                ("used_pct", used_pct),
                ("free_mb", d.free_mb)
            ));
        }
    }

    // --- Battery ---
    if let Some(b) = &raw.battery {
        if let Some(health) = b.health_pct {
            if health < 60 {
                out.push(f!(
                    "BATTERY_SEVERE_WEAR",
                    Severity::High,
                    ("health", health)
                ));
            } else if health < 80 {
                out.push(f!("BATTERY_LOW_HEALTH", Severity::Low, ("health", health)));
            }
        }
    }

    // --- Drivers / devices ---
    for dev in &raw.problem_devices {
        out.push(f!(
            "DEVICE_PROBLEM",
            Severity::High,
            ("device", dev.name.clone()),
            ("class", dev.class.clone()),
            ("problem", dev.problem.clone())
        ));
    }
    for dev in &raw.driverless_devices {
        out.push(f!(
            "DRIVER_NO_MODULE",
            Severity::Medium,
            ("device", dev.clone())
        ));
    }

    // --- Services ---
    for svc in raw.failed_services.iter().take(10) {
        out.push(f!(
            "FAILED_SERVICE",
            Severity::Medium,
            ("service", svc.clone())
        ));
    }

    // --- System errors ---
    if let Some(count) = raw.system_errors_7d {
        if count >= 100 {
            out.push(f!("SYSTEM_ERRORS_MANY", Severity::High, ("count", count)));
        } else if count >= 20 {
            out.push(f!("SYSTEM_ERRORS_MANY", Severity::Medium, ("count", count)));
        }
    }

    // --- Updates ---
    if !raw.pending_updates.is_empty() {
        let manager = raw
            .pkg_manager
            .clone()
            .unwrap_or_else(|| "unknown".to_string());
        out.push(f!(
            "UPDATES_PENDING",
            Severity::Low,
            ("count", raw.pending_updates.len()),
            ("manager", manager)
        ));
    }

    // --- Windows Defender ---
    if let Some(false) = raw.defender_realtime {
        out.push(f!("DEFENDER_DISABLED", Severity::High));
    }
    if let Some(days) = raw.defender_signature_age_days {
        if days > 7 {
            out.push(f!("DEFENDER_STALE", Severity::Medium, ("days", days)));
        }
    }

    // --- SMART ---
    if let Some(status) = &raw.smart_health {
        if !status.eq_ignore_ascii_case("PASSED") && !status.eq_ignore_ascii_case("HEALTHY") {
            out.push(f!(
                "SMART_UNHEALTHY",
                Severity::Critical,
                ("status", status.clone())
            ));
        }
    }

    // --- Uptime / load ---
    if let Some(up) = raw.uptime_secs {
        let days = up / 86400;
        if days > 30 {
            out.push(f!("LONG_UPTIME", Severity::Low, ("days", days)));
        }
    }
    if let (Some(load), Some(cores)) = (raw.load_1m, raw.cpu_cores) {
        if cores > 0 && load > (cores as f64) * 1.5 {
            out.push(f!(
                "LOAD_HIGH",
                Severity::Medium,
                ("load", format!("{load:.1}")),
                ("cores", cores)
            ));
        }
    }

    // --- Crashes / boot / startup ---
    if let Some(count) = raw.crash_dumps_count {
        if count >= 1 {
            let latest = raw
                .crash_dump_latest
                .clone()
                .unwrap_or_else(|| "-".to_string());
            out.push(f!(
                "BSOD_DUMPS_FOUND",
                Severity::Medium,
                ("count", count),
                ("latest", latest)
            ));
        }
    }
    if let Some(secs) = raw.boot_time_secs {
        if secs > 90 {
            out.push(f!("SLOW_BOOT", Severity::High, ("secs", secs)));
        } else if secs > 45 {
            out.push(f!("SLOW_BOOT", Severity::Medium, ("secs", secs)));
        }
    }
    let startup_count = raw.startup_programs.len() as i64;
    // Linux systemd-analyze blame lists services (dozens normally); Windows
    // startup commands are user programs. Thresholds differ by OS.
    let is_linux = raw.os_name.to_lowercase().contains("linux");
    let (med85, low15): (bool, bool) = if is_linux {
        (startup_count > 120, startup_count > 80)
    } else {
        (startup_count > 25, startup_count > 15)
    };
    if med85 {
        out.push(f!(
            "STARTUP_MANY",
            Severity::Medium,
            ("count", startup_count)
        ));
    } else if low15 {
        out.push(f!("STARTUP_MANY", Severity::Low, ("count", startup_count)));
    }
    if let Some(true) = raw.pending_reboot {
        out.push(f!("REBOOT_PENDING", Severity::Medium));
    }

    // --- Thermals / firmware age ---
    if let Some(temp) = raw.max_temp_c {
        if temp >= 85 {
            out.push(f!("OVERHEAT_RISK", Severity::High, ("temp_c", temp)));
        } else if temp >= 75 {
            out.push(f!("OVERHEAT_RISK", Severity::Medium, ("temp_c", temp)));
        }
    }
    if let Some(years) = raw.bios_age_years {
        if years > 3 {
            out.push(f!(
                "BIOS_OLD",
                Severity::Low,
                ("years", years),
                (
                    "vendor",
                    raw.system_manufacturer
                        .clone()
                        .unwrap_or_else(|| "-".into())
                )
            ));
        }
    }
    if let Some(false) = raw.windows_activated {
        out.push(f!("WINDOWS_NOT_ACTIVATED", Severity::Medium));
    }

    // --- GPU ---
    for gpu in &raw.gpus {
        if gpu.generic_driver {
            out.push(f!(
                "GPU_DRIVER_GENERIC",
                Severity::High,
                ("gpu", gpu.name.clone()),
                ("vendor", gpu.vendor.clone())
            ));
        }
        if !gpu.status_ok {
            out.push(f!(
                "DEVICE_PROBLEM",
                Severity::High,
                ("device", gpu.name.clone()),
                ("class", "Display".to_string()),
                ("problem", gpu.vendor.clone())
            ));
        }
        if let Some(age) = gpu.driver_age_years {
            if age > 4 && !gpu.generic_driver {
                out.push(f!(
                    "GPU_DRIVER_OLD",
                    Severity::Low,
                    ("gpu", gpu.name.clone()),
                    ("vendor", gpu.vendor.clone()),
                    ("age_years", age)
                ));
            }
        }
    }
    if let Some(count) = raw.gpu_tdr_count_30d {
        if count >= 10 {
            out.push(f!("GPU_TDR_RESETS", Severity::High, ("count", count)));
        } else if count >= 3 {
            out.push(f!("GPU_TDR_RESETS", Severity::Medium, ("count", count)));
        }
    }

    // --- Reliability: freezes, shutdowns, WHEA, OOM ---
    if let Some(count) = raw.hang_events_30d {
        if count >= 10 {
            out.push(f!(
                "SYSTEM_FREEZES_SUSPECTED",
                Severity::High,
                ("count", count)
            ));
        } else if count >= 3 {
            out.push(f!(
                "SYSTEM_FREEZES_SUSPECTED",
                Severity::Medium,
                ("count", count)
            ));
        }
    }
    if let Some(count) = raw.unexpected_shutdowns_30d {
        if count >= 3 {
            out.push(f!(
                "UNEXPECTED_SHUTDOWNS",
                Severity::Medium,
                ("count", count)
            ));
        }
    }
    if let Some(count) = raw.whea_errors_30d {
        if count >= 1 {
            out.push(f!("HARDWARE_ERRORS_WHEA", Severity::High, ("count", count)));
        }
    }
    if let Some(count) = raw.oom_kills_30d {
        if count >= 5 {
            out.push(f!("OOM_KILLER", Severity::High, ("count", count)));
        } else if count >= 1 {
            out.push(f!("OOM_KILLER", Severity::Medium, ("count", count)));
        }
    }

    // --- Memory errors (ECC / last memtest) ---
    let ecc_bad = raw.ecc_errors.unwrap_or(0) > 0;
    let memtest_bad = raw
        .memtest_detail
        .as_deref()
        .map(|d| {
            let l = d.to_lowercase();
            l.contains("error") && !l.contains("no errors") && !l.contains("aucune erreur")
        })
        .unwrap_or(false);
    if ecc_bad || memtest_bad {
        let detail = raw
            .memtest_detail
            .clone()
            .filter(|_| memtest_bad)
            .unwrap_or_else(|| format!("ECC={}", raw.ecc_errors.unwrap_or(0)));
        out.push(f!(
            "RAM_ERRORS_FOUND",
            Severity::Critical,
            ("detail", detail)
        ));
    }

    // --- Fans ---
    // Motherboards commonly report 0 RPM for unpopulated fan headers, so
    // only fire when EVERY enumerated fan is stopped under heat.
    if let Some(temp) = raw.max_temp_c {
        if temp >= 70
            && !raw.is_virtual
            && !raw.fans.is_empty()
            && raw.fans.iter().all(|f| f.rpm == 0)
        {
            out.push(f!(
                "FAN_NOT_SPINNING",
                Severity::High,
                ("fan", raw.fans[0].name.clone()),
                ("temp_c", temp)
            ));
        }
    }

    // --- Audio / mic / camera / display presence ---
    if !raw.is_virtual && raw.audio_known && raw.audio_devices.is_empty() {
        out.push(f!("AUDIO_DEVICE_MISSING", Severity::Medium));
    }
    let mic_expected = raw.displays.iter().any(|d| {
        d.name.to_lowercase().contains("built")
            || d.name.to_lowercase().contains("integrat")
            || d.name.to_lowercase().contains("laptop")
            || d.name.to_lowercase().contains("internal")
    });
    if !raw.is_virtual && raw.mic_known && raw.mic_devices.is_empty() {
        out.push(f!(
            "MIC_DEVICE_MISSING",
            if mic_expected {
                Severity::Medium
            } else {
                Severity::Low
            }
        ));
    }
    if !raw.is_virtual && raw.camera_known && raw.camera_devices.is_empty() {
        out.push(f!("CAMERA_DEVICE_MISSING", Severity::Info));
    }
    if !raw.is_virtual && raw.displays_known && raw.displays.is_empty() {
        out.push(f!("DISPLAY_NOT_DETECTED", Severity::High));
    }

    // --- Network presence ---
    if raw.network_known && raw.network_adapters.is_empty() {
        out.push(f!(
            "DEVICE_PROBLEM",
            Severity::High,
            ("device", "Network adapter".to_string()),
            ("class", "Network".to_string()),
            ("problem", "none-detected".to_string())
        ));
    }

    // --- Top processes ---
    for p in &raw.top_processes {
        let cpu_hot = p.cpu_pct.map_or(false, |c| c >= 80.0);
        let mem_hot = raw
            .total_ram_mb
            .map_or(false, |t| t > 0 && p.mem_mb as f64 > 0.75 * t as f64);
        if cpu_hot || mem_hot {
            out.push(f!(
                "TOP_PROCESS_HOG",
                Severity::Medium,
                ("process", format!("{} (PID {})", p.name, p.pid)),
                (
                    "cpu",
                    p.cpu_pct
                        .map(|c| format!("{c:.0}"))
                        .unwrap_or_else(|| "-".into())
                ),
                ("mem_mb", p.mem_mb)
            ));
        }
    }

    out.sort_by(|a, b| {
        a.severity
            .sort_rank()
            .cmp(&b.severity.sort_rank())
            .then_with(|| a.code.cmp(&b.code))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BatteryInfo, DiskInfo};

    fn healthy() -> RawSystem {
        RawSystem {
            hostname: "test-pc".into(),
            os_name: "Linux".into(),
            total_ram_mb: Some(16384),
            available_ram_mb: Some(8192),
            cpu_cores: Some(8),
            disks: vec![DiskInfo {
                mount: "/".into(),
                total_mb: 512_000,
                free_mb: 256_000,
                model: None,
            }],
            ..Default::default()
        }
    }

    fn codes(findings: &[Finding]) -> Vec<&str> {
        findings.iter().map(|f| f.code.as_str()).collect()
    }

    #[test]
    fn healthy_machine_has_no_findings() {
        assert!(detect(&healthy()).is_empty());
    }

    #[test]
    fn disk_thresholds() {
        let mut r = healthy();
        r.disks[0].free_mb = 512_000 * 10 / 100; // 90% used
        assert!(codes(&detect(&r)).contains(&"DISK_HIGH_USAGE"));
        r.disks[0].free_mb = 512_000 * 2 / 100; // 98% used
        assert!(codes(&detect(&r)).contains(&"DISK_CRITICAL_USAGE"));
    }

    #[test]
    fn ram_battery_updates_and_smart() {
        let mut r = healthy();
        r.total_ram_mb = Some(2048);
        r.available_ram_mb = Some(100);
        r.battery = Some(BatteryInfo {
            percent: Some(40),
            health_pct: Some(55),
            cycle_count: None,
        });
        r.pending_updates = vec!["pkg-a".into(), "pkg-b".into()];
        r.pkg_manager = Some("apt".into());
        r.smart_health = Some("FAILED".into());
        let findings = detect(&r);
        let got = codes(&findings);
        assert!(got.contains(&"LOW_TOTAL_RAM"));
        assert!(got.contains(&"RAM_PRESSURE"));
        assert!(got.contains(&"BATTERY_SEVERE_WEAR"));
        assert!(got.contains(&"UPDATES_PENDING"));
        assert!(got.contains(&"SMART_UNHEALTHY"));
    }

    #[test]
    fn unknown_facts_produce_no_findings() {
        // None = could not measure: detectors stay silent instead of guessing.
        let r = RawSystem {
            hostname: "h".into(),
            os_name: "Linux".into(),
            ..Default::default()
        };
        assert!(detect(&r).is_empty());
    }

    #[test]
    fn boot_startup_crash_thermal_bios_reboot_rules() {
        let mut r = healthy();
        r.crash_dumps_count = Some(3);
        r.crash_dump_latest = Some("2026-12-01".into());
        r.boot_time_secs = Some(120);
        r.startup_programs = (0..90).map(|i| format!("app{i}")).collect();
        r.pending_reboot = Some(true);
        r.max_temp_c = Some(91);
        r.bios_age_years = Some(6);
        let findings = detect(&r);
        let got = codes(&findings);
        assert!(got.contains(&"BSOD_DUMPS_FOUND"));
        assert!(got.contains(&"SLOW_BOOT"));
        assert!(got.contains(&"STARTUP_MANY"));
        assert!(got.contains(&"REBOOT_PENDING"));
        assert!(got.contains(&"OVERHEAT_RISK"));
        assert!(got.contains(&"BIOS_OLD"));
        // No false positives just below thresholds.
        let mut ok = healthy();
        ok.boot_time_secs = Some(30);
        ok.max_temp_c = Some(60);
        ok.bios_age_years = Some(1);
        ok.crash_dumps_count = Some(0);
        assert!(detect(&ok).is_empty());
    }

    #[test]
    fn gpu_reliability_fan_and_hog_rules() {
        use crate::model::{FanInfo, GpuInfo, ProcInfo};
        let mut r = healthy();
        r.gpus = vec![GpuInfo {
            name: "NVIDIA RTX".into(),
            vendor: "NVIDIA".into(),
            driver_version: Some("10.0".into()),
            driver_age_years: Some(2),
            generic_driver: true,
            status_ok: false,
        }];
        r.gpu_tdr_count_30d = Some(12);
        r.hang_events_30d = Some(15);
        r.unexpected_shutdowns_30d = Some(3);
        r.whea_errors_30d = Some(2);
        r.oom_kills_30d = Some(6);
        r.ecc_errors = Some(4);
        r.fans = vec![FanInfo {
            name: "fan1".into(),
            rpm: 0,
        }];
        r.max_temp_c = Some(88);
        r.audio_known = true;
        r.mic_known = true;
        r.camera_known = true;
        r.displays_known = true;
        r.top_processes = vec![ProcInfo {
            pid: 4242,
            name: "hog.exe".into(),
            cpu_pct: Some(95.0),
            mem_mb: 1024,
        }];
        let findings = detect(&r);
        let got = codes(&findings);
        for code in [
            "GPU_DRIVER_GENERIC",
            "DEVICE_PROBLEM",
            "GPU_TDR_RESETS",
            "SYSTEM_FREEZES_SUSPECTED",
            "UNEXPECTED_SHUTDOWNS",
            "HARDWARE_ERRORS_WHEA",
            "OOM_KILLER",
            "RAM_ERRORS_FOUND",
            "FAN_NOT_SPINNING",
            "AUDIO_DEVICE_MISSING",
            "MIC_DEVICE_MISSING",
            "CAMERA_DEVICE_MISSING",
            "DISPLAY_NOT_DETECTED",
            "TOP_PROCESS_HOG",
        ] {
            assert!(got.contains(&code), "missing {code} in {got:?}");
        }
        // Healthy GPU + cool stopped fan + present devices stay silent.
        let mut ok = healthy();
        ok.gpus = vec![GpuInfo {
            name: "Intel UHD".into(),
            vendor: "Intel".into(),
            driver_version: Some("31.0".into()),
            driver_age_years: Some(1),
            generic_driver: false,
            status_ok: true,
        }];
        ok.fans = vec![FanInfo {
            name: "fan1".into(),
            rpm: 0,
        }];
        ok.max_temp_c = Some(45);
        // One spinning fan + idle zero headers at high temp: no finding.
        ok.fans = vec![
            FanInfo {
                name: "fan1".into(),
                rpm: 2400,
            },
            FanInfo {
                name: "fan2".into(),
                rpm: 0,
            },
        ];
        ok.max_temp_c = Some(88);
        assert!(
            !codes(&detect(&ok)).contains(&"FAN_NOT_SPINNING"),
            "unpopulated fan headers must not false-positive"
        );
        ok.max_temp_c = Some(45);
        ok.audio_devices = vec!["speakers".into()];
        ok.audio_known = true;
        assert!(detect(&ok).is_empty(), "{:?}", codes(&detect(&ok)));
    }

    #[test]
    fn defender_states() {
        let mut r = healthy();
        r.defender_realtime = Some(false);
        r.defender_signature_age_days = Some(30);
        let findings = detect(&r);
        let got = codes(&findings);
        assert!(got.contains(&"DEFENDER_DISABLED"));
        assert!(got.contains(&"DEFENDER_STALE"));
    }
}
