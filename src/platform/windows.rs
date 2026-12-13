//! Implementação específica do Windows: elevação, autostart e rotas.

use anyhow::{Context, Result, bail};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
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

/// Lê os contadores da interface TUN sem filtrar interfaces virtuais.
pub fn tun_network_counters(interface: Option<&str>) -> Option<(u64, u64)> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let result = unsafe { GetIfTable2(&mut table) };
    if result.is_err() || table.is_null() {
        return None;
    }

    let counters = unsafe {
        let table_ref = &*table;
        let rows =
            std::slice::from_raw_parts(table_ref.Table.as_ptr(), table_ref.NumEntries as usize);
        rows.iter().find_map(|row| {
            let end = row
                .Alias
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(row.Alias.len());
            let name = String::from_utf16(&row.Alias[..end]).ok()?;
            let lower = name.to_ascii_lowercase();
            let matches = interface.map_or_else(
                || {
                    lower.contains("tun")
                        || lower.contains("singbox")
                        || lower.contains("sing-box")
                        || lower.contains("wintun")
                        || lower.contains("wireguard")
                        || lower.contains("wg")
                },
                |expected| name == expected,
            );
            matches.then_some((row.InOctets, row.OutOctets))
        })
    };

    unsafe { FreeMibTable(table.cast()) };
    counters
}

/// Encontra a interface da rota IPv4 padrão sem abrir o PowerShell.
///
/// Esta função é chamada periodicamente pela GUI e pelo monitor do túnel.
/// Usar PowerShell aqui fazia uma janela aparecer repetidamente ao mover o
/// mouse ou atualizar a interface.
pub fn default_interface() -> Option<String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut route_command = Command::new("route");
    route_command.creation_flags(CREATE_NO_WINDOW);
    let route_out = route_command.args(["print", "-4"]).output().ok()?;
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

    let mut netsh_command = Command::new("netsh");
    netsh_command.creation_flags(CREATE_NO_WINDOW);
    let addr_out = netsh_command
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

/// Restringe um arquivo sensível aos administradores e ao SYSTEM.
#[cfg(not(test))]
pub fn secure_file(path: &Path) -> std::io::Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let status = Command::new("icacls")
        .creation_flags(CREATE_NO_WINDOW)
        .arg(path)
        .args([
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-32-544:(F)",
            "*S-1-5-18:(F)",
        ])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "icacls exited with {status}"
        )))
    }
}

/// Restringe um diretório e permite herança controlada para seus filhos.
#[cfg(not(test))]
pub fn secure_directory(path: &Path) -> std::io::Result<()> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let status = Command::new("icacls")
        .creation_flags(CREATE_NO_WINDOW)
        .arg(path)
        .args([
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-18:(OI)(CI)F",
        ])
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "icacls exited with {status}"
        )))
    }
}

const TASK_NAME: &str = "DiverDown";

/// Retorna se a tarefa agendada do aplicativo existe.
pub fn autostart_enabled() -> bool {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut command = Command::new("schtasks");
    command.creation_flags(CREATE_NO_WINDOW);
    command
        .args(["/query", "/tn", TASK_NAME])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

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

fn stop_existing_client(client: super::Client) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let processes: &[&str] = match client {
        super::Client::Discord => &[
            "Discord.exe",
            "DiscordCanary.exe",
            "DiscordPTB.exe",
            "DiscordDevelopment.exe",
            "DiscordPhoenix.exe",
            "discord-phoenix.exe",
        ],
        super::Client::Equibop => &["Equibop.exe"],
    };
    let mut terminated = Vec::new();

    for process in processes {
        let result = Command::new("taskkill")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/F", "/IM", process, "/T"])
            .status();
        if result.as_ref().is_ok_and(std::process::ExitStatus::success) {
            terminated.push(*process);
        }
    }

    super::log_event(
        "windows.client.kill_existing",
        format!("client={client:?} terminated={terminated:?}"),
    );
    if !terminated.is_empty() {
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Tenta abrir o cliente selecionado pelo atualizador oficial do Windows.
pub fn launch_client(client: super::Client) -> bool {
    super::log_event("windows.client.begin", format!("client={client:?}"));
    stop_existing_client(client);
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let local_app_data = PathBuf::from(local_app_data);

    if matches!(client, super::Client::Discord) {
        let update_candidates = [
            ("Discord", "Discord.exe"),
            ("DiscordDevelopment", "DiscordDevelopment.exe"),
            ("DiscordCanary", "DiscordCanary.exe"),
            ("DiscordPTB", "DiscordPTB.exe"),
        ];
        let mut update_found = false;

        for (directory, process) in update_candidates {
            let update_exe = local_app_data.join(directory).join("Update.exe");
            if !update_exe.is_file() {
                continue;
            }
            update_found = true;
            let result = Command::new(&update_exe)
                .args(["--processStart", process])
                .spawn();
            match result {
                Ok(child) => {
                    super::log_event(
                        "windows.client.started",
                        format!(
                            "client={client:?} updater={} process={} pid={}",
                            update_exe.display(),
                            process,
                            child.id()
                        ),
                    );
                    return true;
                }
                Err(error) => super::log_event(
                    "windows.client.error",
                    format!(
                        "client={client:?} updater={} process={} error={error}",
                        update_exe.display(),
                        process
                    ),
                ),
            }
        }

        if !update_found {
            let direct_candidates = [
                local_app_data
                    .join("DiscordPhoenix")
                    .join("DiscordPhoenix.exe"),
                local_app_data
                    .join("DiscordPhoenix")
                    .join("discord-phoenix.exe"),
                local_app_data
                    .join("DiscordDevelopment")
                    .join("DiscordDevelopment.exe"),
                local_app_data
                    .join("Programs")
                    .join("DiscordPhoenix")
                    .join("DiscordPhoenix.exe"),
            ];

            for executable in direct_candidates {
                if !executable.is_file() {
                    continue;
                }
                match Command::new(&executable).spawn() {
                    Ok(child) => {
                        super::log_event(
                            "windows.client.started",
                            format!(
                                "client={client:?} executable={} pid={}",
                                executable.display(),
                                child.id()
                            ),
                        );
                        return true;
                    }
                    Err(error) => super::log_event(
                        "windows.client.error",
                        format!(
                            "client={client:?} executable={} error={error}",
                            executable.display()
                        ),
                    ),
                }
            }
        }

        super::log_event(
            "windows.client.missing",
            "no Discord updater or Phoenix standalone executable found",
        );
        return false;
    }

    let update_exe = local_app_data.join("Equibop").join("Update.exe");
    if !update_exe.is_file() {
        super::log_event(
            "windows.client.missing",
            format!("client={client:?} path={}", update_exe.display()),
        );
        return false;
    }

    let result = Command::new(&update_exe)
        .args(["--processStart", "Equibop.exe"])
        .spawn();
    match &result {
        Ok(child) => super::log_event(
            "windows.client.started",
            format!("client={client:?} pid={}", child.id()),
        ),
        Err(error) => super::log_event(
            "windows.client.error",
            format!("client={client:?} error={error}"),
        ),
    }
    result.is_ok()
}
