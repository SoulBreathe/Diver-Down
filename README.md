<div align="center">
  <img src="assets/Banner.jpg" alt="Diver Down Banner" />
  <br />
  <br />
  <p><strong>Languages:</strong> English (this file) | <a href="README.pt-BR.md">Português (Brasil)</a></p>
</div>

# Diver Down

**Send only Discord through a WireGuard VPN. Keep everything else on your normal connection.**

Diver Down is a lightweight Rust desktop application for Windows and Linux. It uses sing-box to route selected Discord-family traffic through a WireGuard server while the rest of the system continues to use the normal network connection. The interface is built with [egui](https://github.com/emilk/egui).

## Table of Contents

- [Why use it?](#why-use-it)
- [Quick start](#quick-start)
- [Supported clients](#supported-clients)
- [Features](#features)
- [Installation](#installation)
- [How it works](#how-it-works)
- [Security and privileges](#security-and-privileges)
- [Troubleshooting](#troubleshooting)
- [Building from source](#building-from-source)
- [Project structure](#project-structure)
- [Known limitations](#known-limitations)
- [Contributing](#contributing)
- [License](#license)

## Why use it?

A full-tunnel VPN sends every application through the VPN. Diver Down creates the `diver-down` TUN interface and applies process-based split tunneling instead.

| Traffic                | Route                                            | Result                                                                              |
| ---------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------- |
| Discord-family clients | TUN `diver-down` to the WireGuard `vpn` outbound | Selected traffic uses the VPN.                                                      |
| Everything else        | Physical interface to the `direct` outbound      | Browsers, games, downloads and other applications keep using the normal connection. |

## Quick start

1. Download the appropriate artifact from the [GitHub Releases page](https://github.com/SoulBreathe/Diver-Down/releases).
2. Install or start Diver Down using the instructions in [Installation](#installation).
3. Open the application and select a WireGuard `.conf` file when prompted.
4. Choose a saved profile and connect the tunnel.
5. Use **Open Discord** or **Open Equibop** so the selected client starts after the tunnel is ready.

## Supported clients

The process matcher recognizes the following clients:

| Client               | Supported variants                                                 |
| -------------------- | ------------------------------------------------------------------ |
| Discord              | Stable, Canary, PTB, Development and Discord Phoenix               |
| Equibop              | Equibop desktop client                                             |
| Vencord and Equicord | Installations exposing their own process name or a Discord process |
| Vesktop              | Vesktop desktop client                                             |

### Why does Open Discord or Open Equibop restart only the selected client?

The action first terminates older instances of the selected client, waits briefly for Electron or Phoenix locks to be released, and then starts that client again. This ensures that the new process is created after the tunnel is ready without interrupting another supported client. Opening Discord does not terminate Equibop, and opening Equibop does not terminate Discord.

## Features

- **Discord split tunnel:** Voice, video, screen sharing and UDP traffic for the selected clients.
- **Discord Phoenix support:** Process detection and standalone or updater-based launching on Windows and Linux.
- **Client restart before launch:** Helps prevent a client started during system boot from bypassing the intended process routing.
- **Profiles:** Import WireGuard configurations once and switch between saved VPN profiles.
- **Live telemetry:** Tunnel duration, download and upload rates, active targets and PIDs, WireGuard endpoint and latency measured through the tunnel.
- **Diagnostics:** Collapsible live logs with copy and export actions.
- **System tray:** Closing the window hides it when the tray is available; the tray can restore and focus the window or open its context menu.
- **Self-healing tunnel:** Connectivity checks and a background health monitor can restart or roll back the tunnel when necessary.
- **Autostart:** Scheduled Task integration on Windows and systemd integration on Linux.
- **Protected files:** Configuration and profile files use restrictive permissions appropriate to each operating system.
- **Exit confirmation:** When the tunnel is active, **Disconnect and exit**, **Exit keeping the tunnel active** and **Cancel** make the consequence of closing the GUI explicit.

> The displayed latency is an end-to-end HTTP measurement through the tunnel. It is therefore normally higher than the internal UDP ping shown by Discord voice.

## Installation

### Release artifacts

| Platform      | Artifact                          | Use                                                    |
| ------------- | --------------------------------- | ------------------------------------------------------ |
| Windows       | `Diver-Down-Setup.exe`            | Installer with normal Windows UAC elevation.           |
| Windows       | `Diver-Down-Portable-Windows.exe` | Portable executable without installation.              |
| Linux         | `Diver-Down-Linux.AppImage`       | Run directly without a system installation.            |
| Linux         | `diver-down-linux-amd64.tar.gz`   | Install with `install.sh` or use the extracted binary. |
| Linux         | `install.sh`                      | Standalone installer script for the Linux archive.     |
| Arch Linux    | `packaging/aur/PKGBUILD`          | Build the package with `makepkg`.                      |
| NixOS and Nix | `flake.nix`                       | Build or run the package with Nix Flakes.              |

### Windows

Download `Diver-Down-Setup.exe` from the release page and run it with the normal UAC prompt. The portable executable can be run directly when an installation is not desired.

The installer normally places application files under `C:\Program Files\Diver Down`. It can create Start Menu and desktop shortcuts. The installed runtime files, profiles and logs are managed by the application and its uninstaller.

To build the installer locally:

```powershell
cargo build --release --locked
iscc packaging\windows\diver-down.iss
```

### Linux

Run the AppImage directly:

```sh
chmod +x Diver-Down-Linux.AppImage
./Diver-Down-Linux.AppImage
```

Install the release archive from a repository checkout:

```sh
./packaging/linux/install.sh diver-down-linux-amd64.tar.gz
```

The release also contains a standalone script. It does not require the `packaging/linux/` directory because it downloads its own desktop file and icon:

```sh
curl -fsSL https://raw.githubusercontent.com/SoulBreathe/Diver-Down/v0.1.23/packaging/linux/install.sh -o install.sh
chmod +x install.sh
./install.sh --version 0.1.23
```

For a system-wide installation or removal:

```sh
sudo ./packaging/linux/install.sh --system diver-down-linux-amd64.tar.gz
./packaging/linux/install.sh --uninstall
```

The Linux GUI runs as the session user. A graphical Polkit agent is required for on-demand tunnel elevation, such as `polkit-gnome` or `lxqt-policykit`. The tray also requires the `libayatana-appindicator` runtime library. On Debian or Ubuntu, install the distribution packages for the agent and that library before running the application.

### Arch Linux and AUR

Build the package from the repository with:

```sh
git clone https://github.com/SoulBreathe/Diver-Down.git
cd Diver-Down/packaging/aur
makepkg -si
```

The package declares `gtk3`, `libayatana-appindicator`, `libxkbcommon`, `wayland` and `polkit` as runtime dependencies. A graphical Polkit agent is listed as an optional dependency.

### NixOS and Nix Flakes

Run or install the package from the repository flake:

```sh
nix run github:SoulBreathe/Diver-Down
nix profile install github:SoulBreathe/Diver-Down
```

A declarative NixOS or Home Manager configuration can include the package as follows:

```nix
{
  inputs.diver-down.url = "github:SoulBreathe/Diver-Down";

  environment.systemPackages = [
    inputs.diver-down.packages.${pkgs.system}.default
  ];
}
```

> On the first Linux launch, select a WireGuard `.conf` file. User-owned runtime data is created under `~/.local/share/diver-down`; privileged tunnel operations are requested only when needed.

## How it works

The application reads a WireGuard `.conf` file and generates a sing-box configuration. The routing model is:

```text
Discord / Equibop / Vesktop ──▶ TUN "diver-down" ──▶ sing-box ──▶ outbound "vpn" ──▶ WireGuard server
Everything else ──▶ physical interface ──▶ outbound "direct" ──▶ Internet
```

The local Clash-compatible API listens only on `127.0.0.1:19090`. Its `secret` is generated randomly and telemetry authenticates with the `Bearer` token. The API is used to request delay measurements through the sing-box `vpn` outbound. Downloaded sing-box and Wintun archives are verified with SHA-256 before installation.

## Security and privileges

| Platform | GUI                                                                                            | Privileged operations                                                                                                       |
| -------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Windows  | Runs with the normal desktop user context.                                                     | Windows UAC is requested for TUN creation, route changes and service or task management.                                    |
| Linux    | Runs without root, preserving the user's Wayland, session D-Bus, tray and `$HOME` environment. | The GUI invokes the validated `--linux-helper` subcommand through `pkexec` only for TUN, route, tunnel and systemd actions. |

The Linux helper accepts explicit actions such as `start`, `stop`, `restart`, `autostart-enable` and `autostart-disable`, validates the application directory and uses only the local sing-box and `config.json`. Discord-family clients are launched as the session user.

## Troubleshooting

| Problem                                             | What to check                                                                                                                                                                   |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The Polkit dialog does not appear on Linux          | Start a graphical agent such as `polkit-gnome` or `lxqt-policykit` in the desktop session. Do not start the GUI with `sudo`.                                                    |
| The tray icon is missing                            | Confirm that `libayatana-appindicator` is installed and that the desktop environment provides an SNI/AppIndicator host.                                                         |
| The tunnel cannot start                             | Check the WireGuard `.conf`, the sing-box log in `~/.local/share/diver-down`, and whether port `127.0.0.1:19090` is already in use.                                             |
| Discord traffic is not routed                       | Use **Open Discord** or **Open Equibop** after connecting and confirm that the process name is recognized. Check the diagnostics section.                                       |
| Steam or another application appears to use the TUN | Check the selected process rules and the sing-box log. Non-selected traffic is sent through `direct`; Linux `stack=system` can expose packets on the TUN during classification. |
| The AppImage cannot elevate                         | Ensure the AppImage is executable and that Polkit is available. The application stages the helper outside the AppImage mount before calling `pkexec`.                           |
| The Windows installer is blocked                    | The executable is not code-signed; review the SmartScreen warning and use the official release artifact.                                                                        |

## Building from source

A current stable Rust toolchain and the native GTK, X11 and Wayland development libraries required by `eframe`, `tray-icon` and the file picker are required. On Debian or Ubuntu:

```sh
sudo apt install libgtk-3-dev libayatana-appindicator3-dev libxcb1-dev libxkbcommon-dev
cargo build --release --locked
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
```

Windows builds require the Windows Rust target. Inno Setup is required only when producing the installer. The repository flake provides an additional Nix development environment.

## Project structure

```text
assets/
  Banner.jpg              README banner
  icon.ico                Windows multi-resolution icon
flake.nix                 Nix Flake package and development shell
src/
  main.rs                 Entry point, helper mode and GUI launch
  config.rs               WireGuard parsing and sing-box config generation
  profiles.rs             Saved VPN profile management
  tunnel.rs               Tunnel lifecycle and health monitor
  singbox.rs              Download, verification and process supervision
  gui/
    mod.rs                Main eframe application and diagnostics
    state.rs              Application state and icon texture
    telemetry.rs          TUN, process, endpoint and latency telemetry
    theme.rs              Colors and egui visual configuration
    tray.rs               Tray icon, event thread and menu actions
    workers.rs            Background installation and profile workers
    diagnostics.rs        Log collection and export
    widgets/
      mod.rs              Widget module exports
      config.rs            Profile and autostart controls
      exit_modal.rs       Exit confirmation modal
      header.rs            Header and client controls
      status.rs            Tunnel, metrics and telemetry cards
      toggle.rs            Custom toggle widget
  platform/
    mod.rs                Cross-platform abstraction
    linux.rs              pkexec helper, systemd, clients and routes
    windows.rs            UAC, ACLs, clients, tasks and network APIs
packaging/
  linux/                  Desktop entry, icon and installation script
  aur/PKGBUILD            Arch Linux package definition
  appimage/build.sh       AppImage build script
  windows/diver-down.iss Inno Setup installer script
```

## Known limitations

- Routing is based on process names; every matching instance of a client is selected.
- On Linux, `stack=system` can make non-selected traffic appear on the TUN during classification before it is sent through the `direct` outbound.
- A collision on `127.0.0.1:19090` can prevent sing-box from starting.
- The Windows executable is not code-signed, so SmartScreen may show a warning.
- Flatpak packaging is not currently supported. Some Snap environments truncate Linux process names to the kernel `comm` limit of 15 characters.

## Contributing

Issues and pull requests are welcome. Changes affecting process routing, platform APIs or privilege boundaries should be tested on real Windows and Linux desktop sessions. Keep documentation changes synchronized between `README.md` and `README.pt-BR.md`.

## License

MIT.
