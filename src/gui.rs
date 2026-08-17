//! egui GUI — tiny window with API keys, peer, flags, progress.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::config::Config;
use crate::export::ExportProgress;

/// GUI state.
pub struct App {
    // Inputs
    api_id: String,
    api_hash: String,
    username: String,
    output: String,
    since: String,
    since_id: String,
    limit: String,
    delay_ms: String,
    takeout: bool,
    jobs: usize,
    session: String,

    // Runtime
    running: bool,
    log: Arc<Mutex<Vec<String>>>,
    progress: Arc<Mutex<Option<ExportProgress>>>,
    total: Arc<Mutex<usize>>,
    error: Arc<Mutex<Option<String>>>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            api_id: std::env::var("TG_API_ID").unwrap_or_default(),
            api_hash: std::env::var("TG_API_HASH").unwrap_or_default(),
            username: std::env::var("TG_USERNAME")
                .unwrap_or_else(|_| "onlyvapebel".into())
                .trim_start_matches('@')
                .to_string(),
            output: "export".into(),
            since: String::new(),
            since_id: String::new(),
            limit: String::new(),
            delay_ms: "200".into(),
            takeout: false,
            jobs: 1,
            session: "tg-export.session".into(),
            running: false,
            log: Arc::new(Mutex::new(Vec::new())),
            progress: Arc::new(Mutex::new(None)),
            total: Arc::new(Mutex::new(0)),
            error: Arc::new(Mutex::new(None)),
        }
    }
}

impl App {
    fn build_config(&self) -> Result<Config, String> {
        let mut cfg = Config::default();
        cfg.api_id = self.api_id.trim().parse().map_err(|_| "invalid api_id")?;
        cfg.api_hash = self.api_hash.trim().to_string();
        cfg.username = self.username.trim().trim_start_matches('@').to_string();
        cfg.output = PathBuf::from(self.output.trim());
        if !self.since.trim().is_empty() {
            cfg.since_date = Some(
                Config::parse_date(self.since.trim()).map_err(|e| format!("since: {e}"))?,
            );
        }
        if !self.since_id.trim().is_empty() {
            cfg.since_id = Some(
                self.since_id
                    .trim()
                    .parse()
                    .map_err(|_| "invalid since_id")?,
            );
        }
        if !self.limit.trim().is_empty() {
            cfg.limit = Some(
                self.limit
                    .trim()
                    .parse()
                    .map_err(|_| "invalid limit")?,
            );
        }
        cfg.delay_ms = self
            .delay_ms
            .trim()
            .parse()
            .map_err(|_| "invalid delay_ms")?;
        cfg.takeout = self.takeout;
        cfg.jobs = self.jobs;
        cfg.session_file = PathBuf::from(self.session.trim());
        cfg.validate()?;
        Ok(cfg)
    }

    fn start_export(&mut self) {
        let cfg = match self.build_config() {
            Ok(c) => c,
            Err(e) => {
                *self.error.lock().unwrap() = Some(e);
                return;
            }
        };

        self.running = true;
        *self.error.lock().unwrap() = None;
        self.log.lock().unwrap().clear();
        *self.total.lock().unwrap() = 0;

        let log = Arc::clone(&self.log);
        let progress = Arc::clone(&self.progress);
        let total = Arc::clone(&self.total);
        let error = Arc::clone(&self.error);

        // Run export in background thread with its own runtime
        let log_clone = Arc::clone(&log);
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .unwrap();
            let exporter = crate::Exporter::new(cfg);
            let log_inner = Arc::clone(&log_clone);
            let res = rt.block_on(exporter.run(move |p| {
                *progress.lock().unwrap() = Some(p.clone());
                *total.lock().unwrap() = p.total;
                log_inner
                    .lock()
                    .unwrap()
                    .push(format!("{} msgs — id {} — {}", p.total, p.last_id, p.last_date));
            }));
            match res {
                Ok(r) => {
                    log_clone
                        .lock()
                        .unwrap()
                        .push(format!("Done! {} messages in {}", r.total, r.elapsed));
                }
                Err(e) => {
                    *error.lock().unwrap() = Some(format!("{e:?}"));
                    log_clone.lock().unwrap().push(format!("Error: {e:?}"));
                }
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll for completion
        let is_running = self.running;
        if is_running {
            // Check if thread finished (error or log has Done)
            let has_error = self.error.lock().unwrap().is_some();
            let log_done = self
                .log
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.starts_with("Done!") || l.starts_with("Error:"));
            if has_error || log_done {
                self.running = false;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("tg-export");
            ui.label("Telegram history exporter — respects rate limits, supports takeout & parallel fetch");
            ui.separator();

            egui::Grid::new("form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label("API ID");
                ui.text_edit_singleline(&mut self.api_id);
                ui.end_row();

                ui.label("API Hash");
                ui.text_edit_singleline(&mut self.api_hash);
                ui.end_row();

                ui.label("Username");
                ui.horizontal(|ui| {
                    ui.label("@");
                    ui.text_edit_singleline(&mut self.username);
                });
                ui.end_row();

                ui.label("Output dir");
                ui.text_edit_singleline(&mut self.output);
                ui.end_row();

                ui.label("Since (YYYY-MM-DD)");
                ui.text_edit_singleline(&mut self.since);
                ui.end_row();

                ui.label("Since ID");
                ui.text_edit_singleline(&mut self.since_id);
                ui.end_row();

                ui.label("Limit");
                ui.text_edit_singleline(&mut self.limit);
                ui.end_row();

                ui.label("Delay ms");
                ui.text_edit_singleline(&mut self.delay_ms);
                ui.end_row();

                ui.label("Session file");
                ui.text_edit_singleline(&mut self.session);
                ui.end_row();
            });

            ui.horizontal(|ui| {
                ui.checkbox(&mut self.takeout, "Takeout (higher limits)");
                ui.add(egui::Slider::new(&mut self.jobs, 1..=8).text("Jobs"));
            });

            ui.separator();

            let can_start = !self.running
                && !self.api_id.trim().is_empty()
                && !self.api_hash.trim().is_empty()
                && !self.username.trim().is_empty();

            ui.horizontal(|ui| {
                ui.add_enabled_ui(can_start, |ui| {
                    if ui.button("▶ Start export").clicked() {
                        self.start_export();
                    }
                });
                if self.running {
                    ui.spinner();
                    ui.label("Running…");
                }
                if ui.button("Open output").clicked() {
                    let path = PathBuf::from(self.output.trim());
                    if path.exists() {
                        let _ = open::that(&path);
                    }
                }
            });

            if let Some(err) = self.error.lock().unwrap().clone() {
                ui.colored_label(egui::Color32::RED, format!("Error: {err}"));
            }

            // Progress
            if let Some(p) = self.progress.lock().unwrap().clone() {
                ui.separator();
                ui.label(format!(
                    "Progress: {} msgs — last id {} — {} [job {}]",
                    p.total, p.last_id, p.last_date, p.job
                ));
                let total = *self.total.lock().unwrap();
                ui.add(egui::ProgressBar::new((total as f32 / 10000.0).min(1.0)).show_percentage());
            }

            // Log
            ui.separator();
            ui.label("Log:");
            egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                for line in self.log.lock().unwrap().iter().rev().take(100).rev() {
                    ui.label(line);
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.hyperlink_to("my.telegram.org", "https://my.telegram.org");
                ui.label("— get API ID / hash");
                ui.separator();
                ui.label("Session is cached — no re-login needed");
            });
        });
    }
}

/// Launch the GUI.
pub fn run() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 620.0])
            .with_min_inner_size([500.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "tg-export",
        opts,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}
