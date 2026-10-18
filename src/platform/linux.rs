//! Linux-specific half of the platform layer.
//!
//! Elevation is `pkexec` instead of UAC. Autostart is a root-level systemd
//! service instead of a Scheduled Task, for the same reason the original
//! tool used a Scheduled Task rather than a Startup shortcut: creating a TUN
//! adapter needs privileges a plain user-session autostart entry can't
//! grant.

use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub fn is_elevated() -> bool {
    // SAFETY: geteuid() is always safe to call, it just reads process state.
    unsafe { libc_geteuid() == 0 }
}

// Avoid pulling in the `libc` crate for one syscall: declare just what we
// need. `geteuid` has had this exact signature on Linux since forever.
unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

/// Environment variables a GUI relaunch needs to keep reaching the same
/// display/compositor. `pkexec`'s own whitelist (`/etc/polkit-1/pkexec.conf`
/// plus its compiled-in defaults) already covers `DISPLAY`/`XAUTHORITY` on
/// most distros but routinely drops `WAYLAND_DISPLAY`, and plain `sudo`
/// drops all three unless `env_keep` is configured -- which is exactly the
/// failure mode that prompted this fix. Passed through explicitly via `env`
/// instead of trusting either tool's defaults.
const DISPLAY_ENV_VARS: &[&str] = &["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY"];

fn preserved_display_env() -> Vec<(String, String)> {
    DISPLAY_ENV_VARS
        .iter()
        .filter_map(|v| std::env::var(v).ok().map(|val| (v.to_string(), val)))
        .collect()
}

/// Known polkit authentication agents across desktop environments. None of
/// these run on a bare WM/tiling setup, which is exactly when `pkexec`
/// silently has nothing to pop a dialog with and just fails fast.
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

/// Returns the running polkit agent's process name, if any. Used both to
/// decide whether `pkexec` is worth attempting and to show the user what's
/// missing when it isn't.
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

/// Best-effort install command for a polkit agent, based on whichever
/// package manager is on `PATH`. Shown in the UI so a missing agent isn't a
/// dead end.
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
            "No polkit authentication agent is running (checked for GNOME/KDE/MATE/XFCE/LXQt/\
             Hyprland agents). Skipping pkexec and falling back to a terminal sudo prompt -- \
             install a polkit agent for the normal desktop 'Authenticate' dialog instead.",
        );
    }

    fallback_to_terminal_sudo(&exe, &display_env)
}

/// Spawns `pkexec` and watches its exit status for a short grace window
/// instead of trusting `spawn()` succeeding: `spawn()` only proves `pkexec`
/// itself started, not that authentication succeeded. A declined/cancelled
/// prompt, a policy denial, or a missing agent all make `pkexec` exit
/// almost immediately with a non-zero status; a real elevated run keeps the
/// process (and ours, since `pkexec` waits on its child) alive for the rest
/// of the session, which is what lets this tell the two apart without
/// blocking the caller for the whole app lifetime.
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
            // Still running past the grace window: pkexec is blocked on its
            // (now elevated) child, i.e. the hand-off worked.
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// No polkit agent (common on minimal/WM-only setups), or `pkexec` failed
/// outright: fall back to a terminal-based sudo prompt so the app still
/// starts instead of silently doing nothing.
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

/// Elevation failures used to just bubble up as an `anyhow::Error` from
/// `main`, which is invisible when the app was launched from a desktop icon
/// with no attached console. Logged to stderr, to a file under the app's
/// state dir (readable without privileges), and -- best effort -- as a
/// desktop notification, so a failure is never silent.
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

/// Mirrors `ip route get 1.1.1.1`'s choice of outgoing device -- the same
/// thing the kernel itself would pick to reach the internet right now --
/// skipping sing-box's own `tun0`.
pub fn default_interface() -> Option<String> {
    let output = Command::new("ip")
        .args(["-o", "route", "get", "1.1.1.1"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    // Example: "1.1.1.1 via 192.168.1.1 dev wlan0 src 192.168.1.42 uid 0"
    let mut parts = text.split_whitespace();
    while let Some(tok) = parts.next() {
        if tok == "dev"
            && let Some(dev) = parts.next()
            && !dev.starts_with("tun")
            && !dev.starts_with("wg")
        {
            return Some(dev.to_string());
        }
    }
    None
}

const SERVICE_NAME: &str = "diver-down.service";

fn systemd_unit_path() -> PathBuf {
    PathBuf::from("/etc/systemd/system").join(SERVICE_NAME)
}

/// Writes (or removes) a systemd service that starts the tunnel at boot,
/// waiting for real network connectivity first -- sing-box dials its
/// WireGuard endpoint exactly once at startup and never retries, so without
/// this a service started before the network link is up just runs all day
/// with a dead tunnel (see `launcher_script` below).
pub fn set_autostart(enable: bool, app_dir: &Path) -> Result<()> {
    if is_elevated() {
        bail!("autostart registration needs root; this should only be called after elevation");
    }

    let unit_path = systemd_unit_path();
    if enable {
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

/// Generated but currently unused directly by `set_autostart` (which runs
/// the main binary itself in `--tunnel-only` mode instead) -- kept as the
/// on-disk artifact some setups may want to inspect or call from their own
/// unit. Mirrors `tunnel-launcher.ps1`'s job: wait for real connectivity,
/// then hand off.
fn launcher_script() -> &'static str {
    "#!/bin/sh\n\
     # Generated by Diver Down. Waits for real network connectivity\n\
     # (not just an interface being 'up') before the service dials the VPN.\n\
     for i in $(seq 1 60); do\n\
     \tif timeout 2 sh -c 'echo > /dev/tcp/1.1.1.1/443' 2>/dev/null; then break; fi\n\
     \tsleep 3\n\
     done\n\
     exec \"$0\" --tunnel-only\n"
}

/// Tries Discord's usual Linux install locations: a plain `discord` on
/// `PATH` (covers the official .deb/.tar.gz and most distro packages),
/// then Flatpak, then Snap.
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
