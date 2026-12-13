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
pub struct DiskInfo {
    pub mount: String,
    pub total_mb: u64,
    pub free_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BatteryInfo {
    pub percent: Option<i64>,
    pub health_pct: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProblemDevice {
    pub name: String,
    pub class: String,
    pub problem: String,
}

/// Raw facts gathered by the platform probe. Everything here is an OS fact;
/// all interpretation lives in the pure detectors (detect.rs).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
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
    pub startup_top: Vec<String>,
}

impl RawSystem {
    /// Stable machine identity for grouping history (no serial number is
    /// required, and none of this is ever sent to an online AI provider).
    pub fn identity_key(&self) -> String {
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
];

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
pub struct RunDetail {
    pub id: i64,
    pub ts: String,
    pub locale: String,
    pub health_score: i64,
    pub raw: RawSystem,
    pub findings: Vec<Finding>,
    pub ai: Option<AiExplanation>,
    pub actions: Vec<ActionRecord>,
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
