//! Implementação específica do Windows: elevação, autostart e rotas.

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

/// Verifica se o processo tem privilégios de administrador.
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

/// Reinicia o aplicativo com privilégios de administrador.
pub fn relaunch_elevated() -> Result<()> {
    let exe = std::env::current_exe().context("could not find my own executable path")?;
    let exe_wide = to_wide(&exe.to_string_lossy());
    let verb_wide = to_wide("runas");

    // O verbo runas é o mecanismo do Windows que exibe a confirmação do UAC.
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

    // Valores acima de 32 indicam sucesso no ShellExecuteW.
    if (result.0 as isize) <= 32 {
        bail!(
            "UAC prompt was declined or the relaunch failed (ShellExecute code {})",
            result.0 as isize
        );
    }
    Ok(())
}

/// Encontra a interface da rota IPv4 padrão sem depender do nome do adaptador.
pub fn default_interface() -> Option<String> {
    let script = concat!(
        "$route = Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '0.0.0.0/0' ",
        "| Sort-Object RouteMetric, InterfaceMetric | Select-Object -First 1; ",
        "if ($route) { ",
        "(Get-NetAdapter -InterfaceIndex $route.InterfaceIndex).InterfaceAlias ",
        "}"
    );
    if let Ok(output) = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        && output.status.success()
    {
        let interface_name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !interface_name.is_empty() {
            return Some(interface_name);
        }
    }

    // Fallback para ambientes em que os cmdlets de rede do PowerShell não estão disponíveis.
    let route_out = Command::new("route").args(["print", "-4"]).output().ok()?;
    let route_text = String::from_utf8_lossy(&route_out.stdout);
    let local_ip = route_text
        .lines()
        .filter_map(|line| {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() == 5 && cols[0] == "0.0.0.0" && cols[1] == "0.0.0.0" {
                Some((cols[4].parse::<u32>().ok()?, cols[3].to_string()))
            } else {
                None
            }
        })
        .min_by_key(|(metric, _)| *metric)?
        .1;

    let addr_out = Command::new("netsh")
        .args(["interface", "ipv4", "show", "addresses"])
        .output()
        .ok()?;
    let addr_text = String::from_utf8_lossy(&addr_out.stdout);
    let mut current_name = None;
    for line in addr_text.lines() {
        let trimmed = line.trim();
        let mut quoted = trimmed.split('"');
        quoted.next();
        if let Some(name) = quoted.next() {
            current_name = Some(name.to_string());
        } else if trimmed.contains(&local_ip) {
            return current_name;
        }
    }
    None
}

const TASK_NAME: &str = "DiverDown";

/// Registra ou remove a tarefa agendada usada pelo autostart.
pub fn set_autostart(enable: bool, _app_dir: &Path) -> Result<()> {
    // Remove o registro anterior para evitar parâmetros antigos na tarefa.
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
            "0000:20", // A rede precisa estar disponível antes do handshake.
            "/f",
        ])
        .status()
        .context("schtasks /create failed to run")?;

    if !status.success() {
        bail!("schtasks /create exited with status {status}");
    }
    Ok(())
}

/// Tenta abrir o Discord pelo atualizador oficial do Windows.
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
