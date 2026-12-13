//! TechDiag CLI — portable SAV diagnostic tool.
//! Windows first; Linux probing included. English is the default language,
//! French is switchable (--lang fr, config, or GUI later). AI provider is
//! chosen by the user in config.toml (openrouter online or offline template,
//! template = offline). The AI explains; coded checks detect and fix.
use std::path::PathBuf;
use std::process::ExitCode;
use techdiag::model::{AiExplanation, Finding, JobInfo};
use techdiag::{ai, config, db, detect, fixes, guide, i18n, model, probe, report, scan, ui};

#[derive(Default, Debug)]
struct Opts {
    lang: Option<String>,
    provider: Option<String>,
    model: Option<String>,
    service: Option<String>,
    home: Option<PathBuf>,
    customer: Option<String>,
    ticket: Option<String>,
    tech: Option<String>,
    serial: Option<String>,
    notes: Option<String>,
    quick: bool,
    no_ai: bool,
    yes: bool,
    json: bool,
    rescan: bool,
    client: bool,
    positionals: Vec<String>,
}

fn job_from_opts(opts: &Opts) -> JobInfo {
    JobInfo {
        customer: opts.customer.clone(),
        ticket: opts.ticket.clone(),
        technician: opts.tech.clone(),
        serial: opts.serial.clone(),
        notes: opts.notes.clone(),
    }
    .cleaned()
}

