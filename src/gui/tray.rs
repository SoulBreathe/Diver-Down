use eframe::egui;
use std::sync::mpsc::{self, Receiver};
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

pub struct SystemTray {
    #[cfg(not(target_os = "linux"))]
    _icon: TrayIcon,
    actions: Receiver<TrayAction>,
}

impl SystemTray {
    pub fn new(ctx: egui::Context) -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        {
            Self::new_linux(ctx)
        }

        #[cfg(not(target_os = "linux"))]
        {
            Self::new_native(ctx)
        }
    }

    #[cfg(target_os = "linux")]
    fn new_linux(ctx: egui::Context) -> anyhow::Result<Self> {
        let (action_tx, action_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let show_ctx = ctx.clone();

        thread::Builder::new()
            .name("linux-tray".into())
            .spawn(move || {
                let result = (|| -> anyhow::Result<()> {
                    gtk::init().map_err(|error| anyhow::anyhow!("GTK indisponível: {error}"))?;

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
                Ok(Self { actions: action_rx })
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
            actions: rx,
        })
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        self.actions.try_recv().ok()
    }

    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        {
            gtk::glib::idle_add(|| {
                gtk::main_quit();
                gtk::glib::ControlFlow::Break
            });
        }
    }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        self.shutdown();
    }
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
