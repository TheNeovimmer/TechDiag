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
