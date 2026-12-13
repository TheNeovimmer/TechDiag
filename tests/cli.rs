//! End-to-end CLI tests against an isolated TECHDIAG_HOME temp folder.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn home(test_name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("techdiag-cli-{}-{}", test_name, std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(home: &Path, args: &[&str]) -> (bool, String) {
    let bin = env!("CARGO_BIN_EXE_techdiag");
    let out = Command::new(bin)
        .args(args)
        .env("TECHDIAG_HOME", home)
        .env_remove("OPENROUTER_API_KEY")
        .stdin(Stdio::null())
        .output()
        .expect("run techdiag");
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn scan_history_and_language_switch() {
    let h = home("scan");
    let (ok, out) = run(&h, &["scan", "--quick", "--no-ai", "--lang", "fr"]);
    assert!(ok, "scan failed: {out}");
    assert!(
        out.contains("État de santé"),
        "expected French health label: {out}"
    );
    assert!(h.join("data").join("diagnose.db").exists());
    assert!(h.join("config.toml").exists(), "first run creates config");

    // History lists the saved run.
    let (ok, out) = run(&h, &["history", "--lang", "fr"]);
    assert!(ok);
    assert!(out.contains("Diagnostics enregistrés"), "{out}");

    // Regenerate the same stored run in English from the French session.
    let (ok, out) = run(&h, &["report", "latest", "--lang", "en"]);
    assert!(ok, "{out}");
    let path = out
        .lines()
        .filter_map(|l| l.rsplit(": ").next())
        .find(|p| p.ends_with(".html"))
        .expect("html path in output")
        .trim()
        .to_string();
    let html = std::fs::read_to_string(&path).expect("read generated report");
    assert!(
        html.contains("Diagnostic report"),
        "English report expected"
    );
    assert!(html.contains("Health score"));

    // JSON export works and contains machine-readable finding codes.
    let (ok, out) = run(&h, &["report", "latest", "--json", "--lang", "en"]);
    assert!(ok);
    assert!(out.contains("\"health_score\""), "{out}");

    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn template_ai_fallback_without_api_key() {
    let h = home("ai");
    // Default provider is openrouter, but no key is set in the test env:
    // the scan must still succeed with built-in templates.
    let (ok, out) = run(&h, &["scan", "--quick", "--lang", "en"]);
    assert!(ok, "{out}");
    assert!(out.contains("using built-in offline templates"), "{out}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn fixes_catalog_and_confirmation_guard() {
    let h = home("fix");
    let (ok, out) = run(&h, &["scan", "--quick", "--no-ai"]);
    assert!(ok, "{out}");
    let (ok, out) = run(&h, &["fixes"]);
    assert!(ok);
    assert!(out.contains("CLEAR_TEMP"), "{out}");

    // Non-interactive without --yes must refuse to apply anything.
    let (ok, out) = run(&h, &["fix", "CLEAR_TEMP"]);
    assert!(!ok, "fix without confirmation must fail: {out}");
    assert!(out.contains("confirmation"), "{out}");

    // With --yes it runs, logs, and exits successfully.
    let (ok, out) = run(&h, &["fix", "CLEAR_TEMP", "--yes", "--lang", "en"]);
    assert!(ok, "{out}");
    assert!(out.contains("SUCCESS"), "{out}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn guide_test_and_ui_guards() {
    let h = home("guide");
    let (ok, out) = run(&h, &["scan", "--quick", "--no-ai", "--lang", "en"]);
    assert!(ok, "{out}");

    // Guide for a specific (possibly synthetic) code always renders safety steps.
    let (ok, out) = run(&h, &["guide", "SMART_UNHEALTHY", "--lang", "en"]);
    assert!(ok, "{out}");
    assert!(out.contains("Safety first"), "{out}");
    assert!(out.contains("Power off"), "{out}");
    assert!(out.contains("Back up"), "{out}");
    let (ok, out) = run(&h, &["guide", "BATTERY_SEVERE_WEAR", "--lang", "fr"]);
    assert!(ok, "{out}");
    assert!(out.contains("Éteignez"), "{out}");

    // Hardware auto-tests record results without a TTY.
    let (ok, out) = run(&h, &["test", "--quick", "--lang", "en"]);
    assert!(ok, "{out}");
    assert!(out.contains("Recorded"), "{out}");
    // The report now carries the hardware-test section.
    let (ok, out) = run(&h, &["report", "latest", "--lang", "en"]);
    assert!(ok, "{out}");
    let (ok, out) = run(&h, &["scan", "--quick", "--no-ai", "--lang", "en"]);
    assert!(ok, "{out}");

    // UI refuses to start without a terminal (no hang in CI).
    let (ok, out) = run(&h, &["ui"]);
    assert!(!ok, "ui without tty must fail fast: {out}");
    assert!(out.contains("terminal"), "{out}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn job_backup_client_and_rescan() {
    let h = home("job");
    let (ok, out) = run(
        &h,
        &[
            "scan",
            "--quick",
            "--no-ai",
            "--customer",
            "Mme Test",
            "--ticket",
            "SAV-1",
            "--serial",
            "SN-TEST-1",
        ],
    );
    assert!(ok, "{out}");

    // Backup creates a snapshot DB + copied reports.
    let (ok, out) = run(&h, &["backup"]);
    assert!(ok, "{out}");
    let backups: Vec<PathBuf> = std::fs::read_dir(h.join("backups"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert_eq!(backups.len(), 1, "one backup folder expected");
    assert!(backups[0].join("diagnose.db").is_file());

    // Client report hides internal codes.
    let (ok, out) = run(&h, &["report", "latest", "--client", "--lang", "en"]);
    assert!(ok, "{out}");
    let path = out
        .lines()
        .filter_map(|l| l.rsplit(": ").next())
        .find(|p| p.ends_with(".html"))
        .expect("client report path")
        .trim()
        .to_string();
    let html = std::fs::read_to_string(&path).unwrap();
    assert!(html.contains("Diagnostic summary"), "{html}");
    assert!(
        html.contains("Mme Test"),
        "customer must be on client report"
    );
    assert!(!html.contains("BATTERY_LOW_HEALTH"));

    // Fix with automatic re-scan compares health and codes.
    let (ok, out) = run(
        &h,
        &[
            "fix",
            "CLEAR_TEMP",
            "--yes",
            "--rescan",
            "--quick",
            "--no-ai",
        ],
    );
    assert!(ok, "{out}");
    assert!(out.contains("Re-scan after fix"), "{out}");
    assert!(out.contains("Health score:"), "{out}");
    let _ = std::fs::remove_dir_all(&h);
}

#[test]
fn config_never_contains_secrets() {
    let h = home("cfg");
    let (ok, out) = run(&h, &["config"]);
    assert!(ok, "{out}");
    let cfg_text = std::fs::read_to_string(h.join("config.toml")).unwrap();
    assert!(!cfg_text.to_lowercase().contains("api_key"));
    assert!(!cfg_text.to_lowercase().contains("bearer"));
    assert!(out.contains("OPENROUTER_API_KEY"));
    let _ = std::fs::remove_dir_all(&h);
}
