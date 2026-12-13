//! Step-by-step repair guides, generated from finding codes.
//! Hardware guides always start with safety (power, backup, ESD), then
//! code-specific steps, then mandatory verification by re-scan.
use crate::i18n;
use crate::model::{Finding, RunDetail};

pub struct Guide {
    pub code: String,
    pub title: String,
    pub difficulty: String,
    pub time: String,
    pub tools: String,
    pub steps: Vec<String>,
    #[allow(dead_code)] // informational for callers/tests; filtering uses HARDWARE_CODES
    pub is_hardware: bool,
}

pub const HARDWARE_CODES: &[&str] = &[
    "BATTERY_LOW_HEALTH",
    "BATTERY_SEVERE_WEAR",
    "SMART_UNHEALTHY",
    "DISK_CRITICAL_USAGE",
    "DEVICE_PROBLEM",
    "DRIVER_NO_MODULE",
    "LOW_TOTAL_RAM",
    "RAM_PRESSURE",
    "OVERHEAT_RISK",
    "GPU_DRIVER_GENERIC",
    "GPU_DRIVER_OLD",
    "GPU_TDR_RESETS",
    "SYSTEM_FREEZES_SUSPECTED",
    "RAM_ERRORS_FOUND",
    "HARDWARE_ERRORS_WHEA",
    "FAN_NOT_SPINNING",
    "DISPLAY_NOT_DETECTED",
    "AUDIO_DEVICE_MISSING",
    "MIC_DEVICE_MISSING",
    "CAMERA_DEVICE_MISSING",
];

pub fn is_hardware_code(code: &str) -> bool {
    HARDWARE_CODES.contains(&code)
}

fn specific_steps(code: &str) -> Vec<&'static str> {
    match code {
        "BATTERY_LOW_HEALTH" | "BATTERY_SEVERE_WEAR" => {
            vec![
                "guide.BATTERY.1",
                "guide.BATTERY.2",
                "guide.BATTERY.3",
                "guide.BATTERY.4",
            ]
        }
        "SMART_UNHEALTHY" => vec![
            "guide.SMART.1",
            "guide.SMART.2",
            "guide.SMART.3",
            "guide.SMART.4",
        ],
        "DISK_CRITICAL_USAGE" | "DISK_HIGH_USAGE" => {
            vec![
                "guide.DISK.1",
                "guide.DISK.2",
                "guide.DISK.3",
                "guide.DISK.4",
            ]
        }
        "DEVICE_PROBLEM" => vec![
            "guide.DEVICE.1",
            "guide.DEVICE.2",
            "guide.DEVICE.3",
            "guide.DEVICE.4",
        ],
        "DRIVER_NO_MODULE" => vec!["guide.DRIVER.1", "guide.DRIVER.2", "guide.DRIVER.3"],
        "LOW_TOTAL_RAM" | "RAM_PRESSURE" => {
            vec!["guide.RAM.1", "guide.RAM.2", "guide.RAM.3"]
        }
        "OVERHEAT_RISK" => vec![
            "guide.OVERHEAT.1",
            "guide.OVERHEAT.2",
            "guide.OVERHEAT.3",
            "guide.OVERHEAT.4",
        ],
        "GPU_DRIVER_GENERIC" | "GPU_DRIVER_OLD" | "GPU_TDR_RESETS" => {
            vec!["guide.GPU.1", "guide.GPU.2", "guide.GPU.3", "guide.GPU.4"]
        }
        "SYSTEM_FREEZES_SUSPECTED" | "UNEXPECTED_SHUTDOWNS" => {
            vec![
                "guide.FREEZE.1",
                "guide.FREEZE.2",
                "guide.FREEZE.3",
                "guide.FREEZE.4",
            ]
        }
        "RAM_ERRORS_FOUND" | "HARDWARE_ERRORS_WHEA" => {
            vec!["guide.RAMTEST.1", "guide.RAMTEST.2", "guide.RAMTEST.3"]
        }
        "FAN_NOT_SPINNING" => vec!["guide.FAN.1", "guide.FAN.2", "guide.FAN.3"],
        "AUDIO_DEVICE_MISSING"
        | "MIC_DEVICE_MISSING"
        | "CAMERA_DEVICE_MISSING"
        | "DISPLAY_NOT_DETECTED" => vec!["guide.AUDIO.1", "guide.AUDIO.2", "guide.AUDIO.3"],
        "BIOS_OLD" => vec!["guide.BIOS.1", "guide.BIOS.2", "guide.BIOS.3"],
        _ => vec![
            "guide.generic.1",
            "guide.generic.2",
            "guide.generic.3",
            "guide.generic.4",
            "guide.generic.5",
        ],
    }
}

fn difficulty_key(code: &str) -> &'static str {
    match code {
        "BATTERY_SEVERE_WEAR" => "guide.diff_pro",
        "SMART_UNHEALTHY" | "OVERHEAT_RISK" | "RAM_ERRORS_FOUND" | "FAN_NOT_SPINNING" => {
            "guide.diff_hard"
        }
        "LOW_TOTAL_RAM" | "RAM_PRESSURE" | "DEVICE_PROBLEM" | "BATTERY_LOW_HEALTH" | "BIOS_OLD" => {
            "guide.diff_medium"
        }
        _ => "guide.diff_easy",
    }
}

