use eframe::egui;

pub const ACCENT_MAGENTA: egui::Color32 = egui::Color32::from_rgb(236, 72, 153);
pub const STATUS_CONNECTED: egui::Color32 = egui::Color32::from_rgb(16, 185, 129);
pub const STATUS_DISCONNECTED: egui::Color32 = egui::Color32::from_rgb(156, 163, 175);
pub const STATUS_WARNING: egui::Color32 = egui::Color32::from_rgb(217, 119, 6);
pub const STATUS_ERROR: egui::Color32 = egui::Color32::from_rgb(239, 68, 68);
pub const METRIC_CYAN: egui::Color32 = egui::Color32::from_rgb(34, 211, 238);
pub const DISCORD_BLURPLE: egui::Color32 = egui::Color32::from_rgb(88, 101, 242);

pub const BG_WINDOW: egui::Color32 = egui::Color32::from_rgb(13, 13, 17);
pub const BG_CARD: egui::Color32 = egui::Color32::from_rgb(21, 21, 27);
pub const BG_CARD_ELEVATED: egui::Color32 = egui::Color32::from_rgb(30, 33, 46);

pub const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(243, 244, 246);
pub const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(156, 163, 175);
pub const LOG_GRAY: egui::Color32 = egui::Color32::from_rgb(120, 120, 125);

#[inline]
pub fn border_subtle() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18)
}

pub fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_WINDOW;
    visuals.panel_fill = BG_WINDOW;
    visuals.extreme_bg_color = egui::Color32::from_rgb(10, 11, 14);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BG_CARD_ELEVATED;
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(40, 44, 60);
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);

    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(50, 55, 74);
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);

    ctx.set_visuals(visuals);
}
