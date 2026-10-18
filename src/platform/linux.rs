//! Linux-specific platform layer.
//!
//! Handles privilege elevation via `pkexec` (or terminal `sudo` fallback),
//! systemd service registration for autostart, and default-route network
//! interface detection using `ip route`.

use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Checks if the current process is running with root privileges.
pub fn is_elevated() -> bool {
    // SAFETY: geteuid() is always safe to call, it just reads process state.
    unsafe { libc_geteuid() == 0 }
}

unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

/// Environment variables required to ensure graphical prompts (like pkexec)
/// can reach the correct display server (X11/Wayland).
const DISPLAY_ENV_VARS: &[&str] = &["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY"];

fn preserved_display_env() -> Vec<(String, String)> {
    DISPLAY_ENV_VARS
        .iter()
        .filter_map(|v| std::env::var(v).ok().map(|val| (v.to_string(), val)))
        .collect()
}

/// Known polkit authentication agents across various desktop environments.
const KNOWN_POLKIT_AGENTS: &[&str] = &[
    "polkit-gnome-authentication-agent-1",
    "polkit-kde-authentication-agent-1",
    "polkit-mate-authentication-agent-1",
    "lxqt-policykit-agent",
    "lxpolkit",
    "xfce-polkit",
    "xfce4-polkit",
    "ukui-polkit",
    "deepin-polkit-agent",
    "polkit-efl-authentication-agent",
    "hyprpolkit",
    "mate-polkit",
];

/// Returns the running polkit agent's process name, if any.
pub fn detect_polkit_agent() -> Option<String> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().find_map(|p| {
        let name = p.name().to_string_lossy();
        KNOWN_POLKIT_AGENTS
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
            .then(|| name.to_string())
    })
}

/// Provides a distro-appropriate install command for a polkit agent
/// to assist the user if one is missing.
pub fn polkit_install_hint() -> Option<&'static str> {
    if which("pacman") {
        Some("sudo pacman -S --needed polkit-gnome")
    } else if which("apt") {
        Some("sudo apt install policykit-1-gnome")
    } else if which("dnf") {
        Some("sudo dnf install polkit-gnome")
    } else if which("zypper") {
        Some("sudo zypper install polkit-gnome")
    } else {
        None
    }
}

/// Relaunches the application with root privileges.
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let display_env = preserved_display_env();

    if detect_polkit_agent().is_some() {
        match try_pkexec(&exe, &display_env) {
            Ok(()) => return Ok(()),
            Err(e) => log_elevation_failure(&format!(
                "pkexec failed ({e}); falling back to a terminal sudo prompt."
            )),
        }
    } else {
        log_elevation_failure(
            "No polkit authentication agent is running. Skipping pkexec and falling back to a terminal sudo prompt.",
        );
    }

    fallback_to_terminal_sudo(&exe, &display_env)
}

