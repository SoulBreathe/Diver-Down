//! Interface gráfica do aplicativo, compartilhada entre Windows e Linux.

use crate::{config, platform, profiles, singbox, tunnel};
use eframe::egui;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const BRAND_PINK: egui::Color32 = egui::Color32::from_rgb(246, 87, 169);
const LOG_GREEN: egui::Color32 = egui::Color32::from_rgb(43, 168, 110);
const LOG_YELLOW: egui::Color32 = egui::Color32::from_rgb(200, 140, 20);
const LOG_RED: egui::Color32 = egui::Color32::from_rgb(210, 60, 60);
const LOG_GRAY: egui::Color32 = egui::Color32::from_rgb(120, 120, 125);

const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(170, 170, 185);
const BG_WINDOW: egui::Color32 = egui::Color32::from_rgb(13, 14, 18);
const BG_CARD: egui::Color32 = egui::Color32::from_rgb(23, 25, 34);
const BG_CARD_ELEVATED: egui::Color32 = egui::Color32::from_rgb(30, 33, 46);
const BORDER_SUBTLE: egui::Color32 = egui::Color32::from_rgb(42, 46, 62);

const DISCORD_BLURPLE: egui::Color32 = egui::Color32::from_rgb(88, 101, 242);
const TEXT_PRIMARY: egui::Color32 = egui::Color32::from_rgb(243, 244, 246);

struct SystemTray {
    _icon: TrayIcon,
    show_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
}

impl SystemTray {
    fn new() -> anyhow::Result<Self> {
        let menu = Menu::new();
        let show = MenuItem::new("Abrir Diver Down", true, None);
        let quit = MenuItem::new("Sair", true, None);
        menu.append(&show)?;
        menu.append(&quit)?;
        let icon = Icon::from_rgba(tray_icon_rgba(), 16, 16)
            .map_err(|error| anyhow::anyhow!("ícone da bandeja inválido: {error}"))?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("Diver Down")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .build()
            .map_err(|error| anyhow::anyhow!("não foi possível criar a bandeja: {error}"))?;
        Ok(Self {
            _icon: tray,
            show_id: show.id().clone(),
            quit_id: quit.id().clone(),
        })
    }

