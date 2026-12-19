//! Controla o ciclo de vida do túnel e desfaz alterações quando a conexão cai.

use crate::{config, platform, singbox};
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

    // Migra configurações antigas para nomes e API necessários à telemetria.
    if let Some(tun) = cfg["inbounds"]
        .as_array_mut()
        .and_then(|inbounds| inbounds.iter_mut().find(|inbound| inbound["type"] == "tun"))
    {
        tun["interface_name"] = serde_json::json!("diver-down");
    }
    cfg["experimental"]["clash_api"]["external_controller"] = serde_json::json!("127.0.0.1:19090");
    config::ensure_clash_api_secret(&mut cfg);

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
    #[cfg(target_os = "linux")]
    if !platform::is_elevated() {
        platform::log_event(
            "tunnel.helper.start",
            "delegating tunnel start to pkexec helper",
        );
        platform::run_linux_helper_action("start", app_dir)?;
        return Ok(if singbox::is_tunnel_running(app_dir) {
            StartOutcome::Running
        } else {
            StartOutcome::FailedToStart
        });
    }

    platform::log_event(
        "tunnel.start.request",
        format!("app_dir={}", app_dir.display()),
    );
    TUNNEL_ENABLED.store(true, Ordering::Relaxed);
    let config_path = singbox::config_path(app_dir);
    if !config_path.is_file() {
        let error = anyhow::anyhow!("config.json não existe em {}", config_path.display());
        platform::log_event("tunnel.start.blocked", error.to_string());
        return Err(error);
    }
    if singbox::is_tunnel_running(app_dir) {
        platform::log_event("tunnel.start.already_running", "sing-box already running");
        return Ok(StartOutcome::AlreadyRunning);
    }

    let progress = |message: &str| {
        platform::log_event("tunnel.progress", message);
        on_progress(message);
    };

    // O TUN do app está parado, então a rota detectada pertence à rede ativa.
    if let Err(error) = refresh_interface_binding(app_dir) {
        platform::log_event("tunnel.interface.error", error.to_string());
        return Err(error);
    }
    if let Err(error) = singbox::validate_config(app_dir) {
        platform::log_event("tunnel.start.invalid_config", error.to_string());
        return Err(error);
    }
    let mut child = match singbox::spawn_tunnel(app_dir) {
        Ok(child) => child,
        Err(error) => {
            platform::log_event("tunnel.spawn.error", error.to_string());
            return Err(error);
        }
    };
    std::thread::sleep(Duration::from_secs(2));

    if let Ok(Some(status)) = child.try_wait() {
        platform::log_event(
            "tunnel.process.exit",
            format!("pid={} status={status}", child.id()),
        );
    }

    if !singbox::is_tunnel_running(app_dir) {
        progress("Não foi possível iniciar o túnel.");
        platform::log_event("tunnel.start.failed", "sing-box exited during startup");
        log_singbox_tail(app_dir, "tunnel.start.failure_log");
        return Ok(StartOutcome::FailedToStart);
    }

    progress("Aguardando o adaptador do túnel...");
    if !singbox::wait_for_tun_adapter(app_dir, Duration::from_secs(40)) {
        progress("A interface TUN não foi criada pelo sing-box.");
        platform::log_event("tunnel.start.failed", "TUN interface was not created");
        log_singbox_tail(app_dir, "tunnel.tun_failure_log");
        singbox::stop_tunnel(app_dir);
        return Ok(StartOutcome::FailedToStart);
    }

    progress("Verificando a conectividade...");
    let mut ok = false;
    for attempt in 0..6 {
        let connectivity = singbox::connectivity_ok();
        platform::log_event(
            "tunnel.connectivity.check",
            format!("attempt={} ok={connectivity}", attempt + 1),
        );
        if connectivity {
            ok = true;
            break;
        }
        if !singbox::is_tunnel_running(app_dir) {
            platform::log_event(
                "tunnel.connectivity.stopped",
                "sing-box stopped during check",
            );
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
    }

    if !ok {
        #[cfg(target_os = "linux")]
        {
            let firewall_suspected = platform::firewall_likely_blocks_tun();
            platform::log_event(
                "tunnel.connectivity.diagnosis",
                format!(
                    "tun_present={} firewall_policy_drop_or_deny={firewall_suspected}",
                    platform::tun_interface().is_some()
                ),
            );
            platform::log_event("tunnel.network_snapshot", platform::network_snapshot());
            if firewall_suspected {
                progress("Conectividade bloqueada pela política do firewall na interface TUN.");
                platform::log_event(
                    "tunnel.rollback.reason",
                    "firewall policy appears to block traffic from diver-down",
                );
            } else {
                progress("Conectividade TCP falhou; consulte o diagnóstico de rede.");
            }
        }
        #[cfg(not(target_os = "linux"))]
        progress("A conectividade falhou; as alterações serão revertidas.");
        platform::log_event("tunnel.rollback", "connectivity check failed");
        log_singbox_tail(app_dir, "tunnel.rollback_log");
        singbox::stop_tunnel(app_dir);
        progress("As alterações foram revertidas.");
        return Ok(StartOutcome::RolledBack);
    }

    progress("Túnel iniciado.");
    platform::log_event("tunnel.started", "tunnel is running and connectivity is OK");
    Ok(StartOutcome::Running)
}

