<div align="center">
  <img src="assets/Banner.jpg" alt="Diver Down Banner" />
  <br />
  <br />
  <p><b>Languages:</b> English (this file) | <a href="README.pt-BR.md">Português (Brasil)</a></p>
</div>

---

Diver Down is a lightweight, cross-platform application that routes **only Discord traffic** (chat, login, voice, video, and screen share) through a WireGuard VPN, leaving the rest of your system's connection untouched. Built natively in Rust for Windows and Linux, it features a unified GUI powered by [egui](https://github.com/emilk/egui).

No proxy settings, no browser extensions, and no need to route your entire PC through a VPN. Just Discord, split-tunneled.

> **About the name:** Diver Down is a Stand from _JoJo's Bizarre Adventure: Stone Ocean_ capable of hiding things inside solid objects. It's a fitting metaphor for an app that hides Discord packets inside a WireGuard tunnel while the rest of the system operates normally. (Not affiliated with Hirohiko Araki or Shueisha).

## Why this exists

A full-tunnel VPN routes all your network traffic through a single server. This is often overkill—and slower—if your only goal is to bypass a geo-restriction, avoid a rate limit, or mask your IP for voice calls on Discord. Diver Down creates a virtual network adapter and strictly routes only Discord's packets through it. Your browser, games, and downloads keep using your normal internet connection.

## How it works

The app uses [sing-box](https://github.com/SagerNet/sing-box) to create a TUN adapter backed by your WireGuard tunnel. Traffic is matched and routed **by process name**. On Linux, `stack=system` may make other applications appear to traverse the TUN while sing-box classifies them; that does not mean they use the WireGuard outbound. Only selected processes use `vpn`; the rest use `direct` bound to the physical interface. Unlike a simple `--proxy-server` flag (which only handles TCP), this ensures that UDP traffic like voice, video, and screen sharing is properly tunneled.

On Linux, the app looks for `Discord`, `DiscordCanary`, `DiscordPTB`, `DiscordDevelopment`, `equibop`, and `vesktop` (covering official builds, Flatpaks, Snaps, and popular alternatives). Because capturing traffic by process name requires elevated privileges, Diver Down requests UAC on Windows and `pkexec` (or `sudo`) on Linux.

> **Note:** The generated `config.json` and the technical reasoning behind its rules are documented in `src/config.rs`.

## Features

- **Discord-only split tunnel:** Captures all Discord traffic, including UDP voice/video.
- **Unified Codebase:** The exact same GUI, tunneling logic, and configuration format on Windows and Linux.
- **Self-Healing:** Verifies real connectivity after dialing. If the tunnel breaks your internet, it automatically rolls back. A background monitor restarts the tunnel if it drops later.
- **Profile Management:** Import `.conf` files once and seamlessly switch between VPN servers from a dropdown.
- **Reliable Elevation:** If `pkexec` or UAC fails, the app provides clear error messages and distro-specific installation commands instead of failing silently.
- **In-App Diagnostics:** View your active network interface, polkit agent status, and live logs directly in the app. Includes quick copy/export buttons.
- **Autostart Support:** Can be configured to run headless at boot via a Scheduled Task (Windows) or a `systemd` service (Linux), waiting for actual network connectivity before dialing.

## Project Layout

```text
src/
  main.rs                 Entry point: elevation, headless mode, GUI launch
  config.rs               WireGuard .conf parsing and sing-box config.json generation
  profiles.rs             Saved VPN profile management
  tunnel.rs               Lifecycle management (start/stop/restart) and health monitor
  singbox.rs              sing-box/wintun downloading, process spawning, and supervision
  gui/                    Modular user interface, elevation error fallbacks, and diagnostics
  platform/
    mod.rs                Cross-platform abstraction
    windows.rs            UAC, Scheduled Tasks, and `route`/`netsh` interface detection
    linux.rs              pkexec/sudo elevation, systemd service, and `ip route` detection
packaging/
  linux/                  .desktop file used by Linux packages
  aur/PKGBUILD            Arch Linux package builder
  flatpak/                Flatpak manifest skeleton
  appimage/build.sh       AppImage build script
  windows/*.iss           Inno Setup installer script
```

## Building

Requires a stable Rust toolchain.

```sh
# Linux (native)
cargo build --release

# Windows
cargo build --release

# Cross-compiling for Windows from Linux:
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

> **Windows Testing Note:** The Win32 API interactions in `src/platform/windows.rs` need to be smoke-tested on actual Windows hardware before a production release.

Linux builds require standard GTK/X11/Wayland development headers for the native file picker. On Debian/Ubuntu: `sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev`.

## Running

```sh
./diver-down
```

On its first run, the app will request elevated privileges (UAC on Windows, `pkexec` on Linux) to create the TUN adapter.

To install a local binary into `~/.local/bin`:

```sh
./packaging/linux/install.sh target/release/diver-down
```

For a system-wide installation:

```sh
sudo ./packaging/linux/install.sh --system target/release/diver-down
```

Remove a user installation with:

```sh
./packaging/linux/install.sh --uninstall
```

1. Click **Select VPN config file & Install**.
2. Pick a WireGuard `.conf` file.
3. The app downloads `sing-box` (and `wintun` on Windows), builds the configuration, and starts the tunnel.

All state (binaries, configs, profiles, logs) is stored next to the executable on Windows, and in `~/.local/share/diver-down` on Linux.

## Known Limitations

- **All Discord instances are tunneled:** Routing is done by process name, so if the tunnel is running, all open Discord windows are routed through it.
- **The Linux TUN may appear in other applications' route path:** With `auto_route` and `stack=system`, the kernel sends traffic through TUN for classification. Non-selected applications should leave through the direct outbound, not WireGuard.
- **Requires Root/Admin:** Process-based traffic routing fundamentally requires elevated privileges on both OSes.
- **Endpoint Security:** Corporate endpoint protection software may flag a self-elevating app creating virtual network adapters.
- **Flatpak/Snap limit on Linux:** The Linux kernel limits the `comm` field to 15 characters. `DiscordDevelopment` is truncated to `DiscordDevelopm`, which may cause matching issues for that specific channel.
- **System tray:** Closing the window hides the app in the system tray; use the tray menu to reopen or quit.
- **No SmartScreen Signature:** The Windows executable is currently unsigned.

## Contributing

Issues and PRs are welcome. Testing and validating `src/platform/windows.rs` on real Windows environments is highly appreciated.

## License

MIT.
