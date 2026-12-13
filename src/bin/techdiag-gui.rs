//! TechDiag graphical console (egui). Optional binary:
//!   cargo build --release --features gui
//! The CLI/TUI remain the fallback for headless/SSH use; both share the
//! same library core (probe/detect/db/fixes/guides).
#![cfg(feature = "gui")]

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;
use techdiag::config;
use techdiag::db::{Db, RunSummary};
use techdiag::guide;
use techdiag::hwtest;
use techdiag::i18n;
use techdiag::model::{Finding, JobInfo, RunDetail};
use techdiag::scan::{perform_scan, ScanOutcome, ScanRequest};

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
    selected_guide: Option<Finding>,
    scan_rx: Option<Receiver<Result<ScanOutcome, String>>>,
    fix_rx: Option<Receiver<(String, bool, String)>>,
}

impl GuiApp {
    fn new() -> GuiApp {
        let base = config::base_dir(None);
        let cfg = config::load_or_create(&base, false);
        let (detail, history) = match Db::open(&base) {
            Ok(db) => {
                let h = db.history(20).unwrap_or_default();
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
            selected_guide: None,
            scan_rx: None,
            fix_rx: None,
        }
    }

    fn tr(&self, key: &str) -> String {
        i18n::tr(&self.locale, key, &[])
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
            self.history = db.history(20).unwrap_or_default();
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

    fn poll_channels(&mut self) {
        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(Ok(outcome)) => {
                    let id = outcome.detail.id;
                    self.detail = Some(outcome.detail);
                    self.status = i18n::tr(&self.locale, "ui.scanned", &[("id", &id.to_string())]);
                    self.scan_rx = None;
                    self.reload_history();
                }
                Ok(Err(e)) => {
                    self.status = e;
                    self.scan_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.scan_rx = None;
                }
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
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.fix_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_channels();
        if self.scan_rx.is_some() || self.fix_rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(self.tr("gui.title"));
                ui.separator();
                if ui.selectable_label(self.locale == "en", "EN").clicked() {
                    self.locale = "en".into();
                }
                if ui.selectable_label(self.locale == "fr", "FR").clicked() {
                    self.locale = "fr".into();
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Settings row.
                ui.horizontal(|ui| {
                    ui.label(self.tr("gui.provider"));
                    egui::ComboBox::from_id_salt("provider")
                        .selected_text(self.provider.clone())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.provider,
                                "openrouter".to_string(),
                                "openrouter",
                            );
                            ui.selectable_value(
                                &mut self.provider,
                                "template".to_string(),
                                "template",
                            );
                        });
                    ui.label(self.tr("gui.model"));
                    ui.text_edit_singleline(&mut self.model);
                    if ui.button(self.tr("gui.save_settings")).clicked() {
                        let mut cfg = config::load_or_create(&self.base, false);
                        cfg.app.language = self.locale.clone();
                        cfg.ai.provider = self.provider.clone();
                        cfg.ai.model = self.model.clone();
                        match config::save(&self.base, &cfg) {
                            Ok(()) => self.status = self.tr("gui.save_settings"),
                            Err(e) => self.status = e,
                        }
                    }
                });

                // Job details.
                ui.add_space(6.0);
                ui.heading(self.tr("gui.job_section"));
                egui::Grid::new("jobfields")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(self.tr("job.customer"));
                        ui.text_edit_singleline(&mut self.customer);
                        ui.end_row();
                        ui.label(self.tr("job.ticket"));
                        ui.text_edit_singleline(&mut self.ticket);
                        ui.end_row();
                        ui.label(self.tr("job.technician"));
                        ui.text_edit_singleline(&mut self.technician);
                        ui.end_row();
                        ui.label(self.tr("job.serial"));
                        ui.text_edit_singleline(&mut self.serial);
                        ui.end_row();
                        ui.label(self.tr("job.notes"));
                        ui.text_edit_singleline(&mut self.notes);
                        ui.end_row();
                    });

                // Scan actions.
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.scan_rx.is_none() && ui.button(self.tr("gui.scan")).clicked() {
                        self.start_scan();
                    }
                    if self.scan_rx.is_some() {
                        ui.spinner();
                        ui.label(self.tr("gui.running"));
                    }
                    if let Some(d) = &self.detail {
                        if ui.button(self.tr("gui.test_auto")).clicked() {
                            let tests = hwtest::auto_hw_tests(&d.raw);
                            if let Ok(db) = Db::open(&self.base) {
                                for (code, result, det) in &tests {
                                    let _ = db.record_hw_test(d.id, code, result, det);
                                }
                            }
                            self.status = format!("{}: {}", self.tr("gui.test_auto"), tests.len());
                        }
                    }
                });
                if !self.status.is_empty() {
                    ui.label(&self.status);
                }

                // Current run findings.
                let detail_snapshot = self.detail.clone();
                if let Some(d) = &detail_snapshot {
                    ui.add_space(8.0);
                    ui.heading(format!(
                        "{}: {}/100 — {} — {}",
                        self.tr("scan.health"),
                        d.health_score,
                        d.raw.hostname,
                        d.raw.os_name
                    ));
                    let findings = d.findings.clone();
                    for f in &findings {
                        let title = format!(
                            "[{}] {}",
                            i18n::tr(&self.locale, &f.severity.i18n_key(), &[]),
                            f.title(&self.locale)
                        );
                        egui::CollapsingHeader::new(title)
                            .id_salt(format!("finding-{}", f.code))
                            .show(ui, |ui| {
                                ui.label(f.description(&self.locale));
                                ui.label(f.action(&self.locale));
                                if ui.button(self.tr("gui.guide")).clicked() {
                                    self.selected_guide = Some(f.clone());
                                }
                            });
                    }

                    // Applicable fixes.
                    let applicable = techdiag::model::applicable_fixes(&findings);
                    if !applicable.is_empty() {
                        ui.add_space(6.0);
                        ui.heading(self.tr("fix.list_title"));
                        for def in applicable {
                            let label = format!(
                                "{} — {}",
                                def.code,
                                i18n::tr(&self.locale, &format!("fix.{}.name", def.code), &[])
                            );
                            if self.fix_rx.is_none() && ui.button(label).clicked() {
                                self.start_fix(def.code.to_string(), findings.clone());
                            }
                        }
                    }
                } else {
                    ui.label(self.tr("ui.no_data"));
                }

                // Repair guide panel.
                if let Some(f) = &self.selected_guide {
                    ui.add_space(8.0);
                    let g = guide::guide_for(f, &self.locale);
                    ui.heading(i18n::tr(
                        &self.locale,
                        "guide.for_finding",
                        &[("title", &g.title)],
                    ));
                    for step in &g.steps {
                        ui.label(format!("• {step}"));
                    }
                }

                // History.
                if !self.history.is_empty() {
                    ui.add_space(8.0);
                    ui.heading(self.tr("gui.history"));
                    let history = self.history.clone();
                    for run in &history {
                        let label = format!(
                            "#{} {} {} score={} findings={}",
                            run.id, run.ts, run.hostname, run.health_score, run.findings_count
                        );
                        if ui.button(label).clicked() {
                            if let Ok(db) = Db::open(&self.base) {
                                if let Ok(Some(d)) = db.load_run(run.id) {
                                    self.detail = Some(d);
                                }
                            }
                        }
                    }
                }
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1024.0, 720.0])
            .with_title("TechDiag"),
        ..Default::default()
    };
    eframe::run_native(
        "TechDiag",
        options,
        Box::new(|_cc| Ok(Box::new(GuiApp::new()))),
    )
}
