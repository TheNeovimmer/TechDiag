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
        findings = esc(&t(&lang, "report.findings")),
        finding_count = detail.findings.len(),
        findings_html = findings_html,
        ai_title = esc(&t(&lang, "report.ai_title")),
        ai_html = ai_html,
        suggested = esc(&t(&lang, "report.suggested_fixes")),
        fixes_html = fixes_html,
        actions_title = esc(&t(&lang, "report.actions_taken")),
        actions_html = actions_html,
        click_line = esc(&i18n::tr(
            &lang,
            "report.click_report",
            &[("id", &detail.id.to_string())]
        )),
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
}
