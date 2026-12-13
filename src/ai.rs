//! AI explanation providers, chosen by the user in config.toml:
//! - "openrouter": online, OpenAI-compatible HTTP API (key from env only)
//! - "ollama": local Ollama — selectable now, implementation enabled in a
//!   later phase; falls back to templates with a clear note
//! - "template": built-in offline explanation from finding codes (always works)
//!
//! Safety rules: only sanitized finding codes/severities/params are sent
//! online (serials, hostnames, usernames and paths are stripped). The AI
//! explains and prioritizes; it can never run commands or invent fixes.
use crate::i18n;
use crate::model::{Finding, Severity};
use serde_json::{json, Value};

pub struct AiOutcome {
    pub text: String,
    pub provider_used: String,
    pub model_used: String,
    /// English internal reason when falling back (shown to the technician).
    pub fallback_reason: Option<String>,
}

pub fn explain(
    provider: &str,
    model: &str,
    locale: &str,
    findings: &[Finding],
    health: i64,
) -> AiOutcome {
    match provider {
        "template" => AiOutcome {
            text: template_text(locale, findings, health),
            provider_used: "template".to_string(),
            model_used: "builtin".to_string(),
            fallback_reason: None,
        },
        "ollama" => fallback(
            locale,
            findings,
            health,
            "Ollama local provider is not enabled in this build yet (use template or openrouter)",
        ),
        "openrouter" => match explain_openrouter(model, locale, findings, health) {
            Ok(text) => AiOutcome {
                text,
                provider_used: "openrouter".to_string(),
                model_used: model.to_string(),
                fallback_reason: None,
            },
            Err(reason) => fallback(locale, findings, health, &reason),
        },
        other => {
            let reason = i18n::tr(locale, "cfg.invalid_provider", &[("provider", other)]);
            fallback(locale, findings, health, &reason)
        }
    }
}

fn fallback(locale: &str, findings: &[Finding], health: i64, reason: &str) -> AiOutcome {
    AiOutcome {
        text: template_text(locale, findings, health),
        provider_used: "template".to_string(),
        model_used: "builtin".to_string(),
        fallback_reason: Some(reason.to_string()),
    }
}

/// Strip anything that looks like personal/machine-identifying data before
/// a finding context is sent to an online provider.
pub fn sanitized_context(findings: &[Finding]) -> Value {
    let banned = ["serial", "host", "user", "path", "email", "name_of_pc"];
    let items: Vec<Value> = findings
        .iter()
        .map(|f| {
            let params: serde_json::Map<String, Value> = f
                .params
                .iter()
                .filter(|(k, _)| !banned.iter().any(|b| k.to_lowercase().contains(b)))
                .map(|(k, v)| (k.clone(), Value::String(truncate(v, 160))))
                .collect();
            json!({
                "code": f.code,
                "severity": f.severity.as_str(),
                "params": params,
            })
        })
        .collect();
    Value::Array(items)
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}…")
    }
}

pub fn build_openrouter_request(
    model: &str,
    locale: &str,
    findings: &[Finding],
    health: i64,
) -> Value {
    let lang_name = i18n::tr(
        locale,
        &format!("ai.lang_{}", i18n::normalize_lang(locale)),
        &[],
    );
    let system = i18n::tr(locale, "ai.system_prompt", &[("lang_name", &lang_name)]);
    let ctx = serde_json::to_string_pretty(&sanitized_context(findings)).unwrap_or_default();
    let user = i18n::tr(
        locale,
        "ai.request_ctx",
        &[("health", &health.to_string()), ("context", &ctx)],
    );
    json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ],
        "temperature": 0.2,
        "max_tokens": 1200
    })
}

fn explain_openrouter(
    model: &str,
    locale: &str,
    findings: &[Finding],
    health: i64,
) -> Result<String, String> {
    let key = std::env::var("OPENROUTER_API_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        return Err("OPENROUTER_API_KEY environment variable is not set".to_string());
    }
    if model.trim().is_empty() {
        return Err("no model configured (set ai.model in config.toml)".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .user_agent("TechDiag/0.1 (SAV diagnostic tool)")
        .build()
        .map_err(|e| e.to_string())?;
    let body = build_openrouter_request(model, locale, findings, health);
    let resp = client
        .post("https://openrouter.ai/api/v1/chat/completions")
        .header("Authorization", format!("Bearer {key}"))
        .header("X-Title", "TechDiag")
        .json(&body)
        .send()
        .map_err(|e| format!("network error: {e}"))?;
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "OpenRouter HTTP {status}: {}",
            truncate(&text, 200)
        ));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| format!("bad API response: {e}"))?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "unexpected API response shape".to_string())?;
    Ok(content.trim().to_string())
}

/// Offline explanation built from finding codes — always available,
/// in the selected language, with no network and no API key.
pub fn template_text(locale: &str, findings: &[Finding], health: i64) -> String {
    let mut sorted: Vec<&Finding> = findings.iter().collect();
    sorted.sort_by_key(|f| f.severity.sort_rank());
    let mut out = String::new();
    out.push_str(&i18n::tr(locale, "scan.health", &[]));
    out.push_str(&format!(": {health}/100\n"));
    out.push_str(&i18n::tr(locale, "ai.template_used", &[]));
    out.push('\n');
    if sorted.is_empty() {
        out.push_str(&i18n::tr(locale, "report.no_findings", &[]));
        out.push('\n');
        return out;
    }
    for f in sorted.iter().take(10) {
        if f.severity == Severity::Info {
            continue;
        }
        out.push_str(&format!(
            "- [{}] {}\n  {}\n",
            i18n::tr(locale, &f.severity.i18n_key(), &[]),
            f.title(locale),
            f.description(locale)
        ));
    }
    out.push('\n');
    for f in sorted.iter().take(5) {
        if f.severity == Severity::Info {
            continue;
        }
        out.push_str(&format!("> {}\n", f.action(locale)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Severity;
    use std::collections::BTreeMap;

    fn finding() -> Finding {
        let mut params = BTreeMap::new();
        params.insert("health".to_string(), "62".to_string());
        params.insert("serial_number".to_string(), "SECRET123".to_string());
        params.insert("hostname".to_string(), "client-pc".to_string());
        Finding {
            code: "BATTERY_LOW_HEALTH".into(),
            severity: Severity::Low,
            params,
        }
    }

    #[test]
    fn sanitizer_strips_identity_fields() {
        let ctx = sanitized_context(&[finding()]);
        let text = ctx.to_string();
        assert!(!text.contains("SECRET123"));
        assert!(!text.contains("client-pc"));
        assert!(text.contains("62"));
    }

    #[test]
    fn openrouter_request_shape() {
        let req = build_openrouter_request("some/model", "fr", &[finding()], 88);
        assert_eq!(req["model"], "some/model");
        assert_eq!(req["messages"][0]["role"], "system");
        assert!(req["messages"][1]["content"]
            .as_str()
            .unwrap()
            .contains("62"));
        assert!(!req.to_string().contains("SECRET123"));
    }

    #[test]
    fn template_works_in_both_languages() {
        let en = template_text("en", &[finding()], 97);
        let fr = template_text("fr", &[finding()], 97);
        assert!(en.contains("Health score"));
        assert!(fr.contains("État de santé"));
        assert!(en.contains("62"));
        assert!(fr.contains("62"));
    }

    #[test]
    fn unknown_provider_falls_back_to_template() {
        let out = explain("carrier-pigeon", "m", "en", &[finding()], 50);
        assert_eq!(out.provider_used, "template");
        assert!(out.fallback_reason.is_some());
    }
}
