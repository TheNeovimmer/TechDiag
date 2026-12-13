//! Project-folder configuration. Config, DB and reports live next to the
//! executable (portable folder) — override with --home or TECHDIAG_HOME.
//! The OpenRouter API key is NEVER stored here: it comes from the
//! OPENROUTER_API_KEY environment variable only.
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

pub const DEFAULT_OPENROUTER_MODEL: &str = "openai/gpt-4o-mini";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub app: AppCfg,
    pub ai: AiCfg,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppCfg {
    #[serde(default = "default_lang")]
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiCfg {
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default = "default_model")]
    pub model: String,
}

fn default_lang() -> String {
    "en".to_string()
}
fn default_provider() -> String {
    "openrouter".to_string()
}
fn default_model() -> String {
    DEFAULT_OPENROUTER_MODEL.to_string()
}

impl Default for Config {
    fn default() -> Self {
        Config {
            app: AppCfg {
                language: default_lang(),
            },
            ai: AiCfg {
                provider: default_provider(),
                model: default_model(),
            },
        }
    }
}

/// Project folder: TECHDIAG_HOME / --home override, else the executable's
/// folder (dev builds under target/ use the cwd so `cargo run` works
/// from the project root).
pub fn base_dir(override_home: Option<&Path>) -> PathBuf {
    if let Some(p) = override_home {
        return p.to_path_buf();
    }
    if let Ok(p) = std::env::var("TECHDIAG_HOME") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let s = dir.to_string_lossy().replace('\\', "/");
            if s.ends_with("/target/debug") || s.ends_with("/target/release") {
                return std::env::current_dir().unwrap_or_else(|_| dir.to_path_buf());
            }
            return dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn save(base: &Path, cfg: &Config) -> Result<(), String> {
    std::fs::create_dir_all(base).map_err(|e| e.to_string())?;
    let text = toml::to_string(cfg).map_err(|e| e.to_string())?;
    std::fs::write(config_path(base), text).map_err(|e| e.to_string())
}

pub fn config_path(base: &Path) -> PathBuf {
    base.join("config.toml")
}

/// Load config, creating it on first run. When `interactive` is true and
/// stdin is a TTY, ask language + provider + model (English first).
/// Non-interactive runs get safe defaults: en + openrouter.
pub fn load_or_create(base: &Path, interactive: bool) -> Config {
    let path = config_path(base);
    if path.exists() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(cfg) = toml::from_str::<Config>(&text) {
                return cfg;
            }
        }
        return Config::default();
    }
    let mut cfg = Config::default();
    let tty = interactive && stdin_is_tty();
    if tty {
        let lang = prompt("cfg.prompt_language", "en");
        cfg.app.language = crate::i18n::normalize_lang(match lang.trim() {
            "2" => "fr",
            other => other,
        });
        let lang_now = cfg.app.language.clone();
        let provider = prompt(&lang_now, "cfg.prompt_provider");
        cfg.ai.provider = match provider.trim() {
            "2" => "template".to_string(),
            _ => "openrouter".to_string(),
        };
        if cfg.ai.provider == "openrouter" {
            let model = prompt(&lang_now, "cfg.prompt_model");
            let model = model.trim();
            if !model.is_empty() {
                cfg.ai.model = model.to_string();
            }
        }
    }
    let _ = std::fs::create_dir_all(base);
    if let Ok(text) = toml::to_string(&cfg) {
        let _ = std::fs::write(&path, text);
        println!(
            "{}",
            crate::i18n::tr(
                &cfg.app.language,
                "cfg.created",
                &[("path", &path.display().to_string())]
            )
        );
    }
    cfg
}

fn stdin_is_tty() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal()
}

fn prompt(lang: &str, key: &str) -> String {
    // First-run prompts are bilingual by design (both languages shown in the key text).
    print!("{} ", crate::i18n::tr(lang, key, &[]));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

pub fn confirm_prompt(question: &str) -> bool {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    let a = line.trim().to_lowercase();
    a == "y" || a == "yes" || a == "o" || a == "oui"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_english_openrouter() {
        let cfg = Config::default();
        assert_eq!(cfg.app.language, "en");
        assert_eq!(cfg.ai.provider, "openrouter");
        assert!(!cfg.ai.model.is_empty());
    }

    #[test]
    fn config_roundtrip() {
        let mut cfg = Config::default();
        cfg.app.language = "fr".into();
        cfg.ai.provider = "template".into();
        let text = toml::to_string(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.app.language, "fr");
        assert_eq!(back.ai.provider, "template");
        // The API key must never be a config field.
        assert!(!text.to_lowercase().contains("api_key"));
        assert!(!text.to_lowercase().contains("bearer"));
    }
}
