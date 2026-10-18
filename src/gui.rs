//! The window itself: status dot, info box, autostart checkbox,
//! Install/Reconfigure button, Open Discord button, all on egui, which
//! renders identically on Windows and Linux instead of needing a separate
//! GUI toolkit per platform.

use crate::{config, platform, profiles, singbox, tunnel};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

const BRAND_PINK: egui::Color32 = egui::Color32::from_rgb(246, 87, 169);
const LOG_GREEN: egui::Color32 = egui::Color32::from_rgb(43, 168, 110);
const LOG_YELLOW: egui::Color32 = egui::Color32::from_rgb(200, 140, 20);
const LOG_RED: egui::Color32 = egui::Color32::from_rgb(210, 60, 60);
const LOG_GRAY: egui::Color32 = egui::Color32::from_rgb(120, 120, 125);

enum Msg {
    Progress(String),
    Done {
        ok: bool,
        status: String,
        color_is_green: bool,
    },
}

struct App {
    app_dir: PathBuf,
    status_text: String,
    status_color: egui::Color32,
    autostart: bool,
    installing: bool,
    open_enabled: bool,
    install_label: String,
    rx: Option<Receiver<Msg>>,
    profiles: Vec<String>,
    active_profile: Option<String>,
    offer_discord_restart: bool,
    show_diagnostics: bool,
    current_interface: Option<String>,
    last_diag_refresh: Instant,
}

impl App {
    fn new(app_dir: PathBuf) -> Self {
        let installed =
            singbox::config_path(&app_dir).is_file() && singbox::singbox_path(&app_dir).is_file();
        let running = singbox::is_tunnel_running();

        let (status_text, status_color) = if installed {
            if running {
                ("Tunnel running".to_string(), LOG_GREEN)
            } else {
                ("Tunnel installed, not running".to_string(), LOG_YELLOW)
            }
        } else {
            ("Tunnel not installed yet".to_string(), LOG_GRAY)
        };

        let mut app = Self {
            app_dir: app_dir.clone(),
            status_text,
            status_color,
            autostart: true,
            installing: false,
            open_enabled: installed,
            install_label: if installed {
                "Reconfigure (select a different .conf)".to_string()
            } else {
                "Select VPN config file & Install".to_string()
            },
            rx: None,
            profiles: profiles::list(&app_dir),
            active_profile: profiles::active(&app_dir),
            offer_discord_restart: false,
            show_diagnostics: false,
            current_interface: platform::default_interface(),
            last_diag_refresh: Instant::now(),
        };

        // Mirrors the original's `$form.Add_Shown`: if a config was already
        // imported but the tunnel isn't running, starting it is all that's
        // left -- no need to make the person re-pick the same .conf.
        if installed && !running {
            app.status_text = "Starting tunnel...".to_string();
            app.status_color = LOG_YELLOW;
            app.spawn_start_only();
        }

        app
    }

    fn spawn_start_only(&mut self) {
        let app_dir = self.app_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || run_start_only(app_dir, tx));
    }

    fn spawn_install(&mut self, conf_path: PathBuf, autostart: bool) {
        let app_dir = self.app_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || run_install(app_dir, conf_path, autostart, tx));
    }

    fn spawn_switch_profile(&mut self, name: String) {
        let app_dir = self.app_dir.clone();
        let autostart = self.autostart;
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || run_switch_profile(app_dir, name, autostart, tx));
    }

    fn poll(&mut self) {
        let mut finished = None;
        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Progress(text) => {
                        self.status_text = text;
                        self.status_color = LOG_GRAY;
                    }
                    Msg::Done {
                        ok,
                        status,
                        color_is_green,
                    } => {
                        self.status_text = status;
                        self.status_color = if color_is_green { LOG_GREEN } else { LOG_RED };
                        self.open_enabled = ok;
                        self.installing = false;
                        self.install_label = "Reconfigure (select a different .conf)".to_string();
                        self.profiles = profiles::list(&self.app_dir);
                        self.active_profile = profiles::active(&self.app_dir);
                        // Discord's already-open connections were dialed
                        // before the tunnel existed, so they won't move
                        // onto it on their own -- offer to bounce it.
                        self.offer_discord_restart = ok && platform::discord_running();
                        finished = Some(());
                    }
                }
            }
        }
        if finished.is_some() {
            self.rx = None;
        }

        if self.last_diag_refresh.elapsed() > std::time::Duration::from_secs(5) {
            self.current_interface = platform::default_interface();
            self.last_diag_refresh = Instant::now();
        }
    }
}