fn time_key(code: &str) -> &'static str {
    match code {
        "SMART_UNHEALTHY" | "OVERHEAT_RISK" | "RAM_ERRORS_FOUND" => "guide.time_long",
        "BATTERY_SEVERE_WEAR" | "BATTERY_LOW_HEALTH" | "LOW_TOTAL_RAM" | "DEVICE_PROBLEM" => {
            "guide.time_medium"
        }
        _ => "guide.time_short",
    }
}

fn tools_key(code: &str) -> &'static str {
    match code {
        "SMART_UNHEALTHY" | "DISK_CRITICAL_USAGE" => "guide.tools_data",
        "BATTERY_LOW_HEALTH"
        | "BATTERY_SEVERE_WEAR"
        | "LOW_TOTAL_RAM"
        | "RAM_PRESSURE"
        | "OVERHEAT_RISK" => "guide.tools_parts",
        _ => "guide.tools_basic",
    }
}

pub fn guide_for(finding: &Finding, lang: &str) -> Guide {
    let difficulty = i18n::tr(lang, difficulty_key(&finding.code), &[]);
    let time = i18n::tr(lang, time_key(&finding.code), &[]);
    let tools = i18n::tr(lang, tools_key(&finding.code), &[]);
    let mut steps: Vec<String> = vec![
        i18n::tr(lang, "guide.safety_power", &[]),
        i18n::tr(lang, "guide.safety_backup", &[]),
        i18n::tr(
            lang,
            "guide.safety_esd",
            &[
                ("difficulty", &difficulty),
                ("time", &time),
                ("tools", &tools),
            ],
        ),
    ];
    for key in specific_steps(&finding.code) {
        steps.push(i18n::tr(lang, key, &[]));
    }
    steps.push(i18n::tr(lang, "guide.verify.1", &[]));
    steps.push(i18n::tr(lang, "guide.verify.2", &[]));
    // Titles of synthetic findings (code given without a scan) may contain
    // unresolved {placeholders}; strip them for display.
    let raw_title = finding.title(lang);
    let mut clean = String::new();
    let mut skip = false;
    for c in raw_title.chars() {
        match c {
            '{' => skip = true,
            '}' => skip = false,
            _ if !skip => clean.push(c),
            _ => {}
        }
    }
    let title = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    Guide {
        code: finding.code.clone(),
        title,
        difficulty,
        time,
        tools,
        steps,
        is_hardware: is_hardware_code(&finding.code),
    }
}

/// Guides for the hardware findings of a run, worst severity first.
pub fn guides_for_run(detail: &RunDetail, lang: &str) -> Vec<Guide> {
    let mut fs: Vec<&Finding> = detail
        .findings
        .iter()
        .filter(|f| is_hardware_code(&f.code))
        .collect();
    fs.sort_by_key(|f| f.severity.sort_rank());
    fs.into_iter().map(|f| guide_for(f, lang)).collect()
}

pub fn render_text(guide: &Guide, lang: &str) -> String {
    let mut out = String::new();
    out.push_str(&i18n::tr(
        lang,
        "guide.for_finding",
        &[("title", &guide.title)],
    ));
    out.push_str(&format!(" ({})\n", guide.code));
    out.push_str(&i18n::tr(lang, "guide.safety_title", &[]));
    out.push_str(":\n");
    for s in &guide.steps {
        out.push_str(&format!("- {s}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RawSystem, RunDetail, Severity};
    use std::collections::BTreeMap;

    fn finding(code: &str) -> Finding {
        let mut p = BTreeMap::new();
        p.insert("health".to_string(), "55".to_string());
        p.insert("status".to_string(), "FAILED".to_string());
        Finding {
            code: code.into(),
            severity: Severity::High,
            params: p,
        }
    }

    #[test]
    fn guide_has_safety_specific_and_verify_steps() {
        let g = guide_for(&finding("SMART_UNHEALTHY"), "en");
        assert!(g.is_hardware);
        assert!(g.steps.len() >= 8);
        assert!(g.steps[0].contains("Power off"));
        assert!(g
            .steps
            .iter()
            .any(|s| s.contains("Back up") || s.contains("back up")));
        assert!(g.steps.iter().any(|s| s.contains("Reinstall")));
        assert!(g.steps.last().unwrap().contains("escalate"));
    }

    #[test]
    fn guide_localized_and_hardware_filter() {
        let fr = guide_for(&finding("BATTERY_SEVERE_WEAR"), "fr");
        assert!(fr.steps[0].contains("Éteignez"));
        assert!(fr.title.contains("très usée"));
        let detail = RunDetail {
            id: 1,
            ts: "2026-01-01T00:00:00Z".into(),
            locale: "en".into(),
            health_score: 80,
            raw: RawSystem::default(),
            findings: vec![finding("SMART_UNHEALTHY"), finding("UPDATES_PENDING")],
            ai: None,
            actions: vec![],
            hardware_tests: vec![],
            job: Default::default(),
        };
        let guides = guides_for_run(&detail, "en");
        assert_eq!(guides.len(), 1);
        assert_eq!(guides[0].code, "SMART_UNHEALTHY");
    }
}
