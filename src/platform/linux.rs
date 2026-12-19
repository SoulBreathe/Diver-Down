//! Implementação específica do Linux: elevação, systemd e rotas.

use anyhow::{Context, Result, bail};

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
const DISPLAY_ENV_VARS: &[&str] = &[
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

fn preserved_display_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = DISPLAY_ENV_VARS
        .iter()
        .filter_map(|v| std::env::var(v).ok().map(|val| (v.to_string(), val)))
        .collect();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        env.retain(|(key, _)| key != "GDK_BACKEND");
        env.push(("GDK_BACKEND".to_string(), "wayland,x11".to_string()));
    }
    env
}

/// Copia o AppImage para fora do mount FUSE antes de entregá-lo ao root.
fn elevated_executable(exe: &Path) -> Result<PathBuf> {
    let private_dir = std::env::temp_dir().join("diver-down-elevated");
    let destination = private_dir.join("diver-down");
    let running_from_appimage =
        std::env::var_os("APPIMAGE").is_some() || exe.starts_with("/tmp/.mount_");
    if !running_from_appimage || exe == destination {
        return Ok(exe.to_path_buf());
    }

    if private_dir.is_file() {
        let _ = std::fs::remove_file(&private_dir);
    }
    std::fs::create_dir_all(&private_dir)
        .with_context(|| format!("creating {}", private_dir.display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&private_dir, std::fs::Permissions::from_mode(0o700))?;
    }
    if let Ok(entries) = std::fs::read_dir(&private_dir) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(".diver-down-")
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let staging = private_dir.join(format!(
        ".diver-down-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));

    let result = (|| {
        let mut source = std::fs::File::open(exe)
            .with_context(|| format!("opening AppImage executable {}", exe.display()))?;
        let mut temporary = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&staging)
            .with_context(|| format!("creating {}", staging.display()))?;
        std::io::copy(&mut source, &mut temporary)
            .with_context(|| format!("copying AppImage executable to {}", staging.display()))?;

        use std::os::unix::fs::PermissionsExt;
        temporary
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .with_context(|| format!("setting permissions on {}", staging.display()))?;
        drop(temporary);

        std::fs::rename(&staging, &destination).with_context(|| {
            format!(
                "publishing elevated executable at {}",
                destination.display()
            )
        })?;
        Ok::<(), anyhow::Error>(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    result.map(|()| destination)
}

/// Executa uma ação privilegiada do próprio binário sob demanda.
pub fn run_linux_helper_action(action: &str, app_dir: &Path) -> Result<()> {
    const ACTIONS: &[&str] = &[
        "start",
        "stop",
        "restart",
        "autostart-enable",
        "autostart-disable",
    ];
    if !ACTIONS.contains(&action) {
        bail!("ação do helper Linux inválida: {action}");
    }
    if !app_dir.is_absolute() || !app_dir.is_dir() {
        bail!("--app-dir precisa ser um diretório absoluto existente");
    }

    let current_exe = std::env::current_exe().context("could not find my own executable path")?;
    let exe = elevated_executable(&current_exe)?;
    let display_env = preserved_display_env();
    let helper_args = vec![
        "--linux-helper".to_string(),
        action.to_string(),
        "--app-dir".to_string(),
        app_dir.to_string_lossy().into_owned(),
    ];
    match try_pkexec(&exe, &display_env, &helper_args)? {
        true => Ok(()),
        false => bail!("Nenhum agente Polkit gráfico foi encontrado; execute a ação com sudo."),
    }
}

/// Valida argumentos e executa uma ação privilegiada do helper Linux.
pub fn run_linux_helper(args: &[String]) -> Result<()> {
    if !is_elevated() {
        bail!("--linux-helper precisa ser executado com privilégios elevados");
    }
    let action = args.first().context("ação do helper Linux ausente")?;
    let mut app_dir = None;
    let mut index = 1;
    while index < args.len() {
        if args[index] != "--app-dir" || index + 1 >= args.len() || app_dir.is_some() {
            bail!("argumentos do helper Linux inválidos");
        }
        app_dir = Some(PathBuf::from(&args[index + 1]));
        index += 2;
    }
    if !matches!(action.as_str(), "autostart-disable") && app_dir.is_none() {
        bail!("a ação do helper Linux exige --app-dir");
    }
    let app_dir = app_dir.unwrap_or_else(super::app_dir);
    if !app_dir.is_absolute() || !app_dir.is_dir() {
        bail!("--app-dir precisa ser um diretório absoluto existente");
    }

    match action.as_str() {
        "start" => match crate::tunnel::start_tunnel(&app_dir, |_| {})? {
            crate::tunnel::StartOutcome::Running | crate::tunnel::StartOutcome::AlreadyRunning => {
                Ok(())
            }
            crate::tunnel::StartOutcome::RolledBack => {
                bail!("o túnel foi revertido após falha de conectividade")
            }
            crate::tunnel::StartOutcome::FailedToStart => bail!("sing-box não iniciou"),
        },
        "stop" => {
            crate::tunnel::stop_tunnel(&app_dir);
            Ok(())
        }
        "restart" => match crate::tunnel::restart_tunnel(&app_dir, |_| {})? {
            crate::tunnel::StartOutcome::Running | crate::tunnel::StartOutcome::AlreadyRunning => {
                Ok(())
            }
            crate::tunnel::StartOutcome::RolledBack => {
                bail!("o túnel foi revertido após falha de conectividade")
            }
            crate::tunnel::StartOutcome::FailedToStart => bail!("sing-box não iniciou"),
        },
        "autostart-enable" => set_autostart_impl(true, &app_dir),
        "autostart-disable" => set_autostart_impl(false, &app_dir),
        _ => bail!("ação do helper Linux inválida: {action}"),
    }
}

/// Inicia o `pkexec` e verifica se a autenticação foi concluída.
fn try_pkexec(
    exe: &Path,
    display_env: &[(String, String)],
    remaining_args: &[String],
) -> Result<bool> {
    let mut cmd = Command::new("pkexec");
    cmd.arg("env");
    for (k, v) in display_env {
        cmd.arg(format!("{k}={v}"));
    }
    let mut child = cmd
        .arg(exe)
        .args(remaining_args)
        .spawn()
        .context("failed to spawn pkexec")?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);

    loop {
        if let Some(status) = child.try_wait().context("waiting on pkexec")? {
            if status.success() {
                super::log_event(
                    "linux.elevation.pkexec.ok",
                    "pkexec child completed successfully",
                );
                return Ok(true);
            }
            if status.code() == Some(127) {
                super::log_event(
                    "linux.elevation.pkexec.no_agent",
                    "pkexec exited with status 127",
                );
                return Ok(false);
            }
            if status.code() == Some(126) {
                bail!(
                    "Autenticação cancelada ou execução privilegiada recusada pelo Polkit (status 126)"
                );
            }
            super::log_event("linux.elevation.pkexec.failed", format!("status={status}"));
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

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
        .unwrap_or(false)
}

/// Retorna um snapshot das interfaces, rotas, regras e firewall Linux.
pub fn network_snapshot() -> String {
    let commands: &[(&str, &[&str])] = &[
        ("link", &["-details", "link", "show"]),
        ("route", &["-details", "route", "show", "table", "all"]),
        ("rule", &["-details", "rule", "show"]),
    ];
    let mut snapshot = String::new();
    for (label, args) in commands {
        match Command::new("ip").args(*args).output() {
            Ok(output) => {
                snapshot.push_str(&format!(
                    "{label}: {}\n",
                    String::from_utf8_lossy(&output.stdout)
                ));
                if !output.stderr.is_empty() {
                    snapshot.push_str(&format!(
                        "{label}_stderr: {}\n",
                        String::from_utf8_lossy(&output.stderr)
                    ));
                }
            }
            Err(error) => snapshot.push_str(&format!("{label}_error: {error}\n")),
        }
    }
    snapshot.push_str("firewall:\n");
    snapshot.push_str(&firewall_snapshot());
    snapshot
}

/// Inspeciona apenas ferramentas disponíveis, sem alterar regras do sistema.
/// O resultado é limitado para evitar que o events.log cresça sem controle.
pub fn firewall_snapshot() -> String {
    let probes: &[(&str, &[&str])] = &[
        ("ufw", &["status", "verbose"]),
        ("firewall-cmd", &["--state"]),
        ("nft", &["list", "ruleset"]),
        ("iptables", &["-S"]),
    ];
    let mut snapshot = String::new();
    for (program, args) in probes {
        if !which(program) {
            continue;
        }
        match Command::new(program).args(*args).output() {
            Ok(output) => {
                snapshot.push_str(&format!(
                    "{program}: status={} output={}\n",
                    output.status,
                    String::from_utf8_lossy(&output.stdout)
                ));
                if !output.stderr.is_empty() {
                    snapshot.push_str(&format!(
                        "{program}_stderr={}\n",
                        String::from_utf8_lossy(&output.stderr)
                    ));
                }
            }
            Err(error) => snapshot.push_str(&format!("{program}_error={error}\n")),
        }
    }
    if snapshot.is_empty() {
        snapshot.push_str("no supported firewall command found\n");
    }
    snapshot.chars().take(12_000).collect()
}

/// Indica somente políticas explicitamente incompatíveis com tráfego pela TUN.
pub fn firewall_likely_blocks_tun() -> bool {
    let snapshot = firewall_snapshot().to_ascii_lowercase();
    snapshot.contains("policy drop")
        || snapshot.contains("policy reject")
        || snapshot.contains("deny (routed)")
        || snapshot.contains("default: deny (routed)")
        || snapshot.contains("iifname \\\"diver-down\\\" drop")
        || snapshot.contains("iif diver-down drop")
}

/// Retorna o nome fixo da interface TUN criada pelo sing-box quando ela existe.
pub fn tun_interface() -> Option<String> {
    let interface = "diver-down";
    let output = Command::new("ip")
        .args(["link", "show", "dev", interface])
        .output()
        .ok()?;
    if output.status.success() {
        Some(interface.to_string())
    } else {
        None
    }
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

/// Retorna se o serviço systemd do aplicativo está habilitado.
pub fn autostart_enabled() -> bool {
    Command::new("systemctl")
        .args(["is-enabled", "--quiet", SERVICE_NAME])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Registra ou remove o serviço systemd do autostart.
pub fn set_autostart(enable: bool, app_dir: &Path) -> Result<()> {
    if !is_elevated() {
        return run_linux_helper_action(
            if enable {
                "autostart-enable"
            } else {
                "autostart-disable"
            },
            app_dir,
        );
    }
    set_autostart_impl(enable, app_dir)
}

fn set_autostart_impl(enable: bool, app_dir: &Path) -> Result<()> {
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
    let exe = systemd_quote(&exe);
    let app_dir = systemd_quote(app_dir);

    let unit = format!(
        "[Unit]\n\
         Description=Diver Down (Discord-only WireGuard split tunnel)\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         Environment=DIVER_DOWN_DIR={app_dir}\n\
         ExecStart={exe} --linux-helper start --app-dir {app_dir}\n\
         WorkingDirectory={app_dir}\n\
         Restart=on-failure\n\
         RestartSec=5\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        exe = exe,
        app_dir = app_dir,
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

fn systemd_quote(path: &Path) -> String {
    format!(
        "\"{}\"",
        path.display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
    )
}

#[derive(Debug)]
struct TargetUser {
    uid: String,
    username: String,
    home: PathBuf,
    shell: String,
}

fn target_user() -> Option<TargetUser> {
    let identity = if is_elevated() {
        std::env::var("PKEXEC_UID")
            .ok()
            .filter(|uid| uid != "0")
            .or_else(|| std::env::var("SUDO_UID").ok().filter(|uid| uid != "0"))
            .or_else(|| std::env::var("SUDO_USER").ok())
    } else {
        std::env::var("USER")
            .ok()
            .or_else(|| std::env::var("USERNAME").ok())
    }?;

    let record = Command::new("getent")
        .args(["passwd", &identity])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let record = String::from_utf8_lossy(&record.stdout);
    let fields: Vec<_> = record.trim().split(':').collect();
    if fields.len() < 7 {
        return None;
    }
    let username = fields[0].to_string();
    let uid = fields[2].to_string();
    let home = PathBuf::from(fields[5]);
    if username.is_empty() || uid.is_empty() || !home.is_absolute() {
        return None;
    }
    Some(TargetUser {
        uid,
        username,
        home,
        shell: if fields[6].is_empty() {
            "/bin/sh".to_string()
        } else {
            fields[6].to_string()
        },
    })
}

fn client_candidates(client: super::Client) -> &'static [&'static str] {
    match client {
        super::Client::Discord => &[
            "discord-phoenix",
            "DiscordDevelopment",
            "discord",
            "/usr/bin/discord",
            "/usr/share/discord/discord",
            "/opt/discord/Discord",
            "Discord",
        ],
        super::Client::Equibop => &[
            "equibop",
            "/usr/bin/equibop",
            "/usr/lib/equibop/equibop",
            "/opt/Equibop/equibop",
            "Equibop",
        ],
    }
}

fn user_path(user: &TargetUser) -> String {
    // Inclui locais nativos e instalações do usuário sem depender do PATH do
    // root, que costuma ser diferente depois do pkexec.
    format!(
        "{}/.local/bin:{}/.nix-profile/bin:/run/current-system/sw/bin:/usr/local/bin:/usr/bin:/bin:/usr/local/sbin:/usr/sbin:/sbin",
        user.home.display(),
        user.home.display()
    )
}

fn resolve_candidate(candidate: &str, user: &TargetUser) -> Option<PathBuf> {
    let path = Path::new(candidate);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }

    let local_candidates = [
        user.home.join(".local/share/discord-phoenix/bin"),
        user.home.join(".local/share/discord-phoenix"),
    ];
    if let Some(path) = local_candidates
        .into_iter()
        .map(|directory| directory.join(candidate))
        .find(|path| path.is_file())
    {
        return Some(path);
    }

    let path_env = std::ffi::OsString::from(user_path(user));
    std::env::split_paths(&path_env)
        .map(|directory| directory.join(candidate))
        .find(|path| path.is_file())
}

fn client_log_path(client: super::Client) -> PathBuf {
    let name = match client {
        super::Client::Discord => "discord",
        super::Client::Equibop => "equibop",
    };
    super::app_dir().join(format!("client-{name}.log"))
}

fn log_tail(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return "(log indisponível)".to_string();
    };
    let start = bytes.len().saturating_sub(4096);
    String::from_utf8_lossy(&bytes[start..]).replace('\n', "\\n")
}

fn stop_existing_client(user: &TargetUser, client: super::Client) {
    let pattern = match client {
        // -f também cobre wrappers do Nix, cujo `comm` pode aparecer truncado
        // como `.Discord-wrappe` ou `.equibop-wrappe`.
        super::Client::Discord => "discord|discord-phoenix",
        super::Client::Equibop => "equibop",
    };
    let terminated = Command::new("pkill")
        .args(["-u", &user.username, "-f", "-i", "--", pattern])
        .status()
        .is_ok_and(|status| status.success());

    super::log_event(
        "linux.client.kill_existing",
        format!(
            "client={client:?} username={} pattern={pattern} terminated={terminated}",
            user.username
        ),
    );
    if terminated {
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Abre o cliente selecionado como o usuário da sessão gráfica.
pub fn launch_client(client: super::Client) -> bool {
    super::log_event("linux.client.begin", format!("client={client:?}"));
    let Some(user) = target_user() else {
        super::log_event(
            "linux.client.user_error",
            "could not resolve graphical session user",
        );
        return false;
    };
    stop_existing_client(&user, client);

    for candidate in client_candidates(client) {
        let Some(path) = resolve_candidate(candidate, &user) else {
            super::log_event(
                "linux.client.native_candidate",
                format!("client={client:?} executable={candidate} available=false"),
            );
            continue;
        };
        super::log_event(
            "linux.client.native_candidate",
            format!("client={client:?} executable={candidate} available=true"),
        );
        match spawn_desktop_command(&path, &[], client, &user) {
            Ok(child) => {
                super::log_event(
                    "linux.client.native_started",
                    format!("executable={} pid={}", path.display(), child.id()),
                );
                return true;
            }
            Err(error) => super::log_event(
                "linux.client.native_error",
                format!("executable={} error={error}", path.display()),
            ),
        }
    }

    if which("flatpak") {
        let app_ids: &[&str] = match client {
            super::Client::Discord => &[
                "com.discordapp.Discord",
                "com.discordapp.DiscordDevelopment",
                "com.discordapp.DiscordCanary",
            ],
            super::Client::Equibop => &["org.equicord.equibop", "io.github.equicord.equibop"],
        };
        let flatpak = PathBuf::from("/usr/bin/flatpak");
        for app_id in app_ids {
            let installed = Command::new("flatpak")
                .args(["info", app_id])
                .status()
                .map(|status| status.success())
                .unwrap_or(false);
            super::log_event(
                "linux.client.flatpak_candidate",
                format!("client={client:?} app_id={app_id} installed={installed}"),
            );
            if !installed {
                continue;
            }
            match spawn_desktop_command(&flatpak, &["run", app_id], client, &user) {
                Ok(child) => {
                    super::log_event(
                        "linux.client.flatpak_started",
                        format!("app_id={app_id} pid={}", child.id()),
                    );
                    return true;
                }
                Err(error) => super::log_event(
                    "linux.client.flatpak_error",
                    format!("app_id={app_id} error={error}"),
                ),
            }
        }
    }

    let snap_available = matches!(client, super::Client::Discord) && which("snap");
    super::log_event(
        "linux.client.snap_candidate",
        format!("client={client:?} available={snap_available}"),
    );
    if snap_available {
        let snap = PathBuf::from("/usr/bin/snap");
        match spawn_desktop_command(&snap, &["run", "discord"], client, &user) {
            Ok(child) => {
                super::log_event("linux.client.snap_started", format!("pid={}", child.id()));
                return true;
            }
            Err(error) => super::log_event("linux.client.snap_error", error.to_string()),
        }
    }
    false
}

fn spawn_desktop_command(
    executable: &Path,
    args: &[&str],
    client: super::Client,
    user: &TargetUser,
) -> std::io::Result<Child> {
    super::log_event(
        "linux.client.command_path",
        format!(
            "requested={} resolved={}",
            executable.display(),
            executable.display()
        ),
    );
    let log_path = client_log_path(client);
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    super::secure_file(&log_path)?;
    let error_log = log.try_clone()?;
    let runtime_dir = format!("/run/user/{}", user.uid);
    let dbus = format!("unix:path={runtime_dir}/bus");
    let display_env: Vec<(String, String)> = preserved_display_env()
        .into_iter()
        .filter(|(key, _)| key != "XDG_RUNTIME_DIR" && key != "DBUS_SESSION_BUS_ADDRESS")
        .collect();
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "wayland".to_string()
        } else {
            "x11".to_string()
        }
    });
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();

    super::log_event(
        "linux.client.user_switch",
        format!(
            "uid={} username={} gid_from_login=true home={} shell={} runtime={} env=HOME,USER,LOGNAME,SHELL,PATH,XDG_RUNTIME_DIR,DBUS_SESSION_BUS_ADDRESS,DISPLAY,WAYLAND_DISPLAY,XAUTHORITY",
            user.uid,
            user.username,
            user.home.display(),
            user.shell,
            runtime_dir
        ),
    );

    let mut command;
    if !is_elevated() {
        // A GUI não-elevada já pertence ao usuário da sessão. Preservar o
        // ambiente é essencial para Wayland, D-Bus e instalações do usuário.
        command = Command::new(executable);
        command
            .args(args)
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(error_log))
            .stdin(Stdio::null());
    } else {
        if !which("runuser") {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "runuser is required to launch a graphical client as the session user",
            ));
        }

        // O runuser faz a transição de uid/gid/initgroups. O env -i impede que o
        // HOME e as credenciais de root do pkexec vazem para o Electron.
        command = Command::new("runuser");
        command
            .args(["--user", &user.username, "--", "env", "-i"])
            .env("PATH", user_path(user))
            .arg(format!("HOME={}", user.home.display()))
            .arg(format!("USER={}", user.username))
            .arg(format!("LOGNAME={}", user.username))
            .arg(format!("SHELL={}", user.shell))
            .arg(format!("XDG_RUNTIME_DIR={runtime_dir}"))
            .arg(format!("DBUS_SESSION_BUS_ADDRESS={dbus}"))
            .arg(format!("XDG_SESSION_TYPE={session_type}"))
            .arg(format!("XDG_CURRENT_DESKTOP={desktop}"))
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(error_log))
            .stdin(Stdio::null());
        for (key, value) in display_env {
            command.arg(format!("{key}={value}"));
        }
        command.arg("setsid").arg("--").arg(executable).args(args);
    }

    let mut child = command.spawn()?;
    std::thread::sleep(Duration::from_secs(2));
    if let Some(status) = child.try_wait()? {
        super::log_event(
            "linux.client.exited_early",
            format!(
                "client={client:?} status={status} log={} tail={}",
                log_path.display(),
                log_tail(&log_path)
            ),
        );
        return Err(std::io::Error::other(format!(
            "cliente encerrou durante a inicialização ({status}); veja {}",
            log_path.display()
        )));
    }
    Ok(child)
}
