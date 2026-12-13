//! TechDiag CLI — portable SAV diagnostic tool.
//! Windows first; Linux probing included. English is the default language,
//! French is switchable (--lang fr, config, or GUI later). AI provider is
//! chosen by the user in config.toml (openrouter now, ollama later,
//! template = offline). The AI explains; coded checks detect and fix.
mod ai;
mod config;
mod db;
mod detect;
mod fixes;
mod i18n;
mod model;
mod probe;
mod report;

use model::{AiExplanation, Finding};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Default, Debug)]
struct Opts {
    lang: Option<String>,
    provider: Option<String>,
    model: Option<String>,
    service: Option<String>,
    home: Option<PathBuf>,
    quick: bool,
    no_ai: bool,
    yes: bool,
    json: bool,
    positionals: Vec<String>,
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
        if let Some(v) = a.strip_prefix("--lang=") {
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
    let raw = probe::collect(opts.quick);
    let findings = detect::detect(&raw);
    let health = model::health_score(&findings);
    let ts = db::utc_now_iso();
    let run_id = match db.save_run(&raw, &findings, health, locale, &ts) {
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
        let path = reports_dir.join(format!("run{id}-{locale}.html"));
        if std::fs::write(&path, report::html_report(&detail, locale)).is_err() {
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

fn cmd_fix(base: &std::path::Path, _cfg: &config::Config, locale: &str, opts: &Opts) -> u8 {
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
    let outcome = fixes::apply(code, &findings);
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
    if outcome.success {
        0
    } else {
        1
    }
}
