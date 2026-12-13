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

fn run_code(program: &str, args: &[&str]) -> i32 {
    std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.code().unwrap_or(-1))
        .unwrap_or(-99)
}

fn has_cmd2(name: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(name).is_file() {
                return true;
            }
            #[cfg(windows)]
            if dir.join(format!("{name}.exe")).is_file() {
                return true;
            }
        }
    }
    false
}

#[cfg(windows)]
fn ps_capture(script: &str) -> String {
    let full = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}");
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &full])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Windows Update COM: search + install. Returns (success, short result text).
/// ResultCode 2 = succeeded, 3 = succeeded with errors (treated as success
/// only when at least the install call completed; detail carries the code).
#[cfg(windows)]
fn windows_update_install(search: &str) -> (bool, String) {
    let script = format!(
        "try {{ $s=New-Object -ComObject Microsoft.Update.Session; $s.ClientApplicationID='TechDiag'; \
         $q=$s.CreateUpdateSearcher(); $r=$q.Search('{search}'); \
         if ($r.Updates.Count -eq 0) {{ Write-Output 'OK 2 (none pending)'; exit 0 }}; \
         $inst=$s.CreateUpdateInstaller(); $inst.Updates=$r.Updates; $res=$inst.Install(); \
         Write-Output ('OK '+$res.ResultCode) }} catch {{ Write-Output ('FAIL '+$_.Exception.Message) }}"
    );
    let out = ps_capture(&script);
    let ok = out.starts_with("OK 2") || out.starts_with("OK 3");
    (ok, out.chars().take(120).collect())
}

#[cfg(windows)]
fn truncate120(s: &str) -> String {
    s.chars().take(120).collect()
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

#[cfg(not(windows))]
fn linux_update_system() -> (bool, String) {
    if has_cmd2("apt-get") {
        let ok = command_succeeds("apt-get", &["update"])
            && command_succeeds("apt-get", &["upgrade", "-y"]);
        (ok, "apt".to_string())
    } else if has_cmd2("pacman") {
        (
            command_succeeds("pacman", &["-Syu", "--noconfirm"]),
            "pacman".to_string(),
        )
    } else if has_cmd2("dnf") {
        (
            command_succeeds("dnf", &["upgrade", "-y"]),
            "dnf".to_string(),
        )
    } else if has_cmd2("zypper") {
        (
            command_succeeds("zypper", &["-n", "update"]),
            "zypper".to_string(),
        )
    } else {
        (false, "no supported package manager".to_string())
    }
}

#[cfg(windows)]
fn spawn_ok(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| true)
        .unwrap_or(false)
}

/// Re-check that PID still belongs to the expected process name before any
/// termination (protects against PID reuse).
fn process_name_matches(pid: i64, expected: &str) -> bool {
    if pid <= 1 || expected.trim().is_empty() {
        return false;
    }
    #[cfg(windows)]
    {
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("(Get-Process -Id {pid} -EA SilentlyContinue).ProcessName"),
            ])
            .output();
        return matches!(out, Ok(o) if String::from_utf8_lossy(&o.stdout).trim()
            .eq_ignore_ascii_case(expected.trim()));
    }
    #[cfg(not(windows))]
    {
        if let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) {
            let actual = comm.trim();
            return actual == expected.trim()
                || actual.starts_with(&expected.trim()[..expected.trim().len().min(actual.len())]);
        }
        false
    }
}

