//! Manages the VPN tunnel lifecycle.
//!
//! Handles starting, stopping, and restarting the tunnel, along with a safety
//! net that rolls back the tunnel if it breaks system connectivity. This logic
//! is shared between the GUI and the headless autostart entry point.

use crate::{platform, singbox};
use anyhow::{Result, bail};
use std::path::Path;
use std::time::Duration;

/// Represents the result of a tunnel start attempt, distinguishing between
/// success, existing instances, initialization failures, and safety rollbacks.
pub enum StartOutcome {
    Running,
    AlreadyRunning,
    FailedToStart,
    RolledBack,
}

/// Updates `config.json` with the current default network interface.
/// This ensures non-Discord traffic continues to route outside the TUN adapter
/// even if the active physical network interface changes (e.g., Ethernet to Wi-Fi).
pub fn refresh_interface_binding(app_dir: &Path) -> Result<()> {
    let config_path = singbox::config_path(app_dir);
    if !config_path.is_file() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&config_path)?;
    let mut cfg: serde_json::Value = serde_json::from_str(&text)?;
    if let Some(iface) = platform::default_interface()
        && let Some(direct) = cfg["outbounds"]
            .as_array_mut()
            .and_then(|outs| outs.iter_mut().find(|o| o["tag"] == "direct"))
    {
        direct["bind_interface"] = serde_json::json!(iface);
    }
    std::fs::write(&config_path, serde_json::to_string_pretty(&cfg)?)?;
    Ok(())
}

/// Starts the tunnel, waits for the TUN adapter to initialize, and verifies
/// system connectivity. If the tunnel breaks global internet access, it is
/// immediately stopped and rolled back to preserve the host's connection.
pub fn start_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    if singbox::is_tunnel_running() {
        return Ok(StartOutcome::AlreadyRunning);
    }

    singbox::spawn_tunnel(app_dir)?;
    std::thread::sleep(Duration::from_secs(2));

    if !singbox::is_tunnel_running() {
        on_progress("Tunnel failed to start.");
        return Ok(StartOutcome::FailedToStart);
    }

    on_progress("Waiting for the tunnel adapter...");
    singbox::wait_for_tun_adapter(Duration::from_secs(40));

    on_progress("Verifying connectivity...");
    let mut ok = false;
    for _ in 0..6 {
        if singbox::connectivity_ok() {
            ok = true;
            break;
        }
        if !singbox::is_tunnel_running() {
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
    }

    if !ok {
        singbox::stop_tunnel();
        on_progress("Tunnel rolled back.");
        return Ok(StartOutcome::RolledBack);
    }

    on_progress("Tunnel started.");
    Ok(StartOutcome::Running)
}

/// Restarts the tunnel to apply configuration changes.
/// Required because an existing sing-box process will not dynamically reload
/// modifications made to `config.json`.
pub fn restart_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    singbox::stop_tunnel();
    singbox::reset_oversized_log(app_dir);
    start_tunnel(app_dir, on_progress)
}

/// Headless entry point used by autostart services/tasks.
/// Waits for network connectivity before bringing up the configured tunnel.
pub fn run_headless() -> Result<()> {
    if !platform::is_elevated() {
        bail!("--tunnel-only must be run elevated (this is what the autostart entry does)");
    }

    let app_dir = platform::app_dir();
    if !singbox::config_path(&app_dir).is_file() {
        bail!(
            "no config.json in {} -- run the app normally and install a VPN config first",
            app_dir.display()
        );
    }

    // Prevent concurrent instances to avoid WireGuard session bouncing.
    if singbox::is_tunnel_running() {
        return Ok(());
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    while platform::default_interface().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(3));
    }

    refresh_interface_binding(&app_dir)?;
    singbox::reset_oversized_log(&app_dir);

    // Supervised start: network links flapping at logon can result in a dead
    // endpoint. We retry the start process if early logs indicate a connection failure.
    for _attempt in 0..4 {
        let log_before = std::fs::metadata(singbox::log_path(&app_dir))
            .map(|m| m.len())
            .unwrap_or(0);
        let mut child = singbox::spawn_tunnel(&app_dir)?;
        std::thread::sleep(Duration::from_secs(20));

        if let Ok(Some(_)) = child.try_wait() {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }

        if log_shows_dead_endpoint(&app_dir, log_before) {
            singbox::stop_tunnel();
            std::thread::sleep(Duration::from_secs(15));
            continue;
        }

        // Tunnel is healthy. Start the background monitor and transfer supervision.
        spawn_health_monitor(app_dir.clone());
        let _ = child.wait();
        break;
    }
    Ok(())
}

fn log_shows_dead_endpoint(app_dir: &Path, offset: u64) -> bool {
    let Ok(text) = std::fs::read_to_string(singbox::log_path(app_dir)) else {
        return false;
    };
    let appended = text.as_bytes().get(offset as usize..).unwrap_or(&[]);
    let appended = String::from_utf8_lossy(appended);
    appended.contains("endpoint/wireguard") && appended.contains("connect to server")
        || appended.contains("network: missing default interface")
}

/// The interval between background health checks.
const HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Spawns a background watchdog thread that periodically verifies tunnel health.
/// Since sing-box does not retry failed WireGuard handshakes after initialization,
/// this ensures the tunnel recovers from connection drops or system sleep cycles.
/// Safe to call unconditionally; it remains idle until a configuration exists.
pub fn spawn_health_monitor(app_dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(HEALTH_CHECK_INTERVAL);

            if !singbox::config_path(&app_dir).is_file() {
                continue;
            }

            let running = singbox::is_tunnel_running();
            let healthy = running && singbox::connectivity_ok();
            if healthy {
                continue;
            }

            log_health(
                &app_dir,
                &format!("health check failed (tunnel_running={running}); restarting the tunnel"),
            );

            let _ = refresh_interface_binding(&app_dir);
            let _ = restart_tunnel(&app_dir, |msg| log_health(&app_dir, msg));
        }
    });
}

fn log_health(app_dir: &Path, msg: &str) {
    eprintln!("[diver-down] health: {msg}");
    let log_path = app_dir.join("health.log");
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        use std::io::Write;
        let _ = writeln!(f, "[{timestamp}] {msg}");
    }
}
