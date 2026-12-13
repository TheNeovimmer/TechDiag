//! Technician terminal UI (`techdiag ui`).
//! Keys: s = scan (quick probe + template explanation), g = repair guides,
//! l = toggle en/fr, q = quit. Findings are stored as codes, so switching
//! language re-renders the same run instantly.
use crate::db::Db;
use crate::i18n;
use crate::model::RunDetail;
use crate::scan::{perform_scan, ScanRequest};
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct App {
    pub locale: String,
    pub detail: Option<RunDetail>,
    pub show_guides: bool,
    pub status: String,
    base: PathBuf,
}

impl App {
    pub fn new(base: &Path, locale: &str) -> App {
        let detail = Db::open(base).ok().and_then(|db| {
            db.latest_id()
                .ok()
                .flatten()
                .and_then(|id| db.load_run(id).ok().flatten())
        });
        App {
            locale: i18n::normalize_lang(locale),
            detail,
            show_guides: false,
            status: String::new(),
            base: base.to_path_buf(),
        }
    }

    fn scan(&mut self) {
        let req = ScanRequest {
            quick: true,
            no_ai: false,
            provider: "template".to_string(),
            model: "builtin".to_string(),
            locale: self.locale.clone(),
            job: self
                .detail
                .as_ref()
                .map(|d| d.job.clone())
                .unwrap_or_default(),
        };
        match perform_scan(&self.base, &req) {
            Ok(outcome) => {
                let run_id = outcome.detail.id;
                self.detail = Some(outcome.detail);
                self.status = i18n::tr(&self.locale, "ui.scanned", &[("id", &run_id.to_string())]);
                self.show_guides = false;
            }
            Err(e) => self.status = e,
        }
    }
}

fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(3),
        ])
        .split(f.area());
    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            i18n::tr(&app.locale, "ui.title", &[]),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("  [{}]", app.locale.to_uppercase())),
    ]))
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(header, chunks[0]);

    let mut lines: Vec<Line> = Vec::new();
    match &app.detail {
        None => lines.push(Line::raw(i18n::tr(&app.locale, "ui.no_data", &[]))),
        Some(d) => {
            lines.push(Line::from(vec![
                Span::raw(format!("{}: ", i18n::tr(&app.locale, "scan.health", &[]))),
                Span::styled(
                    format!("{}/100", d.health_score),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!(
                    "   {}   {} finding(s): {}",
                    d.ts,
                    d.raw.os_name,
                    d.findings.len()
                )),
            ]));
            lines.push(Line::raw(""));
            if app.show_guides {
                let guides = crate::guide::guides_for_run(d, &app.locale);
                if guides.is_empty() {
                    lines.push(Line::raw(i18n::tr(&app.locale, "ui.guides", &[])));
                    lines.push(Line::raw(i18n::tr(&app.locale, "guide.cmd_none", &[])));
                }
                for g in &guides {
                    lines.push(Line::styled(
                        format!("{} ({})", g.title, g.code),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ));
                    for (i, s) in g.steps.iter().enumerate() {
                        lines.push(Line::raw(format!("  {}. {}", i + 1, s)));
                    }
                    lines.push(Line::raw(""));
                }
            } else {
                lines.push(Line::styled(
                    i18n::tr(&app.locale, "ui.findings", &[]),
                    Style::default().add_modifier(Modifier::BOLD),
                ));
                if d.findings.is_empty() {
                    lines.push(Line::raw(i18n::tr(&app.locale, "report.no_findings", &[])));
                }
                for finding in &d.findings {
                    let sev = i18n::tr(&app.locale, &finding.severity.i18n_key(), &[]);
                    let sev_color = match finding.severity.as_str() {
                        "critical" => Color::Red,
                        "high" => Color::LightRed,
                        "medium" => Color::Yellow,
                        "low" => Color::Blue,
                        _ => Color::Gray,
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!("[{sev}] "), Style::default().fg(sev_color)),
                        Span::raw(format!("{} — {}", finding.code, finding.title(&app.locale))),
                    ]));
                    lines.push(Line::styled(
                        format!("    {}", finding.action(&app.locale)),
                        Style::default().fg(Color::DarkGray),
                    ));
                }
            }
        }
    }
    let body = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL))
        .wrap(Wrap { trim: false });
    f.render_widget(body, chunks[1]);

    let footer_text = if app.status.is_empty() {
        i18n::tr(&app.locale, "ui.keys", &[])
    } else {
        format!(
            "{}  |  {}",
            app.status,
            i18n::tr(&app.locale, "ui.keys", &[])
        )
    };
    let footer = Paragraph::new(footer_text).block(Block::default().borders(Borders::ALL));
    f.render_widget(footer, chunks[2]);
}

pub fn run(base: &Path, locale: &str) -> Result<(), String> {
    enable_raw_mode().map_err(|e| e.to_string())?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;
    let mut app = App::new(base, locale);
    let loop_result = (|| -> Result<(), String> {
        loop {
            terminal
                .draw(|f| draw(f, &app))
                .map_err(|e| e.to_string())?;
            if let Event::Key(key) = event::read().map_err(|e| e.to_string())? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('s') => {
                        app.status = i18n::tr(&app.locale, "scan.running", &[]);
                        let _ = terminal.draw(|f| draw(f, &app));
                        app.scan();
                    }
                    KeyCode::Char('g') => {
                        app.show_guides = !app.show_guides;
                        app.status = i18n::tr(&app.locale, "ui.guides", &[]);
                    }
                    KeyCode::Char('l') => {
                        app.locale = if app.locale == "fr" {
                            "en".into()
                        } else {
                            "fr".into()
                        };
                        app.status = String::new();
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    })();
    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen).ok();
    let _ = io::stdout().flush();
    loop_result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Finding, RawSystem, Severity};
    use ratatui::backend::TestBackend;

    #[test]
    fn renders_findings_and_language_switch() {
        let detail = RunDetail {
            id: 1,
            ts: "2026-01-01T00:00:00Z".into(),
            locale: "en".into(),
            health_score: 88,
            raw: RawSystem {
                hostname: "pc".into(),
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
        };
        let mut app = App {
            locale: "en".into(),
            detail: Some(detail),
            show_guides: false,
            status: String::new(),
            base: PathBuf::from("/tmp"),
        };
        let backend = TestBackend::new(100, 30);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| draw(f, &app)).unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            text.contains("Worn battery"),
            "en findings expected:\n{text}"
        );

        app.locale = "fr".into();
        term.draw(|f| draw(f, &app)).unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            text.contains("Batterie"),
            "fr findings expected after switch:\n{text}"
        );
    }
}