/// Reinicia o túnel para aplicar alterações no `config.json`.
pub fn restart_tunnel(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<StartOutcome> {
    platform::log_event("tunnel.restart", format!("app_dir={}", app_dir.display()));
    #[cfg(target_os = "linux")]
    stop_tunnel(app_dir);
    #[cfg(not(target_os = "linux"))]
    singbox::stop_tunnel(app_dir);
    singbox::reset_oversized_log(app_dir);
    start_tunnel(app_dir, on_progress)
}

/// Desliga o túnel por solicitação do usuário e impede que o monitor o reinicie.
pub fn stop_tunnel(app_dir: &Path) {
    #[cfg(target_os = "linux")]
    if !platform::is_elevated() {
        platform::log_event(
            "tunnel.helper.stop",
            "delegating tunnel stop to pkexec helper",
        );
        if let Err(error) = platform::run_linux_helper_action("stop", app_dir) {
            platform::log_event("tunnel.helper.stop.failed", error.to_string());
        }
        TUNNEL_ENABLED.store(false, Ordering::Relaxed);
        return;
    }

    platform::log_event("tunnel.stop.request", "user or lifecycle requested stop");
    TUNNEL_ENABLED.store(false, Ordering::Relaxed);
    singbox::stop_tunnel(app_dir);
    platform::log_event("tunnel.stopped", "stop request completed");
}

/// Inicia o túnel sem interface gráfica para o autostart.
pub fn run_headless() -> Result<()> {
    platform::log_event("tunnel.headless.begin", "headless tunnel startup requested");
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
    if singbox::is_tunnel_running(&app_dir) {
        platform::log_event(
            "tunnel.headless.already_running",
            "sing-box already running",
        );
        return Ok(());
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(180);
    while platform::default_interface().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(3));
    }

    refresh_interface_binding(&app_dir)?;
    singbox::reset_oversized_log(&app_dir);

    // Tenta novamente se a rede oscilar durante o login.
    for attempt in 0..4 {
        platform::log_event(
            "tunnel.headless.attempt",
            format!("attempt={}", attempt + 1),
        );
        let log_before = std::fs::metadata(singbox::log_path(&app_dir))
            .map(|m| m.len())
            .unwrap_or(0);
        let mut child = singbox::spawn_tunnel(&app_dir)?;
        std::thread::sleep(Duration::from_secs(20));

        if let Ok(Some(status)) = child.try_wait() {
            platform::log_event(
                "tunnel.headless.process_exit",
                format!("attempt={} status={status}", attempt + 1),
            );
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }

        if log_shows_dead_endpoint(&app_dir, log_before) {
            singbox::stop_tunnel(&app_dir);
            std::thread::sleep(Duration::from_secs(15));
            continue;
        }

        // O túnel está saudável; inicia o monitor em segundo plano.
        platform::log_event("tunnel.headless.started", "headless tunnel is running");
        spawn_health_monitor(app_dir.clone());
        let _ = child.wait();
        break;
    }
    Ok(())
}

fn log_singbox_tail(app_dir: &Path, event: &str) {
    let path = singbox::log_path(app_dir);
    let Ok(contents) = std::fs::read_to_string(&path) else {
        platform::log_event(event, format!("log_unavailable path={}", path.display()));
        return;
    };
    let tail_start = contents.len().saturating_sub(4096);
    let tail = String::from_utf8_lossy(&contents.as_bytes()[tail_start..]);
    platform::log_event(event, format!("path={} tail={tail}", path.display()));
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
const MAX_HEALTH_RESTART_FAILURES: u8 = 3;

/// Inicia o monitor que recupera o túnel após quedas ou suspensão do sistema.
pub fn spawn_health_monitor(app_dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        let mut consecutive_restart_failures = 0u8;
        loop {
            std::thread::sleep(HEALTH_CHECK_INTERVAL);

            if !singbox::config_path(&app_dir).is_file() {
                continue;
            }

            if !TUNNEL_ENABLED.load(Ordering::Relaxed) {
                continue;
            }

            let running = singbox::is_tunnel_running(&app_dir);
            // Não inicializa um túnel que o usuário não iniciou. Isso evita que
            // uma instalação sem config ou um processo encerrado cause ciclos
            // infinitos de alteração de rota a cada intervalo de saúde.
            if !running {
                platform::log_event(
                    "tunnel.health.skip",
                    "sing-box is not running; automatic restart not attempted",
                );
                continue;
            }

            if singbox::connectivity_ok() {
                consecutive_restart_failures = 0;
                continue;
            }

            #[cfg(target_os = "linux")]
            {
                let firewall_suspected = platform::firewall_likely_blocks_tun();
                platform::log_event(
                    "tunnel.health.diagnosis",
                    format!("firewall_policy_drop_or_deny={firewall_suspected}"),
                );
                platform::log_event(
                    "tunnel.health.network_snapshot",
                    platform::network_snapshot(),
                );
            }

            consecutive_restart_failures = consecutive_restart_failures.saturating_add(1);
            let message = format!(
                "health check failed (attempt {consecutive_restart_failures}/{MAX_HEALTH_RESTART_FAILURES}); restarting the tunnel"
            );
            platform::log_event("tunnel.health.restart", &message);
            log_health(&app_dir, &message);

            let outcome = restart_tunnel(&app_dir, |msg| log_health(&app_dir, msg));
            if matches!(
                outcome,
                Ok(StartOutcome::Running | StartOutcome::AlreadyRunning)
            ) {
                consecutive_restart_failures = 0;
                continue;
            }
            if consecutive_restart_failures >= MAX_HEALTH_RESTART_FAILURES {
                TUNNEL_ENABLED.store(false, Ordering::Relaxed);
                platform::log_event(
                    "tunnel.health.disabled",
                    "automatic restart disabled after repeated failures; start the tunnel manually after fixing the network",
                );
                log_health(
                    &app_dir,
                    "monitor disabled after repeated failures; automatic route changes stopped",
                );
            }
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
