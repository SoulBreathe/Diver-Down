use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Quit,
}

pub struct SystemTray {
    _icon: TrayIcon,
    show_id: tray_icon::menu::MenuId,
    quit_id: tray_icon::menu::MenuId,
}

impl SystemTray {
    pub fn new() -> anyhow::Result<Self> {
        let menu = Menu::new();
        let show = MenuItem::new("Abrir Diver Down", true, None);
        let quit = MenuItem::new("Sair", true, None);
        menu.append(&show)?;
        menu.append(&quit)?;

        let icon_data = eframe::icon_data::from_png_bytes(include_bytes!(
            "../../packaging/linux/diver-down.png"
        ))
        .map_err(|e| anyhow::anyhow!("ícone da bandeja inválido: {e}"))?;
        let icon = Icon::from_rgba(icon_data.rgba, icon_data.width, icon_data.height)
            .map_err(|e| anyhow::anyhow!("ícone da bandeja inválido: {e}"))?;

        let tray = TrayIconBuilder::new()
            .with_tooltip("Diver Down")
            .with_menu(Box::new(menu))
            .with_icon(icon)
            .build()
            .map_err(|e| anyhow::anyhow!("não foi possível criar a bandeja: {e}"))?;

        Ok(Self {
            _icon: tray,
            show_id: show.id().clone(),
            quit_id: quit.id().clone(),
        })
    }

    pub fn poll_action(&self) -> Option<TrayAction> {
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
