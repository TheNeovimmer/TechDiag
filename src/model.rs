//! Core data model. Findings store machine-readable codes + params (never
//! translated sentences) so a saved run can be re-rendered in en or fr.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Critical => "critical",
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
            Severity::Info => "info",
        }
    }
    pub fn weight(&self) -> i64 {
        match self {
            Severity::Critical => 25,
            Severity::High => 12,
            Severity::Medium => 6,
            Severity::Low => 2,
            Severity::Info => 0,
        }
    }
    pub fn sort_rank(&self) -> u8 {
        match self {
            Severity::Critical => 0,
            Severity::High => 1,
            Severity::Medium => 2,
            Severity::Low => 3,
            Severity::Info => 4,
        }
    }
    pub fn i18n_key(&self) -> String {
        format!("sev.{}", self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub severity: Severity,
    pub params: BTreeMap<String, String>,
}

impl Finding {
    pub fn new(code: &str, severity: Severity, params: Vec<(String, String)>) -> Self {
        Finding {
            code: code.to_string(),
            severity,
            params: params.into_iter().collect(),
        }
    }
    pub fn title(&self, lang: &str) -> String {
        let p: Vec<(&str, &str)> = self
            .params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        crate::i18n::tr(lang, &format!("finding.{}.title", self.code), &p)
    }
    pub fn description(&self, lang: &str) -> String {
        let p: Vec<(&str, &str)> = self
            .params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        crate::i18n::tr(lang, &format!("finding.{}.desc", self.code), &p)
    }
    pub fn action(&self, lang: &str) -> String {
        let p: Vec<(&str, &str)> = self
            .params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        crate::i18n::tr(lang, &format!("finding.{}.action", self.code), &p)
    }
}

/// Deterministic health score 0..=100. Deductions are capped per finding
/// code (30) so a machine with 20 identical device errors is not scored
/// identically to a machine failing 20 different subsystems.
pub fn health_score(findings: &[Finding]) -> i64 {
    let mut per_code: BTreeMap<&str, i64> = BTreeMap::new();
    for f in findings {
        *per_code.entry(f.code.as_str()).or_insert(0) += f.severity.weight();
    }
    let deduct: i64 = per_code.values().map(|v| (*v).min(30)).sum();
    (100 - deduct).clamp(0, 100)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DiskInfo {
    pub mount: String,
    pub total_mb: u64,
    pub free_mb: u64,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BatteryInfo {
    pub percent: Option<i64>,
    pub health_pct: Option<i64>,
    pub cycle_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProblemDevice {
    pub name: String,
    pub class: String,
    pub problem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GpuInfo {
    pub name: String,
    /// "NVIDIA" | "AMD" | "Intel" | "Unknown"
    pub vendor: String,
    pub driver_version: Option<String>,
    pub driver_age_years: Option<i64>,
    pub generic_driver: bool,
    pub status_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FanInfo {
    pub name: String,
    pub rpm: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DisplayInfo {
    pub name: String,
    pub resolution: Option<String>,
    pub refresh_hz: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NetworkInfo {
    pub name: String,
    pub is_up: Option<bool>,
    pub link_mbps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProcInfo {
    pub pid: i64,
    pub name: String,
    pub cpu_pct: Option<f64>,
    pub mem_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BenchmarkInfo {
    pub cpu_ops_per_sec: Option<u64>,
    pub ram_mb_per_sec: Option<u64>,
    pub disk_read_mb_per_sec: Option<u64>,
    pub disk_write_mb_per_sec: Option<u64>,
}

/// Raw facts gathered by the platform probe. Everything here is an OS fact;
/// all interpretation lives in the pure detectors (detect.rs).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RawSystem {
    pub hostname: String,
    pub os_name: String,
    pub os_version: String,
    pub arch: String,
    pub machine_model: Option<String>,
    pub cpu_model: Option<String>,
    pub cpu_cores: Option<usize>,
    pub load_1m: Option<f64>,
    pub total_ram_mb: Option<u64>,
    pub available_ram_mb: Option<u64>,
    pub uptime_secs: Option<u64>,
    pub disks: Vec<DiskInfo>,
    pub battery: Option<BatteryInfo>,
    pub problem_devices: Vec<ProblemDevice>,
    /// Linux PCI devices with no kernel driver in use: "name (slot)".
    pub driverless_devices: Vec<String>,
    pub failed_services: Vec<String>,
    pub system_errors_7d: Option<i64>,
    pub pkg_manager: Option<String>,
    pub pending_updates: Vec<String>,
    /// Windows only.
    pub defender_realtime: Option<bool>,
    pub defender_signature_age_days: Option<i64>,
    /// "PASSED" / "FAILED" / None when unknown.
    pub smart_health: Option<String>,
    pub startup_programs: Vec<String>,
    pub boot_time_secs: Option<i64>,
    pub crash_dumps_count: Option<i64>,
    pub crash_dump_latest: Option<String>,
    pub pending_reboot: Option<bool>,
    pub max_temp_c: Option<i64>,
    pub bios_age_years: Option<i64>,
    // --- Deep diagnostics (v0.2) ---
    pub gpus: Vec<GpuInfo>,
    pub hang_events_30d: Option<i64>,
    pub unexpected_shutdowns_30d: Option<i64>,
    pub whea_errors_30d: Option<i64>,
    pub gpu_tdr_count_30d: Option<i64>,
    pub oom_kills_30d: Option<i64>,
    pub ecc_errors: Option<i64>,
    /// Last Windows Memory Diagnostic result detail, if readable.
    pub memtest_detail: Option<String>,
    pub fans: Vec<FanInfo>,
    pub audio_devices: Vec<String>,
    pub audio_known: bool,
    pub mic_devices: Vec<String>,
    pub mic_known: bool,
    pub camera_devices: Vec<String>,
    pub camera_known: bool,
    pub displays: Vec<DisplayInfo>,
    pub displays_known: bool,
    pub network_adapters: Vec<NetworkInfo>,
    pub network_known: bool,
    pub top_processes: Vec<ProcInfo>,
    pub benchmarks: BenchmarkInfo,
    // --- Windows-first pack (v0.3) ---
    pub windows_activated: Option<bool>,
    pub system_manufacturer: Option<String>,
    pub serial_number: Option<String>,
    pub is_virtual: bool,
}

impl RawSystem {
    /// Stable machine identity for grouping history (no serial number is
    /// required, and none of this is ever sent to an online AI provider).
    pub fn identity_key(&self) -> String {
        if let Some(serial) = &self.serial_number {
            if !serial.trim().is_empty() {
                return format!("SN:{serial}");
            }
        }
        format!(
            "{}|{}|{}",
            self.hostname,
            self.machine_model.clone().unwrap_or_default(),
            self.os_name
        )
    }
}

/// One entry of the safe fix catalog. Fixes are coded actions only;
/// the AI may recommend them but can never invent or execute a command.
pub struct FixDef {
    pub code: &'static str,
    pub risk: &'static str, // "L1" | "L2"
    pub finding_codes: &'static [&'static str],
    pub may_reboot: bool,
}

pub const FIX_CATALOG: &[FixDef] = &[
    FixDef {
        code: "CLEAR_TEMP",
        risk: "L1",
        finding_codes: &["DISK_HIGH_USAGE", "DISK_CRITICAL_USAGE"],
        may_reboot: false,
    },
    FixDef {
        code: "FLUSH_DNS",
        risk: "L1",
        finding_codes: &[],
        may_reboot: false,
    },
    FixDef {
        code: "RESTART_SERVICE",
        risk: "L2",
        finding_codes: &["FAILED_SERVICE"],
        may_reboot: false,
    },
    FixDef {
        code: "UPDATE_SYSTEM",
        risk: "L2",
        finding_codes: &["UPDATES_PENDING"],
        may_reboot: true,
    },
    FixDef {
        code: "UPDATE_DRIVERS",
        risk: "L2",
        finding_codes: &[
            "DEVICE_PROBLEM",
            "DRIVER_NO_MODULE",
            "GPU_DRIVER_GENERIC",
            "GPU_DRIVER_OLD",
            "UPDATES_PENDING",
        ],
        may_reboot: true,
    },
    FixDef {
        code: "SFC_REPAIR",
        risk: "L2",
        finding_codes: &["SYSTEM_ERRORS_MANY"],
        may_reboot: true,
    },
    FixDef {
        code: "DISM_REPAIR",
        risk: "L2",
        finding_codes: &["SYSTEM_ERRORS_MANY"],
        may_reboot: false,
    },
    FixDef {
        code: "DEFENDER_SCAN",
        risk: "L2",
        finding_codes: &["DEFENDER_DISABLED", "DEFENDER_STALE"],
        may_reboot: false,
    },
    FixDef {
        code: "NETWORK_RESET",
        risk: "L1",
        finding_codes: &[],
        may_reboot: true,
    },
    FixDef {
        code: "VACUUM_JOURNAL",
        risk: "L1",
        finding_codes: &[
            "DISK_HIGH_USAGE",
            "DISK_CRITICAL_USAGE",
            "SYSTEM_ERRORS_MANY",
        ],
        may_reboot: false,
    },
    FixDef {
        code: "REBOOT_SYSTEM",
        risk: "L2",
        finding_codes: &["REBOOT_PENDING", "LONG_UPTIME"],
        may_reboot: true,
    },
    FixDef {
        code: "SCHEDULE_MEMTEST",
        risk: "L2",
        finding_codes: &["RAM_ERRORS_FOUND"],
        may_reboot: true,
    },
    FixDef {
        code: "CHECK_DISK",
        risk: "L2",
        finding_codes: &[
            "DISK_HIGH_USAGE",
            "DISK_CRITICAL_USAGE",
            "SYSTEM_ERRORS_MANY",
        ],
        may_reboot: false,
    },
    FixDef {
        code: "TERMINATE_HOG_PROCESS",
        risk: "L2",
        finding_codes: &["TOP_PROCESS_HOG"],
        may_reboot: false,
    },
    FixDef {
        code: "CLEAR_PKG_CACHE",
        risk: "L1",
        finding_codes: &["DISK_HIGH_USAGE", "DISK_CRITICAL_USAGE"],
        may_reboot: false,
    },
    FixDef {
        code: "EXPORT_DRIVERS",
        risk: "L1",
        finding_codes: &["DEVICE_PROBLEM", "GPU_DRIVER_GENERIC", "GPU_DRIVER_OLD"],
        may_reboot: false,
    },
];

/// SAV job metadata attached to a scan run (stored locally in SQLite).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobInfo {
    pub customer: Option<String>,
    pub ticket: Option<String>,
    pub technician: Option<String>,
    pub serial: Option<String>,
    pub notes: Option<String>,
}

impl JobInfo {
    fn clean(v: &Option<String>) -> Option<String> {
        v.as_ref().and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        })
    }
    pub fn cleaned(&self) -> JobInfo {
        JobInfo {
            customer: Self::clean(&self.customer),
            ticket: Self::clean(&self.ticket),
            technician: Self::clean(&self.technician),
            serial: Self::clean(&self.serial),
            notes: Self::clean(&self.notes),
        }
    }
}

pub fn fix_def(code: &str) -> Option<&'static FixDef> {
    FIX_CATALOG.iter().find(|f| f.code == code)
}

pub fn applicable_fixes(findings: &[Finding]) -> Vec<&'static FixDef> {
    FIX_CATALOG
        .iter()
        .filter(|def| {
            findings
                .iter()
                .any(|f| def.finding_codes.contains(&f.code.as_str()))
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiExplanation {
    pub provider: String,
    pub model: String,
    pub locale: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionRecord {
    pub ts: String,
    pub fix_code: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HwTestRecord {
    pub ts: String,
    pub test_code: String,
    pub result: String, // pass | fail | unknown
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunDetail {
    pub id: i64,
    pub ts: String,
    pub locale: String,
    pub health_score: i64,
    pub raw: RawSystem,
    pub findings: Vec<Finding>,
    pub ai: Option<AiExplanation>,
    pub actions: Vec<ActionRecord>,
    #[serde(default)]
    pub hardware_tests: Vec<HwTestRecord>,
    #[serde(default)]
    pub job: JobInfo,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(code: &str, sev: Severity) -> Finding {
        Finding::new(code, sev, vec![])
    }

    #[test]
    fn clean_machine_scores_100() {
        assert_eq!(health_score(&[]), 100);
        assert_eq!(health_score(&[f("X", Severity::Info)]), 100);
    }

    #[test]
    fn per_code_cap_applies() {
        let many: Vec<Finding> = (0..10)
            .map(|_| f("DEVICE_PROBLEM", Severity::Critical))
            .collect();
        // 10 * 25 = 250, capped at 30 for this single code
        assert_eq!(health_score(&many), 70);
    }

    #[test]
    fn finding_text_localized_same_code() {
        let finding = Finding::new(
            "BATTERY_LOW_HEALTH",
            Severity::Low,
            vec![("health".into(), "62".into())],
        );
        assert!(finding.title("en").contains("62%"));
        assert!(finding.title("fr").contains("62%"));
        assert_ne!(finding.title("en"), finding.title("fr"));
    }
}
