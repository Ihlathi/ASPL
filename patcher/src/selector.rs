use std::{
    io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread::{self, JoinHandle},
    time::Duration,
};

use aspl_patcher::{DiscoveredInstall, patch};
use eframe::egui::{self, CentralPanel, Panel, ViewportCommand};

use crate::flow::{self, APP_TITLE, PatchReport};

pub(crate) fn run(installs: &[DiscoveredInstall], needs_restart: bool) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 360.0])
            .with_min_inner_size([380.0, 240.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |_| {
            let choices = installs
                .iter()
                .map(|install| InstallChoice {
                    install: install.clone(),
                    selected: true,
                })
                .collect();
            Ok(Box::new(Selector {
                state: State::Selecting(choices),
                needs_restart,
            }))
        }),
    )
}

struct InstallChoice {
    install: DiscoveredInstall,
    selected: bool,
}

enum State {
    Selecting(Vec<InstallChoice>),
    Patching(Batch),
    Finished {
        reports: Vec<PatchReport>,
        interruption: Option<String>,
    },
}

struct Selector {
    state: State,
    needs_restart: bool,
}

struct Batch {
    worker: Option<JoinHandle<()>>,
    receiver: Receiver<PatchReport>,
    reports: Vec<PatchReport>,
    total: usize,
}

impl Batch {
    fn start(paths: Vec<PathBuf>, ctx: egui::Context) -> io::Result<Self> {
        let total = paths.len();
        let (sender, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("aspl-patcher".into())
            .spawn(move || {
                for path in paths {
                    let report = PatchReport::new(&path, patch(&path));
                    if sender.send(report).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })?;
        Ok(Self {
            worker: Some(worker),
            receiver,
            reports: Vec::with_capacity(total),
            total,
        })
    }
}

impl eframe::App for Selector {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let State::Patching(batch) = &mut self.state
            && let Some(worker) = batch.worker.take()
        {
            let _ = worker.join();
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let State::Patching(batch) = &mut self.state else {
            return;
        };
        if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let interruption = loop {
            if batch.reports.len() == batch.total {
                break None;
            }
            match batch.receiver.try_recv() {
                Ok(report) => batch.reports.push(report),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(250));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    let remaining = batch.total - batch.reports.len();
                    break Some(format!(
                        "Patching was interrupted. No result was recorded for {remaining} of the selected installations."
                    ));
                }
            }
        };
        self.state = State::Finished {
            reports: std::mem::take(&mut batch.reports),
            interruption,
        };
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        match &mut self.state {
            State::Selecting(choices) => {
                if let Some(paths) = show_choices(ui, choices) {
                    ui.ctx().request_repaint();
                    self.state = match Batch::start(paths, ui.ctx().clone()) {
                        Ok(batch) => State::Patching(batch),
                        Err(error) => State::Finished {
                            reports: Vec::new(),
                            interruption: Some(format!("Could not start patching. {error}")),
                        },
                    };
                }
            }
            State::Patching(batch) => {
                CentralPanel::default().show_inside(ui, |ui| {
                    ui.heading("Patching AdvantageScope");
                    ui.add(
                        egui::ProgressBar::new(batch.reports.len() as f32 / batch.total as f32)
                            .text(format!(
                                "{} of {} complete",
                                batch.reports.len(),
                                batch.total
                            )),
                    );
                });
            }
            State::Finished {
                reports,
                interruption,
            } => show_results(ui, reports, self.needs_restart, interruption.as_deref()),
        }
    }
}

fn show_choices(ui: &mut egui::Ui, choices: &mut [InstallChoice]) -> Option<Vec<PathBuf>> {
    let mut patch_selected = false;
    Panel::bottom("actions").show_inside(ui, |ui| {
        ui.horizontal(|ui| {
            let any_selected = choices.iter().any(|choice| choice.selected);
            patch_selected = ui
                .add_enabled(any_selected, egui::Button::new("Patch Selected"))
                .clicked();
            if ui.button("Cancel").clicked() {
                patch_selected = false;
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        });
    });

    CentralPanel::default().show_inside(ui, |ui| {
        ui.heading("Select AdvantageScope installations");
        egui::ScrollArea::vertical().show(ui, |ui| {
            for choice in choices.iter_mut() {
                ui.push_id(&choice.install.path, |ui| {
                    ui.checkbox(
                        &mut choice.selected,
                        choice.install.path.display().to_string(),
                    );
                    ui.indent("status", |ui| {
                        ui.weak(flow::install_status(&choice.install));
                    });
                });
                ui.add_space(4.0);
            }
        });
    });

    if !patch_selected || ui.input(|input| input.viewport().close_requested()) {
        return None;
    }
    let paths: Vec<_> = choices
        .iter()
        .filter(|choice| choice.selected)
        .map(|choice| choice.install.path.clone())
        .collect();
    (!paths.is_empty()).then_some(paths)
}

fn show_results(
    ui: &mut egui::Ui,
    reports: &[PatchReport],
    needs_restart: bool,
    interruption: Option<&str>,
) {
    let summary = flow::batch_summary(reports, needs_restart);
    Panel::bottom("actions").show_inside(ui, |ui| {
        if ui.button("Close").clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    });
    CentralPanel::default().show_inside(ui, |ui| {
        ui.heading("Patch results");
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(message) = interruption {
                ui.label(message);
            }
            if !summary.succeeded.is_empty() {
                ui.strong(format!("Succeeded ({})", summary.succeeded.len()));
                for report in summary.succeeded {
                    ui.label(&report.path);
                    if let Ok(Some(warning)) = &report.result {
                        ui.label(warning);
                    }
                    ui.add_space(4.0);
                }
            }
            if !summary.failed.is_empty() {
                ui.strong(format!("Failed ({})", summary.failed.len()));
                for report in summary.failed {
                    ui.label(&report.path);
                    if let Err(details) = &report.result {
                        ui.label(details);
                    }
                    ui.add_space(4.0);
                }
            }
            if let Some(url) = summary.issue_url {
                ui.hyperlink_to("Report an issue on GitHub", url);
            }
            if let Some(reminder) = summary.restart {
                ui.label(reminder);
            }
        });
    });
}
