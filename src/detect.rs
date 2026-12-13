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
