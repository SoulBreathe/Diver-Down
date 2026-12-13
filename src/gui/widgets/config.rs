use crate::gui::state::AppState;
use crate::gui::theme::{
    ACCENT_MAGENTA, BG_CARD, STATUS_CONNECTED, STATUS_ERROR, TEXT_MUTED, TEXT_PRIMARY,
    border_subtle,
};
use crate::gui::widgets::toggle::toggle_switch;
use crate::{platform, profiles};
use eframe::egui;

pub fn render(state: &mut AppState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("CONFIGURAÇÃO")
                .size(11.5)
                .strong()
                .color(TEXT_MUTED),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new("WireGuard Split-App Engine")
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        });
    });

    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, border_subtle()))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Iniciar automaticamente no arranque/sessão")
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Ativa o encaminhamento do Discord assim que iniciar sessão no sistema.",
                        )
                        .size(12.0)
                        .color(TEXT_MUTED),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toggle_switch(ui, &mut state.autostart).changed() {
                        match platform::set_autostart(state.autostart, &state.app_dir) {
                            Ok(()) => {
                                state.status_text = if state.autostart {
                                    "Inicialização automática ativada".into()
                                } else {
                                    "Inicialização automática desativada".into()
                                };
                                state.status_color = STATUS_CONNECTED;
                            }
                            Err(error) => {
                                state.autostart = !state.autostart;
                                state.status_text =
                                    format!("Falha ao configurar autostart: {error}");
                                state.status_color = STATUS_ERROR;
                                platform::log_event("autostart.error", error.to_string());
                            }
                        }
                    }
                });
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Perfil de VPN salvo:").color(TEXT_MUTED));

                if !state.profiles.is_empty() {
                    let current = state
                        .active_profile
                        .clone()
                        .unwrap_or_else(|| state.profiles[0].clone());

                    egui::ComboBox::from_id_salt("vpn_profile_selector")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for name in state.profiles.clone() {
                                let active = state.active_profile.as_deref() == Some(name.as_str());
                                if ui.selectable_label(active, &name).clicked() && !active {
                                    state.status_text = format!("Mudando para '{name}'...");
                                    state.spawn_switch_profile(name);
                                }
                            }
                        });
                }

                if state.active_profile.is_some()
                    && ui.button("Remover").clicked()
                    && let Some(active) = state.active_profile.clone()
                {
                    match profiles::delete(&state.app_dir, &active) {
                        Ok(()) => {
                            state.status_text = format!("Perfil '{active}' removido");
                            state.status_color = STATUS_CONNECTED;
                            state.profiles = profiles::list(&state.app_dir);
                            state.active_profile = profiles::active(&state.app_dir);
                        }
                        Err(error) => {
                            state.status_text = format!("Falha ao remover perfil '{active}': {error}");
                            state.status_color = STATUS_ERROR;
                            platform::log_event("profile.delete.failed", error.to_string());
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button_label = if state.profiles.is_empty() && state.active_profile.is_none() {
                        "↥  Configurar"
                    } else {
                        "↥  Reconfigurar"
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(button_label)
                            .strong()
                            .color(egui::Color32::WHITE),
                    )
                    .fill(ACCENT_MAGENTA)
                    .corner_radius(egui::CornerRadius::same(8));

                    if ui.add_enabled(!state.installing, btn).clicked() {
                        state.start_file_selection();
                    }
                });
            });
        });
}