    fn action(&self) -> Option<TrayAction> {
        let event = MenuEvent::receiver().try_recv().ok()?;
        if event.id == self.show_id {
            Some(TrayAction::Show)
        } else if event.id == self.quit_id {
            Some(TrayAction::Quit)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
enum TrayAction {
    Show,
    Quit,
}

fn tray_icon_rgba() -> Vec<u8> {
    let mut pixels = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let dx = x as i32 - 7;
            let dy = y as i32 - 7;
            if dx * dx + dy * dy <= 42 {
                let offset = (y * 16 + x) * 4;
                pixels[offset..offset + 4].copy_from_slice(&[246, 87, 169, 255]);
            }
        }
    }
    pixels
}

fn configure_theme(ctx: &egui::Context) {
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
    selected_client: platform::Client,
    install_label: String,
    rx: Option<Receiver<Msg>>,
    profiles: Vec<String>,
    active_profile: Option<String>,
    connected_since: Option<Instant>,
    tunnel_running: bool,
    last_process_check: Instant,
    networks: sysinfo::Networks,
    last_traffic: Option<(Instant, u64, u64)>,
    last_traffic_refresh: Instant,
    download_rate: f64,
    upload_rate: f64,
    diagnostic_text: String,
    last_diagnostic_refresh: Instant,
    tray: Option<SystemTray>,
    exit_requested: bool,
}

impl App {
    fn new(app_dir: PathBuf) -> Self {
        let installed =
            singbox::config_path(&app_dir).is_file() && singbox::singbox_path(&app_dir).is_file();
        let running = singbox::is_tunnel_running(&app_dir);

        let (status_text, status_color) = if installed {
            if running {
                ("Túnel em execução".to_string(), LOG_GREEN)
            } else {
                ("Túnel instalado, parado".to_string(), LOG_YELLOW)
            }
        } else {
            ("Túnel ainda não instalado".to_string(), LOG_GRAY)
        };

        let mut app = Self {
            app_dir: app_dir.clone(),
            status_text,
            status_color,
            autostart: platform::autostart_enabled(),
            installing: false,
            open_enabled: installed,
            selected_client: platform::Client::Discord,
            install_label: if installed {
                "Reconfigurar (selecionar outro .conf)".to_string()
            } else {
                "Selecionar arquivo de configuração da VPN e instalar".to_string()
            },
            rx: None,
            profiles: profiles::list(&app_dir),
            active_profile: profiles::active(&app_dir),
            connected_since: running.then(Instant::now),
            tunnel_running: running,
            last_process_check: Instant::now(),
            networks: sysinfo::Networks::new_with_refreshed_list(),
            last_traffic: None,
            last_traffic_refresh: Instant::now() - Duration::from_secs(2),
            download_rate: 0.0,
            upload_rate: 0.0,
            diagnostic_text: String::new(),
            last_diagnostic_refresh: Instant::now() - Duration::from_secs(2),
            tray: match SystemTray::new() {
                Ok(tray) => Some(tray),
                Err(error) => {
                    platform::log_event("tray.create.failed", error.to_string());
                    None
                }
            },
            exit_requested: false,
        };

        if installed && !running {
            app.status_text = "Iniciando o túnel...".to_string();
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

    fn spawn_switch_profile(&mut self, name: String) {
        let app_dir = self.app_dir.clone();
        let autostart = self.autostart;
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.installing = true;
        std::thread::spawn(move || run_switch_profile(app_dir, name, autostart, tx));
    }

    fn poll(&mut self) {
        let now = Instant::now();
        if now.duration_since(self.last_process_check) >= Duration::from_secs(1) {
            self.tunnel_running = singbox::is_tunnel_running(&self.app_dir);
            self.last_process_check = now;
        }
        self.update_traffic();
        if self.last_diagnostic_refresh.elapsed() >= Duration::from_secs(1) {
            self.diagnostic_text = collect_diagnostic_text(&self.app_dir);
            self.last_diagnostic_refresh = Instant::now();
        }
        let running = self.tunnel_running;
        if running {
            if self.connected_since.is_none() {
                self.connected_since = Some(Instant::now());
            }
        } else {
            self.connected_since = None;
            if !self.installing {
                self.open_enabled = singbox::config_path(&self.app_dir).is_file();
            }
        }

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
                        self.install_label = "Reconfigurar (selecionar outro .conf)".to_string();
                        self.profiles = profiles::list(&self.app_dir);
                        self.active_profile = profiles::active(&self.app_dir);
                        finished = Some(());
                    }
                }
            }
        }
        if finished.is_some() {
            self.rx = None;
        }
    }

    fn update_traffic(&mut self) {
        if !self.tunnel_running {
            self.last_traffic = None;
            self.download_rate = 0.0;
            self.upload_rate = 0.0;
            return;
        }
        if self.last_traffic_refresh.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_traffic_refresh = Instant::now();
        self.networks.refresh(true);
        #[cfg(target_os = "linux")]
        let (received, transmitted): (u64, u64) = platform::tun_interface()
            .and_then(|name| self.networks.get(&name))
            .map(|data| (data.received(), data.transmitted()))
            .unwrap_or((0, 0));
        #[cfg(not(target_os = "linux"))]
        let (received, transmitted): (u64, u64) = (
            self.networks.values().map(|data| data.received()).sum(),
            self.networks.values().map(|data| data.transmitted()).sum(),
        );
        let now = Instant::now();
        if let Some((previous_time, previous_received, previous_transmitted)) = self.last_traffic {
            let seconds = now.duration_since(previous_time).as_secs_f64();
            if seconds > 0.0 {
                let instant_download = received.saturating_sub(previous_received) as f64 / seconds;
                let instant_upload =
                    transmitted.saturating_sub(previous_transmitted) as f64 / seconds;
                // Média móvel para evitar oscilações causadas pelo intervalo de refresh.
                self.download_rate = self.download_rate * 0.7 + instant_download * 0.3;
                self.upload_rate = self.upload_rate * 0.7 + instant_upload * 0.3;
            }
        }
        self.last_traffic = Some((now, received, transmitted));
    }

    fn formatted_rate(rate: f64) -> String {
        if rate >= 1024.0 * 1024.0 {
            format!("{:.1} MB/s", rate / (1024.0 * 1024.0))
        } else {
            format!("{:.1} KB/s", rate / 1024.0)
        }
    }

    fn formatted_uptime(&self) -> String {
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

impl Drop for App {
    fn drop(&mut self) {
        // Fechar a janela não pode deixar o sing-box ou o adaptador TUN
        // sobrevivendo em segundo plano.
        tunnel::stop_tunnel(&self.app_dir);
    }
}

fn run_start_only(app_dir: PathBuf, tx: Sender<Msg>) {
    platform::log_event("gui.tunnel.start", format!("app_dir={}", app_dir.display()));
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };
    match tunnel::start_tunnel(&app_dir, send_progress) {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Túnel em execução".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel quebrou a conectividade - revertido".into(),
                color_is_green: false,
            });
        }
        Ok(tunnel::StartOutcome::FailedToStart) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar; consulte sing-box.log".into(),
                color_is_green: false,
            });
        }
        Err(error) => {
            platform::log_event("gui.tunnel.start.failed", error.to_string());
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível iniciar o túnel: {error}"),
                color_is_green: false,
            });
        }
    }
}