fn run_start_only(app_dir: PathBuf, tx: Sender<Msg>) {
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };
    match tunnel::start_tunnel(&app_dir, send_progress) {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Tunnel running".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel broke connectivity - rolled back".into(),
                color_is_green: false,
            });
        }
        _ => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel failed to start".into(),
                color_is_green: false,
            });
        }
    }
}

fn run_install(app_dir: PathBuf, conf_path: PathBuf, autostart: bool, tx: Sender<Msg>) {
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = singbox::ensure_singbox(&app_dir, send_progress) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("sing-box setup failed: {e}"),
            color_is_green: false,
        });
        return;
    }
    if let Err(e) = singbox::ensure_wintun(&app_dir, send_progress) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("wintun setup failed: {e}"),
            color_is_green: false,
        });
        return;
    }

    send_progress("Reading your VPN config...");
    let content = match std::fs::read_to_string(&conf_path) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Could not read .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };
    let conf = match config::WireGuardConf::parse(&content) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Could not parse .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    // Save a copy under the saved-profiles dir so switching back to this
    // provider/server later doesn't require re-picking the .conf file.
    let profile_name = profiles::unique_name_for(&app_dir, &conf_path);
    let _ = profiles::save(&app_dir, &profile_name, &content);

    let iface = platform::default_interface();
    let json_cfg = match config::build_singbox_config(&conf, iface.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Could not build config: {e}"),
                color_is_green: false,
            });
            return;
        }
    };
    if let Err(e) = std::fs::write(
        singbox::config_path(&app_dir),
        serde_json::to_string_pretty(&json_cfg).unwrap(),
    ) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Could not write config.json: {e}"),
            color_is_green: false,
        });
        return;
    }
    send_progress("Config file created.");

    let outcome = tunnel::restart_tunnel(&app_dir, send_progress);
    let tunnel_ok = matches!(
        outcome,
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning)
    );

    // Autostart is only registered once the tunnel has proven it keeps the
    // machine online -- otherwise a bad config would come back at every
    // boot, with no working connection left to fix it from.
    if autostart && tunnel_ok {
        let _ = platform::set_autostart(true, &app_dir);
    } else {
        let _ = platform::set_autostart(false, &app_dir);
    }

    match outcome {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Tunnel running".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel broke connectivity - rolled back".into(),
                color_is_green: false,
            });
        }
        _ => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel failed to start".into(),
                color_is_green: false,
            });
        }
    }
}

