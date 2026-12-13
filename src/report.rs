//! Single-file HTML reports (inline CSS, no external assets) rendered in
//! the selected language from stored finding codes — regenerate any saved
//! run in en or fr at any time.
use crate::i18n;
use crate::model::{applicable_fixes, RunDetail};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn t(lang: &str, key: &str) -> String {
    i18n::tr(lang, key, &[])
}

fn machine_rows(detail: &RunDetail, lang: &str) -> String {
    let r = &detail.raw;
    let mut rows = String::new();
    let mut row = |label_key: &str, value: String| {
        rows.push_str(&format!(
            "<tr><th>{}</th><td>{}</td></tr>\n",
            esc(&t(lang, label_key)),
            esc(&value)
        ));
    };
    row("machine.host", r.hostname.clone());
    row(
        "machine.os",
        format!("{} {}", r.os_name, r.os_version).trim().to_string(),
    );
    if let Some(m) = &r.machine_model {
        row("machine.model", m.clone());
    }
    let serial = detail
        .job
        .serial
        .clone()
        .or_else(|| r.serial_number.clone());
    if let Some(s) = serial {
        row("machine.serial", s);
    }
    if let Some(m) = &r.system_manufacturer {
        row("machine.manufacturer", m.clone());
    }
    if let Some(a) = r.windows_activated {
        row(
            "machine.activation",
            if a { "Yes" } else { "No" }.to_string(),
        );
    }
    if r.is_virtual {
        row("machine.virtual", "Yes".to_string());
    }
    if let Some(c) = &r.cpu_model {
        row("machine.cpu", c.clone());
    }
    if let Some(c) = r.cpu_cores {
        row("machine.cores", c.to_string());
    }
    if let Some(mb) = r.total_ram_mb {
        row(
            "machine.ram_total",
            i18n::tr(lang, "common.mb", &[("value", &mb.to_string())]),
        );
    }
    if let Some(mb) = r.available_ram_mb {
        row(
            "machine.ram_available",
            i18n::tr(lang, "common.mb", &[("value", &mb.to_string())]),
        );
    }
    if let Some(up) = r.uptime_secs {
        row(
            "machine.uptime",
            i18n::tr(lang, "common.days", &[("count", &(up / 86400).to_string())]),
        );
    }
    for d in &r.disks {
        let used_pct = if d.total_mb > 0 {
            (d.total_mb - d.free_mb.min(d.total_mb)) * 100 / d.total_mb
        } else {
            0
        };
        row(
            "machine.disk_mount",
            format!(
                "{} — {}% | {} / {}",
                d.mount,
                used_pct,
                i18n::tr(lang, "common.mb", &[("value", &d.free_mb.to_string())]),
                i18n::tr(lang, "common.mb", &[("value", &d.total_mb.to_string())])
            ),
        );
    }
    if let Some(b) = &r.battery {
        let mut v = String::new();
        if let Some(p) = b.percent {
            v.push_str(&i18n::tr(
                lang,
                "machine.battery_percent",
                &[("percent", &p.to_string())],
            ));
        }
        if let Some(h) = b.health_pct {
            if !v.is_empty() {
                v.push_str(" · ");
            }
            v.push_str(&i18n::tr(
                lang,
                "machine.battery_health",
                &[("health", &h.to_string())],
            ));
        }
        if !v.is_empty() {
            row("machine.battery", v);
        }
    }
    if let Some(mgr) = &r.pkg_manager {
        row("machine.pkg_manager", mgr.clone());
    }
    row(
        "machine.pending_updates",
        r.pending_updates.len().to_string(),
    );
    if let Some(e) = r.system_errors_7d {
        row("machine.errors_7d", e.to_string());
    }
    if !r.failed_services.is_empty() {
        row("machine.failed_services", r.failed_services.join(", "));
    }
    if let Some(smart) = &r.smart_health {
        row("machine.smart", smart.clone());
    }
    if let Some(d) = r.defender_realtime {
        row(
            "machine.defender",
            (if d { "ON" } else { "OFF" }).to_string(),
        );
    }
    if !r.gpus.is_empty() {
        let v = r
            .gpus
            .iter()
            .map(|g| {
                format!(
                    "{} [{}]{}",
                    g.name,
                    g.vendor,
                    g.driver_version
                        .as_ref()
                        .map(|dv| format!(" driver {dv}"))
                        .unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        row("machine.gpu", v);
    }
    if !r.fans.is_empty() {
        row(
            "machine.fan",
            r.fans
                .iter()
                .map(|f| format!("{} {} RPM", f.name, f.rpm))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if let Some(t) = r.max_temp_c {
        row("machine.temp", format!("{t}°C"));
    }
    if !r.audio_devices.is_empty() {
        row("machine.audio", r.audio_devices.join(", "));
    }
    if !r.mic_devices.is_empty() {
        row("machine.mic", r.mic_devices.join(", "));
    }
    if !r.camera_devices.is_empty() {
        row("machine.camera", r.camera_devices.join(", "));
    }
    if !r.displays.is_empty() {
        row(
            "machine.displays",
            r.displays
                .iter()
                .map(|d| {
                    format!(
                        "{} {}{}",
                        d.name,
                        d.resolution.clone().unwrap_or_default(),
                        d.refresh_hz.map(|h| format!(" @{h}Hz")).unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    if !r.network_adapters.is_empty() {
        row(
            "machine.network",
            r.network_adapters
                .iter()
                .map(|n| {
                    format!(
                        "{} {}{}",
                        n.name,
                        n.is_up
                            .map(|u| if u { "up" } else { "down" })
                            .unwrap_or("?"),
                        n.link_mbps.map(|s| format!(" {s}Mbps")).unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    let rel_parts: Vec<String> = [
        r.hang_events_30d.map(|v| format!("hangs={v}")),
        r.unexpected_shutdowns_30d.map(|v| format!("shutdowns={v}")),
        r.whea_errors_30d.map(|v| format!("whea={v}")),
        r.gpu_tdr_count_30d.map(|v| format!("tdr={v}")),
        r.oom_kills_30d.map(|v| format!("oom={v}")),
        r.ecc_errors.map(|v| format!("ecc={v}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !rel_parts.is_empty() {
        row("machine.reliability", rel_parts.join(" "));
    }
    if let Some(m) = &r.memtest_detail {
        row("machine.memtest", m.clone());
    }
    let b = &r.benchmarks;
    if b.cpu_ops_per_sec.is_some() || b.disk_read_mb_per_sec.is_some() {
        row(
            "machine.benchmarks",
            format!(
                "CPU {} ops/s | RAM {}/s | Disk R{} W{}/s",
                b.cpu_ops_per_sec
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into()),
                b.ram_mb_per_sec
                    .map(|v| format!("{v} MB"))
                    .unwrap_or_else(|| "-".into()),
                b.disk_read_mb_per_sec
                    .map(|v| format!("{v} MB"))
                    .unwrap_or_else(|| "-".into()),
                b.disk_write_mb_per_sec
                    .map(|v| format!("{v} MB"))
                    .unwrap_or_else(|| "-".into()),
            ),
        );
    }
    if !r.top_processes.is_empty() {
        row(
            "machine.top_processes",
            r.top_processes
                .iter()
                .map(|p| format!("{} (PID {}, {} MB)", p.name, p.pid, p.mem_mb))
                .collect::<Vec<_>>()
                .join("; "),
        );
    }
    if !r.startup_programs.is_empty() {
        row(
            "machine.startup",
            format!(
                "{}: {}",
                r.startup_programs.len(),
                r.startup_programs
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    rows
}

pub fn html_report(detail: &RunDetail, lang: &str) -> String {
    let lang = i18n::normalize_lang(lang);
    let mut findings_html = String::new();
    if detail.findings.is_empty() {
        findings_html.push_str(&format!(
            "<p>{}</p>\n",
            esc(&t(&lang, "report.no_findings"))
        ));
    } else {
        findings_html.push_str(&format!(
            "<table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>\n",
            esc(&t(&lang, "report.severity")),
            esc(&t(&lang, "report.code")),
            esc(&t(&lang, "report.details")),
            esc(&t(&lang, "report.recommendation"))
        ));
        for f in &detail.findings {
            findings_html.push_str(&format!(
                "<tr><td><span class=\"sev sev-{}\">{}</span></td><td><code>{}</code></td><td><strong>{}</strong><br>{}</td><td>{}</td></tr>\n",
                esc(f.severity.as_str()),
                esc(&crate::i18n::tr(&lang, &f.severity.i18n_key(), &[])),
                esc(&f.code),
                esc(&f.title(&lang)),
                esc(&f.description(&lang)),
                esc(&f.action(&lang))
            ));
        }
        findings_html.push_str("</tbody></table>\n");
    }

    let ai_html = match &detail.ai {
        Some(ai) => {
            let provider_line = i18n::tr(
                &lang,
                "report.ai_provider",
                &[
                    ("provider", &ai.provider),
                    ("model", &ai.model),
                    ("locale", &ai.locale),
                ],
            );
            let paragraphs: Vec<String> = ai
                .text
                .lines()
                .map(|l| format!("<p>{}</p>", esc(l)))
                .collect();
            format!(
                "<p class=\"muted\">{}</p>\n{}",
                esc(&provider_line),
                paragraphs.join("\n")
            )
        }
        None => format!("<p>{}</p>", esc(&t(&lang, "report.no_ai"))),
    };

    let mut fixes_html = String::new();
    for def in applicable_fixes(&detail.findings) {
        fixes_html.push_str(&format!(
            "<li><code>techdiag fix {}</code> — {} <span class=\"muted\">({})</span></li>\n",
            esc(def.code),
            esc(&t(&lang, &format!("fix.{}.name", def.code))),
            esc(&t(&lang, &format!("fix.{}.risk", def.code)))
        ));
    }
    if fixes_html.is_empty() {
        fixes_html.push_str(&format!("<li>{}</li>", esc(&t(&lang, "common.none"))));
    }

    let mut actions_html = String::new();
    for a in &detail.actions {
        actions_html.push_str(&format!(
            "<li>{}</li>\n",
            esc(&i18n::tr(
                &lang,
                "report.action_line",
                &[
                    ("ts", &a.ts),
                    ("fix", &a.fix_code),
                    ("status", &a.status),
                    ("detail", &a.detail),
                ]
            ))
        ));
    }
    if actions_html.is_empty() {
        actions_html.push_str(&format!("<li>{}</li>", esc(&t(&lang, "common.none"))));
    }

    // Hardware test results section (only when tests were recorded).
    let mut hw_html = String::new();
    if !detail.hardware_tests.is_empty() {
        hw_html.push_str(&format!(
            "<h2>{}</h2>\n<ul>\n",
            esc(&t(&lang, "report.hw_tests"))
        ));
        for h in &detail.hardware_tests {
            let name_key = format!("hwtest.{}.name", h.test_code);
            let name = crate::i18n::tr(&lang, &name_key, &[]);
            let name = if name == name_key {
                h.test_code.clone()
            } else {
                name
            };
            let result_key = format!("test.result_{}", h.result);
            let result = crate::i18n::tr(&lang, &result_key, &[]);
            let result = if result == result_key {
                h.result.clone()
            } else {
                result
            };
            hw_html.push_str(&format!(
                "<li>{}</li>\n",
                esc(&i18n::tr(
                    &lang,
                    "report.hw_test_line",
                    &[
                        ("ts", &h.ts),
                        ("test", &name),
                        ("result", &result),
                        ("detail", &h.detail),
                    ]
                ))
            ));
        }
        hw_html.push_str("</ul>\n");
    }

    // Step-by-step repair guides for hardware findings.
    let mut guides_html = String::new();
    let guides = crate::guide::guides_for_run(detail, &lang);
    if !guides.is_empty() {
        guides_html.push_str(&format!(
            "<h2>{}</h2>\n",
            esc(&t(&lang, "report.guide_title"))
        ));
        guides_html.push_str(&format!(
            "<p class=\"muted\">{}</p>\n",
            esc(&t(&lang, "report.guide_intro"))
        ));
        for g in &guides {
            let steps: Vec<String> = g
                .steps
                .iter()
                .map(|s| format!("<li>{}</li>", esc(s)))
                .collect();
            guides_html.push_str(&format!(
                "<details><summary><strong>{}</strong> — {} · {} · {}</summary><ol>\n{}\n</ol></details>\n",
                esc(&g.title),
                esc(&g.difficulty),
                esc(&g.time),
                esc(&g.tools),
                steps.join("\n")
            ));
        }
    }

    // Job details section (only when job metadata was provided).
    let mut job_html = String::new();
    {
        let mut rows = String::new();
        for (key, val) in [
            ("job.customer", detail.job.customer.as_deref()),
            ("job.ticket", detail.job.ticket.as_deref()),
            ("job.technician", detail.job.technician.as_deref()),
            ("job.notes", detail.job.notes.as_deref()),
        ] {
            if let Some(v) = val {
                rows.push_str(&format!(
                    "<tr><th>{}</th><td>{}</td></tr>\n",
                    esc(&t(&lang, key)),
                    esc(v)
                ));
            }
        }
        if !rows.is_empty() {
            job_html = format!(
                "<h2>{}</h2>\n<table><tbody>\n{}</tbody></table>\n",
                esc(&t(&lang, "report.job_title")),
                rows
            );
        }
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<title>{title} #{id}</title>
<style>
body{{font-family:system-ui,Segoe UI,Arial,sans-serif;margin:2rem auto;max-width:980px;padding:0 1rem;color:#1c2430;background:#f6f8fb}}
h1{{font-size:1.6rem}} h2{{margin-top:2rem;font-size:1.15rem}}
table{{border-collapse:collapse;width:100%;background:#fff}}
th,td{{border:1px solid #d7dee8;padding:.45rem .6rem;text-align:left;vertical-align:top;font-size:.92rem}}
th{{background:#eef2f7}}
.muted{{color:#65748a;font-size:.85rem}}
.score{{font-size:2.2rem;font-weight:700}}
.sev{{font-weight:700;padding:.1rem .45rem;border-radius:.3rem;color:#fff;font-size:.8rem}}
.sev-critical{{background:#b3261e}} .sev-high{{background:#e07b24}} .sev-medium{{background:#c9a227}} .sev-low{{background:#4a7dbb}} .sev-info{{background:#6b7a8d}}
.card{{background:#fff;border:1px solid #d7dee8;border-radius:.5rem;padding:1rem 1.2rem;margin-top:1rem}}
</style>
</head>
<body>
<p class="muted">{app} — {generated}: {ts}</p>
<h1>{title} #{id}</h1>
<div class="score">{health}/100</div>
<p class="muted">{health_label}</p>
<h2>{machine}</h2>
<table><tbody>
{machine_rows}
</tbody></table>
{job_html}
<h2>{findings} ({finding_count})</h2>
{findings_html}
<h2>{ai_title}</h2>
<div class="card">
{ai_html}
</div>
<h2>{suggested}</h2>
<ul>
{fixes_html}
</ul>
<h2>{actions_title}</h2>
<ul>
{actions_html}
</ul>
{hw_html}
{guides_html}
<p class="muted">{click_line}</p>
</body>
</html>
"#,
        lang = lang,
        title = esc(&t(&lang, "report.title")),
        app = esc(&t(&lang, "app.name")),
        id = detail.id,
        generated = esc(&t(&lang, "report.generated")),
        ts = esc(&detail.ts),
        health = detail.health_score,
        health_label = esc(&t(&lang, "report.health_score")),
        machine = esc(&t(&lang, "report.machine")),
        machine_rows = machine_rows(detail, &lang),
        job_html = job_html,
        findings = esc(&t(&lang, "report.findings")),
        finding_count = detail.findings.len(),
        findings_html = findings_html,
        ai_title = esc(&t(&lang, "report.ai_title")),
        ai_html = ai_html,
        suggested = esc(&t(&lang, "report.suggested_fixes")),
        fixes_html = fixes_html,
        actions_title = esc(&t(&lang, "report.actions_taken")),
        actions_html = actions_html,
        hw_html = hw_html,
        guides_html = guides_html,
        click_line = esc(&i18n::tr(
            &lang,
            "report.click_report",
            &[("id", &detail.id.to_string())]
        )),
    )
}

/// Plain-language client summary: no internal finding codes, no raw
/// reliability counters — health in words, top issues, work done, next steps.
pub fn client_html_report(detail: &RunDetail, lang: &str) -> String {
    let lang = i18n::normalize_lang(lang);
    let health_key = if detail.health_score >= 80 {
        "client.health_good"
    } else if detail.health_score >= 50 {
        "client.health_fair"
    } else {
        "client.health_poor"
    };

    let mut job_rows = String::new();
    for (key, val) in [
        ("job.customer", detail.job.customer.as_deref()),
        ("job.ticket", detail.job.ticket.as_deref()),
        ("job.technician", detail.job.technician.as_deref()),
        ("machine.serial", detail.job.serial.as_deref()),
        ("job.notes", detail.job.notes.as_deref()),
    ] {
        if let Some(v) = val {
            job_rows.push_str(&format!(
                "<tr><th>{}</th><td>{}</td></tr>\n",
                esc(&t(&lang, key)),
                esc(v)
            ));
        }
    }
    let job_html = if job_rows.is_empty() {
        String::new()
    } else {
        format!("<table><tbody>\n{}</tbody></table>\n", job_rows)
    };

    let mut issues_html = String::new();
    if detail.findings.is_empty() {
        issues_html.push_str(&format!(
            "<p>{}</p>\n",
            esc(&t(&lang, "report.no_findings"))
        ));
    } else {
        let mut sorted: Vec<_> = detail.findings.iter().collect();
        sorted.sort_by_key(|f| f.severity.sort_rank());
        issues_html.push_str("<ul>\n");
        for f in sorted.iter().take(5) {
            issues_html.push_str(&format!(
                "<li><strong>{}</strong> — {}</li>\n",
                esc(&f.title(&lang)),
                esc(&f.action(&lang))
            ));
        }
        issues_html.push_str("</ul>\n");
    }

    let mut work_html = String::new();
    if detail.actions.is_empty() {
        work_html.push_str(&format!("<li>{}</li>\n", esc(&t(&lang, "common.none"))));
    } else {
        for a in &detail.actions {
            let name_key = format!("fix.{}.name", a.fix_code);
            let name = t(&lang, &name_key);
            let name = if name == name_key {
                a.fix_code.clone()
            } else {
                name
            };
            let status = t(
                &lang,
                if a.status == "success" {
                    "fix.status_success"
                } else {
                    "fix.status_failed"
                },
            );
            work_html.push_str(&format!("<li>{} — {}</li>\n", esc(&name), esc(&status)));
        }
    }

    let mut next_html = String::new();
    for g in crate::guide::guides_for_run(detail, &lang)
        .into_iter()
        .take(3)
    {
        // First specific step (after the 3 safety lines) in plain form.
        let step = g.steps.get(3).cloned().unwrap_or_default();
        next_html.push_str(&format!(
            "<li><strong>{}</strong>: {}</li>\n",
            esc(&g.title),
            esc(&step)
        ));
    }
    if next_html.is_empty() {
        next_html.push_str(&format!("<li>{}</li>\n", esc(&t(&lang, "common.none"))));
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
body{{font-family:system-ui,Segoe UI,Arial,sans-serif;margin:2rem auto;max-width:820px;padding:0 1rem;color:#1c2430;background:#f6f8fb}}
h1{{font-size:1.5rem}} h2{{margin-top:1.8rem;font-size:1.1rem}}
table{{border-collapse:collapse;width:100%;background:#fff}}
th,td{{border:1px solid #d7dee8;padding:.45rem .6rem;text-align:left}}
th{{background:#eef2f7}}
.muted{{color:#65748a}}
.score{{font-size:1.4rem;font-weight:700}}
</style>
</head>
<body>
<p class="muted">{app} — {date}</p>
<h1>{title}</h1>
<p class="score">{health_word} ({score}/100)</p>
{job_html}
<h2>{machine}</h2>
<p>{model} — {os}</p>
{issues_html}
<h2>{work}</h2>
<ul>
{work_html}
</ul>
<h2>{next}</h2>
<ul>
{next_html}
</ul>
<p class="muted">{footer}</p>
</body>
</html>
"#,
        lang = lang,
        app = esc(&t(&lang, "app.name")),
        date = esc(&detail.ts),
        title = esc(&t(&lang, "client.title")),
        health_word = esc(&t(&lang, health_key)),
        score = detail.health_score,
        job_html = job_html,
        machine = esc(&t(&lang, "report.machine")),
        model = esc(detail.raw.machine_model.as_deref().unwrap_or("-")),
        os = esc(&detail.raw.os_name),
        issues_html = issues_html,
        work = esc(&t(&lang, "client.work_done")),
        work_html = work_html,
        next = esc(&t(&lang, "client.next_steps")),
        next_html = next_html,
        footer = esc(&t(&lang, "client.footer")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Finding, RawSystem, Severity};

    fn detail() -> RunDetail {
        RunDetail {
            id: 7,
            ts: "2026-12-13T10:00:00Z".into(),
            locale: "en".into(),
            health_score: 90,
            raw: RawSystem {
                hostname: "pc<1>".into(),
                os_name: "Windows 11".into(),
                ..Default::default()
            },
            findings: vec![Finding::new(
                "BATTERY_LOW_HEALTH",
                Severity::Low,
                vec![("health".into(), "62".into())],
            )],
            ai: None,
            actions: vec![],
            hardware_tests: vec![],
            job: Default::default(),
        }
    }

    #[test]
    fn report_renders_both_languages_and_escapes() {
        let en = html_report(&detail(), "en");
        let fr = html_report(&detail(), "fr");
        assert!(en.contains("Diagnostic report"));
        assert!(fr.contains("Rapport de diagnostic"));
        assert!(en.contains("Worn battery"));
        assert!(fr.contains("Batterie usée"));
        assert!(en.contains("pc&lt;1&gt;"), "host must be HTML-escaped");
        assert!(!en.contains("pc<1>"));
    }

    #[test]
    fn client_report_hides_codes_and_uses_plain_words() {
        let en = client_html_report(&detail(), "en");
        let fr = client_html_report(&detail(), "fr");
        assert!(en.contains("Diagnostic summary"));
        assert!(en.contains("Good condition"));
        assert!(fr.contains("Bon état"));
        assert!(
            !en.contains("BATTERY_LOW_HEALTH"),
            "client report must hide codes"
        );
        assert!(!fr.contains("BATTERY_LOW_HEALTH"));
        assert!(en.contains("Worn battery"));
    }
}
