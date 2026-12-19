use crate::gui::diagnostics::collect_diagnostic_text;
use crate::gui::telemetry::{self, TelemetryData, TelemetryHandle};
use crate::gui::theme::{LOG_GRAY, STATUS_CONNECTED, STATUS_ERROR, STATUS_WARNING};
use crate::gui::tray::SystemTray;
use crate::gui::workers;
use crate::{platform, profiles, singbox};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub enum Msg {
    Progress(String),
    Done {
        ok: bool,
        status: String,
        color_is_green: bool,
    },
    AutostartDone {
        enabled: bool,
        error: Option<String>,
    },
}

pub struct AppState {
    pub app_dir: PathBuf,
    pub status_text: String,
    pub status_color: egui::Color32,
    pub autostart: bool,
    pub installing: bool,
    pub open_enabled: bool,
    pub selected_client: platform::Client,
    pub rx: Option<Receiver<Msg>>,
    pub profiles: Vec<String>,
    pub active_profile: Option<String>,
    pub connected_since: Option<Instant>,
    pub tunnel_running: bool,
    pub last_process_check: Instant,
    pub diagnostic_text: String,
    pub last_diagnostic_refresh: Instant,
    pub tray: Option<SystemTray>,
    pub exit_requested: bool,
    pub exit_after_stop: bool,
    pub stop_exit_ready: bool,
    pub telemetry: TelemetryHandle,
    pub app_icon: egui::TextureHandle,
}

impl AppState {
    pub fn new(app_dir: PathBuf, egui_ctx: &egui::Context) -> Self {
        let installed =
            singbox::config_path(&app_dir).is_file() && singbox::singbox_path(&app_dir).is_file();
        let running = singbox::is_tunnel_running(&app_dir);

        let (status_text, status_color) = if installed {
            if running {
                ("Túnel em execução".into(), STATUS_CONNECTED)
            } else {
                ("Túnel instalado, parado".into(), STATUS_WARNING)
            }
        } else {
            ("Túnel ainda não instalado".into(), LOG_GRAY)
        };

        let telemetry = telemetry::spawn_worker(app_dir.clone());
        let app_icon = load_app_icon(egui_ctx);

        let mut state = Self {
            app_dir: app_dir.clone(),
            status_text,
            status_color,
            autostart: platform::autostart_enabled(),
            installing: false,
            open_enabled: installed,
            selected_client: platform::Client::Discord,
            rx: None,
            profiles: profiles::list(&app_dir),
            active_profile: profiles::active(&app_dir),
            connected_since: running.then(Instant::now),
            tunnel_running: running,
            last_process_check: Instant::now(),
            diagnostic_text: String::new(),
            last_diagnostic_refresh: Instant::now() - Duration::from_secs(5),
            tray: match SystemTray::new(egui_ctx.clone(), &app_dir) {
                Ok(tray) => Some(tray),
                Err(error) => {
                    platform::log_event("tray.unavailable", format!("tray unavailable: {error}"));
                    None
                }
            },
            exit_requested: false,
            exit_after_stop: false,
            stop_exit_ready: false,
            telemetry,
            app_icon,
        };

        if installed && !running {
            state.status_text = "Iniciando o túnel...".into();
            state.status_color = STATUS_WARNING;
            state.spawn_start_only();
        }

        state
    }

    pub fn telemetry_snapshot(&self) -> TelemetryData {
        self.telemetry
            .data
            .lock()
            .map(|d| d.clone())
            .unwrap_or_default()
    }

