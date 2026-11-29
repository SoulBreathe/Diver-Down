//! Diver Down: túnel WireGuard exclusivo para o Discord.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod config;
mod platform;
mod profiles;
mod singbox;
mod tunnel;

mod gui;

fn main() -> anyhow::Result<()> {
    platform::log_event(
        "app.start",
        format!(
            "args={:?} elevated={}",
            std::env::args().skip(1).collect::<Vec<_>>(),
            platform::is_elevated()
        ),
    );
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

    let result = gui::run();
    if let Err(error) = &result {
        platform::log_event("app.error", error.to_string());
    } else {
        platform::log_event("app.exit", "GUI exited");
    }
    result
}
