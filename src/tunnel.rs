//! Controla o ciclo de vida do túnel e desfaz alterações quando a conexão cai.

use crate::{platform, singbox};
use anyhow::{Result, bail};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static TUNNEL_ENABLED: AtomicBool = AtomicBool::new(true);

/// Resultado de uma tentativa de inicialização do túnel.
pub enum StartOutcome {
    Running,
    AlreadyRunning,
    FailedToStart,
    RolledBack,
}

/// Atualiza a interface usada pelo tráfego que não é do Discord.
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

/// Inicia o túnel, aguarda o TUN e verifica a conectividade do sistema.
pub fn start_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    TUNNEL_ENABLED.store(true, Ordering::Relaxed);
    if singbox::is_tunnel_running() {
        return Ok(StartOutcome::AlreadyRunning);
    }

    // O TUN do app está parado, então a rota detectada pertence à rede ativa.
    refresh_interface_binding(app_dir)?;
    singbox::spawn_tunnel(app_dir)?;
    std::thread::sleep(Duration::from_secs(2));

    if !singbox::is_tunnel_running() {
        on_progress("Não foi possível iniciar o túnel.");
        return Ok(StartOutcome::FailedToStart);
    }

    on_progress("Aguardando o adaptador do túnel...");
    singbox::wait_for_tun_adapter(Duration::from_secs(40));

    on_progress("Verificando a conectividade...");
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
        on_progress("As alterações foram revertidas.");
        return Ok(StartOutcome::RolledBack);
    }

    on_progress("Túnel iniciado.");
    Ok(StartOutcome::Running)
}

/// Reinicia o túnel para aplicar alterações no `config.json`.
pub fn restart_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    singbox::stop_tunnel();
    singbox::reset_oversized_log(app_dir);
    start_tunnel(app_dir, on_progress)
}

/// Desliga o túnel por solicitação do usuário e impede que o monitor o reinicie.
pub fn stop_tunnel() {
    TUNNEL_ENABLED.store(false, Ordering::Relaxed);
    singbox::stop_tunnel();
}

/// Inicia o túnel sem interface gráfica para o autostart.
pub fn run_headless() -> Result<()> {
    TUNNEL_ENABLED.store(true, Ordering::Relaxed);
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

    // Evita duas instâncias disputando a mesma sessão WireGuard.
    if singbox::is_tunnel_running() {
        return Ok(());
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    while platform::default_interface().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(3));
    }

    refresh_interface_binding(&app_dir)?;
    singbox::reset_oversized_log(&app_dir);

    // Tenta novamente se a rede oscilar durante o login.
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

        // O túnel está saudável; inicia o monitor em segundo plano.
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

/// Intervalo entre verificações de saúde.
const HEALTH_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Inicia o monitor que recupera o túnel após quedas ou suspensão do sistema.
pub fn spawn_health_monitor(app_dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(HEALTH_CHECK_INTERVAL);

            if !singbox::config_path(&app_dir).is_file() {
                continue;
            }

            if !TUNNEL_ENABLED.load(Ordering::Relaxed) {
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