/// Switches to a previously saved VPN profile without touching disk beyond
/// rebuilding config.json -- the `.conf` is already on disk under
/// `profiles/`, so this is the "trade servers" flow instead of the "import
/// a new provider" one.
fn run_switch_profile(app_dir: PathBuf, name: String, autostart: bool, tx: Sender<Msg>) {
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = profiles::set_active(&app_dir, &name) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Could not switch profile: {e}"),
            color_is_green: false,
        });
        return;
    }

    let content = match profiles::read(&app_dir, &name) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("{e}"),
                color_is_green: false,
            });
            return;
        }
    };
    let conf = match config::WireGuardConf::parse(&content) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Saved profile '{name}' no longer parses: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    let iface = platform::default_interface();
    let json_cfg = match config::build_singbox_config(&conf, iface.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Could not build config: {e}"),
                color_is_green: false,
            });
            return;
        }
    };
    if let Err(e) = std::fs::write(
        singbox::config_path(&app_dir),
        serde_json::to_string_pretty(&json_cfg).unwrap(),
    ) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Could not write config.json: {e}"),
            color_is_green: false,
        });
        return;
    }

    let outcome = tunnel::restart_tunnel(&app_dir, send_progress);
    let tunnel_ok = matches!(
        outcome,
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning)
    );
    if autostart && tunnel_ok {
        let _ = platform::set_autostart(true, &app_dir);
    }

    match outcome {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: format!("Switched to '{name}' - tunnel running"),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel broke connectivity - rolled back".into(),
                color_is_green: false,
            });
        }
        _ => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "Tunnel failed to start".into(),
                color_is_green: false,
            });
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if self.installing {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(150));
        } else if self.show_diagnostics {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(2));
        }

        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.heading(egui::RichText::new("Diver Down").color(BRAND_PINK).strong());
            });
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Encrypted routing for Discord only").weak());
            });
            ui.add_space(8.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("\u{25CF}").color(self.status_color));
                ui.label(&self.status_text);
            });

            ui.add_space(10.0);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    "You can close this window - the tunnel keeps running in the background.\n\n\
                     Routes all of Discord's traffic (including voice/video/screen share) through \
                     your VPN via a virtual adapter, while the rest of your PC keeps its normal \
                     connection.",
                );
            });

            ui.add_space(12.0);
            ui.checkbox(&mut self.autostart, "Start automatically at boot/login");

            if !self.profiles.is_empty() {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.label("Saved VPN profile:");
                    let current = self
                        .active_profile
                        .clone()
                        .unwrap_or_else(|| "(none)".to_string());
                    ui.add_enabled_ui(!self.installing, |ui| {
                        egui::ComboBox::from_id_salt("vpn_profile")
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                for name in self.profiles.clone() {
                                    let is_active =
                                        self.active_profile.as_deref() == Some(name.as_str());
                                    if ui.selectable_label(is_active, &name).clicked() && !is_active
                                    {
                                        self.status_text = format!("Switching to '{name}'...");
                                        self.status_color = LOG_GRAY;
                                        self.spawn_switch_profile(name);
                                    }
                                }
                            });
                        if let Some(active) = self.active_profile.clone()
                            && ui.button("Remove").on_hover_text(format!("Delete the saved '{active}' profile (the running tunnel keeps using it until you switch or reinstall)")).clicked()
                            && profiles::delete(&self.app_dir, &active).is_ok()
                        {
                            self.profiles = profiles::list(&self.app_dir);
                            self.active_profile = profiles::active(&self.app_dir);
                        }
                    });
                });
            }

            ui.add_space(10.0);
            ui.add_enabled_ui(self.installing, |ui| {
                let btn = egui::Button::new(egui::RichText::new(&self.install_label).strong())
                    .fill(BRAND_PINK)
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                if ui.add(btn).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("WireGuard config", &["conf"])
                        .set_title("Select your VPN WireGuard .conf file")
                        .pick_file()
                {
                    self.status_text = "Installing...".to_string();
                    self.status_color = LOG_GRAY;
                    self.spawn_install(path, self.autostart);
                }
            });

            ui.add_space(6.0);
            ui.hyperlink_to(
                "Don't have a .conf file yet? Get one from Proton VPN",
                "https://account.protonvpn.com/downloads",
            );

            ui.add_space(10.0);
            ui.add_enabled_ui(self.open_enabled && self.installing, |ui| {
                if ui
                    .add_sized(
                        egui::vec2(ui.available_width(), 32.0),
                        egui::Button::new("Open Discord"),
                    )
                    .clicked()
                {
                    platform::launch_discord();
                }
            });

            if self.offer_discord_restart {
                ui.add_space(8.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.colored_label(
                        LOG_YELLOW,
                        "Discord was already running before the tunnel started, so its current \
                         connections aren't using it yet.",
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Restart Discord now").clicked() {
                            platform::restart_discord();
                            self.offer_discord_restart = false;
                        }
                        if ui.button("Dismiss").clicked() {
                            self.offer_discord_restart = false;
                        }
                    });
                });
            }

            ui.add_space(12.0);
            ui.collapsing("Diagnostics", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Active network interface:");
                    ui.label(
                        egui::RichText::new(
                            self.current_interface.as_deref().unwrap_or("(unknown)"),
                        )
                        .strong(),
                    );
                });

                #[cfg(not(target_os = "windows"))]
                {
                    ui.add_space(4.0);
                    match platform::polkit_agent() {
                        Some(agent) => {
                            ui.horizontal(|ui| {
                                ui.label("Polkit agent:");
                                ui.colored_label(LOG_GREEN, agent);
                            });
                        }
                        None => {
                            ui.colored_label(LOG_YELLOW, "No polkit agent detected.");
                            if let Some(hint) = platform::polkit_install_hint() {
                                ui.horizontal(|ui| {
                                    ui.label("Install one with:");
                                    ui.code(hint);
                                    if ui.small_button("Copy").clicked() {
                                        ui.ctx().copy_text(hint.to_string());
                                    }
                                });
                            }
                        }
                    }
                }

                ui.add_space(8.0);
                ui.checkbox(&mut self.show_diagnostics, "Show log");
                if self.show_diagnostics {
                    let mut log_text = collect_diagnostic_text(&self.app_dir);
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut log_text)
                                    .desired_width(ui.available_width())
                                    .font(egui::TextStyle::Monospace),
                            );
                        });
                    ui.horizontal(|ui| {
                        if ui.button("Copy log").clicked() {
                            ui.ctx().copy_text(log_text.clone());
                        }
                        if ui.button("Export diagnostic file").clicked()
                            && let Ok(path) = export_diagnostic_file(&self.app_dir, &log_text)
                        {
                            self.status_text = format!("Diagnostic saved to {}", path.display());
                            self.status_color = LOG_GRAY;
                        }
                    });
                }
            });

            ui.add_space(16.0);
            ui.separator();
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Stand ability: hide things inside other things")
                        .weak()
                        .small(),
                );
            });
        });
    }
}

