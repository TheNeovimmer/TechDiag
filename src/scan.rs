//! Shared scan pipeline used by the CLI, TUI and GUI:
//! probe -> detect (+ benchmark regression) -> save -> AI explain -> reports.
use crate::ai;
use crate::db::Db;
use crate::detect;
use crate::model::{AiExplanation, Finding, JobInfo, RunDetail};
use crate::probe;
use crate::report;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub quick: bool,
    pub no_ai: bool,
    pub provider: String,
    pub model: String,
    pub locale: String,
    pub job: JobInfo,
}

impl Default for ScanRequest {
    fn default() -> Self {
        ScanRequest {
            quick: false,
            no_ai: false,
            provider: "template".to_string(),
            model: "builtin".to_string(),
            locale: "en".to_string(),
            job: JobInfo::default(),
        }
    }
}

pub struct ScanOutcome {
    pub detail: RunDetail,
    pub ai_fallback_reason: Option<String>,
    pub html_path: PathBuf,
    pub json_path: PathBuf,
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn add_benchmark_regressions(db: &Db, raw: &crate::model::RawSystem, findings: &mut Vec<Finding>) {
    if let Ok(Some(prev_id)) = db.latest_id() {
        if let Ok(Some(prev)) = db.load_run(prev_id) {
            if prev.raw.identity_key() == raw.identity_key() {
                let metrics: [(&str, Option<u64>, Option<u64>); 4] = [
                    (
                        "CPU",
                        prev.raw.benchmarks.cpu_ops_per_sec,
                        raw.benchmarks.cpu_ops_per_sec,
                    ),
                    (
                        "RAM",
                        prev.raw.benchmarks.ram_mb_per_sec,
                        raw.benchmarks.ram_mb_per_sec,
                    ),
                    (
                        "Disk read",
                        prev.raw.benchmarks.disk_read_mb_per_sec,
                        raw.benchmarks.disk_read_mb_per_sec,
                    ),
                    (
                        "Disk write",
                        prev.raw.benchmarks.disk_write_mb_per_sec,
                        raw.benchmarks.disk_write_mb_per_sec,
                    ),
                ];
                for (metric, before, after) in metrics {
                    if let (Some(b), Some(a)) = (before, after) {
                        if b > 0 && a < b * 3 / 5 {
                            findings.push(Finding::new(
                                "PERF_REGRESSION",
                                crate::model::Severity::Medium,
                                vec![
                                    ("metric".into(), metric.into()),
                                    ("before".into(), b.to_string()),
                                    ("after".into(), a.to_string()),
                                ],
                            ));
                        }
                    }
                }
            }
        }
    }
}

pub fn perform_scan(base: &Path, req: &ScanRequest) -> Result<ScanOutcome, String> {
    let db = Db::open(base)?;
    let raw = probe::collect(req.quick);
    let mut findings = detect::detect(&raw);
    add_benchmark_regressions(&db, &raw, &mut findings);
    let health = crate::model::health_score(&findings);
    let ts = crate::db::utc_now_iso();
    let job = req.job.cleaned();
    // Effective serial for identity/reporting: job override wins over probe.
    let mut raw = raw;
    if job.serial.is_some() {
        raw.serial_number = job.serial.clone();
    }
    let run_id = db.save_run(&raw, &findings, health, &req.locale, &ts, &job)?;

    let mut fallback_reason = None;
    if !req.no_ai {
        let outcome = ai::explain(&req.provider, &req.model, &req.locale, &findings, health);
        fallback_reason = outcome.fallback_reason.clone();
        let _ = db.save_ai(
            run_id,
            &AiExplanation {
                provider: outcome.provider_used.clone(),
                model: outcome.model_used.clone(),
                locale: req.locale.clone(),
                text: outcome.text,
            },
        );
    }

    let detail = db
        .load_run(run_id)?
        .ok_or_else(|| "saved run could not be reloaded".to_string())?;
    let reports_dir = base.join("reports");
    std::fs::create_dir_all(&reports_dir).map_err(|e| e.to_string())?;
    let stem = format!("{}-run{}", sanitize(&raw.hostname), run_id);
    let html_path = reports_dir.join(format!("{stem}.html"));
    let json_path = reports_dir.join(format!("{stem}.json"));
    let _ = std::fs::write(&html_path, report::html_report(&detail, &req.locale));
    if let Ok(json) = serde_json::to_string_pretty(&detail) {
        let _ = std::fs::write(&json_path, json);
    }
    Ok(ScanOutcome {
        detail,
        ai_fallback_reason: fallback_reason,
        html_path,
        json_path,
    })
}