fn parse_args() -> Opts {
    let mut o = Opts::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let take_value = |name: &str, inline: Option<&str>, i: &mut usize| -> Option<String> {
            if let Some(v) = inline {
                return Some(v.to_string());
            }
            if *i + 1 < args.len() {
                *i += 1;
                let _ = name;
                return Some(args[*i].clone());
            }
            None
        };
        if let Some(v) = a.strip_prefix("--customer=") {
            o.customer = Some(v.to_string());
        } else if a == "--customer" {
            o.customer = take_value("customer", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--ticket=") {
            o.ticket = Some(v.to_string());
        } else if a == "--ticket" {
            o.ticket = take_value("ticket", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--tech=") {
            o.tech = Some(v.to_string());
        } else if a == "--tech" {
            o.tech = take_value("tech", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--serial=") {
            o.serial = Some(v.to_string());
        } else if a == "--serial" {
            o.serial = take_value("serial", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--notes=") {
            o.notes = Some(v.to_string());
        } else if a == "--notes" {
            o.notes = take_value("notes", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--lang=") {
            o.lang = Some(v.to_string());
        } else if a == "--lang" {
            o.lang = take_value("lang", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--provider=") {
            o.provider = Some(v.to_string());
        } else if a == "--provider" {
            o.provider = take_value("provider", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--model=") {
            o.model = Some(v.to_string());
        } else if a == "--model" {
            o.model = take_value("model", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--service=") {
            o.service = Some(v.to_string());
        } else if a == "--service" {
            o.service = take_value("service", None, &mut i);
        } else if let Some(v) = a.strip_prefix("--home=") {
            o.home = Some(PathBuf::from(v));
        } else if a == "--home" {
            o.home = take_value("home", None, &mut i).map(PathBuf::from);
        } else if a.starts_with("--lang") && a.len() > 6 {
            o.lang = Some(a[6..].trim_start_matches('=').to_string());
        } else {
            match a.as_str() {
                "--quick" => o.quick = true,
                "--no-ai" => o.no_ai = true,
                "--yes" | "-y" => o.yes = true,
                "--json" => o.json = true,
                "--rescan" => o.rescan = true,
                "--client" => o.client = true,
                "-" | "--" => {}
                _ if a.starts_with('-') => { /* ignore unknown flags */ }
                _ => o.positionals.push(a.clone()),
            }
        }
        i += 1;
    }
    o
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

fn print_help(lang: &str) {
    println!("{}", i18n::tr(lang, "help.title", &[]));
    println!("{}", i18n::tr(lang, "help.body", &[]));
}

fn main() -> ExitCode {
    ExitCode::from(run())
}

fn run() -> u8 {
    let opts = parse_args();
    let args_flag =
        std::env::args().any(|a| a == "-h" || a == "--help" || a == "-V" || a == "--version");
    if std::env::args().any(|a| a == "-V" || a == "--version") {
        println!("techdiag {}", env!("CARGO_PKG_VERSION"));
        return 0;
    }
    let command = opts.positionals.first().cloned().unwrap_or_default();
    let pre_lang = opts
        .lang
        .as_deref()
        .map(i18n::normalize_lang)
        .unwrap_or_else(|| "en".to_string());
    if command.is_empty() || command == "help" || args_flag {
        print_help(&pre_lang);
        return 0;
    }

    let base = config::base_dir(opts.home.as_deref());
    let mut cfg = config::load_or_create(&base, true);
    if let Some(p) = &opts.provider {
        cfg.ai.provider = p.clone();
    }
    if let Some(m) = &opts.model {
        cfg.ai.model = m.clone();
    }
    let locale = opts
        .lang
        .as_deref()
        .map(i18n::normalize_lang)
        .unwrap_or_else(|| i18n::normalize_lang(&cfg.app.language));

    match command.as_str() {
        "scan" => cmd_scan(&base, &cfg, &locale, &opts),
        "history" => cmd_history(&base, &locale),
        "report" => cmd_report(&base, &locale, &opts),
        "fixes" => cmd_fixes(&base, &locale),
        "fix" => cmd_fix(&base, &cfg, &locale, &opts),
        "guide" => cmd_guide(&base, &locale, &opts),
        "test" => cmd_test(&base, &locale, &opts),
        "backup" => cmd_backup(&base, &locale),
        "ui" => {
            use std::io::IsTerminal;
            if !std::io::stdin().is_terminal() {
                println!("{}", i18n::tr(&locale, "ui.need_tty", &[]));
                1
            } else {
                match ui::run(&base, &locale) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("{e}");
                        1
                    }
                }
            }
        }
        "config" => {
            println!(
                "{}",
                i18n::tr(
                    &locale,
                    "cfg.path",
                    &[("path", &config::config_path(&base).display().to_string())]
                )
            );
            println!("{}", i18n::tr(&locale, "cfg.effective", &[]));
            println!("  language = {}", cfg.app.language);
            println!("  ai.provider = {}", cfg.ai.provider);
            println!("  ai.model = {}", cfg.ai.model);
            println!("{}", i18n::tr(&locale, "cfg.key_note", &[]));
            0
        }
        _ => {
            print_help(&locale);
            2
        }
    }
}

fn open_db(base: &std::path::Path) -> Result<db::Db, String> {
    db::Db::open(base)
}

fn cmd_backup(base: &std::path::Path, locale: &str) -> u8 {
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let stamp = db::utc_now_iso().replace(':', "-");
    let dest_dir = base
        .join("backups")
        .join(format!("techdiag-backup-{stamp}"));
    let dest_db = dest_dir.join("diagnose.db");
    if let Err(e) = db.backup_to(&dest_db) {
        eprintln!("{e}");
        return 1;
    }
    // Copy reports and config (config never contains secrets).
    let reports_src = base.join("reports");
    if reports_src.is_dir() {
        let reports_dst = dest_dir.join("reports");
        let _ = std::fs::create_dir_all(&reports_dst);
        if let Ok(rd) = std::fs::read_dir(&reports_src) {
            for e in rd.flatten() {
                let _ = std::fs::copy(e.path(), reports_dst.join(e.file_name()));
            }
        }
    }
    let cfg_path = config::config_path(base);
    if cfg_path.is_file() {
        let _ = std::fs::copy(&cfg_path, dest_dir.join("config.toml"));
    }
    println!(
        "{}",
        i18n::tr(
            locale,
            "backup.done",
            &[("path", &dest_dir.display().to_string())]
        )
    );
    0
}

fn cmd_scan(base: &std::path::Path, cfg: &config::Config, locale: &str, opts: &Opts) -> u8 {
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    if opts.quick {
        println!("{}", i18n::tr(locale, "scan.quick", &[]));
    }
    println!("{}", i18n::tr(locale, "scan.running", &[]));
    let mut raw = probe::collect(opts.quick);
    let job = job_from_opts(opts);
    if job.serial.is_some() {
        raw.serial_number = job.serial.clone();
    }
    let mut findings = detect::detect(&raw);
    // Benchmark regression vs this machine's previous scan (same identity).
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
                                model::Severity::Medium,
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
    let health = model::health_score(&findings);
    let ts = db::utc_now_iso();
    let run_id = match db.save_run(&raw, &findings, health, locale, &ts, &job) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    println!(
        "{}",
        i18n::tr(locale, "scan.saved_db", &[("id", &run_id.to_string())])
    );

    if opts.no_ai {
        println!("{}", i18n::tr(locale, "scan.no_ai", &[]));
    } else {
        let outcome = ai::explain(&cfg.ai.provider, &cfg.ai.model, locale, &findings, health);
        if let Some(reason) = &outcome.fallback_reason {
            println!("{}", i18n::tr(locale, "ai.fallback", &[("reason", reason)]));
        }
        let _ = db.save_ai(
            run_id,
            &AiExplanation {
                provider: outcome.provider_used.clone(),
                model: outcome.model_used.clone(),
                locale: locale.to_string(),
                text: outcome.text,
            },
        );
    }

    println!("{}: {health}/100", i18n::tr(locale, "scan.health", &[]));
    println!(
        "{}: {}",
        i18n::tr(locale, "scan.findings", &[]),
        findings.len()
    );
    for f in &findings {
        println!(
            "{}",
            i18n::tr(
                locale,
                "scan.sev_line",
                &[
                    ("severity", &i18n::tr(locale, &f.severity.i18n_key(), &[])),
                    ("code", &f.code),
                    ("title", &f.title(locale)),
                ]
            )
        );
    }
    println!("{}", i18n::tr(locale, "scan.done", &[]));

    // Reports next to the saved run (regenerable in either language later).
    if let Ok(Some(detail)) = db.load_run(run_id) {
        let reports_dir = base.join("reports");
        let _ = std::fs::create_dir_all(&reports_dir);
        let stem = format!("{}-run{}", sanitize(&raw.hostname), run_id);
        let html_path = reports_dir.join(format!("{stem}.html"));
        let json_path = reports_dir.join(format!("{stem}.json"));
        let _ = std::fs::write(&html_path, report::html_report(&detail, locale));
        if let Ok(json) = serde_json::to_string_pretty(&detail) {
            let _ = std::fs::write(&json_path, json);
        }
        println!(
            "{}",
            i18n::tr(
                locale,
                "scan.report_saved",
                &[("path", &html_path.display().to_string())]
            )
        );
        println!(
            "{}",
            i18n::tr(
                locale,
                "scan.json_saved",
                &[("path", &json_path.display().to_string())]
            )
        );
    }
    0
}

fn cmd_history(base: &std::path::Path, locale: &str) -> u8 {
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match db.history(50) {
        Ok(rows) if rows.is_empty() => {
            println!("{}", i18n::tr(locale, "history.empty", &[]));
            0
        }
        Ok(rows) => {
            println!("{}", i18n::tr(locale, "history.title", &[]));
            for r in rows {
                println!(
                    "{}",
                    i18n::tr(
                        locale,
                        "history.line",
                        &[
                            ("id", &r.id.to_string()),
                            ("ts", &r.ts),
                            ("host", &r.hostname),
                            ("health", &r.health_score.to_string()),
                            ("count", &r.findings_count.to_string()),
                        ]
                    )
                );
                println!("  {}: {}", i18n::tr(locale, "machine.os", &[]), r.os_name);
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn resolve_run_id(db: &db::Db, arg: &str) -> Option<i64> {
    if arg == "latest" {
        db.latest_id().ok().flatten()
    } else {
        arg.parse::<i64>().ok()
    }
}

fn cmd_report(base: &std::path::Path, locale: &str, opts: &Opts) -> u8 {
    let Some(arg) = opts.positionals.get(1) else {
        print_help(locale);
        return 2;
    };
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let Some(id) = resolve_run_id(&db, arg) else {
        println!("{}: {arg}", i18n::tr(locale, "report.code", &[]));
        return 1;
    };
    let detail = match db.load_run(id) {
        Ok(Some(d)) => d,
        _ => {
            println!("{}: {arg}", i18n::tr(locale, "report.code", &[]));
            return 1;
        }
    };
    if opts.json {
        match serde_json::to_string_pretty(&detail) {
            Ok(j) => {
                println!("{j}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    } else {
        let reports_dir = base.join("reports");
        let _ = std::fs::create_dir_all(&reports_dir);
        let (path, html) = if opts.client {
            (
                reports_dir.join(format!("client-run{id}-{locale}.html")),
                report::client_html_report(&detail, locale),
            )
        } else {
            (
                reports_dir.join(format!("run{id}-{locale}.html")),
                report::html_report(&detail, locale),
            )
        };
        if std::fs::write(&path, html).is_err() {
            return 1;
        }
        println!(
            "{}",
            i18n::tr(
                locale,
                "scan.report_saved",
                &[("path", &path.display().to_string())]
            )
        );
        0
    }
}

fn cmd_fixes(base: &std::path::Path, locale: &str) -> u8 {
    let db = open_db(base);
    let latest_codes: Vec<String> = match db {
        Ok(d) => match d.latest_id().ok().flatten() {
            Some(id) => match d.load_run(id) {
                Ok(Some(detail)) => model::applicable_fixes(&detail.findings)
                    .iter()
                    .map(|f| f.code.to_string())
                    .collect(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        },
        Err(_) => Vec::new(),
    };
    println!("{}", i18n::tr(locale, "fix.list_title", &[]));
    for def in fixes::catalog() {
        let marker = if latest_codes.contains(&def.code.to_string()) {
            format!(" [{}]", i18n::tr(locale, "fix.applicable", &[]))
        } else {
            String::new()
        };
        let reboot_note = if def.may_reboot {
            format!(" [{}]", i18n::tr(locale, "fix.reboot", &[]))
        } else {
            String::new()
        };
        println!(
            "  {} - {} [{}]{}{}",
            def.code,
            i18n::tr(locale, &format!("fix.{}.name", def.code), &[]),
            i18n::tr(locale, &format!("fix.{}.risk", def.code), &[]),
            reboot_note,
            marker
        );
    }
    0
}

fn cmd_guide(base: &std::path::Path, locale: &str, opts: &Opts) -> u8 {
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let Some(latest) = db.latest_id().ok().flatten() else {
        println!("{}", i18n::tr(locale, "guide.cmd_none", &[]));
        return 1;
    };
    let detail = match db.load_run(latest) {
        Ok(Some(d)) => d,
        _ => {
            println!("{}", i18n::tr(locale, "guide.cmd_none", &[]));
            return 1;
        }
    };
    if let Some(code) = opts.positionals.get(1).filter(|c| c.as_str() != "latest") {
        let finding = detail
            .findings
            .iter()
            .find(|f| &f.code == code)
            .cloned()
            .unwrap_or_else(|| Finding::new(code, model::Severity::Info, vec![]));
        let g = guide::guide_for(&finding, locale);
        println!("{}", guide::render_text(&g, locale));
        return 0;
    }
    let guides = guide::guides_for_run(&detail, locale);
    if guides.is_empty() {
        println!("{}", i18n::tr(locale, "guide.cmd_none", &[]));
        println!("{}", i18n::tr(locale, "guide.known_codes", &[]));
        return 0;
    }
    for g in &guides {
        println!("{}", guide::render_text(g, locale));
    }
    0
}

fn auto_hw_tests(raw: &model::RawSystem) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    // Disk space: worst used percentage wins.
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
    // Battery.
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
    // SMART.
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
    // RAM presence.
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
    // GPU presence (enumeration result).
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
    // Audio output presence.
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
    // Camera presence (unknown when none: desktops legitimately have none).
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

fn beep_once() {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", "[console]::beep(880,300)"])
            .output();
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        print!("\u{7}");
        let _ = std::io::stdout().flush();
    }
}

fn cmd_test(base: &std::path::Path, locale: &str, opts: &Opts) -> u8 {
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let Some(latest) = db.latest_id().ok().flatten() else {
        println!("{}", i18n::tr(locale, "fix.no_run", &[]));
        return 1;
    };
    let detail = match db.load_run(latest) {
        Ok(Some(d)) => d,
        _ => {
            println!("{}", i18n::tr(locale, "fix.no_run", &[]));
            return 1;
        }
    };

    let record = |db: &db::Db, code: &str, result: &str, det: &str| {
        let _ = db.record_hw_test(detail.id, code, result, det);
        let name = i18n::tr(locale, &format!("hwtest.{code}.name"), &[]);
        let result_text = i18n::tr(locale, &format!("test.result_{result}"), &[]);
        println!(
            "{}",
            i18n::tr(
                locale,
                "test.recorded",
                &[("name", &name), ("result", &result_text), ("detail", det),]
            )
        );
    };

    for (code, result, det) in auto_hw_tests(&detail.raw) {
        record(&db, &code, &result, &det);
    }

    if opts.quick {
        return 0;
    }
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        println!("{}", i18n::tr(locale, "test.need_tty", &[]));
        return 0;
    }
    // Screen color-cycle test: each color block is shown with ANSI codes.
    {
        println!("{}", i18n::tr(locale, "test.prompt_screen", &[]));
        let colors: [(&str, u8); 8] = [
            ("black", 40),
            ("red", 41),
            ("green", 42),
            ("blue", 44),
            ("yellow", 43),
            ("magenta", 45),
            ("cyan", 46),
            ("white", 47),
        ];
        let mut failed: Vec<&str> = Vec::new();
        for (cname, bg) in colors {
            println!(
                "\u{1b}[{bg}m        \u{1b}[0m {}",
                i18n::tr(locale, &format!("test.color_{cname}"), &[])
            );
            let q = i18n::tr(locale, "test.ask_ok", &[]);
            if !config::confirm_prompt(&q) {
                failed.push(cname);
            }
        }
        let detail = if failed.is_empty() {
            "8/8".to_string()
        } else {
            failed.join(",")
        };
        record(
            &db,
            "SCREEN",
            if failed.is_empty() { "pass" } else { "fail" },
            &detail,
        );
    }
    let prompts: [(&str, &str); 7] = [
        ("KEYBOARD", "test.prompt_keyboard"),
        ("AUDIO", "test.prompt_audio"),
        ("FAN", "test.prompt_fan"),
        ("MIC", "test.prompt_mic"),
        ("GPU", "test.prompt_gpu"),
        ("USB", "test.prompt_usb"),
        ("WEBCAM", "test.prompt_webcam"),
    ];
    for (code, prompt_key) in prompts {
        println!("{}", i18n::tr(locale, prompt_key, &[]));
        if code == "AUDIO" {
            beep_once();
        }
        let q = i18n::tr(locale, "test.ask_ok", &[]);
        let ok = config::confirm_prompt(&q);
        record(&db, code, if ok { "pass" } else { "fail" }, "-");
    }
    0
}

fn cmd_fix(base: &std::path::Path, cfg: &config::Config, locale: &str, opts: &Opts) -> u8 {
    let Some(code) = opts.positionals.get(1) else {
        print_help(locale);
        return 2;
    };
    if model::fix_def(code).is_none() {
        println!("{}", i18n::tr(locale, "fix.unknown", &[("code", code)]));
        return 1;
    }
    let db = match open_db(base) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let Some(latest) = db.latest_id().ok().flatten() else {
        println!("{}", i18n::tr(locale, "fix.no_run", &[]));
        return 1;
    };
    let detail = match db.load_run(latest) {
        Ok(Some(d)) => d,
        _ => {
            println!("{}", i18n::tr(locale, "fix.no_run", &[]));
            return 1;
        }
    };

    if !opts.yes {
        use std::io::IsTerminal;
        if !std::io::stdin().is_terminal() {
            println!("{}", i18n::tr(locale, "fix.need_yes", &[]));
            return 1;
        }
        let q = i18n::tr(locale, "fix.confirm", &[("code", code)]);
        if !config::confirm_prompt(&q) {
            println!("{}", i18n::tr(locale, "fix.need_yes", &[]));
            return 1;
        }
    }

    let mut findings: Vec<Finding> = detail.findings.clone();
    if let Some(svc) = &opts.service {
        findings.push(Finding::new(
            "FAILED_SERVICE",
            model::Severity::Medium,
            vec![("service".into(), svc.clone())],
        ));
    }
    let outcome = fixes::apply(code, &findings, base);
    let p: Vec<(&str, &str)> = outcome
        .detail_params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut detail_text = i18n::tr(locale, outcome.detail_key, &p);
    if outcome.restore_point_note {
        detail_text.push(' ');
        detail_text.push_str(&i18n::tr(locale, "fix.restore_point", &[]));
    }
    let status_key = if outcome.success {
        "fix.status_success"
    } else {
        "fix.status_failed"
    };
    let status_text = i18n::tr(locale, status_key, &[]);
    println!(
        "{}",
        i18n::tr(
            locale,
            "fix.applied",
            &[
                ("code", &outcome.code),
                ("status", &status_text),
                ("detail", &detail_text)
            ]
        )
    );
    let _ = db.log_action(
        Some(detail.id),
        code,
        if outcome.success { "success" } else { "failed" },
        &detail_text,
    );
    if !outcome.success {
        return 1;
    }
    if opts.rescan {
        println!("{}", i18n::tr(locale, "fix.rescan_title", &[]));
        let req = scan::ScanRequest {
            quick: opts.quick,
            no_ai: opts.no_ai,
            provider: cfg.ai.provider.clone(),
            model: cfg.ai.model.clone(),
            locale: locale.to_string(),
            job: detail.job.clone(),
        };
        match scan::perform_scan(base, &req) {
            Ok(rescanned) => {
                let before_codes: Vec<String> =
                    detail.findings.iter().map(|f| f.code.clone()).collect();
                let after_codes: Vec<String> = rescanned
                    .detail
                    .findings
                    .iter()
                    .map(|f| f.code.clone())
                    .collect();
                let resolved: Vec<String> = before_codes
                    .iter()
                    .filter(|c| !after_codes.contains(c))
                    .cloned()
                    .collect();
                let remaining: Vec<String> = before_codes
                    .iter()
                    .filter(|c| after_codes.contains(c))
                    .cloned()
                    .collect();
                let none = i18n::tr(locale, "common.none", &[]);
                let resolved_text = if resolved.is_empty() {
                    none.clone()
                } else {
                    resolved.join(", ")
                };
                let remaining_text = if remaining.is_empty() {
                    none.clone()
                } else {
                    remaining.join(", ")
                };
                println!(
                    "{}",
                    i18n::tr(
                        locale,
                        "fix.rescan_line",
                        &[
                            ("before", &detail.health_score.to_string()),
                            ("after", &rescanned.detail.health_score.to_string()),
                        ]
                    )
                );
                println!(
                    "{}",
                    i18n::tr(
                        locale,
                        "fix.rescan_resolved",
                        &[("codes", resolved_text.as_str())]
                    )
                );
                println!(
                    "{}",
                    i18n::tr(
                        locale,
                        "fix.rescan_remaining",
                        &[("codes", remaining_text.as_str())]
                    )
                );
            }
            Err(e) => {
                eprintln!("{e}");
                return 1;
            }
        }
    }
    0
}
