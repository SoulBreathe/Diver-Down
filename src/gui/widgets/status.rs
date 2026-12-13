use crate::gui::state::AppState;
use crate::gui::telemetry::TelemetryData;
use crate::gui::theme::{
    ACCENT_MAGENTA, BG_CARD, METRIC_CYAN, STATUS_CONNECTED, STATUS_DISCONNECTED, STATUS_ERROR,
    STATUS_WARNING, TEXT_MUTED, TEXT_PRIMARY, border_subtle,
};
use crate::{singbox, tunnel};
use eframe::egui;

pub fn render_main_card(state: &mut AppState, telemetry: &TelemetryData, ui: &mut egui::Ui) {
    let connected = telemetry.tunnel_running;
    let status_color = if connected {
        STATUS_CONNECTED
    } else {
        STATUS_DISCONNECTED
    };

    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, status_color.linear_multiply(0.35)))
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(22))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("STATUS DO TÚNEL")
                        .size(11.0)
                        .strong()
                        .color(TEXT_MUTED),
                );
                ui.add_space(14.0);

                let (rect, response) =
                    ui.allocate_exact_size(egui::Vec2::splat(84.0), egui::Sense::click());

                if response.clicked() && !state.installing {
                    if connected {
                        tunnel::stop_tunnel(&state.app_dir);
                        state.connected_since = None;
                        state.status_text = "Túnel desligado".into();
                        state.status_color = STATUS_WARNING;
                        state.open_enabled = singbox::config_path(&state.app_dir).is_file();
                    } else if singbox::config_path(&state.app_dir).is_file() {
                        state.status_text = "Iniciando o túnel...".into();
                        state.status_color = STATUS_WARNING;
                        state.spawn_start_only();
                    }
                }

                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }

                draw_power_button(ui, rect, connected, status_color);

                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(if connected {
                        "Conectado"
                    } else {
                        "Desconectado"
                    })
                    .size(24.0)
                    .strong()
                    .color(status_color),
                );
                ui.label(
                    egui::RichText::new(if connected {
                        "Túnel em execução • clique para desligar"
                    } else {
                        "Túnel inativo • clique para iniciar"
                    })
                    .size(12.5)
                    .color(TEXT_MUTED),
                );

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(10.0);

                ui.columns(3, |cols| {
                    cols[0].vertical_centered(|ui| {
                        ui.label(egui::RichText::new("DURAÇÃO").size(10.5).color(TEXT_MUTED));
                        ui.label(
                            egui::RichText::new(state.formatted_uptime())
                                .size(14.0)
                                .strong()
                                .monospace(),
                        );
                    });
                    cols[1].vertical_centered(|ui| {
                        ui.label(egui::RichText::new("DOWNLOAD").size(10.5).color(TEXT_MUTED));
                        ui.label(
                            egui::RichText::new(AppState::formatted_rate(telemetry.download_rate))
                                .size(14.0)
                                .strong()
                                .monospace()
                                .color(METRIC_CYAN),
                        );
                    });
                    cols[2].vertical_centered(|ui| {
                        ui.label(egui::RichText::new("UPLOAD").size(10.5).color(TEXT_MUTED));
                        ui.label(
                            egui::RichText::new(AppState::formatted_rate(telemetry.upload_rate))
                                .size(14.0)
                                .strong()
                                .monospace()
                                .color(ACCENT_MAGENTA),
                        );
                    });
                });
            });
        });
}

pub fn render_telemetry_strip(telemetry: &TelemetryData, ui: &mut egui::Ui) {
    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, border_subtle()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.columns(3, |columns| {
                columns[0].vertical_centered(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new("ALVO").size(10.5).color(TEXT_MUTED));
                    let (text, color) = if telemetry.target_pids.is_empty() {
                        ("Aguardando processo...".to_string(), TEXT_MUTED)
                    } else if telemetry.target_pids.len() == 1 {
                        (
                            format!("Discord · PID {}", telemetry.target_pids[0]),
                            TEXT_PRIMARY,
                        )
                    } else {
                        (
                            format!(
                                "Discord · PID {} (+{})",
                                telemetry.target_pids[0],
                                telemetry.target_pids.len() - 1
                            ),
                            TEXT_PRIMARY,
                        )
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).size(12.0).color(color))
                            .truncate(),
                    );
                });

                columns[1].vertical_centered(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new("ENDPOINT").size(10.5).color(TEXT_MUTED));
                    let ep = if telemetry.endpoint.is_empty() {
                        "—"
                    } else {
                        telemetry.endpoint.as_str()
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(ep)
                                .size(12.0)
                                .monospace()
                                .color(TEXT_PRIMARY),
                        )
                        .truncate(),
                    );
                });

                columns[2].vertical_centered(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new("LATÊNCIA").size(10.5).color(TEXT_MUTED));
                    let (lat_text, lat_color) = match telemetry.latency_ms {
                        Some(ms) if ms > 150 => (format!("{ms} ms"), STATUS_ERROR),
                        Some(ms) if ms >= 80 => (format!("{ms} ms"), STATUS_WARNING),
                        Some(ms) => (format!("{ms} ms"), METRIC_CYAN),
                        None => ("—".to_string(), TEXT_MUTED),
                    };
                    ui.label(
                        egui::RichText::new(lat_text)
                            .size(13.5)
                            .strong()
                            .monospace()
                            .color(lat_color),
                    );
                });
            });
        });
}

fn draw_power_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    connected: bool,
    status_color: egui::Color32,
) {
    let center = rect.center();
    let painter = ui.painter();

    if connected {
        let pulse = (ui.ctx().input(|i| i.time) as f32 * 2.5).sin() * 0.5 + 0.5;
        let glow_color =
            egui::Color32::from_rgba_unmultiplied(236, 72, 153, 50).linear_multiply(1.0 - pulse);
        painter.circle_stroke(
            center,
            46.0 + pulse * 5.0,
            egui::Stroke::new(2.0, glow_color),
        );
    }

    painter.circle_filled(center, 42.0, status_color.linear_multiply(0.15));
    painter.circle_stroke(center, 42.0, egui::Stroke::new(2.0, status_color));

    let icon_r = 15.0;
    let points: Vec<egui::Pos2> = (0..=28)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2
                + 0.55
                + i as f32 / 28.0 * (std::f32::consts::TAU - 1.10);
            center + egui::Vec2::new(angle.cos() * icon_r, angle.sin() * icon_r)
        })
        .collect();

    painter.add(egui::Shape::line(
        points,
        egui::Stroke::new(2.8, status_color),
    ));
    painter.line_segment(
        [center + egui::Vec2::new(0.0, -icon_r - 3.0), center],
        egui::Stroke::new(2.8, status_color),
    );
}
