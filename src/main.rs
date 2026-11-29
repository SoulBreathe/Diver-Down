//! Diver Down: túnel WireGuard exclusivo para o Discord.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod platform;
mod profiles;
mod singbox;
mod tunnel;

mod gui;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Modo usado pelo autostart para iniciar o túnel sem abrir a interface.
    if args.iter().any(|a| a == "--tunnel-only") {
        return tunnel::run_headless();
    }

    // Criar o TUN e ajustar rotas exige privilégios elevados.
    if !platform::is_elevated() {
        if let Err(e) = platform::relaunch_elevated() {
            // Mostra o erro em uma janela mesmo quando o app não tem console.
            return gui::run_elevation_error(e.to_string());
        }
        return Ok(());
    }

    gui::run()
}
