use crate::gui::theme::ACCENT_MAGENTA;
use eframe::egui;

pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = egui::vec2(42.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let animated = ui.ctx().animate_bool_responsive(response.id, *on);
    let background = if *on {
        ACCENT_MAGENTA
    } else {
        egui::Color32::from_rgb(55, 60, 78)
    };

    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(11), background);
    let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), animated);
    ui.painter()
        .circle_filled(egui::pos2(x, rect.center().y), 8.0, egui::Color32::WHITE);

    response
}