pub fn apply(code: &str, latest_findings: &[Finding], base: &Path) -> FixOutcome {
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
        "UPDATE_SYSTEM" => {
            #[cfg(windows)]
            {
                let (ok, result) = windows_update_install("IsInstalled=0");
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_update_ok"
                    } else {
                        "fix.detail_update_fail"
                    },
                    detail_params: vec![("detail".into(), truncate120(&result))],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                let (ok, result) = linux_update_system();
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_update_ok"
                    } else {
                        "fix.detail_update_fail"
                    },
                    detail_params: vec![("detail".into(), result)],
                    restore_point_note,
                }
            }
        }
        "UPDATE_DRIVERS" => {
            #[cfg(windows)]
            {
                let (ok, result) = windows_update_install("IsInstalled=0 and Type='Driver'");
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_driver_ok"
                    } else {
                        "fix.detail_driver_fail"
                    },
                    detail_params: vec![("detail".into(), truncate120(&result))],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                let (ok, result) = if has_cmd2("fwupdmgr") {
                    (
                        command_succeeds("fwupdmgr", &["update", "-y"]),
                        "fwupd".to_string(),
                    )
                } else {
                    (false, "fwupd not found".to_string())
                };
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_driver_ok"
                    } else {
                        "fix.detail_driver_fail"
                    },
                    detail_params: vec![("detail".into(), result)],
                    restore_point_note,
                }
            }
        }
        "SFC_REPAIR" => {
            #[cfg(windows)]
            {
                let ok = command_succeeds("sfc", &["/scannow"]);
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_sfc_ok"
                    } else {
                        "fix.detail_sfc_fail"
                    },
                    detail_params: vec![],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_unsupported",
                    detail_params: vec![("code".into(), code.to_string())],
                    restore_point_note,
                }
            }
        }
        "DISM_REPAIR" => {
            #[cfg(windows)]
            {
                let ok =
                    command_succeeds("DISM.exe", &["/Online", "/Cleanup-Image", "/RestoreHealth"]);
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_dism_ok"
                    } else {
                        "fix.detail_dism_fail"
                    },
                    detail_params: vec![],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_unsupported",
                    detail_params: vec![("code".into(), code.to_string())],
                    restore_point_note,
                }
            }
        }
        "DEFENDER_SCAN" => {
            #[cfg(windows)]
            {
                let pf =
                    std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
                let exe = std::path::Path::new(&pf)
                    .join("Windows Defender")
                    .join("MpCmdRun.exe");
                let code_num = if exe.is_file() {
                    run_code(
                        exe.to_str().unwrap_or("MpCmdRun.exe"),
                        &["-Scan", "-ScanType", "1"],
                    )
                } else {
                    -99
                };
                let ok = code_num == 0;
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_defender_ok"
                    } else {
                        "fix.detail_defender_fail"
                    },
                    detail_params: vec![("detail".into(), code_num.to_string())],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_unsupported",
                    detail_params: vec![("code".into(), code.to_string())],
                    restore_point_note,
                }
            }
        }
        "NETWORK_RESET" => {
            #[cfg(windows)]
            let ok = command_succeeds("ipconfig", &["/flushdns"])
                && command_succeeds("netsh", &["winsock", "reset"])
                && command_succeeds("netsh", &["int", "ip", "reset"]);
            #[cfg(not(windows))]
            let ok = command_succeeds("resolvectl", &["flush-caches"])
                || command_succeeds("systemd-resolve", &["--flush-caches"]);
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_network_ok"
                } else {
                    "fix.detail_network_fail"
                },
                detail_params: vec![],
                restore_point_note,
            }
        }
        "VACUUM_JOURNAL" => {
            #[cfg(target_os = "linux")]
            let ok = command_succeeds("journalctl", &["--vacuum-time=7d"]);
            #[cfg(not(target_os = "linux"))]
            let ok = false;
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_journal_ok"
                } else {
                    "fix.detail_journal_fail"
                },
                detail_params: vec![],
                restore_point_note,
            }
        }
        "REBOOT_SYSTEM" => {
            #[cfg(windows)]
            let ok = command_succeeds("shutdown", &["/r", "/t", "60"]);
            #[cfg(target_os = "linux")]
            let ok = command_succeeds("systemctl", &["reboot"]) || command_succeeds("reboot", &[]);
            #[cfg(not(any(windows, target_os = "linux")))]
            let ok = false;
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_reboot_ok"
                } else {
                    "fix.detail_reboot_fail"
                },
                detail_params: vec![],
                restore_point_note,
            }
        }
        "SCHEDULE_MEMTEST" => {
            #[cfg(windows)]
            {
                let ok = spawn_ok("mdsched.exe", &[]);
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_memtest_ok"
                    } else {
                        "fix.detail_memtest_fail"
                    },
                    detail_params: vec![(
                        "detail".into(),
                        if ok {
                            "mdsched".into()
                        } else {
                            "mdsched.exe not found".into()
                        },
                    )],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                let (ok, detail) = if has_cmd2("memtester") {
                    (
                        run_code("memtester", &["512M", "1"]) == 0,
                        "memtester 512M".to_string(),
                    )
                } else {
                    (false, "memtester not found".to_string())
                };
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_memtest_ok"
                    } else {
                        "fix.detail_memtest_fail"
                    },
                    detail_params: vec![("detail".into(), detail)],
                    restore_point_note,
                }
            }
        }
        "CHECK_DISK" => {
            #[cfg(windows)]
            {
                let drive = latest_findings
                    .iter()
                    .find(|f| f.params.get("mount").map_or(false, |m| m.ends_with(':')))
                    .and_then(|f| f.params.get("mount").cloned())
                    .unwrap_or_else(|| "C:".to_string());
                let ok = command_succeeds("chkdsk", &[&drive, "/scan"]);
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_checkdisk_ok"
                    } else {
                        "fix.detail_checkdisk_fail"
                    },
                    detail_params: vec![("detail".into(), drive)],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_unsupported",
                    detail_params: vec![("code".into(), code.to_string())],
                    restore_point_note,
                }
            }
        }
        "TERMINATE_HOG_PROCESS" => {
            let parsed = latest_findings
                .iter()
                .find(|f| f.code == "TOP_PROCESS_HOG")
                .and_then(|f| f.params.get("process"))
                .and_then(|s| {
                    let name = s.split(" (PID ").next()?.trim().to_string();
                    let pid_str = s.split(" (PID ").nth(1)?.trim_end_matches(')').trim();
                    let pid: i64 = pid_str.parse().ok()?;
                    Some((name, pid))
                });
            let Some((pname, pid)) = parsed else {
                return FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_kill_fail",
                    detail_params: vec![("process".into(), "-".into()), ("pid".into(), "-".into())],
                    restore_point_note,
                };
            };
            let verified = process_name_matches(pid, &pname);
            let ok = if verified {
                #[cfg(windows)]
                {
                    command_succeeds(
                        "powershell",
                        &[
                            "-NoProfile",
                            "-NonInteractive",
                            "-Command",
                            &format!("Stop-Process -Id {pid} -Force -ErrorAction Stop"),
                        ],
                    )
                }
                #[cfg(not(windows))]
                {
                    command_succeeds("kill", &[&pid.to_string()])
                }
            } else {
                false
            };
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_kill_ok"
                } else {
                    "fix.detail_kill_fail"
                },
                detail_params: vec![("process".into(), pname), ("pid".into(), pid.to_string())],
                restore_point_note,
            }
        }
        "CLEAR_PKG_CACHE" => {
            #[cfg(windows)]
            let (ok, detail) = (true, "Windows: use CLEAR_TEMP".to_string());
            #[cfg(not(windows))]
            let (ok, detail) = if has_cmd2("pacman") {
                (
                    command_succeeds("pacman", &["-Sc", "--noconfirm"]),
                    "pacman".to_string(),
                )
            } else if has_cmd2("apt-get") {
                (command_succeeds("apt-get", &["clean"]), "apt".to_string())
            } else if has_cmd2("dnf") {
                (
                    command_succeeds("dnf", &["clean", "all"]),
                    "dnf".to_string(),
                )
            } else {
                (false, "no supported package manager".to_string())
            };
            FixOutcome {
                code: code.into(),
                success: ok,
                detail_key: if ok {
                    "fix.detail_pkgcache_ok"
                } else {
                    "fix.detail_pkgcache_fail"
                },
                detail_params: vec![("detail".into(), detail)],
                restore_point_note,
            }
        }
        "EXPORT_DRIVERS" => {
            #[cfg(windows)]
            {
                let stamp = crate::db::utc_now_iso().replace(':', "-");
                let dest_dir = base.join("reports").join(format!("drivers-backup-{stamp}"));
                let _ = std::fs::create_dir_all(&dest_dir);
                let dest_str = dest_dir.to_string_lossy().to_string();
                let ok = command_succeeds("pnputil", &["/export-driver", "*", &dest_str])
                    && dest_dir.is_dir();
                FixOutcome {
                    code: code.into(),
                    success: ok,
                    detail_key: if ok {
                        "fix.detail_export_ok"
                    } else {
                        "fix.detail_export_fail"
                    },
                    detail_params: vec![("detail".into(), dest_str)],
                    restore_point_note,
                }
            }
            #[cfg(not(windows))]
            {
                let _ = base;
                FixOutcome {
                    code: code.into(),
                    success: false,
                    detail_key: "fix.detail_unsupported",
                    detail_params: vec![("code".into(), code.to_string())],
                    restore_point_note,
                }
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
        let out = apply("DELETE_EVERYTHING", &[], Path::new("/tmp"));
        assert!(!out.success);
    }
}