/// Spawns `pkexec` and monitors its exit status for a 5-second grace window.
/// If it exits immediately, authentication likely failed or was cancelled.
fn try_pkexec(exe: &Path, display_env: &[(String, String)]) -> Result<()> {
    let mut cmd = Command::new("pkexec");
    if !display_env.is_empty() {
        cmd.arg("env");
        for (k, v) in display_env {
            cmd.arg(format!("{k}={v}"));
        }
    }
    cmd.arg(exe);

    let mut child = cmd.spawn().context("failed to spawn pkexec")?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);

    loop {
        if let Some(status) = child.try_wait().context("waiting on pkexec")? {
            if status.success() {
                return Ok(());
            }
            bail!(
                "pkexec exited immediately with {status} (authentication likely failed or was cancelled)"
            );
        }
        if std::time::Instant::now() >= deadline {
            // Still running past the grace window: pkexec handed off successfully.
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Fallback mechanism to request root privileges via a terminal `sudo` prompt.
fn fallback_to_terminal_sudo(exe: &Path, display_env: &[(String, String)]) -> Result<()> {
    let env_prefix: String = display_env
        .iter()
        .map(|(k, v)| format!("{k}='{}' ", v.replace('\'', "'\\''")))
        .collect();

    let terminal = ["x-terminal-emulator", "xterm", "konsole", "gnome-terminal"]
        .into_iter()
        .find(|t| which(t));

    match terminal {
        Some(term) => {
            let cmd_line = format!("sudo {env_prefix}'{}'", exe.display());
            Command::new(term)
                .arg("-e")
                .arg(&cmd_line)
                .spawn()
                .with_context(|| format!("failed to launch sudo in {term}"))?;
            Ok(())
        }
        None => {
            let msg = format!(
                "No polkit authentication agent and no terminal emulator found. \
                 Run this binary manually with: sudo {env_prefix}{}",
                exe.display()
            );
            log_elevation_failure(&msg);
            bail!(msg)
        }
    }
}

/// Logs elevation failures to stderr, a local log file, and desktop notifications.
fn log_elevation_failure(msg: &str) {
    eprintln!("[diver-down] elevation: {msg}");

    let log_path = super::app_dir().join("elevation.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let _ = writeln!(f, "[{timestamp}] {msg}");
    }

    if which("notify-send") {
        let _ = Command::new("notify-send")
            .args(["-u", "critical", "Diver Down", msg])
            .spawn();
    }
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
        .unwrap_or(false)
}

/// Detects the active network interface carrying the default route,
/// explicitly skipping virtual VPN interfaces (`tun`, `wg`).
pub fn default_interface() -> Option<String> {
    let output = Command::new("ip")
        .args(["-o", "route", "get", "1.1.1.1"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.split_whitespace();

    while let Some(tok) = parts.next() {
        if tok == "dev" {
            let dev = parts.next().unwrap_or("");
            if !dev.is_empty() && !dev.starts_with("tun") && !dev.starts_with("wg") {
                return Some(dev.to_string());
            }
        }
    }
    None
}

const SERVICE_NAME: &str = "diver-down.service";

fn systemd_unit_path() -> PathBuf {
    PathBuf::from("/etc/systemd/system").join(SERVICE_NAME)
}

/// Registers or removes a systemd service to automatically start the tunnel at boot.
pub fn set_autostart(enable: bool, app_dir: &Path) -> Result<()> {
    if !is_elevated() {
        bail!("autostart registration needs root; this should only be called after elevation");
    }

    let unit_path = systemd_unit_path();

    if !enable {
        let _ = Command::new("systemctl")
            .args(["disable", "--now", SERVICE_NAME])
            .status();
        let _ = std::fs::remove_file(&unit_path);
        let _ = Command::new("systemctl").arg("daemon-reload").status();
        return Ok(());
    }

    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let launcher = app_dir.join("tunnel-launcher.sh");

    std::fs::write(&launcher, launcher_script())
        .with_context(|| format!("writing {}", launcher.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))?;
    }

    let unit = format!(
        "[Unit]\n\
         Description=Diver Down (Discord-only WireGuard split tunnel)\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={exe} --tunnel-only\n\
         WorkingDirectory={app_dir}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        exe = exe.display(),
        app_dir = app_dir.display(),
    );

    std::fs::write(&unit_path, unit).with_context(|| format!("writing {}", unit_path.display()))?;

    Command::new("systemctl")
        .arg("daemon-reload")
        .status()
        .context("systemctl daemon-reload")?;

    Command::new("systemctl")
        .args(["enable", SERVICE_NAME])
        .status()
        .context("systemctl enable")?;

    Ok(())
}

/// Shell script generated to wait for real network connectivity before dialing the VPN.
fn launcher_script() -> &'static str {
    "#!/bin/sh\n\
     # Generated by Diver Down. Waits for real network connectivity\n\
     # before the service dials the VPN.\n\
     for i in $(seq 1 60); do\n\
     \tif timeout 2 sh -c 'echo > /dev/tcp/1.1.1.1/443' 2>/dev/null; then break; fi\n\
     \tsleep 3\n\
     done\n\
     exec \"$0\" --tunnel-only\n"
}

/// Attempts to find and launch the user's Discord installation.
pub fn launch_discord() -> bool {
    if which("discord") {
        return Command::new("discord").spawn().is_ok();
    }
    if which("flatpak")
        && Command::new("flatpak")
            .args(["run", "com.discordapp.Discord"])
            .spawn()
            .is_ok()
    {
        return true;
    }
    if which("snap") && Command::new("discord").spawn().is_ok() {
        return true;
    }
    false
}
