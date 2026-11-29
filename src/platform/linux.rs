//! Implementação específica do Linux: elevação, systemd e rotas.

use anyhow::{Context, Result, bail};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Verifica se o processo está sendo executado como root.
pub fn is_elevated() -> bool {
    // geteuid apenas consulta o estado do processo.
    unsafe { libc_geteuid() == 0 }
}

unsafe extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}

/// Variáveis necessárias para exibir prompts no X11 ou Wayland.
const DISPLAY_ENV_VARS: &[&str] = &["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY"];

fn preserved_display_env() -> Vec<(String, String)> {
    DISPLAY_ENV_VARS
        .iter()
        .filter_map(|v| std::env::var(v).ok().map(|val| (v.to_string(), val)))
        .collect()
}

/// Retorna um comando de instalação adequado quando falta um agente Polkit.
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

/// Reinicia o aplicativo com privilégios de root.
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let display_env = preserved_display_env();

    match try_pkexec(&exe, &display_env) {
        Ok(true) => return Ok(()),
        Ok(false) => log_elevation_failure(
            "pkexec could not find a Polkit authentication agent; falling back to sudo.",
        ),
        Err(e) => return Err(e),
    }

    fallback_to_terminal_sudo(&exe, &display_env)
}

/// Inicia o `pkexec` e verifica se a autenticação foi concluída.
fn try_pkexec(exe: &Path, display_env: &[(String, String)]) -> Result<bool> {
    let mut cmd = Command::new("pkexec");
    for (k, v) in display_env {
        cmd.env(k, v);
    }
    let mut child = cmd.arg(exe).spawn().context("failed to spawn pkexec")?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);

    loop {
        if let Some(status) = child.try_wait().context("waiting on pkexec")? {
            if status.success() {
                return Ok(true);
            }
            if status.code() == Some(127) {
                return Ok(false);
            }
            bail!(
                "pkexec exited immediately with {status} (authentication likely failed or was cancelled)"
            );
        }
        if std::time::Instant::now() >= deadline {
            // Se continua ativo, o pkexec provavelmente entregou o processo ao root.
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Alternativa que solicita root por meio de um terminal e do `sudo`.
fn fallback_to_terminal_sudo(exe: &Path, display_env: &[(String, String)]) -> Result<()> {
    let env_prefix: String = display_env
        .iter()
        .map(|(k, v)| format!("{k}='{}' ", v.replace('\'', "'\\''")))
        .collect();

    if std::io::stdin().is_terminal() {
        let mut cmd = Command::new("sudo");
        for (k, v) in display_env {
            cmd.env(k, v);
        }
        cmd.arg("env");
        for (k, v) in display_env {
            cmd.arg(format!("{k}={v}"));
        }
        cmd.arg(exe)
            .spawn()
            .context("failed to launch sudo in the current terminal")?;
        return Ok(());
    }

    let terminal = [
        "x-terminal-emulator",
        "ghostty",
        "gnome-terminal",
        "konsole",
        "alacritty",
        "kitty",
        "xterm",
    ]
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

/// Registra falhas de elevação no console, em arquivo e nas notificações.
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

/// Encontra a interface da rota padrão sem filtrar nomes de adaptadores.
pub fn default_interface() -> Option<String> {
    let output = Command::new("ip")
        .args(["-o", "route", "show", "default"])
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
            if !dev.is_empty() {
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

/// Registra ou remove o serviço systemd do autostart.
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

/// Gera um script que aguarda a rede antes de iniciar o túnel.
fn launcher_script() -> &'static str {
    "#!/bin/sh\n\
     # Gerado pelo Diver Down. Aguarda a rede antes de iniciar o túnel.
     for i in $(seq 1 60); do\n\
     if timeout 2 getent hosts example.com >/dev/null 2>&1; then break; fi\n\
     \tsleep 3\n\
     done\n\
     exec \"$0\" --tunnel-only\n"
}

/// Tenta localizar e abrir uma instalação do Discord ou Equibop.
pub fn launch_discord() -> bool {
    for executable in ["discord", "Discord", "equibop", "Equibop"] {
        if which(executable) && Command::new(executable).spawn().is_ok() {
            return true;
        }
    }

    if which("flatpak") {
        for app_id in ["com.discordapp.Discord", "org.equicord.equibop"] {
            let installed = Command::new("flatpak")
                .args(["info", app_id])
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            if installed
                && Command::new("flatpak")
                    .args(["run", app_id])
                    .spawn()
                    .is_ok()
            {
                return true;
            }
        }
    }

    if which("snap")
        && Command::new("snap")
            .args(["run", "discord"])
            .spawn()
            .is_ok()
    {
        return true;
    }
    false
}
