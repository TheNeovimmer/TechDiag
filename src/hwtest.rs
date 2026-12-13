//! Automatic hardware-presence checks derived from probe facts.
//! Used by the CLI `test` command and the GUI hardware-test button.
//! Returns (test_code, result[pass|fail|unknown], detail).
use crate::model::RawSystem;

pub fn auto_hw_tests(raw: &RawSystem) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();

    if raw.disks.is_empty() {
        out.push(("DISK_SPACE".into(), "unknown".into(), "-".into()));
    } else {
        let mut worst: Option<(u64, String)> = None;
        for d in &raw.disks {
            if d.total_mb == 0 {
                continue;
            }
            let used = (d.total_mb - d.free_mb.min(d.total_mb)) * 100 / d.total_mb;
            if worst.as_ref().map_or(true, |(w, _)| used > *w) {
                worst = Some((used, d.mount.clone()));
            }
        }
        match worst {
            Some((pct, mount)) => out.push((
                "DISK_SPACE".into(),
                if pct >= 95 { "fail" } else { "pass" }.into(),
                format!("{mount} {pct}%"),
            )),
            None => out.push(("DISK_SPACE".into(), "unknown".into(), "-".into())),
        }
    }

    match &raw.battery {
        None => out.push(("BATTERY".into(), "unknown".into(), "-".into())),
        Some(b) => out.push((
            "BATTERY".into(),
            match b.health_pct {
                Some(h) if h >= 80 => "pass",
                Some(_) => "fail",
                None => "unknown",
            }
            .into(),
            match b.health_pct {
                Some(h) => format!("{h}%"),
                None => match b.percent {
                    Some(p) => format!("{p}% charge"),
                    None => "-".into(),
                },
            },
        )),
    }

    out.push((
        "SMART".into(),
        match raw.smart_health.as_deref() {
            Some(s) if s.eq_ignore_ascii_case("PASSED") || s.eq_ignore_ascii_case("HEALTHY") => {
                "pass"
            }
            Some(_) => "fail",
            None => "unknown",
        }
        .into(),
        raw.smart_health.clone().unwrap_or_else(|| "-".into()),
    ));

    out.push((
        "RAM".into(),
        match raw.total_ram_mb {
            Some(mb) if mb >= 2048 => "pass",
            Some(_) => "fail",
            None => "unknown",
        }
        .into(),
        raw.total_ram_mb
            .map(|mb| format!("{mb} MB"))
            .unwrap_or_else(|| "-".into()),
    ));

    out.push((
        "GPU".into(),
        if raw.gpus.is_empty() {
            "unknown"
        } else {
            "pass"
        }
        .into(),
        if raw.gpus.is_empty() {
            "-".into()
        } else {
            raw.gpus
                .iter()
                .map(|g| format!("{} ({})", g.name, g.vendor))
                .collect::<Vec<_>>()
                .join("; ")
        },
    ));

    out.push((
        "AUDIO".into(),
        match raw.audio_known {
            true if raw.audio_devices.is_empty() => "fail",
            true => "pass",
            false => "unknown",
        }
        .into(),
        if raw.audio_devices.is_empty() {
            "-".into()
        } else {
            raw.audio_devices.join(", ")
        },
    ));

    out.push((
        "WEBCAM".into(),
        if raw.camera_devices.is_empty() {
            "unknown"
        } else {
            "pass"
        }
        .into(),
        if raw.camera_devices.is_empty() {
            "-".into()
        } else {
            raw.camera_devices.join(", ")
        },
    ));

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BatteryInfo, DiskInfo, GpuInfo};

    #[test]
    fn auto_tests_cover_every_piece() {
        let raw = RawSystem {
            total_ram_mb: Some(8192),
            disks: vec![DiskInfo {
                mount: "/".into(),
                total_mb: 1000,
                free_mb: 500,
                model: None,
            }],
            battery: Some(BatteryInfo {
                percent: Some(90),
                health_pct: Some(95),
                cycle_count: None,
            }),
            smart_health: Some("PASSED".into()),
            gpus: vec![GpuInfo {
                name: "Intel UHD".into(),
                vendor: "Intel".into(),
                ..Default::default()
            }],
            audio_devices: vec!["speakers".into()],
            audio_known: true,
            camera_devices: vec!["cam0".into()],
            ..Default::default()
        };
        let tests = auto_hw_tests(&raw);
        let codes: Vec<&str> = tests.iter().map(|t| t.0.as_str()).collect();
        for c in [
            "DISK_SPACE",
            "BATTERY",
            "SMART",
            "RAM",
            "GPU",
            "AUDIO",
            "WEBCAM",
        ] {
            assert!(codes.contains(&c), "missing {c}");
        }
        assert!(tests.iter().all(|t| t.1 == "pass"));
    }
}