fn run_install(app_dir: PathBuf, conf_path: PathBuf, autostart: bool, tx: Sender<Msg>) {
    platform::log_event(
        "gui.install.begin",
        format!("config={} autostart={autostart}", conf_path.display()),
    );
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = singbox::ensure_singbox(&app_dir, send_progress) {
        platform::log_event(
            "gui.install.failed",
            format!("stage=ensure_singbox error={e}"),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Falha na configuração do sing-box: {e}"),
            color_is_green: false,
        });
        return;
    }
    if let Err(e) = singbox::ensure_wintun(&app_dir, send_progress) {
        platform::log_event(
            "gui.install.failed",
            format!("stage=ensure_wintun error={e}"),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Falha na configuração do wintun: {e}"),
            color_is_green: false,
        });
        return;
    }

    send_progress("Lendo a configuração da VPN...");
    let content = match std::fs::read_to_string(&conf_path) {
        Ok(c) => c,
        Err(e) => {
            platform::log_event("gui.install.failed", format!("stage=read_conf error={e}"));
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível ler o .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };
    let conf = match config::WireGuardConf::parse(&content) {
        Ok(c) => c,
        Err(e) => {
            platform::log_event("gui.install.failed", format!("stage=parse_conf error={e}"));
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível processar o .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    let profile_name = profiles::unique_name_for(&app_dir, &conf_path);
    let _ = profiles::save(&app_dir, &profile_name, &content);

    let iface = platform::default_interface();
    let json_cfg = match config::build_singbox_config(&conf, iface.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            platform::log_event(
                "gui.install.failed",
                format!("stage=build_config error={e}"),
            );
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível construir a configuração: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    let config_path = singbox::config_path(&app_dir);
    if let Err(e) = std::fs::create_dir_all(&app_dir) {
        let message = format!("stage=create_app_dir path={} error={e}", app_dir.display());
        platform::log_event("gui.install.failed", &message);
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível criar o diretório do app: {e}"),
            color_is_green: false,
        });
        return;
    }
    if let Err(error) = platform::secure_directory(&app_dir) {
        platform::log_event(
            "gui.install.failed",
            format!(
                "stage=secure_app_dir path={} error={error}",
                app_dir.display()
            ),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível proteger o diretório do app: {error}"),
            color_is_green: false,
        });
        return;
    }

    let serialized = match serde_json::to_string_pretty(&json_cfg) {
        Ok(json) => json,
        Err(e) => {
            platform::log_event(
                "gui.install.failed",
                format!("stage=serialize_config error={e}"),
            );
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível serializar o config.json: {e}"),
                color_is_green: false,
            });
            return;
        }
    };
    if let Err(e) = std::fs::write(&config_path, serialized) {
        let message = format!(
            "stage=write_config path={} error={e}",
            config_path.display()
        );
        platform::log_event("gui.install.failed", &message);
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível escrever o config.json: {e}"),
            color_is_green: false,
        });
        return;
    }
    if let Err(error) = platform::secure_file(&config_path) {
        platform::log_event(
            "gui.install.failed",
            format!(
                "stage=secure_config path={} error={error}",
                config_path.display()
            ),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível proteger o config.json: {error}"),
            color_is_green: false,
        });
        return;
    }
    if !config_path.is_file() {
        let message = format!(
            "stage=verify_config path={} missing_after_write",
            config_path.display()
        );
        platform::log_event("gui.install.failed", &message);
        let _ = tx.send(Msg::Done {
            ok: false,
            status: "O config.json não foi encontrado após a gravação".into(),
            color_is_green: false,
        });
        return;
    }
    platform::log_event(
        "gui.install.config_success",
        format!(
            "path={} bytes={}",
            config_path.display(),
            std::fs::metadata(&config_path)
                .map(|m| m.len())
                .unwrap_or(0)
        ),
    );
    send_progress("Arquivo de configuração criado.");
    if let Err(e) = singbox::validate_config(&app_dir) {
        platform::log_event(
            "gui.install.failed",
            format!("stage=validate_config error={e}"),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("O sing-box rejeitou a configuração: {e}"),
            color_is_green: false,
        });
        return;
    }
    platform::log_event(
        "gui.install.config_valid",
        "config.json accepted by sing-box",
    );

    let outcome = tunnel::restart_tunnel(&app_dir, send_progress);
    let tunnel_ok = matches!(
        outcome,
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning)
    );

    if autostart && tunnel_ok {
        let _ = platform::set_autostart(true, &app_dir);
    } else {
        let _ = platform::set_autostart(false, &app_dir);
    }

    match outcome {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            platform::log_event(
                "gui.install.success",
                "config.json created and tunnel started",
            );
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Túnel em execução".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            platform::log_event(
                "gui.install.failed",
                "stage=start_tunnel connectivity rollback",
            );
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel interrompeu a conectividade — alterações revertidas".into(),
                color_is_green: false,
            });
        }
        Ok(tunnel::StartOutcome::FailedToStart) => {
            platform::log_event("gui.install.failed", "stage=start_tunnel process failed");
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar; consulte sing-box.log".into(),
                color_is_green: false,
            });
        }
        Err(error) => {
            platform::log_event(
                "gui.install.failed",
                format!("stage=start_tunnel error={error}"),
            );
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Falha ao iniciar o túnel: {error}"),
                color_is_green: false,
            });
        }
    }
}

