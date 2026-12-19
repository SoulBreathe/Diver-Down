use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Quit,
}

pub struct SystemTray {
    _icon: TrayIcon,
    actions: Receiver<TrayAction>,
}

impl SystemTray {
    pub fn new(ctx: egui::Context) -> anyhow::Result<Self> {
        #[cfg(target_os = "linux")]
        gtk::init().map_err(|error| anyhow::anyhow!("GTK indisponível: {error}"))?;

        let menu = Menu::new();
        let show = MenuItem::new("Abrir Diver Down", true, None);
        let quit = MenuItem::new("Sair", true, None);
        menu.append(&show)?;
        menu.append(&quit)?;

        let icon = Icon::from_rgba(tray_icon_rgba()?, 32, 32)
            .map_err(|e| anyhow::anyhow!("ícone da bandeja inválido: {e}"))?;

        let tray = TrayIconBuilder::new()
            .with_menu_on_left_click(false)
            .with_tooltip("Diver Down")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .build()
            .map_err(|e| anyhow::anyhow!("não foi possível criar a bandeja: {e}"))?;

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
                        if let Some(action) = action {
                            ctx.request_repaint();
                            if tx.send(action).is_err() {
                                break;
                            }
                        } else {
                            ctx.request_repaint();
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
            .map_err(|e| anyhow::anyhow!("não foi possível iniciar eventos da bandeja: {e}"))?;

        Ok(Self {
            _icon: tray,
            actions: rx,
        })
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }

        self.actions.try_recv().ok()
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
