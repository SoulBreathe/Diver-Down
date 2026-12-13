use crate::gui::state::AppState;
use crate::gui::theme::{
    ACCENT_MAGENTA, DISCORD_BLURPLE, STATUS_CONNECTED, STATUS_ERROR, TEXT_MUTED,
};
use crate::platform;
use eframe::egui;

pub fn render(state: &mut AppState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.add(egui::Image::new((
            state.app_icon.id(),
            egui::vec2(38.0, 38.0),
        )));
        ui.add_space(8.0);

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Diver Down")
                        .size(24.0)
                        .strong()
                        .color(ACCENT_MAGENTA),
                );
                ui.label(
                    egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });
            ui.label(
                egui::RichText::new("Roteamento seguro somente para o Discord")
                    .size(13.0)
                    .color(TEXT_MUTED),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            let arrow_btn = egui::Button::new(
                egui::RichText::new("▾")
                    .size(13.0)
                    .strong()
                    .color(egui::Color32::WHITE),
            )
            .fill(DISCORD_BLURPLE)
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(40)))
            .min_size(egui::vec2(28.0, 32.0))
            .corner_radius(egui::CornerRadius {
                nw: 0,
                sw: 0,
                ne: 8,
                se: 8,
            });

            let arrow_response = ui.add_enabled(!state.installing, arrow_btn);
            egui::Popup::menu(&arrow_response)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
                .show(|ui| {
                    ui.set_min_width(120.0);
                    if ui
                        .selectable_label(
                            state.selected_client == platform::Client::Discord,
                            "Discord",
                        )
                        .clicked()
                    {
                        state.selected_client = platform::Client::Discord;
                    }
                    if ui
                        .selectable_label(
                            state.selected_client == platform::Client::Equibop,
                            "Equibop",
                        )
                        .clicked()
                    {
                        state.selected_client = platform::Client::Equibop;
                    }
                });

            let button_label = match state.selected_client {
                platform::Client::Discord => "◉  Abrir Discord",
                platform::Client::Equibop => "◉  Abrir Equibop",
            };

            let main_btn = egui::Button::new(
                egui::RichText::new(button_label)
                    .strong()
                    .color(egui::Color32::WHITE),
            )
            .fill(DISCORD_BLURPLE)
            .stroke(egui::Stroke::NONE)
            .min_size(egui::vec2(124.0, 32.0))
            .corner_radius(egui::CornerRadius {
                nw: 8,
                sw: 8,
                ne: 0,
                se: 0,
            });

            if ui
                .add_enabled(state.open_enabled && !state.installing, main_btn)
                .clicked()
            {
                let name = button_label.trim_start_matches("◉  ");
                if platform::launch_client(state.selected_client) {
                    state.status_text = format!("{name} iniciado");
                    state.status_color = STATUS_CONNECTED;
                } else {
                    state.status_text = format!("Não foi possível abrir {name}");
                    state.status_color = STATUS_ERROR;
                }
            }
        });
    });
}
