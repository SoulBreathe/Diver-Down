//! Windows-specific platform layer.
//! Handles privilege elevation (UAC), Scheduled Task registration for autostart,
//! and default-route network interface detection using Win32 APIs and CLI tools
//! (`schtasks`, `route`, `netsh`).

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Checks if the current process is running with Administrator privileges.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Relaunches the application with Administrator privileges.
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let exe_wide = to_wide(&exe.to_string_lossy());
    let verb_wide = to_wide("runas");

    // ShellExecuteW with the "runas" verb is what actually triggers the UAC
    // consent prompt; CreateProcess has no equivalent, which is why this
    // can't just be `std::process::Command`.
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb_wide.as_ptr()),
            PCWSTR(exe_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    // ShellExecuteW returns a value > 32 on success, encoded as HINSTANCE.
    if (result.0 as isize) <= 32 {
        bail!(
            "UAC prompt was declined or the relaunch failed (ShellExecute code {})",
            result.0 as isize
        );
    }
    Ok(())
}

/// Detects the active network interface carrying the default route.
/// It uses `route print` to find the default gateway and `netsh` to map the IP
/// back to the interface name, explicitly ignoring virtual VPN interfaces.
pub fn default_interface() -> Option<String> {
    let route_out = Command::new("route").arg("print").arg("-4").output().ok()?;
    let route_text = String::from_utf8_lossy(&route_out.stdout);

    // Find the lowest-metric "0.0.0.0  0.0.0.0  <gateway>  <local-if-ip>  <metric>" row.
    let mut best: Option<(u32, String)> = None;
    for line in route_text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() == 5 && cols[0] == "0.0.0.0" && cols[1] == "0.0.0.0" {
            let metric = cols[4].parse::<u32>().unwrap_or(u32::MAX);
            if metric != u32::MAX && best.as_ref().map_or(true, |(m, _)| metric < *m) {
                best = Some((metric, cols[3].to_string()));
            }
        }
    }
    let local_ip = best?.1;

    let if_out = Command::new("netsh")
        .args(["interface", "ipv4", "show", "interfaces"])
        .output()
        .ok()?;
    let if_text = String::from_utf8_lossy(&if_out.stdout);

    // `show interfaces` doesn't print IPs. Instead, we use `show addresses` to match
    // the `local_ip` found above, making sure we ignore virtual VPN interfaces.
    let addr_out = Command::new("netsh")
        .args(["interface", "ipv4", "show", "addresses"])
        .output()
        .ok()?;
    let addr_text = String::from_utf8_lossy(&addr_out.stdout);

    let mut current_name: Option<String> = None;
    for line in addr_text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("Configuration for interface \"") {
            current_name = name.strip_suffix('"').map(|s| s.to_string());
        } else if trimmed.starts_with("IP Address:") && trimmed.contains(&local_ip) {
            let is_valid_vpn = current_name.as_ref().map_or(false, |name| {
                let lower = name.to_lowercase();
                !lower.starts_with("tun") && !lower.contains("wintun")
            });

            if is_valid_vpn {
                return current_name;
            }
        }
    }

    // Fall back to any "Connected" non-TUN interface from `show interfaces`
    // if the address cross-reference above didn't line up.
    for line in if_text.lines().skip(1) {
        let cols: Vec<&str> = line.splitn(5, char::is_whitespace).collect();
        let lower_line = line.to_lowercase();

        if lower_line.contains("connected") && !lower_line.contains("tun") {
            let name = cols.last().map(|s| s.trim()).unwrap_or("");
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

const TASK_NAME: &str = "DiverDown";

/// Registers or removes a Windows Scheduled Task to run the app silently at logon.
/// A Scheduled Task is used because standard startup shortcuts cannot be silently
/// elevated, and TUN adapter creation requires Administrator rights.
pub fn set_autostart(enable: bool, _app_dir: &Path) -> Result<()> {
    // Always clear any previous registration first so toggling the
    // checkbox off and back on doesn't leave a stale /ru or /tr behind.
    let _ = Command::new("schtasks")
        .args(["/delete", "/tn", TASK_NAME, "/f"])
        .status();

    if !enable {
        return Ok(());
    }

    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let status = Command::new("schtasks")
        .args([
            "/create",
            "/tn",
            TASK_NAME,
            "/tr",
            &format!("\"{}\" --tunnel-only", exe.display()),
            "/sc",
            "onlogon",
            "/rl",
            "highest",
            "/delay",
            "0000:20", // 20s delay: interface detection and the WireGuard handshake
            // both need a network that's actually up.
            "/f",
        ])
        .status()
        .context("schtasks /create failed to run")?;

    if !status.success() {
        bail!("schtasks /create exited with status {status}");
    }
    Ok(())
}

/// Attempts to launch Discord using its official updater executable.
/// This matches how the official Windows Start Menu shortcut launches Discord.
pub fn launch_discord() -> bool {
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let update_exe = Path::new(&local_app_data)
        .join("Discord")
        .join("Update.exe");

    if !update_exe.is_file() {
        return false;
    }

    Command::new(update_exe)
        .arg("--processStart")
        .arg("Discord.exe")
        .spawn()
        .is_ok()
}
