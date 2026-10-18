//! Tunnel lifecycle: start, stop, restart, and the "started but broke
//! connectivity, roll it back" safety net. Shared between the GUI
//! (`gui.rs`) and the headless `--tunnel-only` entry point used by
//! autostart.

use crate::{platform, singbox};
use anyhow::{Result, bail};
use std::path::Path;
use std::time::Duration;

/// Result of trying to bring the tunnel up, distinguishing a clean failure
/// to start from the more alarming "it came up, then we had to tear it
/// back down because it broke the machine's internet" case.
pub enum StartOutcome {
    Running,
    AlreadyRunning,
    FailedToStart,
    RolledBack,
}

/// (Re)writes the sing-box config with the current default-route interface
/// baked into the "direct" outbound, so non-Discord traffic keeps escaping
/// the TUN after an adapter change (Ethernet <-> Wi-Fi) -- the same refresh
/// `tunnel-launcher.ps1` did on every launch.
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

/// Starts the tunnel, waits for the adapter, and verifies the machine is
/// still online -- rolling the tunnel straight back down if not. The TUN
/// takes over the default route, so a bad config doesn't just fail to help,
/// it can take the whole PC offline; this is what stops that from
/// happening silently.
pub fn start_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    if singbox::is_tunnel_running() {
        return Ok(StartOutcome::AlreadyRunning);
    }

    singbox::spawn_tunnel(app_dir)?;
    std::thread::sleep(Duration::from_secs(2));

    if singbox::is_tunnel_running() {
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

    if ok {
        singbox::stop_tunnel();
        on_progress("Tunnel rolled back.");
        return Ok(StartOutcome::RolledBack);
    }

    on_progress("Tunnel started.");
    Ok(StartOutcome::Running)
}

/// Always used after (re)writing config.json: a sing-box process already
/// running keeps using whatever config it loaded at launch, so a stale
/// process left over from a previous install/provider would silently keep
/// the old setup instead of the one just generated.
pub fn restart_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    singbox::stop_tunnel();
    singbox::reset_oversized_log(app_dir);
    start_tunnel(app_dir, on_progress)
}

/// Entry point for `--tunnel-only`: what the autostart service/task runs.
/// No GUI, no file picker -- just bring up whatever is already configured,
/// waiting for real network connectivity first since sing-box dials its
/// WireGuard endpoint exactly once at startup and never retries.
pub fn run_headless() -> Result<()> {
    if platform::is_elevated() {
        bail!("--tunnel-only must be run elevated (this is what the autostart entry does)");
    }

    let app_dir = platform::app_dir();
    if !singbox::config_path(&app_dir).is_file() {
        bail!(
            "no config.json in {} -- run the app normally and install a VPN config first",
            app_dir.display()
        );
    }

    // Never start a second instance: two sing-box processes sharing one
    // WireGuard key make the VPN server bounce the session between them.
    if singbox::is_tunnel_running() {
        return Ok(());
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    while platform::default_interface().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(3));
    }

    refresh_interface_binding(&app_dir)?;
    singbox::reset_oversized_log(&app_dir);

    // Supervised start: a link that flaps right at logon can still hand
    // sing-box a dead endpoint even after waiting for connectivity above,
    // and a tunnel that carries nothing is worse than no tunnel -- it looks
    // healthy from every angle except Discord's. Retry a few times instead
    // of leaving a zombie tunnel running all day.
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

        // Healthy: start the periodic self-healing check, then hand the
        // rest of the process lifetime over to sing-box.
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

/// How often the background health check below looks at the tunnel.
const HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Starts a background thread that periodically re-checks the tunnel after
/// it's already up -- not just at boot/install time. sing-box dials its
/// WireGuard endpoint exactly once and never retries, so a server-side
/// bounce, a long sleep/resume cycle, or a dead process hours into a
/// session would otherwise sit broken until someone notices and manually
/// restarts the app. Safe to call unconditionally (from both the headless
/// `--tunnel-only` entry point and the GUI): it's a no-op until a
/// `config.json` actually exists.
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
