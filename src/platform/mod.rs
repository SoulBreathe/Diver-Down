//! Camada de abstração multiplataforma para elevação, autostart e rede.

use std::path::PathBuf;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows::{
    default_interface as imp_default_interface, is_elevated as imp_is_elevated,
    launch_discord as imp_launch_discord, relaunch_elevated as imp_relaunch_elevated,
    set_autostart as imp_set_autostart,
};

#[cfg(not(target_os = "windows"))]
mod linux;
#[cfg(not(target_os = "windows"))]
use linux::{
    default_interface as imp_default_interface, is_elevated as imp_is_elevated,
    launch_discord as imp_launch_discord, relaunch_elevated as imp_relaunch_elevated,
    set_autostart as imp_set_autostart,
};

/// Retorna a pasta usada para binários, configurações e logs.
/// No Windows fica ao lado do executável; no Linux usa o diretório local do XDG.
pub fn app_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("diver-down")
    }
}

/// Verifica se há privilégios para criar o TUN e alterar rotas.
pub fn is_elevated() -> bool {
    imp_is_elevated()
}

/// Reinicia o aplicativo com privilégios elevados e encerra o processo atual.
pub fn relaunch_elevated() -> anyhow::Result<()> {
    imp_relaunch_elevated()
}

/// Retorna a interface que atende a rota padrão atual.
pub fn default_interface() -> Option<String> {
    imp_default_interface()
}

/// Ativa ou desativa o início automático do túnel.
pub fn set_autostart(enable: bool, app_dir: &std::path::Path) -> anyhow::Result<()> {
    imp_set_autostart(enable, app_dir)
}

/// Tenta localizar e abrir a instalação do Discord.
pub fn launch_discord() -> bool {
    imp_launch_discord()
}

/// Verifica se alguma versão conhecida do Discord está em execução.
pub fn discord_running() -> bool {
    let names = crate::config::discord_process_names();
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy();
        names.iter().any(|want| name.eq_ignore_ascii_case(want))
    })
}

/// Encerra todos os processos do Discord em execução.
#[allow(dead_code)]
pub fn kill_discord() {
    let names = crate::config::discord_process_names();
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    for p in sys.processes().values() {
        let name = p.name().to_string_lossy();
        if names.iter().any(|want| name.eq_ignore_ascii_case(want)) {
            p.kill();
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
}

/// Reinicia o Discord para recriar as conexões pelo túnel.
#[allow(dead_code)]
pub fn restart_discord() -> bool {
    kill_discord();
    launch_discord()
}

/// Retorna o agente Polkit em execução, se houver.
#[cfg(not(target_os = "windows"))]
pub fn polkit_agent() -> Option<String> {
    linux::detect_polkit_agent()
}

/// Retorna um comando adequado para instalar um agente Polkit.
#[cfg(not(target_os = "windows"))]
pub fn polkit_install_hint() -> Option<&'static str> {
    linux::polkit_install_hint()
}
