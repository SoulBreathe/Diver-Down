//! Downloading, provisioning and supervising the sing-box process itself --
//! the parts of `installer.ps1` named `Ensure-SingBox`, `Ensure-Wintun`,
//! `Start-Tunnel`, `Stop-Tunnel` and `Test-ConnectivityOk`.

use anyhow::{Context, Result, bail};
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;
use sysinfo::System;

/// Config schema sing-box landed in 1.12 (rule actions, endpoints,
/// default_domain_resolver). A binary older than this left over from a
/// previous install loads our config wrong or not at all.
const MIN_VERSION: (u32, u32, u32) = (1, 12, 0);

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

#[derive(serde::Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(serde::Deserialize)]
struct GhRelease {
    assets: Vec<GhAsset>,
}

fn github_asset_suffix() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-amd64.zip",
        ("windows", "aarch64") => "windows-arm64.zip",
        ("linux", "x86_64") => "linux-amd64.tar.gz",
        ("linux", "aarch64") => "linux-arm64.tar.gz",
        _ => "linux-amd64.tar.gz",
    }
}

/// Downloads the latest sing-box release if missing or older than
/// `MIN_VERSION`, same replace-if-stale logic as `Ensure-SingBox`.
pub fn ensure_singbox(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<()> {
    std::fs::create_dir_all(app_dir)?;
    let exe = singbox_path(app_dir);

    if exe.is_file() {
        if let Some(v) = installed_version(&exe)
            && v >= MIN_VERSION
        {
            on_progress("sing-box already present.");
            return Ok(());
        }
        on_progress("sing-box is outdated - updating...");
        if std::fs::remove_file(&exe).is_err() {
            bail!(
                "An old sing-box is in use and can't be replaced. Stop the tunnel and try again."
            );
        }
    }

    on_progress("Downloading sing-box...");
    let release: GhRelease =
        ureq::get("https://api.github.com/repos/SagerNet/sing-box/releases/latest")
            .header("User-Agent", "diver-down")
            .call()
            .context("could not reach GitHub to check the latest sing-box release")?
            .body_mut()
            .read_json()
            .context("could not parse the GitHub release response")?;

    let suffix = github_asset_suffix();
    let asset = release
        .assets
        .iter()
        .find(|a| a.name.ends_with(suffix))
        .with_context(|| format!("no release asset ending in {suffix} found"))?;

    let archive_path = app_dir.join(format!("singbox_temp_{}", asset.name));
    download_to_file(&asset.browser_download_url, &archive_path)?;

    let extract_dir = app_dir.join("singbox_temp_extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    std::fs::create_dir_all(&extract_dir)?;

    if asset.name.ends_with(".zip") {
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
    on_progress("sing-box downloaded.");
    Ok(())
}

/// Windows-only: sing-box's TUN inbound on Windows needs the wintun.dll
/// driver sitting next to it. Linux uses the kernel's own TUN driver, so
/// there's nothing to download there.
#[cfg(target_os = "windows")]
pub fn ensure_wintun(app_dir: &Path, on_progress: impl Fn(&str)) -> Result<()> {
    let dll = app_dir.join("wintun.dll");
    if dll.is_file() {
        on_progress("wintun.dll already present.");
        return Ok(());
    }
    on_progress("Downloading wintun driver...");
    let zip_path = app_dir.join("wintun_temp.zip");
    download_to_file("https://www.wintun.net/builds/wintun-0.14.1.zip", &zip_path)?;

    let extract_dir = app_dir.join("wintun_temp_extract");
    let _ = std::fs::remove_dir_all(&extract_dir);
    extract_zip(&zip_path, &extract_dir)?;

    let found = find_file(&extract_dir, "wintun.dll")
        .context("downloaded wintun archive didn't contain wintun.dll")?;
    std::fs::copy(&found, &dll)?;

    let _ = std::fs::remove_file(&zip_path);
    let _ = std::fs::remove_dir_all(&extract_dir);
    on_progress("wintun driver downloaded.");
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

// Small local wrappers so callers above don't need to know which crates
// back gzip/tar decoding.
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

/// Is a sing-box process currently running at all (ours or anyone else's)?
pub fn is_tunnel_running() -> bool {
    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().any(|p| {
        p.name()
            .to_string_lossy()
            .eq_ignore_ascii_case(singbox_bin_name())
    })
}

pub fn stop_tunnel() {
    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    for p in sys.processes().values() {
        if p.name()
            .to_string_lossy()
            .eq_ignore_ascii_case(singbox_bin_name())
        {
            p.kill();
        }
    }
    std::thread::sleep(Duration::from_millis(500));
}

/// Drops `sing-box.log` if it's grown past 20MB. sing-box has no log
/// rotation of its own; at `warn` level it normally stays tiny, but a
/// misconfigured run can otherwise grow unbounded.
pub fn reset_oversized_log(app_dir: &Path) {
    let log = log_path(app_dir);
    if let Ok(meta) = std::fs::metadata(&log)
        && meta.len() > 20 * 1024 * 1024
    {
        let _ = std::fs::remove_file(&log);
    }
}

/// Starts `sing-box run -c config.json` detached, with no console window on
/// Windows (the original's one hard requirement: "no console window,
/// ever").
pub fn spawn_tunnel(app_dir: &Path) -> Result<Child> {
    let exe = singbox_path(app_dir);
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("run").arg("-c").arg("config.json");
    cmd.current_dir(app_dir);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd.spawn()
        .with_context(|| format!("failed to start {}", exe.display()))
}

/// Verifies the machine can still reach the internet while the tunnel is
/// up. Both checks matter and fail differently: the raw TCP connect proves
/// non-Discord packets still escape the TUN and reach the physical adapter;
/// the DNS lookup proves name resolution isn't looping back into the TUN.
pub fn connectivity_ok() -> bool {
    let tcp_ok =
        TcpStream::connect_timeout(&"1.1.1.1:443".parse().unwrap(), Duration::from_secs(4)).is_ok();
    if !tcp_ok {
        return false;
    }
    "cloudflare.com:443"
        .to_socket_addrs()
        .map(|mut it| it.next().is_some())
        .unwrap_or(false)
}

/// Waits (briefly) for a TUN-looking adapter to appear, same patience the
/// original gave `Wait-ForTunAdapter`: opening it can take a while, and
/// probing connectivity too early reads as a dead tunnel and rolls back one
/// that was merely starting slowly.
pub fn wait_for_tun_adapter(timeout: Duration) {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if !is_tunnel_running() {
            return;
        }
        if crate::platform::default_interface().is_some() {
            std::thread::sleep(Duration::from_secs(3));
            return;
        }
        std::thread::sleep(Duration::from_millis(750));
    }
}
