use eframe::egui;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver},
};
use std::thread;
use std::time::Duration;
#[cfg(not(target_os = "linux"))]
use tray_icon::TrayIcon;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Quit,
}

struct TrayShared {
    actions: Mutex<Receiver<TrayAction>>,
    shutdown_requested: AtomicBool,
    shutdown_on_drop: AtomicBool,
    #[cfg(target_os = "linux")]
    stopped: AtomicBool,
}

#[derive(Clone)]
pub struct TrayHandle {
    shared: Arc<TrayShared>,
}

pub struct SystemTray {
    #[cfg(not(target_os = "linux"))]
    _icon: TrayIcon,
    handle: TrayHandle,
}

impl SystemTray {
    pub fn new(ctx: egui::Context, app_dir: &Path) -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            Self::new_linux(ctx, app_dir)
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = app_dir;
            Self::new_native(ctx)
        }
    }

    #[cfg(target_os = "linux")]
    fn new_linux(ctx: egui::Context, app_dir: &Path) -> anyhow::Result<Self> {
        let (action_tx, action_rx) = mpsc::channel();
        let shared = Arc::new(TrayShared {
            actions: Mutex::new(action_rx),
            shutdown_requested: AtomicBool::new(false),
            shutdown_on_drop: AtomicBool::new(true),
            stopped: AtomicBool::new(false),
        });
        let thread_shared = Arc::clone(&shared);
        let (ready_tx, ready_rx) = mpsc::channel();
        let show_ctx = ctx.clone();
        let app_dir = app_dir.to_path_buf();

        thread::Builder::new()
            .name("linux-tray".into())
            .spawn(move || {
                let result = (|| -> anyhow::Result<()> {
                    gtk::init().map_err(|error| anyhow::anyhow!("GTK indisponível: {error}"))?;
                    let temp_dir = tray_temp_dir(&app_dir)?;

                    let menu = Menu::new();
                    let show = MenuItem::new("Abrir Diver Down", true, None);
                    let quit = MenuItem::new("Sair", true, None);
                    menu.append(&show)?;
                    menu.append(&quit)?;

                    let icon = Icon::from_rgba(tray_icon_rgba()?, 32, 32)
                        .map_err(|error| anyhow::anyhow!("ícone da bandeja inválido: {error}"))?;
                    let show_id = show.id().clone();
                    let quit_id = quit.id().clone();
                    let tray = TrayIconBuilder::new()
                        .with_id("diver-down")
                        .with_temp_dir_path(temp_dir)
                        .with_menu_on_left_click(false)
                        .with_tooltip("Diver Down")
                        .with_menu(Box::new(menu))
                        .with_icon(icon)
                        .build()
                        .map_err(|error| {
                            anyhow::anyhow!("não foi possível criar a bandeja: {error}")
                        })?;

                    let event_ctx = show_ctx;
                    gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
                        let mut keep_running = true;
                        while let Ok(event) = MenuEvent::receiver().try_recv() {
                            let action = if event.id == show_id {
                                Some(TrayAction::Show)
                            } else if event.id == quit_id {
                                Some(TrayAction::Quit)
                            } else {
                                None
                            };
                            if let Some(action) = action {
                                event_ctx.request_repaint();
                                if action_tx.send(action).is_err() {
                                    keep_running = false;
                                    break;
                                }
                            }
                        }

                        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                            let action = match event {
                                TrayIconEvent::Click {
                                    button: MouseButton::Left,
                                    button_state: MouseButtonState::Up,
                                    ..
                                }
                                | TrayIconEvent::DoubleClick {
                                    button: MouseButton::Left,
                                    ..
                                } => Some(TrayAction::Show),
                                _ => None,
                            };
                            if let Some(action) = action {
                                event_ctx.request_repaint();
                                if action_tx.send(action).is_err() {
                                    keep_running = false;
                                    break;
                                }
                            }
                        }

                        if keep_running {
                            gtk::glib::ControlFlow::Continue
                        } else {
                            gtk::main_quit();
                            gtk::glib::ControlFlow::Break
                        }
                    });

                    ready_tx
                        .send(Ok(()))
                        .map_err(|_| anyhow::anyhow!("a GUI fechou o canal da bandeja"))?;
                    gtk::main();
                    drop(tray);
                    Ok(())
                })();

                thread_shared.stopped.store(true, Ordering::Release);
                if let Err(error) = result {
                    let _ = ready_tx.send(Err(error.to_string()));
                }
            })
            .map_err(|error| {
                anyhow::anyhow!("não foi possível iniciar a thread da bandeja: {error}")
            })?;

        match ready_rx.recv() {
            Ok(Ok(())) => {
                crate::platform::log_event(
                    "tray.ready",
                    "Linux tray thread and GTK main loop ready",
                );
                Ok(Self {
                    handle: TrayHandle { shared },
                })
            }
            Ok(Err(error)) => {
                crate::platform::log_event(
                    "tray.unavailable",
                    format!("tray unavailable: {error}"),
                );
                Err(anyhow::anyhow!("tray unavailable: {error}"))
            }
            Err(error) => {
                crate::platform::log_event(
                    "tray.unavailable",
                    format!("tray unavailable: thread failed to report readiness: {error}"),
                );
                Err(anyhow::anyhow!("thread da bandeja não iniciou: {error}"))
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn new_native(ctx: egui::Context) -> anyhow::Result<Self> {
        let menu = Menu::new();
        let show = MenuItem::new("Abrir Diver Down", true, None);
        let quit = MenuItem::new("Sair", true, None);
        menu.append(&show)?;
        menu.append(&quit)?;

        let icon = Icon::from_rgba(tray_icon_rgba()?, 32, 32)
            .map_err(|error| anyhow::anyhow!("ícone da bandeja inválido: {error}"))?;
        let tray = TrayIconBuilder::new()
            .with_menu_on_left_click(false)
            .with_tooltip("Diver Down")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .build()
            .map_err(|error| anyhow::anyhow!("não foi possível criar a bandeja: {error}"))?;

        let (tx, rx) = mpsc::channel();
        let show_id = show.id().clone();
        let quit_id = quit.id().clone();
        thread::Builder::new()
            .name("diverdown-tray-events".into())
            .spawn(move || {
                loop {
                    if let Ok(event) = MenuEvent::receiver().try_recv() {
                        let action = if event.id == show_id {
                            Some(TrayAction::Show)
                        } else if event.id == quit_id {
                            Some(TrayAction::Quit)
                        } else {
                            None
                        };
                        ctx.request_repaint();
                        if let Some(action) = action
                            && tx.send(action).is_err()
                        {
                            break;
                        }
                    }

                    if let Ok(event) = TrayIconEvent::receiver().try_recv() {
                        let action = match event {
                            TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            }
                            | TrayIconEvent::DoubleClick {
                                button: MouseButton::Left,
                                ..
                            } => Some(TrayAction::Show),
                            _ => None,
                        };
                        ctx.request_repaint();
                        if let Some(action) = action
                            && tx.send(action).is_err()
                        {
                            break;
                        }
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            })
            .map_err(|error| {
                anyhow::anyhow!("não foi possível iniciar eventos da bandeja: {error}")
            })?;

        crate::platform::log_event("tray.ready", "tray icon ready");
        Ok(Self {
            _icon: tray,
            handle: TrayHandle {
                shared: Arc::new(TrayShared {
                    actions: Mutex::new(rx),
                    shutdown_requested: AtomicBool::new(false),
                    shutdown_on_drop: AtomicBool::new(true),
                }),
            },
        })
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        self.handle.poll_action()
    }

    pub fn handle(&self) -> TrayHandle {
        self.handle.clone()
    }

    pub fn shutdown(&self) {
        self.handle.shutdown();
    }

    #[cfg(target_os = "linux")]
    pub fn detach(&self) {
        self.handle
            .shared
            .shutdown_on_drop
            .store(false, Ordering::Release);
    }
}

impl TrayHandle {
    pub fn poll_action(&self) -> Option<TrayAction> {
        self.shared.actions.lock().ok()?.try_recv().ok()
    }

    pub fn shutdown(&self) {
        if !self.shared.shutdown_requested.swap(true, Ordering::AcqRel) {
            #[cfg(target_os = "linux")]
            gtk::glib::idle_add(|| {
                gtk::main_quit();
                gtk::glib::ControlFlow::Break
            });
        }
    }

    #[cfg(target_os = "linux")]
    pub fn shutdown_and_wait(&self) {
        self.shutdown();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !self.shared.stopped.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        if self.handle.shared.shutdown_on_drop.load(Ordering::Acquire) {
            self.shutdown();
        }
    }
}

#[cfg(target_os = "linux")]
fn tray_temp_dir(app_dir: &Path) -> anyhow::Result<PathBuf> {
    let uid = std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|uid| !uid.is_empty())
        .unwrap_or_else(|| "user".to_string());

    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    if let Some(runtime_dir) = runtime_dir {
        let candidate = runtime_dir.join(format!("diver-down-tray-{uid}"));
        if ensure_private_dir(&candidate).is_ok() {
            return Ok(candidate);
        }
    }

    let fallback = app_dir.join("tray");
    ensure_private_dir(&fallback)?;
    Ok(fallback)
}

#[cfg(target_os = "linux")]
fn ensure_private_dir(path: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(path)?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn tray_icon_rgba() -> anyhow::Result<Vec<u8>> {
    let image = image::load_from_memory(include_bytes!("../../packaging/linux/diver-down.png"))?
        .into_rgba8();
    let resized = image::imageops::resize(&image, 32, 32, image::imageops::FilterType::Lanczos3);
    let mut rgba = resized.into_raw();
    let center = 15.5_f32;
    let radius_squared = 15.5_f32 * 15.5_f32;

    for y in 0..32 {
        for x in 0..32 {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            if dx * dx + dy * dy > radius_squared {
                rgba[(y * 32 + x) * 4 + 3] = 0;
            }
        }
    }

    Ok(rgba)
}