fn run_switch_profile(app_dir: PathBuf, name: String, autostart: bool, tx: Sender<Msg>) {
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = profiles::set_active(&app_dir, &name) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível mudar de perfil: {e}"),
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
                status: format!("O perfil salvo '{name}' não é mais válido: {e}"),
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
                status: format!("Não foi possível construir a configuração: {e}"),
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
            status: format!("Não foi possível escrever o config.json: {e}"),
            color_is_green: false,
        });
        return;
    }

    if let Err(e) = singbox::validate_config(&app_dir) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("O sing-box rejeitou a configuração: {e}"),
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
                status: format!("Mudou para '{name}' — túnel em execução"),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel quebrou a conectividade - revertido".into(),
                color_is_green: false,
            });
        }
        _ => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar".into(),
                color_is_green: false,
            });
        }
    }
}

impl App {
    fn start_file_selection(&mut self) {
        self.status_text = "Aguardando a seleção do arquivo...".to_string();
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
                run_install(app_dir, path, autostart, tx);
            } else {
                let _ = tx.send(Msg::Done {
                    ok: false,
                    status: "Seleção cancelada.".into(),
                    color_is_green: false,
                });
            }
        });
    }

    fn render_new_interface(&mut self, ui: &mut egui::Ui) {
        if let Some(action) = self.tray.as_ref().and_then(SystemTray::action) {
            match action {
                TrayAction::Show => {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
                TrayAction::Quit => {
                    self.exit_requested = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        let close_requested = ui.ctx().input(|input| input.viewport().close_requested());
        if close_requested && !self.exit_requested && self.tray.is_some() {
            // Fechar a janela equivale a minimizar para a bandeja. O menu
            // "Sair" é o único caminho que encerra o processo e o túnel.
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
            platform::log_event(
                "tray.window_hidden",
                "window close redirected to system tray",
            );
        }

        self.poll();
        // Atualiza o status, o tracking e os arquivos de diagnóstico em tempo real.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));

        egui::Panel::bottom("new_footer")
            .frame(
                egui::Frame::NONE
                    .fill(BG_WINDOW)
                    .inner_margin(egui::Margin::symmetric(24, 10)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Habilidade do Stand: esconder coisas dentro de outras coisas",
                        )
                        .size(11.0)
                        .color(egui::Color32::from_rgb(107, 114, 128)),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG_WINDOW).inner_margin(egui::Margin::same(24)))
            .show(ui, |ui| {
                ui.scope(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("◆").size(24.0).color(BRAND_PINK));
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Diver Down").size(20.0).strong().color(BRAND_PINK));
                                ui.label(egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).size(11.0).color(TEXT_MUTED));
                            });
                            ui.label(egui::RichText::new("Roteamento seguro somente para o Discord").size(12.5).color(TEXT_MUTED));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let selected_label = match self.selected_client {
                                platform::Client::Discord => "Discord",
                                platform::Client::Equibop => "Equibop",
                            };
                            egui::ComboBox::from_id_salt("client_selector")
                                .selected_text(selected_label)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.selected_client,
                                        platform::Client::Discord,
                                        "Discord",
                                    );
                                    ui.selectable_value(
                                        &mut self.selected_client,
                                        platform::Client::Equibop,
                                        "Equibop",
                                    );
                                });
                            let button_label = match self.selected_client {
                                platform::Client::Discord => "◉  Abrir Discord",
                                platform::Client::Equibop => "◉  Abrir Equibop",
                            };
                            if ui
                                .add_enabled(
                                    self.open_enabled && !self.installing,
                                    egui::Button::new(button_label)
                                        .fill(DISCORD_BLURPLE)
                                        .corner_radius(egui::CornerRadius::same(8)),
                                )
                                .clicked()
                            {
                                let launched = platform::launch_client(self.selected_client);
                                if launched {
                                    self.status_text = format!("{} iniciado", button_label.trim_start_matches("◉  "));
                                    self.status_color = LOG_GREEN;
                                } else {
                                    self.status_text = format!("Não foi possível abrir {}", button_label.trim_start_matches("◉  "));
                                    self.status_color = LOG_RED;
                                }
                            }
                        });
                    });

                    ui.add_space(20.0);
                    let mut connected = self.tunnel_running;
                    let mut status_color = if connected { LOG_GREEN } else { LOG_RED };
                    egui::Frame::NONE.fill(BG_CARD)
                        .stroke(egui::Stroke::new(1.0, status_color.linear_multiply(0.35)))
                        .corner_radius(egui::CornerRadius::same(16))
                        .inner_margin(egui::Margin::same(22))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new("STATUS DO TÚNEL").size(11.0).strong().color(TEXT_MUTED));
                                ui.add_space(14.0);
                                let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(84.0), egui::Sense::click());
                                if response.clicked() && !self.installing {
                                    if connected {
                                        tunnel::stop_tunnel(&self.app_dir);
                                        connected = false;
                                        status_color = LOG_YELLOW;
                                        self.connected_since = None;
                                        self.status_text = "Túnel desligado".into();
                                        self.status_color = LOG_YELLOW;
                                        self.open_enabled = singbox::config_path(&self.app_dir).is_file();
                                    } else if singbox::config_path(&self.app_dir).is_file() {
                                        self.status_text = "Iniciando o túnel...".into();
                                        self.status_color = LOG_YELLOW;
                                        self.spawn_start_only();
                                    }
                                }
                                if response.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                                let center = rect.center();
                                let painter = ui.painter();
                                if connected {
                                    let pulse = (ui.ctx().input(|i| i.time) as f32 * 2.5).sin() * 0.5 + 0.5;
                                    painter.circle_stroke(center, 46.0 + pulse * 5.0, egui::Stroke::new(2.0, LOG_GREEN.linear_multiply(0.35 * (1.0 - pulse))));
                                }
                                painter.circle_filled(center, 42.0, status_color.linear_multiply(0.15));
                                painter.circle_stroke(center, 42.0, egui::Stroke::new(2.0, status_color));
                                let icon_r = 15.0;
                                let points: Vec<egui::Pos2> = (0..=28).map(|i| {
                                    let angle = -std::f32::consts::FRAC_PI_2 + 0.55 + i as f32 / 28.0 * (std::f32::consts::TAU - 1.10);
                                    center + egui::Vec2::new(angle.cos() * icon_r, angle.sin() * icon_r)
                                }).collect();
                                painter.add(egui::Shape::line(points, egui::Stroke::new(2.8, status_color)));
                                painter.line_segment([center + egui::Vec2::new(0.0, -icon_r - 3.0), center], egui::Stroke::new(2.8, status_color));
                                ui.add_space(12.0);
                                ui.label(egui::RichText::new(if connected { "Conectado" } else { "Desconectado" }).size(24.0).strong().color(status_color));
                                ui.label(egui::RichText::new(if connected { "Túnel em execução • clique para desligar" } else { "Túnel inativo • clique para iniciar" }).size(12.5).color(TEXT_MUTED));
                                ui.add_space(16.0);
                                ui.separator();
                                ui.add_space(10.0);
                                ui.columns(3, |cols| {
                                    cols[0].vertical_centered(|ui| { ui.label(egui::RichText::new("DURAÇÃO").size(10.5).color(TEXT_MUTED)); ui.label(egui::RichText::new(self.formatted_uptime()).size(14.0).strong().monospace()); });
                                    cols[1].vertical_centered(|ui| { ui.label(egui::RichText::new("DOWNLOAD").size(10.5).color(TEXT_MUTED)); ui.label(egui::RichText::new(Self::formatted_rate(self.download_rate)).size(14.0).strong().monospace().color(LOG_GREEN)); });
                                    cols[2].vertical_centered(|ui| { ui.label(egui::RichText::new("UPLOAD").size(10.5).color(TEXT_MUTED)); ui.label(egui::RichText::new(Self::formatted_rate(self.upload_rate)).size(14.0).strong().monospace().color(BRAND_PINK)); });
                                });
                            });
                        });

                    ui.add_space(14.0);
                    egui::Frame::NONE.fill(egui::Color32::from_rgb(42, 20, 36)).stroke(egui::Stroke::new(1.0, BRAND_PINK.linear_multiply(0.45))).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| { ui.label(egui::RichText::new("◈").size(18.0).color(BRAND_PINK)); ui.add_space(6.0); ui.vertical(|ui| { ui.label(egui::RichText::new("Discord em túnel dividido").size(13.5).strong().color(TEXT_PRIMARY)); ui.label(egui::RichText::new("Apenas o tráfego do Discord passa pela VPN; o restante da ligação permanece normal.").size(12.0).color(TEXT_MUTED)); }); });
                    });

                    ui.add_space(18.0);
                    ui.horizontal(|ui| { ui.label(egui::RichText::new("CONFIGURAÇÃO").size(11.5).strong().color(TEXT_MUTED)); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(egui::RichText::new("WireGuard Split-App Engine").size(11.0).color(TEXT_MUTED)); }); });
                    egui::Frame::NONE.fill(BG_CARD).stroke(egui::Stroke::new(1.0, BORDER_SUBTLE)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new("Iniciar automaticamente no arranque/sessão").color(TEXT_PRIMARY));
                                ui.label(egui::RichText::new("Ativa o encaminhamento do Discord assim que iniciar sessão no sistema.").size(12.0).color(TEXT_MUTED));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let response = toggle_switch(ui, &mut self.autostart);
                                if response.changed() {
                                    match platform::set_autostart(self.autostart, &self.app_dir) {
                                        Ok(()) => {
                                            self.status_text = if self.autostart {
                                                "Inicialização automática ativada".into()
                                            } else {
                                                "Inicialização automática desativada".into()
                                            };
                                            self.status_color = LOG_GREEN;
                                        }
                                        Err(error) => {
                                            self.autostart = !self.autostart;
                                            self.status_text = format!("Falha ao configurar autostart: {error}");
                                            self.status_color = LOG_RED;
                                            platform::log_event("autostart.error", error.to_string());
                                        }
                                    }
                                }
                            });
                        });
                        ui.add_space(10.0); ui.separator(); ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Perfil de VPN salvo:").color(TEXT_MUTED));
                            if !self.profiles.is_empty() { let current = self.active_profile.clone().unwrap_or_else(|| self.profiles[0].clone()); egui::ComboBox::from_id_salt("new_vpn_profile").selected_text(current).show_ui(ui, |ui| { for name in self.profiles.clone() { let active = self.active_profile.as_deref() == Some(name.as_str()); if ui.selectable_label(active, &name).clicked() && !active { self.status_text = format!("Mudando para '{name}'..."); self.spawn_switch_profile(name); } } }); }
                            if ui.button("Remover").clicked()
                                && let Some(active) = self.active_profile.clone()
                            {
                                let _ = profiles::delete(&self.app_dir, &active);
                                self.profiles = profiles::list(&self.app_dir);
                                self.active_profile = profiles::active(&self.app_dir);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(egui::RichText::new("↥  Reconfigurar").strong()).fill(BRAND_PINK).corner_radius(egui::CornerRadius::same(8))).clicked() { self.start_file_selection(); }
                            });
                        });
                    });

                    ui.add_space(16.0);
                    ui.columns(3, |cols| {
                        if cols[0].add_enabled(!connected && !self.installing, egui::Button::new("●  Ligar túnel").min_size(egui::Vec2::new(cols[0].available_width(), 36.0))).clicked() { self.spawn_start_only(); }
                        if cols[1].add_enabled(connected && !self.installing, egui::Button::new("●  Desligar túnel").min_size(egui::Vec2::new(cols[1].available_width(), 36.0))).clicked() { tunnel::stop_tunnel(&self.app_dir); self.connected_since = None; self.status_text = "Túnel desligado".into(); self.status_color = LOG_YELLOW; self.open_enabled = singbox::config_path(&self.app_dir).is_file(); }
                        if cols[2].add_enabled(!self.installing, egui::Button::new("⇱  Sair e desligar túnel").min_size(egui::Vec2::new(cols[2].available_width(), 36.0))).clicked() { tunnel::stop_tunnel(&self.app_dir); self.exit_requested = true; cols[2].ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
                    });

                    ui.add_space(16.0);
                    ui.add_space(18.0);
                    ui.label(
                        egui::RichText::new("DIAGNÓSTICOS E REGISTOS")
                            .size(11.5)
                            .strong()
                            .color(TEXT_MUTED),
                    );
                    egui::Frame::NONE
                        .fill(BG_CARD)
                        .stroke(egui::Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            let text = format!(
                                "=== status atual ===\n{}\n\n{}",
                                self.status_text,
                                self.diagnostic_text,
                            );
                            let lines: Vec<&str> = text.lines().collect();
                            egui::ScrollArea::vertical()
                                .max_height(230.0)
                                .stick_to_bottom(true)
                                .show_rows(ui, 14.0, lines.len(), |ui, row_range| {
                                    for row in row_range {
                                        if let Some(line) = lines.get(row) {
                                            ui.monospace(*line);
                                        }
                                    }
                                });
                            ui.horizontal(|ui| {
                                if ui.button("Copiar registro").clicked() {
                                    ui.ctx().copy_text(text.clone());
                                }
                                if ui.button("Exportar diagnóstico").clicked() {
                                    let _ = export_diagnostic_file(&self.app_dir, &text);
                                }
                            });
                        });
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.render_new_interface(ui);
    }
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = egui::vec2(42.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let animated = ui.ctx().animate_bool_responsive(response.id, *on);
    let background = if *on {
        BRAND_PINK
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

fn read_tail(path: &Path, max_bytes: usize) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let start = length.saturating_sub(max_bytes as u64);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut data = Vec::with_capacity((length - start) as usize);
    file.read_to_end(&mut data).ok()?;
    Some(String::from_utf8_lossy(&data).to_string())
}

fn collect_diagnostic_text(app_dir: &Path) -> String {
    let mut out = String::new();
    for (label, path) in [
        ("events.log", app_dir.join("events.log")),
        ("sing-box.log", singbox::log_path(app_dir)),
        ("elevation.log", app_dir.join("elevation.log")),
        ("health.log", app_dir.join("health.log")),
    ] {
        out.push_str(&format!("=== {label} (last 4KB) ===\n"));
        match read_tail(&path, 4096) {
            Some(text) if !text.is_empty() => out.push_str(&text),
            _ => out.push_str("(vazio ou não encontrado)\n"),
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
    platform::log_event("gui.start", format!("app_dir={}", app_dir.display()));
    std::fs::create_dir_all(&app_dir)?;

    tunnel::spawn_health_monitor(app_dir.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([720.0, 900.0])
            .with_min_inner_size([640.0, 800.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Diver Down",
        options,
        Box::new(move |cc| {
            configure_theme(&cc.egui_ctx);
            Ok(Box::new(App::new(app_dir)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Erro da GUI: {e}"))
}

struct ElevationErrorApp {
    message: String,
    retrying: bool,
}

impl eframe::App for ElevationErrorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading(
                egui::RichText::new("Não foi possível iniciar o Diver Down com elevação")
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
                ui.colored_label(
                    LOG_YELLOW,
                    "O pkexec foi tentado diretamente; se não houver agente Polkit, use sudo no terminal.",
                );
                if let Some(hint) = platform::polkit_install_hint() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Instale um agente Polkit com:");
                        ui.code(hint);
                        if ui.small_button("Copiar").clicked() {
                            ui.ctx().copy_text(hint.to_string());
                        }
                    });
                }
            }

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

pub fn run_elevation_error(message: String) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([460.0, 320.0]),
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
