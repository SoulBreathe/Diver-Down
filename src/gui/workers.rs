use crate::gui::state::Msg;
use crate::{config, platform, profiles, singbox, tunnel};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub fn run_stop_only(app_dir: PathBuf, tx: Sender<Msg>) {
    platform::log_event("gui.tunnel.stop", format!("app_dir={}", app_dir.display()));
    #[cfg(target_os = "linux")]
    let result = if !platform::is_elevated() {
        platform::run_linux_helper_action("stop", &app_dir)
    } else {
        tunnel::stop_tunnel(&app_dir);
        Ok(())
    };
    #[cfg(not(target_os = "linux"))]
    let result = {
        tunnel::stop_tunnel(&app_dir);
        Ok::<(), anyhow::Error>(())
    };
    let (ok, status) = match result {
        Ok(()) => (true, "Túnel desligado".to_string()),
        Err(error) => (false, format!("Não foi possível desligar o túnel: {error}")),
    };
    let _ = tx.send(Msg::Done {
        ok,
        status,
        color_is_green: false,
    });
}

pub fn run_set_autostart(app_dir: PathBuf, enabled: bool, tx: Sender<Msg>) {
    let error = platform::set_autostart(enabled, &app_dir)
        .err()
        .map(|error| error.to_string());
    let _ = tx.send(Msg::AutostartDone { enabled, error });
}

pub fn run_start_only(app_dir: PathBuf, tx: Sender<Msg>) {
    platform::log_event("gui.tunnel.start", format!("app_dir={}", app_dir.display()));
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    match tunnel::start_tunnel(&app_dir, send_progress) {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Túnel em execução".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel quebrou a conectividade - revertido".into(),
                color_is_green: false,
            });
        }
        Ok(tunnel::StartOutcome::FailedToStart) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar; consulte sing-box.log".into(),
                color_is_green: false,
            });
        }
        Err(error) => {
            platform::log_event("gui.tunnel.start.failed", error.to_string());
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível iniciar o túnel: {error}"),
                color_is_green: false,
            });
        }
    }
}

pub fn run_install(app_dir: PathBuf, conf_path: PathBuf, autostart: bool, tx: Sender<Msg>) {
    platform::log_event(
        "gui.install.begin",
        format!("config={} autostart={autostart}", conf_path.display()),
    );
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = singbox::ensure_singbox(&app_dir, send_progress) {
        platform::log_event(
            "gui.install.failed",
            format!("stage=ensure_singbox error={e}"),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Falha na configuração do sing-box: {e}"),
            color_is_green: false,
        });
        return;
    }

    if let Err(e) = singbox::ensure_wintun(&app_dir, send_progress) {
        platform::log_event(
            "gui.install.failed",
            format!("stage=ensure_wintun error={e}"),
        );
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Falha na configuração do wintun: {e}"),
            color_is_green: false,
        });
        return;
    }

    send_progress("Lendo a configuração da VPN...");
    let content = match std::fs::read_to_string(&conf_path) {
        Ok(c) => c,
        Err(e) => {
            platform::log_event("gui.install.failed", format!("stage=read_conf error={e}"));
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível ler o .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    let conf = match config::WireGuardConf::parse(&content) {
        Ok(c) => c,
        Err(e) => {
            platform::log_event("gui.install.failed", format!("stage=parse_conf error={e}"));
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Não foi possível processar o .conf: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    let profile_name = profiles::unique_name_for(&app_dir, &conf_path);
    let _ = profiles::save(&app_dir, &profile_name, &content);

    if let Err(err_msg) = write_and_validate_singbox(&app_dir, &conf) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: err_msg,
            color_is_green: false,
        });
        return;
    }

    send_progress("Iniciando túnel WireGuard...");
    let outcome = tunnel::restart_tunnel(&app_dir, send_progress);
    let tunnel_ok = matches!(
        outcome,
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning)
    );

    let _ = platform::set_autostart(autostart && tunnel_ok, &app_dir);

    match outcome {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            platform::log_event(
                "gui.install.success",
                "config.json created and tunnel started",
            );
            let _ = tx.send(Msg::Done {
                ok: true,
                status: "Túnel em execução".into(),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel interrompeu a conectividade — alterações revertidas".into(),
                color_is_green: false,
            });
        }
        Ok(tunnel::StartOutcome::FailedToStart) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar; consulte sing-box.log".into(),
                color_is_green: false,
            });
        }
        Err(error) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("Falha ao iniciar o túnel: {error}"),
                color_is_green: false,
            });
        }
    }
}

pub fn run_switch_profile(app_dir: PathBuf, name: String, autostart: bool, tx: Sender<Msg>) {
    let send_progress = |s: &str| {
        let _ = tx.send(Msg::Progress(s.to_string()));
    };

    if let Err(e) = profiles::set_active(&app_dir, &name) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: format!("Não foi possível mudar de perfil: {e}"),
            color_is_green: false,
        });
        return;
    }

    let content = match profiles::read(&app_dir, &name) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: e.to_string(),
                color_is_green: false,
            });
            return;
        }
    };

    let conf = match config::WireGuardConf::parse(&content) {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: format!("O perfil salvo '{name}' não é mais válido: {e}"),
                color_is_green: false,
            });
            return;
        }
    };

    if let Err(err_msg) = write_and_validate_singbox(&app_dir, &conf) {
        let _ = tx.send(Msg::Done {
            ok: false,
            status: err_msg,
            color_is_green: false,
        });
        return;
    }

    let outcome = tunnel::restart_tunnel(&app_dir, send_progress);
    let tunnel_ok = matches!(
        outcome,
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning)
    );
    if autostart && tunnel_ok {
        let _ = platform::set_autostart(true, &app_dir);
    }

    match outcome {
        Ok(tunnel::StartOutcome::Running) | Ok(tunnel::StartOutcome::AlreadyRunning) => {
            let _ = tx.send(Msg::Done {
                ok: true,
                status: format!("Mudou para '{name}' — túnel em execução"),
                color_is_green: true,
            });
        }
        Ok(tunnel::StartOutcome::RolledBack) => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel quebrou a conectividade - revertido".into(),
                color_is_green: false,
            });
        }
        _ => {
            let _ = tx.send(Msg::Done {
                ok: false,
                status: "O túnel falhou ao iniciar".into(),
                color_is_green: false,
            });
        }
    }
}

fn write_and_validate_singbox(
    app_dir: &PathBuf,
    conf: &config::WireGuardConf,
) -> Result<(), String> {
    let iface = platform::default_interface();
    let json_cfg = config::build_singbox_config(conf, iface.as_deref())
        .map_err(|e| format!("Não foi possível construir a configuração: {e}"))?;

    std::fs::create_dir_all(app_dir)
        .map_err(|e| format!("Não foi possível criar o diretório do app: {e}"))?;
    platform::secure_directory(app_dir)
        .map_err(|e| format!("Não foi possível proteger o diretório do app: {e}"))?;

    let config_path = singbox::config_path(app_dir);
    let serialized = serde_json::to_string_pretty(&json_cfg)
        .map_err(|e| format!("Não foi possível serializar o config.json: {e}"))?;

    std::fs::write(&config_path, serialized)
        .map_err(|e| format!("Não foi possível escrever o config.json: {e}"))?;
    platform::secure_file(&config_path)
        .map_err(|e| format!("Não foi possível proteger o config.json: {e}"))?;

    singbox::validate_config(app_dir)
        .map_err(|e| format!("O sing-box rejeitou a configuração: {e}"))?;

    Ok(())
}
