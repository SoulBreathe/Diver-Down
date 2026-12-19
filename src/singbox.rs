//! Baixa, inicia e monitora o processo do sing-box.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

/// Versão fixa compatível com a configuração gerada.
const SINGBOX_VERSION: &str = "1.12.0";
const MIN_VERSION: (u32, u32, u32) = (1, 12, 0);
#[cfg(target_os = "windows")]
const WINTUN_SHA256: &str = "07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51";

fn singbox_bin_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "sing-box.exe"
    } else {
        "sing-box"
    }
}

pub fn singbox_path(app_dir: &Path) -> PathBuf {
    app_dir.join(singbox_bin_name())
}

pub fn config_path(app_dir: &Path) -> PathBuf {
    app_dir.join("config.json")
}

pub fn log_path(app_dir: &Path) -> PathBuf {
    app_dir.join("sing-box.log")
}

fn pid_path(app_dir: &Path) -> PathBuf {
    app_dir.join("sing-box.pid")
}

fn read_pid(app_dir: &Path) -> Option<u32> {
    std::fs::read_to_string(pid_path(app_dir))
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let digits: Vec<u32> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    if digits.len() >= 3 {
        Some((digits[0], digits[1], digits[2]))
    } else {
        None
    }
}

fn installed_version(exe: &Path) -> Option<(u32, u32, u32)> {
    let out = std::process::Command::new(exe)
        .arg("version")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first_line = text.lines().next()?;
    parse_version(first_line)
}

fn github_asset() -> Option<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some((
            "sing-box-1.12.0-windows-amd64.zip",
            "49a5b90b390974a87b4660308446dfd9630f60ac655f76383abbd5f0994b09b3",
        )),
        ("windows", "aarch64") => Some((
            "sing-box-1.12.0-windows-arm64.zip",
            "b41c7322e2f3fb0e2ad2ff60db577fcf28dd05a58f7f33456ec1be4ae0540693",
        )),
        ("linux", "x86_64") => Some((
            "sing-box-1.12.0-linux-amd64.tar.gz",
            "f59b1253ae0143997cb46915af30d14a33431dcbd7e39edacfcde8d73050faaf",
        )),
        ("linux", "aarch64") => Some((
            "sing-box-1.12.0-linux-arm64.tar.gz",
            "90e8b40320971db689b789ab95f54e9762bc24250f29ba59012049ab7867f456",
        )),
        _ => None,
    }
}

/// Baixa o sing-box quando ele está ausente ou desatualizado.
pub fn ensure_singbox(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<()> {
    std::fs::create_dir_all(app_dir)?;
    let exe = singbox_path(app_dir);

    if exe.is_file() {
        if let Some(v) = installed_version(&exe)
            && v >= MIN_VERSION
        {
            on_progress("sing-box já está instalado.");
            return Ok(());
        }
        on_progress("Atualizando o sing-box...");
        if std::fs::remove_file(&exe).is_err() {
            bail!(
                "Uma versão antiga do sing-box está em uso e não pode ser substituída. Pare o túnel e tente novamente."
            );
        }
    }

    on_progress("Baixando o sing-box...");
    let (asset_name, expected_hash) = github_asset()
        .context("unsupported platform or architecture for the pinned sing-box release")?;
    let asset_url = format!(
        "https://github.com/SagerNet/sing-box/releases/download/v{SINGBOX_VERSION}/{asset_name}"
    );
    let archive_path = app_dir.join(format!("singbox_temp_{asset_name}"));
    download_to_file(&asset_url, &archive_path)?;
    verify_sha256(&archive_path, expected_hash)
        .with_context(|| format!("invalid SHA-256 for {asset_name}"))?;

    let extract_dir = app_dir.join("singbox_temp_extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir)?;

    if asset_name.ends_with(".zip") {
        extract_zip(&archive_path, &extract_dir)?;
    } else {
        extract_tar_gz(&archive_path, &extract_dir)?;
    }

    let found = find_file(&extract_dir, singbox_bin_name())
        .context("downloaded archive didn't contain the sing-box binary")?;
    std::fs::copy(&found, &exe)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755))?;
    }

    let _ = std::fs::remove_file(&archive_path);
    let _ = std::fs::remove_dir_all(&extract_dir);
    on_progress("sing-box baixado.");
    Ok(())
}

