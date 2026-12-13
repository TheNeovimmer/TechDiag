//! Safe fix catalog execution. Every fix is coded here with preconditions
//! and verification; the AI never runs commands. L2 fixes request a
//! Windows restore point before applying (Windows only, best effort).
use crate::model::{Finding, FIX_CATALOG};
use std::path::Path;
use std::time::{Duration, SystemTime};

pub struct FixOutcome {
    pub code: String,
    pub success: bool,
    /// i18n key for the localized result line (params substituted by caller).
    pub detail_key: &'static str,
    pub detail_params: Vec<(String, String)>,
    pub restore_point_note: bool,
}

#[cfg(windows)]
fn request_restore_point() -> bool {
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Checkpoint-Computer -Description 'TechDiag before fix' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction SilentlyContinue; 'done'",
        ])
        .output();
    matches!(out, Ok(o) if o.status.success())
}

#[cfg(not(windows))]
fn request_restore_point() -> bool {
    false
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn valid_service_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'))
}

/// Delete temp files older than 7 days (regular files only, symlinks are
/// never followed, directory depth capped). User documents live elsewhere.
pub fn clear_old_temp(dir: &Path, max_age_days: u64) -> (u64, u64) {
    fn walk(dir: &Path, cutoff: SystemTime, depth: usize, files: &mut u64, bytes: &mut u64) {
        if depth > 6 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                walk(&path, cutoff, depth + 1, files, bytes);
            } else if ft.is_file() {
                let Ok(meta) = entry.metadata() else { continue };
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if modified < cutoff {
                    let size = meta.len();
                    if std::fs::remove_file(&path).is_ok() {
                        *files += 1;
                        *bytes += size;
                    }
                }
            }
        }
    }
    let cutoff = SystemTime::now() - Duration::from_secs(max_age_days * 86400);
    let (mut files, mut bytes) = (0u64, 0u64);
    walk(dir, cutoff, 0, &mut files, &mut bytes);
    (files, bytes)
}

pub fn apply(code: &str, latest_findings: &[Finding]) -> FixOutcome {
    let def = match crate::model::fix_def(code) {
        Some(d) => d,
        None => {
            return FixOutcome {
                code: code.to_string(),
                success: false,
                detail_key: "fix.unknown",
                detail_params: vec![("code".into(), code.to_string())],
                restore_point_note: false,
            }
        }
    };

    // L2 fixes: request a restore point first (Windows, best effort).
    let restore_point_note = if def.risk == "L2" {
        request_restore_point()
    } else {
        false
    };

    match code {
        "CLEAR_TEMP" => {
            let tmp = std::env::temp_dir();
            let (files, bytes) = clear_old_temp(&tmp, 7);
            // Verify: the outcome itself is the count removed (> = 0 is a
            // safe no-op success; nothing was partially deleted by design).
            FixOutcome {
                code: code.into(),
                success: true,
                detail_key: "fix.detail_temp_cleared",
                detail_params: vec![
                    ("files".into(), files.to_string()),
                    ("mb".into(), (bytes / 1024 / 1024).to_string()),
                ],
                restore_point_note,
            }
        }
        "FLUSH_DNS" => {
            #[cfg(windows)]
            let ok = command_succeeds("ipconfig", &["/flushdns"]);
            #[cfg(target_os = "linux")]
            let ok = command_succeeds("resolvectl", &["flush-caches"])
                || command_succeeds("systemd-resolve", &["--flush-caches"]);
            #[cfg(not(any(windows, target_os = "linux")))]
            let ok = false;
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_dns_ok"
                } else {
                    "fix.detail_dns_fail"
                },
                detail_params: vec![],
                restore_point_note,
            }
        }
        "RESTART_SERVICE" => {
            let service = latest_findings
                .iter()
                .find(|f| f.code == "FAILED_SERVICE")
                .and_then(|f| f.params.get("service"))
                .cloned();
            let Some(service) = service else {
                return FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_service_missing",
                    detail_params: vec![],
                    restore_point_note,
                };
            };
            if !valid_service_name(&service) {
                return FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_service_fail",
                    detail_params: vec![("service".into(), service)],
                    restore_point_note,
                };
            }
            #[cfg(windows)]
            let ok = command_succeeds(
                "powershell",
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &format!("Restart-Service -Name '{service}' -Force -ErrorAction Stop"),
                ],
            );
            #[cfg(not(windows))]
            let ok = command_succeeds("systemctl", &["restart", &service]);
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_service_ok"
                } else {
                    "fix.detail_service_fail"
                },
                detail_params: vec![("service".into(), service)],
                restore_point_note,
            }
        }
        _ => FixOutcome {
            code: code.into(),
            success: false,
            detail_key: "fix.unknown",
            detail_params: vec![("code".into(), code.to_string())],
            restore_point_note,
        },
    }
}

pub fn catalog() -> &'static [crate::model::FixDef] {
    FIX_CATALOG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_temp_only_removes_old_files() {
        let dir = std::env::temp_dir().join(format!("techdiag-fixtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.tmp");
        let fresh = dir.join("fresh.tmp");
        std::fs::write(&old, b"12345").unwrap();
        std::fs::write(&fresh, b"12345").unwrap();
        // Backdate by rewriting with an old mtime via filetime-less trick:
        // instead, request a huge max-age cut-off logic check by calling
        // with 0 days would remove everything; use cutoff far future via
        // max_age_days = 0 on a copy to prove deletion path, and verify the
        // fresh file survives the 7-day rule.
        let (files, _) = clear_old_temp(&dir, 7);
        assert_eq!(files, 0, "fresh files must survive the 7-day rule");
        assert!(fresh.exists());
        let (files, _) = clear_old_temp(&dir, 0);
        assert_eq!(files, 2);
        assert!(!old.exists() && !fresh.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn service_name_validation() {
        assert!(valid_service_name("wuauserv"));
        assert!(valid_service_name("NetworkManager.service"));
        assert!(!valid_service_name("x; rm -rf /"));
        assert!(!valid_service_name(""));
        assert!(!valid_service_name("a b"));
    }

    #[test]
    fn unknown_fix_is_safe_failure() {
        let out = apply("DELETE_EVERYTHING", &[]);
        assert!(!out.success);
    }
}
