//! Everything that differs between Windows and Linux: privilege elevation,
//! autostart registration, default-route interface detection, and where the
//! app stores its files. `app_dir()` below is shared; the rest is
//! implemented once per OS in `windows.rs` / `linux.rs` behind `cfg`.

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

/// Directory the app keeps all of its state in: sing-box binary, config.json,
/// log, and (on Linux) the generated systemd unit / launcher script.
///
/// Windows keeps the original tool's behaviour of living next to wherever it
/// was run from, since that's what its autostart task and shortcuts point
/// at. Linux uses a proper XDG state directory instead, since a systemd
/// service needs a stable path that doesn't depend on where the binary
/// happened to be double-clicked from.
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

/// True once this process has the privileges it needs to create a TUN
/// adapter and change routes (Administrator on Windows, root on Linux).
pub fn is_elevated() -> bool {
    imp_is_elevated()
}

/// Re-launches this same executable with elevated privileges and exits the
/// current (unprivileged) process. On Windows this is a UAC prompt; on
/// Linux, `pkexec` (falling back to `sudo` in a terminal if no polkit agent
/// is available).
pub fn relaunch_elevated() -> anyhow::Result<()> {
    imp_relaunch_elevated()
}

/// Name of the network interface currently carrying the default route,
/// skipping sing-box's own TUN adapter. This is what the sing-box "direct"
/// outbound binds to, so non-Discord traffic actually escapes the tunnel
/// instead of looping back into it.
pub fn default_interface() -> Option<String> {
    imp_default_interface()
}

/// Enables or disables launching the tunnel automatically at boot/logon.
pub fn set_autostart(enable: bool, app_dir: &std::path::Path) -> anyhow::Result<()> {
    imp_set_autostart(enable, app_dir)
}

/// Best-effort attempt to find and launch the user's Discord install.
/// Returns `true` if something was launched.
pub fn launch_discord() -> bool {
    imp_launch_discord()
}

/// True if a Discord process (any channel: stable/PTB/Canary/Development,
/// matching `config::discord_process_names()`) is currently running.
/// Shared across both OSes since `sysinfo` already abstracts the process
/// listing -- only *launching* Discord needs OS-specific logic.
pub fn discord_running() -> bool {
    let names = crate::config::discord_process_names();
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy();
        names.iter().any(|want| name.eq_ignore_ascii_case(want))
    })
}

/// Kills every running Discord process found by `discord_running()`.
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

/// Kills then relaunches Discord, so an already-running instance picks up
/// the tunnel's routing instead of keeping its pre-tunnel connections.
/// Mirrors the original Windows tool's "Open Discord" button, generalized
/// to both OSes.
pub fn restart_discord() -> bool {
    kill_discord();
    launch_discord()
}

/// Name of the polkit authentication agent currently running, if any.
/// Always `None` on Windows, which has no polkit concept.
#[cfg(target_os = "windows")]
pub fn polkit_agent() -> Option<String> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn polkit_agent() -> Option<String> {
    linux::detect_polkit_agent()
}

/// A distro-appropriate install command for a polkit agent, or `None` if no
/// known package manager was found on `PATH`. Always `None` on Windows.
#[cfg(target_os = "windows")]
pub fn polkit_install_hint() -> Option<&'static str> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn polkit_install_hint() -> Option<&'static str> {
    linux::polkit_install_hint()
}
