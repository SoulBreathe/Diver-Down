//! Cross-platform abstraction layer.
//!
//! Handles OS-specific implementations for privilege elevation, autostart registration,
//! default network interface detection, and application state storage. The shared
//! logic resides here, while the implementations live in `windows.rs` and `linux.rs`.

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

/// Returns the directory where the app stores its state (binary, config, and logs).
///
/// - **Windows**: Stores files next to the executable (portable behavior).
/// - **Linux**: Uses the standard XDG local data directory (`~/.local/share/diver-down`),
///   as systemd services require a stable absolute path.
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

/// Returns `true` if the process has the required privileges to create a TUN adapter
/// and modify routing tables (Administrator on Windows, root on Linux).
pub fn is_elevated() -> bool {
    imp_is_elevated()
}

/// Relaunches the application with elevated privileges and exits the current process.
/// Triggers a UAC prompt on Windows, or uses `pkexec` (with a `sudo` fallback) on Linux.
pub fn relaunch_elevated() -> anyhow::Result<()> {
    imp_relaunch_elevated()
}

/// Returns the name of the network interface currently handling the default route.
/// This is used to bind the "direct" outbound traffic, explicitly skipping the VPN's TUN adapter.
pub fn default_interface() -> Option<String> {
    imp_default_interface()
}

/// Enables or disables launching the VPN tunnel automatically at system boot or user logon.
pub fn set_autostart(enable: bool, app_dir: &std::path::Path) -> anyhow::Result<()> {
    imp_set_autostart(enable, app_dir)
}

/// Attempts to locate and launch the user's Discord installation.
/// Returns `true` if a launch command was successfully executed.
pub fn launch_discord() -> bool {
    imp_launch_discord()
}

/// Checks if any known Discord process (Stable, PTB, Canary, etc.) is currently running.
pub fn discord_running() -> bool {
    let names = crate::config::discord_process_names();
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy();
        names.iter().any(|want| name.eq_ignore_ascii_case(want))
    })
}

/// Terminates all running Discord processes.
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

/// Restarts Discord to ensure active connections are dropped and forced through
/// the newly established VPN routes.
pub fn restart_discord() -> bool {
    kill_discord();
    launch_discord()
}

/// Returns the name of the currently running polkit authentication agent, if any.
#[cfg(not(target_os = "windows"))]
pub fn polkit_agent() -> Option<String> {
    linux::detect_polkit_agent()
}

/// Returns a distro-appropriate package manager command to install a polkit agent.
#[cfg(not(target_os = "windows"))]
pub fn polkit_install_hint() -> Option<&'static str> {
    linux::polkit_install_hint()
}
