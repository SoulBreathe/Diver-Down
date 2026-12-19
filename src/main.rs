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

    #[cfg(target_os = "linux")]
    {
        if args.get(1).is_some_and(|arg| arg == "--linux-helper") {
            return platform::run_linux_helper(&args[2..]);
        }
    }

    // Modo usado por instalações antigas e por invocações manuais para iniciar
    // o túnel sem abrir a interface.
    if args.iter().any(|a| a == "--tunnel-only") {
        return tunnel::run_headless();
    }

    #[cfg(target_os = "windows")]
    if !platform::is_elevated() {
        if let Err(e) = platform::relaunch_elevated() {
            // Mantém o comportamento existente do Windows.
            return gui::run_elevation_error(e.to_string());
        }
        return Ok(());
    }

    // No Linux, a GUI sempre permanece no usuário da sessão. Operações que
    // precisam de root são delegadas ao helper sob demanda.
    let result = gui::run();
    if let Err(error) = &result {
        platform::log_event("app.error", error.to_string());
    } else {
        platform::log_event("app.exit", "GUI exited");
    }
    result
}