/// Baixa o `wintun.dll` necessário para o TUN no Windows.
#[cfg(target_os = "windows")]
pub fn ensure_wintun(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<()> {
    let dll = app_dir.join("wintun.dll");
    if dll.is_file() {
        on_progress("wintun.dll já está instalado.");
        return Ok(());
    }
    on_progress("Baixando o driver wintun...");
    let zip_path = app_dir.join("wintun_temp.zip");
    download_to_file("https://www.wintun.net/builds/wintun-0.14.1.zip", &zip_path)?;
    verify_sha256(&zip_path, WINTUN_SHA256).context("invalid SHA-256 for wintun-0.14.1.zip")?;

    let extract_dir = app_dir.join("wintun_temp_extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    extract_zip(&zip_path, &extract_dir)?;

    let found = find_file(&extract_dir, "wintun.dll")
        .context("downloaded wintun archive didn't contain wintun.dll")?;
    std::fs::copy(&found, &dll)?;

    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_dir_all(&extract_dir);
    on_progress("Driver wintun baixado.");
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn ensure_wintun(_app_dir: &Path, _on_progress: impl Fn(&str)) -> Result<()> {
    Ok(())
}

fn download_to_file(url: &str, dest: &Path) -> Result<()> {
    let mut resp = ureq::get(url)
        .header("User-Agent", "diver-down")
        .call()
        .with_context(|| format!("downloading {url}"))?;
    let mut file = std::fs::File::create(dest)?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut file)?;
    Ok(())
}

fn verify_sha256(path: &Path, expected: &str) -> Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual != expected {
        bail!("SHA-256 mismatch: expected {expected}, got {actual}");
    }
    Ok(())
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    zip.extract(dest)?;
    Ok(())
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let decompressed = flate2_decoder(file)?;
    let mut tar = tar_archive(decompressed);
    tar.unpack(dest)?;
    Ok(())
}

fn flate2_decoder(file: std::fs::File) -> Result<flate2::read::GzDecoder<std::fs::File>> {
    Ok(flate2::read::GzDecoder::new(file))
}
fn tar_archive<R: Read>(r: R) -> tar::Archive<R> {
    tar::Archive::new(r)
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    walkdir(dir).into_iter().find(|entry| {
        entry
            .file_name()
            .map(|f| f.eq_ignore_ascii_case(name))
            .unwrap_or(false)
    })
}

fn walkdir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out
}