fn read_tail(path: &Path, max_bytes: usize) -> Option<String> {
    let data = std::fs::read(path).ok()?;
    let start = data.len().saturating_sub(max_bytes);
    Some(String::from_utf8_lossy(&data[start..]).to_string())
}

/// Combines the tails of every log this app writes into one block of text,
/// for the in-app log viewer and the "copy/export diagnostic" buttons --
/// much faster to get a useful bug report out of than "go find
/// sing-box.log next to the binary".
fn collect_diagnostic_text(app_dir: &Path) -> String {
    let mut out = String::new();
    for (label, path) in [
        ("sing-box.log", singbox::log_path(app_dir)),
        ("elevation.log", app_dir.join("elevation.log")),
        ("health.log", app_dir.join("health.log")),
    ] {
        out.push_str(&format!("=== {label} (last 4KB) ===\n"));
        match read_tail(&path, 4096) {
            Some(text) if !text.is_empty() => out.push_str(&text),
            _ => out.push_str("(empty or not found)\n"),
        }
        out.push_str("\n\n");
    }
    out
}

fn export_diagnostic_file(app_dir: &Path, text: &str) -> std::io::Result<PathBuf> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = app_dir.join(format!("diagnostic-{timestamp}.txt"));
    std::fs::write(&path, text)?;
    Ok(path)
}

pub fn run() -> anyhow::Result<()> {
    let app_dir = platform::app_dir();
    std::fs::create_dir_all(&app_dir)?;

    // Keeps healing the tunnel for the rest of this process's life, not
    // just at startup -- covers a WireGuard server bounce, a sleep/resume
    // cycle, or a sing-box crash hours into a session.
    tunnel::spawn_health_monitor(app_dir.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 560.0])
            .with_min_inner_size([420.0, 420.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Diver Down",
        options,
        Box::new(move |_cc| Ok(Box::new(App::new(app_dir)))),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {e}"))
}

/// A minimal standalone window shown when `platform::relaunch_elevated()`
/// itself failed (not just a declined prompt the next run can retry, but
/// something it couldn't recover from, e.g. no polkit agent and no
/// terminal emulator found). Elevation failures used to just exit the
/// process silently from a desktop launcher's point of view; this makes
/// sure the reason is always visible, with the platform's own suggested
/// fix front and center.
struct ElevationErrorApp {
    message: String,
    retrying: bool,
}

impl eframe::App for ElevationErrorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading(
                egui::RichText::new("Couldn't start Diver Down elevated")
                    .color(LOG_RED)
                    .strong(),
            );
            ui.add_space(10.0);
            ui.label(&self.message);

            #[cfg(not(target_os = "windows"))]
            {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                match platform::polkit_agent() {
                    Some(agent) => {
                        ui.label(format!("Detected polkit agent: {agent}"));
                    }
                    None => {
                        ui.colored_label(LOG_YELLOW, "No polkit authentication agent is running.");
                        if let Some(hint) = platform::polkit_install_hint() {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label("Install one with:");
                                ui.code(hint);
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(hint.to_string());
                                }
                            });
                        }
                    }
                }
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui.button("Copy error message").clicked() {
                    ui.ctx().copy_text(self.message.clone());
                }
                if !self.retrying && ui.button("Try again").clicked() {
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

/// Entry point used by `main` when the initial elevation attempt fails.
pub fn run_elevation_error(message: String) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([460.0, 320.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Diver Down - Elevation failed",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(ElevationErrorApp {
                message,
                retrying: false,
            }))
        }),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {e}"))
}
