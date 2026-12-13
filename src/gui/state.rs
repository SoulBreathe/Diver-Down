use crate::gui::diagnostics::collect_diagnostic_text;
use crate::gui::telemetry::{self, TelemetryData, TelemetryHandle};
use crate::gui::theme::{LOG_GRAY, STATUS_CONNECTED, STATUS_ERROR, STATUS_WARNING};
use crate::gui::tray::SystemTray;
use crate::gui::workers;
use crate::{platform, profiles, singbox, tunnel};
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
    pub telemetry: TelemetryHandle,
}

impl AppState {
    pub fn new(app_dir: PathBuf) -> Self {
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
            tray: match SystemTray::new() {
                Ok(tray) => Some(tray),
                Err(error) => {
                    platform::log_event("tray.create.failed", error.to_string());
                    None
                }
            },
            exit_requested: false,
            telemetry,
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

    pub fn shutdown_and_exit(&mut self, ctx: &egui::Context) {
        tunnel::stop_tunnel(&self.app_dir);
        self.exit_requested = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn poll(&mut self, diagnostics_open: bool) {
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
                        self.profiles = profiles::list(&self.app_dir);
                        self.active_profile = profiles::active(&self.app_dir);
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
