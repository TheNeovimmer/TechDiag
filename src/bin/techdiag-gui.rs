//! TechDiag graphical console (egui) — operate-mode bench triage workbench:
//! severity-ordered findings queue + persistent inspector, repairs,
//! hardware tests, repair guides, history and settings.
//! Optional binary: `cargo build --release --features gui`.
#![cfg(feature = "gui")]

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use techdiag::config;
use techdiag::db::{Db, RunSummary};
use techdiag::guide;
use techdiag::hwtest;
use techdiag::i18n;
use techdiag::model::{Finding, JobInfo, RunDetail, Severity};
use techdiag::scan::{perform_scan, ScanOutcome, ScanRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Dashboard,
    Findings,
    Fixes,
    Tests,
    Guides,
    History,
    Settings,
}

// ---- Palette (restrained blue-grey neutrals + one accent) ----------------
#[derive(Clone, Copy)]
struct Palette {
    bg: egui::Color32,
    rail: egui::Color32,
    card: egui::Color32,
    border: egui::Color32,
    text: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    accent_soft: egui::Color32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: egui::Color32::from_rgb(0x0b, 0x11, 0x18),
            rail: egui::Color32::from_rgb(0x0d, 0x15, 0x22),
            card: egui::Color32::from_rgb(0x13, 0x1d, 0x2b),
            border: egui::Color32::from_rgb(0x2a, 0x39, 0x52),
            text: egui::Color32::from_rgb(0xe8, 0xee, 0xf6),
            muted: egui::Color32::from_rgb(0x9a, 0xad, 0xc4),
            accent: egui::Color32::from_rgb(0x3b, 0x82, 0xf6),
            accent_soft: egui::Color32::from_rgb(0x16, 0x2b, 0x4a),
        }
    } else {
        Palette {
            bg: egui::Color32::from_rgb(0xe8, 0xec, 0xf2),
            rail: egui::Color32::from_rgb(0xdf, 0xe6, 0xef),
            card: egui::Color32::from_rgb(0xff, 0xff, 0xff),
            border: egui::Color32::from_rgb(0xc4, 0xcf, 0xdd),
            text: egui::Color32::from_rgb(0x16, 0x23, 0x3a),
            muted: egui::Color32::from_rgb(0x54, 0x66, 0x7e),
            accent: egui::Color32::from_rgb(0x25, 0x63, 0xeb),
            accent_soft: egui::Color32::from_rgb(0xdb, 0xe7, 0xf5),
        }
    }
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = palette(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.rail;
    visuals.override_text_color = Some(p.text);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, p.accent);
    for w in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.open,
    ] {
        w.rounding = egui::Rounding::same(8.0);
    }
    visuals.widgets.inactive.bg_fill = p.card;
    visuals.widgets.inactive.weak_bg_fill = p.card;
    visuals.widgets.hovered.bg_fill = p.border;
    visuals.widgets.hovered.weak_bg_fill = p.border;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.5_f32, p.accent);
    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.noninteractive.bg_fill = p.card;
    visuals.widgets.noninteractive.weak_bg_fill = p.card;
    let mut style = egui::Style::default();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(11.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(12.0);
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(22.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.5));
    ctx.set_style(style);
}

fn sev_color(sev: Severity) -> egui::Color32 {
    match sev {
        Severity::Critical => egui::Color32::from_rgb(0xe5, 0x3e, 0x2e),
        Severity::High => egui::Color32::from_rgb(0xe8, 0x7a, 0x1d),
        Severity::Medium => egui::Color32::from_rgb(0xd9, 0xa4, 0x0f),
        Severity::Low => egui::Color32::from_rgb(0x3b, 0x82, 0xf6),
        Severity::Info => egui::Color32::from_rgb(0x7d, 0x8f, 0xa8),
    }
}

fn score_color(score: i64) -> egui::Color32 {
    if score >= 80 {
        egui::Color32::from_rgb(0x3f, 0xb9, 0x50)
    } else if score >= 50 {
        egui::Color32::from_rgb(0xd9, 0xa4, 0x0f)
    } else {
        egui::Color32::from_rgb(0xe5, 0x3e, 0x2e)
    }
}

fn open_folder(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = path;
    }
}

fn same_finding(a: &Finding, b: &Finding) -> bool {
    a.code == b.code && a.params == b.params
}

fn first_finding(detail: &RunDetail) -> Option<Finding> {
    let mut fs = detail.findings.clone();
    fs.sort_by_key(|f| f.severity.sort_rank());
    fs.into_iter().next()
}