/// Verifica somente o processo associado ao `app_dir` informado.
pub fn is_tunnel_running(app_dir: &Path) -> bool {
    let Some(pid) = read_pid(app_dir) else {
        return false;
    };
    let mut sys = System::new();
    let process_pid = sysinfo::Pid::from_u32(pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[process_pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    let Some(process) = sys.process(process_pid) else {
        return false;
    };
    let basic_valid = process.status() != ProcessStatus::Zombie
        && process
            .name()
            .to_string_lossy()
            .eq_ignore_ascii_case(singbox_bin_name());

    #[cfg(target_os = "linux")]
    {
        if !basic_valid {
            return false;
        }
        let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        let expected_path = config_path(app_dir);
        let expected = expected_path.to_string_lossy();
        String::from_utf8_lossy(&cmdline).contains(expected.as_ref())
    }
    #[cfg(not(target_os = "linux"))]
    {
        basic_valid
    }
}

#[cfg(target_os = "linux")]
fn signal_process(pid: u32, signal: &str) -> bool {
    std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

pub fn stop_tunnel(app_dir: &Path) {
    crate::platform::log_event(
        "singbox.stop.request",
        format!("app_dir={}", app_dir.display()),
    );
    let Some(pid) = read_pid(app_dir) else {
        crate::platform::log_event("singbox.stop.skip", "no process pid recorded");
        return;
    };

    #[cfg(target_os = "linux")]
    {
        let term_requested = signal_process(pid, "-TERM");
        crate::platform::log_event(
            "singbox.term.requested",
            format!("pid={pid} requested={term_requested}"),
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline && is_tunnel_running(app_dir) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    if is_tunnel_running(app_dir) {
        let mut sys = System::new();
        let process_pid = sysinfo::Pid::from_u32(pid);
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[process_pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        if let Some(process) = sys.process(sysinfo::Pid::from_u32(pid)) {
            let killed = process.kill();
            crate::platform::log_event(
                "singbox.kill.forced",
                format!("pid={pid} requested={killed}"),
            );
        }
    }

    let _ = std::fs::remove_file(pid_path(app_dir));
    crate::platform::log_event(
        "singbox.stop.result",
        format!("running_after_stop={}", is_tunnel_running(app_dir)),
    );
}

/// Remove o log quando ele ultrapassa 20 MB.
pub fn reset_oversized_log(app_dir: &Path) {
    let log = log_path(app_dir);
    if let Ok(meta) = std::fs::metadata(&log)
        && meta.len() > 20 * 1024 * 1024
    {
        let _ = std::fs::remove_file(&log);
    }
}

/// Valida o arquivo antes de iniciar o processo, devolvendo o erro real do sing-box.
/// Isso evita que a interface mostre apenas uma falha genérica quando o schema
/// ou algum campo da configuração exportada não é aceito.
pub fn validate_config(app_dir: &Path) -> Result<()> {
    let exe = singbox_path(app_dir);
    let output = std::process::Command::new(&exe)
        .arg("check")
        .arg("-c")
        .arg(config_path(app_dir))
        .current_dir(app_dir)
        .output()
        .with_context(|| format!("failed to validate {}", exe.display()))?;
    if output.status.success() {
        return Ok(());
    }

    let details = String::from_utf8_lossy(&output.stderr);
    // O sing-box colore o stderr mesmo quando é executado sem terminal.
    // Remover ANSI evita exibir sequências como \u{1b}[31m na interface.
    let details = details
        .replace("\u{1b}[31m", "")
        .replace("\u{1b}[0m", "")
        .trim()
        .to_string();
    if details.is_empty() {
        bail!(
            "sing-box rejected config.json with status {}",
            output.status
        );
    }
    bail!("sing-box rejected config.json: {details}");
}

pub fn spawn_tunnel(app_dir: &Path) -> Result<Child> {
    crate::platform::log_event(
        "singbox.spawn.request",
        format!(
            "executable={} config={} config_exists={} app_dir={}",
            singbox_path(app_dir).display(),
            config_path(app_dir).display(),
            config_path(app_dir).is_file(),
            app_dir.display()
        ),
    );
    let exe = singbox_path(app_dir);
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("run").arg("-c").arg(config_path(app_dir));
    cmd.current_dir(app_dir);
    #[cfg(target_os = "linux")]
    {
        let log_path = log_path(app_dir);
        let log_file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_path)
            .with_context(|| format!("failed to open {}", log_path.display()))?;
        let log_stderr = log_file
            .try_clone()
            .with_context(|| format!("failed to duplicate {}", log_path.display()))?;
        cmd.stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_stderr));
        let _ = crate::platform::secure_file(&log_path);
        crate::platform::log_event(
            "singbox.output.redirected",
            format!("stdout_stderr={}", log_path.display()),
        );
    }

    #[cfg(not(target_os = "linux"))]
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd
        .spawn()
        .with_context(|| format!("failed to start {}", exe.display()))
    {
        Ok(child) => child,
        Err(error) => {
            crate::platform::log_event("singbox.spawn.error", error.to_string());
            return Err(error);
        }
    };
    if let Err(error) = std::fs::write(pid_path(app_dir), child.id().to_string()) {
        let _ = child.kill();
        let error = anyhow::anyhow!("failed to write {}: {error}", pid_path(app_dir).display());
        crate::platform::log_event("singbox.pid.error", error.to_string());
        return Err(error);
    }
    let _ = crate::platform::secure_file(&pid_path(app_dir));
    crate::platform::log_event(
        "singbox.spawned",
        format!(
            "pid={} pid_file={}",
            child.id(),
            pid_path(app_dir).display()
        ),
    );
    Ok(child)
}

/// Verifica a conectividade usando o resolvedor e a rota atuais do sistema.
pub fn connectivity_ok() -> bool {
    let addresses = match "example.com:443".to_socket_addrs() {
        Ok(addresses) => addresses.collect::<Vec<_>>(),
        Err(error) => {
            crate::platform::log_event(
                "tunnel.connectivity.resolve_error",
                format!("host=example.com:443 error={error}"),
            );
            return false;
        }
    };

    for address in addresses.into_iter().take(4) {
        match TcpStream::connect_timeout(&address, Duration::from_secs(4)) {
            Ok(_) => {
                crate::platform::log_event(
                    "tunnel.connectivity.tcp_ok",
                    format!("address={address}"),
                );
                return true;
            }
            Err(error) => crate::platform::log_event(
                "tunnel.connectivity.tcp_error",
                format!("address={address} error={error}"),
            ),
        }
    }
    false
}

/// Aguarda o TUN inicializar antes de testar a conectividade.
pub fn wait_for_tun_adapter(app_dir: &Path, timeout: Duration) -> bool {
    crate::platform::log_event("tunnel.adapter.wait", format!("timeout={:?}", timeout));
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !is_tunnel_running(app_dir) {
            crate::platform::log_event("tunnel.adapter.stopped", "sing-box stopped while waiting");
            return false;
        }
        #[cfg(target_os = "linux")]
        let interface = crate::platform::tun_interface();
        #[cfg(not(target_os = "linux"))]
        let interface = crate::platform::default_interface();
        if let Some(interface) = interface {
            crate::platform::log_event("tunnel.adapter.ready", format!("interface={interface}"));
            std::thread::sleep(Duration::from_secs(3));
            return true;
        }
        std::thread::sleep(Duration::from_millis(750));
    }
    #[cfg(target_os = "linux")]
    crate::platform::log_event(
        "tunnel.adapter.network_snapshot",
        crate::platform::network_snapshot(),
    );
    crate::platform::log_event("tunnel.adapter.timeout", "TUN interface was not found");
    false
}
