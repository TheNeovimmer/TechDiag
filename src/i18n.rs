//! Embedded en/fr localization. English is the default/fallback.
//! Translations are key=value files compiled into the binary with include_str!,
//! so the portable single-exe build carries both languages.
use std::collections::HashMap;
use std::sync::OnceLock;

struct Locales {
    en: HashMap<String, String>,
    fr: HashMap<String, String>,
}

fn parse(src: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().replace("\\n", "\n"));
        }
    }
    map
}

fn locales() -> &'static Locales {
    static LOCALES: OnceLock<Locales> = OnceLock::new();
    LOCALES.get_or_init(|| Locales {
        en: parse(include_str!("../locales/en.txt")),
        fr: parse(include_str!("../locales/fr.txt")),
    })
}

/// Normalize any user-supplied language tag to "en" or "fr" (English first/default).
pub fn normalize_lang(input: &str) -> String {
    let s = input.trim().to_lowercase();
    if s == "fr"
        || s.starts_with("fr-")
        || s.starts_with("fr_")
        || s == "french"
        || s == "français"
        || s == "francais"
    {
        "fr".to_string()
    } else {
        "en".to_string()
    }
}

pub fn is_fr(lang: &str) -> bool {
    normalize_lang(lang) == "fr"
}

/// Translate `key` for `lang`, falling back to English, then to the key itself.
/// `{name}` placeholders are replaced from `params`.
pub fn tr(lang: &str, key: &str, params: &[(&str, &str)]) -> String {
    let l = locales();
    let template = if is_fr(lang) {
        l.fr.get(key).or_else(|| l.en.get(key))
    } else {
        l.en.get(key)
    }
    .map(|s| s.as_str())
    .unwrap_or(key);
    let mut out = template.to_string();
    for (name, value) in params {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
pub fn key_set_en_fr() -> (Vec<String>, Vec<String>) {
    let l = locales();
    let mut en: Vec<String> = l.en.keys().cloned().collect();
    let mut fr: Vec<String> = l.fr.keys().cloned().collect();
    en.sort();
    fr.sort();
    (en, fr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn en_fr_key_parity() {
        let (en, fr) = key_set_en_fr();
        assert_eq!(en, fr, "en/fr locale keys must match exactly");
    }

    #[test]
    fn fallback_and_normalize() {
        assert_eq!(normalize_lang("fr-FR"), "fr");
        assert_eq!(normalize_lang("EN"), "en");
        assert_eq!(normalize_lang(""), "en");
        assert_eq!(tr("fr", "scan.done", &[]), "Diagnostic terminé.");
        // unknown key falls back to the key itself (never panics, never blank)
        assert_eq!(tr("en", "no.such.key", &[]), "no.such.key");
        assert!(tr(
            "en",
            "finding.DISK_HIGH_USAGE.title",
            &[("mount", "/"), ("used_pct", "91")]
        )
        .contains("/"));
    }
}
