//! Windows-specific half of the platform layer. Ports the elevation check,
//! UAC relaunch, Scheduled Task autostart, and default-route detection that
//! `installer.ps1` used to do through PowerShell cmdlets, onto the raw Win32
//! APIs (via the `windows` crate) and a couple of built-in command-line
//! tools (`schtasks`, `route`) so the app no longer depends on PowerShell
//! being available at all.
//!
//! NOTE: this module could not be compiled in the sandbox this was written
//! in (no Windows cross-target / linker available there -- see the PR
//! description). It should be built and smoke-tested on real Windows before
//! shipping; the logic mirrors the original PowerShell 1:1 so the main risk
//! is Win32 API usage mistakes, not the tunneling logic itself.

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

/// Equivalent of the original `Get-PhysicalInterfaceAlias`: the adapter
/// carrying the default route, skipping sing-box's own TUN. `route print`
/// is a built-in Windows tool (no PowerShell needed), and its IPv4 table
/// lists routes with their metric and interface IP, which we cross-reference
/// against `netsh interface ipv4 show interfaces` to get the adapter name.
pub fn default_interface() -> Option<String> {
    let route_out = Command::new("route").arg("print").arg("-4").output().ok()?;
    let route_text = String::from_utf8_lossy(&route_out.stdout);

    // Find the lowest-metric "0.0.0.0  0.0.0.0  <gateway>  <local-if-ip>  <metric>" row.
    let mut best: Option<(u32, String)> = None;
    for line in route_text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() == 5 && cols[0] == "0.0.0.0" && cols[1] == "0.0.0.0" {
            if let Ok(metric) = cols[4].parse::<u32>() {
                if best.as_ref().map(|(m, _)| metric < *m).unwrap_or(true) {
                    best = Some((metric, cols[3].to_string()));
                }
            }
        }
    }
    let local_ip = best?.1;

    let if_out = Command::new("netsh")
        .args(["interface", "ipv4", "show", "interfaces"])
        .output()
        .ok()?;
    let if_text = String::from_utf8_lossy(&if_out.stdout);

    // `show interfaces` doesn't print IPs, so instead match by excluding the
    // sing-box TUN adapter, same safeguard the PowerShell version used, and
    // pick the interface whose config address matches `local_ip` via
    // `netsh interface ipv4 show addresses`.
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
            if let Some(name) = &current_name {
                if !name.to_lowercase().starts_with("tun")
                    && !name.to_lowercase().contains("wintun")
                {
                    return Some(name.clone());
                }
            }
        }
    }

    // Fall back to any "Connected" non-TUN interface from `show interfaces`
    // if the address cross-reference above didn't line up.
    for line in if_text.lines().skip(1) {
        let cols: Vec<&str> = line.splitn(5, char::is_whitespace).collect();
        if line.to_lowercase().contains("connected") && !line.to_lowercase().contains("tun") {
            if let Some(name) = cols.last() {
                let name = name.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
    }
    None
}

const TASK_NAME: &str = "DiverDown";

/// Registers (or removes) a Scheduled Task that runs elevated at logon,
/// same approach and same reasoning as the original tool: a plain Startup
/// shortcut can't be silently elevated, and TUN adapter creation needs
/// Administrator rights.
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
            "0000:20", // 20s delay, same as the original: interface
            // detection and the WireGuard handshake both need a network
            // that's actually up, which it often isn't right at logon.
            "/f",
        ])
        .status()
        .context("schtasks /create failed to run")?;

    if !status.success() {
        bail!("schtasks /create exited with status {status}");
    }
    Ok(())
}

/// Launches Discord the same way the original tool's shortcut did:
/// `Update.exe --processStart Discord.exe`, which is how the official
/// Windows installer's own Start Menu shortcut starts it.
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
