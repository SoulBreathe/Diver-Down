# Diver Down

**Languages:** English (this file) | [Português (Brasil)](README.pt-BR.md)

A small cross-platform app that routes **only Discord's traffic** (chat,
login, and voice/video/screen share) through a WireGuard VPN, while the
rest of your system keeps using its normal internet connection. Runs
natively on **Windows and Linux** from one Rust codebase, with a single
GUI ([egui](https://github.com/emilk/egui)) that looks the same on both.

No proxy settings, no browser extensions, no "route everything through the
VPN and hope your bank doesn't notice." Just Discord, split-tunneled.

> **About the name:** Diver Down is Narciso Anasui's Stand from _JoJo's
> Bizarre Adventure: Stone Ocean_ -- its ability is hiding things inside
> other solid objects without anyone noticing. Which, once you think about
> it, is a pretty accurate description of what this app does: it hides
> Discord's packets inside a WireGuard tunnel while everything else on your
> machine goes on like nothing happened. Not affiliated with Hirohiko
> Araki, Shueisha, or any actual Stand users -- just a fitting name for a
> hobby project.

## Why this exists

A full-tunnel VPN sends _everything_ through a single server, which is
overkill (and often slower) if all you actually want is to make voice
calls look like they're coming from somewhere else, or to get into a
Discord server that's geo-restricted or rate-limiting your region. This
app creates a virtual network adapter and tells the OS "only Discord's
packets go through here" -- everything else (browser, games, downloads)
keeps using your normal connection, unaffected.

## How it works

[sing-box](https://github.com/SagerNet/sing-box) creates a TUN adapter
backed by your WireGuard tunnel, and a route rule matches traffic **by
process name** (not a `--proxy-server` flag, which only ever carries TCP
and would silently drop voice/video/screen share). Everything that process
sends goes through the VPN; everything else keeps using the normal route.

On Linux, Discord's process is looked for under the names `Discord`,
`DiscordCanary`, `DiscordPTB`, `DiscordDevelopment`, `equibop` and
`vesktop` (covers the official `.deb`/`.tar.gz`, Flatpak and Snap builds,
plus the popular Vencord/Equicord-bundled alternative clients). sing-box's
`process_name` rule needs root to see other processes' sockets on Linux,
which is why the app elevates itself there too, same as on Windows (via
UAC).

The generated sing-box `config.json` -- and the reasoning behind every
field in it (why `strict_route` is off, why DNS has to be hijacked, why the
"direct" outbound needs an explicit `bind_interface`, etc.) -- is documented
in the comments of `src/config.rs`.

## Features

- **Discord-only split tunnel**, including voice/video/screen share (not
  just chat/login, which is all a simple proxy flag would get you).
- **One codebase, both OSes**: the same GUI, the same tunnel logic, the
  same config format on Windows and Linux.
- **Self-healing**: verifies real connectivity after the tunnel comes up
  and rolls it back automatically if it breaks your connection, plus a
  background health check that restarts the tunnel if it dies or the
  network changes hours into a session -- not just at boot.
- **Saved VPN profiles**: import a `.conf` once per provider/server, then
  switch between them from a dropdown instead of re-importing every time.
- **Clear elevation failures**: if `pkexec`/UAC can't run (no polkit agent,
  declined prompt, etc.), you get a visible error window with a
  distro-specific fix instead of the app silently doing nothing.
- **In-app diagnostics**: current network interface, polkit agent status,
  and a log viewer with copy/export buttons, instead of having to go dig
  up a log file by hand.
- **Autostart**: a Scheduled Task on Windows, a root `systemd` service on
  Linux, both waiting for real network connectivity before dialing the VPN.

## Project layout

```
src/
  main.rs          entry point: elevation relaunch, --tunnel-only mode, GUI launch
  config.rs         .conf parsing + sing-box config.json generation (platform-agnostic)
  profiles.rs        saved VPN profiles (switch servers without re-importing a .conf)
  tunnel.rs          start/stop/restart/rollback lifecycle + background health monitor
  singbox.rs          downloading sing-box (+ wintun on Windows), spawning/watching it
  gui.rs               the window (egui), elevation-failure window, log/diagnostics panel
  platform/
    mod.rs               the cross-platform interface (+ Discord detection/restart)
    windows.rs            UAC, Scheduled Task, `route print`/`netsh`-based interface detection
    linux.rs               pkexec (with polkit detection + DISPLAY/XAUTHORITY/WAYLAND_DISPLAY
                           preservation), sudo-terminal fallback, systemd service
packaging/
  linux/               .desktop file shared by the AUR, Flatpak and AppImage packaging below
  aur/PKGBUILD           Arch Linux package (builds from a tagged GitHub release)
  flatpak/               Flatpak manifest skeleton (see the caveat in that file)
  appimage/build.sh       AppImage build script (needs `linuxdeploy`)
  windows/*.iss           Inno Setup installer script (untested, see Known limitations)
.github/workflows/ci.yml  GitHub Actions: build + test + clippy on Linux and Windows,
                           release binaries on `v*` tags
```

## Building

Requires a recent stable Rust toolchain (`rustup.rs`).

```sh
# Linux (native)
cargo build --release
# binary at target/release/diver-down

# Windows, from a Windows machine
cargo build --release
# binary at target\release\diver-down.exe

# Cross-compiling for Windows from Linux (untested in this environment --
# needs the target and a mingw linker):
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

> **Note on Windows testing:** `src/platform/windows.rs` has not been built
> or run on real Windows -- the development environment this started from
> only had a Linux toolchain and no way to get a Windows target/linker. It
> was written against the equivalent Win32 APIs (`ShellExecuteW` for the
> UAC prompt, `schtasks` for the Scheduled Task, `route print` +
> `netsh interface ipv4` for default-interface detection) and compiles
> cleanly on its own, but it needs a real Windows build + smoke test before
> you rely on it. Everything under `src/config.rs`, `src/tunnel.rs`,
> `src/singbox.rs`, `src/profiles.rs`, and `src/platform/linux.rs` **was**
> built, linked, and unit-tested.

Linux builds need the usual GTK/X11/Wayland dev headers for the native file
picker and window (same as any egui/rfd app) -- on Debian/Ubuntu:
`sudo apt install libgtk-3-dev libxcb1-dev libxkbcommon-dev`.

## Running

```sh
./diver-down
```

The app relaunches itself elevated on first run (a desktop "Authenticate"
prompt via `pkexec` on Linux, a UAC prompt on Windows) -- creating a TUN
adapter needs it. From there: click **Select VPN config file & Install**,
pick a WireGuard `.conf` from your VPN provider, and the app downloads
sing-box (and wintun, on Windows), builds `config.json`, and starts the
tunnel -- rolling it back automatically if your connection breaks.

State (the downloaded sing-box binary, `config.json`, saved profiles, and
logs) lives next to the executable on Windows (matching its Scheduled
Task), and under `~/.local/share/diver-down` on Linux (a systemd service
needs a stable path, not wherever the binary happened to be run from).

### Autostart internals

- **Windows:** a Scheduled Task named `DiverDown`, running the binary
  with `--tunnel-only` at logon with a 20s delay.
- **Linux:** a `systemd` service at `/etc/systemd/system/diver-down.service`,
  enabled with `systemctl enable`, running the binary with `--tunnel-only`
  after `network-online.target`.

`--tunnel-only` is the headless entry point (`src/tunnel.rs::run_headless`):
no window, waits for real connectivity (sing-box dials its WireGuard
endpoint once and never retries, so starting too early leaves a dead
tunnel), refreshes which physical adapter the "direct" outbound binds to,
and retries a few times if the log shows a failed dial before giving up.
Once healthy, it starts the same background health monitor the GUI does.

## Elevation details (Linux)

Creating a TUN adapter and changing routes needs root, so the app relaunches
itself elevated on Linux the same way it does on Windows (UAC):

1. Checks for a running polkit authentication agent (GNOME, KDE, MATE,
   XFCE, LXQt, Hyprland, ...) first. If one is found, it tries `pkexec`,
   with `DISPLAY`/`XAUTHORITY`/`WAYLAND_DISPLAY` explicitly forwarded
   (pkexec's own whitelist routinely drops `WAYLAND_DISPLAY`, which is a
   common source of "it works with X11 but not Wayland" bugs).
2. `pkexec`'s actual exit status is checked, not just whether it started --
   a declined prompt or a missing agent makes it fail fast, which is
   treated as a real failure instead of silently doing nothing.
3. If there's no polkit agent at all, or `pkexec` fails, it falls back to
   opening a terminal with a `sudo` prompt (same env vars forwarded).
4. If _that_ also fails, the error is logged to stderr, to
   `<app_dir>/elevation.log`, sent as a desktop notification if
   `notify-send` is available, and shown in a small error window with the
   detected polkit agent and a distro-specific install command (`pacman`/
   `apt`/`dnf`/`zypper`) you can copy with one click.

## Diagnostics panel

The main window has a collapsible **Diagnostics** section showing the
currently active network interface, the detected polkit agent (Linux), and
a log viewer combining the tails of `sing-box.log`, `elevation.log` and
`health.log`, with **Copy log** and **Export diagnostic file** buttons --
useful for both your own troubleshooting and for attaching to a bug report.

## Known limitations

- **Any Discord window is tunneled while the tunnel runs** -- matching is
  by process name, not a launch flag.
- **Linux `process_name` matching needs root**, same reasoning as the
  Administrator requirement on Windows.
- Managed/corporate endpoint security will likely flag this -- a
  self-elevating app creating a virtual network adapter looks exactly like
  what it's built to catch.
- `src/platform/windows.rs` is unverified on real hardware (see the
  Building note above) and should get a real smoke test before you trust
  it in a release.
- **cgroups/namespaces instead of `process_name`:** sing-box's route rules
  (as of 1.12) don't expose cgroup-based matching, only `process_name`,
  `process_path`, `user`/`user_id` -- there's no upstream feature to build
  this on top of today.
- **Flatpak/Snap Discord + the 15-character `comm` limit:** process name
  matching should work from the root PID namespace regardless of Flatpak's
  sandboxing, but Linux's `comm` field truncates at 15 characters --
  `DiscordDevelopment` (18 chars) becomes `DiscordDevelopm`, so that one
  channel's match may silently fail. Flagged here since verifying it needs
  an actual Flatpak/Snap Discord install.
- **Tray icon:** not implemented. `eframe`/`egui` owns the window event
  loop, so a proper tray icon needs a separate crate (e.g. `tray-icon`)
  wired into its winit event loop, which needs real interactive testing on
  both OSes to get minimize/restore/click behavior right.
- **No code signing** on the Windows build, so SmartScreen will warn on
  first run until/unless a certificate is set up.
- **No integration tests against a real WireGuard server** -- today's tests
  cover `.conf` parsing and `config.json` generation only
  (`src/config.rs`, `src/profiles.rs`).

## Contributing

Issues and PRs welcome. If you're touching `src/platform/windows.rs`, a
real smoke test on Windows is worth more than any amount of code review.

## License

MIT.