fn health_bar(ui: &mut egui::Ui, score: i64, border: egui::Color32) {
    let frac = (score.clamp(0, 100) as f32) / 100.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(210.0, 12.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect.shrink(1.0), egui::Rounding::same(6.0), border);
    let filled = egui::Rect::from_min_max(
        rect.left_top(),
        egui::pos2(rect.left() + rect.width() * frac, rect.bottom()),
    );
    if filled.width() > 2.0 {
        painter.rect_filled(
            filled.shrink(1.0),
            egui::Rounding::same(6.0),
            score_color(score),
        );
    }
}

fn framed(ui: &mut egui::Ui, p: &Palette, fill: egui::Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame {
        fill,
        rounding: egui::Rounding::same(12.0),
        inner_margin: egui::Margin::same(14.0),
        stroke: egui::Stroke::new(1.0_f32, p.border),
        ..Default::default()
    }
    .show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

// ---- Application state ---------------------------------------------------

struct GuiApp {
    base: PathBuf,
    locale: String,
    provider: String,
    model: String,
    customer: String,
    ticket: String,
    technician: String,
    serial: String,
    notes: String,
    detail: Option<RunDetail>,
    history: Vec<RunSummary>,
    status: String,
    selected_finding: Option<Finding>,
    scan_rx: Option<Receiver<Result<ScanOutcome, String>>>,
    fix_rx: Option<Receiver<(String, bool, String)>>,
    page: Page,
    severity_filter: Option<Severity>,
    search: String,
    dark_theme: bool,
    theme_applied: Option<bool>,
}

impl GuiApp {
    fn new() -> GuiApp {
        let base = config::base_dir(None);
        let cfg = config::load_or_create(&base, false);
        let (detail, history) = match Db::open(&base) {
            Ok(db) => {
                let h = db.history(30).unwrap_or_default();
                let d = db
                    .latest_id()
                    .ok()
                    .flatten()
                    .and_then(|id| db.load_run(id).ok().flatten());
                (d, h)
            }
            Err(_) => (None, Vec::new()),
        };
        let job = detail.as_ref().map(|d| d.job.clone()).unwrap_or_default();
        let selected = detail.as_ref().and_then(first_finding);
        GuiApp {
            base,
            locale: i18n::normalize_lang(&cfg.app.language),
            provider: cfg.ai.provider.clone(),
            model: cfg.ai.model.clone(),
            customer: job.customer.unwrap_or_default(),
            ticket: job.ticket.unwrap_or_default(),
            technician: job.technician.unwrap_or_default(),
            serial: job.serial.unwrap_or_default(),
            notes: job.notes.unwrap_or_default(),
            detail,
            history,
            status: String::new(),
            selected_finding: selected,
            scan_rx: None,
            fix_rx: None,
            page: Page::Dashboard,
            severity_filter: None,
            search: String::new(),
            dark_theme: true,
            theme_applied: None,
        }
    }

    fn tr(&self, key: &str) -> String {
        i18n::tr(&self.locale, key, &[])
    }

    fn p(&self) -> Palette {
        palette(self.dark_theme)
    }

    fn job(&self) -> JobInfo {
        let opt = |s: &String| {
            if s.trim().is_empty() {
                None
            } else {
                Some(s.trim().to_string())
            }
        };
        JobInfo {
            customer: opt(&self.customer),
            ticket: opt(&self.ticket),
            technician: opt(&self.technician),
            serial: opt(&self.serial),
            notes: opt(&self.notes),
        }
    }

    fn reload_history(&mut self) {
        if let Ok(db) = Db::open(&self.base) {
            self.history = db.history(30).unwrap_or_default();
        }
    }

    fn reload_detail(&mut self) {
        if let Ok(db) = Db::open(&self.base) {
            if let Some(d) = &self.detail {
                self.detail = db.load_run(d.id).ok().flatten();
            }
        }
    }

    fn start_scan(&mut self) {
        let (tx, rx) = channel();
        self.scan_rx = Some(rx);
        self.status = self.tr("gui.running");
        let base = self.base.clone();
        let req = ScanRequest {
            quick: false,
            no_ai: false,
            provider: self.provider.clone(),
            model: self.model.clone(),
            locale: self.locale.clone(),
            job: self.job(),
        };
        std::thread::spawn(move || {
            let _ = tx.send(perform_scan(&base, &req));
        });
    }

    fn start_fix(&mut self, code: String, findings: Vec<Finding>) {
        let (tx, rx) = channel();
        self.fix_rx = Some(rx);
        let base = self.base.clone();
        let locale = self.locale.clone();
        std::thread::spawn(move || {
            let outcome = techdiag::fixes::apply(&code, &findings, &base);
            let p: Vec<(&str, &str)> = outcome
                .detail_params
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let detail_text = i18n::tr(&locale, outcome.detail_key, &p);
            let _ = tx.send((code, outcome.success, detail_text));
        });
    }

    fn record_test(&mut self, code: &str, pass: bool) {
        if let Some(d) = self.detail.clone() {
            if let Ok(db) = Db::open(&self.base) {
                let result = if pass { "pass" } else { "fail" };
                let _ = db.record_hw_test(d.id, code, result, "-");
            }
            self.reload_detail();
            let name = i18n::tr(&self.locale, &format!("hwtest.{code}.name"), &[]);
            let res = i18n::tr(
                &self.locale,
                &format!("test.result_{}", if pass { "pass" } else { "fail" }),
                &[],
            );
            self.status = i18n::tr(
                &self.locale,
                "test.recorded",
                &[("name", &name), ("result", &res), ("detail", "-")],
            );
        }
    }

    fn run_auto_tests(&mut self) {
        let Some(d) = self.detail.clone() else { return };
        let tests = hwtest::auto_hw_tests(&d.raw);
        if let Ok(db) = Db::open(&self.base) {
            for (code, result, det) in &tests {
                let _ = db.record_hw_test(d.id, code, result, det);
            }
        }
        self.status = format!("{}: {}", self.tr("gui.test_auto"), tests.len());
        self.reload_detail();
    }

    fn poll_channels(&mut self) {
        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(Ok(outcome)) => {
                    let id = outcome.detail.id;
                    self.selected_finding = first_finding(&outcome.detail);
                    self.detail = Some(outcome.detail);
                    self.status = i18n::tr(&self.locale, "ui.scanned", &[("id", &id.to_string())]);
                    self.scan_rx = None;
                    self.page = Page::Dashboard;
                    self.reload_history();
                }
                Ok(Err(e)) => {
                    self.status = e;
                    self.scan_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.scan_rx = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.fix_rx {
            match rx.try_recv() {
                Ok((code, success, detail_text)) => {
                    let status_key = if success {
                        "fix.status_success"
                    } else {
                        "fix.status_failed"
                    };
                    self.status = i18n::tr(
                        &self.locale,
                        "fix.applied",
                        &[
                            ("code", &code),
                            ("status", &i18n::tr(&self.locale, status_key, &[])),
                            ("detail", &detail_text),
                        ],
                    );
                    self.fix_rx = None;
                    self.reload_detail();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.fix_rx = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn save_settings(&mut self) {
        let mut cfg = config::load_or_create(&self.base, false);
        cfg.app.language = self.locale.clone();
        cfg.ai.provider = self.provider.clone();
        cfg.ai.model = self.model.clone();
        match config::save(&self.base, &cfg) {
            Ok(()) => self.status = self.tr("gui.save_settings"),
            Err(e) => self.status = e,
        }
    }

    fn page_title(&self) -> String {
        self.tr(match self.page {
            Page::Dashboard => "gui.nav_dashboard",
            Page::Findings => "gui.nav_findings",
            Page::Fixes => "gui.nav_fixes",
            Page::Tests => "gui.nav_tests",
            Page::Guides => "gui.nav_guides",
            Page::History => "gui.nav_history",
            Page::Settings => "gui.nav_settings",
        })
    }

    fn health_word(&self, score: i64) -> String {
        let key = if score >= 80 {
            "client.health_good"
        } else if score >= 50 {
            "client.health_fair"
        } else {
            "client.health_poor"
        };
        self.tr(key)
    }

    fn sev_badge(&self, ui: &mut egui::Ui, sev: Severity) {
        let label = i18n::tr(&self.locale, &sev.i18n_key(), &[]);
        ui.label(
            egui::RichText::new(format!(" {label} "))
                .strong()
                .color(egui::Color32::WHITE)
                .background_color(sev_color(sev)),
        );
    }

    // ---- Queue + inspector (signature interaction) ------------------------

    fn render_queue(&mut self, ui: &mut egui::Ui, items: &[Finding]) {
        if items.is_empty() {
            ui.label(self.tr("report.no_findings"));
            return;
        }
        for f in items {
            let selected = self
                .selected_finding
                .as_ref()
                .map_or(false, |s| same_finding(s, f));
            ui.horizontal(|ui| {
                self.sev_badge(ui, f.severity);
                let resp = ui.selectable_label(
                    selected,
                    egui::RichText::new(f.title(&self.locale))
                        .strong()
                        .color(self.p().text),
                );
                if resp.clicked() {
                    self.selected_finding = Some(f.clone());
                }
            });
            ui.label(
                egui::RichText::new(&f.code)
                    .color(self.p().muted)
                    .monospace()
                    .size(11.0),
            );
            ui.separator();
        }
    }

    fn render_inspector(&mut self, ui: &mut egui::Ui, finding: Option<Finding>) {
        let p = self.p();
        let Some(f) = finding else {
            framed(ui, &p, p.card, |ui| {
                ui.label(self.tr("gui.choose_finding"));
            });
            return;
        };
        let all_findings = self
            .detail
            .as_ref()
            .map(|d| d.findings.clone())
            .unwrap_or_default();
        framed(ui, &p, p.card, |ui| {
            ui.horizontal(|ui| {
                self.sev_badge(ui, f.severity);
                ui.label(egui::RichText::new(&f.code).color(p.muted).monospace());
            });
            ui.label(
                egui::RichText::new(f.title(&self.locale))
                    .strong()
                    .size(16.0),
            );
            ui.add_space(4.0);
            ui.label(f.description(&self.locale));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(f.action(&self.locale)).color(p.accent));
            ui.separator();
            ui.vertical(|ui| {
                if ui.button(self.tr("gui.guide")).clicked() {
                    self.selected_finding = Some(f.clone());
                    self.page = Page::Guides;
                }
                // Related fixes for this finding (stacked: labels stay readable).
                for def in techdiag::model::FIX_CATALOG
                    .iter()
                    .filter(|d| d.finding_codes.contains(&f.code.as_str()))
                {
                    let label = format!("{}: {}", self.tr("gui.apply"), def.code);
                    if self.fix_rx.is_none() && ui.button(label).clicked() {
                        self.start_fix(def.code.to_string(), all_findings.clone());
                    }
                }
            });
        });
    }

    fn effective_selection(&self, items: &[Finding]) -> Option<Finding> {
        if let Some(sel) = &self.selected_finding {
            if items.iter().any(|f| same_finding(f, sel)) {
                return Some(sel.clone());
            }
        }
        items.first().cloned()
    }

    // ---- Pages ------------------------------------------------------------

    fn render_dashboard(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        // Job strip (compact, single row of fields).
        ui.label(
            egui::RichText::new(self.tr("gui.job_section"))
                .strong()
                .size(15.0),
        );
        egui::Grid::new("jobfields-dash")
            .num_columns(4)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(self.tr("job.customer"));
                ui.text_edit_singleline(&mut self.customer);
                ui.label(self.tr("job.ticket"));
                ui.text_edit_singleline(&mut self.ticket);
                ui.end_row();
                ui.label(self.tr("job.technician"));
                ui.text_edit_singleline(&mut self.technician);
                ui.label(self.tr("job.serial"));
                ui.text_edit_singleline(&mut self.serial);
                ui.end_row();
            });

        // Primary actions.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if self.scan_rx.is_none() {
                let btn = egui::Button::new(
                    egui::RichText::new(format!("▶  {}", self.tr("gui.scan")))
                        .strong()
                        .size(16.0)
                        .color(egui::Color32::WHITE),
                )
                .fill(p.accent);
                if ui.add(btn).clicked() {
                    self.start_scan();
                }
            } else {
                ui.spinner();
                ui.label(self.tr("gui.running"));
            }
            if ui.button(self.tr("gui.test_auto")).clicked() && self.detail.is_some() {
                self.run_auto_tests();
            }
            if ui.button(self.tr("gui.open_reports")).clicked() {
                open_folder(&self.base.join("reports"));
            }
        });

        let Some(d) = self.detail.clone() else {
            ui.add_space(12.0);
            framed(ui, &p, p.card, |ui| {
                ui.label(
                    egui::RichText::new(self.tr("gui.empty_title"))
                        .strong()
                        .size(17.0),
                );
                ui.label(egui::RichText::new(self.tr("gui.empty_body")).color(p.muted));
            });
            return;
        };

        // Verdict strip: health + identity + severity counts on one line.
        ui.add_space(10.0);
        framed(ui, &p, p.card, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(self.health_word(d.health_score))
                        .strong()
                        .size(16.0)
                        .color(score_color(d.health_score)),
                );
                health_bar(ui, d.health_score, p.border);
                ui.label(format!("{}/100", d.health_score));
            });
            ui.add_space(4.0);
            let mut sorted = d.findings.clone();
            sorted.sort_by_key(|f| f.severity.sort_rank());
            let crit = sorted
                .iter()
                .filter(|f| f.severity == Severity::Critical)
                .count();
            let high = sorted
                .iter()
                .filter(|f| f.severity == Severity::High)
                .count();
            let med = sorted
                .iter()
                .filter(|f| f.severity == Severity::Medium)
                .count();
            let low = sorted
                .iter()
                .filter(|f| f.severity == Severity::Low)
                .count();
            let info = sorted
                .iter()
                .filter(|f| f.severity == Severity::Info)
                .count();
            ui.label(
                egui::RichText::new(format!(
                    "{} {} · {} {} · {} {} · {} {} · {} {}",
                    crit,
                    i18n::tr(&self.locale, "sev.critical", &[]),
                    high,
                    i18n::tr(&self.locale, "sev.high", &[]),
                    med,
                    i18n::tr(&self.locale, "sev.medium", &[]),
                    low,
                    i18n::tr(&self.locale, "sev.low", &[]),
                    info,
                    i18n::tr(&self.locale, "sev.info", &[]),
                ))
                .color(p.muted),
            );
            let mut facts = vec![format!("{} {}", d.raw.os_name, d.raw.os_version)];
            if let Some(m) = &d.raw.machine_model {
                facts.push(m.clone());
            }
            if let Some(mb) = d.raw.total_ram_mb {
                facts.push(format!("{} MB RAM", mb));
            }
            if let Some(b) = &d.raw.battery {
                if let Some(pc) = b.percent {
                    facts.push(format!("{} {}%", self.tr("machine.battery"), pc));
                }
            }
            if let Some(t) = d.raw.max_temp_c {
                facts.push(format!("{t}°C"));
            }
            ui.label(egui::RichText::new(facts.join(" · ")).color(p.muted));
        });

        // Workbench: queue + inspector.
        ui.add_space(10.0);
        let mut sorted = d.findings.clone();
        sorted.sort_by_key(|f| f.severity.sort_rank());
        let inspector_finding = self.effective_selection(&sorted);
        ui.columns(2, |cols| {
            cols[0].label(
                egui::RichText::new(format!("{} ({})", self.tr("ui.findings"), sorted.len()))
                    .strong()
                    .size(15.0),
            );
            self.render_queue(&mut cols[0], &sorted);
            cols[1].label(
                egui::RichText::new(self.tr("report.details"))
                    .strong()
                    .size(15.0),
            );
            self.render_inspector(&mut cols[1], inspector_finding);
        });
    }

    fn render_findings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.tr("gui.search"));
            ui.text_edit_singleline(&mut self.search);
            egui::ComboBox::from_id_salt("sevfilter")
                .selected_text(match self.severity_filter {
                    None => self.tr("gui.all_severities"),
                    Some(s) => i18n::tr(&self.locale, &s.i18n_key(), &[]),
                })
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            self.severity_filter.is_none(),
                            self.tr("gui.all_severities"),
                        )
                        .clicked()
                    {
                        self.severity_filter = None;
                    }
                    for sev in [
                        Severity::Critical,
                        Severity::High,
                        Severity::Medium,
                        Severity::Low,
                        Severity::Info,
                    ] {
                        let label = i18n::tr(&self.locale, &sev.i18n_key(), &[]);
                        if ui
                            .selectable_label(self.severity_filter == Some(sev), label)
                            .clicked()
                        {
                            self.severity_filter = Some(sev);
                        }
                    }
                });
        });

        let Some(d) = self.detail.clone() else {
            ui.label(self.tr("ui.no_data"));
            return;
        };
        let q = self.search.trim().to_lowercase();
        let items: Vec<Finding> = d
            .findings
            .iter()
            .filter(|f| {
                self.severity_filter.map_or(true, |sf| f.severity == sf)
                    && (q.is_empty()
                        || format!(
                            "{} {} {} {}",
                            f.code,
                            f.title(&self.locale),
                            f.description(&self.locale),
                            f.action(&self.locale)
                        )
                        .to_lowercase()
                        .contains(&q))
            })
            .cloned()
            .collect();
        let inspector_finding = self.effective_selection(&items);
        if items.is_empty() {
            ui.label(self.tr("gui.no_findings_filtered"));
        }
        ui.columns(2, |cols| {
            self.render_queue(&mut cols[0], &items);
            self.render_inspector(&mut cols[1], inspector_finding);
        });
    }

    fn render_fixes(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.detail.clone() else {
            ui.label(self.tr("ui.no_data"));
            return;
        };
        let applicable: Vec<String> = techdiag::model::applicable_fixes(&d.findings)
            .iter()
            .map(|f| f.code.to_string())
            .collect();
        egui::Grid::new("fixes-grid")
            .num_columns(4)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                for key in [
                    "gui.col_code",
                    "gui.col_fix",
                    "gui.col_risk",
                    "gui.col_action",
                ] {
                    ui.label(
                        egui::RichText::new(self.tr(key))
                            .strong()
                            .color(self.p().muted),
                    );
                }
                ui.end_row();
                for def in techdiag::fixes::catalog() {
                    let is_app = applicable.contains(&def.code.to_string());
                    ui.label(egui::RichText::new(def.code).monospace().strong());
                    ui.vertical(|ui| {
                        ui.label(i18n::tr(
                            &self.locale,
                            &format!("fix.{}.name", def.code),
                            &[],
                        ));
                        ui.label(
                            egui::RichText::new(i18n::tr(
                                &self.locale,
                                &format!("fix.{}.desc", def.code),
                                &[],
                            ))
                            .color(self.p().muted),
                        );
                    });
                    ui.label(
                        egui::RichText::new(i18n::tr(
                            &self.locale,
                            &format!("fix.{}.risk", def.code),
                            &[],
                        ))
                        .color(self.p().muted),
                    );
                    if is_app {
                        if self.fix_rx.is_none() && ui.button(self.tr("gui.apply")).clicked() {
                            self.start_fix(def.code.to_string(), d.findings.clone());
                        }
                        ui.colored_label(
                            score_color(80),
                            format!("[{}]", self.tr("fix.applicable")),
                        );
                    } else {
                        ui.label(egui::RichText::new("—").color(self.p().muted));
                    }
                    ui.end_row();
                }
            });
    }

    fn render_tests(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.detail.clone() else {
            ui.label(self.tr("ui.no_data"));
            return;
        };
        ui.horizontal(|ui| {
            if ui.button(self.tr("gui.test_auto")).clicked() {
                self.run_auto_tests();
            }
            ui.label(egui::RichText::new(self.tr("gui.manual_tests")).color(self.p().muted));
        });

        ui.add_space(6.0);
        egui::Grid::new("manual-tests")
            .num_columns(3)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                for code in [
                    "SCREEN", "KEYBOARD", "AUDIO", "FAN", "MIC", "GPU", "USB", "WEBCAM",
                ] {
                    ui.label(i18n::tr(&self.locale, &format!("hwtest.{code}.name"), &[]));
                    if ui.button(self.tr("test.result_pass")).clicked() {
                        self.record_test(code, true);
                    }
                    if ui.button(self.tr("test.result_fail")).clicked() {
                        self.record_test(code, false);
                    }
                    ui.end_row();
                }
            });

        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(self.tr("report.hw_tests"))
                .strong()
                .size(15.0),
        );
        if d.hardware_tests.is_empty() {
            ui.label(self.tr("test.none"));
        } else {
            egui::Grid::new("hw-results")
                .num_columns(3)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for h in &d.hardware_tests {
                        let name_key = format!("hwtest.{}.name", h.test_code);
                        let name = i18n::tr(&self.locale, &name_key, &[]);
                        let name = if name == name_key {
                            h.test_code.clone()
                        } else {
                            name
                        };
                        let res_key = format!("test.result_{}", h.result);
                        let res = i18n::tr(&self.locale, &res_key, &[]);
                        let res = if res == res_key {
                            h.result.clone()
                        } else {
                            res
                        };
                        let color = match h.result.as_str() {
                            "pass" => score_color(90),
                            "fail" => score_color(30),
                            _ => self.p().muted,
                        };
                        ui.label(name);
                        ui.colored_label(color, egui::RichText::new(res).strong());
                        ui.label(h.detail.clone());
                        ui.end_row();
                    }
                });
        }
    }

    fn render_guides(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.detail.clone() else {
            ui.label(self.tr("ui.no_data"));
            return;
        };
        let selected = self
            .selected_finding
            .clone()
            .filter(|s| d.findings.iter().any(|f| same_finding(f, s)))
            .or_else(|| first_finding(&d));
        let p = self.p();
        ui.columns(2, |cols| {
            // Left: finding selector list.
            for f in &d.findings {
                let is_sel = selected.as_ref().map_or(false, |s| same_finding(s, f));
                if cols[0]
                    .selectable_label(is_sel, format!("{} — {}", f.code, f.title(&self.locale)))
                    .clicked()
                {
                    self.selected_finding = Some(f.clone());
                }
            }
            // Right: guide body.
            match &selected {
                Some(f) => {
                    let g = guide::guide_for(f, &self.locale);
                    cols[1].label(
                        egui::RichText::new(i18n::tr(
                            &self.locale,
                            "guide.for_finding",
                            &[("title", &g.title)],
                        ))
                        .strong()
                        .size(16.0),
                    );
                    cols[1].label(
                        egui::RichText::new(format!(
                            "{}: {} · {}: {} · {}: {}",
                            self.tr("guide.difficulty_label"),
                            g.difficulty,
                            self.tr("guide.time_label"),
                            g.time,
                            self.tr("guide.tools_label"),
                            g.tools
                        ))
                        .color(p.muted),
                    );
                    cols[1].add_space(6.0);
                    // Safety steps first, tinted.
                    framed(&mut cols[1], &p, p.accent_soft, |ui| {
                        ui.label(
                            egui::RichText::new(self.tr("guide.safety_title"))
                                .strong()
                                .color(p.accent),
                        );
                        for s in g.steps.iter().take(3) {
                            ui.label(s.clone());
                        }
                    });
                    cols[1].add_space(6.0);
                    for (i, s) in g.steps.iter().skip(3).enumerate() {
                        cols[1].label(format!("{}. {}", i + 1, s));
                        cols[1].add_space(2.0);
                    }
                }
                None => {
                    cols[1].label(self.tr("guide.cmd_none"));
                }
            }
        });
    }

    fn render_history(&mut self, ui: &mut egui::Ui) {
        if self.history.is_empty() {
            ui.label(self.tr("history.empty"));
            return;
        }
        let history = self.history.clone();
        egui::Grid::new("history-grid")
            .num_columns(5)
            .spacing([14.0, 8.0])
            .show(ui, |ui| {
                for key in [
                    "report.generated",
                    "machine.host",
                    "report.health_score",
                    "report.findings",
                    "gui.col_action",
                ] {
                    ui.label(
                        egui::RichText::new(self.tr(key))
                            .strong()
                            .color(self.p().muted),
                    );
                }
                ui.end_row();
                for run in &history {
                    ui.label(run.ts.clone());
                    ui.label(run.hostname.clone());
                    ui.colored_label(
                        score_color(run.health_score),
                        egui::RichText::new(format!("{}/100", run.health_score)).strong(),
                    );
                    ui.label(format!("{}", run.findings_count));
                    if ui.button(self.tr("gui.load")).clicked() {
                        if let Ok(db) = Db::open(&self.base) {
                            if let Ok(Some(dd)) = db.load_run(run.id) {
                                self.selected_finding = first_finding(&dd);
                                self.detail = Some(dd);
                                self.page = Page::Dashboard;
                            }
                        }
                    }
                    ui.end_row();
                }
            });
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(self.tr("gui.settings"))
                .strong()
                .size(16.0),
        );
        ui.add_space(6.0);
        egui::Grid::new("settings-grid")
            .num_columns(2)
            .spacing([14.0, 10.0])
            .show(ui, |ui| {
                ui.label(self.tr("gui.language"));
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.locale == "en", "English")
                        .clicked()
                    {
                        self.locale = "en".into();
                    }
                    if ui
                        .selectable_label(self.locale == "fr", "Français")
                        .clicked()
                    {
                        self.locale = "fr".into();
                    }
                });
                ui.end_row();
                ui.label(self.tr("gui.theme"));
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.dark_theme, self.tr("gui.theme_dark"))
                        .clicked()
                    {
                        self.dark_theme = true;
                    }
                    if ui
                        .selectable_label(!self.dark_theme, self.tr("gui.theme_light"))
                        .clicked()
                    {
                        self.dark_theme = false;
                    }
                });
                ui.end_row();
                ui.label(self.tr("gui.provider"));
                egui::ComboBox::from_id_salt("provider-settings")
                    .selected_text(self.provider.clone())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.provider,
                            "openrouter".to_string(),
                            "openrouter",
                        );
                        ui.selectable_value(&mut self.provider, "template".to_string(), "template");
                    });
                ui.end_row();
                ui.label(self.tr("gui.model"));
                ui.text_edit_singleline(&mut self.model);
                ui.end_row();
            });
        ui.add_space(8.0);
        if ui.button(self.tr("gui.save_settings")).clicked() {
            self.save_settings();
        }
        ui.separator();
        ui.label(format!("{}: {}", self.tr("cfg.path"), self.base.display()));
        ui.label(
            egui::RichText::new(self.tr("cfg.key_note"))
                .color(self.p().muted)
                .italics(),
        );
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme_applied != Some(self.dark_theme) {
            apply_theme(ctx, self.dark_theme);
            self.theme_applied = Some(self.dark_theme);
        }
        self.poll_channels();
        if self.scan_rx.is_some() || self.fix_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let p = self.p();

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(self.page_title()).strong().size(20.0));
                if let Some(d) = &self.detail {
                    let ctx_label = format!(
                        "{} · {}",
                        d.raw.hostname,
                        d.raw
                            .machine_model
                            .clone()
                            .unwrap_or_else(|| d.raw.os_name.clone())
                    );
                    ui.label(egui::RichText::new(ctx_label).color(p.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.scan_rx.is_some() {
                        ui.spinner();
                    }
                    if let Some(d) = &self.detail {
                        ui.label(
                            egui::RichText::new(format!("{}/100", d.health_score))
                                .strong()
                                .color(score_color(d.health_score)),
                        );
                    }
                });
            });
        });

        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.status.is_empty() {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {} · {}",
                            self.provider, self.model, self.locale
                        ))
                        .color(p.muted),
                    );
                } else {
                    ui.label(&self.status);
                }
            });
        });

        egui::SidePanel::left("nav")
            .resizable(false)
            .default_width(204.0)
            .frame(egui::Frame {
                fill: p.rail,
                ..Default::default()
            })
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("TechDiag")
                        .strong()
                        .size(21.0)
                        .color(p.accent),
                );
                ui.label(
                    egui::RichText::new(self.tr("app.tagline"))
                        .color(p.muted)
                        .size(12.0),
                );
                ui.add_space(14.0);
                let findings_count = self.detail.as_ref().map(|d| d.findings.len()).unwrap_or(0);
                for (page, key) in [
                    (Page::Dashboard, "gui.nav_dashboard"),
                    (Page::Findings, "gui.nav_findings"),
                    (Page::Fixes, "gui.nav_fixes"),
                    (Page::Tests, "gui.nav_tests"),
                    (Page::Guides, "gui.nav_guides"),
                    (Page::History, "gui.nav_history"),
                    (Page::Settings, "gui.nav_settings"),
                ] {
                    let mut label = self.tr(key);
                    if page == Page::Findings && findings_count > 0 {
                        label = format!("{label} ({findings_count})");
                    }
                    let resp = ui
                        .selectable_label(self.page == page, egui::RichText::new(label).size(15.0));
                    if resp.clicked() {
                        self.page = page;
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new(self.tr("gui.theme")).color(p.muted));
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(self.dark_theme, self.tr("gui.theme_dark"))
                        .clicked()
                    {
                        self.dark_theme = true;
                    }
                    if ui
                        .selectable_label(!self.dark_theme, self.tr("gui.theme_light"))
                        .clicked()
                    {
                        self.dark_theme = false;
                    }
                });
                ui.separator();
                if ui.button(self.tr("gui.open_reports")).clicked() {
                    open_folder(&self.base.join("reports"));
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .color(p.muted),
                    );
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.page {
                Page::Dashboard => self.render_dashboard(ui),
                Page::Findings => self.render_findings(ui),
                Page::Fixes => self.render_fixes(ui),
                Page::Tests => self.render_tests(ui),
                Page::Guides => self.render_guides(ui),
                Page::History => self.render_history(ui),
                Page::Settings => self.render_settings(ui),
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 560.0])
            .with_title("TechDiag"),
        ..Default::default()
    };
    eframe::run_native(
        "TechDiag",
        options,
        Box::new(|_cc| Ok(Box::new(GuiApp::new()))),
    )
}
