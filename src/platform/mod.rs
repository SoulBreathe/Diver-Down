//! Camada de abstração multiplataforma para elevação, autostart e rede.

use std::io::Write;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
mod windows;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    Discord,
    Equibop,
}

#[cfg(target_os = "windows")]
use windows::{
    autostart_enabled as imp_autostart_enabled, default_interface as imp_default_interface,
    is_elevated as imp_is_elevated, launch_client as imp_launch_client,
    relaunch_elevated as imp_relaunch_elevated, set_autostart as imp_set_autostart,
};

#[cfg(not(target_os = "windows"))]
mod linux;
#[cfg(not(target_os = "windows"))]
use linux::{
    autostart_enabled as imp_autostart_enabled, default_interface as imp_default_interface,
    is_elevated as imp_is_elevated, launch_client as imp_launch_client,
    relaunch_elevated as imp_relaunch_elevated, set_autostart as imp_set_autostart,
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
    #[cfg(target_os = "linux")]
    {
        if let Ok(directory) = std::env::var("DIVER_DOWN_DIR") {
            return PathBuf::from(directory);
        }
        if let Some(home) = elevated_user_home() {
            return home.join(".local").join("share").join("diver-down");
        }
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("diver-down")
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("diver-down")
    }
}

#[cfg(target_os = "linux")]
fn elevated_user_home() -> Option<PathBuf> {
    if !is_elevated() {
        return None;
    }
    let identity = std::env::var("PKEXEC_UID")
        .ok()
        .filter(|uid| uid != "0")
        .or_else(|| std::env::var("SUDO_USER").ok())?;
    let output = std::process::Command::new("getent")
        .args(["passwd", &identity])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let record = String::from_utf8_lossy(&output.stdout);
    let home = record.trim().split(':').nth(5)?;
    (!home.is_empty()).then(|| PathBuf::from(home))
}

/// Ajusta permissões de arquivos que podem conter credenciais no Linux.
/// Em outras plataformas, o sistema de arquivos/ACL é deixado intacto.
pub fn secure_file(_path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        windows::secure_file(_path)
    }
    #[cfg(all(target_os = "windows", test))]
    {
        let _ = _path;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o600))?;
        linux_restore_user_ownership(_path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Ok(())
    }
}

/// Restringe um diretório que contém configurações e credenciais.
pub fn secure_directory(_path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        windows::secure_directory(_path)
    }
    #[cfg(all(target_os = "windows", test))]
    {
        let _ = _path;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_path, std::fs::Permissions::from_mode(0o700))?;
        linux_restore_user_ownership(_path)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn linux_restore_user_ownership(path: &std::path::Path) -> std::io::Result<()> {
    if !imp_is_elevated() {
        return Ok(());
    }
    let identity = std::env::var("PKEXEC_UID")
        .ok()
        .filter(|uid| uid != "0")
        .or_else(|| std::env::var("SUDO_UID").ok().filter(|uid| uid != "0"))
        .or_else(|| std::env::var("SUDO_USER").ok());
    let Some(identity) = identity else {
        return Ok(());
    };
    let output = std::process::Command::new("getent")
        .args(["passwd", &identity])
        .output()?;
    if !output.status.success() {
        return Ok(());
    }
    let record = String::from_utf8_lossy(&output.stdout);
    let fields: Vec<_> = record.trim().split(':').collect();
    let Some(uid) = fields.get(2) else {
        return Ok(());
    };
    let Some(gid) = fields.get(3) else {
        return Ok(());
    };
    let status = std::process::Command::new("chown")
        .arg(format!("{uid}:{gid}"))
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("chown failed with {status}")))
    }
}

/// Registra um evento operacional no log compartilhado do aplicativo.
pub fn log_event(event: &str, message: impl AsRef<str>) {
    let message = message.as_ref().replace('\n', "\\n");
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    let line = format!(
        "[{timestamp}] pid={} user={user} event={event} {message}\n",
        std::process::id()
    );
    eprint!("[diver-down] {line}");

    let path = app_dir().join("events.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
        let _ = secure_directory(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = file.write_all(line.as_bytes());
        let _ = secure_file(&path);
    }
}

/// Verifica se há privilégios para criar o TUN e alterar rotas.
pub fn is_elevated() -> bool {
    imp_is_elevated()
}

/// Reinicia o aplicativo com privilégios elevados e encerra o processo atual.
pub fn relaunch_elevated() -> anyhow::Result<()> {
    log_event("elevation.request", "requesting elevated process");
    let result = imp_relaunch_elevated();
    match &result {
        Ok(()) => log_event("elevation.started", "elevated process launched"),
        Err(error) => log_event("elevation.error", error.to_string()),
    }
    result
}

/// Retorna a interface TUN do sing-box no Linux, quando disponível.
#[cfg(target_os = "linux")]
pub fn tun_interface() -> Option<String> {
    linux::tun_interface()
}

/// Retorna o snapshot de rede usado pelos diagnósticos Linux.
#[cfg(target_os = "linux")]
pub fn network_snapshot() -> String {
    linux::network_snapshot()
}

/// Retorna um diagnóstico conservador de firewall Linux.
#[cfg(target_os = "linux")]
pub fn firewall_likely_blocks_tun() -> bool {
    linux::firewall_likely_blocks_tun()
}

/// Retorna os contadores de tráfego da interface TUN, quando a plataforma os fornece.
pub fn tun_network_counters(interface: Option<&str>) -> Option<(u64, u64)> {
    #[cfg(target_os = "windows")]
    {
        windows::tun_network_counters(interface)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = interface;
        None
    }
}

/// Retorna a interface que atende a rota padrão atual.
pub fn default_interface() -> Option<String> {
    imp_default_interface()
}

/// Ativa ou desativa o início automático do túnel.
pub fn set_autostart(enable: bool, app_dir: &std::path::Path) -> anyhow::Result<()> {
    imp_set_autostart(enable, app_dir)
}

/// Retorna o estado real do mecanismo de autostart da plataforma.
pub fn autostart_enabled() -> bool {
    imp_autostart_enabled()
}

/// Abre o cliente selecionado sem misturar Discord e Equibop.
pub fn launch_client(client: Client) -> bool {
    log_event("client.request", format!("client={client:?}"));
    let launched = imp_launch_client(client);
    log_event(
        "client.result",
        format!("client={client:?} launched={launched}"),
    );
    launched
}

/// Retorna um comando adequado para instalar um agente Polkit.
#[cfg(not(target_os = "windows"))]
pub fn polkit_install_hint() -> Option<&'static str> {
    linux::polkit_install_hint()
}
