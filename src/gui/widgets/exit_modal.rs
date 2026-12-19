use crate::gui::theme::{
    ACCENT_MAGENTA, BG_CARD, BG_CARD_ELEVATED, STATUS_ERROR, TEXT_MUTED, TEXT_PRIMARY,
    border_subtle,
};
use eframe::egui;

pub enum ExitModalAction {
    DisconnectAndExit,
    KeepTunnelAndExit,
    Cancel,
}

#[allow(deprecated)]
pub fn render(
    ctx: &egui::Context,
    busy: bool,
    error_text: Option<&str>,
) -> Option<ExitModalAction> {
    let mut action = None;

    // Mantém o fundo inerte enquanto a decisão de saída estiver pendente.
    let screen_rect = ctx.viewport_rect();
    egui::Area::new(egui::Id::new("exit_confirmation_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen_rect.min)
        .show(ctx, |ui| {
            let (backdrop, _) = ui.allocate_exact_size(screen_rect.size(), egui::Sense::click());
            ui.painter().rect_filled(
                backdrop,
                egui::CornerRadius::ZERO,
                egui::Color32::from_black_alpha(170),
            );
        });

    egui::Area::new(egui::Id::new("exit_confirmation_card"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(BG_CARD)
                .stroke(egui::Stroke::new(1.0, border_subtle()))
                .corner_radius(egui::CornerRadius::same(14))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 2,
                    color: egui::Color32::from_black_alpha(110),
                })
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(440.0);
                    ui.vertical_centered(|ui| {
                        ui.heading(
                            egui::RichText::new("O túnel ainda está ativo")
                                .size(21.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(12.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "O túnel do Discord continua conectado. Escolha se deseja desconectá-lo antes de sair.",
                                )
                                .size(14.0)
                                .color(TEXT_MUTED),
                            )
                            .wrap(),
                        );
                        if busy {
                            ui.add_space(12.0);
                            ui.colored_label(STATUS_ERROR, "Desconectando o túnel... aguarde.");
                        } else if let Some(error_text) = error_text {
                            ui.add_space(12.0);
                            ui.colored_label(STATUS_ERROR, error_text);
                        }
                        ui.add_space(22.0);

                        let button_width = ui.available_width();
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    egui::RichText::new("Desconectar e sair")
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                )
                                .fill(ACCENT_MAGENTA)
                                .corner_radius(egui::CornerRadius::same(8))
                                .min_size(egui::vec2(button_width, 38.0)),
                            )
                            .clicked()
                        {
                            action = Some(ExitModalAction::DisconnectAndExit);
                        }
                        ui.add_space(10.0);
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    egui::RichText::new("Sair mantendo túnel ativo")
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_CARD_ELEVATED)
                                .stroke(egui::Stroke::new(1.0, border_subtle()))
                                .corner_radius(egui::CornerRadius::same(8))
                                .min_size(egui::vec2(button_width, 38.0)),
                            )
                            .clicked()
                        {
                            action = Some(ExitModalAction::KeepTunnelAndExit);
                        }
                        ui.add_space(8.0);
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(egui::RichText::new("Cancelar").color(TEXT_MUTED))
                                    .fill(egui::Color32::TRANSPARENT)
                                    .stroke(egui::Stroke::NONE)
                                    .min_size(egui::vec2(button_width, 32.0)),
                            )
                            .clicked()
                        {
                            action = Some(ExitModalAction::Cancel);
                        }
                    });
                });
        });

    action
}
