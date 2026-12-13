//! Interface gráfica modular do Diver Down (Windows e Linux).

mod diagnostics;
mod state;
mod telemetry;
mod theme;
mod tray;
mod widgets;
mod workers;

use crate::gui::diagnostics::{export_diagnostic_file, log_layout_job};
use crate::gui::state::AppState;
#[cfg(not(target_os = "windows"))]
use crate::gui::theme::STATUS_WARNING;
use crate::gui::theme::{
    BG_CARD, BG_WINDOW, STATUS_CONNECTED, STATUS_ERROR, TEXT_MUTED, border_subtle,
};
use crate::gui::tray::{SystemTray, TrayAction};
use crate::{platform, tunnel};
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

struct DiverDownApp {
    state: AppState,
    diagnostics_open: bool,
}

impl DiverDownApp {
    fn new(app_dir: PathBuf, egui_ctx: &egui::Context) -> Self {
        Self {
            state: AppState::new(app_dir, egui_ctx),
            diagnostics_open: false,
        }
    }

    fn handle_window_and_tray(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.state.tray.as_ref().and_then(SystemTray::poll_action) {
            match action {
                TrayAction::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::Quit => {
                    self.state.shutdown_and_exit(ctx);
                }
            }
        }

        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested && !self.state.exit_requested && self.state.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            platform::log_event(
                "tray.window_hidden",
                "window close redirected to system tray",
            );
        }
    }
}

impl eframe::App for DiverDownApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_window_and_tray(&ctx);
        self.state.poll(self.diagnostics_open);

        let telemetry = self.state.telemetry_snapshot();

        // Repaint adaptativo: 250ms ativo, 1000ms em repouso
        let repaint_interval = if telemetry.tunnel_running || self.state.installing {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(1)
        };
        ctx.request_repaint_after(repaint_interval);

        // 1. Painel inferior SEMPRE antes do CentralPanel no egui
        egui::Panel::bottom("diver_footer")
            .frame(
                egui::Frame::NONE
                    .fill(BG_WINDOW)
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Habilidade do Stand: esconder coisas dentro de outras coisas",
                        )
                        .size(11.0)
                        .color(egui::Color32::from_white_alpha(90)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Sair").size(12.5))
                                    .min_size(egui::vec2(68.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.state.shutdown_and_exit(&ctx);
                        }
                    });
                });
            });

        // 2. Painel central com scroll caso os diagnósticos sejam expandidos
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(BG_WINDOW)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    widgets::header::render(&mut self.state, ui);
                    ui.add_space(20.0);

                    widgets::status::render_main_card(&mut self.state, &telemetry, ui);
                    ui.add_space(12.0);

                    widgets::status::render_telemetry_strip(&telemetry, ui);
                    ui.add_space(18.0);

                    widgets::config::render(&mut self.state, ui);
                    ui.add_space(16.0);

                    self.render_diagnostics_section(ui, telemetry.tunnel_running);
                });
            });
    }
}

impl DiverDownApp {
    fn render_diagnostics_section(&mut self, ui: &mut egui::Ui, tunnel_running: bool) {
        let log_status = if tunnel_running {
            "Ativo"
        } else {
            "Túnel desligado"
        };
        let log_color = if tunnel_running {
            STATUS_CONNECTED
        } else {
            TEXT_MUTED
        };

        let header = egui::CollapsingHeader::new(
            egui::RichText::new("DIAGNÓSTICOS E REGISTOS")
                .size(11.5)
                .strong()
                .color(TEXT_MUTED),
        )
        .default_open(false)
        .show(ui, |ui| {
            ui.add_space(6.0);
            let text = format!(
                "=== status atual ===\n{}\n\n{}",
                self.state.status_text, self.state.diagnostic_text
            );
            let lines: Vec<&str> = text.lines().collect();

            egui::Frame::NONE
                .fill(BG_CARD)
                .stroke(egui::Stroke::new(1.0, border_subtle()))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::both()
                        .id_salt("diagnostics_log_scroll")
                        .min_scrolled_height(190.0)
                        .max_height(190.0)
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &lines {
                                ui.add(egui::Label::new(log_layout_job(line)).extend());
                            }
                        });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.small_button("Copiar registro").clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        if ui.small_button("Exportar diagnóstico").clicked() {
                            match export_diagnostic_file(&self.state.app_dir, &text) {
                                Ok(path) => {
                                    self.state.status_text =
                                        format!("Diagnóstico salvo em {}", path.display());
                                    self.state.status_color = STATUS_CONNECTED;
                                }
                                Err(e) => {
                                    self.state.status_text = format!("Erro ao exportar: {e}");
                                    self.state.status_color = STATUS_ERROR;
                                }
                            }
                        }
                    });
                });
        });

        self.diagnostics_open = header.openness > 0.0;

        // Pílula de status alinhada à direita na mesma altura do cabeçalho recolhível
        let header_rect = header.header_response.rect;
        ui.painter().text(
            egui::pos2(ui.max_rect().right() - 4.0, header_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            log_status,
            egui::FontId::proportional(11.0),
            log_color,
        );
    }
}

pub fn run() -> anyhow::Result<()> {
    let app_dir = platform::app_dir();
    platform::log_event("gui.start", format!("app_dir={}", app_dir.display()));
    std::fs::create_dir_all(&app_dir)?;

    tunnel::spawn_health_monitor(app_dir.clone());

    let app_icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/linux/diver-down.png"))
            .map_err(|e| anyhow::anyhow!("ícone da janela inválido: {e}"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([680.0, 760.0])
            .with_min_inner_size([600.0, 680.0])
            .with_icon(app_icon),
        ..Default::default()
    };

    eframe::run_native(
        "Diver Down",
        options,
        Box::new(move |cc| {
            theme::configure_theme(&cc.egui_ctx);
            Ok(Box::new(DiverDownApp::new(app_dir, &cc.egui_ctx)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Erro da GUI: {e}"))
}

struct ElevationErrorApp {
    message: String,
    retrying: bool,
}

impl eframe::App for ElevationErrorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading(
                egui::RichText::new("Não foi possível iniciar o Diver Down com elevação")
                    .color(STATUS_ERROR)
                    .strong(),
            );
            ui.add_space(10.0);
            ui.label(&self.message);

            #[cfg(not(target_os = "windows"))]
            {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.colored_label(
                    STATUS_WARNING,
                    "O pkexec foi tentado diretamente; se não houver agente Polkit, use sudo no terminal.",
                );
                if let Some(hint) = platform::polkit_install_hint() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Instale um agente Polkit com:");
                        ui.code(hint);
                        if ui.small_button("Copiar").clicked() {
                            ui.ctx().copy_text(hint.to_string());
                        }
                    });
                }
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("Copiar mensagem de erro").clicked() {
                    ui.ctx().copy_text(self.message.clone());
                }
                if !self.retrying && ui.button("Tentar novamente").clicked() {
                    self.retrying = true;
                    match platform::relaunch_elevated() {
                        Ok(()) => std::process::exit(0),
                        Err(e) => self.message = e.to_string(),
                    }
                    self.retrying = false;
                }
            });
        });
    }
}

pub fn run_elevation_error(message: String) -> anyhow::Result<()> {
    let app_icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/linux/diver-down.png"))
            .map_err(|e| anyhow::anyhow!("ícone da janela inválido: {e}"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 320.0])
            .with_icon(app_icon),
        ..Default::default()
    };
    eframe::run_native(
        "Diver Down - Falha na elevação",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(ElevationErrorApp {
                message,
                retrying: false,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Erro da GUI: {e}"))
}