    pub fn spawn_stop_only(&mut self) {
        let app_dir = self.app_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || workers::run_stop_only(app_dir, tx));
    }

    pub fn spawn_autostart(&mut self, enabled: bool) {
        let app_dir = self.app_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || workers::run_set_autostart(app_dir, enabled, tx));
    }

    pub fn spawn_start_only(&mut self) {
        let app_dir = self.app_dir.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || workers::run_start_only(app_dir, tx));
    }

    pub fn spawn_switch_profile(&mut self, name: String) {
        let app_dir = self.app_dir.clone();
        let autostart = self.autostart;
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || workers::run_switch_profile(app_dir, name, autostart, tx));
    }

    pub fn start_file_selection(&mut self) {
        self.status_text = "Aguardando a seleção do arquivo...".into();
        self.status_color = LOG_GRAY;
        self.installing = true;
        let app_dir = self.app_dir.clone();
        let autostart = self.autostart;
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Configuração WireGuard", &["conf"])
                .set_title("Selecione seu arquivo .conf da VPN")
                .pick_file()
            {
                workers::run_install(app_dir, path, autostart, tx);
            } else {
                let _ = tx.send(Msg::Done {
                    ok: false,
                    status: "Seleção cancelada.".into(),
                    color_is_green: false,
                });
            }
        });
    }

    pub fn close_without_stopping(&mut self, ctx: &egui::Context) {
        if let Some(tray) = &self.tray {
            tray.shutdown();
        }
        self.exit_requested = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn request_stop_and_exit(&mut self) {
        if !self.tunnel_running || self.installing {
            return;
        }
        self.exit_after_stop = true;
        self.status_text = "Desconectando o túnel antes de sair...".into();
        self.status_color = STATUS_WARNING;
        self.spawn_stop_only();
    }

    pub fn take_stop_exit_request(&mut self) -> bool {
        let ready = self.stop_exit_ready;
        self.stop_exit_ready = false;
        ready
    }

    pub fn poll(&mut self, diagnostics_open: bool) {
        self.stop_exit_ready = false;
        let now = Instant::now();
        if now.duration_since(self.last_process_check) >= Duration::from_secs(1) {
            self.tunnel_running = singbox::is_tunnel_running(&self.app_dir);
            self.last_process_check = now;
        }

        // Só lê arquivos de log do disco quando o painel estiver aberto
        if diagnostics_open && self.last_diagnostic_refresh.elapsed() >= Duration::from_secs(2) {
            self.diagnostic_text = collect_diagnostic_text(&self.app_dir);
            self.last_diagnostic_refresh = Instant::now();
        }

        if self.tunnel_running {
            if self.connected_since.is_none() {
                self.connected_since = Some(Instant::now());
            }
        } else {
            self.connected_since = None;
            if !self.installing {
                self.open_enabled = singbox::config_path(&self.app_dir).is_file();
            }
        }

        let mut finished = false;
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
                        self.status_color = if color_is_green {
                            STATUS_CONNECTED
                        } else {
                            STATUS_ERROR
                        };
                        self.open_enabled = ok;
                        self.installing = false;
                        if self.exit_after_stop {
                            self.exit_after_stop = false;
                            if ok {
                                self.exit_requested = true;
                                self.stop_exit_ready = true;
                            }
                        }
                        self.profiles = profiles::list(&self.app_dir);
                        self.active_profile = profiles::active(&self.app_dir);
                        finished = true;
                    }
                    Msg::AutostartDone { enabled, error } => {
                        self.installing = false;
                        match error {
                            Some(error) => {
                                self.autostart = !enabled;
                                self.status_text =
                                    format!("Falha ao configurar autostart: {error}");
                                self.status_color = STATUS_ERROR;
                                platform::log_event("autostart.error", error);
                            }
                            None => {
                                self.autostart = enabled;
                                self.status_text = if enabled {
                                    "Inicialização automática ativada".into()
                                } else {
                                    "Inicialização automática desativada".into()
                                };
                                self.status_color = STATUS_CONNECTED;
                            }
                        }
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.rx = None;
        }
    }

    pub fn formatted_rate(rate: f64) -> String {
        if rate >= 1024.0 * 1024.0 {
            format!("{:.1} MB/s", rate / (1024.0 * 1024.0))
        } else {
            format!("{:.1} KB/s", rate / 1024.0)
        }
    }

    pub fn formatted_uptime(&self) -> String {
        let seconds = self
            .connected_since
            .map(|start| start.elapsed().as_secs())
            .unwrap_or(0);
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    }
}

fn load_app_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let image = image::load_from_memory(include_bytes!("../../packaging/linux/diver-down.png"))
        .expect("ícone oficial do aplicativo inválido")
        .into_rgba8();
    let resized = image::imageops::resize(&image, 38, 38, image::imageops::FilterType::Lanczos3);
    let mut rgba = resized.into_raw();
    let center = 18.5_f32;
    let radius_squared = 18.5_f32 * 18.5_f32;

    for y in 0..38 {
        for x in 0..38 {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            if dx * dx + dy * dy > radius_squared {
                rgba[(y * 38 + x) * 4 + 3] = 0;
            }
        }
    }

    let image = egui::ColorImage::from_rgba_unmultiplied([38, 38], &rgba);
    ctx.load_texture(
        "diver-down-header-icon",
        image,
        egui::TextureOptions::LINEAR,
    )
}
