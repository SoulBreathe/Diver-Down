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

use crate::gui::theme::{
    BG_CARD, BG_WINDOW, STATUS_CONNECTED, STATUS_ERROR, TEXT_MUTED, border_subtle,
};
use crate::gui::tray::{SystemTray, TrayAction, TrayHandle};
use crate::{platform, tunnel};
use eframe::egui;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct DiverDownApp {
    state: AppState,
    diagnostics_open: bool,
    #[cfg(target_os = "linux")]
    hidden_to_tray: Arc<AtomicBool>,
    window_hidden_to_tray: bool,
    exit_confirmation_open: bool,
}

impl DiverDownApp {
    fn new(
        app_dir: PathBuf,
        egui_ctx: &egui::Context,
        #[cfg(target_os = "linux")] hidden_to_tray: Arc<AtomicBool>,
    ) -> Self {
        Self {
            state: AppState::new(app_dir, egui_ctx),
            diagnostics_open: false,
            #[cfg(target_os = "linux")]
            hidden_to_tray,
            window_hidden_to_tray: false,
            exit_confirmation_open: false,
        }
    }

    fn request_exit(&mut self, ctx: &egui::Context) {
        if self.state.tunnel_running {
            self.exit_confirmation_open = true;
        } else {
            self.state.close_without_stopping(ctx);
        }
    }

    fn handle_window_and_tray(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.state.tray.as_ref().and_then(SystemTray::poll_action) {
            match action {
                TrayAction::Show => {
                    self.window_hidden_to_tray = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::Quit => {
                    if self.window_hidden_to_tray {
                        self.state.close_without_stopping(ctx);
                    } else {
                        self.request_exit(ctx);
                    }
                }
            }
        }

        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested && !self.state.exit_requested && self.state.tray.is_some() {
            #[cfg(target_os = "linux")]
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                if let Some(tray) = &self.state.tray {
                    tray.detach();
                }
                self.hidden_to_tray.store(true, Ordering::Release);
                platform::log_event(
                    "tray.window_closed_wayland",
                    "Wayland window closed; waiting for the tray action",
                );
                return;
            }

            self.window_hidden_to_tray = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            platform::log_event(
                "tray.window_hidden",
                "window close redirected to system tray",
            );
        }
    }

    fn render_exit_confirmation(&mut self, ctx: &egui::Context) {
        if !self.exit_confirmation_open {
            return;
        }

        let busy = self.state.installing;
        let mut disconnect_and_exit = false;
        let mut keep_tunnel = false;
        let mut cancel = false;
        egui::Window::new("Confirmar saída")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.heading("O túnel ainda está ativo");
                ui.add_space(8.0);
                ui.label(
                    "O túnel do Discord continua conectado. Escolha se deseja desconectá-lo antes de sair.",
                );
                if busy {
                    ui.add_space(8.0);
                    ui.label("Desconectando o túnel... aguarde.");
                } else if self.state.status_color == STATUS_ERROR {
                    ui.add_space(8.0);
                    ui.colored_label(STATUS_ERROR, &self.state.status_text);
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new("Desconectar e sair").fill(STATUS_CONNECTED),
                        )
                        .clicked()
                    {
                        disconnect_and_exit = true;
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Sair mantendo túnel ativo"))
                        .clicked()
                    {
                        keep_tunnel = true;
                    }
                    if ui.add_enabled(!busy, egui::Button::new("Cancelar")).clicked() {
                        cancel = true;
                    }
                });
            });

        if disconnect_and_exit {
            self.state.request_stop_and_exit();
        } else if keep_tunnel {
            self.exit_confirmation_open = false;
            self.state.close_without_stopping(ctx);
        } else if cancel {
            self.exit_confirmation_open = false;
        }
    }
}

impl eframe::App for DiverDownApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_window_and_tray(&ctx);
        self.state.poll(self.diagnostics_open);
        if self.state.take_stop_exit_request() {
            self.exit_confirmation_open = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.render_exit_confirmation(&ctx);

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
                            self.request_exit(&ctx);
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
    #[cfg(target_os = "linux")]
    let hidden_to_tray = Arc::new(AtomicBool::new(false));
    let tray_holder = Arc::new(Mutex::new(None::<TrayHandle>));
    #[cfg(target_os = "linux")]
    let hidden_for_app = Arc::clone(&hidden_to_tray);
    let holder_for_app = Arc::clone(&tray_holder);

    let result = eframe::run_native(
        "Diver Down",
        options,
        Box::new(move |cc| {
            theme::configure_theme(&cc.egui_ctx);
            #[cfg(target_os = "linux")]
            let app = DiverDownApp::new(app_dir, &cc.egui_ctx, hidden_for_app);
            #[cfg(not(target_os = "linux"))]
            let app = DiverDownApp::new(app_dir, &cc.egui_ctx);
            if let Some(tray) = &app.state.tray
                && let Ok(mut holder) = holder_for_app.lock()
            {
                holder.replace(tray.handle());
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Erro da GUI: {e}"));

    #[cfg(target_os = "linux")]
    if hidden_to_tray.load(Ordering::Acquire)
        && let Ok(mut holder) = tray_holder.lock()
        && let Some(tray) = holder.take()
    {
        wait_for_wayland_tray(tray);
    }

    result
}

#[cfg(target_os = "linux")]
fn wait_for_wayland_tray(tray: TrayHandle) {
    loop {
        if let Some(action) = tray.poll_action() {
            tray.shutdown_and_wait();
            match action {
                TrayAction::Show => match std::env::current_exe() {
                    Ok(exe) => {
                        if let Err(error) = std::process::Command::new(exe).spawn() {
                            platform::log_event(
                                "tray.reopen.failed",
                                format!("could not reopen GUI: {error}"),
                            );
                        }
                    }
                    Err(error) => {
                        platform::log_event(
                            "tray.reopen.failed",
                            format!("could not locate GUI executable: {error}"),
                        );
                    }
                },
                TrayAction::Quit => {
                    platform::log_event("tray.quit", "application exited from the tray");
                }
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(target_os = "windows")]
struct ElevationErrorApp {
    message: String,
    retrying: bool,
}

#[cfg(target_os = "windows")]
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

#[cfg(target_os = "windows")]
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
