<div align="center">
  <img src="assets/Banner.jpg" alt="Diver Down Banner" />
  <br />
  <br />
  <p><b>Languages:</b> English (this file) | <a href="README.pt-BR.md">Português (Brasil)</a></p>
</div>

---

# Diver Down

Diver Down is a lightweight Rust desktop application for Windows and Linux that routes **only selected Discord-family traffic** through a WireGuard VPN powered by sing-box. The rest of the system keeps using the normal network connection. The GUI is built with [egui](https://github.com/emilk/egui).

## Why use it?

A full-tunnel VPN routes every application through the VPN. Diver Down instead creates a TUN adapter and applies process-based split tunneling, keeping browsers, games, downloads, and other applications on the normal connection while Discord traffic uses WireGuard.

## Supported clients

The process matcher recognizes:

- **Discord:** Stable, Canary, PTB, Development, and Discord Phoenix.
- **Equibop.**
- **Vencord** and **Equicord** installations that expose their own process name or use a Discord process.
- **Vesktop.**

The **Open Discord** / **Open Equibop** action first terminates older instances of the selected client only, waits briefly for Electron/Phoenix locks to be released, and then starts the client again. This ensures the new process is created after the tunnel is ready. Opening Discord never terminates Equibop, and opening Equibop never terminates Discord.

## How it works

The application generates a sing-box configuration from a WireGuard `.conf` file. The TUN interface is named `diver-down` on both operating systems. Routing rules select client processes for the `vpn` WireGuard outbound; other traffic uses the `direct` outbound bound to the active physical interface.

The local Clash-compatible API is restricted to `127.0.0.1:19090`. It is used by the telemetry worker to request real delay measurements through the sing-box `vpn` outbound. The application also verifies downloaded sing-box and Wintun archives with SHA-256 before installation.

Creating the TUN adapter, changing routes, and managing the systemd service requires elevation. Windows uses UAC. On Linux, the GUI always runs as the normal graphical-session user with native Wayland, D-Bus, and system-tray access; it invokes the same binary as a validated `--linux-helper` through `pkexec` only for those privileged tunnel/systemd actions. Discord and Equibop are launched as the session user.

## Features

- **Discord split tunnel:** Includes voice, video, screen sharing, and UDP traffic.
- **Discord Phoenix support:** Process detection and standalone/update-based launching on Windows and Linux.
- **Client restart before launch:** Prevents a client started during system boot from bypassing the intended tunnel routing.
- **Profiles:** Import WireGuard configurations once and switch saved VPN profiles.
- **Live telemetry:** Duration, download/upload rates from the TUN interface, active target/PIDs, WireGuard endpoint, and latency measured through the tunnel. The displayed latency is an end-to-end HTTP measurement through the tunnel, so it is normally higher than Discord voice's internal UDP ping.
- **Diagnostics:** Collapsible live logs with copy and export actions.
- **System tray:** Closing the window hides it instead of exiting. A left click or double left click restores and focuses the window; the right click opens the tray menu.
- **Self-healing tunnel:** Connectivity checks and a background health monitor restart or roll back the tunnel when necessary.
- **Autostart:** Scheduled Task on Windows or systemd integration on Linux.
- **Secure files:** Configuration and profile files are restricted to the appropriate administrator/system accounts on Windows and to restrictive Unix permissions on Linux.

## Release artifacts

Download the appropriate file from GitHub Releases:

- **Windows installer:** `Diver-Down-Setup.exe`
- **Windows portable build:** `Diver-Down-Portable-Windows.exe`
- **Linux AppImage:** `Diver-Down-Linux.AppImage`
- **Linux archive:** `diver-down-linux-amd64.tar.gz`
- **Arch package:** `PKGBUILD` in `packaging/aur/`
- **Nix Flake:** `flake.nix`

The Windows installer registers the application and can create Start Menu/Desktop shortcuts. It also performs clean uninstall through Windows Control Panel or Settings, terminating the application and removing downloaded runtime binaries, profiles, logs, diagnostics, and configuration files.

## Installation and use

### Windows

For a packaged installation, download `Diver-Down-Setup.exe` from the release page and run it with the normal UAC prompt. The portable file can be run directly when an installation is not desired.

The application stores its runtime files next to the installed executable, normally under `C:\Program Files\Diver Down`.

To build the installer locally:

```powershell
cargo build --release --locked
iscc packaging\windows\diver-down.iss
```

### Linux

Run the AppImage directly, or install the release archive with `install.sh`. The script can be used from a checkout, downloaded as a release asset, or downloaded alone:

```sh
chmod +x Diver-Down-Linux.AppImage
./Diver-Down-Linux.AppImage

./packaging/linux/install.sh diver-down-linux-amd64.tar.gz

curl -fsSL https://raw.githubusercontent.com/SoulBreathe/Diver-Down/v0.1.22/packaging/linux/install.sh -o install.sh
chmod +x install.sh
./install.sh --version 0.1.22
```

For a system-wide installation:

```sh
sudo ./packaging/linux/install.sh --system diver-down-linux-amd64.tar.gz
```

Remove a user installation with:

```sh
./packaging/linux/install.sh --uninstall
```

The Linux GUI runs without root, so Wayland, the session D-Bus, and the system tray work with the user's environment. The tunnel's TUN, routes, and systemd autostart are elevated on demand by a validated `--linux-helper` through `pkexec`. A graphical Polkit agent is required for the prompt, such as `polkit-gnome` or `lxqt-policykit`. The system tray also needs the `libayatana-appindicator` runtime library; the Arch package declares it automatically. On Debian/Ubuntu, install the corresponding distribution package before running the app.

### Arch Linux / AUR

To build the included Arch package from the repository:

```sh
git clone https://github.com/SoulBreathe/Diver-Down.git
cd Diver-Down/packaging/aur
makepkg -si
```

### NixOS / Nix Flakes

Run the latest packaged version directly or install it in your user profile:

```sh
nix run github:SoulBreathe/Diver-Down
nix profile install github:SoulBreathe/Diver-Down
```

For a declarative NixOS or Home Manager setup, add the flake input and include the package in `environment.systemPackages` or `home.packages`:

```nix
inputs.diver-down = {
  url = "github:SoulBreathe/Diver-Down";
  inputs.nixpkgs.follows = "nixpkgs";
};

inputs.diver-down.packages.${pkgs.system}.default
```

On first setup, select a WireGuard `.conf` file. Diver Down downloads sing-box and prepares the configuration as the session user; the privileged helper then creates the TUN and starts the tunnel after authentication. Linux runtime data is stored under `~/.local/share/diver-down` with the user's ownership.

## Building from source

Requires a current stable Rust toolchain and the native GTK/X11/Wayland development libraries required by `eframe` and the file picker. On Debian/Ubuntu:

```sh
sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev
cargo build --release --locked
```

Windows builds require the Windows toolchain. The Inno Setup compiler is required only when producing the installer.

## Project layout

```text
src/
  main.rs                 Entry point, elevation, headless mode, and GUI launch
  config.rs               WireGuard parsing and sing-box config generation
  profiles.rs             Saved VPN profile management
  tunnel.rs               Tunnel lifecycle, migration, and health monitor
  singbox.rs              Download, SHA-256 verification, and process supervision
  gui/
    mod.rs                Main eframe application and diagnostics section
    state.rs              Application state and icon texture
    telemetry.rs          Background TUN, process, endpoint, and latency telemetry
    theme.rs              Colors and egui visual configuration
    tray.rs               Tray icon, event thread, and menu actions
    workers.rs            Background install/profile workers
    diagnostics.rs        Log collection, highlighting, and export
    widgets/
      mod.rs              UI widget modules
      config.rs            Profile and autostart controls
      header.rs            Header, official icon, and client split button
      status.rs            Tunnel, metrics, and telemetry cards
      toggle.rs            Custom toggle widget
  platform/
    mod.rs                Cross-platform abstraction
    windows.rs            UAC, ACLs, clients, scheduled tasks, and network APIs
    linux.rs              pkexec helper, systemd, clients, and route discovery
packaging/
  linux/                  Desktop entry, icon, and installation script
  aur/PKGBUILD            Arch Linux package definition
  appimage/build.sh       AppImage build script
  windows/*.iss           Inno Setup installer script
assets/icon.ico           Windows multi-resolution executable icon
```

## Known limitations

- Routing is based on process names; every matching instance of a client is selected.
- On Linux, `stack=system` can make non-selected traffic appear on the TUN during classification before it is sent through `direct`.
- The local Clash API is loopback-only but has no secret, so another local process could query or modify its exposed API. A port collision on `127.0.0.1:19090` can prevent sing-box from starting.
- The Windows executable is not code-signed, so SmartScreen may show a warning.
- Flatpak packaging is not supported: the app currently needs host Polkit access and a system-wide TUN adapter. Some Snap environments truncate Linux process names to the kernel `comm` limit of 15 characters.

## Contributing

Issues and pull requests are welcome. Changes affecting Windows APIs, process routing, or privilege boundaries should be tested on real Windows and Linux sessions.

## License

MIT.
